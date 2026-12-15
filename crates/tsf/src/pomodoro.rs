//! ポモドーロ: 集中と休みを数える。Mac版と同じく、別のウィンドウは出さず、巻物の 🍅 の横に「24:58 ○○○○」と出す。
//!
//! Ctrl+Shift+2か巻物の 🍅 で始める。動いている時にもう一度押すと一時停止・再開。
//! 集中・休み・長い休みの長さと、何回で長い休みにするかは設定のウィンドウで決める。
//! 時計は見えないウィンドウのタイマーで進める (フォーカスを取らない)。

use std::cell::{Cell, RefCell};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::ID2D1DCRenderTarget;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::ui;

const TIMER_TICK: usize = 1;
const CLASS: PCWSTR = w!("TuinazookeyPomodoro");

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Focus,
    Break,
    Long,
}

impl Phase {
    fn label(self) -> &'static str {
        match self {
            Phase::Focus => "集中",
            Phase::Break => "休み",
            Phase::Long => "長い休み",
        }
    }
}

fn env_or(name: &str, key: &str, default: i64) -> i64 {
    if let Ok(v) = std::env::var(name) {
        if let Ok(n) = v.parse::<i64>() {
            return n.max(1);
        }
    }
    crate::settings::int_of(key, default).max(1)
}

fn total(phase: Phase) -> i64 {
    match phase {
        Phase::Focus => env_or("TZK_POMO_SECS", "pomo_focus", 25 * 60),
        Phase::Break => env_or("TZK_POMO_BREAK", "pomo_break", 5 * 60),
        Phase::Long => env_or("TZK_POMO_LONG", "pomo_long", 15 * 60),
    }
}

fn sets() -> u32 {
    crate::settings::int_of("pomo_sets", 4).clamp(1, 12) as u32
}

struct Pomo {
    hwnd: HWND,
    remaining: i64,
    phase: Phase,
    /// 終えた集中の数 (長い休みの後で0に戻る)
    done: u32,
    paused: bool,
    running: bool,
}

thread_local! {
    static POMO: RefCell<Option<Pomo>> = const { RefCell::new(None) };
}

fn ensure() -> bool {
    if POMO.with(|p| p.borrow().is_some()) {
        return true;
    }
    ui::register(CLASS, Some(proc_), false);
    let Some(hwnd) = ui::create_float(CLASS) else { return false };
    POMO.with(|p| *p.borrow_mut() = Some(Pomo { hwnd, remaining: total(Phase::Focus), phase: Phase::Focus, done: 0, paused: false, running: false }));
    true
}

/// 巻物に出す今の様子: (残りの秒, 終えた集中の数, 長い休みまでの数, 一時停止中か, 今の段階)。止まっていればNone。
pub fn status() -> Option<(i64, u32, u32, bool, Phase)> {
    if crate::makiremote::on() {
        return crate::makiremote::query().pomo;
    }
    POMO.with(|p| p.borrow().as_ref().filter(|s| s.running).map(|s| (s.remaining, s.done, sets(), s.paused, s.phase)))
}

fn redraw() {
    crate::maki::reload_settings();
}

fn advance() {
    let mut prev = Phase::Focus;
    let next = POMO.with(|p| {
        let mut g = p.borrow_mut();
        let st = g.as_mut()?;
        prev = st.phase;
        if st.phase == Phase::Long {
            // 長休憩が終われば一区切り (Mac版と同じく止まる)
            st.running = false;
            unsafe {
                let _ = KillTimer(st.hwnd, TIMER_TICK);
            }
            return Some(Phase::Long);
        }
        let next = match st.phase {
            Phase::Focus => {
                st.done += 1;
                if st.done >= sets() {
                    Phase::Long
                } else {
                    Phase::Break
                }
            }
            Phase::Long => {
                st.done = 0;
                Phase::Focus
            }
            Phase::Break => Phase::Focus,
        };
        st.phase = next;
        st.remaining = total(next);
        if !crate::settings::bool_of("pomo_auto", false) {
            st.paused = true;
            unsafe {
                let _ = KillTimer(st.hwnd, TIMER_TICK);
            }
        }
        Some(next)
    });
    let Some(next) = next else { return };
    crate::diag(&format!("pomodoro advance to={} remaining={}", next.label(), total(next)));
    let all_done = prev == Phase::Long;
    cue(if all_done { crate::sound::Cue::PomoComplete } else { crate::sound::Cue::PomoChange });
    let text = match (prev, next) {
        (Phase::Long, _) => "全部のセットが終わったで！ おつかれさま〜".to_string(),
        (Phase::Focus, _) => format!("集中おわり！ おつかれさま（今日 {} 回目）", bump_today()),
        _ => "休憩おわり！ 次いくで〜".to_string(),
    };
    announce(&text);
    if crate::settings::bool_of("pomo_fullscreen", false) {
        alert(&text);
    }
}

