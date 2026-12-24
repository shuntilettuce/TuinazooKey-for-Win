//! ユーザ辞書の設定 (Mac版と同じ形): 見出し・「＋ 追加」・フィルター・登録した語の表。
//!
//! 「＋ 追加」で上に 単語・読み・品詞 の欄が出て、「完了」(かEnter) で登録する。表の行の鉛筆で直し、ごみ箱で消す。
//! 動詞と形容詞は活用した形も一緒に登録する。中身は %APPDATA%\TuinazookeyWin\user_dict.tsv (読みTAB単語TAB品詞)。
//! 行の▲▼で候補の順位を上げ下げする (候補のウィンドウのCtrl+Shift+↑↓と同じ)。辞書にない語の順位は「そのほかの単語の順位」(rankui) で扱う。
//! Mac版の「ヒント」はWindows版に無い。
//!
//! 辞書の管理 (shunti IMEから): 語をパックに分ける。フィルターの左の「パック」で絞り込み・作る・名前を変える・消す。
//! 行を右クリックすると別のパックへ移せる。下の「読み込む」「書き出す」でMicrosoft IME・CSV・Mozcの形式を扱う。
//! 変えた操作はCtrl+Zで1つずつ戻せる。

use std::cell::RefCell;
use tzk_core::store::UserWord;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_ALIASED;
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;
use windows::Win32::Graphics::Gdi::{ClientToScreen, CreateSolidBrush, DeleteObject, InvalidateRect, HBRUSH, HFONT};
use windows::Win32::UI::Input::KeyboardAndMouse::{SetFocus, VK_RETURN, VK_TAB};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::ui::{self, rect, rgba, Hits, Pen, Surface};

const CLASS: PCWSTR = w!("TzkDictWindow");
// Mac版のウィンドウで測った値
const W: f32 = 600.0;
const H: f32 = 460.0;
const TOP: f32 = 6.0;
const ROW: f32 = 25.0;
const HEAD_H: f32 = 24.0;
const EN_CHANGE: u32 = 0x0300;
const BG: u32 = 0xececec;
const INK: u32 = 0x242424;
const SUB: u32 = 0x6e6e6e;
const FIELD_LINE: u32 = 0xc8c8c8;
const ID_READING: usize = 11;
const ID_SURFACE: usize = 12;
const ID_FILTER: usize = 13;
/// 「＋ 追加」で欄を出した時に、下の物が下がる量
const FORM_SHIFT: f32 = 60.0;
/// 表の列の左端 (単語・読み・品詞はMac版の 単語・読み・ヒント の位置。パックはその右)
const COL: [f32; 4] = [154.0, 271.0, 388.0, 470.0];

