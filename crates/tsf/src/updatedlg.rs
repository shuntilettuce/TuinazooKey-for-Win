//! 更新のダイアログ。巻物や設定と同じ意匠 (紙色のカード・朱色・Yu Gothic UI) で描く。
//!
//! 呼んだスレッドでメッセージを回す (その場で待つ)。前面のアプリの前に出し、閉じたら元の
//! ウィンドウへ戻す。Enter は既定のボタン、Esc は閉じる (仕事中なら中止)。

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{SetFocus, VK_ESCAPE, VK_RETURN};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::candwin::Gfx;
use crate::ui::{self, rect, rgba, Pen};

const CLASS: PCWSTR = w!("TuinazooKeyUpdateDialog");
const W: f32 = 468.0;
const PAD: f32 = 22.0;
const BTN_H: f32 = 30.0;

// 巻物と同じ色
const PAPER: u32 = 0xfffdf8;
const INK: u32 = 0x2b2622;
const SUB: u32 = 0x9a8f80;
const LINE: u32 = 0xe6dccb;

pub use tzk_install::ui::Progress;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Hit {
    Yes,
    No,
    Close,
    Cancel,
}

struct Button {
    label: &'static str,
    hit: Hit,
    primary: bool,
    r: D2D_RECT_F,
}

struct State {
    heading: String,
    body: String,
    busy: bool,
    buttons: Vec<Button>,
    hover: Option<Hit>,
    prog: Option<Arc<Progress>>,
    finished: Option<Arc<AtomicBool>>,
    picked: Option<Hit>,
    prev: HWND,
    auto: Option<u32>,
}

thread_local! {
    static ST: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn ensure() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc_),
            hInstance: GetModuleHandleW(None).unwrap_or_default().into(),
            lpszClassName: CLASS,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&wc);
    });
}

fn measure(dw: &IDWriteFactory, s: &str, f: &IDWriteTextFormat, width: f32) -> f32 {
    let v: Vec<u16> = s.encode_utf16().collect();
    unsafe {
        let Ok(l) = dw.CreateTextLayout(&v, f, width, 3000.0) else { return 0.0 };
        let mut m = DWRITE_TEXT_METRICS::default();
        let _ = l.GetMetrics(&mut m);
        m.height
    }
}

/// 確認のダイアログ。はい = true。
pub fn ask(heading: &str, body: &str) -> bool {
    show(heading, body, None, &[("はい", Hit::Yes, true), ("あとで", Hit::No, false)]) == Some(Hit::Yes)
}

/// 3つから選ぶ確認。yesならSome(true)、noならSome(false)、やめるか閉じたらNone。
pub fn ask3(heading: &str, body: &str, yes: &'static str, no: &'static str) -> Option<bool> {
    match show(heading, body, None, &[(yes, Hit::Yes, true), (no, Hit::No, false), ("やめる", Hit::Cancel, false)]) {
        Some(Hit::Yes) => Some(true),
        Some(Hit::No) => Some(false),
        _ => None,
    }
}

/// 見た目を確かめる (試験用)。3つの場面を順に出して自分で閉じる。
#[allow(dead_code)]
pub fn demo() {
    let notes = "公式追従：確定の取り消し（Ctrl+Backspace）と文節の削除（Shift+Backspace）に対応し、消した文節をCtrl+Zで戻せるようにしました\nアプリの中で更新を確かめるようにしました\n句読点の「…」「‥」でも文を区切ります\n\nインストールしますか？\n辞書とモデルはそのまま使うので、通信量は変わる部分だけです。";
    show_auto("最新版（v0.1.2）がリリースされています", notes, None, &[("はい", Hit::Yes, true), ("あとで", Hit::No, false)], Some(1400));
    let p = Progress::new();
    p.set(42, 100);
    p.text("tuinazookey.dllを取得しています");
    show_auto(
        "インストールしています...（v0.1.2）",
        "ダウンロードが終わるまで、このままお待ちください。「中止」で元の版のまま戻せます。",
        Some((Arc::new(p), Arc::new(AtomicBool::new(false)))),
        &[("中止", Hit::Cancel, false)],
        Some(1400),
    );
    show_auto(
        "インストール完了",
        "v0.1.2をインストールしました。\n\n次に起動したアプリから新しい版になります。いま開いているアプリはそのまま使い続けられます。",
        None,
        &[("閉じる", Hit::Close, true)],
        Some(1400),
    );
}

