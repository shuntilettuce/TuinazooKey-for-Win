//! 絵文字・顔文字 (Mac版と同じ形): 灰色のパネルに、見出し・閉じる・検索の欄・分類のボタン・絵文字の並び。
//!
//! フォーカスを取らないので、打っている文書から離れない。検索の欄には、文書で打っている読みがそのまま入る
//! (「ねこ」と打つと猫の絵文字が並び、押すと読みを捨てて絵文字を入れる)。
//! 見出しを掴むと動かせる。「最近」は使った順に40個まで覚える (%APPDATA%\TuinazookeyWin\emoji_recent.txt)。

use std::cell::RefCell;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_ALIASED;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::ui::{self, rect, rgba, Drag, Hits, Pen};

const CLASS: PCWSTR = w!("TuinazookeyEmojiPicker");
// Mac版のパネルで測った値
const W: f32 = 442.0;
const H: f32 = 338.0;
const HEAD: f32 = 40.0;
const SEARCH_Y: f32 = 44.0;
const CAT_Y: f32 = 81.0;
const GRID_Y: f32 = 110.0;
const CELL: f32 = 35.0;
const ROW: f32 = 36.0;
const COLS: usize = 12;
const ROWS: usize = 6;
const FACE_COLS: usize = 3;
const BLUE: u32 = 0x2f7ff6;
const PLACEHOLDER: &str = "絵文字・顔文字を検索（例：ねこ、わらう）";
/// 分類のボタンの字 (Mac版と同じ1字)。データの分類の並びに合わせる
const LABELS: [&str; 9] = ["顔", "人", "動", "食", "旅", "遊", "物", "記", "旗"];

struct Tab {
    label: &'static str,
    items: Vec<String>,
    faces: bool,
}

