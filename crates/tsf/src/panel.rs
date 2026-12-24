//! 候補ウィンドウのそばに出す札: 意味パネル (候補の語の説明)、校正の知らせ、
//! 文字コードの付箋 (Mac版2.681と同じ黄色い紙)。
//!
//! 候補ウィンドウと同じ描き方 (Direct2D) で、フォーカスを取らない。知らせは数秒で消え、クリックでも消える。

use std::cell::RefCell;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::candwin::{brush, present, rgba, text, Gfx};

const SHADOW: f32 = 10.0;

/// 札の中身。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Card {
    pub title: String,
    pub sub: String,
    /// (見出し, 中身)
    pub rows: Vec<(String, String)>,
}

/// 文字コードの付箋の中身 (Mac版2.797の「文字コード取得」の札)。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sticky {
    /// 先頭の字 (符号位置とバイト列)
    pub ch: char,
    /// 選んだ字 (すべて)
    pub text: String,
    pub codes: tzk_core::charcode::Codes,
    /// すべての字を表示できるフォント (すべて)
    pub fonts: Vec<String>,
    /// 今の表示フォント
    pub display_font: String,
    /// 今の表示フォントに字が無い (代替表示になる)
    pub font_fallback: bool,
}

impl Sticky {
    /// "U+9B3C"
    pub fn code(&self) -> String {
        tzk_core::charcode::code(self.ch)
    }

    /// "U+9B3C（10進数 39740）"
    pub fn head(&self) -> String {
        format!("{}（10進数 {}）", self.code(), self.ch as u32)
    }

    /// "UTF-8: E9 AC BC / UTF-16: 9B3C / Shift_JIS: 8B 53"
    fn encodings(&self) -> String {
        self.codes.encodings()
    }

    /// コピーのボタンでクリップボードへ入れる文。
    pub fn copy_text(&self) -> String {
        self.codes.copy_text(self.ch)
    }

    /// 大付箋へ貼る時の文。
    pub fn summary(&self) -> String {
        self.codes.summary(&self.text, self.ch)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Meaning,
    Notice,
    Char,
}

struct Panel {
    hwnd: HWND,
    gfx: Gfx,
    card: Card,
    sticky: Option<Sticky>,
    /// 出している場所 (画面の座標)
    at: (i32, i32),
    /// 意味パネルの中身を送った量と、送れる量 (DIP)
    scroll: f32,
    scroll_max: f32,
    /// 意味パネルへキーの操作が移っているか
    focus: bool,
    /// 付箋のボタン (クライアント座標のDIP)
    btn_copy: [f32; 4],
    btn_notes: [f32; 4],
}

thread_local! {
    static MEANING: RefCell<Option<Panel>> = const { RefCell::new(None) };
    static NOTICE: RefCell<Option<Panel>> = const { RefCell::new(None) };
    static CHAR: RefCell<Option<Panel>> = const { RefCell::new(None) };
}

fn slot(k: Kind) -> &'static std::thread::LocalKey<RefCell<Option<Panel>>> {
    match k {
        Kind::Meaning => &MEANING,
        Kind::Notice => &NOTICE,
        Kind::Char => &CHAR,
    }
}

fn class(k: Kind) -> PCWSTR {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| unsafe {
        for name in [w!("TuinazookeyMeaning"), w!("TuinazookeyNotice"), w!("TuinazookeyCharInfo")] {
            let wc = WNDCLASSW {
                lpfnWndProc: Some(proc_),
                hInstance: GetModuleHandleW(None).unwrap_or_default().into(),
                lpszClassName: name,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                ..Default::default()
            };
            RegisterClassW(&wc);
        }
    });
    match k {
        Kind::Meaning => w!("TuinazookeyMeaning"),
        Kind::Notice => w!("TuinazookeyNotice"),
        Kind::Char => w!("TuinazookeyCharInfo"),
    }
}

fn ensure(k: Kind) -> bool {
    slot(k).with(|s| {
        if s.borrow().is_some() {
            return true;
        }
        let Some(gfx) = Gfx::new() else { return false };
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class(k),
                w!(""),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                GetModuleHandleW(None).unwrap_or_default(),
                None,
            )
        };
        let Ok(hwnd) = hwnd else { return false };
        *s.borrow_mut() = Some(Panel { hwnd, gfx, card: Card::default(), sticky: None, at: (0, 0), scroll: 0.0, scroll_max: 0.0, focus: false, btn_copy: [0.0; 4], btn_notes: [0.0; 4] });
        true
    })
}

