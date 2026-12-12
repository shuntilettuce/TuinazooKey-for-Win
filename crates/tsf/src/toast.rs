//! 知らせの札 (Mac版と同じ形): 巻物が出ていない時、文字の下に付箋と同じ黄色い札で知らせを出す。少しで消える。

use std::cell::RefCell;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::ui::{self, rect, rgba};

const CLASS: PCWSTR = w!("TuinazookeyToast");
const TIMER_HIDE: usize = 1;
// Mac版の画面で測った値
const H: f32 = 28.0;
const PAD: f32 = 14.0;
const PAPER: u32 = 0xfff1a9;
const EDGE: u32 = 0xebd67d;
const INK: u32 = 0xa44321;

struct Toast {
    hwnd: HWND,
    gfx: crate::candwin::Gfx,
    fonts: ui::Fonts,
    font: IDWriteTextFormat,
}

thread_local! {
    static T: RefCell<Option<Toast>> = const { RefCell::new(None) };
}

fn ensure() -> bool {
    if T.with(|t| t.borrow().is_some()) {
        return true;
    }
    ui::register(CLASS, Some(proc_), false);
    let Some(gfx) = crate::candwin::Gfx::new() else { return false };
    let Some(fonts) = ui::fonts(&gfx.dw) else { return false };
    let Some(font) = ui::text_format(&gfx.dw, 13.0, false) else { return false };
    let Some(hwnd) = ui::create_float(CLASS) else { return false };
    T.with(|t| *t.borrow_mut() = Some(Toast { hwnd, gfx, fonts, font }));
    true
}

/// 知らせを出す (文字の下)。
pub fn show(text: &str) {
    crate::diag(&format!("toast [{text}]"));
    if !ensure() {
        return;
    }
    T.with(|t| {
        let g = t.borrow();
        let Some(s) = g.as_ref() else { return };
        let d = ui::dpi_of(s.hwnd);
        let tw = s.gfx.layout(text, &s.font).map(|l| l.1).unwrap_or(200.0);
        let w = (tw + PAD * 2.0).ceil();
        let anchor = crate::service::caret_anchor();
        let pt = anchor.map(|r| windows::Win32::Foundation::POINT { x: r.right, y: r.bottom }).unwrap_or_else(ui::cursor);
        let wa = ui::work_area(pt);
        let mut x = pt.x;
        let mut y = pt.y + (6.0 * d) as i32;
        if y + ((H + 12.0) * d) as i32 > wa.bottom {
            y = anchor.map(|r| r.top).unwrap_or(pt.y) - ((H + 14.0) * d) as i32;
        }
        x = x.min(wa.right - (w * d) as i32).max(wa.left);
        ui::show_float(s.hwnd);
        ui::float_with(s.hwnd, &s.gfx, &s.fonts, x, y + (10.0 * d) as i32, w, H, false, |pen| {
            // 影・紙・縁
            for i in 0..4 {
                let g = 4.0 - i as f32;
                pen.fill(rect(-g + 1.0, -g + 3.0, w + g - 1.0, H + g + 2.0), g, rgba(0x000000, 0.03));
            }
            pen.fill(rect(0.0, 0.0, w, H), 0.0, rgba(EDGE, 1.0));
            pen.fill(rect(1.0, 1.0, w - 1.0, H - 1.0), 0.0, rgba(PAPER, 1.0));
            // テープ
            let tl = (w * 0.34).min(95.0);
            pen.fill(rect(tl, -9.0, tl + 72.0, 7.0), 0.0, rgba(0xdcd9ce, 0.75));
            if let Some((l, _, th)) = pen.layout(text, &s.font, 2000.0) {
                pen.draw(&l, PAD, (H - th) / 2.0, rgba(INK, 1.0));
            }
        });
        unsafe {
            SetTimer(s.hwnd, TIMER_HIDE, 3000, None);
        }
    });
}

pub fn hide() {
    T.with(|t| {
        if let Some(s) = t.borrow().as_ref() {
            unsafe {
                let _ = KillTimer(s.hwnd, TIMER_HIDE);
            }
            ui::hide_float(s.hwnd);
        }
    });
}

pub fn destroy() {
    T.with(|t| {
        if let Some(s) = t.borrow_mut().take() {
            unsafe {
                let _ = DestroyWindow(s.hwnd);
            }
        }
    });
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_TIMER => {
            hide();
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            hide();
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