struct Picker {
    hwnd: HWND,
    gfx: crate::candwin::Gfx,
    fonts: ui::Fonts,
    big: IDWriteTextFormat,
    title_f: IDWriteTextFormat,
    btn_f: IDWriteTextFormat,
    face_f: IDWriteTextFormat,
    /// 0最近、1..=9絵文字の分類、10顔文字
    tabs: Vec<Tab>,
    tab: usize,
    /// 検索の欄 (文書で打っている読み) と、その結果
    query: String,
    found: Vec<String>,
    /// 何行送ったか
    scroll: usize,
    hover: Option<Hit>,
    hits: Hits<Hit>,
    drag: Drag,
    pos: (i32, i32),
    has: Option<Box<dyn Fn(&str) -> bool>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hit {
    Close,
    Head,
    Tab(usize),
    Item(usize),
}

thread_local! {
    static PICK: RefCell<Option<Picker>> = const { RefCell::new(None) };
}

fn recent_path() -> std::path::PathBuf {
    crate::shared::user_dir().join("emoji_recent.txt")
}

fn recent() -> Vec<String> {
    std::fs::read_to_string(recent_path()).unwrap_or_default().lines().filter(|l| !l.is_empty()).map(|s| s.to_string()).collect()
}

fn remember(s: &str) {
    let mut v = recent();
    v.retain(|x| x != s);
    v.insert(0, s.to_string());
    v.truncate(40);
    let _ = std::fs::create_dir_all(crate::shared::user_dir());
    let _ = std::fs::write(recent_path(), v.join("\n") + "\n");
}

/// Segoe UI Emojiに字形がある絵文字か (無いと豆腐 □ になる。Windowsの版で入っている絵文字が違う)。
/// 結合子・異体字セレクタ・肌の色・タグの字は、それだけでは字形を持たないので見ない。
fn emoji_checker(dw: &IDWriteFactory) -> Option<Box<dyn Fn(&str) -> bool>> {
    unsafe {
        let mut coll: Option<IDWriteFontCollection> = None;
        dw.GetSystemFontCollection(&mut coll, false).ok()?;
        let coll = coll?;
        let mut idx = 0u32;
        let mut found = windows::Win32::Foundation::BOOL(0);
        coll.FindFamilyName(w!("Segoe UI Emoji"), &mut idx, &mut found).ok()?;
        if !found.as_bool() {
            return None;
        }
        let fam = coll.GetFontFamily(idx).ok()?;
        let font = fam.GetFirstMatchingFont(DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL).ok()?;
        Some(Box::new(move |s: &str| {
            s.chars()
                .filter(|c| !matches!(*c as u32, 0x200d | 0xfe0e | 0xfe0f | 0x20e3 | 0x1f3fb..=0x1f3ff | 0xe0020..=0xe007f))
                .all(|c| font.HasCharacter(c as u32).map(|b| b.as_bool()).unwrap_or(true))
        }))
    }
}

fn build_tabs(has: Option<&dyn Fn(&str) -> bool>) -> Vec<Tab> {
    let d = crate::shared::data();
    let mut tabs = vec![Tab { label: "最近", items: recent(), faces: false }];
    for (i, (_, items)) in d.emoji_picker.iter().enumerate() {
        let items: Vec<String> = items.iter().filter(|e| has.map(|f| f(e)).unwrap_or(true)).cloned().collect();
        tabs.push(Tab { label: LABELS.get(i).copied().unwrap_or("他"), items, faces: false });
    }
    let mut faces: Vec<String> = Vec::new();
    let mut keys: Vec<&String> = d.kaomoji.keys().collect();
    keys.sort();
    for k in keys {
        for f in &d.kaomoji[k] {
            if !faces.contains(f) {
                faces.push(f.clone());
            }
        }
    }
    tabs.push(Tab { label: "顔…", items: faces, faces: true });
    tabs
}

/// 読みで探す: 読みがqで始まる絵文字と顔文字 (読みが同じものを先に)。
/// 濁点・半濁点の有無は同じとみなす (「みずてっぽう」で「みずでっぽう」も当たる)。
fn search(q: &str, has: Option<&dyn Fn(&str) -> bool>) -> Vec<String> {
    let d = crate::shared::data();
    let mut exact = Vec::new();
    let mut prefix = Vec::new();
    let qs = soft(q);
    let mut keys: Vec<&String> = d.emoji.keys().chain(d.kaomoji.keys()).filter(|r| r.starts_with(q) || soft(r).starts_with(&qs)).collect();
    keys.sort_by_key(|r| (r.chars().count(), r.to_string()));
    for r in keys {
        let is_exact = r == q || (soft(r) == qs);
        for e in d.emoji.get(r).into_iter().chain(d.kaomoji.get(r)).flatten() {
            if !exact.contains(e) && !prefix.contains(e) && (is_face(e) || has.map(|f| f(e)).unwrap_or(true)) {
                if is_exact {
                    exact.push(e.clone());
                } else {
                    prefix.push(e.clone());
                }
            }
        }
    }
    exact.extend(prefix);
    exact.truncate(240);
    exact
}

/// 濁点・半濁点を落とした読み (連濁の有無を同じに扱う)。
fn soft(s: &str) -> String {
    const V: &str = "がぎぐげござじずぜぞだぢづでどばびぶべぼぱぴぷぺぽガギグゲゴザジズゼゾダヂヅデドバビブベボパピプペポ";
    const P: &str = "かきくけこさしすせそたちつてとはひふへほはひふへほカキクケコサシスセソタチツテトハヒフヘホハヒフヘホ";
    let pairs: Vec<(char, char)> = V.chars().zip(P.chars()).collect();
    s.chars().map(|c| pairs.iter().find(|(v, _)| *v == c).map(|(_, p)| *p).unwrap_or(c)).collect()
}

/// 顔文字か (絵文字より長い字の並び)。
fn is_face(s: &str) -> bool {
    s.chars().count() > 3 && s.chars().any(|c| c.is_ascii_punctuation() || ('\u{3000}'..='\u{30ff}').contains(&c) || c == '´' || c == '‿')
}

pub fn is_visible() -> bool {
    PICK.with(|p| p.borrow().as_ref().map(|p| unsafe { IsWindowVisible(p.hwnd).as_bool() }).unwrap_or(false))
}

fn ensure() -> bool {
    if PICK.with(|p| p.borrow().is_some()) {
        return true;
    }
    ui::register(CLASS, Some(proc_), false);
    let Some(gfx) = crate::candwin::Gfx::new() else { return false };
    let Some(fonts) = ui::fonts(&gfx.dw) else { return false };
    let big = unsafe { gfx.dw.CreateTextFormat(w!("Segoe UI Emoji"), None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, 20.0, w!("ja-jp")).ok() };
    let (Some(big), Some(title_f), Some(btn_f), Some(face_f)) = (big, ui::text_format(&gfx.dw, 13.0, true), ui::text_format(&gfx.dw, 11.0, false), ui::text_format(&gfx.dw, 13.0, false)) else { return false };
    let Some(hwnd) = ui::create_float(CLASS) else { return false };
    let has = emoji_checker(&gfx.dw);
    let tabs = build_tabs(has.as_deref());
    PICK.with(|p| {
        *p.borrow_mut() = Some(Picker {
            hwnd,
            gfx,
            fonts,
            big,
            title_f,
            btn_f,
            face_f,
            tabs,
            tab: 1,
            query: String::new(),
            found: Vec::new(),
            scroll: 0,
            hover: None,
            hits: Hits::default(),
            drag: Drag::default(),
            pos: (0, 0),
            has,
        })
    });
    true
}

/// 開く (開いていれば閉じる)。near = 文字の位置 (画面の座標)。分からなければ画面の下の真ん中。
pub fn toggle(near: Option<RECT>) {
    if is_visible() {
        hide();
        return;
    }
    if !ensure() {
        return;
    }
    PICK.with(|p| {
        let mut g = p.borrow_mut();
        let Some(pk) = g.as_mut() else { return };
        // 開くたびに「最近」を読み直し、最近が空でなければ最近から
        pk.tabs[0].items = recent();
        pk.tab = if pk.tabs[0].items.is_empty() { 1 } else { 0 };
        pk.scroll = 0;
        let d = ui::dpi_of(pk.hwnd);
        let (pw, ph) = ((W * d) as i32, (H * d) as i32);
        let pt = near.map(|r| POINT { x: r.left, y: r.bottom }).unwrap_or_else(ui::cursor);
        let wa = ui::work_area(pt);
        // 巻物が出ていればその下の右寄り (Mac版と同じ)、無ければ文字の下
        let (mut x, mut y) = match (crate::maki::frame(), near) {
            (Some(f), _) => (f.right - pw - (80.0 * d) as i32, f.bottom + (4.0 * d) as i32),
            (None, Some(r)) => (r.left, r.bottom + (8.0 * d) as i32),
            (None, None) => ((wa.left + wa.right - pw) / 2, wa.bottom - ph - (40.0 * d) as i32),
        };
        if y + ph > wa.bottom {
            y = near.map(|r| r.top - ph - (8.0 * d) as i32).unwrap_or(wa.bottom - ph);
        }
        x = x.min(wa.right - pw).max(wa.left);
        y = y.max(wa.top);
        pk.pos = ui::load_pos("emoji_pos").unwrap_or((x, y));
        ui::show_float(pk.hwnd);
    });
    redraw();
}

/// 文書で打っている読みを検索の欄に入れる (サービスが打つたびに呼ぶ)。
pub fn query(reading: &str) {
    if !is_visible() {
        return;
    }
    let changed = PICK.with(|p| {
        let mut g = p.borrow_mut();
        let pk = g.as_mut()?;
        if pk.query == reading {
            return None;
        }
        pk.query = reading.to_string();
        pk.found = if reading.is_empty() { Vec::new() } else { search(reading, pk.has.as_deref()) };
        pk.scroll = 0;
        Some(())
    });
    if changed.is_some() {
        redraw();
    }
}

pub fn hide() {
    // Mac版の「パネルを閉じる音」
    if is_visible() {
        crate::maki::play_cue(crate::sound::Cue::PanelClose);
    }
    PICK.with(|p| {
        if let Some(pk) = p.borrow_mut().as_mut() {
            pk.query.clear();
            pk.found.clear();
            ui::hide_float(pk.hwnd);
        }
    });
}

pub fn destroy() {
    PICK.with(|p| {
        if let Some(pk) = p.borrow_mut().take() {
            unsafe {
                let _ = DestroyWindow(pk.hwnd);
            }
        }
    });
}

/// いま並べている物と、顔文字か。
fn shown(pk: &Picker) -> (&[String], bool) {
    if !pk.query.is_empty() {
        (&pk.found, false)
    } else {
        let t = &pk.tabs[pk.tab];
        (&t.items, t.faces)
    }
}

fn max_scroll(pk: &Picker) -> usize {
    let (items, faces) = shown(pk);
    let cols = if faces { FACE_COLS } else { COLS };
    items.len().div_ceil(cols).saturating_sub(ROWS)
}

fn redraw() {
    PICK.with(|p| {
        let mut g = p.borrow_mut();
        let Some(pk) = g.as_mut() else { return };
        let mut hits = Hits::default();
        let (x, y) = pk.pos;
        let s = &*pk;
        ui::float_with(s.hwnd, &s.gfx, &s.fonts, x, y, W, H, false, |pen| paint(s, pen, &mut hits));
        pk.hits = hits;
    });
}

fn paint(pk: &Picker, pen: &Pen, hits: &mut Hits<Hit>) {
    ui::mac_panel(pen, W, H);
    hits.add(rect(0.0, 0.0, W, HEAD), Hit::Head);
    if let Some((l, _, th)) = pen.layout("絵文字・顔文字", &pk.title_f, 300.0) {
        pen.draw(&l, 14.0, 22.0 - th / 2.0, rgba(0x242424, 1.0));
    }
    let close = rect(373.0, 13.0, 425.0, 33.0);
    ui::mac_button(pen, &pk.btn_f, "閉じる", close, pk.hover == Some(Hit::Close), true);
    hits.add(close, Hit::Close);
    // 検索の欄 (文書で打っている読み)
    let sr = rect(12.0, SEARCH_Y, 429.0, SEARCH_Y + 27.0);
    pen.fill(sr, 0.0, rgba(0xd2d2d2, 1.0));
    pen.fill(rect(sr.left + 1.0, sr.top + 1.0, sr.right - 1.0, sr.bottom - 1.0), 0.0, rgba(0xffffff, 1.0));
    let (s, c) = if pk.query.is_empty() { (PLACEHOLDER, 0xb4b4b4) } else { (pk.query.as_str(), 0x242424) };
    if let Some((l, _, th)) = pen.layout(s, &pk.face_f, 400.0) {
        pen.draw(&l, sr.left + 5.0, (sr.top + sr.bottom - th) / 2.0, rgba(c, 1.0));
    }
    // 分類のボタン: 1字のボタン9個、「顔…」、最近
    let searching = !pk.query.is_empty();
    for (i, t) in pk.tabs.iter().enumerate() {
        let (l, r) = match i {
            0 => (397.0, 425.0),
            _ if t.faces => (339.0, 379.0),
            i => {
                let cx = 27.0 + 35.0 * (i - 1) as f32 + if i == 9 { 1.0 } else { 0.0 };
                (cx - 10.0, cx + 10.0)
            }
        };
        let b = rect(l, CAT_Y, r, CAT_Y + 20.0);
        let on = !searching && pk.tab == i;
        if on {
            pen.fill(rect(b.left - 4.0, b.top - 2.0, b.right + 4.0, b.bottom + 2.0), 5.0, rgba(BLUE, 1.0));
            pen.fill(rect(b.left - 2.0, b.top, b.right + 2.0, b.bottom), 4.0, rgba(0xececec, 1.0));
        }
        let label = if i == 0 { "…" } else { t.label };
        ui::mac_button(pen, &pk.btn_f, label, b, pk.hover == Some(Hit::Tab(i)), true);
        hits.add(b, Hit::Tab(i));
    }
    // 絵文字の並び
    let (items, faces) = shown(pk);
    let cols = if faces { FACE_COLS } else { COLS };
    let cw = if faces { (W - 20.0) / FACE_COLS as f32 } else { CELL };
    let x0 = if faces { 10.0 } else { 27.0 - CELL / 2.0 };
    unsafe {
        pen.rt.PushAxisAlignedClip(&rect(0.0, GRID_Y, W, H - 2.0), D2D1_ANTIALIAS_MODE_ALIASED);
    }
    if items.is_empty() {
        let msg = if searching { "その読みの絵文字・顔文字はありません" } else { "まだ履歴がありません。絵文字や顔文字を挿入すると、ここに残ります" };
        pen.text_center(msg, &pk.btn_f, rect(0.0, GRID_Y + 30.0, W, GRID_Y + 50.0), rgba(0x7f7f7f, 1.0));
    }
    for row in 0..=ROWS {
        for col in 0..cols {
            let i = (pk.scroll + row) * cols + col;
            let Some(item) = items.get(i) else { continue };
            let r = rect(x0 + cw * col as f32, GRID_Y + ROW * row as f32, x0 + cw * (col + 1) as f32, GRID_Y + ROW * (row + 1) as f32);
            if pk.hover == Some(Hit::Item(i)) {
                pen.fill(rect(r.left + 1.0, r.top + 1.0, r.right - 1.0, r.bottom - 1.0), 6.0, rgba(0x000000, 0.08));
            }
            let f = if faces || is_face(item) { &pk.face_f } else { &pk.big };
            unsafe {
                pen.rt.PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_ALIASED);
            }
            pen.text_center(item, f, r, rgba(0x242424, 1.0));
            unsafe {
                pen.rt.PopAxisAlignedClip();
            }
            hits.add(r, Hit::Item(i));
        }
    }
    unsafe {
        pen.rt.PopAxisAlignedClip();
    }
}