/// 折り返す文の組み。
fn wrapped(gfx: &Gfx, s: &str, f: &IDWriteTextFormat, width: f32) -> Option<(IDWriteTextLayout, f32)> {
    let w: Vec<u16> = s.encode_utf16().collect();
    unsafe {
        let l = gfx.dw.CreateTextLayout(&w, f, width, 2000.0).ok()?;
        let _ = l.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
        let mut m = DWRITE_TEXT_METRICS::default();
        l.GetMetrics(&mut m).ok()?;
        Some((l, m.height))
    }
}

/// 意味パネル (Mac版と同じ形): 見出しと中身を1つの段落に流し、下に説明を1行置く。
fn draw_meaning(c: &Card, place: impl FnOnce(i32, i32, f32) -> (i32, i32)) {
    let focused = meaning_focused();
    draw(c, Kind::Meaning, &if focused { "Enter：出典のページで続きを読む　↑↓：送る　←：候補に戻る".to_string() } else { meaning_foot(c) }, place);
}

// ---- 意味パネルのキーの操作 (候補を選んでいる間。キーはserviceが受けて渡す)

/// 1回に送る量 (2行ぶん)
const MEANING_STEP: f32 = 34.0;

pub fn is_meaning_visible() -> bool {
    MEANING.with(|s| s.borrow().as_ref().map(|p| unsafe { IsWindowVisible(p.hwnd).as_bool() } && !crate::ui::is_float_hidden(p.hwnd)).unwrap_or(false))
}

pub fn meaning_focused() -> bool {
    MEANING.with(|s| s.borrow().as_ref().map(|p| p.focus).unwrap_or(false))
}

/// 意味パネルへ操作を移す・候補へ戻す。
pub fn focus_meaning(on: bool) {
    crate::diag(&format!("MEANING focus={on}"));
    update_meaning(|p| p.focus = on);
}

/// 中身を送る (d > 0 で下へ)。
pub fn scroll_meaning(d: i32) {
    update_meaning(|p| p.scroll = (p.scroll + d as f32 * MEANING_STEP).clamp(0.0, p.scroll_max));
    crate::diag(&format!("MEANING scroll={:.0}", MEANING.with(|s| s.borrow().as_ref().map(|p| p.scroll).unwrap_or(0.0))));
}

/// 同じ場所に描き直す。
fn update_meaning(f: impl FnOnce(&mut Panel)) {
    let got = MEANING.with(|s| {
        let mut g = s.borrow_mut();
        let p = g.as_mut()?;
        f(p);
        Some((p.card.clone(), p.at))
    });
    if let Some((card, at)) = got.filter(|_| is_meaning_visible()) {
        draw_meaning(&card, |_, _, _| at);
    }
}

/// 出典のページで続きを読む (Mac版は「辞書」.app)。語義の出典 (Wiktionary・Wikipedia) があればその記事を開く。
/// CC BY-SAの出典をたどれるようにする
pub fn open_meaning() {
    let (word, rows) = MEANING.with(|s| s.borrow().as_ref().map(|p| (p.card.title.clone(), p.card.rows.clone()))).unwrap_or_default();
    if word.is_empty() {
        return;
    }
    let enc: String = word.bytes().map(|b| format!("%{b:02X}")).collect();
    let url = if rows.iter().any(|(h, _)| h == "意味（Wiktionary）") {
        format!("https://ja.wiktionary.org/wiki/{enc}")
    } else if rows.iter().any(|(h, _)| h == "意味（Wikipedia）") {
        format!("https://ja.wikipedia.org/wiki/{enc}")
    } else {
        format!("https://www.weblio.jp/content/{enc}")
    };
    crate::diag(&format!("MEANING open {url}"));
    crate::ui::open_url(&url);
    hide_meaning();
}

