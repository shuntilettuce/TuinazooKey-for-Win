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

/// 文字コードの付箋の中身 (Mac版2.681の「文字コード取得」の札)。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sticky {
    pub ch: char,
    /// "E9 AC BC"
    pub utf8: String,
    /// "9B3C"
    pub utf16: String,
    /// "8B 53"。Shift_JIS に無ければ None
    pub sjis: Option<String>,
    /// この字を表示できるフォント (すべて)
    pub fonts: Vec<String>,
}

impl Sticky {
    /// "U+9B3C"
    pub fn code(&self) -> String {
        format!("U+{:04X}", self.ch as u32)
    }

    /// "U+9B3C (10進数 39740)"
    pub fn head(&self) -> String {
        format!("{}（10進数 {}）", self.code(), self.ch as u32)
    }

    /// "UTF-8: E9 AC BC / UTF-16: 9B3C / Shift_JIS: 8B 53"
    fn encodings(&self) -> String {
        let sjis = self.sjis.clone().unwrap_or_else(|| "なし".into());
        format!("UTF-8: {} / UTF-16: {} / Shift_JIS: {}", self.utf8, self.utf16, sjis)
    }

    /// 大付箋へ貼る時の文。
    pub fn summary(&self) -> String {
        let mut s = format!("{} {}", self.ch, self.head());
        s.push('\n');
        s.push_str(&self.encodings());
        s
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
        *s.borrow_mut() = Some(Panel { hwnd, gfx, card: Card::default(), sticky: None, btn_copy: [0.0; 4], btn_notes: [0.0; 4] });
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
    draw(c, Kind::Meaning, "クリックして出典のページで続きを読む", place);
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
        present(p.hwnd, gfx, x, y, pw, ph, |rt, _| unsafe {
            let (l, t) = (SHADOW, SHADOW);
            let (paper, line, ink, sub) = (0xf6f6f6u32, 0xc4c4c4u32, 0x242424u32, 0x6e6e6eu32);
            crate::candwin::card_with(rt, l, t, l + MW, t + h, 10.0, paper, line);
            rt.PushAxisAlignedClip(&crate::ui::rect(l, t + 8.0, l + MW, t + 10.0 + body_h), windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_ALIASED);
            text(rt, &bl, l + 10.0, t + 10.0, rgba(ink, 1.0));
            rt.PopAxisAlignedClip();
            // 続きがある時の送りの印
            if bh > body_h {
                if let Some(br) = brush(rt, rgba(0x000000, 0.45)) {
                    let bar = body_h * body_h / bh;
                    rt.FillRoundedRectangle(&crate::candwin::rrect(l + MW - 11.0, t + 10.0, l + MW - 6.0, t + 10.0 + bar, 2.5), &br);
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

/// Mac版2.681の「文字コード取得」の札。黄色い付箋に、字・符号位置・バイト列・
/// 表示できるフォント・2つのボタンを、撮ったままの寸法で並べる。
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
        let (Some(title_f), Some(sub_f), Some(mono_f), Some(head_f), Some(list_f), Some(btn_f)) = (
            crate::ui::text_format_weight(&gfx.dw, 44.0, DWRITE_FONT_WEIGHT_SEMI_BOLD),
            crate::ui::text_format(&gfx.dw, 14.0, false),
            crate::ui::text_format_face(&gfx.dw, mono_name, mono_size, false),
            crate::ui::text_format(&gfx.dw, 12.0, false),
            crate::ui::text_format(&gfx.dw, 12.0, false),
            crate::ui::text_format(&gfx.dw, 12.0, false),
        ) else {
            return;
        };
        // フォントの行数で高さが変わる (Mac版も一覧の下にボタンが付く)
        let lines = if s.fonts.is_empty() { 0 } else { s.fonts.len().min(3) + usize::from(s.fonts.len() > 3) };
        let btn_top = if lines == 0 { 132.5 } else { 158.0 + 20.83 * (lines as f32 - 1.0) + 16.5 };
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
        let glyph = s.ch.to_string();
        let ink = rgba(0x352913, 1.0);
        let (bc, bn) = (p.btn_copy, p.btn_notes);
        present(p.hwnd, gfx, x, y, pw, ph, |rt, _| {
            let (l, t) = (STICKY_M, STICKY_M);
            sticky_paper(rt, l, t, h);
            text_on_baseline(rt, gfx, &glyph, &title_f, l + 20.0, t + 56.5, ink);
            text_on_baseline_tracked(rt, gfx, &sub, &sub_f, l + 92.0, t + 48.5, 1.18, ink);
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
            if !s.fonts.is_empty() {
                text_on_baseline(rt, gfx, "表示できるフォント：", &head_f, l + 20.0, t + 137.0, rgba(0x8A7A2E, 1.0));
                for (i, name) in s.fonts.iter().take(3).enumerate() {
                    text_on_baseline(rt, gfx, &format!("・{name}"), &list_f, l + 20.0, t + 158.0 + 20.83 * i as f32, ink);
                }
                if s.fonts.len() > 3 {
                    let more = format!("・ほか{}フォント", s.fonts.len() - 3);
                    text_on_baseline(rt, gfx, &more, &list_f, l + 20.0, t + 158.0 + 20.83 * 3.0, rgba(0x807863, 1.0));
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
            // 意味パネルを押したら、辞書サイトで続きを読む (Mac版は「辞書」.app)
            // 語義の出典 (Wiktionary・Wikipedia) があればその記事を開く。CC BY-SAの出典をたどれるようにする
            let (word, rows) = MEANING.with(|s| s.borrow().as_ref().map(|p| (p.card.title.clone(), p.card.rows.clone()))).unwrap_or_default();
            let enc: String = word.bytes().map(|b| format!("%{b:02X}")).collect();
            let url = if rows.iter().any(|(h, _)| h == "意味（Wiktionary）") {
                format!("https://ja.wiktionary.org/wiki/{enc}")
            } else if rows.iter().any(|(h, _)| h == "意味（Wikipedia）") {
                format!("https://ja.wikipedia.org/wiki/{enc}")
            } else {
                format!("https://www.weblio.jp/content/{enc}")
            };
            crate::ui::open_url(&url);
            crate::ui::hide_float(hwnd);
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
                    crate::ui::copy_text(&st.head());
                    crate::toast::show("文字コードをコピーしました");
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












