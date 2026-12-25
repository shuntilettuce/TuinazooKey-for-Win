//! 候補ウィンドウ。Direct2DとDirectWriteで描いた半透明のウィンドウ (角丸・影・カラー絵文字)。
//!
//! ウィンドウはアプリのスレッドに作り、フォーカスを取らない。行をクリックすると `on_pick` に渡した関数を呼ぶ。

use std::cell::RefCell;
use windows::core::{w, PCWSTR};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;

use tzk_core::compose::MAYBE_NOTE;
use tzk_core::{CandKind, CandView, ListKind};

// ------------------------------------------------------------------ 色

#[derive(Clone, Copy)]
pub struct Theme {
    pub accent: u32,
    pub paper: u32,
    pub ink: u32,
    pub sub: u32,
    pub line: u32,
}

/// 朱・藍・墨。巻物のテーマと同じ番号。
pub fn theme() -> Theme {
    let accent = match crate::settings::int_of("maki_theme", 0) {
        1 => 0x2e4a7d,
        2 => 0x3a3632,
        _ => 0xe94a20,
    };
    Theme { accent, paper: 0xfffdf8, ink: 0x2b2622, sub: 0x9a8f80, line: 0xe6dccb }
}

/// 候補の選択色。設定「候補の選択色をTuinazooKeyの朱色にする」がオフならWindowsのアクセントカラー。
pub fn select_color(th: &Theme) -> u32 {
    if crate::settings::bool_of("cand_accent", true) {
        return th.accent;
    }
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let mut v: u32 = 0;
    let mut n = 4u32;
    let ok = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\DWM"), w!("AccentColor"), RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as *mut _), Some(&mut n))
    };
    if ok.is_err() {
        return th.accent;
    }
    // 値は0xAABBGGRR
    ((v & 0xff) << 16) | (v & 0xff00) | ((v >> 16) & 0xff)
}

pub fn rgba(rgb: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((rgb >> 16) & 0xff) as f32 / 255.0,
        g: ((rgb >> 8) & 0xff) as f32 / 255.0,
        b: (rgb & 0xff) as f32 / 255.0,
        a,
    }
}

// ------------------------------------------------------------------ 描画の道具

pub struct Gfx {
    pub d2d: crate::ui::Keep<ID2D1Factory>,
    pub dw: IDWriteFactory,
    pub text: IDWriteTextFormat,
    pub small: IDWriteTextFormat,
    pub num: IDWriteTextFormat,
}

impl Gfx {
    pub fn new() -> Option<Gfx> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
            let fmt = |size: f32, weight: DWRITE_FONT_WEIGHT| -> Option<IDWriteTextFormat> {
                let f = dw
                    .CreateTextFormat(w!("Yu Gothic UI"), None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("ja-jp"))
                    .ok()?;
                let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                Some(f)
            };
            Some(Gfx {
                text: fmt(18.0, DWRITE_FONT_WEIGHT_NORMAL)?,
                small: fmt(11.0, DWRITE_FONT_WEIGHT_NORMAL)?,
                num: fmt(9.0, DWRITE_FONT_WEIGHT_NORMAL)?,
                d2d: crate::ui::Keep::new(d2d),
                dw,
            })
        }
    }

    pub fn layout(&self, s: &str, f: &IDWriteTextFormat) -> Option<(IDWriteTextLayout, f32, f32)> {
        let w: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            let l = self.dw.CreateTextLayout(&w, f, 4000.0, 200.0).ok()?;
            let mut m = DWRITE_TEXT_METRICS::default();
            l.GetMetrics(&mut m).ok()?;
            Some((l, m.widthIncludingTrailingWhitespace, m.height))
        }
    }
}

/// 32bitのDIBにDirect2Dで描いて、UpdateLayeredWindowでウィンドウに出す。
pub fn present(hwnd: HWND, gfx: &Gfx, x: i32, y: i32, w: i32, h: i32, draw: impl FnOnce(&ID2D1DCRenderTarget, f32)) {
    unsafe {
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(screen);
        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let Ok(bmp) = CreateDIBSection(screen, &bi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(mem);
            ReleaseDC(None, screen);
            return;
        };
        let old = SelectObject(mem, bmp);
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: crate::ui::target_type(),
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        if let Ok(rt) = gfx.d2d.CreateDCRenderTarget(&props) {
            let rc = RECT { left: 0, top: 0, right: w, bottom: h };
            if rt.BindDC(mem, &rc).is_ok() {
                rt.BeginDraw();
                rt.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
                let dpi = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
                rt.SetTransform(&Matrix3x2 { M11: dpi, M12: 0.0, M21: 0.0, M22: dpi, M31: 0.0, M32: 0.0 });
                rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                draw(&rt, dpi);
                let _ = rt.EndDraw(None, None);
            }
        }
        snapshot(hwnd, bits as *const u8, w, h);
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        let pt = POINT { x, y };
        let size = SIZE { cx: w, cy: h };
        let src = POINT { x: 0, y: 0 };
        let _ = UpdateLayeredWindow(hwnd, screen, Some(&pt), Some(&size), mem, Some(&src), COLORREF(0), Some(&blend), ULW_ALPHA);
        SelectObject(mem, old);
        let _ = DeleteObject(bmp);
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
    }
}