/// 品詞の選択肢: (表示, 保存する品詞, 活用の種類0=しない)
const KINDS: [(&str, &str, usize); 8] = [
    ("名詞", "名詞", 0),
    ("人名", "人名", 0),
    ("地名", "地名", 0),
    ("短縮よみ", "短縮よみ", 0),
    ("動詞 (五段)", "名詞", 1),
    ("動詞 (一段)", "名詞", 2),
    ("動詞 (する)", "名詞", 3),
    ("形容詞", "名詞", 5),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hit {
    Plus,
    Done,
    Kind,
    Open,
    Edit(usize),
    Delete(usize),
    Up(usize),
    Down(usize),
    Ranks,
    Pack,
    Import,
    Export,
    Row(usize),
}

/// 表に出すパック。
#[derive(Clone, PartialEq, Eq, Debug)]
enum View {
    All,
    Unfiled,
    Pack(String),
}

/// Ctrl+Zで戻すための、変える前の中身。
struct Snap {
    words: Vec<UserWord>,
    packs: Vec<String>,
    what: String,
}

struct Fonts {
    head: IDWriteTextFormat,
    note: IDWriteTextFormat,
    label: IDWriteTextFormat,
    small: IDWriteTextFormat,
    icon: IDWriteTextFormat,
}

struct Dict {
    hwnd: HWND,
    reading: HWND,
    surface: HWND,
    filter: HWND,
    surf: Option<Surface>,
    fonts: Option<Fonts>,
    font: HFONT,
    brush: HBRUSH,
    words: Vec<UserWord>,
    kind: usize,
    /// 欄を出しているか (「＋ 追加」か鉛筆を押した)
    adding: bool,
    /// 鉛筆で直している語 (読み, 単語)
    editing: Option<(String, String)>,
    scroll: f32,
    content_h: f32,
    status: String,
    hover: Option<Hit>,
    hits: Hits<Hit>,
    kind_rect: D2D_RECT_F,
    pack_rect: D2D_RECT_F,
    view: View,
    packs: Vec<String>,
    /// パックの名前の欄を出している (Noneの中身は新しく作る、Someは名前を変える元の名前)
    pack_form: Option<Option<String>>,
    undo: Vec<Snap>,
}

thread_local! {
    static DICT: RefCell<Option<Dict>> = const { RefCell::new(None) };
}

fn open() -> bool {
    ui::register(CLASS, Some(proc_), true);
    let Some(hwnd) = ui::create_frame(CLASS, "ユーザ辞書の設定", W, H, WINDOW_EX_STYLE(0)) else { return false };
    let Some(surf) = Surface::new(hwnd) else { return false };
    let surface = ui::create_edit(hwnd, ID_SURFACE, false);
    let reading = ui::create_edit(hwnd, ID_READING, false);
    let filter = ui::create_edit(hwnd, ID_FILTER, false);
    let font = ui::edit_font(hwnd, 12.5);
    for e in [surface, reading, filter] {
        ui::set_font(e, font);
        unsafe {
            let _ = SetWindowSubclass(e, Some(field_proc), 1, 0);
        }
    }
    let brush = unsafe { CreateSolidBrush(ui::colorref(0xffffff)) };
    let words = crate::shared::user_words();
    let packs = crate::dictpack::packs(&words);
    DICT.with(|d| {
        *d.borrow_mut() = Some(Dict {
            hwnd,
            reading,
            surface,
            filter,
            surf: Some(surf),
            fonts: None,
            font,
            brush,
            words,
            pack_rect: rect(0.0, 0.0, 0.0, 0.0),
            view: View::All,
            packs,
            pack_form: None,
            undo: Vec::new(),
            kind: 0,
            adding: false,
            editing: None,
            scroll: 0.0,
            content_h: 0.0,
            status: String::new(),
            hover: None,
            hits: Hits::default(),
            kind_rect: rect(0.0, 0.0, 0.0, 0.0),
        })
    });
    layout();
    true
}

fn shift(adding: bool) -> f32 {
    if adding {
        FORM_SHIFT
    } else {
        0.0
    }
}

/// パックの選び口の幅
const PACK_W: f32 = 150.0;

/// 欄の矩形: (単語, 読み, 品詞, フィルター)
fn field_rects(vw: f32, adding: bool) -> [D2D_RECT_F; 4] {
    let fy = |cy: f32| rect(61.0, TOP + cy - 10.0, vw - 17.0, TOP + cy + 10.0);
    let s = shift(adding);
    [fy(31.0), fy(60.0), fy(89.0), rect(24.0 + PACK_W, TOP + 78.0 + s, vw - 76.0, TOP + 98.0 + s)]
}

/// パックの選び口の矩形 (フィルターの左)。
fn pack_rect(vw: f32, adding: bool) -> D2D_RECT_F {
    let f = field_rects(vw, adding)[3];
    rect(16.0, f.top, 16.0 + PACK_W, f.bottom)
}

fn view_label(v: &View) -> String {
    match v {
        View::All => "パック：すべて".into(),
        View::Unfiled => "パック：未収録".into(),
        View::Pack(p) => format!("パック：{p}"),
    }
}

fn layout() {
    DICT.with(|d| {
        if let Some(s) = d.borrow().as_ref() {
            let (vw, _) = s.surf.as_ref().map(|x| x.size()).unwrap_or((W, H));
            let r = field_rects(vw, s.adding);
            for (e, rr) in [(s.surface, r[0]), (s.reading, r[1]), (s.filter, r[3])] {
                ui::place_child(e, rect(rr.left + 5.0, rr.top + 2.0, rr.right - 5.0, rr.bottom - 2.0));
            }
            let sh = if s.adding { SW_SHOWNOACTIVATE } else { SW_HIDE };
            // パックの名前の欄は単語の欄を借りる (読みは出さない)
            let rh = if s.adding && s.pack_form.is_none() { SW_SHOWNOACTIVATE } else { SW_HIDE };
            unsafe {
                let _ = ShowWindow(s.surface, sh);
                let _ = ShowWindow(s.reading, rh);
            }
        }
    });
}

fn invalidate() {
    DICT.with(|d| {
        if let Some(s) = d.borrow().as_ref() {
            unsafe {
                let _ = InvalidateRect(s.hwnd, None, false);
            }
        }
    });
    if ui::test_mode() {
        render();
    }
}

/// フィルターで絞った一覧 (wordsの番号)。読みか単語に含む語。
fn visible_rows(s: &Dict) -> Vec<usize> {
    let q = ui::get_text(s.filter).trim().to_string();
    let qh = tzk_core::text::to_hiragana(&q);
    let in_view = |w: &UserWord| match &s.view {
        View::All => true,
        View::Unfiled => w.pack.is_empty(),
        View::Pack(p) => &w.pack == p,
    };
    let mut v: Vec<usize> = (0..s.words.len()).filter(|&i| in_view(&s.words[i]) && (q.is_empty() || s.words[i].reading.contains(&qh) || s.words[i].surface.contains(&q))).collect();
    // 新しく登録したものが上
    v.reverse();
    v
}

fn render() {
    DICT.with(|d| {
        let mut g = d.borrow_mut();
        let Some(st) = g.as_mut() else { return };
        let Some(mut surf) = st.surf.take() else { return };
        let rows = visible_rows(st);
        let mut hits = Hits::default();
        let mut content = 0.0;
        let mut kind_rect = rect(0.0, 0.0, 0.0, 0.0);
        st.pack_rect = pack_rect(surf.size().0, st.adding);
        if st.fonts.is_none() {
            st.fonts = (|| {
                Some(Fonts {
                    head: ui::text_format(&surf.dw, 20.0, true)?,
                    note: ui::text_format(&surf.dw, 9.5, false)?,
                    label: ui::text_format(&surf.dw, 12.5, false)?,
                    small: ui::text_format(&surf.dw, 11.0, false)?,
                    icon: icon_format(&surf.dw)?,
                })
            })();
        }
        let s = &*st;
        if let Some(f) = s.fonts.as_ref() {
            surf.draw("TzkDictWindow", |pen, vw, vh| content = paint(s, f, pen, vw, vh, &rows, &mut hits, &mut kind_rect));
        }
        st.surf = Some(surf);
        st.hits = hits;
        st.content_h = content;
        st.kind_rect = kind_rect;
    });
}

pub(crate) fn icon_format(dw: &windows::Win32::Graphics::DirectWrite::IDWriteFactory) -> Option<IDWriteTextFormat> {
    use windows::Win32::Graphics::DirectWrite::*;
    let fam = if ui::has_font("Segoe Fluent Icons") { w!("Segoe Fluent Icons") } else { w!("Segoe MDL2 Assets") };
    unsafe { dw.CreateTextFormat(fam, None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, 11.0, w!("ja-jp")).ok() }
}

/// 白い欄 (macOSの文字の欄)。
pub(crate) fn field(pen: &Pen, r: D2D_RECT_F) {
    pen.fill(r, 0.0, rgba(FIELD_LINE, 1.0));
    pen.fill(rect(r.left + 1.0, r.top + 1.0, r.right - 1.0, r.bottom - 1.0), 0.0, rgba(0xffffff, 1.0));
}

#[allow(clippy::too_many_arguments)]
fn paint(st: &Dict, f: &Fonts, pen: &Pen, vw: f32, vh: f32, rows: &[usize], hits: &mut Hits<Hit>, kind_rect: &mut D2D_RECT_F) -> f32 {
    pen.fill(rect(0.0, 0.0, vw, vh), 0.0, rgba(BG, 1.0));
    let r = field_rects(vw, st.adding);
    let note = "このPCの中だけに保存します。動詞と形容詞は活用した形も合わせて登録します。";
    if let (true, Some(old)) = (st.adding, st.pack_form.as_ref()) {
        // パックの名前の欄と「完了」
        let msg = match old {
            None => "新しいパックの名前を入れてください".to_string(),
            Some(o) => format!("パック「{o}」の新しい名前を入れてください"),
        };
        pen.text_center(&msg, &f.note, rect(0.0, TOP, vw, TOP + 12.0), rgba(0x4d4d4d, 1.0));
        let label = "名前";
        let (lw, lh) = pen.measure(label, &f.label, 100.0);
        pen.text(label, &f.label, 52.0 - lw, (r[0].top + r[0].bottom - lh) / 2.0, 100.0, rgba(INK, 1.0));
        field(pen, r[0]);
        let done = rect(vw / 2.0 - 33.0, TOP + 108.0, vw / 2.0 + 33.0, TOP + 128.0);
        ui::mac_button(pen, &f.label, "✓  完了", done, st.hover == Some(Hit::Done), true);
        hits.add(done, Hit::Done);
    } else if st.adding {
        // 単語・読み・品詞の欄と「完了」
        pen.text_center(note, &f.note, rect(0.0, TOP, vw, TOP + 12.0), rgba(0x4d4d4d, 1.0));
        for (label, rr) in [("単語", r[0]), ("読み", r[1]), ("品詞", r[2])] {
            let (lw, lh) = pen.measure(label, &f.label, 100.0);
            pen.text(label, &f.label, 52.0 - lw, (rr.top + rr.bottom - lh) / 2.0, 100.0, rgba(INK, 1.0));
        }
        field(pen, r[0]);
        field(pen, r[1]);
        // 品詞: 選ぶ部品 (押すと一覧)
        let k = r[2];
        ui::mac_button(pen, &f.label, "", k, st.hover == Some(Hit::Kind), true);
        let (_, th) = pen.measure(KINDS[st.kind].0, &f.label, 300.0);
        pen.text(KINDS[st.kind].0, &f.label, k.left + 8.0, (k.top + k.bottom - th) / 2.0, 300.0, rgba(INK, 1.0));
        let ar = rect(k.right - 17.0, k.top + 2.0, k.right - 2.0, k.bottom - 2.0);
        pen.fill(ar, 4.0, rgba(0x2f7ff6, 1.0));
        let cx = (ar.left + ar.right) / 2.0;
        let cy = (ar.top + ar.bottom) / 2.0;
        for (y0, y1) in [(cy - 1.5, cy - 4.5), (cy + 1.5, cy + 4.5)] {
            pen.line(cx - 3.0, y0, cx, y1, 1.2, rgba(0xffffff, 1.0));
            pen.line(cx, y1, cx + 3.0, y0, 1.2, rgba(0xffffff, 1.0));
        }
        hits.add(k, Hit::Kind);
        *kind_rect = k;
        let done = rect(vw / 2.0 - 33.0, TOP + 108.0, vw / 2.0 + 33.0, TOP + 128.0);
        ui::mac_button(pen, &f.label, "✓  完了", done, st.hover == Some(Hit::Done), true);
        hits.add(done, Hit::Done);
    } else {
        pen.text_center("ユーザ辞書の設定", &f.head, rect(0.0, TOP + 1.0, vw, TOP + 25.0), rgba(INK, 1.0));
        pen.text_center(note, &f.note, rect(0.0, TOP + 27.0, vw, TOP + 39.0), rgba(0x4d4d4d, 1.0));
        let plus = rect(vw / 2.0 - 33.0, TOP + 47.0, vw / 2.0 + 33.0, TOP + 67.0);
        ui::mac_button(pen, &f.label, "＋  追加", plus, st.hover == Some(Hit::Plus), true);
        hits.add(plus, Hit::Plus);
        let label = "そのほかの単語の順位…";
        let rb = rect(vw - 24.0 - pen.measure(label, &f.small, 300.0).0 - 16.0, plus.top, vw - 24.0, plus.bottom);
        ui::mac_button(pen, &f.small, label, rb, st.hover == Some(Hit::Ranks), true);
        hits.add(rb, Hit::Ranks);
    }
    // パックの選び口・フィルター・語の数
    let pr = pack_rect(vw, st.adding);
    ui::mac_button(pen, &f.label, "", pr, st.hover == Some(Hit::Pack), true);
    let pl = view_label(&st.view);
    let (_, ph) = pen.measure(&pl, &f.label, 300.0);
    pen.text_clip(&pl, &f.label, pr.left + 8.0, (pr.top + pr.bottom - ph) / 2.0, PACK_W - 30.0, rgba(INK, 1.0));
    let (cx, cy) = (pr.right - 10.0, (pr.top + pr.bottom) / 2.0);
    pen.line(cx - 3.5, cy - 1.5, cx, cy + 2.0, 1.2, rgba(SUB, 1.0));
    pen.line(cx, cy + 2.0, cx + 3.5, cy - 1.5, 1.2, rgba(SUB, 1.0));
    hits.add(pr, Hit::Pack);
    field(pen, r[3]);
    if ui::get_text(st.filter).is_empty() {
        pen.text("フィルター…", &f.label, r[3].left + 8.0, r[3].top + 2.0, 300.0, rgba(0xb0b0b0, 1.0));
    }
    pen.text(&format!("単語数：{}", rows.len()), &f.label, r[3].right + 8.0, r[3].top + 1.0, 100.0, rgba(SUB, 1.0));
    // 表: 見出しの行と、縞の行
    let s = shift(st.adding);
    let t = rect(24.0, TOP + 106.0 + s, vw - 24.0, vh - 44.0);
    pen.fill(t, 0.0, rgba(0xffffff, 1.0));
    pen.fill(rect(t.left, t.top + HEAD_H, t.right, t.top + HEAD_H + 1.0), 0.0, rgba(0xdcdcdc, 1.0));
    for (i, name) in ["単語", "読み", "品詞", "パック"].iter().enumerate() {
        let x = t.left + COL[i] - 24.0;
        pen.fill(rect(x - 10.0, t.top + 5.0, x - 9.0, t.top + HEAD_H - 5.0), 0.0, rgba(0xdcdcdc, 1.0));
        pen.text(name, &f.small, x, t.top + 5.0, 100.0, rgba(0x4d4d4d, 1.0));
    }
    let top = t.top + HEAD_H + 1.0;
    unsafe {
        pen.rt.PushAxisAlignedClip(&rect(t.left, top, t.right, t.bottom), D2D1_ANTIALIAS_MODE_ALIASED);
    }
    let mut k = (st.scroll / ROW) as usize;
    let mut y = top - st.scroll + ROW * k as f32;
    let mut hist = crate::shared::history().lock().unwrap_or_else(|p| p.into_inner());
    hist.refresh();
    while y < t.bottom {
        if k % 2 == 1 {
            pen.fill(rect(t.left, y, t.right, y + ROW), 0.0, rgba(0xf4f4f4, 1.0));
        }
        if let Some(&i) = rows.get(k) {
            let wd = &st.words[i];
            let mid = y + ROW / 2.0;
            // 行の右クリック (パックへ移す) 用。ボタンより先に足す (ボタンが上)
            hits.add(rect(t.left, y, t.right, y + ROW), Hit::Row(i));
            for (h, glyph, l, rr) in [(Hit::Edit(i), "\u{E70F}", t.left + 16.0, t.left + 46.0), (Hit::Delete(i), "\u{E74D}", t.left + 52.0, t.left + 84.0)] {
                let b = rect(l, mid - 9.0, rr, mid + 9.0);
                ui::mac_button(pen, &f.icon, glyph, b, st.hover == Some(h), true);
                hits.add(b, h);
            }
            let level = hist.rank(&wd.reading, &wd.surface);
            for (h, glyph, l) in [(Hit::Up(i), "▲", t.left + 88.0), (Hit::Down(i), "▼", t.left + 106.0)] {
                let b = rect(l, mid - 9.0, l + 16.0, mid + 9.0);
                let max = if matches!(h, Hit::Up(_)) { tzk_core::store::RANK_MAX } else { -tzk_core::store::RANK_MAX };
                ui::mac_button(pen, &f.note, glyph, b, st.hover == Some(h), level != max);
                hits.add(b, h);
            }
            let kind = if wd.kind.is_empty() { "名詞" } else { wd.kind.as_str() };
            for (c, s_) in [(0, wd.surface.as_str()), (1, wd.reading.as_str()), (2, kind), (3, wd.pack.as_str())] {
                let x = t.left + COL[c] - 24.0;
                let (_, th) = pen.measure(s_, &f.label, 110.0);
                let mut wmax = if c == 3 { (t.right - 12.0 - x).max(20.0) } else { COL[c + 1] - COL[c] - 8.0 };
                if c == 0 && level != 0 {
                    // 順位の段を単語の後ろに出す
                    let mark = tzk_core::compose::rank_mark(level);
                    let mw = pen.measure(&mark, &f.note, 100.0).0;
                    wmax -= mw + 4.0;
                    let ww = pen.measure(s_, &f.label, 1000.0).0.min(wmax);
                    pen.text(&mark, &f.note, x + ww + 4.0, mid - 6.0, 100.0, rgba(crate::candwin::theme().accent, 1.0));
                }
                pen.text_clip(s_, &f.label, x, mid - th / 2.0, wmax, rgba(if c == 3 { SUB } else { INK }, 1.0));
            }
        }
        y += ROW;
        k += 1;
    }
    drop(hist);
    if rows.is_empty() {
        let msg = if st.words.is_empty() { "まだ何も登録していません。「＋ 追加」から登録します" } else { "フィルターに合う語はありません" };
        pen.text_center(msg, &f.small, rect(t.left, top + 40.0, t.right, top + 60.0), rgba(SUB, 1.0));
    }
    unsafe {
        pen.rt.PopAxisAlignedClip();
    }
    let content = rows.len() as f32 * ROW;
    pen.scrollbar(t.right - 7.0, top, t.bottom - top, st.scroll, content);
    // 下: テキストで開く・知らせ
    let open = rect(24.0, vh - 33.0, 24.0 + pen.measure("テキストで開く", &f.label, 300.0).0 + 18.0, vh - 13.0);
    ui::mac_button(pen, &f.label, "テキストで開く", open, st.hover == Some(Hit::Open), true);
    hits.add(open, Hit::Open);
    let mut x = open.right + 8.0;
    for (label, h) in [("読み込む…", Hit::Import), ("書き出す…", Hit::Export)] {
        let b = rect(x, vh - 33.0, x + pen.measure(label, &f.label, 300.0).0 + 18.0, vh - 13.0);
        ui::mac_button(pen, &f.label, label, b, st.hover == Some(h), true);
        hits.add(b, h);
        x = b.right + 8.0;
    }
    if !st.status.is_empty() {
        pen.text_clip(&st.status, &f.small, x + 4.0, vh - 30.0, vw - x - 28.0, rgba(INK, 0.85));
    }
    content
}

fn set_status(s: String) {
    DICT.with(|d| {
        if let Some(st) = d.borrow_mut().as_mut() {
            st.status = s;
        }
    });
}

/// 読みは平仮名にそろえる (カタカナで打っても通る)。
pub(crate) fn normalize_reading(r: &str) -> String {
    tzk_core::text::to_hiragana(r.trim())
}

fn set_adding(on: bool) {
    let focus = DICT.with(|d| {
        let mut g = d.borrow_mut();
        let st = g.as_mut()?;
        st.adding = on;
        if !on {
            st.editing = None;
            st.pack_form = None;
        }
        Some(st.surface)
    });
    layout();
    if on && !ui::test_mode() {
        if let Some(e) = focus {
            unsafe {
                let _ = SetFocus(e);
            }
        }
    }
    invalidate();
}

/// 辞書とパックを変える。変える前をCtrl+Z用に積み、保存して表を新しくする。
fn commit(words: Vec<UserWord>, packs: Vec<String>, what: &str, msg: String) {
    let (old_w, old_p) = DICT.with(|d| d.borrow().as_ref().map(|s| (s.words.clone(), s.packs.clone()))).unwrap_or_default();
    crate::shared::save_user_words(&words);
    crate::dictpack::save_packs(&packs);
    DICT.with(|d| {
        if let Some(st) = d.borrow_mut().as_mut() {
            st.undo.push(Snap { words: old_w, packs: old_p, what: what.into() });
            if st.undo.len() > 50 {
                st.undo.remove(0);
            }
            st.words = words;
            st.packs = packs;
            st.status = format!("{msg}（Ctrl+Zで戻す）");
            st.hover = None;
        }
    });
    invalidate();
}

/// Ctrl+Z: 最後の変更を戻す。
fn undo() {
    let Some(snap) = DICT.with(|d| d.borrow_mut().as_mut().and_then(|s| s.undo.pop())) else {
        set_status("戻す操作はありません".into());
        invalidate();
        return;
    };
    crate::shared::save_user_words(&snap.words);
    crate::dictpack::save_packs(&snap.packs);
    crate::diag(&format!("dict undo {}", snap.what));
    DICT.with(|d| {
        if let Some(st) = d.borrow_mut().as_mut() {
            if let View::Pack(p) = &st.view {
                if !snap.packs.contains(p) {
                    st.view = View::All;
                }
            }
            st.words = snap.words;
            st.packs = snap.packs;
            st.status = format!("{}を戻しました", snap.what);
        }
    });
    invalidate();
}

/// パックの名前の欄で「完了」: 作るか名前を変える。
fn pack_submit() {
    let Some((name, old, mut packs)) = DICT.with(|d| d.borrow().as_ref().and_then(|s| Some((ui::get_text(s.surface).trim().to_string(), s.pack_form.clone()?, s.packs.clone())))) else { return };
    if name.is_empty() {
        set_status("パックの名前を入れてください".into());
        invalidate();
        return;
    }
    if packs.contains(&name) && old.as_deref() != Some(name.as_str()) {
        set_status(format!("「{name}」というパックはもうあります"));
        invalidate();
        return;
    }
    let mut words = crate::shared::user_words();
    let msg = match &old {
        None => {
            packs.push(name.clone());
            format!("パック「{name}」を作りました")
        }
        Some(o) => {
            for p in packs.iter_mut().filter(|p| *p == o) {
                *p = name.clone();
            }
            for w in words.iter_mut().filter(|w| &w.pack == o) {
                w.pack = name.clone();
            }
            format!("パック「{o}」を「{name}」に変えました")
        }
    };
    let what = if old.is_none() { "パックを作ったの" } else { "名前を変えたの" };
    commit(words, packs, what, msg);
    if let Some(e) = DICT.with(|d| {
        let mut g = d.borrow_mut();
        let st = g.as_mut()?;
        st.view = View::Pack(name.clone());
        Some(st.surface)
    }) {
        ui::set_text(e, "");
    }
    set_adding(false);
}

fn add_entry() {
    if DICT.with(|d| d.borrow().as_ref().map(|s| s.pack_form.is_some())).unwrap_or(false) {
        pack_submit();
        return;
    }
    let Some((r, s, kind, editing)) = DICT.with(|d| d.borrow().as_ref().map(|st| (normalize_reading(&ui::get_text(st.reading)), ui::get_text(st.surface).trim().to_string(), st.kind, st.editing.clone()))) else { return };
    if r.is_empty() && s.is_empty() && editing.is_none() {
        // 何も打たずに「完了」: 欄を閉じるだけ
        set_adding(false);
        return;
    }
    if r.is_empty() || s.is_empty() {
        set_status("単語と読みの両方を打ってください".into());
        invalidate();
        return;
    }
    if r.chars().any(|c| !tzk_core::text::is_kana(c) && c != 'ー' && !c.is_ascii_alphanumeric()) {
        set_status("読みは仮名で打ってください".into());
        invalidate();
        return;
    }
    let (_, saved_kind, conj) = KINDS[kind];
    let mut words = crate::shared::user_words();
    // 登録先: 直す時は元のパック、新しい語は今表に出しているパック
    let view_pack = DICT.with(|d| match d.borrow().as_ref().map(|s| s.view.clone()) {
        Some(View::Pack(p)) => p,
        _ => String::new(),
    });
    let mut pack = view_pack;
    if let Some((er, es)) = &editing {
        if let Some(w) = words.iter().find(|w| &w.reading == er && &w.surface == es) {
            pack = w.pack.clone();
        }
        words.retain(|w| !(&w.reading == er && &w.surface == es));
    }
    let mut added = 0;
    let mut push = |rr: &str, ss: &str| {
        if !words.iter().any(|w| w.reading == rr && w.surface == ss) {
            words.push(UserWord { reading: rr.into(), surface: ss.into(), kind: saved_kind.into(), pack: pack.clone() });
            added += 1;
        }
    };
    push(&r, &s);
    if conj != 0 {
        for (rr, ss) in tzk_core::conjugate::conjugate_pair(&r, &s, tzk_core::conjugate::from_index(conj)) {
            push(&rr, &ss);
        }
    }
    crate::diag(&format!("dict add [{}] [{}] kind={} added={}", r, s, KINDS[kind].0, added));
    let msg = match added {
        0 => format!("「{s}」（{r}）はもう登録してあります"),
        1 => format!("「{s}」（{r}）を登録しました"),
        n => format!("「{s}」（{r}）の活用した形と合わせて{n}語登録しました"),
    };
    if added > 0 || editing.is_some() {
        let packs = DICT.with(|d| d.borrow().as_ref().map(|s| s.packs.clone())).unwrap_or_default();
        commit(words, packs, if editing.is_some() { "直したの" } else { "登録したの" }, msg);
    } else {
        set_status(msg);
    }
    let fields = DICT.with(|d| {
        let mut g = d.borrow_mut();
        let st = g.as_mut()?;
        st.scroll = 0.0;
        Some((st.reading, st.surface))
    });
    // 欄の字を変えるとEN_CHANGEがすぐ届くので、借りるのを終えてから変える
    if let Some((reading, surface)) = fields {
        ui::set_text(reading, "");
        ui::set_text(surface, "");
    }
    set_adding(false);
}

fn delete_entry(i: usize) {
    let mut words = crate::shared::user_words();
    let Some(target) = DICT.with(|d| d.borrow().as_ref().and_then(|s| s.words.get(i).map(|w| (w.reading.clone(), w.surface.clone())))) else { return };
    words.retain(|w| !(w.reading == target.0 && w.surface == target.1));
    crate::diag(&format!("dict delete [{}] [{}]", target.0, target.1));
    let packs = DICT.with(|d| d.borrow().as_ref().map(|s| s.packs.clone())).unwrap_or_default();
    commit(words, packs, "消したの", format!("「{}」（{}）を消しました", target.1, target.0));
}

/// 登録した語の順位を上げ下げする。
fn rank_entry(i: usize, d: i32) {
    let Some((r, s)) = DICT.with(|x| x.borrow().as_ref().and_then(|s| s.words.get(i).map(|w| (w.reading.clone(), w.surface.clone())))) else { return };
    let (_, msg) = crate::rankui::step(&r, &s, d);
    set_status(msg);
    invalidate();
}

/// 語を別のパックへ移す (空なら未収録へ)。
fn move_entry(i: usize, to: &str) {
    let Some(target) = DICT.with(|d| d.borrow().as_ref().and_then(|s| s.words.get(i).map(|w| (w.reading.clone(), w.surface.clone())))) else { return };
    let mut words = crate::shared::user_words();
    for w in words.iter_mut().filter(|w| w.reading == target.0 && w.surface == target.1) {
        w.pack = to.into();
    }
    let packs = DICT.with(|d| d.borrow().as_ref().map(|s| s.packs.clone())).unwrap_or_default();
    let dest = if to.is_empty() { "未収録".to_string() } else { format!("パック「{to}」") };
    commit(words, packs, "移したの", format!("「{}」を{dest}へ移しました", target.1));
}

/// パックを消す。中の語も消すか、未収録に残すかを聞く。
fn delete_pack(name: &str) {
    let n = DICT.with(|d| d.borrow().as_ref().map(|s| s.words.iter().filter(|w| w.pack == name).count())).unwrap_or(0);
    let drop_words = if n == 0 {
        false
    } else {
        match crate::updatedlg::ask3("パックを消す", &format!("パック「{name}」には{n}語あります。パックの中の語も消しますか？"), "語も消す", "語は残す") {
            Some(b) => b,
            None => return,
        }
    };
    let mut words = crate::shared::user_words();
    if drop_words {
        words.retain(|w| w.pack != name);
    } else {
        for w in words.iter_mut().filter(|w| w.pack == name) {
            w.pack.clear();
        }
    }
    let mut packs = DICT.with(|d| d.borrow().as_ref().map(|s| s.packs.clone())).unwrap_or_default();
    packs.retain(|p| p != name);
    DICT.with(|d| {
        if let Some(st) = d.borrow_mut().as_mut() {
            st.view = View::All;
        }
    });
    let msg = if drop_words { format!("パック「{name}」と中の{n}語を消しました") } else { format!("パック「{name}」を消しました") };
    commit(words, packs, "パックを消したの", msg);
}

/// パックの名前の欄を出す (None = 新しく作る)。
fn open_pack_form(old: Option<String>) {
    let e = DICT.with(|d| {
        let mut g = d.borrow_mut();
        let st = g.as_mut()?;
        st.editing = None;
        st.pack_form = Some(old.clone());
        Some(st.surface)
    });
    if let Some(e) = e {
        ui::set_text(e, old.as_deref().unwrap_or(""));
    }
    set_adding(true);
}

const M_ALL: usize = 1;
const M_UNFILED: usize = 2;
const M_NEW: usize = 3;
const M_RENAME: usize = 4;
const M_DELETE: usize = 5;
const M_PACK0: usize = 100;

/// 「パック」の一覧のメニュー。
fn pack_menu() {
    let Some((hwnd, r, view, packs)) = DICT.with(|d| d.borrow().as_ref().map(|s| (s.hwnd, s.pack_rect, s.view.clone(), s.packs.clone()))) else { return };
    let pick = unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        let chk = |on: bool| MF_STRING | if on { MF_CHECKED } else { MF_UNCHECKED };
        let _ = AppendMenuW(m, chk(view == View::All), M_ALL, w!("すべて"));
        let _ = AppendMenuW(m, chk(view == View::Unfiled), M_UNFILED, w!("未収録"));
        if !packs.is_empty() {
            let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
        }
        for (i, p) in packs.iter().enumerate() {
            let _ = AppendMenuW(m, chk(view == View::Pack(p.clone())), M_PACK0 + i, &HSTRING::from(p.as_str()));
        }
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(m, MF_STRING, M_NEW, w!("新しいパック…"));
        if let View::Pack(p) = &view {
            let _ = AppendMenuW(m, MF_STRING, M_RENAME, &HSTRING::from(format!("「{p}」の名前を変える…")));
            let _ = AppendMenuW(m, MF_STRING, M_DELETE, &HSTRING::from(format!("「{p}」を消す…")));
        }
        popup(m, hwnd, r)
    };
    match pick {
        0 => return,
        M_NEW => return open_pack_form(None),
        M_RENAME | M_DELETE => {
            if let View::Pack(p) = view {
                if pick == M_RENAME {
                    open_pack_form(Some(p));
                } else {
                    delete_pack(&p);
                }
            }
            return;
        }
        _ => {}
    }
    let v = match pick {
        M_ALL => View::All,
        M_UNFILED => View::Unfiled,
        n => match packs.get(n - M_PACK0) {
            Some(p) => View::Pack(p.clone()),
            None => return,
        },
    };
    DICT.with(|d| {
        if let Some(st) = d.borrow_mut().as_mut() {
            st.view = v;
            st.scroll = 0.0;
        }
    });
    invalidate();
}