/// 知らせるだけのダイアログ。
pub fn say(heading: &str, body: &str) {
    show(heading, body, None, &[("閉じる", Hit::Close, true)]);
}

/// 仕事を別のスレッドで動かし、進み具合を出す。中止したら Err。
pub fn progress(heading: &str, body: &str, work: impl FnOnce(&Progress) -> Result<(), String> + Send + 'static) -> Result<(), String> {
    let p = Arc::new(Progress::new());
    let result: Arc<Mutex<Option<Result<(), String>>>> = Arc::new(Mutex::new(None));
    let finished = Arc::new(AtomicBool::new(false));
    let worker = {
        let (p, result, finished) = (p.clone(), result.clone(), finished.clone());
        std::thread::spawn(move || {
            let r = work(&p);
            if let Ok(mut g) = result.lock() {
                *g = Some(r);
            }
            finished.store(true, Ordering::SeqCst);
        })
    };
    show(heading, body, Some((p.clone(), finished)), &[("中止", Hit::Cancel, false)]);
    if p.cancelled() {
        return Err("中止しました".into());
    }
    // 切り替えに入った後で閉じられた時は、終わるまで待って本当の結果を返す
    let _ = worker.join();
    result.lock().ok().and_then(|mut g| g.take()).unwrap_or_else(|| Err("終わりませんでした".into()))
}

