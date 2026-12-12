//! 入力モードの印: 日本語入力を入れた・切った時に、文字のそばに塗りつぶしの印 (「つ」か「T」) を少しの間だけ出す。
//! Mac版の入力モードの表示 (main-indicator・en-indicator) を移したもの。フォーカスを取らない浮きウィンドウ。

use std::cell::RefCell;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::ui::{self, rect, Img};

const CLASS: PCWSTR = w!("TuinazookeyModeIndicator");
const SIZE: f32 = 34.0;
const SHOW_MS: u32 = 900;

struct Ind {
    hwnd: HWND,
    gfx: crate::candwin::Gfx,
    fonts: ui::Fonts,
}

thread_local! {
    static IND: RefCell<Option<Ind>> = const { RefCell::new(None) };
}

fn ensure() -> bool {
    if IND.with(|i| i.borrow().is_some()) {
        return true;
    }
    ui::register(CLASS, Some(proc_), false);
    let Some(gfx) = crate::candwin::Gfx::new() else { return false };
    let Some(fonts) = ui::fonts(&gfx.dw) else { return false };
    let Some(hwnd) = ui::create_float(CLASS) else { return false };
    IND.with(|i| *i.borrow_mut() = Some(Ind { hwnd, gfx, fonts }));
    true
}

/// 文字の位置 (画面の座標)。分からなければ、アプリのキャレット、それも無ければマウスの位置。
fn place(anchor: Option<RECT>) -> POINT {
    if let Some(r) = anchor {
        return POINT { x: r.left, y: r.bottom };
    }
    unsafe {
        let mut gi = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        if GetGUIThreadInfo(0, &mut gi).is_ok() && !gi.hwndCaret.0.is_null() {
            let mut p = POINT { x: gi.rcCaret.left, y: gi.rcCaret.bottom };
            let _ = windows::Win32::Graphics::Gdi::ClientToScreen(gi.hwndCaret, &mut p);
            return p;
        }
    }
    let c = ui::cursor();
    POINT { x: c.x + 12, y: c.y + 16 }
}

/// 印を出す。open = 日本語入力を入れた。
pub fn show(open: bool, anchor: Option<RECT>) {
    if !crate::settings::bool_of("mode_indicator", true) || !ensure() {
        return;
    }
    let p = place(anchor);
    // 色は設定の色 (朱はそのまま、藍・墨は塗り替える)
    let tint = match crate::settings::int_of("maki_theme", 0) {
        1 => 0x2e4a7d,
        2 => 0x3a3632,
        _ => 0,
    };
    IND.with(|i| {
        let g = i.borrow();
        let Some(st) = g.as_ref() else { return };
        let d = ui::dpi_of(st.hwnd);
        let (x, y) = (p.x, p.y + (6.0 * d) as i32);
        ui::show_float(st.hwnd);
        ui::float(st.hwnd, &st.gfx, &st.fonts, x, y, SIZE, SIZE, |pen| {
            let img = if open { Img::ModeJa } else { Img::ModeEn };
            pen.image(img, if open { tint } else { 0 }, rect(3.0, 3.0, SIZE - 3.0, SIZE - 3.0), 1.0);
        });
        unsafe {
            SetTimer(st.hwnd, 1, SHOW_MS, None);
        }
    });
}

pub fn destroy() {
    IND.with(|i| {
        if let Some(st) = i.borrow_mut().take() {
            unsafe {
                let _ = DestroyWindow(st.hwnd);
            }
        }
    });
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_TIMER | WM_LBUTTONUP => {
            let _ = KillTimer(hwnd, 1);
            ui::hide_float(hwnd);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
