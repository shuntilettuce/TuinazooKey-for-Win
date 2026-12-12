//! とらのまき: 定型文のパネル (Mac版と同じ形と中身)。フォーカスを取らない浮きウィンドウ。
//!
//! 中身は「とらのまき」フォルダの .txt。フォルダの直下の物が「★よく使う」、下のフォルダが棚。
//! 棚を押すとその中の物が出る。物を押すと、その字を文書のカーソルの所に入れる。
//! 初めて開いた時は、Mac版と同じ3つ (お世話になっております・原稿用/ダッシュ・原稿用/リーダー) を作る。

use std::cell::RefCell;
use std::path::PathBuf;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_ALIASED;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::ui::{self, rect, rgba, Drag, Hits, Pen};

const CLASS: PCWSTR = w!("TuinazookeyToranomaki");
// Mac版の画面で測った値
const W: f32 = 340.0;
const H: f32 = 304.0;
const BG: u32 = 0xececec;
const INK: u32 = 0x242424;
const STAR: u32 = 0xd35018;
const ROW_L: f32 = 19.0;
const ROW_R: f32 = 321.0;
const BTN_H: f32 = 22.0;
/// 中身の始まり (★よく使う の見出しの上)
const BODY: f32 = 40.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hit {
    Head,
    Folder,
    Close,
    Pinned(usize),
    Shelf(usize),
    Item(usize),
}

/// (表示する名前, ファイル)
type Entry = (String, PathBuf);

struct Data {
    pinned: Vec<Entry>,
    shelves: Vec<(String, Vec<Entry>)>,
}

struct Fonts {
    title: IDWriteTextFormat,
    star: IDWriteTextFormat,
    btn: IDWriteTextFormat,
    btn_b: IDWriteTextFormat,
    item: IDWriteTextFormat,
}

struct Tora {
    hwnd: HWND,
    gfx: crate::candwin::Gfx,
    ui_fonts: ui::Fonts,
    fonts: Fonts,
    data: Data,
    shelf: usize,
    scroll: f32,
    content_h: f32,
    hover: Option<Hit>,
    hits: Hits<Hit>,
    drag: Drag,
    pos: (i32, i32),
}

thread_local! {
    static T: RefCell<Option<Tora>> = const { RefCell::new(None) };
}

pub fn folder() -> PathBuf {
    crate::shared::user_dir().join("とらのまき")
}

/// 初めての時はMac版と同じ物を作る。
fn seed() {
    let dir = folder();
    if dir.exists() {
        return;
    }
    let _ = std::fs::create_dir_all(dir.join("原稿用"));
    let _ = std::fs::write(dir.join("お世話になっております.txt"), "お世話になっております。");
    let _ = std::fs::write(dir.join("原稿用").join("ダッシュ.txt"), "――");
    let _ = std::fs::write(dir.join("原稿用").join("リーダー.txt"), "……");
}

fn entries(dir: &std::path::Path) -> (Vec<Entry>, Vec<PathBuf>) {
    let mut files = Vec::new();
    let mut dirs = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                dirs.push(p);
            } else if p.extension().map(|x| x.eq_ignore_ascii_case("txt")).unwrap_or(false) {
                let name = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                files.push((name, p));
            }
        }
    }
    files.sort();
    dirs.sort();
    (files, dirs)
}

fn load() -> Data {
    seed();
    let (pinned, dirs) = entries(&folder());
    let shelves = dirs
        .into_iter()
        .map(|d| {
            let name = d.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            (name, entries(&d).0)
        })
        .collect();
    Data { pinned, shelves }
}

fn fmt(dw: &IDWriteFactory, size: f32, weight: DWRITE_FONT_WEIGHT) -> Option<IDWriteTextFormat> {
    unsafe {
        let f = dw.CreateTextFormat(w!("Yu Gothic UI"), None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("ja-jp")).ok()?;
        let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        Some(f)
    }
}

