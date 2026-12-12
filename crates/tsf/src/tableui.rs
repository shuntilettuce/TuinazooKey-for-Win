//! カスタム入力テーブル (Mac版と同じ形): ローマ字 → ひらがな の対応を足す・直す・消す。
//!
//! 設定の「入力方式」で「カスタム」を選ぶと「カスタム入力テーブル」の「編集」が出て、ここを開く。
//! 空の時は「ベースとなる入力テーブルを選択」から始める。「保存」で %APPDATA%\TuinazookeyWin\custom_table.tsvに書く。
//! azooKey形式 (キーTAB出力) とGoogle日本語入力形式 (キーTAB出力TAB次の入力) でダウンロードフォルダに書き出せる。

use std::cell::RefCell;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_ALIASED;
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;
use windows::Win32::Graphics::Gdi::{ClientToScreen, CreateSolidBrush, DeleteObject, InvalidateRect, HBRUSH, HFONT};
use windows::Win32::UI::Input::KeyboardAndMouse::{SetFocus, VK_ESCAPE, VK_RETURN, VK_TAB};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::ui::{self, rect, rgba, Hits, Pen, Surface};

const CLASS: PCWSTR = w!("TzkTableWindow");
// Mac版のウィンドウで測った値
const W: f32 = 600.0;
const H: f32 = 600.0;
const BG: u32 = 0xececec;
const INK: u32 = 0x242424;
const SUB: u32 = 0x6e6e6e;
const ROW: f32 = 24.0;
const LIST_TOP: f32 = 226.0;
const ID_KEY: usize = 21;
const ID_OUT: usize = 22;
const ID_FILTER: usize = 23;
const ID_EKEY: usize = 24;
const ID_EOUT: usize = 25;
const EN_CHANGE: u32 = 0x0300;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hit {
    Add,
    Edit(usize),
    Delete(usize),
    Cancel,
    Azoo,
    Google,
    More,
    Save,
    /// ベースの選択: 0デフォルト、1かな(JIS)、2かな(US)、3 AZIK、4キャンセル
    Base(usize),
}

struct Fonts {
    head: IDWriteTextFormat,
    bold: IDWriteTextFormat,
    label: IDWriteTextFormat,
    mono: IDWriteTextFormat,
    icon: IDWriteTextFormat,
}

struct Tab {
    hwnd: HWND,
    key: HWND,
    out: HWND,
    filter: HWND,
    ekey: HWND,
    eout: HWND,
    surf: Option<Surface>,
    fonts: Option<Fonts>,
    font: HFONT,
    mono_font: HFONT,
    brush: HBRUSH,
    pairs: Vec<(String, String)>,
    /// 直している行 (pairsの番号)
    editing: Option<usize>,
    /// 「ベースとなる入力テーブルを選択」を出している
    picking_base: bool,
    scroll: f32,
    status: String,
    hover: Option<Hit>,
    hits: Hits<Hit>,
    more_rect: D2D_RECT_F,
}

thread_local! {
    static T: RefCell<Option<Tab>> = const { RefCell::new(None) };
}

const BASES: [&str; 4] = ["デフォルト", "かな入力（JIS）", "かな入力（US）", "AZIK"];

fn base_pairs(i: usize) -> Vec<(String, String)> {
    match i {
        0 => tzk_core::romaji::Table::standard_pairs(),
        1 | 2 => tzk_core::keymap::kana_table(),
        _ => crate::shared::bundled_tables().iter().find(|(n, _)| n == "azik").map(|(_, p)| p.clone()).unwrap_or_default(),
    }
}