/// メニューを矩形の下に出し、選んだ番号を返す (0 = 選ばなかった)。メニューは消す。
pub(crate) unsafe fn popup(m: HMENU, hwnd: HWND, r: D2D_RECT_F) -> usize {
    let d = ui::dpi_of(hwnd);
    let mut pt = POINT { x: (r.left * d) as i32, y: (r.bottom * d) as i32 };
    let _ = ClientToScreen(hwnd, &mut pt);
    let got = TrackPopupMenu(m, TPM_RETURNCMD | TPM_LEFTALIGN | TPM_TOPALIGN | TPM_NONOTIFY, pt.x, pt.y, 0, hwnd, None);
    let _ = DestroyMenu(m);
    got.0 as usize
}

const R_EDIT: usize = 1;
const R_DELETE: usize = 2;
const R_UNFILED: usize = 3;

/// 行の右クリック: 直す・消す・パックへ移す。
fn row_menu(i: usize, x: f32, y: f32) {
    let Some((hwnd, packs, cur)) = DICT.with(|d| d.borrow().as_ref().and_then(|s| Some((s.hwnd, s.packs.clone(), s.words.get(i)?.pack.clone())))) else { return };
    let pick = unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        let Ok(sub) = CreatePopupMenu() else { return };
        let chk = |on: bool| MF_STRING | if on { MF_CHECKED } else { MF_UNCHECKED };
        let _ = AppendMenuW(sub, chk(cur.is_empty()), R_UNFILED, w!("未収録"));
        for (k, p) in packs.iter().enumerate() {
            let _ = AppendMenuW(sub, chk(&cur == p), M_PACK0 + k, &HSTRING::from(p.as_str()));
        }
        let _ = AppendMenuW(m, MF_STRING, R_EDIT, w!("直す"));
        let _ = AppendMenuW(m, MF_STRING, R_DELETE, w!("消す"));
        let _ = AppendMenuW(m, MF_POPUP, sub.0 as usize, w!("パックへ移す"));
        popup(m, hwnd, rect(x, y, x, y))
    };
    match pick {
        0 => {}
        R_EDIT => edit_entry(i),
        R_DELETE => delete_entry(i),
        R_UNFILED => move_entry(i, ""),
        n => {
            if let Some(p) = packs.get(n - M_PACK0) {
                move_entry(i, p);
            }
        }
    }
}

