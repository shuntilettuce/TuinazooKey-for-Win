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
const CLOUD: f32 = 306.0;
const DUR: f32 = 0.60;

/// Mac版の60fps録画から読んだ、広がりと薄れ方 (経過秒, 値)。20fpsのこまに合わせる。
const SCALE_KEYS: [(f32, f32); 6] = [(0.00, 0.366), (0.10, 0.549), (0.20, 0.739), (0.25, 0.887), (0.35, 1.000), (0.45, 1.000)];
const ALPHA_KEYS: [(f32, f32); 6] = [(0.00, 1.0), (0.40, 1.0), (0.45, 0.7), (0.50, 0.4), (0.55, 0.15), (0.60, 0.0)];

fn key(keys: &[(f32, f32)], t: f32) -> f32 {
    let mut v = keys[0].1;
    for &(k, x) in keys {
        if t >= k {
            v = x;
        }
    }
    v
}

/// 雲を形づくる円 (中心からのずれと半径。CLOUD を 1 とした割合)。
const PUFFS: [(f32, f32, f32); 17] = [
    // 胴 (先に描く)
    (-0.270, 0.050, 0.105),
    (-0.090, 0.080, 0.125),
    (0.100, 0.080, 0.120),
    (0.270, 0.040, 0.100),
    // 真ん中の埋め (上のふくらみとの隙間を塞ぐ)
    (-0.150, 0.010, 0.105),
    (0.000, 0.020, 0.130),
    (0.150, 0.010, 0.105),
    // 下のふくらみ
    (-0.220, 0.130, 0.065),
    (-0.070, 0.150, 0.070),
    (0.090, 0.150, 0.070),
    (0.230, 0.120, 0.060),
    // 上の大きなふくらみ
    (-0.250, -0.090, 0.105),
    (-0.080, -0.150, 0.115),
    (0.080, -0.140, 0.110),
    (0.240, -0.080, 0.095),
    // 左右の耳
    (-0.400, -0.020, 0.060),
    (0.400, -0.020, 0.070),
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
    let scale = key(&SCALE_KEYS, t);
    let alpha = key(&ALPHA_KEYS, t);
    let d = ui::dpi_of(s.hwnd);
    let (x, y) = (s.at.0 - ((W * d) / 2.0) as i32, s.at.1 - ((H * d) / 2.0) as i32);
    ui::float_with(s.hwnd, &s.gfx, &s.fonts, x, y, W, H, false, |pen| {
        use windows::Win32::Graphics::Direct2D::Common::*;
        use windows::Win32::Graphics::Direct2D::*;
        let (cx, cy) = (W / 2.0, H / 2.0 + 4.0);
        // 影は雲ぜんたいで1枚。広がっている間は白い面が一枚に見える
        let bounds = D2D_RECT_F { left: 0.0, top: 0.0, right: W, bottom: H };
        let shade = D2D1_LAYER_PARAMETERS { contentBounds: bounds, opacity: 0.26 * alpha, ..Default::default() };
        if let Ok(layer) = unsafe { pen.rt.CreateLayer(None) } {
            unsafe {
                let _ = pen.rt.PushLayer(&shade, &layer);
            }
            for (dx, dy, r) in PUFFS {
                pen.circle(cx + dx * CLOUD * scale + 1.5, cy + dy * CLOUD * scale + 3.5, r * CLOUD * scale + 0.5, rgba(0x8c8c8c, 1.0));
            }
            unsafe {
                pen.rt.PopLayer();
            }
        } else {
            for (dx, dy, r) in PUFFS {
                pen.circle(cx + dx * CLOUD * scale + 1.5, cy + dy * CLOUD * scale + 3.5, r * CLOUD * scale + 0.5, rgba(0x8c8c8c, 0.10 * alpha));
            }
        }
        // 白は円ごとに重ねる。薄れる時に重なりが濃く出る
        for (dx, dy, r) in PUFFS {
            pen.circle(cx + dx * CLOUD * scale, cy + dy * CLOUD * scale, r * CLOUD * scale, rgba(0xf7f7f7, 0.95 * alpha));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke_keys_follow_mac() {
        assert_eq!(key(&SCALE_KEYS, 0.0), 0.366);
        assert_eq!(key(&SCALE_KEYS, 0.20), 0.739);
        assert_eq!(key(&SCALE_KEYS, 0.350), 1.0);
        assert_eq!(key(&ALPHA_KEYS, 0.400), 1.0);
        assert_eq!(key(&ALPHA_KEYS, 0.450), 0.7);
        assert_eq!(key(&ALPHA_KEYS, 0.60), 0.0);
    }
}



