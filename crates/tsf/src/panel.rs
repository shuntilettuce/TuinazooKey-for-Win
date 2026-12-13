//! 候補ウィンドウのそばに出す札: 意味パネル (候補の語の説明) と、校正の知らせ。
//!
//! 候補ウィンドウと同じ描き方 (Direct2D・角丸・影) で、フォーカスを取らない。知らせは数秒で消え、クリックでも消える。

use std::cell::RefCell;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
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
        *s.borrow_mut() = Some(Panel { hwnd, gfx, card: Card::default() });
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
    draw(c, Kind::Meaning, "クリックして辞書サイトで続きを読む", place);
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
        if kind == Kind::Char {
            // 付箋紙: 1項目に1行
            s.push_str(&c.title);
            if !c.sub.is_empty() {
                s.push('\n');
                s.push_str(&c.sub);
            }
            for (head, body) in &c.rows {
                s.push('\n');
                s.push_str(&format!("{head}: {body}"));
            }
        } else {
            s.push_str(&c.title);
            if !c.sub.is_empty() {
                s.push_str(&format!(" | {0}", c.sub));
            }
            for (head, body) in &c.rows {
                s.push_str(&format!(" | {head} {body}"));
            }
        }
        // Mac版を測った値
        const MW: f32 = 308.0;
        const MAX_H: f32 = 254.0;
        let Some((bl, bh)) = wrapped(gfx, &s, &body_f, MW - 26.0) else { return };
        let foot = gfx.layout(foot, &foot_f);
        let max_h = if kind == Kind::Char { 420.0 } else { MAX_H };
        let body_h = bh.min(max_h - 40.0);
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
            // 文字の情報は付箋紙 (Mac版と同じ黄色)。意味パネルは灰色の札
            let (paper, line, ink, sub) = match kind {
                Kind::Char => (0xfff1a9u32, 0xebd67du32, 0x4a3a1au32, 0x8a6a22u32),
                _ => (0xf6f6f6, 0xc4c4c4, 0x242424, 0x6e6e6e),
            };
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

/// 1文字の情報を出す。押すと符号位置をコピーする。
pub fn show_char(c: &Card, beside: RECT) {
    draw(c, Kind::Char, "クリックで符号位置をコピー／Ctrl+クリックで付箋へ", |pw, ph, dpi| {
        let sh = (SHADOW * dpi) as i32;
        let wa = work_area(POINT { x: beside.left, y: beside.bottom });
        let mut x = beside.left;
        if x + pw - sh > wa.right {
            x = wa.right - pw + sh;
        }
        let mut y = beside.bottom + (6.0 * dpi) as i32;
        if y + ph - sh > wa.bottom {
            y = beside.top - ph + sh * 2;
        }
        (x.max(wa.left - sh), y.max(wa.top - sh))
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
            let word = MEANING.with(|s| s.borrow().as_ref().map(|p| p.card.title.clone())).unwrap_or_default();
            let enc: String = word.bytes().map(|b| format!("%{b:02X}")).collect();
            crate::ui::open_url(&format!("https://www.weblio.jp/content/{enc}"));
            crate::ui::hide_float(hwnd);
            LRESULT(0)
        }
        WM_LBUTTONUP if CHAR.with(|s| s.borrow().as_ref().map(|p| p.hwnd == hwnd).unwrap_or(false)) => {
            // 押したら符号位置をコピーする。Ctrlを押しながらなら付箋へ送る
            use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL};
            let card = CHAR.with(|s| s.borrow().as_ref().map(|p| p.card.clone())).unwrap_or_default();
            let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) < 0 };
            if ctrl {
                crate::notes::append(&crate::charinfo::summary(&card));
            } else if !card.sub.is_empty() {
                crate::ui::copy_text(&card.sub);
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




