//! 付箋: ちょっとしたメモのウィンドウ。打った文は %APPDATA%\TuinazookeyWin\notes.txtに自動で保存する。
//!
//! Mac版と同じ黄色い1枚の付箋 (枠なし。上の帯で動かし、縁で大きさを変える)。字を打つ欄はWindowsのEDIT。
//! 前の位置を覚えている。

use std::cell::RefCell;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateSolidBrush, DeleteObject, InvalidateRect, HBRUSH, HFONT};
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::ui::{self, rect, rgba, Hits, Pen, Surface};

const CLASS: PCWSTR = w!("TzkNotesWindow");
// Mac版の付箋を測った値
const W: f32 = 280.0;
const H: f32 = 190.0;
const PAPER: u32 = 0xfff1a9;
const EDGE: u32 = 0xebd67d;
const TITLE: u32 = 0x8a6a22;
const CROSS: u32 = 0x735214;
const TIMER_SAVE: usize = 1;
const EN_CHANGE: u32 = 0x0300;
const EM_SETSEL: u32 = 0x00B1;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hit {
    Close,
}

struct Notes {
    hwnd: HWND,
    edit: HWND,
    surf: Option<Surface>,
    font: HFONT,
    brush: HBRUSH,
    loading: bool,
    /// 保存した直後は「保存した」、打っている間は空
    saved: bool,
    hover: Option<Hit>,
    hits: Hits<Hit>,
}

thread_local! {
    static NOTES: RefCell<Option<Notes>> = const { RefCell::new(None) };
}

fn notes_path() -> std::path::PathBuf {
    let dir = crate::shared::user_dir();
    let _ = std::fs::create_dir_all(&dir);
    dir.join("notes.txt")
}

fn load_notes() -> String {
    let body = std::fs::read_to_string(notes_path()).unwrap_or_default();
    // EDITの改行はCRLF
    body.trim_start_matches('\u{feff}').replace("\r\n", "\n").replace('\n', "\r\n")
}

fn save_notes() {
    let text = NOTES.with(|n| n.borrow().as_ref().map(|s| ui::get_text(s.edit)));
    if let Some(t) = text {
        let _ = std::fs::write(notes_path(), t.replace("\r\n", "\n"));
        NOTES.with(|n| {
            if let Some(s) = n.borrow_mut().as_mut() {
                s.saved = true;
            }
        });
        invalidate();
    }
}

fn pinned() -> bool {
    crate::settings::bool_of("notes_pin", false)
}

fn open() -> bool {
    ui::register(CLASS, Some(proc_), true);
    let ex = WS_EX_TOOLWINDOW | if pinned() { WS_EX_TOPMOST } else { WINDOW_EX_STYLE(0) };
    let Some(hwnd) = popup(ex) else { return false };
    let Some(surf) = Surface::new(hwnd) else { return false };
    let edit = ui::create_edit(hwnd, 10, true);
    let font = ui::edit_font(hwnd, 15.0);
    ui::set_font(edit, font);
    let brush = unsafe { CreateSolidBrush(ui::colorref(PAPER)) };
    NOTES.with(|n| *n.borrow_mut() = Some(Notes { hwnd, edit, surf: Some(surf), font, brush, loading: false, saved: true, hover: None, hits: Hits::default() }));
    layout();
    true
}

fn layout() {
    NOTES.with(|n| {
        if let Some(s) = n.borrow().as_ref() {
            let (w, h) = s.surf.as_ref().map(|x| x.size()).unwrap_or((0.0, 0.0));
            ui::place_child(s.edit, rect(14.0, 30.0, w - 10.0, h - 8.0));
        }
    });
}

fn invalidate() {
    NOTES.with(|n| {
        if let Some(s) = n.borrow().as_ref() {
            unsafe {
                let _ = InvalidateRect(s.hwnd, None, false);
            }
        }
    });
    if ui::test_mode() {
        render();
    }
}

fn render() {
    NOTES.with(|n| {
        let mut g = n.borrow_mut();
        let Some(st) = g.as_mut() else { return };
        let Some(mut surf) = st.surf.take() else { return };
        let mut hits = Hits::default();
        let hover = st.hover;
        surf.draw("TzkNotesWindow", |pen, vw, vh| paint(pen, vw, vh, hover, &mut hits));
        st.surf = Some(surf);
        st.hits = hits;
    });
}