fn click(h: Hit) {
    match h {
        Hit::Close => hide(),
        Hit::Head => {}
        Hit::Tab(i) => {
            PICK.with(|p| {
                if let Some(pk) = p.borrow_mut().as_mut() {
                    pk.tab = i;
                    pk.scroll = 0;
                }
            });
            redraw();
        }
        Hit::Item(i) => {
            let item = PICK.with(|p| p.borrow().as_ref().and_then(|pk| shown(pk).0.get(i).cloned()));
            if let Some(s) = item {
                if !crate::service::commit_replacing(&s) {
                    crate::insert_text(&s);
                }
                remember(&s);
                PICK.with(|p| {
                    if let Some(pk) = p.borrow_mut().as_mut() {
                        pk.tabs[0].items = recent();
                    }
                });
            }
        }
    }
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEMOVE => {
            ui::track_leave(hwnd);
            let (x, y) = ui::float_mouse(hwnd, lp);
            let changed = PICK.with(|p| {
                let mut g = p.borrow_mut();
                let pk = g.as_mut()?;
                if let Some(pos) = pk.drag.moved() {
                    pk.pos = pos;
                    return Some(());
                }
                let h = pk.hits.at(x, y).filter(|h| *h != Hit::Head);
                (pk.hover != h).then(|| pk.hover = h)
            });
            if changed.is_some() {
                redraw();
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = ui::float_mouse(hwnd, lp);
            PICK.with(|p| {
                if let Some(pk) = p.borrow_mut().as_mut() {
                    if pk.hits.at(x, y) == Some(Hit::Head) {
                        pk.drag.start(hwnd);
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let dragged = PICK.with(|p| {
                let mut g = p.borrow_mut();
                let pk = g.as_mut()?;
                pk.drag.end().then_some(pk.pos)
            });
            if let Some((x, y)) = dragged {
                ui::save_pos("emoji_pos", x, y);
                return LRESULT(0);
            }
            let (x, y) = ui::float_mouse(hwnd, lp);
            if let Some(h) = PICK.with(|p| p.borrow().as_ref().and_then(|pk| pk.hits.at(x, y))) {
                click(h);
            }
            LRESULT(0)
        }
        ui::WM_MOUSELEAVE => {
            if PICK.with(|p| p.borrow_mut().as_mut().and_then(|pk| pk.hover.take())).is_some() {
                redraw();
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp.0 >> 16) & 0xffff) as i16 as i32;
            let step = if delta < 0 { 2i32 } else { -2 };
            PICK.with(|p| {
                if let Some(pk) = p.borrow_mut().as_mut() {
                    let m = max_scroll(pk) as i32;
                    pk.scroll = (pk.scroll as i32 + step).clamp(0, m) as usize;
                    pk.hover = None;
                }
            });
            redraw();
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// 試験用: 分類を選び、i番目を押す。
pub fn test_click(tab: usize, i: usize) {
    click(Hit::Tab(tab));
    click(Hit::Item(i));
}

/// 試験用: いま並んでいるi番目を押す (検索の結果にも使う)。
pub fn test_item(i: usize) {
    click(Hit::Item(i));
}