/// ファイルを選ぶ (open = 読み込み)。書き出しは拡張子を付ける。
fn pick_file(open: bool, ext: &str, title: &str) -> Option<std::path::PathBuf> {
    use windows::Win32::UI::Controls::Dialogs::*;
    let owner = DICT.with(|d| d.borrow().as_ref().map(|s| s.hwnd)).unwrap_or_default();
    let mut buf = [0u16; 1024];
    let name: Vec<u16> = if open { Vec::new() } else { format!("ユーザ辞書.{ext}").encode_utf16().collect() };
    buf[..name.len()].copy_from_slice(&name);
    let filter: Vec<u16> = if open {
        "辞書のテキスト (*.txt;*.csv;*.tsv)\0*.txt;*.csv;*.tsv\0すべてのファイル\0*.*\0\0".to_string()
    } else {
        format!("*.{ext}\0*.{ext}\0\0")
    }
    .encode_utf16()
    .collect();
    let title: Vec<u16> = format!("{title}\0").encode_utf16().collect();
    let def: Vec<u16> = format!("{ext}\0").encode_utf16().collect();
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: windows::core::PWSTR(buf.as_mut_ptr()),
        nMaxFile: buf.len() as u32,
        lpstrTitle: PCWSTR(title.as_ptr()),
        lpstrDefExt: PCWSTR(def.as_ptr()),
        Flags: if open { OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR } else { OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR },
        ..Default::default()
    };
    let ok = unsafe { if open { GetOpenFileNameW(&mut ofn) } else { GetSaveFileNameW(&mut ofn) } }.as_bool();
    if !ok {
        return None;
    }
    let n = buf.iter().position(|c| *c == 0).unwrap_or(0);
    Some(std::path::PathBuf::from(String::from_utf16_lossy(&buf[..n])))
}