fn ensure() -> bool {
    if T.with(|t| t.borrow().is_some()) {
        return true;
    }
    ui::register(CLASS, Some(proc_), false);
    let Some(gfx) = crate::candwin::Gfx::new() else { return false };
    let Some(ui_fonts) = ui::fonts(&gfx.dw) else { return false };
    let fonts = (|| {
        Some(Fonts {
            title: fmt(&gfx.dw, 13.5, DWRITE_FONT_WEIGHT_BOLD)?,
            star: fmt(&gfx.dw, 11.0, DWRITE_FONT_WEIGHT_BOLD)?,
            btn: fmt(&gfx.dw, 12.0, DWRITE_FONT_WEIGHT_NORMAL)?,
            btn_b: fmt(&gfx.dw, 12.0, DWRITE_FONT_WEIGHT_BOLD)?,
            item: fmt(&gfx.dw, 13.0, DWRITE_FONT_WEIGHT_NORMAL)?,
        })
    })();
    let Some(fonts) = fonts else { return false };
    let Some(hwnd) = ui::create_float(CLASS) else { return false };
    T.with(|t| {
        *t.borrow_mut() = Some(Tora {
            hwnd,
            gfx,
            ui_fonts,
            fonts,
            data: Data { pinned: Vec::new(), shelves: Vec::new() },
            shelf: 0,
            scroll: 0.0,
            content_h: 0.0,
            hover: None,
            hits: Hits::default(),
            drag: Drag::default(),
            pos: (0, 0),
        })
    });
    true
}

/// 置き場所: 巻物が出ていればその右下の下 (Mac版と同じ)、無ければ文字の下、それも無ければ画面の右下。
fn place(hwnd: HWND) -> (i32, i32) {
    if let Some(p) = ui::load_pos("tora_pos") {
        return p;
    }
    let d = ui::dpi_of(hwnd);
    let (pw, ph) = ((W * d) as i32, (H * d) as i32);
    let anchor = crate::service::caret_anchor();
    let pt = anchor.map(|r| windows::Win32::Foundation::POINT { x: r.left, y: r.bottom }).unwrap_or_else(ui::cursor);
    let wa = ui::work_area(pt);
    let (x, y) = match crate::maki::frame() {
        Some(m) => (m.right + (20.0 * d) as i32 - pw, m.bottom + (8.0 * d) as i32),
        None => match anchor {
            Some(a) => (a.left, a.bottom + (24.0 * d) as i32),
            None => (wa.right - pw - (24.0 * d) as i32, wa.bottom - ph - (24.0 * d) as i32),
        },
    };
    (x.min(wa.right - pw).max(wa.left), y.min(wa.bottom - ph).max(wa.top))
}

fn redraw() {
    T.with(|t| {
        let mut g = t.borrow_mut();
        let Some(st) = g.as_mut() else { return };
        let mut hits = Hits::default();
        let mut content = 0.0;
        let (x, y) = st.pos;
        let s = &*st;
        ui::float_with(s.hwnd, &s.gfx, &s.ui_fonts, x, y, W, H, false, |pen| content = paint(s, pen, &mut hits));
        st.hits = hits;
        st.content_h = content;
    });
}

/// macOSの白いボタン。left = trueなら字を左に寄せる。
fn button(pen: &Pen, f: &IDWriteTextFormat, label: &str, r: D2D_RECT_F, left: bool, hot: bool) {
    pen.fill(rect(r.left - 0.5, r.top - 0.5, r.right + 0.5, r.bottom + 1.0), 5.5, rgba(0x000000, 0.17));
    pen.fill(r, 5.0, rgba(if hot { 0xf2f2f2 } else { 0xffffff }, 1.0));
    let Some((l, tw, th)) = pen.layout(label, f, 2000.0) else { return };
    let x = if left { r.left + 12.0 } else { (r.left + r.right - tw) / 2.0 };
    unsafe {
        pen.rt.PushAxisAlignedClip(&rect(r.left + 4.0, r.top, r.right - 4.0, r.bottom), D2D1_ANTIALIAS_MODE_ALIASED);
    }
    pen.draw(&l, x, (r.top + r.bottom - th) / 2.0, rgba(INK, 1.0));
    unsafe {
        pen.rt.PopAxisAlignedClip();
    }
}

