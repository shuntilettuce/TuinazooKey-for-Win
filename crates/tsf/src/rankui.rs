//! そのほかの単語の順位 (Mac版と同じ役目): ユーザ辞書にない単語の、候補の順位を上げ下げする。
//!
//! 単語と読みを書いて「追加」すると▼ (1段階下げる) になり、行の▲▼で変える。候補のウィンドウのCtrl+Shift+↑↓で変えた語もここに並ぶ。
//! 順位は学習の記録 (history.tsv) に書くので、次の変換から効く。

use std::cell::RefCell;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_ALIASED;
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;
use windows::Win32::Graphics::Gdi::{CreateSolidBrush, DeleteObject, InvalidateRect, HBRUSH, HFONT};
use windows::Win32::UI::Input::KeyboardAndMouse::{SetFocus, VK_RETURN, VK_TAB};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::dictui::{field, icon_format};
use crate::ui::{self, rect, rgba, Hits, Pen, Surface};
use tzk_core::store::RANK_MAX;

const CLASS: PCWSTR = w!("TzkRankWindow");
const W: f32 = 520.0;
const H: f32 = 420.0;
const ROW: f32 = 25.0;
const HEAD_H: f32 = 24.0;
const LIST_TOP: f32 = 142.0;
const BG: u32 = 0xececec;
const INK: u32 = 0x242424;
const SUB: u32 = 0x6e6e6e;
const ID_SURFACE: usize = 31;
const ID_READING: usize = 32;
/// 列の左端 (表の左からの距離): 段・単語・読み
const COL: [f32; 3] = [100.0, 150.0, 300.0];
const SORTS: [&str; 3] = ["登録順", "読み順", "段階順"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hit {
    Add,
    Sort,
    Up(usize),
    Down(usize),
    Delete(usize),
}

struct Fonts {
    head: IDWriteTextFormat,
    note: IDWriteTextFormat,
    label: IDWriteTextFormat,
    small: IDWriteTextFormat,
    icon: IDWriteTextFormat,
}

/// 表の1行: (読み, 単語, 段)
type Row = (String, String, i32);

struct Win {
    hwnd: HWND,
    surface: HWND,
    reading: HWND,
    surf: Option<Surface>,
    fonts: Option<Fonts>,
    font: HFONT,
    brush: HBRUSH,
    /// 登録した順。標準に戻した語も、ウィンドウを閉じるまでは残す (▲▼を続けて押せるように)
    rows: Vec<Row>,
    sort: usize,
    scroll: f32,
    status: String,
    hover: Option<Hit>,
    hits: Hits<Hit>,
}

thread_local! {
    static WIN: RefCell<Option<Win>> = const { RefCell::new(None) };
}

/// 段を1つ変えて覚える。返り値は変えた後の段と知らせ。
pub fn step(reading: &str, surface: &str, d: i32) -> (i32, String) {
    let mut h = crate::shared::history().lock().unwrap_or_else(|p| p.into_inner());
    h.refresh();
    let word = if d > 0 { "上げ" } else { "下げ" };
    let cur = h.rank(reading, surface);
    if (cur + d).abs() > RANK_MAX {
        return (cur, format!("『{surface}』の順位はこれ以上{word}られません"));
    }
    let level = h.set_rank(reading, surface, cur + d);
    crate::diag(&format!("RANK [{reading}] [{surface}] {level}"));
    let msg = if level == 0 { format!("『{surface}』の順位を標準に戻しました") } else { format!("『{surface}』の順位を{word}ました（{}）", tzk_core::compose::rank_mark(level)) };
    (level, msg)
}

/// 学習の記録から読み直す。ユーザ辞書の単語は、辞書の表で扱うので出さない。
fn merge(old: &[Row]) -> Vec<Row> {
    let words = crate::shared::user_words();
    let mut h = crate::shared::history().lock().unwrap_or_else(|p| p.into_inner());
    h.refresh();
    let mut rows: Vec<Row> = old.iter().map(|(r, s, _)| (r.clone(), s.clone(), h.rank(r, s))).collect();
    for x in h.ranked() {
        if !rows.iter().any(|o| o.0 == x.0 && o.1 == x.1) {
            rows.push(x);
        }
    }
    rows.retain(|(r, s, _)| !words.iter().any(|w| &w.reading == r && &w.surface == s));
    rows
}

fn reload() {
    let old = WIN.with(|x| x.borrow().as_ref().map(|s| s.rows.clone())).unwrap_or_default();
    let rows = merge(&old);
    WIN.with(|x| {
        if let Some(s) = x.borrow_mut().as_mut() {
            s.rows = rows;
        }
    });
    invalidate();
}

/// 並べた順の、rowsの番号。
fn order(s: &Win) -> Vec<usize> {
    let mut v: Vec<usize> = (0..s.rows.len()).collect();
    match s.sort {
        1 => v.sort_by(|&a, &b| s.rows[a].0.cmp(&s.rows[b].0)),
        2 => v.sort_by_key(|&i| -s.rows[i].2),
        _ => {}
    }
    v
}

fn open() -> bool {
    ui::register(CLASS, Some(proc_), true);
    let Some(hwnd) = ui::create_frame(CLASS, "そのほかの単語の順位", W, H, WINDOW_EX_STYLE(0)) else { return false };
    let Some(surf) = Surface::new(hwnd) else { return false };
    let surface = ui::create_edit(hwnd, ID_SURFACE, false);
    let reading = ui::create_edit(hwnd, ID_READING, false);
    let font = ui::edit_font(hwnd, 12.5);
    for e in [surface, reading] {
        ui::set_font(e, font);
        unsafe {
            let _ = SetWindowSubclass(e, Some(field_proc), 1, 0);
        }
    }
    let brush = unsafe { CreateSolidBrush(ui::colorref(0xffffff)) };
    let rows = merge(&[]);
    WIN.with(|x| {
        *x.borrow_mut() = Some(Win { hwnd, surface, reading, surf: Some(surf), fonts: None, font, brush, rows, sort: 0, scroll: 0.0, status: String::new(), hover: None, hits: Hits::default() })
    });
    layout();
    true
}

/// 欄の矩形: (単語, 読み)
fn field_rects(vw: f32) -> [D2D_RECT_F; 2] {
    let w = (vw - 24.0 * 2.0 - 34.0 * 2.0 - 12.0 - 70.0) / 2.0;
    let r = 58.0 + w + 12.0 + 34.0;
    [rect(58.0, 76.0, 58.0 + w, 96.0), rect(r, 76.0, r + w, 96.0)]
}

fn layout() {
    WIN.with(|x| {
        if let Some(s) = x.borrow().as_ref() {
            let (vw, _) = s.surf.as_ref().map(|x| x.size()).unwrap_or((W, H));
            for (e, r) in [s.surface, s.reading].into_iter().zip(field_rects(vw)) {
                ui::place_child(e, rect(r.left + 5.0, r.top + 2.0, r.right - 5.0, r.bottom - 2.0));
                unsafe {
                    let _ = ShowWindow(e, SW_SHOWNOACTIVATE);
                }
            }
        }
    });
}

fn invalidate() {
    WIN.with(|x| {
        if let Some(s) = x.borrow().as_ref() {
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
    WIN.with(|x| {
        let mut g = x.borrow_mut();
        let Some(st) = g.as_mut() else { return };
        let Some(mut surf) = st.surf.take() else { return };
        if st.fonts.is_none() {
            st.fonts = (|| {
                Some(Fonts {
                    head: ui::text_format(&surf.dw, 18.0, true)?,
                    note: ui::text_format(&surf.dw, 9.5, false)?,
                    label: ui::text_format(&surf.dw, 12.5, false)?,
                    small: ui::text_format(&surf.dw, 11.0, false)?,
                    icon: icon_format(&surf.dw)?,
                })
            })();
        }
        let mut hits = Hits::default();
        let s = &*st;
        if let Some(f) = s.fonts.as_ref() {
            surf.draw("TzkRankWindow", |pen, vw, vh| paint(s, f, pen, vw, vh, &mut hits));
        }
        st.surf = Some(surf);
        st.hits = hits;
    });
}

fn paint(st: &Win, f: &Fonts, pen: &Pen, vw: f32, vh: f32, hits: &mut Hits<Hit>) {
    pen.fill(rect(0.0, 0.0, vw, vh), 0.0, rgba(BG, 1.0));
    pen.text_center("そのほかの単語の順位", &f.head, rect(0.0, 8.0, vw, 32.0), rgba(INK, 1.0));
    pen.text_center("ユーザ辞書にない単語は、ここへ単語と読みを書いて追加すると、▲▼で候補の順位を調整できます。", &f.note, rect(0.0, 37.0, vw, 50.0), rgba(0x4d4d4d, 1.0));
    pen.text_center("追加した時点で▼（1段階下げる）になります。順位は次の変換から効きます。", &f.note, rect(0.0, 51.0, vw, 64.0), rgba(0x4d4d4d, 1.0));
    let fr = field_rects(vw);
    for (label, r) in ["単語", "読み"].iter().zip(fr) {
        let (lw, lh) = pen.measure(label, &f.label, 100.0);
        pen.text(label, &f.label, r.left - 6.0 - lw, (r.top + r.bottom - lh) / 2.0, 100.0, rgba(INK, 1.0));
        field(pen, r);
    }
    let add = rect(vw - 24.0 - 62.0, 76.0, vw - 24.0, 96.0);
    ui::mac_button(pen, &f.label, "追加", add, st.hover == Some(Hit::Add), true);
    hits.add(add, Hit::Add);
    // 並べ方と、語の数
    let sort = rect(24.0, 110.0, 24.0 + 96.0, 130.0);
    ui::mac_button(pen, &f.label, "", sort, st.hover == Some(Hit::Sort), true);
    let (_, sh) = pen.measure(SORTS[st.sort], &f.label, 100.0);
    pen.text(SORTS[st.sort], &f.label, sort.left + 8.0, (sort.top + sort.bottom - sh) / 2.0, 100.0, rgba(INK, 1.0));
    let (cx, cy) = (sort.right - 11.0, (sort.top + sort.bottom) / 2.0);
    pen.line(cx - 3.5, cy - 1.5, cx, cy + 2.0, 1.2, rgba(SUB, 1.0));
    pen.line(cx, cy + 2.0, cx + 3.5, cy - 1.5, 1.2, rgba(SUB, 1.0));
    hits.add(sort, Hit::Sort);
    pen.text(&format!("単語数：{}", st.rows.len()), &f.label, sort.right + 10.0, sort.top + 1.0, 200.0, rgba(SUB, 1.0));
    // 表
    let t = rect(24.0, LIST_TOP, vw - 24.0, vh - 34.0);
    pen.fill(t, 0.0, rgba(0xffffff, 1.0));
    pen.fill(rect(t.left, t.top + HEAD_H, t.right, t.top + HEAD_H + 1.0), 0.0, rgba(0xdcdcdc, 1.0));
    for (i, name) in ["順位", "単語", "読み"].iter().enumerate() {
        let x = t.left + COL[i];
        pen.fill(rect(x - 10.0, t.top + 5.0, x - 9.0, t.top + HEAD_H - 5.0), 0.0, rgba(0xdcdcdc, 1.0));
        pen.text(name, &f.small, x, t.top + 5.0, 100.0, rgba(0x4d4d4d, 1.0));
    }
    let top = t.top + HEAD_H + 1.0;
    unsafe {
        pen.rt.PushAxisAlignedClip(&rect(t.left, top, t.right, t.bottom), D2D1_ANTIALIAS_MODE_ALIASED);
    }
    let rows = order(st);
    let accent = crate::candwin::theme().accent;
    let mut k = (st.scroll / ROW) as usize;
    let mut y = top - st.scroll + ROW * k as f32;
    while y < t.bottom {
        if k % 2 == 1 {
            pen.fill(rect(t.left, y, t.right, y + ROW), 0.0, rgba(0xf4f4f4, 1.0));
        }
        if let Some(&i) = rows.get(k) {
            let (r, s, level) = &st.rows[i];
            let mid = y + ROW / 2.0;
            for (h, glyph, font, l, w, on) in [
                (Hit::Up(i), "▲", &f.note, 8.0, 20.0, *level < RANK_MAX),
                (Hit::Down(i), "▼", &f.note, 31.0, 20.0, *level > -RANK_MAX),
                (Hit::Delete(i), "\u{E74D}", &f.icon, 56.0, 26.0, true),
            ] {
                let b = rect(t.left + l, mid - 9.0, t.left + l + w, mid + 9.0);
                ui::mac_button(pen, font, glyph, b, st.hover == Some(h), on);
                hits.add(b, h);
            }
            let mark = if *level == 0 { "標準".to_string() } else { tzk_core::compose::rank_mark(*level) };
            pen.text(&mark, &f.small, t.left + COL[0], mid - 7.5, 60.0, rgba(if *level == 0 { SUB } else { accent }, 1.0));
            pen.text_clip(s, &f.label, t.left + COL[1], mid - 8.5, COL[2] - COL[1] - 10.0, rgba(INK, 1.0));
            pen.text_clip(r, &f.label, t.left + COL[2], mid - 8.5, t.right - 14.0 - t.left - COL[2], rgba(INK, 1.0));
        }
        y += ROW;
        k += 1;
    }
    if rows.is_empty() {
        pen.text_center("まだ何もありません。単語と読みを書いて「追加」を押すか、候補のウィンドウでCtrl+Shift+↑↓を押すと並びます", &f.note, rect(t.left, top + 40.0, t.right, top + 60.0), rgba(SUB, 1.0));
    }
    unsafe {
        pen.rt.PopAxisAlignedClip();
    }
    pen.scrollbar(t.right - 7.0, top, t.bottom - top, st.scroll, rows.len() as f32 * ROW);
    if !st.status.is_empty() {
        pen.text_clip(&st.status, &f.small, 26.0, vh - 26.0, vw - 52.0, rgba(INK, 0.85));
    }
}

fn set_status(s: impl Into<String>) {
    let s = s.into();
    WIN.with(|x| {
        if let Some(st) = x.borrow_mut().as_mut() {
            st.status = s;
        }
    });
    invalidate();
}

/// 「追加」: 単語と読みを▼ (1段階下げる) で足す。
fn add() {
    let Some((se, re)) = WIN.with(|x| x.borrow().as_ref().map(|s| (s.surface, s.reading))) else { return };
    let (s, r) = (ui::get_text(se).trim().to_string(), crate::dictui::normalize_reading(&ui::get_text(re)));
    if s.is_empty() || r.is_empty() {
        return set_status("単語と読みの両方を打ってください");
    }
    if r.chars().any(|c| !tzk_core::text::is_kana(c) && c != 'ー' && !c.is_ascii_alphanumeric()) {
        return set_status("読みは仮名で打ってください");
    }
    if crate::shared::user_words().iter().any(|w| w.reading == r && w.surface == s) {
        return set_status(format!("「{s}」（{r}）はユーザ辞書にあります。辞書の表の▲▼で調整してください"));
    }
    reload();
    if WIN.with(|x| x.borrow().as_ref().map(|w| w.rows.iter().any(|x| x.0 == r && x.1 == s && x.2 != 0)).unwrap_or(false)) {
        return set_status(format!("「{s}」（{r}）はもう表にあります"));
    }
    let (_, msg) = step(&r, &s, -1);
    ui::set_text(se, "");
    ui::set_text(re, "");
    reload();
    set_status(msg);
    if !ui::test_mode() {
        unsafe {
            let _ = SetFocus(se);
        }
    }
}

fn row(i: usize) -> Option<Row> {
    WIN.with(|x| x.borrow().as_ref().and_then(|s| s.rows.get(i).cloned()))
}

fn sort_menu() {
    let Some((hwnd, cur, r)) = WIN.with(|x| x.borrow().as_ref().and_then(|s| Some((s.hwnd, s.sort, s.hits.rect_of(Hit::Sort)?)))) else { return };
    let pick = unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        for (i, lab) in SORTS.iter().enumerate() {
            let _ = AppendMenuW(m, MF_STRING | if i == cur { MF_CHECKED } else { MF_UNCHECKED }, i + 1, &HSTRING::from(*lab));
        }
        crate::dictui::popup(m, hwnd, r)
    };
    if pick > 0 {
        WIN.with(|x| {
            if let Some(s) = x.borrow_mut().as_mut() {
                s.sort = pick - 1;
                s.scroll = 0.0;
            }
        });
        invalidate();
    }
}

fn press(h: Hit) {
    match h {
        Hit::Add => add(),
        Hit::Sort => sort_menu(),
        Hit::Up(i) | Hit::Down(i) => {
            let Some((r, s, _)) = row(i) else { return };
            let (level, msg) = step(&r, &s, if matches!(h, Hit::Up(_)) { 1 } else { -1 });
            WIN.with(|x| {
                if let Some(x) = x.borrow_mut().as_mut().and_then(|w| w.rows.get_mut(i)) {
                    x.2 = level;
                }
            });
            set_status(msg);
        }
        Hit::Delete(i) => {
            let Some((r, s, _)) = row(i) else { return };
            crate::shared::history().lock().unwrap_or_else(|p| p.into_inner()).set_rank(&r, &s, 0);
            WIN.with(|x| {
                if let Some(w) = x.borrow_mut().as_mut() {
                    w.rows.remove(i);
                    w.hover = None;
                }
            });
            set_status(format!("『{s}』を消し、順位を標準に戻しました"));
        }
    }
}

pub fn toggle() {
    match WIN.with(|x| x.borrow().as_ref().map(|s| s.hwnd)) {
        Some(h) if unsafe { IsWindowVisible(h).as_bool() && GetForegroundWindow() == h } => return destroy(),
        Some(_) => reload(),
        None if !open() => return,
        None => {}
    }
    let hwnd = WIN.with(|x| x.borrow().as_ref().map(|s| s.hwnd)).unwrap_or_default();
    ui::show_frame(hwnd);
    invalidate();
}

pub fn destroy() {
    if let Some(h) = WIN.with(|x| x.borrow().as_ref().map(|s| s.hwnd)) {
        unsafe {
            let _ = DestroyWindow(h);
        }
    }
}

/// 試験用: 単語と読みを入れて「追加」を押す。
pub fn test_add(reading: &str, surface: &str) {
    if WIN.with(|x| x.borrow().is_none()) {
        toggle();
    }
    if let Some((s, r)) = WIN.with(|x| x.borrow().as_ref().map(|s| (s.surface, s.reading))) {
        ui::set_text(s, surface);
        ui::set_text(r, reading);
    }
    add();
}

unsafe extern "system" fn field_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    match msg {
        WM_KEYDOWN if wp.0 as u16 == VK_RETURN.0 => {
            add();
            return LRESULT(0);
        }
        WM_KEYDOWN if wp.0 as u16 == VK_TAB.0 => {
            if let Some(o) = WIN.with(|x| x.borrow().as_ref().map(|s| if hwnd == s.surface { s.reading } else { s.surface })) {
                let _ = SetFocus(o);
                SendMessageW(o, 0x00B1, WPARAM(0), LPARAM(-1));
            }
            return LRESULT(0);
        }
        WM_CHAR if matches!(wp.0, 9 | 13 | 27) => return LRESULT(0),
        _ => {}
    }
    DefSubclassProc(hwnd, msg, wp, lp)
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ACTIVATE => {
            // 候補のウィンドウで変えたかもしれないので読み直す
            if (wp.0 & 0xffff) != 0 {
                reload();
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp.0 >> 16) & 0xffff) as i16 as f32;
            WIN.with(|x| {
                if let Some(s) = x.borrow_mut().as_mut() {
                    let (_, vh) = s.surf.as_ref().map(|x| x.size()).unwrap_or((W, H));
                    let view = vh - 34.0 - (LIST_TOP + HEAD_H + 1.0);
                    s.scroll = (s.scroll - delta / 120.0 * ROW * 3.0).clamp(0.0, (s.rows.len() as f32 * ROW - view).max(0.0));
                }
            });
            invalidate();
            LRESULT(0)
        }
        WM_CLOSE => {
            destroy();
            LRESULT(0)
        }
        WM_PAINT => {
            render();
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_SIZE => {
            layout();
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            let mm = &mut *(lp.0 as *mut MINMAXINFO);
            let d = ui::dpi_of(hwnd);
            mm.ptMinTrackSize = POINT { x: (440.0 * d) as i32, y: (300.0 * d) as i32 };
            LRESULT(0)
        }
        WM_CTLCOLOREDIT => {
            let brush = WIN.with(|x| x.borrow().as_ref().map(|s| s.brush)).unwrap_or_default();
            ui::edit_colors(wp, 0xffffff, brush)
        }
        WM_MOUSEMOVE => {
            ui::track_leave(hwnd);
            let (x, y) = ui::mouse_dip(hwnd, lp);
            let changed = WIN.with(|w| {
                let mut g = w.borrow_mut();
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
            if WIN.with(|x| x.borrow_mut().as_mut().and_then(|s| s.hover.take())).is_some() {
                invalidate();
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = ui::mouse_dip(hwnd, lp);
            if let Some(h) = WIN.with(|w| w.borrow().as_ref().and_then(|s| s.hits.at(x, y))) {
                press(h);
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let r = &*(lp.0 as *const RECT);
            let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            WIN.with(|x| {
                if let Some(s) = x.borrow_mut().as_mut() {
                    let old = s.font;
                    s.font = ui::edit_font(hwnd, 12.5);
                    for e in [s.surface, s.reading] {
                        ui::set_font(e, s.font);
                    }
                    let _ = DeleteObject(old);
                }
            });
            layout();
            LRESULT(0)
        }
        WM_DESTROY => {
            WIN.with(|x| {
                if let Some(mut s) = x.borrow_mut().take() {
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