/// 「読み込む」: Microsoft IME・Mozc・CSVのファイルを、ファイル名のパックとして足す。
fn import_file() {
    let Some(path) = pick_file(true, "txt", "読み込む辞書のファイルを選択") else { return };
    import_path(&path);
}

fn import_path(path: &std::path::Path) {
    let Ok(bytes) = std::fs::read(path) else {
        set_status("ファイルを読めませんでした".into());
        invalidate();
        return;
    };
    let mut packs = DICT.with(|d| d.borrow().as_ref().map(|s| s.packs.clone())).unwrap_or_default();
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "読み込んだ語".into());
    // 同じ名前のパックがあれば (2)・(3)… を付ける
    let mut name = stem.clone();
    let mut k = 2;
    while packs.contains(&name) {
        name = format!("{stem} ({k})");
        k += 1;
    }
    let got = crate::dictpack::import(&bytes, &name);
    if got.is_empty() {
        set_status("読める語がありませんでした".into());
        invalidate();
        return;
    }
    let mut words = crate::shared::user_words();
    let mut added = 0;
    for w in got {
        if !words.iter().any(|x| x.reading == w.reading && x.surface == w.surface) {
            words.push(w);
            added += 1;
        }
    }
    packs.push(name.clone());
    DICT.with(|d| {
        if let Some(st) = d.borrow_mut().as_mut() {
            st.view = View::Pack(name.clone());
            st.scroll = 0.0;
        }
    });
    crate::diag(&format!("dict import {} added={added}", path.display()));
    commit(words, packs, "読み込んだの", format!("パック「{name}」に{added}語読み込みました"));
}