/// 枠の無いウィンドウ (Mac版の付箋と同じく紙だけ)。前の位置と大きさを覚えている。
fn popup(ex: WINDOW_EX_STYLE) -> Option<HWND> {
    unsafe {
        let wa = ui::work_area(ui::cursor());
        let d = windows::Win32::UI::HiDpi::GetDpiForSystem().max(96) as f32 / 96.0;
        let (ww, wh) = ((W * d) as i32, (H * d) as i32);
        let (mut x, mut y) = ui::load_pos("notes_pos").unwrap_or(((wa.left + wa.right - ww) / 2, (wa.top + wa.bottom - wh) / 2));
        if ui::test_mode() {
            x = -32000;
            y = -32000;
        }
        let t = windows::core::HSTRING::from("付箋");
        let inst = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap_or_default();
        CreateWindowExW(ex, CLASS, &t, WS_POPUP | WS_CLIPCHILDREN, x, y, ww, wh, None, None, inst, None).ok()
    }
}

fn paint(pen: &Pen, vw: f32, vh: f32, hover: Option<Hit>, hits: &mut Hits<Hit>) {
    pen.fill(rect(0.0, 0.0, vw, vh), 0.0, rgba(EDGE, 1.0));
    pen.fill(rect(1.0, 1.0, vw - 1.0, vh - 1.0), 0.0, rgba(PAPER, 1.0));
    // テープ (半分はウィンドウの外なので、内側だけ描く)
    let tl = (vw - 72.0) / 2.0;
    pen.fill(rect(tl, 0.0, tl + 72.0, 7.0), 0.0, rgba(0xc8c4b8, 0.55));
    if let Some(f) = ui::text_format(&pen.dw, 9.0, true) {
        pen.text("付箋", &f, 10.0, 11.0 - 7.0, 100.0, rgba(TITLE, 1.0));
    }
    let x = rect(vw - 24.0, 2.0, vw - 6.0, 22.0);
    if hover == Some(Hit::Close) {
        pen.fill(x, 4.0, rgba(CROSS, 0.12));
    }
    pen.text_center("×", &pen.f.desc, x, rgba(CROSS, 1.0));
    hits.add(x, Hit::Close);
}


pub fn toggle() {
    let existing = NOTES.with(|n| n.borrow().as_ref().map(|s| s.hwnd));
    if let Some(h) = existing {
        if unsafe { IsWindowVisible(h).as_bool() && GetForegroundWindow() == h } {
            hide();
            return;
        }
    } else if !open() {
        return;
    }
    // 欄の字を変えるとEN_CHANGEがすぐ届くので、借りるのを終えてから変える
    let edit = NOTES.with(|n| {
        let mut g = n.borrow_mut();
        let s = g.as_mut()?;
        s.loading = true;
        Some(s.edit)
    });
    if let Some(e) = edit {
        ui::set_text(e, &load_notes());
    }
    NOTES.with(|n| {
        if let Some(s) = n.borrow_mut().as_mut() {
            s.loading = false;
            s.saved = true;
        }
    });
    let (hwnd, edit) = NOTES.with(|n| n.borrow().as_ref().map(|s| (s.hwnd, s.edit))).unwrap_or_default();
    ui::show_frame(hwnd);
    unsafe {
        if !ui::test_mode() {
            let _ = SetFocus(edit);
        }
        // 書いた所の続きから
        let len = ui::get_text(edit).encode_utf16().count();
        SendMessageW(edit, EM_SETSEL, WPARAM(len), LPARAM(len as isize));
    }
    invalidate();
}

pub fn hide() {
    save_notes();
    NOTES.with(|n| {
        if let Some(s) = n.borrow().as_ref() {
            unsafe {
                let _ = ShowWindow(s.hwnd, SW_HIDE);
            }
        }
    });
}

pub fn is_visible() -> bool {
    NOTES.with(|n| n.borrow().as_ref().map(|s| unsafe { IsWindowVisible(s.hwnd).as_bool() }).unwrap_or(false))
}