pub fn rrect(l: f32, t: f32, r: f32, b: f32, rad: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: l, top: t, right: r, bottom: b }, radiusX: rad, radiusY: rad }
}

pub fn brush(rt: &ID2D1DCRenderTarget, c: D2D1_COLOR_F) -> Option<ID2D1SolidColorBrush> {
    unsafe { rt.CreateSolidColorBrush(&c, None).ok() }
}

/// 影 (下に少しずらした半透明の角丸を重ねる) と紙の面。
pub fn card(rt: &ID2D1DCRenderTarget, th: &Theme, l: f32, t: f32, r: f32, b: f32) {
    card_with(rt, l, t, r, b, 10.0, th.paper, th.line);
}

/// 影付きのカード。radius = 角の丸み、fill = 地の色、line = 縁の色。
pub fn card_with(rt: &ID2D1DCRenderTarget, l: f32, t: f32, r: f32, b: f32, radius: f32, fill: u32, line: u32) {
    unsafe {
        for i in 0..6 {
            let g = 6.0 - i as f32;
            if let Some(br) = brush(rt, rgba(0x000000, 0.018 + 0.006 * i as f32)) {
                rt.FillRoundedRectangle(&rrect(l - g + 2.0, t - g + 4.0, r + g - 2.0, b + g + 2.0, radius + g), &br);
            }
        }
        if let Some(br) = brush(rt, rgba(fill, 1.0)) {
            rt.FillRoundedRectangle(&rrect(l, t, r, b, radius), &br);
        }
        if let Some(br) = brush(rt, rgba(line, 1.0)) {
            rt.DrawRoundedRectangle(&rrect(l + 0.5, t + 0.5, r - 0.5, b - 0.5, radius), &br, 1.0, None);
        }
    }
}

/// 1行目の下の線 (baseline) が、字の枠の上から何DIPか。
pub fn first_baseline(l: &IDWriteTextLayout) -> f32 {
    let mut m = [DWRITE_LINE_METRICS::default(); 1];
    let mut n = 0u32;
    unsafe {
        let _ = l.GetLineMetrics(Some(&mut m), &mut n);
    }
    m[0].baseline
}

pub fn text(rt: &ID2D1DCRenderTarget, l: &IDWriteTextLayout, x: f32, y: f32, c: D2D1_COLOR_F) {
    if let Some(br) = brush(rt, c) {
        unsafe {
            rt.DrawTextLayout(D2D_POINT_2F { x, y }, l, &br, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
        }
    }
}

// ------------------------------------------------------------------ 候補ウィンドウ

const SHADOW: f32 = 10.0;
// 以下はMac版の候補ウインドウをmacOS 13で写して測った値 (docs/mac-ref/cand-textedit.png、MAC-DESIGN.md)
const ROW: f32 = 32.0;
/// 下の帯 (順位の案内)
const FOOT: f32 = 20.0;
/// 縁の内側から1行目まで
const PAD: f32 = 1.0;
const MAC_RADIUS: f32 = 16.0;
const MAC_BG: u32 = 0xf6f6f6;
const MAC_LINE: u32 = 0xc4c4c4;
/// 番号と下の帯の字 (macOSのsecondaryLabelColorを明るい地に置いた色)
const MAC_SECONDARY: u32 = 0x7b7b7b;
/// 候補の字
const MAC_INK: u32 = 0x4d4d4d;
/// 右の印 (異体字・旧字体 など。systemGray)
const MAC_NOTE: u32 = 0x8e8e93;
/// 異体字・旧字体で替えた字
const MAC_VARIANT: u32 = 0x3357c7;
/// シソーラスの候補の字 (Mac版の画面で測った値)
const MAC_THESAURUS: u32 = 0xd0602f;
/// 右のスクロールの帯の幅 (縁の線を含む)
const SCROLLER: f32 = 11.0;
/// 声の1段目の行の「›」に空ける幅
const MORE: f32 = 14.0;
const FOOT_HINT: &str = "Ctrl+Shift+↑↓：この候補の順位を調整";
const FOOT_LEARNED: &str = "Ctrl+Delete：学習語を削除";

struct Win {
    hwnd: HWND,
    gfx: Gfx,
    view: CandView,
    /// 文字の位置 (画面の座標)。ウィンドウはこの下に出す
    anchor: RECT,
    hover: Option<usize>,
    /// 最後に中身を出した時
    shown: std::time::Instant,
    /// 今のウィンドウの大きさ (DIP)
    size: (f32, f32),
    /// 今のウィンドウの画面の矩形 (影を除く)
    screen: RECT,
    on_pick: Option<Box<dyn Fn(usize)>>,
    /// ホイールで頁を送る (true = 次の頁)。変換の候補の時だけ
    on_page: Option<Box<dyn Fn(bool)>>,
}

/// i番目の候補を選ぶ (クリックと試験から)。
fn pick_now(i: usize) {
    // 選んだ後にウィンドウが作り直されることがあるので、関数を取り出してから呼ぶ
    let f = WIN.with(|w| w.borrow_mut().as_mut().and_then(|win| win.on_pick.take()));
    if let Some(f) = f {
        f(i);
    }
}

/// 試験用: 候補をクリックしたことにする。
pub fn test_pick(i: usize) {
    pick_now(i);
}

/// ホイールで頁を送る時の関数 (showの後に呼ぶ。showは消す)。
pub fn set_on_page(f: Box<dyn Fn(bool)>) {
    WIN.with(|w| {
        if let Some(win) = w.borrow_mut().as_mut() {
            win.on_page = Some(f);
        }
    });
}

thread_local! {
    static VERTICAL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// 未確定文字列が縦書きか (縦書きなら、候補ウィンドウを列の横に出す)。
pub fn set_vertical(v: bool) {
    VERTICAL.with(|c| c.set(v));
}

/// 候補の上で止まってから意味パネルを出すまで (ms)。
const REST_MS: u32 = 350;
const TIMER_REST: usize = 7;
/// 続きの予測が無くなってから、前の予測を残しておく時間 (本家と同じ1秒。最後に出した時から数える)
const LINGER_MS: u128 = 1000;
const TIMER_LINGER: usize = 8;

thread_local! {
    static WIN: RefCell<Option<Win>> = const { RefCell::new(None) };
}

fn class() -> PCWSTR {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc_),
            hInstance: GetModuleHandleW(None).unwrap_or_default().into(),
            lpszClassName: w!("TuinazookeyCandidates"),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&wc);
    });
    w!("TuinazookeyCandidates")
}