// ------------------------------------------------------------------ 全画面の告知

const ALERT_CLASS: PCWSTR = w!("TuinazooKeyPomoAlert");

thread_local! {
    static ALERT: Cell<isize> = const { Cell::new(0) };
}

/// 区切りの全画面の告知 (Mac版の「区切りを全画面の告知でも知らせる」)。
/// 画面いっぱいに薄暗い幕を敷き、真ん中に紙色の札で知らせる。5秒かクリックで消える。
pub fn alert(text: &str) {
    if crate::makiremote::on() {
        crate::makiremote::call("pomo_alert", &[text]);
        return;
    }
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(alert_proc),
            hInstance: GetModuleHandleW(None).unwrap_or_default().into(),
            lpszClassName: ALERT_CLASS,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&wc);
    });
    let old = ALERT.with(|c| c.replace(0));
    if old != 0 {
        unsafe {
            let _ = DestroyWindow(HWND(old as *mut core::ffi::c_void));
        }
    }
    let Some(gfx) = crate::candwin::Gfx::new() else { return };
    let wa = ui::work_area(ui::cursor());
    let (w, h) = (wa.right - wa.left, wa.bottom - wa.top);
    let (mut x, mut y) = (wa.left, wa.top);
    if std::env::var_os("TZK_SNAP_DIR").is_some() {
        x = -32000;
        y = -32000;
    }
    let Ok(hwnd) = (unsafe {
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            ALERT_CLASS,
            &windows::core::HSTRING::from("ポモドーロ"),
            WS_POPUP,
            x,
            y,
            w.max(1),
            h.max(1),
            None,
            None,
            GetModuleHandleW(None).unwrap_or_default(),
            None,
        )
    }) else {
        return;
    };
    ALERT.with(|c| c.set(hwnd.0 as isize));
    let msg = text.to_string();
    let head = ui::text_format(&gfx.dw, 26.0, true);
    let foot = ui::text_format(&gfx.dw, 10.5, false);
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    crate::candwin::present(hwnd, &gfx, x, y, w, h, |rt, dpi| {
        let (dw, dh) = (w as f32 / dpi, h as f32 / dpi);
        fill(rt, ui::rect(0.0, 0.0, dw, dh), ui::rgba(0x000000, 0.55));
        let cw = (dw * 0.62).min(620.0);
        let ch = 190.0;
        let (l, t) = ((dw - cw) / 2.0, (dh - ch) / 2.0);
        crate::candwin::card_with(rt, l, t, l + cw, t + ch, 14.0, 0xfffdf8, 0xe6dccb);
        if let Some(f) = &head {
            let wide: Vec<u16> = msg.encode_utf16().collect();
            unsafe {
                if let Ok(layout) = gfx.dw.CreateTextLayout(&wide, f, cw - 56.0, ch - 40.0) {
                    let _ = layout.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
                    let _ = layout.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
                    let mut m = DWRITE_TEXT_METRICS::default();
                    let _ = layout.GetMetrics(&mut m);
                    crate::candwin::text(rt, &layout, l, t + (ch - m.height) / 2.0 - 10.0, ui::rgba(0x2b2622, 1.0));
                }
            }
        }
        if let Some(f) = &foot {
            let wide: Vec<u16> = "クリックで閉じる".encode_utf16().collect();
            unsafe {
                if let Ok(layout) = gfx.dw.CreateTextLayout(&wide, f, cw, 20.0) {
                    let _ = layout.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
                    crate::candwin::text(rt, &layout, l, t + ch - 30.0, ui::rgba(0x9a8f80, 1.0));
                }
            }
        }
    });
    unsafe {
        let _ = SetTimer(hwnd, 2, 5000, None);
    }
}

fn fill(rt: &ID2D1DCRenderTarget, r: D2D_RECT_F, c: D2D1_COLOR_F) {
    unsafe {
        if let Ok(b) = rt.CreateSolidColorBrush(&c, None) {
            rt.FillRectangle(&r, &b);
        }
    }
}