pub fn destroy() {
    let h = NOTES.with(|n| n.borrow().as_ref().map(|s| s.hwnd));
    if let Some(h) = h {
        save_notes();
        unsafe {
            let _ = DestroyWindow(h);
        }
    }
}

/// 試験用: 欄の字を置き換える (打ったのと同じく保存まで進む)。
pub fn test_set(text: &str) {
    if !is_visible() {
        toggle();
    }
    let edit = NOTES.with(|n| n.borrow().as_ref().map(|s| s.edit));
    if let Some(e) = edit {
        ui::set_text(e, text);
        save_notes();
    }
}

fn press(h: Hit) {
    match h {
        Hit::Close => hide(),
    }
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            render();
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_NCHITTEST => {
            // 上の帯で動かし、縁で大きさを変える
            let mut r = RECT::default();
            let _ = GetWindowRect(hwnd, &mut r);
            let (x, y) = ((lp.0 as i16) as i32, ((lp.0 >> 16) as i16) as i32);
            let d = ui::dpi_of(hwnd);
            let e = (6.0 * d) as i32;
            let (l, rr, t, b) = (x < r.left + e, x >= r.right - e, y < r.top + e, y >= r.bottom - e);
            let hit = match (l, rr, t, b) {
                (true, _, true, _) => HTTOPLEFT,
                (_, true, true, _) => HTTOPRIGHT,
                (true, _, _, true) => HTBOTTOMLEFT,
                (_, true, _, true) => HTBOTTOMRIGHT,
                (true, ..) => HTLEFT,
                (_, true, ..) => HTRIGHT,
                (_, _, true, _) => HTTOP,
                (.., true) => HTBOTTOM,
                _ if y < r.top + (26.0 * d) as i32 && x < r.right - (26.0 * d) as i32 => HTCAPTION,
                _ => HTCLIENT,
            };
            LRESULT(hit as isize)
        }
        WM_EXITSIZEMOVE => {
            let mut r = RECT::default();
            let _ = GetWindowRect(hwnd, &mut r);
            ui::save_pos("notes_pos", r.left, r.top);
            LRESULT(0)
        }
        WM_SIZE => {
            layout();
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_SETFOCUS => {
            if let Some(e) = NOTES.with(|n| n.borrow().as_ref().map(|s| s.edit)) {
                let _ = SetFocus(e);
            }
            LRESULT(0)
        }
        WM_CTLCOLOREDIT => {
            let brush = NOTES.with(|n| n.borrow().as_ref().map(|s| s.brush)).unwrap_or_default();
            ui::edit_colors(wp, PAPER, brush)
        }
        WM_COMMAND => {
            let code = ((wp.0 >> 16) & 0xffff) as u32;
            if code == EN_CHANGE {
                let loading = NOTES.with(|n| {
                    let mut g = n.borrow_mut();
                    let s = g.as_mut()?;
                    if !s.loading {
                        s.saved = false;
                    }
                    Some(s.loading)
                });
                if loading == Some(false) {
                    // 打ち終わって少ししたら保存する
                    SetTimer(hwnd, TIMER_SAVE, 600, None);
                    invalidate();
                }
            }
            LRESULT(0)
        }
        WM_TIMER => {
            let _ = KillTimer(hwnd, TIMER_SAVE);
            save_notes();
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            ui::track_leave(hwnd);
            let (x, y) = ui::mouse_dip(hwnd, lp);
            let changed = NOTES.with(|n| {
                let mut g = n.borrow_mut();
                let s = g.as_mut()?;
                let h = s.hits.at(x, y);
                (s.hover != h).then(|| s.hover = h)
            });
            if changed.is_some() {
                invalidate();
            }
            LRESULT(0)
        }
        ui::WM_MOUSELEAVE => {
            if NOTES.with(|n| n.borrow_mut().as_mut().and_then(|s| s.hover.take())).is_some() {
                invalidate();
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = ui::mouse_dip(hwnd, lp);
            if let Some(h) = NOTES.with(|n| n.borrow().as_ref().and_then(|s| s.hits.at(x, y))) {
                press(h);
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let r = &*(lp.0 as *const RECT);
            let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            NOTES.with(|n| {
                if let Some(s) = n.borrow_mut().as_mut() {
                    let old = s.font;
                    s.font = ui::edit_font(hwnd, 15.0);
                    ui::set_font(s.edit, s.font);
                    let _ = DeleteObject(old);
                }
            });
            layout();
            LRESULT(0)
        }
        WM_CLOSE => {
            hide();
            LRESULT(0)
        }
        WM_DESTROY => {
            NOTES.with(|n| {
                if let Some(mut s) = n.borrow_mut().take() {
                    if let Some(mut surf) = s.surf.take() {
                        surf.release();
                    }
                    let _ = DeleteObject(s.font);
                    let _ = DeleteObject(s.brush);
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// 選んだ文を付箋の終わりに書き足す (Mac版の「選択テキストを付箋に送る」)。開いていれば欄も書き換える。
pub fn append(text: &str) {
    let mut body = std::fs::read_to_string(notes_path()).unwrap_or_default().replace("\r\n", "\n");
    if !body.is_empty() && !body.ends_with('\n') {
        body.push('\n');
    }
    body.push_str(text.trim_end());
    body.push('\n');
    let _ = std::fs::write(notes_path(), &body);
    let edit = NOTES.with(|n| {
        let mut g = n.borrow_mut();
        let s = g.as_mut()?;
        s.loading = true;
        Some(s.edit)
    });
    if let Some(e) = edit {
        ui::set_text(e, &load_notes());
        NOTES.with(|n| {
            if let Some(s) = n.borrow_mut().as_mut() {
                s.loading = false;
                s.saved = true;
            }
        });
    }
}

/// 校正メモの行の頭 (消す時にこれで見分ける。自分で書いた行は消さない)。
const MEMO_MARK: &str = "校正：";
/// この行数を超えるごとに知らせる (Mac版のTuinazooKeyProofreadMemoMilestone)
const MEMO_STEP: usize = 50;

fn memo_count(body: &str) -> usize {
    body.lines().filter(|l| l.starts_with(MEMO_MARK)).count()
}

/// 校正の知らせを付箋に溜める (付箋を開いている時)。行数が節目を超えたら、校正メモの行だけを消すか聞く。
pub fn add_proofread(lines: &[String]) {
    for l in lines {
        append(l);
    }
    let body = std::fs::read_to_string(notes_path()).unwrap_or_default();
    let n = memo_count(&body);
    let last = crate::settings::get("proofread_memo_milestone").and_then(|s| s.parse::<usize>().ok()).unwrap_or(0);
    let step = n / MEMO_STEP * MEMO_STEP;
    if step == 0 || step <= last {
        return;
    }
    crate::settings::set("proofread_memo_milestone", &step.to_string());
    crate::maki::say(&format!("校正メモが{step}行を超えました"));
    if crate::ui::test_mode() {
        return;
    }
    let msg = format!("付箋に溜まった校正メモが{n}行になっています。校正メモの行だけを消しますか？（自分のメモは消えません）");
    let r = unsafe {
        windows::Win32::UI::WindowsAndMessaging::MessageBoxW(
            None,
            &windows::core::HSTRING::from(msg),
            windows::core::w!("校正メモを消す"),
            windows::Win32::UI::WindowsAndMessaging::MB_YESNO | windows::Win32::UI::WindowsAndMessaging::MB_ICONQUESTION,
        )
    };
    if r == windows::Win32::UI::WindowsAndMessaging::IDYES {
        clear_proofread();
    }
}

/// 校正メモの行だけを消す。
pub fn clear_proofread() {
    let body = std::fs::read_to_string(notes_path()).unwrap_or_default().replace("\r\n", "\n");
    let kept: String = body.lines().filter(|l| !l.starts_with(MEMO_MARK)).map(|l| format!("{l}\n")).collect();
    let _ = std::fs::write(notes_path(), &kept);
    crate::settings::set("proofread_memo_milestone", "0");
    let edit = NOTES.with(|n| {
        let mut g = n.borrow_mut();
        let s = g.as_mut()?;
        s.loading = true;
        Some(s.edit)
    });
    if let Some(e) = edit {
        ui::set_text(e, &load_notes());
        NOTES.with(|n| {
            if let Some(s) = n.borrow_mut().as_mut() {
                s.loading = false;
            }
        });
    }
}
