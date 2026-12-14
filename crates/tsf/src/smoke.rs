//! 巻物が消える時の煙 (Mac版2.681の SmokePuffView)。
//!
//! 白い雲を、消えた巻物の真ん中に重ねる。0.35秒かけて広がり、0.55秒で消える。

use std::cell::RefCell;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::ui::{self, rgba};

const CLASS: PCWSTR = w!("TuinazookeySmoke");
const TIMER: usize = 1;
const W: f32 = 360.0;
const H: f32 = 260.0;
const CLOUD: f32 = 300.0;
const DUR: f32 = 0.55;
const GROW: f32 = 0.35;

/// 雲を形づくる円 (中心からのずれと半径。CLOUD を 1 とした割合)。
const PUFFS: [(f32, f32, f32); 21] = [
    // 外側のふくらみ
    (-0.380, -0.055, 0.058),
    (-0.240, -0.140, 0.112),
    (-0.060, -0.190, 0.098),
    (0.090, -0.175, 0.094),
    (0.225, -0.105, 0.088),
    (0.375, -0.045, 0.076),
    (-0.275, 0.040, 0.100),
    (-0.150, 0.105, 0.072),
    (-0.030, 0.125, 0.070),
    (0.095, 0.120, 0.070),
    (0.215, 0.100, 0.066),
    (0.290, 0.030, 0.096),
    // 中の埋め
    (-0.300, -0.030, 0.095),
    (-0.165, 0.010, 0.115),
    (-0.020, 0.030, 0.130),
    (0.135, 0.020, 0.120),
    (0.255, -0.010, 0.100),
    (-0.095, -0.085, 0.110),
    (0.055, -0.075, 0.110),
    (0.180, -0.060, 0.100),
    (0.000, 0.095, 0.095),
];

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

fn ease_out(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u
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
    let grow = ease_out(t / GROW);
    let scale = 0.37 + 0.63 * grow;
    let alpha = if t < 0.32 { 1.0 } else { (1.0 - (t - 0.32) / 0.20).clamp(0.0, 1.0) };
    let d = ui::dpi_of(s.hwnd);
    let (x, y) = (s.at.0 - ((W * d) / 2.0) as i32, s.at.1 - ((H * d) / 2.0) as i32);
    ui::float_with(s.hwnd, &s.gfx, &s.fonts, x, y, W, H, false, |pen| {
        use windows::Win32::Graphics::Direct2D::Common::*;
        use windows::Win32::Graphics::Direct2D::*;
        let (cx, cy) = (W / 2.0, H / 2.0 + 4.0);
        let bounds = D2D_RECT_F { left: 0.0, top: 0.0, right: W, bottom: H };
        let white = D2D1_LAYER_PARAMETERS { contentBounds: bounds, opacity: alpha, ..Default::default() };
        // 影は2枚重ねて、下と右を柔らかくする
        let shades = [(1.0f32, 3.0f32, 0.20f32), (2.0, 6.0, 0.10)];
        if let Ok(layer) = unsafe { pen.rt.CreateLayer(None) } {
            for (ox, oy, a) in shades {
                let p = D2D1_LAYER_PARAMETERS { contentBounds: bounds, opacity: a * alpha, ..Default::default() };
                unsafe {
                    let _ = pen.rt.PushLayer(&p, &layer);
                }
                for (dx, dy, r) in PUFFS {
                    pen.circle(cx + dx * CLOUD * scale + ox, cy + dy * CLOUD * scale + oy, r * CLOUD * scale + 0.5, rgba(0x8c8c8c, 1.0));
                }
                unsafe {
                    pen.rt.PopLayer();
                }
            }
            unsafe {
                let _ = pen.rt.PushLayer(&white, &layer);
            }
            for (dx, dy, r) in PUFFS {
                pen.circle(cx + dx * CLOUD * scale, cy + dy * CLOUD * scale, r * CLOUD * scale, rgba(0xf7f7f7, 1.0));
            }
            unsafe {
                pen.rt.PopLayer();
            }
        } else {
            for (ox, oy, a) in shades {
                for (dx, dy, r) in PUFFS {
                    pen.circle(cx + dx * CLOUD * scale + ox, cy + dy * CLOUD * scale + oy, r * CLOUD * scale + 0.5, rgba(0x8c8c8c, a * alpha));
                }
            }
            for (dx, dy, r) in PUFFS {
                pen.circle(cx + dx * CLOUD * scale, cy + dy * CLOUD * scale, r * CLOUD * scale, rgba(0xf7f7f7, alpha));
            }
        }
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