/// 意味パネルの下の1行。本家の使用許諾どおり、ウィクショナリー由来の語義には「出典：ウィクショナリー日本語版（CC BY-SA 4.0）」を出す
fn meaning_foot(c: &Card) -> String {
    let has = |h: &str| c.rows.iter().any(|(x, _)| x == h);
    let mut src = Vec::new();
    if has("意味（Wiktionary）") {
        src.push("出典：ウィクショナリー日本語版（CC BY-SA 4.0）");
    }
    if has("意味（Wikipedia）") {
        src.push("出典：ウィキペディア日本語版（CC BY-SA 4.0）");
    }
    if src.is_empty() {
        return "クリックして出典のページで続きを読む".into();
    }
    format!("{}。クリックで続きを読む", src.join("／"))
}

/// 札を描いて出す。footは下の1行。
fn draw(c: &Card, kind: Kind, foot: &str, place: impl FnOnce(i32, i32, f32) -> (i32, i32)) {
    if !ensure(kind) {
        return;
    }
    slot(kind).with(|s| {
        let mut g = s.borrow_mut();
        let p = g.as_mut().unwrap();
        crate::ui::show_float(p.hwnd);
        p.card = c.clone();
        let gfx = &p.gfx;
        let (Some(body_f), Some(foot_f)) = (crate::ui::text_format(&gfx.dw, 12.5, false), crate::ui::text_format(&gfx.dw, 9.5, false)) else { return };
        let mut s = String::new();
        s.push_str(&c.title);
        if !c.sub.is_empty() {
            s.push_str(&format!(" | {0}", c.sub));
        }
        for (head, body) in &c.rows {
            // 意味パネルは項目ごとに行を分ける (見出しと本文を見分けやすく)。ほかの札はMac版と同じく1つの段落
            if kind == Kind::Meaning {
                s.push_str(&format!("\n{head}　{body}"));
            } else {
                s.push_str(&format!(" | {head} {body}"));
            }
        }
        // Mac版を測った値
        const MW: f32 = 308.0;
        const MAX_H: f32 = 254.0;
        let Some((bl, bh)) = wrapped(gfx, &s, &body_f, MW - 26.0) else { return };
        let foot = gfx.layout(foot, &foot_f);
        let body_h = bh.min(MAX_H - 40.0);
        let h = 10.0 + body_h + 8.0 + 18.0;
        let (cw, ch) = (MW + SHADOW * 2.0, h + SHADOW * 2.0);
        let dpi = unsafe { GetDpiForWindow(p.hwnd).max(96) } as f32 / 96.0;
        let (pw, ph) = ((cw * dpi).ceil() as i32, (ch * dpi).ceil() as i32);
        let (mut x, mut y) = place(pw, ph, dpi);
        if std::env::var_os("TZK_SNAP_DIR").is_some() {
            x = -32000;
            y = -32000;
        }
        p.at = (x, y);
        p.scroll_max = (bh - body_h).max(0.0);
        p.scroll = p.scroll.min(p.scroll_max);
        let (scroll, focus) = (p.scroll, p.focus);
        present(p.hwnd, gfx, x, y, pw, ph, |rt, _| unsafe {
            let (l, t) = (SHADOW, SHADOW);
            let (paper, line, ink, sub) = (0xf6f6f6u32, 0xc4c4c4u32, 0x242424u32, 0x6e6e6eu32);
            crate::candwin::card_with(rt, l, t, l + MW, t + h, 10.0, paper, line);
            // 操作が移っている間は、縁を選択色にする
            if focus {
                if let Some(br) = brush(rt, rgba(crate::candwin::select_color(&crate::candwin::theme()), 1.0)) {
                    rt.DrawRoundedRectangle(&crate::candwin::rrect(l + 1.0, t + 1.0, l + MW - 1.0, t + h - 1.0, 9.0), &br, 2.0, None);
                }
            }
            rt.PushAxisAlignedClip(&crate::ui::rect(l, t + 8.0, l + MW, t + 10.0 + body_h), windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_ALIASED);
            text(rt, &bl, l + 10.0, t + 10.0 - scroll, rgba(ink, 1.0));
            rt.PopAxisAlignedClip();
            // 続きがある時の送りの印
            if bh > body_h {
                if let Some(br) = brush(rt, rgba(0x000000, 0.45)) {
                    let bar = body_h * body_h / bh;
                    let top = t + 10.0 + (body_h - bar) * scroll / (bh - body_h);
                    rt.FillRoundedRectangle(&crate::candwin::rrect(l + MW - 11.0, top, l + MW - 6.0, top + bar, 2.5), &br);
                }
            }
            if let Some((fl, _, fh)) = &foot {
                text(rt, fl, l + 12.0, t + h - 9.0 - fh / 2.0 - 2.0, rgba(sub, 1.0));
            }
        });
        unsafe {
            if !crate::ui::is_float_hidden(p.hwnd) {
                let _ = SetWindowPos(p.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            }
        }
    });
}

// ------------------------------------------------------------------ 文字コードの付箋

/// Mac版2.797の「文字コード取得」の札。黄色い付箋に、字・符号位置・バイト列・
/// いまの表示フォント・表示できるフォント・2つのボタンを、撮ったままの寸法で並べる。
const STICKY_W: f32 = 428.0;
const STICKY_M: f32 = 20.0;

/// 付箋の紙と影。角は四角で、下と右に濃い当たりと薄いぼかし。
fn sticky_paper(rt: &windows::Win32::Graphics::Direct2D::ID2D1DCRenderTarget, l: f32, t: f32, h: f32) {
    // 撮った影の濃さ (付箋の縁から外へ、1DIPずつ)
    let weight = [0.13f32, 0.08, 0.02, 0.0, 0.02, 0.005, 0.005, 0.01, 0.002, 0.003, 0.009, 0.004, 0.004, 0.008, 0.01, 0.01];
    for i in (0..weight.len()).rev() {
        let g = i as f32;
        if let Some(br) = brush(rt, rgba(0x000000, weight[i])) {
            unsafe {
                rt.FillRectangle(&crate::ui::rect(l - g, t - g + 2.0, l + STICKY_W + g, t + h + g + 2.0), &br);
            }
        }
    }
    if let Some(br) = brush(rt, rgba(0xFDF4CD, 1.0)) {
        unsafe { rt.FillRectangle(&crate::ui::rect(l, t, l + STICKY_W, t + h), &br) };
    }
}

/// ベースラインを合わせて1行書く。
fn text_on_baseline(rt: &windows::Win32::Graphics::Direct2D::ID2D1DCRenderTarget, gfx: &Gfx, s: &str, f: &IDWriteTextFormat, x: f32, baseline: f32, c: D2D1_COLOR_F) {
    let Some((lay, _, _)) = gfx.layout(s, f) else { return };
    let b = crate::candwin::first_baseline(&lay);
    text(rt, &lay, x, baseline - b, c);
}

/// 矩形の真ん中に書く。
fn text_in(rt: &windows::Win32::Graphics::Direct2D::ID2D1DCRenderTarget, gfx: &Gfx, s: &str, f: &IDWriteTextFormat, r: [f32; 4], c: D2D1_COLOR_F) {
    let Some((lay, w, h)) = gfx.layout(s, f) else { return };
    text(rt, &lay, r[0] + (r[2] - r[0] - w) / 2.0, r[1] + (r[3] - r[1] - h) / 2.0, c);
}

/// 字間を開けてベースラインに合わせて書く。Mac版のSF Proの字幅に寄せる。
fn text_on_baseline_tracked(rt: &windows::Win32::Graphics::Direct2D::ID2D1DCRenderTarget, gfx: &Gfx, s: &str, f: &IDWriteTextFormat, x: f32, baseline: f32, after: f32, c: D2D1_COLOR_F) {
    use windows::core::Interface;
    let wv: Vec<u16> = s.encode_utf16().collect();
    let Ok(lay) = (unsafe { gfx.dw.CreateTextLayout(&wv, f, 4000.0, 100.0) }) else { return };
    if let Ok(l1) = lay.cast::<IDWriteTextLayout1>() {
        unsafe {
            let range = DWRITE_TEXT_RANGE { startPosition: 0, length: wv.len() as u32 };
            let _ = l1.SetCharacterSpacing(0.0, after, 0.0, range);
        }
    }
    let b = crate::candwin::first_baseline(&lay);
    text(rt, &lay, x, baseline - b, c);
}

/// Mac版のSF Monoに当たる等幅の書体と大きさ。Cascadia Monoが無ければConsolasで字幅を合わせる。
fn mono_face(dw: &IDWriteFactory) -> (&'static str, f32) {
    use windows::Win32::Foundation::BOOL;
    let mut c: Option<IDWriteFontCollection> = None;
    if unsafe { dw.GetSystemFontCollection(&mut c, false) }.is_ok() {
        if let Some(coll) = c {
            let name = windows::core::HSTRING::from("Cascadia Mono");
            let (mut idx, mut exists) = (0u32, BOOL(0));
            if unsafe { coll.FindFamilyName(&name, &mut idx, &mut exists) }.is_ok() && exists.as_bool() {
                return ("Cascadia Mono", 13.75);
            }
        }
    }
    ("Consolas", 14.5)
}

fn draw_sticky(s: &Sticky, place: impl FnOnce(i32, i32, f32) -> (i32, i32)) {
    if !ensure(Kind::Char) {
        return;
    }
    slot(Kind::Char).with(|sl| {
        let mut g = sl.borrow_mut();
        let p = g.as_mut().unwrap();
        crate::ui::show_float(p.hwnd);
        p.sticky = Some(s.clone());
        let gfx = &p.gfx;
        let (mono_name, mono_size) = mono_face(&gfx.dw);
        let shown_text = if s.text.is_empty() { s.ch.to_string() } else { s.text.clone() };
        let glyph_size = (300.0 / shown_text.chars().count().max(1) as f32).min(44.0).max(12.0);
        let Some(title_f) = crate::ui::text_format_weight(&gfx.dw, glyph_size, DWRITE_FONT_WEIGHT_SEMI_BOLD) else { return };
        let (Some(sub_f), Some(mono_f), Some(head_f), Some(list_f), Some(btn_f)) = (
            crate::ui::text_format(&gfx.dw, 14.0, false),
            crate::ui::text_format_face(&gfx.dw, mono_name, mono_size, false),
            crate::ui::text_format(&gfx.dw, 12.0, false),
            crate::ui::text_format(&gfx.dw, 12.0, false),
            crate::ui::text_format(&gfx.dw, 12.0, false),
        ) else {
            return;
        };
        let (shown_fonts, more_fonts) = tzk_core::charcode::split_fonts(&s.fonts, tzk_core::charcode::FONT_LIMIT);
        let mut base_y = 137.0f32;
        let display_y = base_y;
        let mut fallback_y = None;
        if s.font_fallback {
            base_y += 20.83;
            fallback_y = Some(base_y);
        }
        let mut heading_y = None;
        let mut item_ys = Vec::new();
        let mut more_y = None;
        if !s.fonts.is_empty() {
            base_y += 20.83;
            heading_y = Some(base_y);
            for _ in 0..shown_fonts.len() {
                base_y += 20.83;
                item_ys.push(base_y);
            }
            if more_fonts > 0 {
                base_y += 20.83;
                more_y = Some(base_y);
            }
        }
        // フォントの行数で高さが変わる (Mac版も一覧の下にボタンが付く)
        let btn_top = base_y + 16.5;
        let h = btn_top + 25.0 + 9.5;
        let (cw, ch) = (STICKY_W + STICKY_M * 2.0, h + STICKY_M * 2.0);
        let dpi = unsafe { GetDpiForWindow(p.hwnd).max(96) } as f32 / 96.0;
        let (pw, ph) = ((cw * dpi).ceil() as i32, (ch * dpi).ceil() as i32);
        let (mut x, mut y) = place(pw, ph, dpi);
        if std::env::var_os("TZK_SNAP_DIR").is_some() {
            x = -32000;
            y = -32000;
        }
        p.btn_copy = [STICKY_M + 17.0, STICKY_M + btn_top, STICKY_M + 102.5, STICKY_M + btn_top + 25.0];
        p.btn_notes = [STICKY_M + 111.0, STICKY_M + btn_top, STICKY_M + 234.5, STICKY_M + btn_top + 25.0];
        let sub = s.head();
        let enc = s.encodings();
        let ink = rgba(0x352913, 1.0);
        let (bc, bn) = (p.btn_copy, p.btn_notes);
        present(p.hwnd, gfx, x, y, pw, ph, |rt, _| {
            let (l, t) = (STICKY_M, STICKY_M);
            sticky_paper(rt, l, t, h);
            text_on_baseline(rt, gfx, &shown_text, &title_f, l + 20.0, t + 56.5, ink);
            // 字が多いと大きな字が符号位置の行に重なるので、字の幅の右に置く
            let title_w = unsafe {
                let v: Vec<u16> = shown_text.encode_utf16().collect();
                gfx.dw.CreateTextLayout(&v, &title_f, 1000.0, 200.0).ok().map(|lay| {
                    let mut m = DWRITE_TEXT_METRICS::default();
                    let _ = lay.GetMetrics(&mut m);
                    m.widthIncludingTrailingWhitespace
                })
            }
            .unwrap_or(0.0);
            let sub_x = (l + 20.0 + title_w + 14.0).max(l + 92.0);
            text_on_baseline_tracked(rt, gfx, &sub, &sub_f, sub_x, t + 48.5, 1.18, ink);
            if let Some(br) = brush(rt, rgba(0xDAD1A6, 1.0)) {
                unsafe { rt.FillRectangle(&crate::ui::rect(l + 17.0, t + 82.0, l + 411.0, t + 83.0), &br) };
            }
            // バイト列は等幅で折り返す (Mac版と同じく最後の1バイトが2行目に落ちる幅)
            let wv: Vec<u16> = enc.encode_utf16().collect();
            if let Ok(lay) = unsafe { gfx.dw.CreateTextLayout(&wv, &mono_f, 388.0, 200.0) } {
                let b = crate::candwin::first_baseline(&lay);
                unsafe {
                    let _ = lay.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
                    let _ = lay.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, 16.5, b);
                }
                text(rt, &lay, l + 20.0, t + 100.3 - b, ink);
            }
            let label = rgba(0x8A7A2E, 1.0);
            text_on_baseline(rt, gfx, &tzk_core::charcode::display_font_line(&s.display_font), &head_f, l + 20.0, t + display_y, label);
            if let Some(fy) = fallback_y {
                text_on_baseline(rt, gfx, &tzk_core::charcode::fallback_note(&s.display_font), &head_f, l + 20.0, t + fy, rgba(0x8A4B2E, 1.0));
            }
            if let Some(hy) = heading_y {
                text_on_baseline(rt, gfx, &tzk_core::charcode::fonts_heading(&shown_text), &head_f, l + 20.0, t + hy, label);
                for (i, name) in shown_fonts.iter().enumerate() {
                    text_on_baseline(rt, gfx, &format!("・{name}"), &list_f, l + 20.0, t + item_ys[i], ink);
                }
                if let Some(my) = more_y {
                    text_on_baseline(rt, gfx, &tzk_core::charcode::more_line(more_fonts), &list_f, l + 20.0, t + my, rgba(0x807863, 1.0));
                }
            }
            for (r, label) in [(bc, "コピー"), (bn, "大付箋へ貼る")] {
                if let Some(br) = brush(rt, rgba(0xECE4BF, 1.0)) {
                    unsafe { rt.FillRoundedRectangle(&crate::candwin::rrect(r[0], r[1], r[2], r[3], 5.0), &br) };
                }
                text_in(rt, gfx, label, &btn_f, [r[0], r[1] + 1.5, r[2], r[3] + 1.5], rgba(0x2B2513, 1.0));
            }
        });
        unsafe {
            if !crate::ui::is_float_hidden(p.hwnd) {
                let _ = SetWindowPos(p.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            }
        }
    });
}

fn work_area(pt: POINT) -> RECT {
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST), &mut mi);
    }
    mi.rcWork
}

