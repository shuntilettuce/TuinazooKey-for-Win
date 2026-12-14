//! 巻物が消える時の煙 (Mac版2.681の SmokePuffView)。
//!
//! 白い雲を、消えた巻物の真ん中に重ねる。0.35秒かけて広がり、0.55秒で消える。

use std::cell::RefCell;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::ui;

const CLASS: PCWSTR = w!("TuinazookeySmoke");
const TIMER: usize = 1;
const W: f32 = 360.0;
const H: f32 = 260.0;
const DUR: f32 = 0.60;
/// Mac版の20fpsのコマ。0.05秒ごとに次の絵へ。
const FRAME_S: f32 = 0.05;

fn sprite_index(t: f32) -> u8 {
    ((t / FRAME_S) as usize).min(11) as u8
}

struct Smoke {
    hwnd: HWND,
    gfx: crate::candwin::Gfx,
    fonts: ui::Fonts,
    start: std::time::Instant,
    at: (i32, i32),
    live: bool,
}

thread_local! {
    static S: RefCell<Option<Smoke>> = const { RefCell::new(None) };
}

fn ensure() -> bool {
    if S.with(|s| s.borrow().is_some()) {
        return true;
    }
    ui::register(CLASS, Some(proc_), false);
    let Some(gfx) = crate::candwin::Gfx::new() else { return false };
    let Some(fonts) = ui::fonts(&gfx.dw) else { return false };
    let Some(hwnd) = ui::create_float(CLASS) else { return false };
    // 煙の上を押しても、下のアプリにそのまま届く
    unsafe {
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE);
        let _ = SetWindowLongW(hwnd, GWL_EXSTYLE, ex | WS_EX_TRANSPARENT.0 as i32);
    }
    S.with(|s| {
        *s.borrow_mut() = Some(Smoke { hwnd, gfx, fonts, start: std::time::Instant::now(), at: (0, 0), live: false })
    });
    true
}

/// 煙を出す。中心は画面の物琁E��素。
pub fn puff(cx: i32, cy: i32) {
    if !ensure() {
        return;
    }
    S.with(|t| {
        let mut g = t.borrow_mut();
        let Some(s) = g.as_mut() else { return };
        s.start = std::time::Instant::now();
        s.at = (cx, cy);
        s.live = true;
        ui::show_float(s.hwnd);
        draw(s);
        unsafe {
            SetTimer(s.hwnd, TIMER, 16, None);
        }
    });
}

fn draw(s: &Smoke) {
    if !s.live {
        return;
    }
    let t = s.start.elapsed().as_secs_f32();
    let idx = sprite_index(t);
    let d = ui::dpi_of(s.hwnd);
    let (x, y) = (s.at.0 - ((W * d) / 2.0) as i32, s.at.1 - ((H * d) / 2.0) as i32);
    ui::float_with(s.hwnd, &s.gfx, &s.fonts, x, y, W, H, false, |pen| {
        // Macのコマをそのまま置く。スプライト内の巻物中心は (113, 70)、煙は巻物の5px下が中心
        let sx = W / 2.0 - 113.0;
        let sy = H / 2.0 + 9.0 - 70.0;
        pen.image(crate::ui::Img::Smoke(idx), 0, ui::rect(sx, sy, sx + 320.0, sy + 210.0), 1.0);
    });
}

fn tick() {
    S.with(|t| {
        let g = t.borrow();
        let Some(s) = g.as_ref() else { return };
        if s.start.elapsed().as_secs_f32() >= DUR {
            unsafe {
                let _ = KillTimer(s.hwnd, TIMER);
            }
            ui::hide_float(s.hwnd);
            return;
        }
        draw(s);
    });
}

pub fn destroy() {
    S.with(|s| {
        if let Some(st) = s.borrow_mut().take() {
            unsafe {
                let _ = DestroyWindow(st.hwnd);
            }
        }
    });
}

/// 試験用: 煙だけを出す。
pub fn test_puff(x: i32, y: i32) {
    puff(x, y);
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, _lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_TIMER if wp.0 == TIMER => {
            tick();
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, _lp),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sprite_index_follows_mac() {
        assert_eq!(sprite_index(0.0), 0);
        assert_eq!(sprite_index(0.10), 2);
        assert_eq!(sprite_index(0.30), 6);
        assert_eq!(sprite_index(0.55), 11);
        assert_eq!(sprite_index(9.0), 11);
    }
}