fn show(heading: &str, body: &str, prog: Option<(Arc<Progress>, Arc<AtomicBool>)>, specs: &[(&'static str, Hit, bool)]) -> Option<Hit> {
    show_auto(heading, body, prog, specs, None)
}

/// auto = ミリ秒。見た目を確かめる時に、自分で閉じる。
fn show_auto(heading: &str, body: &str, prog: Option<(Arc<Progress>, Arc<AtomicBool>)>, specs: &[(&'static str, Hit, bool)], auto: Option<u32>) -> Option<Hit> {
    ensure();
    let gfx = Gfx::new()?;
    let ui_fonts = ui::fonts(&gfx.dw)?;
    let head_f = ui::text_format(&gfx.dw, 14.5, true)?;
    let body_f = ui::text_format(&gfx.dw, 11.0, false)?;
    // text_formatは1行の書式。題と本文は、幅に収まらなければ折り返す
    for f in [&head_f, &body_f] {
        unsafe {
            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
        }
    }
    let small_f = ui::text_format(&gfx.dw, 9.5, false)?;
    let btn_f = ui::text_format(&gfx.dw, 10.5, false)?;

    let inner = W - PAD * 2.0;
    let hh = measure(&gfx.dw, heading, &head_f, inner).max(20.0);
    let bh = measure(&gfx.dw, body, &body_f, inner);
    let prog_h = if prog.is_some() { 54.0 } else { 0.0 };
    let h = PAD + hh + 10.0 + bh + prog_h + 16.0 + BTN_H + PAD;

    // ボタンの幅と位置
    let mut buttons: Vec<Button> = Vec::new();
    let mut right = W - PAD;
    for (label, hit, primary) in specs {
        let w = (label.chars().count() as f32 * 13.0 + 40.0).max(84.0);
        buttons.push(Button { label, hit: *hit, primary: *primary, r: rect(right - w, h - PAD - BTN_H, right, h - PAD) });
        right -= w + 8.0;
    }

    let prev = unsafe { GetForegroundWindow() };
    let pt = ui::cursor();
    let wa = ui::work_area(pt);
    let dpi = unsafe { GetDpiForSystem().max(96) as f32 / 96.0 };
    let (pw, ph) = ((W + ui::SHADOW * 2.0) * dpi, (h + ui::SHADOW * 2.0) * dpi);
    let mut x = (wa.left + wa.right) / 2 - (pw / 2.0) as i32;
    let mut y = (wa.top + wa.bottom) / 2 - (ph / 2.0) as i32;
    if std::env::var_os("TZK_SNAP_DIR").is_some() {
        x = -32000;
        y = -32000;
    }

    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            CLASS,
            &windows::core::HSTRING::from("TuinazooKeyの更新"),
            WS_POPUP,
            x,
            y,
            (pw as i32).max(1),
            (ph as i32).max(1),
            None,
            None,
            GetModuleHandleW(None).unwrap_or_default(),
            None,
        )
    };
    let Ok(hwnd) = hwnd else { return None };

    ST.with(|s| {
        *s.borrow_mut() = Some(State {
            heading: heading.to_string(),
            body: body.to_string(),
            busy: prog.is_some(),
            buttons,
            hover: None,
            prog: prog.as_ref().map(|(p, _)| p.clone()),
            finished: prog.as_ref().map(|(_, f)| f.clone()),
            picked: None,
            prev,
            auto,
        })
    });

    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(hwnd);
    }
    redraw(hwnd, &gfx, &ui_fonts, &head_f, &body_f, &small_f, &btn_f, x, y, h);
    if prog.is_some() {
        unsafe {
            let _ = SetTimer(hwnd, 1, 90, None);
        }
    }
    if let Some(ms) = auto {
        unsafe {
            let _ = SetTimer(hwnd, 2, ms, None);
        }
    }

    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    let picked = ST.with(|s| s.borrow_mut().take().and_then(|x| x.picked));
    unsafe {
        let _ = DestroyWindow(hwnd);
        if !prev.is_invalid() {
            let _ = SetForegroundWindow(prev);
        }
    }
    picked
}

#[allow(clippy::too_many_arguments)]
fn redraw(hwnd: HWND, gfx: &Gfx, ui_fonts: &ui::Fonts, head_f: &IDWriteTextFormat, body_f: &IDWriteTextFormat, small_f: &IDWriteTextFormat, btn_f: &IDWriteTextFormat, x: i32, y: i32, h: f32) {
    ui::float_with(hwnd, gfx, ui_fonts, x, y, W, h, false, |pen| {
        card(pen, W, h);
        ST.with(|s| {
            let g = s.borrow();
            let Some(st) = g.as_ref() else { return };
            let inner = W - PAD * 2.0;
            let mut yy = PAD;
            let (_, hhh) = pen.measure(&st.heading, head_f, inner);
            pen.text(&st.heading, head_f, PAD, yy, inner, rgba(INK, 1.0));
            yy += hhh.max(20.0) + 10.0;
            let (bl, _, bhh) = pen.layout(&st.body, body_f, inner).map(|(l, w, h)| (Some(l), w, h)).unwrap_or((None, 0.0, 0.0));
            if let Some(l) = &bl {
                pen.draw(l, PAD, yy, rgba(INK, 0.86));
            }
            yy += bhh;
            if let Some(p) = &st.prog {
                yy += 12.0;
                let total = p.total();
                let done = p.done();
                let label = p.label();
                let line = if label.is_empty() { "準備しています...".to_string() } else { label };
                let (_, lh) = pen.measure(&line, small_f, inner - 44.0);
                pen.text(&line, small_f, PAD, yy, inner - 44.0, rgba(SUB, 1.0));
                let pct = if total == 0 { 0 } else { (done.min(total) * 100 / total) as u32 };
                let ps = format!("{pct}%");
                let (pw_, _) = pen.measure(&ps, small_f, 40.0);
                pen.text(&ps, small_f, W - PAD - pw_, yy, 40.0, rgba(SUB, 1.0));
                let bar = rect(PAD, yy + lh + 9.0, W - PAD, yy + lh + 15.0);
                pen.fill(bar, 3.0, rgba(0x000000, 0.09));
                let frac = if total == 0 { 0.0 } else { done.min(total) as f32 / total as f32 };
                if frac > 0.0 {
                    pen.fill(rect(bar.left, bar.top, bar.left + (bar.right - bar.left) * frac, bar.bottom), 3.0, rgba(pen.th.accent, 1.0));
                }
            }
            for b in &st.buttons {
                let hot = st.hover == Some(b.hit);
                if b.primary {
                    pen.fill(rect(b.r.left - 0.5, b.r.top - 0.5, b.r.right + 0.5, b.r.bottom + 1.0), 5.5, rgba(0x000000, 0.17));
                    pen.fill(b.r, 5.0, rgba(if hot { lighten(pen.th.accent) } else { pen.th.accent }, 1.0));
                    pen.text_center(b.label, btn_f, b.r, rgba(0xffffff, 1.0));
                } else {
                    ui::mac_button(pen, btn_f, b.label, b.r, hot, true);
                }
            }
        });
    });
}

fn lighten(c: u32) -> u32 {
    let f = |v: u32| ((v + 0xff) / 2).min(0xff);
    (f((c >> 16) & 0xff) << 16) | (f((c >> 8) & 0xff) << 8) | f(c & 0xff)
}

fn card(pen: &Pen, w: f32, h: f32) {
    for i in 0..6 {
        let g = 6.0 - i as f32;
        pen.fill(rect(-g, -g + 3.0, w + g, h + g + 3.0), g + 2.0, rgba(0x000000, 0.018));
    }
    pen.fill(rect(0.0, 0.0, w, h), 12.0, rgba(LINE, 1.0));
    pen.fill(rect(1.2, 1.2, w - 1.2, h - 1.2), 10.8, rgba(PAPER, 1.0));
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEMOVE => {
            let (x, y) = ui::float_mouse(hwnd, lp);
            ST.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    let h = st.buttons.iter().find(|b| ui::inside(&b.r, x, y)).map(|b| b.hit);
                    if h != st.hover {
                        st.hover = h;
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = ui::float_mouse(hwnd, lp);
            let pick = ST.with(|s| {
                let mut g = s.borrow_mut();
                let st = g.as_mut()?;
                let hit = st.buttons.iter().find(|b| ui::inside(&b.r, x, y)).map(|b| b.hit)?;
                st.picked = Some(hit);
                if hit == Hit::Cancel {
                    if let Some(p) = &st.prog {
                        p.cancel();
                    }
                }
                Some(hit)
            });
            if pick.is_some() {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wp.0 as u16;
            if vk == VK_ESCAPE.0 {
                if let Some(p) = ST.with(|s| s.borrow_mut().as_mut().and_then(|st| st.prog.clone())) {
                    p.cancel();
                }
                ST.with(|s| {
                    if let Some(st) = s.borrow_mut().as_mut() {
                        st.picked = Some(Hit::Cancel);
                    }
                });
                let _ = DestroyWindow(hwnd);
            } else if vk == VK_RETURN.0 {
                let hit = ST.with(|s| s.borrow_mut().as_mut().and_then(|st| st.buttons.iter().find(|b| b.primary).map(|b| b.hit)));
                if let Some(hit) = hit {
                    ST.with(|s| {
                        if let Some(st) = s.borrow_mut().as_mut() {
                            st.picked = Some(hit);
                        }
                    });
                    let _ = DestroyWindow(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if wp.0 == 2 {
                let hit = ST.with(|s| s.borrow_mut().as_mut().and_then(|st| {
                    let hit = st.buttons.iter().find(|b| b.primary).map(|b| b.hit);
                    st.picked = hit;
                    hit
                }));
                let _ = hit;
                let _ = DestroyWindow(hwnd);
                return LRESULT(0);
            }
            let done = ST.with(|s| s.borrow().as_ref().and_then(|st| st.finished.as_ref()).map(|f| f.load(Ordering::SeqCst)).unwrap_or(false));
            if done {
                let _ = KillTimer(hwnd, 1);
                let _ = DestroyWindow(hwnd);
            } else {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            if let Some(p) = ST.with(|s| s.borrow().as_ref().and_then(|st| st.prog.clone())) {
                p.cancel();
            }
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}