fn open() -> bool {
    ui::register(CLASS, Some(proc_), true);
    let Some(hwnd) = ui::create_frame(CLASS, "カスタム入力テーブル", W, H, WINDOW_EX_STYLE(0)) else { return false };
    let Some(surf) = Surface::new(hwnd) else { return false };
    let mk = |id| ui::create_edit(hwnd, id, false);
    let (key, out, filter, ekey, eout) = (mk(ID_KEY), mk(ID_OUT), mk(ID_FILTER), mk(ID_EKEY), mk(ID_EOUT));
    let font = ui::edit_font(hwnd, 12.5);
    let mono_font = ui::edit_font(hwnd, 12.5);
    for e in [key, out, filter, ekey, eout] {
        ui::set_font(e, font);
        unsafe {
            let _ = SetWindowSubclass(e, Some(field_proc), 1, 0);
        }
    }
    let brush = unsafe { CreateSolidBrush(ui::colorref(0xffffff)) };
    let pairs = crate::shared::custom_pairs();
    let empty = pairs.is_empty();
    T.with(|t| {
        *t.borrow_mut() = Some(Tab {
            hwnd,
            key,
            out,
            filter,
            ekey,
            eout,
            surf: Some(surf),
            fonts: None,
            font,
            mono_font,
            brush,
            pairs,
            editing: None,
            picking_base: empty,
            scroll: 0.0,
            status: String::new(),
            hover: None,
            hits: Hits::default(),
            more_rect: rect(0.0, 0.0, 0.0, 0.0),
        })
    });
    layout();
    true
}

/// 行の番号 → 表の中のy (送りを引いた後)。
fn visible(s: &Tab) -> Vec<usize> {
    let q = ui::get_text(s.filter).trim().to_string();
    (0..s.pairs.len()).filter(|&i| q.is_empty() || s.pairs[i].0.contains(&q) || s.pairs[i].1.contains(&q)).collect()
}

fn layout() {
    T.with(|t| {
        let g = t.borrow();
        let Some(s) = g.as_ref() else { return };
        let (vw, _) = s.surf.as_ref().map(|x| x.size()).unwrap_or((W, H));
        let place = |e: HWND, r: D2D_RECT_F| ui::place_child(e, rect(r.left + 5.0, r.top + 2.0, r.right - 5.0, r.bottom - 2.0));
        place(s.key, rect(16.0, 108.0, 166.0, 128.0));
        place(s.out, rect(198.0, 108.0, 348.0, 128.0));
        place(s.filter, rect(16.0, 163.0, vw - 128.0, 183.0));
        // 直している行の欄
        let rows = visible(s);
        let at = s.editing.and_then(|i| rows.iter().position(|&r| r == i));
        let show = |e: HWND, on: bool| unsafe {
            let _ = ShowWindow(e, if on { SW_SHOWNOACTIVATE } else { SW_HIDE });
        };
        if let Some(k) = at {
            let y = LIST_TOP + ROW * k as f32 - s.scroll;
            place(s.ekey, rect(22.0, y + 1.0, 224.0, y + ROW - 1.0));
            place(s.eout, rect(256.0, y + 1.0, 456.0, y + ROW - 1.0));
        }
        show(s.ekey, at.is_some());
        show(s.eout, at.is_some());
        let base = !s.picking_base;
        for e in [s.key, s.out, s.filter] {
            show(e, base);
        }
    });
}