/// 「書き出す」: 形式を選び、表に出している語を書き出す。
fn export_menu() {
    let Some((hwnd, view)) = DICT.with(|d| d.borrow().as_ref().map(|s| (s.hwnd, s.view.clone()))) else { return };
    let r = DICT.with(|d| {
        d.borrow().as_ref().and_then(|s| s.hits.rect_of(Hit::Export))
    });
    let pick = unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        for (i, (_, label, _)) in crate::dictpack::FORMATS.iter().enumerate() {
            let _ = AppendMenuW(m, MF_STRING, i + 1, &HSTRING::from(*label));
        }
        popup(m, hwnd, r.unwrap_or(rect(0.0, 0.0, 0.0, 0.0)))
    };
    let Some(&(fmt, _, ext)) = pick.checked_sub(1).and_then(|i| crate::dictpack::FORMATS.get(i)) else { return };
    let rows: Vec<UserWord> = DICT.with(|d| d.borrow().as_ref().map(|s| visible_rows(s).into_iter().rev().map(|i| s.words[i].clone()).collect())).unwrap_or_default();
    if rows.is_empty() {
        set_status("書き出す語がありません".into());
        invalidate();
        return;
    }
    let what = match &view {
        View::All => "すべての語".to_string(),
        View::Unfiled => "未収録の語".to_string(),
        View::Pack(p) => format!("パック「{p}」の語"),
    };
    let Some(path) = pick_file(false, ext, &format!("{what}を書き出す")) else { return };
    let ok = std::fs::write(&path, crate::dictpack::export(&rows, fmt)).is_ok();
    set_status(if ok { format!("{what}（{}語）を書き出しました", rows.len()) } else { "書き出せませんでした".into() });
    invalidate();
}