unsafe extern "system" fn alert_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONUP | WM_RBUTTONUP => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_TIMER => {
            let _ = KillTimer(hwnd, wp.0);
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            ALERT.with(|c| {
                if c.get() == hwnd.0 as isize {
                    c.set(0);
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn tick() {
    let r = POMO.with(|p| {
        let mut g = p.borrow_mut();
        let st = g.as_mut()?;
        if st.paused || !st.running {
            return None;
        }
        st.remaining -= 1;
        Some(st.remaining)
    });
    match r {
        Some(r) if r <= 0 => advance(),
        Some(r) => crate::diag(&format!("pomodoro tick remaining={}", r)),
        None => {}
    }
    redraw();
}

/// 区切りの合図。Mac版と同じく、始める・止める・続けるは1音、集中や休みの終わりは和音、一区切りはド・ミ・ソ。
fn cue(c: crate::sound::Cue) {
    if crate::settings::bool_of("pomo_sound", true) {
        crate::sound::play(c);
    }
}

fn set_paused(paused: bool) {
    cue(crate::sound::Cue::PomoPing);
    if let Some((rem, ..)) = status() {
        announce(&format!("ポモドーロ：{}（残り {}）", if paused { "一時停止" } else { "再開" }, mmss(rem)));
    }
    POMO.with(|p| {
        if let Some(st) = p.borrow_mut().as_mut() {
            st.paused = paused;
            unsafe {
                if paused {
                    let _ = KillTimer(st.hwnd, TIMER_TICK);
                } else {
                    SetTimer(st.hwnd, TIMER_TICK, 1000, None);
                }
            }
        }
    });
    redraw();
}

/// Ctrl+Shift+2・巻物の 🍅: 動いていなければ集中を始めて巻物に出す。動いていれば一時停止と再開を切り替える。
pub fn toggle() {
    if crate::makiremote::on() {
        crate::makiremote::call("pomo_toggle", &[]);
        return;
    }
    if is_visible() {
        let paused = POMO.with(|p| p.borrow().as_ref().map(|s| s.paused).unwrap_or(false));
        set_paused(!paused);
        crate::diag(&format!("pomodoro paused={}", !paused));
        return;
    }
    if !ensure() {
        return;
    }
    let total = total(Phase::Focus);
    POMO.with(|p| {
        if let Some(st) = p.borrow_mut().as_mut() {
            st.remaining = total;
            st.phase = Phase::Focus;
            st.done = 0;
            st.paused = false;
            st.running = true;
            unsafe {
                SetTimer(st.hwnd, TIMER_TICK, 1000, None);
            }
        }
    });
    cue(crate::sound::Cue::PomoPing);
    crate::maki::show_idle();
    announce(&format!("ポモドーロ開始！ 集中 {} 分（終わりは {}）", total / 60, end_at(total)));
    crate::diag(&format!("pomodoro started remaining={}", total));
}

/// 止める。
pub fn hide() {
    if crate::makiremote::on() {
        crate::makiremote::call("pomo_hide", &[]);
        return;
    }
    if is_visible() {
        cue(crate::sound::Cue::PomoPing);
        announce("ポモドーロを止めたよ");
    }
    POMO.with(|p| {
        if let Some(st) = p.borrow_mut().as_mut() {
            st.running = false;
            unsafe {
                let _ = KillTimer(st.hwnd, TIMER_TICK);
            }
        }
    });
    redraw();
    crate::diag("pomodoro stopped");
}

/// 動いているか (一時停止中も含む)。
pub fn is_visible() -> bool {
    if crate::makiremote::on() {
        return crate::makiremote::query().pomo_visible;
    }
    status().is_some()
}

/// 試験用: 0一時停止, 1次へ, 2止める。
pub fn test_press(i: usize) {
    match i {
        0 => {
            let paused = POMO.with(|p| p.borrow().as_ref().map(|s| s.paused).unwrap_or(false));
            set_paused(!paused);
        }
        1 => {
            advance();
            redraw();
        }
        _ => hide(),
    }
}

pub fn destroy() {
    if crate::makiremote::on() {
        return;
    }
    POMO.with(|p| {
        if let Some(st) = p.borrow_mut().take() {
            unsafe {
                let _ = DestroyWindow(st.hwnd);
            }
        }
    });
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            tick();
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// 今日の集中の回数を1増やして返す (日が変われば1から)。
fn bump_today() -> i64 {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    let today = format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay);
    let n = if crate::settings::get("pomo_today").as_deref() == Some(today.as_str()) { crate::settings::int_of("pomo_today_count", 0) + 1 } else { 1 };
    crate::settings::set("pomo_today", &today);
    crate::settings::set("pomo_today_count", &n.to_string());
    n
}

/// 終わる時刻 (H:MM)。
fn end_at(secs: i64) -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    let m = (t.wHour as i64 * 60 + t.wMinute as i64 + (secs + 59) / 60) % (24 * 60);
    format!("{}:{:02}", m / 60, m % 60)
}

fn mmss(s: i64) -> String {
    format!("{}:{:02}", s.max(0) / 60, s.max(0) % 60)
}

/// Mac版と同じく、巻物が出ていればそこに知らせる。設定でオンならWindowsの通知にも出す。
fn announce(text: &str) {
    if crate::maki::is_visible() {
        crate::maki::say(text);
    }
    crate::diag(&format!("pomodoro say [{text}]"));
    if crate::settings::bool_of("pomo_notify", false) {
        crate::ui::balloon("TuinazooKeyポモドーロ", text);
    }
}