/// 描いて、中身の高さを返す。
fn paint(st: &Tora, pen: &Pen, hits: &mut Hits<Hit>) -> f32 {
    let f = &st.fonts;
    // 地と影 (macOSのパネル)
    for i in 0..5 {
        let g = 5.0 - i as f32;
        pen.fill(rect(-g, -g + 2.0, W + g, H + g + 2.0), g, rgba(0x000000, 0.025));
    }
    // Mac版のパネルは角が丸くない
    pen.fill(rect(0.0, 0.0, W, H), 0.0, rgba(BG, 1.0));
    hits.add(rect(0.0, 0.0, W, BODY), Hit::Head);
    // 見出し・フォルダを開く・閉じる
    if let Some((l, _, th)) = pen.layout("とらのまき", &f.title, 300.0) {
        pen.draw(&l, 15.0, 22.0 - th / 2.0, rgba(INK, 1.0));
    }
    let close = rect(271.0, 13.0, 321.0, 33.0);
    let open = rect(167.0, 13.0, 249.0, 33.0);
    button(pen, &f.btn, "フォルダを開く", open, false, st.hover == Some(Hit::Folder));
    button(pen, &f.btn, "閉じる", close, false, st.hover == Some(Hit::Close));
    hits.add(open, Hit::Folder);
    hits.add(close, Hit::Close);
    // 中身 (送れる)
    unsafe {
        pen.rt.PushAxisAlignedClip(&rect(0.0, BODY, W, H - 6.0), D2D1_ANTIALIAS_MODE_ALIASED);
    }
    let mut y = BODY - st.scroll;
    if !st.data.pinned.is_empty() {
        if let Some((l, _, th)) = pen.layout("★よく使う", &f.star, 300.0) {
            pen.draw(&l, 15.0, y + 11.0 - th / 2.0, rgba(STAR, 1.0));
        }
        y += 23.0;
        // よく使う物は、名前の幅のボタンを左から並べる
        let mut x = ROW_L;
        for (i, (name, _)) in st.data.pinned.iter().enumerate() {
            let w = (pen.measure(name, &f.btn, 2000.0).0 + 24.0).min(ROW_R - ROW_L);
            if x + w > ROW_R && x > ROW_L {
                x = ROW_L;
                y += 30.0;
            }
            let r = rect(x, y, x + w, y + BTN_H);
            button(pen, &f.btn, name, r, false, st.hover == Some(Hit::Pinned(i)));
            hits.add(r, Hit::Pinned(i));
            x = r.right + 8.0;
        }
        y += BTN_H + 9.0;
    }
    for (si, (name, items)) in st.data.shelves.iter().enumerate() {
        let r = rect(ROW_L, y, ROW_R, y + BTN_H);
        button(pen, &f.btn_b, name, r, false, st.hover == Some(Hit::Shelf(si)));
        hits.add(r, Hit::Shelf(si));
        y += BTN_H + 11.0;
        if si == st.shelf {
            if items.is_empty() {
                let (_, th) = pen.text("この棚には、まだ項目がありません。「フォルダを開く」からフォルダを開いて、テキストファイルを置いてください。", &f.item, ROW_L, y, ROW_R - ROW_L, rgba(0x7f7f7f, 1.0));
                y += th + 10.0;
            }
            for (ii, (item, _)) in items.iter().enumerate() {
                let r = rect(ROW_L, y, ROW_R, y + BTN_H);
                button(pen, &f.item, item, r, true, st.hover == Some(Hit::Item(ii)));
                hits.add(r, Hit::Item(ii));
                y += BTN_H + 8.0;
            }
        }
    }
    unsafe {
        pen.rt.PopAxisAlignedClip();
    }
    let content = y + st.scroll - BODY;
    pen.scrollbar(W - 8.0, BODY, H - 6.0 - BODY, st.scroll, content);
    content
}

pub fn toggle() {
    if is_visible() {
        hide();
        return;
    }
    if !ensure() {
        return;
    }
    T.with(|t| {
        if let Some(st) = t.borrow_mut().as_mut() {
            st.data = load();
            st.scroll = 0.0;
            st.shelf = st.shelf.min(st.data.shelves.len().saturating_sub(1));
            st.pos = place(st.hwnd);
            ui::show_float(st.hwnd);
        }
    });
    redraw();
    crate::diag(&format!("TORANOMAKI panel opened items={}", T.with(|t| t.borrow().as_ref().map(|s| s.data.pinned.len() + s.data.shelves.len()).unwrap_or(0))));
}

pub fn hide() {
    // Mac版の「パネルを閉じる音」
    if is_visible() {
        crate::maki::play_cue(crate::sound::Cue::PanelClose);
    }
    T.with(|t| {
        if let Some(st) = t.borrow().as_ref() {
            ui::hide_float(st.hwnd);
        }
    });
}