fn edit_entry(i: usize) {
    let got = DICT.with(|d| {
        let mut g = d.borrow_mut();
        let st = g.as_mut()?;
        let w = st.words.get(i)?.clone();
        st.kind = KINDS.iter().position(|k| k.1 == w.kind && k.2 == 0).unwrap_or(0);
        st.editing = Some((w.reading.clone(), w.surface.clone()));
        Some((st.reading, st.surface, w))
    });
    if let Some((re, se, w)) = got {
        ui::set_text(se, &w.surface);
        ui::set_text(re, &w.reading);
        set_adding(true);
    }
}

fn reload() {
    DICT.with(|d| {
        if let Some(st) = d.borrow_mut().as_mut() {
            st.words = crate::shared::user_words();
        }
    });
    invalidate();
}

pub fn toggle() {
    let existing = DICT.with(|d| d.borrow().as_ref().map(|s| s.hwnd));
    if let Some(h) = existing {
        if unsafe { IsWindowVisible(h).as_bool() && GetForegroundWindow() == h } {
            hide();
            return;
        }
        reload();
    } else if !open() {
        return;
    }
    let hwnd = DICT.with(|d| d.borrow().as_ref().map(|s| s.hwnd)).unwrap_or_default();
    ui::show_frame(hwnd);
    invalidate();
}

pub fn hide() {
    DICT.with(|d| {
        if let Some(s) = d.borrow().as_ref() {
            unsafe {
                let _ = ShowWindow(s.hwnd, SW_HIDE);
            }
        }
    });
}

pub fn is_visible() -> bool {
    DICT.with(|d| d.borrow().as_ref().map(|s| unsafe { IsWindowVisible(s.hwnd).as_bool() }).unwrap_or(false))
}

pub fn destroy() {
    if let Some(h) = DICT.with(|d| d.borrow().as_ref().map(|s| s.hwnd)) {
        unsafe {
            let _ = DestroyWindow(h);
        }
    }
}

/// 試験用: 「＋ 追加」を押し、読みと単語と品詞を入れて「完了」。
pub fn test_add(reading: &str, surface: &str, kind: usize) {
    if !is_visible() {
        toggle();
    }
    set_adding(true);
    let fields = DICT.with(|d| {
        let mut g = d.borrow_mut();
        let st = g.as_mut()?;
        st.kind = kind.min(KINDS.len() - 1);
        Some((st.reading, st.surface))
    });
    if let Some((r, s)) = fields {
        ui::set_text(r, reading);
        ui::set_text(s, surface);
    }
    add_entry();
}

/// 試験用: フィルターに入れる (表が絞られる)。
pub fn test_filter(q: &str) {
    if !is_visible() {
        toggle();
    }
    if let Some(e) = DICT.with(|d| d.borrow().as_ref().map(|s| s.filter)) {
        ui::set_text(e, q);
    }
    invalidate();
}

/// 品詞の一覧のメニュー。
fn kind_menu() {
    let Some((hwnd, r, cur)) = DICT.with(|d| d.borrow().as_ref().map(|s| (s.hwnd, s.kind_rect, s.kind))) else { return };
    let pick = unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        for (i, (lab, _, _)) in KINDS.iter().enumerate() {
            let flags = MF_STRING | if i == cur { MF_CHECKED } else { MF_UNCHECKED };
            let _ = AppendMenuW(m, flags, i + 1, &HSTRING::from(*lab));
        }
        let d = ui::dpi_of(hwnd);
        let mut pt = POINT { x: (r.left * d) as i32, y: (r.bottom * d) as i32 };
        let _ = ClientToScreen(hwnd, &mut pt);
        let got = TrackPopupMenu(m, TPM_RETURNCMD | TPM_LEFTALIGN | TPM_TOPALIGN | TPM_NONOTIFY, pt.x, pt.y, 0, hwnd, None);
        let _ = DestroyMenu(m);
        got.0
    };
    if pick > 0 {
        DICT.with(|d| {
            if let Some(st) = d.borrow_mut().as_mut() {
                st.kind = pick as usize - 1;
            }
        });
        invalidate();
    }
}