/// 意味パネルを候補ウィンドウ (画面の矩形) の右に出す。入りきらなければ左。
pub fn show_meaning(c: &Card, beside: RECT) {
    if c.rows.is_empty() {
        hide_meaning();
        return;
    }
    reset_meaning();
    draw_meaning(c, |pw, ph, dpi| {
        let sh = (SHADOW * dpi) as i32;
        let wa = work_area(POINT { x: beside.right, y: beside.top });
        let mut x = beside.right - sh * 2 + (4.0 * dpi) as i32;
        if x + pw - sh > wa.right {
            x = beside.left - pw + sh * 2 - (4.0 * dpi) as i32;
        }
        let y = beside.top.min(wa.bottom - ph + sh).max(wa.top - sh);
        (x, y)
    });
}

pub fn hide_meaning() {
    hide(Kind::Meaning);
    reset_meaning();
}

/// 送りとキーの操作を初めに戻す。
fn reset_meaning() {
    MEANING.with(|s| {
        if let Some(p) = s.borrow_mut().as_mut() {
            (p.scroll, p.focus) = (0.0, false);
        }
    });
}

/// 1文字の情報の付箋を出す。
pub fn show_sticky(s: &Sticky, beside: RECT) {
    draw_sticky(s, |pw, ph, dpi| {
        // Mac版は選んだ字の右 7pt・下 4pt に付箋の左肩を置く
        let sh = (STICKY_M * dpi) as i32;
        let (card_w, card_h) = (pw - sh * 2, ph - sh * 2);
        let wa = work_area(POINT { x: beside.left, y: beside.bottom });
        let mut cx = beside.left + (7.0 * dpi) as i32;
        if cx + card_w > wa.right {
            cx = beside.right - card_w;
        }
        let mut cy = beside.bottom - (4.0 * dpi) as i32;
        if cy + card_h > wa.bottom {
            cy = beside.top - card_h + (4.0 * dpi) as i32;
        }
        ((cx - sh).max(wa.left - sh), (cy - sh).max(wa.top - sh))
    });
}