pub fn is_visible() -> bool {
    T.with(|t| t.borrow().as_ref().map(|s| unsafe { IsWindowVisible(s.hwnd).as_bool() }).unwrap_or(false))
}

pub fn destroy() {
    T.with(|t| {
        if let Some(st) = t.borrow_mut().take() {
            unsafe {
                let _ = DestroyWindow(st.hwnd);
            }
        }
    });
}

fn scroll_by(dy: f32) {
    T.with(|t| {
        if let Some(st) = t.borrow_mut().as_mut() {
            let view = H - 6.0 - BODY;
            st.scroll = (st.scroll + dy).clamp(0.0, (st.content_h - view).max(0.0));
        }
    });
    redraw();
}

fn insert(path: &std::path::Path) {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let text = text.strip_suffix('\n').unwrap_or(&text).to_string();
    crate::diag(&format!("TORANOMAKI inserted len={}", text.chars().count()));
    if !crate::service::insert_at_selection(&text) {
        crate::maki::notify("入力先の欄が見つかりません。文書の欄をクリックしてから押してください");
    }
}

fn press(h: Hit) {
    match h {
        Hit::Head => {}
        Hit::Close => hide(),
        Hit::Folder => {
            seed();
            let d = windows::core::HSTRING::from(folder().as_os_str());
            unsafe {
                windows::Win32::UI::Shell::ShellExecuteW(None, w!("open"), &d, None, None, SW_SHOWNORMAL);
            }
        }
        Hit::Pinned(i) => {
            let p = T.with(|t| t.borrow().as_ref().and_then(|s| s.data.pinned.get(i).map(|e| e.1.clone())));
            if let Some(p) = p {
                insert(&p);
            }
        }
        Hit::Shelf(i) => {
            T.with(|t| {
                if let Some(st) = t.borrow_mut().as_mut() {
                    st.shelf = i;
                }
            });
            redraw();
        }
        Hit::Item(i) => {
            let p = T.with(|t| t.borrow().as_ref().and_then(|s| s.data.shelves.get(s.shelf).and_then(|sh| sh.1.get(i)).map(|e| e.1.clone())));
            if let Some(p) = p {
                insert(&p);
            }
        }
    }
}

/// 試験用: n番目の物を押す (よく使う物から数え、次に選んでいる棚の物)。
pub fn test_item(n: usize) {
    let pinned = T.with(|t| t.borrow().as_ref().map(|s| s.data.pinned.len()).unwrap_or(0));
    press(if n < pinned { Hit::Pinned(n) } else { Hit::Item(n - pinned) });
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEWHEEL => {
            let delta = ((wp.0 >> 16) & 0xffff) as i16 as f32;
            scroll_by(-delta / 120.0 * 60.0);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            ui::track_leave(hwnd);
            let (x, y) = ui::float_mouse(hwnd, lp);
            let changed = T.with(|t| {
                let mut g = t.borrow_mut();
                let st = g.as_mut()?;
                if let Some(pos) = st.drag.moved() {
                    st.pos = pos;
                    return Some(());
                }
                let h = st.hits.at(x, y).filter(|h| *h != Hit::Head);
                (st.hover != h).then(|| st.hover = h)
            });
            if changed.is_some() {
                redraw();
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = ui::float_mouse(hwnd, lp);
            T.with(|t| {
                if let Some(st) = t.borrow_mut().as_mut() {
                    if st.hits.at(x, y) == Some(Hit::Head) {
                        st.drag.start(hwnd);
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let dragged = T.with(|t| {
                let mut g = t.borrow_mut();
                let st = g.as_mut()?;
                st.drag.end().then_some(st.pos)
            });
            if let Some((x, y)) = dragged {
                ui::save_pos("tora_pos", x, y);
                return LRESULT(0);
            }
            let (x, y) = ui::float_mouse(hwnd, lp);
            if let Some(h) = T.with(|t| t.borrow().as_ref().and_then(|s| s.hits.at(x, y))) {
                press(h);
            }
            LRESULT(0)
        }
        ui::WM_MOUSELEAVE => {
            let had = T.with(|t| t.borrow_mut().as_mut().and_then(|s| s.hover.take()));
            if had.is_some() {
                redraw();
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