fn ensure() -> bool {
    WIN.with(|w| {
        if w.borrow().is_some() {
            return true;
        }
        let Some(gfx) = Gfx::new() else { return false };
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class(),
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
        *w.borrow_mut() = Some(Win {
            hwnd,
            gfx,
            view: CandView::default(),
            anchor: RECT::default(),
            hover: None,
            shown: std::time::Instant::now(),
            size: (0.0, 0.0),
            screen: RECT::default(),
            on_pick: None,
            on_page: None,
        });
        true
    })
}

/// 候補の一覧を出す。anchor = いま選んでいる文節の文字の矩形 (画面の座標)。
pub fn show(view: &CandView, anchor: RECT, on_pick: Box<dyn Fn(usize)>) {
    if view.items.is_empty() || !ensure() {
        hide();
        return;
    }
    let (moved, same) = WIN.with(|w| {
        let mut g = w.borrow_mut();
        let win = g.as_mut().unwrap();
        // 打ちかけの英字が増えただけなら、予測の中身も場所も変わらない。描き直しを省く
        let old = win.anchor;
        let same = view.kind == ListKind::Predict && win.view == *view && win.hover.is_none() && unsafe { IsWindowVisible(win.hwnd).as_bool() };
        let before = win.view.items.get(win.view.sel).map(|c| c.text.clone());
        if win.view != *view {
            win.hover = None;
        }
        win.view = view.clone();
        win.shown = std::time::Instant::now();
        unsafe {
            let _ = KillTimer(win.hwnd, TIMER_LINGER);
        }
        if anchor.right > anchor.left || anchor.bottom > anchor.top {
            win.anchor = anchor;
        }
        win.on_pick = Some(on_pick);
        win.on_page = None;
        if !HOLD.get() {
            crate::ui::show_float(win.hwnd);
        }
        let now = view.items.get(view.sel).map(|c| c.text.clone());
        // 予測を選んでいる間は、まだ打っている途中なので意味パネルを出さない
        ((before != now).then_some(win.hwnd), same && old == win.anchor)
    });
    if !same {
        redraw();
    }
    // 選んだ候補が変わったら、意味パネルを消して、止まるのを待つ
    if let Some(hwnd) = moved {
        crate::panel::hide_meaning();
        if view.kind != ListKind::Predict && crate::settings::bool_of("show_meaning", true) {
            unsafe {
                SetTimer(hwnd, TIMER_REST, REST_MS, None);
            }
        }
    }
}

/// 打っている間の予測が無くなった。1字ごとにちらつかないよう、最後に出してから1秒は残す。
/// 予測を選んでいた時や、ほかの一覧が出ている時はすぐ消す。
pub fn linger() {
    let left = WIN.with(|w| {
        let g = w.borrow();
        let win = g.as_ref()?;
        let auto = win.view.kind == ListKind::Predict && win.view.sel >= win.view.items.len();
        let left = LINGER_MS.checked_sub(win.shown.elapsed().as_millis()).filter(|x| *x > 0)?;
        (auto && unsafe { IsWindowVisible(win.hwnd).as_bool() }).then_some((win.hwnd, left as u32))
    });
    match left {
        Some((hwnd, ms)) => unsafe {
            SetTimer(hwnd, TIMER_LINGER, ms, None);
        },
        None => hide(),
    }
}

pub fn hide() {
    HOLD.set(false);
    WIN.with(|w| {
        if let Some(win) = w.borrow().as_ref() {
            unsafe {
                let _ = KillTimer(win.hwnd, TIMER_REST);
                let _ = KillTimer(win.hwnd, TIMER_LINGER);
            }
            crate::ui::hide_float(win.hwnd);
        }
    });
    crate::panel::hide_meaning();
}