fn invalidate() {
    T.with(|t| {
        if let Some(s) = t.borrow().as_ref() {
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
    T.with(|t| {
        let mut g = t.borrow_mut();
        let Some(st) = g.as_mut() else { return };
        let Some(mut surf) = st.surf.take() else { return };
        if st.fonts.is_none() {
            st.fonts = (|| {
                Some(Fonts {
                    head: ui::text_format(&surf.dw, 20.0, true)?,
                    bold: ui::text_format(&surf.dw, 11.0, true)?,
                    label: ui::text_format(&surf.dw, 12.0, false)?,
                    mono: mono_format(&surf.dw)?,
                    icon: ui::text_format(&surf.dw, 13.0, false)?,
                })
            })();
        }
        let mut hits = Hits::default();
        let mut more = rect(0.0, 0.0, 0.0, 0.0);
        let s = &*st;
        if let Some(f) = s.fonts.as_ref() {
            surf.draw("TzkTableWindow", |pen, vw, vh| paint(s, f, pen, vw, vh, &mut hits, &mut more));
        }
        st.surf = Some(surf);
        st.hits = hits;
        st.more_rect = more;
    });
}

fn mono_format(dw: &windows::Win32::Graphics::DirectWrite::IDWriteFactory) -> Option<IDWriteTextFormat> {
    use windows::Win32::Graphics::DirectWrite::*;
    unsafe { dw.CreateTextFormat(w!("Consolas"), None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, 12.5, w!("ja-jp")).ok() }
}

/// UTF-8 (BOMあり・なし) かUTF-16 LEの字を読む。
fn decode_text(b: &[u8]) -> String {
    if let Some(r) = b.strip_prefix(&[0xff, 0xfe]) {
        let u: Vec<u16> = r.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        return String::from_utf16_lossy(&u);
    }
    String::from_utf8_lossy(b.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(b)).into_owned()
}

fn field(pen: &Pen, r: D2D_RECT_F) {
    pen.fill(r, 4.0, rgba(0xc8c8c8, 1.0));
    pen.fill(rect(r.left + 1.0, r.top + 1.0, r.right - 1.0, r.bottom - 1.0), 3.5, rgba(0xffffff, 1.0));
}

fn hint(pen: &Pen, f: &IDWriteTextFormat, e: HWND, r: D2D_RECT_F, s: &str) {
    if ui::get_text(e).is_empty() {
        pen.text(s, f, r.left + 8.0, r.top + 3.0, r.right - r.left, rgba(0xb0b0b0, 1.0));
    }
}

fn btn(pen: &Pen, f: &IDWriteTextFormat, label: &str, l: f32, top: f32, hot: bool) -> D2D_RECT_F {
    let (tw, _) = pen.measure(label, f, 1000.0);
    let r = rect(l, top, l + tw + 18.0, top + 20.0);
    ui::mac_button(pen, f, label, r, hot, true);
    r
}

#[allow(clippy::too_many_arguments)]
fn paint(st: &Tab, f: &Fonts, pen: &Pen, vw: f32, vh: f32, hits: &mut Hits<Hit>, more: &mut D2D_RECT_F) {
    pen.fill(rect(0.0, 0.0, vw, vh), 0.0, rgba(BG, 1.0));
    pen.text_center("カスタム入力テーブル", &f.head, rect(0.0, 38.0, vw, 64.0), rgba(INK, 1.0));
    pen.text("新しいマッピングを追加", &f.bold, 16.0, 82.0, 300.0, rgba(INK, 1.0));
    let (k, o) = (rect(16.0, 108.0, 166.0, 128.0), rect(198.0, 108.0, 348.0, 128.0));
    field(pen, k);
    field(pen, o);
    hint(pen, &f.label, st.key, k, "ローマ字（例：ca）");
    hint(pen, &f.label, st.out, o, "ひらがな（例：か）");
    pen.text("→", &f.label, 175.0, 109.0, 30.0, rgba(INK, 1.0));
    let can_add = !ui::get_text(st.key).trim().is_empty();
    let add = btn(pen, &f.label, "追加", 355.0, 108.0, st.hover == Some(Hit::Add) && can_add);
    if can_add {
        hits.add(add, Hit::Add);
    } else {
        pen.fill(rect(add.left - 1.0, add.top - 1.0, add.right + 1.0, add.bottom + 1.5), 5.5, rgba(BG, 0.55));
    }
    pen.fill(rect(16.0, 145.0, vw - 16.0, 146.0), 0.0, rgba(0xd8d8d8, 1.0));
    let fr = rect(16.0, 163.0, vw - 128.0, 183.0);
    field(pen, fr);
    hint(pen, &f.label, st.filter, fr, "フィルター...");
    let count = format!("マッピング数: {}", st.pairs.len());
    let (cw, _) = pen.measure(&count, &f.label, 300.0);
    pen.text(&count, &f.label, vw - 16.0 - cw, 165.0, 300.0, rgba(SUB, 1.0));
    pen.text("現在のマッピング", &f.bold, 16.0, 202.0, 300.0, rgba(INK, 1.0));
    // 一覧
    let list = rect(16.0, LIST_TOP, vw - 16.0, vh - 56.0);
    let rows = visible(st);
    unsafe {
        pen.rt.PushAxisAlignedClip(&list, D2D1_ANTIALIAS_MODE_ALIASED);
    }
    if rows.is_empty() {
        pen.fill(list, 6.0, rgba(0xe4e4e4, 1.0));
        pen.text_center("マッピングが空です。ベースを読み込むかファイルから読み込んでください。", &f.label, rect(list.left, list.top + 90.0, list.right, list.top + 110.0), rgba(SUB, 1.0));
    }
    for (k, &i) in rows.iter().enumerate() {
        let y = LIST_TOP + ROW * k as f32 - st.scroll;
        if y + ROW < list.top || y > list.bottom {
            continue;
        }
        let r = rect(list.left, y + 1.0, list.right - 14.0, y + ROW - 1.0);
        pen.fill(r, 4.0, rgba(if st.editing == Some(i) { 0xb5cff5 } else { 0xe1e1e1 }, 1.0));
        let (ky, ov) = &st.pairs[i];
        let mid = y + ROW / 2.0;
        if st.editing != Some(i) {
            pen.text_clip(ky, &f.mono, list.left + 8.0, mid - 8.0, 200.0, rgba(INK, 1.0));
            pen.text("→", &f.label, list.left + 216.0, mid - 8.5, 30.0, rgba(SUB, 1.0));
            pen.text_clip(ov, &f.label, list.left + 240.0, mid - 8.5, 220.0, rgba(INK, 1.0));
        }
        for (h, g, cx) in [(Hit::Edit(i), "⊘", list.left + 482.0), (Hit::Delete(i), "⊗", list.left + 521.0)] {
            let b = rect(cx - 9.0, mid - 9.0, cx + 9.0, mid + 9.0);
            if st.hover == Some(h) {
                pen.fill(b, 9.0, rgba(0x000000, 0.08));
            }
            pen.text_center(g, &f.icon, b, rgba(0x5a5a5a, 1.0));
            hits.add(b, h);
        }
    }
    unsafe {
        pen.rt.PopAxisAlignedClip();
    }
    pen.scrollbar(list.right - 8.0, list.top, list.bottom - list.top, st.scroll, rows.len() as f32 * ROW);
    // 下のボタン
    let by = vh - 39.0;
    hits.add(btn(pen, &f.label, "キャンセル", 16.0, by, st.hover == Some(Hit::Cancel)), Hit::Cancel);
    let save_w = pen.measure("保存", &f.label, 100.0).0 + 18.0;
    let save = rect(vw - 16.0 - save_w, by, vw - 16.0, by + 20.0);
    pen.fill(save, 5.0, rgba(if st.hover == Some(Hit::Save) { 0x1f6fe0 } else { 0x2f7ff6 }, 1.0));
    pen.text_center("保存", &f.label, save, rgba(0xffffff, 1.0));
    hits.add(save, Hit::Save);
    let m = rect(save.left - 38.0, by, save.left - 7.0, by + 20.0);
    ui::mac_button(pen, &f.label, "⋯", m, st.hover == Some(Hit::More), true);
    hits.add(m, Hit::More);
    *more = m;
    let gw = pen.measure("Google形式で書き出す", &f.label, 300.0).0 + 18.0;
    hits.add(btn(pen, &f.label, "Google形式で書き出す", m.left - 7.0 - gw, by, st.hover == Some(Hit::Google)), Hit::Google);
    let aw = pen.measure("azooKey形式で書き出す", &f.label, 300.0).0 + 18.0;
    hits.add(btn(pen, &f.label, "azooKey形式で書き出す", m.left - 14.0 - gw - aw, by, st.hover == Some(Hit::Azoo)), Hit::Azoo);
    if !st.status.is_empty() {
        pen.text_clip(&st.status, &f.label, 16.0, by - 22.0, vw - 32.0, rgba(INK, 0.85));
    }
    // ベースの選択 (空の時)
    if st.picking_base {
        pen.fill(rect(0.0, 0.0, vw, vh), 0.0, rgba(0xececec, 0.6));
        let p = rect(vw / 2.0 - 180.0, 196.0, vw / 2.0 + 180.0, 404.0);
        for i in 0..5 {
            let g = 5.0 - i as f32;
            pen.fill(rect(p.left - g, p.top - g + 2.0, p.right + g, p.bottom + g + 2.0), g + 10.0, rgba(0x000000, 0.03));
        }
        pen.fill(p, 10.0, rgba(0xececec, 1.0));
        pen.text("ベースとなる入力テーブルを選択", &f.bold, p.left + 16.0, p.top + 18.0, 300.0, rgba(INK, 1.0));
        for (i, name) in BASES.iter().enumerate() {
            let r = btn(pen, &f.label, name, p.left + 16.0, p.top + 44.0 + 32.0 * i as f32, st.hover == Some(Hit::Base(i)));
            hits.add(r, Hit::Base(i));
        }
        let cw = pen.measure("キャンセル", &f.label, 100.0).0 + 18.0;
        let c = rect(p.right - 16.0 - cw, p.bottom - 36.0, p.right - 16.0, p.bottom - 16.0);
        ui::mac_button(pen, &f.label, "キャンセル", c, st.hover == Some(Hit::Base(4)), true);
        hits.add(c, Hit::Base(4));
    }
}

fn set_status(s: &str) {
    T.with(|t| {
        if let Some(st) = t.borrow_mut().as_mut() {
            st.status = s.to_string();
        }
    });
    invalidate();
}

fn set_pairs(p: Vec<(String, String)>) {
    T.with(|t| {
        if let Some(st) = t.borrow_mut().as_mut() {
            st.pairs = p;
            st.editing = None;
            st.scroll = 0.0;
        }
    });
    layout();
    invalidate();
}

fn pairs() -> Vec<(String, String)> {
    T.with(|t| t.borrow().as_ref().map(|s| s.pairs.clone())).unwrap_or_default()
}

fn add() {
    let Some((ke, oe)) = T.with(|t| t.borrow().as_ref().map(|s| (s.key, s.out))) else { return };
    let (k, o) = (ui::get_text(ke).trim().to_string(), ui::get_text(oe).trim().to_string());
    if k.is_empty() {
        set_status("キーは必須です。");
        return;
    }
    let mut p = pairs();
    match p.iter_mut().find(|(x, _)| *x == k) {
        Some(e) => e.1 = o,
        None => p.push((k, o)),
    }
    ui::set_text(ke, "");
    ui::set_text(oe, "");
    set_pairs(p);
    set_status("");
}

fn start_edit(i: usize) {
    finish_edit();
    let Some((ek, eo, pr)) = T.with(|t| {
        let mut g = t.borrow_mut();
        let s = g.as_mut()?;
        s.editing = Some(i);
        Some((s.ekey, s.eout, s.pairs.get(i)?.clone()))
    }) else { return };
    ui::set_text(ek, &pr.0);
    ui::set_text(eo, &pr.1);
    layout();
    if !ui::test_mode() {
        unsafe {
            let _ = SetFocus(ek);
            SendMessageW(ek, 0x00B1, WPARAM(0), LPARAM(-1));
        }
    }
    invalidate();
}

fn finish_edit() {
    let Some((i, ek, eo)) = T.with(|t| {
        let mut g = t.borrow_mut();
        let s = g.as_mut()?;
        Some((s.editing.take()?, s.ekey, s.eout))
    }) else { return };
    let (k, o) = (ui::get_text(ek).trim().to_string(), ui::get_text(eo).trim().to_string());
    let mut p = pairs();
    if !k.is_empty() {
        if let Some(e) = p.get_mut(i) {
            *e = (k, o);
        }
    }
    set_pairs(p);
}

fn write_out(google: bool) {
    let p = pairs();
    let (name, body, msg) = if google {
        // Google日本語入力: 入力TAB出力TAB次の入力。azooKey専用の記法 ({...}) は書けないので外す
        let mut skipped = 0;
        let mut body = String::new();
        let mut n = 0;
        let mut seen = std::collections::HashSet::new();
        let mut merged = 0;
        for (k, v) in &p {
            if !seen.insert(k.clone()) {
                merged += 1;
                continue;
            }
            if k.contains('{') || v.contains('{') {
                skipped += 1;
                continue;
            }
            let tail: String = v.chars().rev().take_while(|c| c.is_ascii_alphabetic()).collect::<Vec<_>>().into_iter().rev().collect();
            let out = &v[..v.len() - tail.len()];
            body.push_str(&format!("{k}\t{out}\t{tail}\n"));
            n += 1;
        }
        let mut msg = format!("Google日本語入力形式で {n} 件のマッピングを、ダウンロードフォルダに書き出しました。");
        if skipped + merged > 0 {
            msg.push_str(&format!("（azooKey専用の記法 {skipped} 件を除外し、表記違いの重複 {merged} 件を統合しました）"));
        }
        ("romaji_table_google.txt", body, msg)
    } else {
        let body: String = p.iter().map(|(k, v)| format!("{k}\t{v}\n")).collect();
        ("custom_input_table_export.tsv", body, format!("azooKey形式で {} 件のマッピングを、ダウンロードフォルダに書き出しました。", p.len()))
    };
    let path = crate::shared::downloads_dir().join(name);
    match std::fs::write(&path, body) {
        Ok(_) => set_status(&msg),
        Err(e) => set_status(&format!("書き出しに失敗しました（{e}）")),
    }
}

fn read_file() {
    use windows::Win32::UI::Controls::Dialogs::*;
    let owner = T.with(|t| t.borrow().as_ref().map(|s| s.hwnd)).unwrap_or_default();
    let mut buf = [0u16; 1024];
    let filter: Vec<u16> = "TSVファイル (*.tsv;*.txt)\0*.tsv;*.txt\0すべてのファイル\0*.*\0\0".encode_utf16().collect();
    let title: Vec<u16> = "TSVファイルを選択\0".encode_utf16().collect();
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: windows::core::PWSTR(buf.as_mut_ptr()),
        nMaxFile: buf.len() as u32,
        lpstrTitle: PCWSTR(title.as_ptr()),
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    if !unsafe { GetOpenFileNameW(&mut ofn) }.as_bool() {
        return;
    }
    let n = buf.iter().position(|c| *c == 0).unwrap_or(0);
    let path = std::path::PathBuf::from(String::from_utf16_lossy(&buf[..n]));
    let body = std::fs::read(&path).map(|b| decode_text(&b)).unwrap_or_default();
    let p = crate::shared::parse_pairs(&body);
    if p.is_empty() {
        set_status("有効なマッピングが見つかりませんでした。");
        return;
    }
    set_pairs(p);
    set_status("");
}

fn more_menu() {
    let Some((hwnd, r)) = T.with(|t| t.borrow().as_ref().map(|s| (s.hwnd, s.more_rect))) else { return };
    let items = ["初期値に戻す", "すべてクリア", "", "ファイルに書き出す", "Google日本語入力形式で書き出す", "ファイルから読み込む"];
    let pick = unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        for (i, lab) in items.iter().enumerate() {
            if lab.is_empty() {
                let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
            } else {
                let _ = AppendMenuW(m, MF_STRING, i + 1, &HSTRING::from(*lab));
            }
        }
        let d = ui::dpi_of(hwnd);
        let mut pt = POINT { x: (r.left * d) as i32, y: (r.top * d) as i32 };
        let _ = ClientToScreen(hwnd, &mut pt);
        let got = TrackPopupMenu(m, TPM_RETURNCMD | TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_NONOTIFY, pt.x, pt.y, 0, hwnd, None);
        let _ = DestroyMenu(m);
        got.0 as usize
    };
    match pick {
        1 => set_pairs(base_pairs(0)),
        2 => set_pairs(Vec::new()),
        4 => write_out(false),
        5 => write_out(true),
        6 => read_file(),
        _ => {}
    }
}

fn press(h: Hit) {
    if !matches!(h, Hit::Edit(_)) {
        finish_edit();
    }
    match h {
        Hit::Add => add(),
        Hit::Edit(i) => start_edit(i),
        Hit::Delete(i) => {
            let mut p = pairs();
            if i < p.len() {
                p.remove(i);
            }
            set_pairs(p);
        }
        Hit::Cancel => hide(),
        Hit::Save => {
            crate::shared::save_custom_pairs(&pairs());
            crate::langbar::choose_table("custom");
            crate::diag(&format!("TABLE saved n={}", pairs().len()));
            hide();
        }
        Hit::Azoo => write_out(false),
        Hit::Google => write_out(true),
        Hit::More => more_menu(),
        Hit::Base(i) => {
            T.with(|t| {
                if let Some(s) = t.borrow_mut().as_mut() {
                    s.picking_base = false;
                }
            });
            if i < 4 {
                set_pairs(base_pairs(i));
            } else {
                layout();
                invalidate();
            }
        }
    }
}

pub fn toggle() {
    let existing = T.with(|t| t.borrow().as_ref().map(|s| s.hwnd));
    if let Some(h) = existing {
        unsafe {
            let _ = DestroyWindow(h);
        }
    }
    if !open() {
        return;
    }
    let hwnd = T.with(|t| t.borrow().as_ref().map(|s| s.hwnd)).unwrap_or_default();
    ui::show_frame(hwnd);
    invalidate();
}

pub fn hide() {
    if let Some(h) = T.with(|t| t.borrow().as_ref().map(|s| s.hwnd)) {
        unsafe {
            let _ = DestroyWindow(h);
        }
    }
}

pub fn destroy() {
    hide();
}

/// 試験用: ベースにデフォルトを選び、1行足して保存する。
pub fn test_add_save(key: &str, out: &str) {
    toggle();
    press(Hit::Base(0));
    if let Some((ke, oe)) = T.with(|t| t.borrow().as_ref().map(|s| (s.key, s.out))) {
        ui::set_text(ke, key);
        ui::set_text(oe, out);
    }
    add();
    invalidate();
    press(Hit::Save);
}

unsafe extern "system" fn field_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    match msg {
        WM_KEYDOWN if wp.0 as u16 == VK_RETURN.0 => {
            let (is_add, is_edit) = T.with(|t| t.borrow().as_ref().map(|s| (hwnd == s.key || hwnd == s.out, hwnd == s.ekey || hwnd == s.eout))).unwrap_or((false, false));
            if is_add {
                add();
            } else if is_edit {
                finish_edit();
            }
            return LRESULT(0);
        }
        WM_KEYDOWN if wp.0 as u16 == VK_ESCAPE.0 => {
            T.with(|t| {
                if let Some(s) = t.borrow_mut().as_mut() {
                    s.editing = None;
                }
            });
            layout();
            invalidate();
            return LRESULT(0);
        }
        WM_KEYDOWN if wp.0 as u16 == VK_TAB.0 => {
            let other = T.with(|t| t.borrow().as_ref().map(|s| if hwnd == s.key { s.out } else if hwnd == s.out { s.key } else if hwnd == s.ekey { s.eout } else { s.ekey }));
            if let Some(o) = other {
                let _ = SetFocus(o);
            }
            return LRESULT(0);
        }
        WM_CHAR if wp.0 == 13 || wp.0 == 9 || wp.0 == 27 => return LRESULT(0),
        _ => {}
    }
    DefSubclassProc(hwnd, msg, wp, lp)
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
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
        WM_CTLCOLOREDIT => {
            let brush = T.with(|t| t.borrow().as_ref().map(|s| s.brush)).unwrap_or_default();
            ui::edit_colors(wp, 0xffffff, brush)
        }
        WM_COMMAND => {
            if ((wp.0 >> 16) & 0xffff) as u32 == EN_CHANGE && matches!(wp.0 & 0xffff, ID_FILTER | ID_KEY) {
                if wp.0 & 0xffff == ID_FILTER {
                    finish_edit();
                }
                invalidate();
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp.0 >> 16) & 0xffff) as i16 as f32;
            finish_edit();
            T.with(|t| {
                if let Some(s) = t.borrow_mut().as_mut() {
                    let (_, vh) = s.surf.as_ref().map(|x| x.size()).unwrap_or((W, H));
                    let view = vh - 56.0 - LIST_TOP;
                    let content = visible(s).len() as f32 * ROW;
                    s.scroll = (s.scroll - delta / 120.0 * ROW * 3.0).clamp(0.0, (content - view).max(0.0));
                }
            });
            layout();
            invalidate();
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            ui::track_leave(hwnd);
            let (x, y) = ui::mouse_dip(hwnd, lp);
            let changed = T.with(|t| {
                let mut g = t.borrow_mut();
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
            if T.with(|t| t.borrow_mut().as_mut().and_then(|s| s.hover.take())).is_some() {
                invalidate();
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = ui::mouse_dip(hwnd, lp);
            if let Some(h) = T.with(|t| t.borrow().as_ref().and_then(|s| s.hits.at(x, y))) {
                press(h);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            hide();
            LRESULT(0)
        }
        WM_DESTROY => {
            T.with(|t| {
                if let Some(mut s) = t.borrow_mut().take() {
                    if let Some(mut surf) = s.surf.take() {
                        surf.release();
                    }
                    let _ = DeleteObject(s.font);
                    let _ = DeleteObject(s.mono_font);
                    let _ = DeleteObject(s.brush);
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