pub fn hide_char() {
    hide(Kind::Char);
}

/// 文字コードの付箋が出ているか。
pub fn is_char_visible() -> bool {
    CHAR.with(|s| {
        s.borrow()
            .as_ref()
            .map(|p| unsafe { IsWindowVisible(p.hwnd).as_bool() } && !crate::ui::is_float_hidden(p.hwnd))
            .unwrap_or(false)
    })
}
fn hide(k: Kind) {
    slot(k).with(|s| {
        if let Some(p) = s.borrow().as_ref() {
            crate::ui::hide_float(p.hwnd);
        }
    });
}

pub fn destroy() {
    for k in [Kind::Meaning, Kind::Notice, Kind::Char] {
        slot(k).with(|s| {
            if let Some(p) = s.borrow_mut().take() {
                unsafe {
                    let _ = DestroyWindow(p.hwnd);
                }
            }
        });
    }
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONUP if MEANING.with(|s| s.borrow().as_ref().map(|p| p.hwnd == hwnd).unwrap_or(false)) => {
            open_meaning();
            LRESULT(0)
        }
        WM_MOUSEWHEEL if MEANING.with(|s| s.borrow().as_ref().map(|p| p.hwnd == hwnd).unwrap_or(false)) => {
            scroll_meaning(if (((wp.0 >> 16) & 0xffff) as i16) < 0 { 1 } else { -1 });
            LRESULT(0)
        }
        WM_LBUTTONUP if CHAR.with(|s| s.borrow().as_ref().map(|p| p.hwnd == hwnd).unwrap_or(false)) => {
            // Mac版と同じく、ボタンの上だけが効く
            let dpi = (unsafe { GetDpiForWindow(hwnd) }.max(96) as f32) / 96.0;
            let lx = (lp.0 as i32 & 0xffff) as i16 as f32 / dpi;
            let ly = ((lp.0 as i32 >> 16) & 0xffff) as i16 as f32 / dpi;
            let hit = |r: [f32; 4]| lx >= r[0] && lx <= r[2] && ly >= r[1] && ly <= r[3];
            let (sticky, bc, bn) = CHAR.with(|s| {
                s.borrow().as_ref().map(|p| (p.sticky.clone(), p.btn_copy, p.btn_notes)).unwrap_or((None, [0.0; 4], [0.0; 4]))
            });
            if let Some(st) = sticky {
                if hit(bn) {
                    crate::notes::append(&st.summary());
                } else if hit(bc) {
                    crate::ui::copy_text(&st.copy_text());
                    crate::toast::show(tzk_core::charcode::COPIED);
                }
            }
            crate::ui::hide_float(hwnd);
            LRESULT(0)
        }
        WM_TIMER | WM_LBUTTONUP => {
            let _ = KillTimer(hwnd, 1);
            crate::ui::hide_float(hwnd);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}