fn press(h: Hit) {
    match h {
        Hit::Plus => set_adding(true),
        Hit::Done => add_entry(),
        Hit::Kind => kind_menu(),
        Hit::Edit(i) => edit_entry(i),
        Hit::Delete(i) => delete_entry(i),
        Hit::Up(i) => rank_entry(i, 1),
        Hit::Down(i) => rank_entry(i, -1),
        Hit::Ranks => crate::rankui::toggle(),
        Hit::Pack => pack_menu(),
        Hit::Import => import_file(),
        Hit::Export => export_menu(),
        Hit::Row(_) => {}
        Hit::Open => unsafe {
            let path = crate::shared::user_dict_path();
            if !path.exists() {
                crate::shared::save_user_words(&[]);
            }
            let p = HSTRING::from(path.as_os_str());
            ShellExecuteW(None, w!("open"), &p, None, None, SW_SHOWNORMAL);
        },
    }
}

fn ctrl_down() -> bool {
    unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x11) < 0 }
}

/// 試験用: Microsoft IMEの一覧を「試しの辞書」パックとして読み込み、一番上の行を消してからCtrl+Zで戻す。
pub fn test_manage() {
    if !is_visible() {
        toggle();
    }
    let file = crate::shared::user_dir().join("試しの辞書.txt");
    let sample = [UserWord { reading: "ついなきょう".into(), surface: "追儺経".into(), kind: "名詞".into(), ..Default::default() }];
    let _ = std::fs::write(&file, crate::dictpack::export(&sample, crate::dictpack::Format::MsIme));
    import_path(&file);
    let top = DICT.with(|d| d.borrow().as_ref().and_then(|s| visible_rows(s).first().copied()));
    if let Some(i) = top {
        delete_entry(i);
        undo();
    }
}

/// 字の欄: Enterで登録 (フィルターでは何もしない)、Tabで隣の欄へ。
unsafe extern "system" fn field_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    match msg {
        // Ctrl+Z: フィルターの欄と、欄を出していない時は辞書の変更を戻す。単語・読みの欄では字の取り消し
        WM_KEYDOWN if wp.0 == b'Z' as usize && ctrl_down() => {
            let dict_undo = DICT.with(|d| d.borrow().as_ref().map(|s| (hwnd == s.filter || !s.adding) && !s.undo.is_empty())).unwrap_or(false);
            if dict_undo {
                undo();
                return LRESULT(0);
            }
        }
        // Ctrl+Zの字 (0x1a) は鳴らさない
        WM_CHAR if wp.0 == 0x1a => return LRESULT(0),
        WM_KEYDOWN if wp.0 as u16 == VK_RETURN.0 => {
            let is_filter = DICT.with(|d| d.borrow().as_ref().map(|s| s.filter == hwnd)).unwrap_or(false);
            if !is_filter {
                add_entry();
            }
            return LRESULT(0);
        }
        WM_KEYDOWN if wp.0 as u16 == VK_TAB.0 => {
            let other = DICT.with(|d| {
                d.borrow().as_ref().map(|s| {
                    if !s.adding {
                        s.filter
                    } else if hwnd == s.surface {
                        s.reading
                    } else if hwnd == s.reading {
                        s.filter
                    } else {
                        s.surface
                    }
                })
            });
            if let Some(o) = other {
                let _ = SetFocus(o);
                SendMessageW(o, 0x00B1, WPARAM(0), LPARAM(-1));
            }
            return LRESULT(0);
        }
        // EnterとTabの字は捨てる (鳴らさない)
        WM_CHAR if wp.0 == 13 || wp.0 == 9 => return LRESULT(0),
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
        WM_GETMINMAXINFO => {
            let mm = &mut *(lp.0 as *mut MINMAXINFO);
            let d = ui::dpi_of(hwnd);
            mm.ptMinTrackSize = POINT { x: (480.0 * d) as i32, y: (380.0 * d) as i32 };
            LRESULT(0)
        }
        WM_ACTIVATE => {
            // ほかで書き換えたかもしれないので読み直す
            if (wp.0 & 0xffff) != 0 {
                reload();
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_CTLCOLOREDIT => {
            let brush = DICT.with(|d| d.borrow().as_ref().map(|s| s.brush)).unwrap_or_default();
            ui::edit_colors(wp, 0xffffff, brush)
        }
        WM_COMMAND => {
            if ((wp.0 >> 16) & 0xffff) as u32 == EN_CHANGE && (wp.0 & 0xffff) == ID_FILTER {
                DICT.with(|d| {
                    if let Some(s) = d.borrow_mut().as_mut() {
                        s.scroll = 0.0;
                    }
                });
                invalidate();
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp.0 >> 16) & 0xffff) as i16 as f32;
            DICT.with(|d| {
                if let Some(s) = d.borrow_mut().as_mut() {
                    let (_, vh) = s.surf.as_ref().map(|x| x.size()).unwrap_or((W, H));
                    let view = vh - 44.0 - (TOP + 106.0 + shift(s.adding) + HEAD_H + 1.0);
                    s.scroll = (s.scroll - delta / 120.0 * ROW * 3.0).clamp(0.0, (s.content_h - view).max(0.0));
                }
            });
            invalidate();
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            ui::track_leave(hwnd);
            let (x, y) = ui::mouse_dip(hwnd, lp);
            let changed = DICT.with(|d| {
                let mut g = d.borrow_mut();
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
            if DICT.with(|d| d.borrow_mut().as_mut().and_then(|s| s.hover.take())).is_some() {
                invalidate();
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = ui::mouse_dip(hwnd, lp);
            if let Some(h) = DICT.with(|d| d.borrow().as_ref().and_then(|s| s.hits.at(x, y))) {
                press(h);
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let (x, y) = ui::mouse_dip(hwnd, lp);
            match DICT.with(|d| d.borrow().as_ref().and_then(|s| s.hits.at(x, y))) {
                Some(Hit::Row(i) | Hit::Edit(i) | Hit::Delete(i) | Hit::Up(i) | Hit::Down(i)) => row_menu(i, x, y),
                _ => {}
            }
            LRESULT(0)
        }
        WM_KEYDOWN if wp.0 == b'Z' as usize && ctrl_down() => {
            undo();
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let r = &*(lp.0 as *const RECT);
            let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            DICT.with(|d| {
                if let Some(s) = d.borrow_mut().as_mut() {
                    let old = s.font;
                    s.font = ui::edit_font(hwnd, 12.5);
                    for e in [s.reading, s.surface, s.filter] {
                        ui::set_font(e, s.font);
                    }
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
            DICT.with(|d| {
                if let Some(mut s) = d.borrow_mut().take() {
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