/// いま選んでいる候補の意味パネルを出す。
fn show_meaning_now() {
    let got = WIN.with(|w| {
        let g = w.borrow();
        let win = g.as_ref()?;
        if !unsafe { IsWindowVisible(win.hwnd).as_bool() } {
            return None;
        }
        let it = win.view.items.get(win.view.sel)?;
        if it.kind != CandKind::Normal {
            return None;
        }
        // 見出しが読み (かな) の時だけ読みとして使う
        let reading = if win.view.title.chars().all(tzk_core::text::is_kana) { win.view.title.clone() } else { String::new() };
        Some((it.text.clone(), reading, it.note.clone(), win.screen))
    });
    let Some((word, reading, note, rect)) = got else { return };
    let m = tzk_core::meaning::lookup(crate::shared::data(), &word, &reading, &note, &crate::recognize::stroke_count);
    let card = crate::panel::Card { title: m.word.clone(), sub: m.reading.clone(), rows: m.sections };
    crate::panel::show_meaning(&card, rect);
}

pub fn destroy() {
    WIN.with(|w| {
        if let Some(win) = w.borrow_mut().take() {
            unsafe {
                let _ = DestroyWindow(win.hwnd);
            }
        }
    });
}

fn page_of(v: &CandView) -> (usize, usize) {
    let ps = v.page_size.max(1);
    let start = v.top.min(v.items.len().saturating_sub(1));
    (start, (start + ps).min(v.items.len()))
}

fn redraw() {
    WIN.with(|w| {
        let mut g = w.borrow_mut();
        let Some(win) = g.as_mut() else { return };
        let th = theme();
        let v = &win.view;
        let (start, end) = page_of(v);
        let gfx = &win.gfx;
        // 大きさを測る。幅は候補全体 (先頭100個) から決める: Mac版と同じく、送ってもウィンドウの幅が変わらない
        let mut rows = Vec::new();
        let mut text_w: f32 = 0.0;
        let mut note_w: f32 = 0.0;
        for (i, it) in v.items.iter().enumerate().take(100.max(end)) {
            let visible = i >= start && i < end;
            if !visible && i >= 100 {
                continue;
            }
            let header = it.kind == CandKind::Header;
            let t = if header { gfx.layout(&it.text, &gfx.small) } else { gfx.layout(&it.text, &gfx.text) };
            let mark = if header { Mark::None } else { row_mark(it, v.kind) };
            let plain_note = matches!(mark, Mark::Note(_));
            let n = match &mark {
                Mark::None => None,
                Mark::Note(s) => gfx.layout(s, &gfx.small),
                Mark::Badge(s) => gfx.layout(s, &gfx.num),
            };
            if let Some((_, tw, _)) = &t {
                text_w = text_w.max(*tw);
            }
            if let Some((_, nw, _)) = &n {
                note_w = note_w.max(nw.min(220.0) + if v.grouped && plain_note { 10.0 } else { 0.0 });
            }
            if visible {
                rows.push((i, t, n, matches!(mark, Mark::Badge(_))));
            }
        }
        // 学習した語を選んでいる時は、消し方の案内 (Mac版と同じ)
        let foot = match v.items.get(v.sel) {
            _ if !v.foot.is_empty() => v.foot.clone(),
            Some(c) if c.kind == CandKind::Folder => "Enter／→／↓：フォルダを開く".into(),
            Some(c) if c.kind == CandKind::CloseFolder => "Enter／Esc／←：フォルダを閉じる".into(),
            Some(c) if c.kind == CandKind::Rewrite => "Enter：書き換えする".into(),
            // 再変換した文では、どの行でも言い換え案を出せる
            Some(_) if v.items.iter().any(|c| c.kind == CandKind::Rewrite) => "Ctrl+Shift+5：言い換え案".into(),
            Some(c) if c.learned => FOOT_LEARNED.into(),
            Some(c) if c.note == MAYBE_NOTE && c.fixed.is_empty() => "もしかして：打ち間違いを直した候補です".into(),
            Some(c) if c.note == MAYBE_NOTE => format!("もしかして：『{}』の変換候補です", c.fixed),
            Some(c) if c.rank != 0 => format!("Ctrl+Shift+↑↓：順位を調整（現在 {}）", tzk_core::compose::rank_mark(c.rank)),
            _ => FOOT_HINT.into(),
        };
        // 予測のウィンドウは、番号も下の帯も無い (本家と同じ)
        let predict = v.kind == ListKind::Predict;
        let hint = if predict { None } else { gfx.layout(&foot, &gfx.small) };
        let (foot_h, text_x) = if predict { (0.0, 33.0) } else { (FOOT, 23.0) };
        let scroll = v.items.len() > v.page_size.max(1);
        // 声の1段目の行は、右端に「›」を付ける (Enterで2段目が開く)
        let more_w = if v.kind == ListKind::Heard { MORE } else { 0.0 };
        let foot_w = hint.as_ref().map(|t| t.1).unwrap_or(0.0) + 22.0;
        let inner_w = if predict {
            (text_x + text_w + 30.0).clamp(95.0, 620.0)
        } else {
            (text_x + text_w + if note_w > 0.0 { 24.0 + note_w } else { 0.0 } + more_w + 8.0 + if scroll { SCROLLER } else { 0.0 }).max(foot_w).clamp(150.0, 620.0)
        };
        let inner_h = 1.0 + PAD + ROW * rows.len() as f32 + foot_h + 1.0;
        let (cw, ch) = (inner_w + SHADOW * 2.0, inner_h + SHADOW * 2.0);
        win.size = (cw, ch);
        let dpi = unsafe { GetDpiForWindow(win.hwnd).max(96) } as f32 / 96.0;
        let (pw, ph) = ((cw * dpi).ceil() as i32, (ch * dpi).ceil() as i32);
        // 置き場所: 文字の下。画面の下にはみ出すなら上
        let a = win.anchor;
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        unsafe {
            let mon = MonitorFromPoint(POINT { x: a.left, y: a.bottom }, MONITOR_DEFAULTTONEAREST);
            let _ = GetMonitorInfoW(mon, &mut mi);
        }
        let wa = mi.rcWork;
        let sh = (SHADOW * dpi) as i32;
        // Mac版: ウィンドウの左端を文字の左端に、上端を行の下から24下に置く
        let mut x = a.left - sh;
        let mut y = a.bottom + (24.0 * dpi) as i32 - sh;
        if VERTICAL.with(|c| c.get()) {
            // 縦書き: 列の左 (次の行の側) に、文字の上端にそろえて出す。設定で右にも
            let gap = (4.0 * dpi) as i32;
            let right = crate::settings::bool_of("vertical_cands_right", true);
            x = if right { a.right + gap - sh } else { a.left - gap - pw + sh };
            if !right && x + sh < wa.left {
                x = a.right + gap - sh;
            } else if right && x + pw - sh > wa.right {
                x = a.left - gap - pw + sh;
            }
            y = (a.top - sh).min(wa.bottom - ph + sh);
        } else if y + ph - sh > wa.bottom {
            y = a.top - ph + sh - (2.0 * dpi) as i32;
        }
        x = x.min(wa.right - pw + sh).max(wa.left - sh);
        if std::env::var_os("TZK_SNAP_DIR").is_some() {
            // 試験中は画面の外に出す (使っている人の画面に出さない)
            x = -32000;
            y = -32000;
        }
        win.screen = RECT { left: x + sh, top: y + sh, right: x + pw - sh, bottom: y + ph - sh };
        let hover = win.hover;
        let sel = v.sel;
        present(win.hwnd, gfx, x, y, pw, ph, |rt, _| unsafe {
            let (l, t, r, b) = (SHADOW, SHADOW, SHADOW + inner_w, SHADOW + inner_h);
            // Mac版の候補ウインドウ: 角の丸み16、地はmacOSのウィンドウの地 (windowBackground) に近い明るい灰色
            card_with(rt, l, t, r, b, MAC_RADIUS, MAC_BG, MAC_LINE);
            // 行の並ぶ所: 縁の1の内側。右にスクロールの帯
            let rows_top = t + 1.0 + PAD - 1.0;
            let list_r = if scroll { r - 1.0 - SCROLLER } else { r - 1.0 };
            let (sel_l, sel_r) = (l + 5.0, list_r - 4.0);
            let variants = &crate::shared::data().variant_chars;
            for (k, (i, tl, nl, badge)) in rows.iter().enumerate() {
                let y0 = rows_top + ROW * k as f32;
                let item = &v.items[*i];
                let white = rgba(0xffffff, 1.0);
                if item.kind == CandKind::Header {
                    // 選べない見出し行: 辞書名を小さく出す
                    if let Some((hl, _, hh)) = tl {
                        let ty = y0 + (ROW - *hh) / 2.0;
                        text(rt, hl, l + 15.0, ty, rgba(MAC_SECONDARY, 1.0));
                    }
                    continue;
                }
                let selected = *i == sel;
                if selected {
                    if let Some(br) = brush(rt, rgba(select_color(&th), 1.0)) {
                        rt.FillRoundedRectangle(&rrect(sel_l, y0 + 1.0, sel_r, y0 + ROW - 1.0, 6.0), &br);
                    }
                } else if hover == Some(*i) {
                    if let Some(br) = brush(rt, rgba(select_color(&th), 0.10)) {
                        rt.FillRoundedRectangle(&rrect(sel_l, y0 + 1.0, sel_r, y0 + ROW - 1.0, 6.0), &br);
                    }
                }
                // 候補の字。下の線 (baseline) を行の中ほどにそろえ、番号も同じ線に乗せる
                let mut base = y0 + ROW / 2.0 + 6.0;
                if let Some((tl, _, _)) = tl {
                    let asc = first_baseline(tl);
                    let ty = y0 + ROW / 2.0 + 5.5 - asc;
                    base = ty + asc;
                    if item.note == tzk_core::compose::VARIANT_NOTE && !selected {
                        // 替えた字を青く (Mac版と同じ)
                        if let Some(blue) = brush(rt, rgba(MAC_VARIANT, 1.0)) {
                            let mut at = 0u32;
                            for ch in item.text.chars() {
                                let n = ch.len_utf16() as u32;
                                if variants.contains(&ch) {
                                    let _ = tl.SetDrawingEffect(&blue, DWRITE_TEXT_RANGE { startPosition: at, length: n });
                                }
                                at += n;
                            }
                        }
                    }
                    text(rt, tl, l + text_x, ty, if selected { white } else if item.note == tzk_core::compose::THESAURUS_NOTE { rgba(MAC_THESAURUS, 1.0) } else { rgba(MAC_INK, 1.0) });
                }
                if predict {
                    // 本家の「→|」の印 (arrow.forward.to.line.compact)
                    if let Some(br) = brush(rt, if selected { white } else { rgba(MAC_SECONDARY, 1.0) }) {
                        let (x, y) = (l + 13.0, y0 + ROW / 2.0);
                        for (x0, y0, x1, y1) in [(0.0, 0.0, 7.5, 0.0), (4.6, -2.9, 7.5, 0.0), (4.6, 2.9, 7.5, 0.0), (10.0, -4.5, 10.0, 4.5)] {
                            rt.DrawLine(D2D_POINT_2F { x: x + x0, y: y + y0 }, D2D_POINT_2F { x: x + x1, y: y + y1 }, &br, 1.3, None);
                        }
                    }
                }
                // 番号は見出し行を数えず、選べる候補だけに振る
                let num = v.items[start..*i].iter().filter(|c| c.kind != CandKind::Header).count() + 1;
                if let Some((nl, _, _)) = if predict { None } else { gfx.layout(&format!("{}.", num), &gfx.num) } {
                    let asc = first_baseline(&nl);
                    text(rt, &nl, l + 9.0, base - asc - 1.0, if selected { rgba(0xffffff, 0.9) } else { rgba(MAC_SECONDARY, 1.0) });
                }
                if more_w > 0.0 {
                    if let Some(br) = brush(rt, if selected { white } else { rgba(MAC_SECONDARY, 1.0) }) {
                        let (x, y) = (sel_r - 8.0, y0 + ROW / 2.0);
                        for dy in [-3.8, 3.8] {
                            rt.DrawLine(D2D_POINT_2F { x: x - 3.8, y: y + dy }, D2D_POINT_2F { x, y }, &br, 1.4, None);
                        }
                    }
                }
                if *badge {
                    // Mac版: 注釈の無い候補の、学習・半角・順位・打ち間違いの直しは、朱の薄い地に朱の字の札
                    if let Some((bl, bw, bh)) = nl {
                        let (br_, cy) = (sel_r - more_w - 6.0, y0 + ROW / 2.0 - 0.5);
                        let pill = D2D_RECT_F { left: br_ - bw - 8.0, top: cy - 6.5, right: br_, bottom: cy + 6.5 };
                        if let Some(b) = brush(rt, if selected { rgba(0xffffff, 0.25) } else { rgba(select_color(&th), 0.15) }) {
                            rt.FillRoundedRectangle(&rrect(pill.left, pill.top, pill.right, pill.bottom, 2.0), &b);
                        }
                        text(rt, bl, pill.left + 4.0, cy - bh / 2.0, if selected { white } else { rgba(select_color(&th), 1.0) });
                    }
                } else if let Some((nl, nw, nh)) = nl {
                    if v.grouped {
                        // 注釈は角丸の背景つきの小さな札 (チップ) で出す
                        let pad = 10.0;
                        let bw = nw.min(220.0) + pad;
                        let nx = sel_r - more_w - 6.0 - bw;
                        let cy = y0 + ROW / 2.0 - 0.5;
                        let bh = 15.0;
                        if let Some(b) = brush(rt, if selected { rgba(0xffffff, 0.22) } else { rgba(0x000000, 0.07) }) {
                            rt.FillRoundedRectangle(&rrect(nx, cy - bh / 2.0, nx + bw, cy + bh / 2.0, 5.0), &b);
                        }
                        rt.PushAxisAlignedClip(&D2D_RECT_F { left: nx, top: y0, right: sel_r - more_w - 2.0, bottom: y0 + ROW }, D2D1_ANTIALIAS_MODE_ALIASED);
                        text(rt, nl, nx + pad / 2.0, cy - nh / 2.0, if selected { white } else { rgba(0x5f5f63, 1.0) });
                        rt.PopAxisAlignedClip();
                    } else {
                        let nx = sel_r - more_w - 4.0 - nw.min(220.0);
                        let asc = first_baseline(nl);
                        rt.PushAxisAlignedClip(&D2D_RECT_F { left: nx, top: y0, right: sel_r - more_w - 2.0, bottom: y0 + ROW }, D2D1_ANTIALIAS_MODE_ALIASED);
                        text(rt, nl, nx, base - asc - 1.0, if selected { white } else { rgba(MAC_NOTE, 1.0) });
                        rt.PopAxisAlignedClip();
                    }
                }
            }
            if scroll {
                // スクロールの帯 (macOSの、マウスでつないだ時の形): 縁の線・地・つまみ
                let sx = list_r;
                let rows_b = rows_top + ROW * rows.len() as f32;
                if let Some(br) = brush(rt, rgba(0xfafafa, 1.0)) {
                    rt.FillRectangle(&D2D_RECT_F { left: sx, top: rows_top, right: r - 1.0, bottom: rows_b }, &br);
                }
                if let Some(br) = brush(rt, rgba(0xe8e8e8, 1.0)) {
                    rt.FillRectangle(&D2D_RECT_F { left: sx, top: rows_top, right: sx + 1.0, bottom: rows_b }, &br);
                }
                let n = v.items.len() as f32;
                let track = rows_b - rows_top - 4.0;
                let len = (track * rows.len() as f32 / n).max(14.0);
                let ty = rows_top + 2.0 + (track - len) * (start as f32 / (n - rows.len() as f32).max(1.0));
                if let Some(br) = brush(rt, rgba(0xc2c2c2, 1.0)) {
                    rt.FillRoundedRectangle(&rrect(sx + 3.0, ty, sx + 9.0, ty + len, 3.0), &br);
                }
            }
            // 下の帯: 順位の上げ下げの案内 (Mac版と同じ)
            let fy = b - 1.0 - FOOT;
            if let Some((hl, _, h)) = &hint {
                rt.PushAxisAlignedClip(&D2D_RECT_F { left: l + 1.0, top: fy, right: r - 1.0, bottom: b }, D2D1_ANTIALIAS_MODE_ALIASED);
                text(rt, hl, l + 11.0, fy + (FOOT - h) / 2.0, rgba(MAC_SECONDARY, 1.0));
                rt.PopAxisAlignedClip();
            }
        });
        unsafe {
            if !crate::ui::is_float_hidden(win.hwnd) {
                let _ = SetWindowPos(win.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            }
        }
    });
}

fn row_at(lp: LPARAM) -> Option<usize> {
    let x = (lp.0 & 0xffff) as i16 as f32;
    let y = ((lp.0 >> 16) & 0xffff) as i16 as f32;
    WIN.with(|w| {
        let g = w.borrow();
        let win = g.as_ref()?;
        let dpi = unsafe { GetDpiForWindow(win.hwnd).max(96) } as f32 / 96.0;
        let (x, y) = (x / dpi, y / dpi);
        if x < SHADOW || x > win.size.0 - SHADOW {
            return None;
        }
        let k = ((y - SHADOW - PAD) / ROW).floor();
        if k < 0.0 {
            return None;
        }
        let (start, end) = page_of(&win.view);
        let i = start + k as usize;
        if !(i < end) || win.view.items.get(i).map(|c| c.kind == CandKind::Header).unwrap_or(true) {
            return None;
        }
        Some(i)
    })
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_TIMER if wp.0 == TIMER_REST => {
            let _ = KillTimer(hwnd, TIMER_REST);
            show_meaning_now();
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_LINGER => {
            hide();
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let i = row_at(lp);
            let changed = WIN.with(|w| {
                let mut g = w.borrow_mut();
                let win = g.as_mut()?;
                (win.hover != i).then(|| win.hover = i)
            });
            if changed.is_some() {
                redraw();
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if let Some(i) = row_at(lp) {
                pick_now(i);
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            // ホイールで頁を送る
            let down = (((wp.0 >> 16) & 0xffff) as i16) < 0;
            let f = WIN.with(|w| w.borrow_mut().as_mut().and_then(|win| win.on_page.take()));
            if let Some(f) = f {
                f(down);
                WIN.with(|w| {
                    if let Some(win) = w.borrow_mut().as_mut() {
                        if win.on_page.is_none() {
                            win.on_page = Some(f);
                        }
                    }
                });
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}


/// 試験用: TZK_SNAP_DIRがあれば、描いた絵をBMPに書き出す (画面を撮らずに見た目を確かめる)。
fn snapshot(hwnd: HWND, bits: *const u8, w: i32, h: i32) {
    if std::env::var_os("TZK_SNAP_DIR").is_none() {
        return;
    }
    let name = unsafe {
        let mut buf = [0u16; 64];
        let n = GetClassNameW(hwnd, &mut buf);
        String::from_utf16_lossy(&buf[..n as usize])
    };
    let n = (w * h * 4) as usize;
    let px = unsafe { std::slice::from_raw_parts(bits, n) };
    // 乗算済みの α を戻す
    let mut straight = Vec::with_capacity(n);
    for c in px.chunks_exact(4) {
        let a = c[3] as u32;
        if a == 0 {
            straight.extend_from_slice(&[0, 0, 0, 0]);
        } else {
            straight.extend_from_slice(&[(c[0] as u32 * 255 / a) as u8, (c[1] as u32 * 255 / a) as u8, (c[2] as u32 * 255 / a) as u8, a as u8]);
        }
    }
    write_bmp(&name, &straight, w, h);
}

/// 試験用: BGRA (乗算していない α) の絵をTZK_SNAP_DIRに「名前_番号.bmp」で書く。
pub fn write_bmp(name: &str, px: &[u8], w: i32, h: i32) {
    let Some(dir) = std::env::var_os("TZK_SNAP_DIR") else { return };
    let n = (w * h * 4) as usize;
    let mut f = Vec::with_capacity(n + 122);
    let size = (n + 122) as u32;
    f.extend_from_slice(b"BM");
    f.extend_from_slice(&size.to_le_bytes());
    f.extend_from_slice(&0u32.to_le_bytes());
    f.extend_from_slice(&122u32.to_le_bytes());
    // BITMAPV4HEADER (α つき)
    f.extend_from_slice(&108u32.to_le_bytes());
    f.extend_from_slice(&w.to_le_bytes());
    f.extend_from_slice(&(-h).to_le_bytes());
    f.extend_from_slice(&1u16.to_le_bytes());
    f.extend_from_slice(&32u16.to_le_bytes());
    f.extend_from_slice(&3u32.to_le_bytes());
    f.extend_from_slice(&(n as u32).to_le_bytes());
    f.extend_from_slice(&[0u8; 8]);
    f.extend_from_slice(&[0u8; 8]);
    for m in [0x00ff0000u32, 0x0000ff00, 0x000000ff, 0xff000000] {
        f.extend_from_slice(&m.to_le_bytes());
    }
    f.extend_from_slice(b"BGRs");
    f.extend_from_slice(&[0u8; 48]);
    f.extend_from_slice(&px[..n]);
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let k = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let _ = std::fs::write(std::path::Path::new(&dir).join(format!("{name}_{k:03}.bmp")), f);
}

/// 行の右に出す字。
#[derive(Debug, PartialEq)]
enum Mark {
    None,
    /// 灰色の字: 「日付 ・ 半角」「カタカナ ・ ▼」
    Note(String),
    /// 朱の札: 「学習」「半角」「学習・▲▲」「もしかして」
    Badge(String),
}

/// 注釈に、学習・半角と全角・順位・打ち間違いの直しの印を、この順に続ける (本家2.797と同じ)。
/// 注釈がある候補は灰色の字、無い候補は朱の札になる。
fn row_mark(c: &tzk_core::Cand, kind: ListKind) -> Mark {
    if kind == ListKind::Predict {
        return Mark::None;
    }
    let maybe = c.note == MAYBE_NOTE;
    let mut tags: Vec<String> = Vec::new();
    if c.learned {
        tags.push("学習".into());
    }
    if matches!(kind, ListKind::Convert | ListKind::Heard) && c.kind == CandKind::Normal && !c.text.is_empty() {
        if c.text.chars().all(|x| x.is_ascii_graphic()) {
            tags.push("半角".into());
        } else if c.text.chars().all(|x| ('\u{ff01}'..='\u{ff5e}').contains(&x)) {
            tags.push("全角".into());
        }
    }
    if c.rank != 0 {
        tags.push(tzk_core::compose::rank_mark(c.rank));
    }
    if maybe {
        tags.push(c.note.clone());
    }
    if c.note.is_empty() || maybe {
        return if tags.is_empty() { Mark::None } else { Mark::Badge(tags.join("・")) };
    }
    tags.insert(0, c.note.clone());
    Mark::Note(tags.join(" ・ "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tzk_core::Cand;

    #[test]
    fn marks_like_mac() {
        let c = |text: &str, note: &str, learned: bool, rank: i32| Cand { text: text.into(), note: note.into(), learned, rank, ..Cand::default() };
        let m = |c: Cand| row_mark(&c, ListKind::Convert);
        assert_eq!(m(c("2026/12/24", "日付", false, 0)), Mark::Note("日付 ・ 半角".into()));
        assert_eq!(m(c("ネコ", "カタカナ", false, -1)), Mark::Note("カタカナ ・ ▼".into()));
        assert_eq!(m(c("neko", "英数", false, 0)), Mark::Note("英数 ・ 半角".into()));
        assert_eq!(m(c("ＮＥＫＯ", "英数", false, 0)), Mark::Note("英数 ・ 全角".into()));
        assert_eq!(m(c("10", "", false, 0)), Mark::Badge("半角".into()));
        assert_eq!(m(c("猫", "", true, 1)), Mark::Badge("学習・▲".into()));
        assert_eq!(m(c("シミュレーション", "もしかして", false, 0)), Mark::Badge("もしかして".into()));
        assert_eq!(m(c("猫", "", false, 0)), Mark::None);
        assert_eq!(m(c("Hello World", "", false, 0)), Mark::None);
        assert_eq!(row_mark(&c("neko", "学習", true, 1), ListKind::Predict), Mark::None);
        assert_eq!(row_mark(&c("neko", "半角", false, 0), ListKind::Tools), Mark::Note("半角".into()));
    }
}

/// 出している候補ウィンドウを、新しい文字の位置に動かす (位置を取り直せた時)。
pub fn move_to(anchor: RECT) {
    let shown = WIN.with(|w| {
        let mut g = w.borrow_mut();
        match g.as_mut() {
            Some(win) if anchor.right > anchor.left || anchor.bottom > anchor.top => {
                win.anchor = anchor;
                unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(win.hwnd).as_bool() }
            }
            _ => false,
        }
    });
    if HOLD.get() {
        reveal();
    } else if shown {
        redraw();
    }
}

thread_local! {
    /// 文字の位置が取れるまで、候補ウィンドウを出さずに待っている
    static HOLD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// 位置が取れるまで出さない (true) / 待つのをやめる (false)。
pub fn hold(on: bool) {
    HOLD.set(on);
}

/// 待っていた候補ウィンドウを、いまの位置で出す。
pub fn reveal() {
    if !HOLD.replace(false) {
        return;
    }
    let h = WIN.with(|w| w.borrow().as_ref().filter(|win| !win.view.items.is_empty()).map(|win| win.hwnd));
    if let Some(h) = h {
        crate::ui::show_float(h);
        redraw();
    }
}
