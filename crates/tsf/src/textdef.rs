//! テキスト加工の定義 (Mac版と同じ役目): 「テキスト加工」のパネルに出る連番・行頭記号・囲みのボタンを編集する。
//!
//! 見出しごとに表があり、行の鉛筆で直し、▲▼で並べ替え、ごみ箱で消す。変更はその場でファイル (textproc::save) に書く。
//! 標準の3つの見出しのほかに、ファイルに書いた見出し (Markdownなど) も同じように扱う。

use std::cell::RefCell;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_ALIASED;
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;
use windows::Win32::Graphics::Gdi::{CreateSolidBrush, DeleteObject, InvalidateRect, HBRUSH, HFONT};
use windows::Win32::UI::Input::KeyboardAndMouse::{SetFocus, VK_ESCAPE, VK_RETURN, VK_TAB};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::dictui::{field, icon_format};
use crate::ui::{self, rect, rgba, Hits, Pen, Surface};
use crate::textproc::{self, Groups, Item, Kind};

const CLASS: PCWSTR = w!("TzkTextDefWindow");
const W: f32 = 600.0;
const H: f32 = 540.0;
const ROW: f32 = 25.0;
const HEAD_H: f32 = 24.0;
const TAB_Y: f32 = 62.0;
const LIST_TOP: f32 = 94.0;
/// 下の、直す欄とボタンの高さ
const FORM_H: f32 = 196.0;
const EN_CHANGE: u32 = 0x0300;
const BG: u32 = 0xececec;
const INK: u32 = 0x242424;
const SUB: u32 = 0x6e6e6e;
const ID_NAME: usize = 41;
const ID_BODY: usize = 42;
const ID_RIGHT: usize = 43;
/// 列の左端 (表の左からの距離): 名前・中身・例
const COL: [f32; 3] = [130.0, 290.0, 420.0];
/// いつも出す見出し
const HEADS: [&str; 3] = ["連番", "行頭記号", "囲み"];
/// 例に使う文
const SAMPLE: &str = "一行目\n二行目";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hit {
    Tab(usize),
    Edit(usize),
    Up(usize),
    Down(usize),
    Delete(usize),
    Digits,
    Done,
    Cancel,
    Open,
    Reset,
}

struct Fonts {
    head: IDWriteTextFormat,
    note: IDWriteTextFormat,
    label: IDWriteTextFormat,
    small: IDWriteTextFormat,
    icon: IDWriteTextFormat,
}

struct Win {
    hwnd: HWND,
    name: HWND,
    body: HWND,
    right: HWND,
    surf: Option<Surface>,
    fonts: Option<Fonts>,
    font: HFONT,
    brush: HBRUSH,
    groups: Groups,
    /// 出している見出し (tabsの番号)
    tab: usize,
    /// 直している行
    editing: Option<usize>,
    /// 連番をゼロで埋める桁数 (0 = なし)
    digits: usize,
    scroll: f32,
    status: String,
    hover: Option<Hit>,
    hits: Hits<Hit>,
}

thread_local! {
    static WIN: RefCell<Option<Win>> = const { RefCell::new(None) };
}

/// 欄に入れる種類
#[derive(Clone, Copy, PartialEq, Debug)]
enum Form {
    Number,
    Bullet,
    Wrap,
    /// 名前だけ (チェック)
    Name,
}

fn tabs(g: &Groups) -> Vec<String> {
    let mut v: Vec<String> = HEADS.iter().map(|s| s.to_string()).collect();
    v.extend(g.iter().map(|(h, _)| h.clone()).filter(|h| !HEADS.contains(&h.as_str())));
    v
}

impl Win {
    fn head(&self) -> String {
        tabs(&self.groups).get(self.tab).cloned().unwrap_or_else(|| HEADS[0].into())
    }

    fn items(&self) -> &[Item] {
        let h = self.head();
        self.groups.iter().find(|(x, _)| *x == h).map(|(_, v)| v.as_slice()).unwrap_or(&[])
    }

    /// 直している行の種類。新しく足す時は、見出しで決まる。
    fn form(&self) -> Form {
        match self.editing.and_then(|i| self.items().get(i)).map(|it| &it.kind) {
            Some(Kind::Number(_)) => Form::Number,
            Some(Kind::Bullet(_)) => Form::Bullet,
            Some(Kind::Wrap(..)) => Form::Wrap,
            Some(Kind::Check) => Form::Name,
            None => match self.tab {
                0 => Form::Number,
                1 => Form::Bullet,
                _ => Form::Wrap,
            },
        }
    }

    /// 欄の中身を定義にする。足りない時は、その知らせ。
    fn item(&self) -> Result<Item, &'static str> {
        let one = |h: HWND| ui::get_text(h).replace(['\t', '\r', '\n'], " ");
        make_item(self.form(), &one(self.name), &one(self.body), &one(self.right), self.digits)
    }
}

fn make_item(form: Form, name: &str, body: &str, right: &str, digits: usize) -> Result<Item, &'static str> {
    if name.trim().is_empty() && !matches!(form, Form::Bullet) || name.is_empty() {
        return Err("名前を入力してください。");
    }
    let kind = match form {
        Form::Number if !textproc::has_number(body) => return Err("パターンには {n}、{circled}、{alpha}、{Alpha} のいずれかを含めてください。"),
        Form::Number => Kind::Number(if digits > 1 { body.replace("{n}", &format!("{{n{digits}}}")) } else { body.into() }),
        Form::Bullet if body.is_empty() => return Err("行頭に付ける文字を入力してください。"),
        Form::Bullet => Kind::Bullet(body.into()),
        Form::Wrap if body.is_empty() || right.is_empty() => return Err("左側と右側の両方を入力してください。"),
        Form::Wrap => Kind::Wrap(body.into(), right.into()),
        Form::Name => Kind::Check,
    };
    Ok(Item { label: name.into(), kind })
}

/// 連番のパターンを、{n}だけの形とゼロ埋めの桁数に分ける。桁数がまちまちなら分けない。
fn split_digits(p: &str) -> (String, usize) {
    let found: Vec<usize> = (2..=9).filter(|d| p.contains(&format!("{{n{d}}}"))).collect();
    match found[..] {
        [d] if !p.contains("{n}") => (p.replace(&format!("{{n{d}}}"), "{n}"), d),
        _ => (p.into(), 0),
    }
}

/// 表と例に出す字。改行と空白が見えるようにする。
fn shown(kind: &Kind) -> String {
    let s = match kind {
        Kind::Number(p) | Kind::Bullet(p) => p.clone(),
        Kind::Wrap(a, z) => format!("{a}…{z}"),
        Kind::Check => "- [ ] ".into(),
    };
    s.replace(' ', "␣").replace('\u{3000}', "□")
}

fn open() -> bool {
    ui::register(CLASS, Some(proc_), true);
    let Some(hwnd) = ui::create_frame(CLASS, "テキスト加工の定義", W, H, WINDOW_EX_STYLE(0)) else { return false };
    let Some(surf) = Surface::new(hwnd) else { return false };
    let mk = |id| ui::create_edit(hwnd, id, false);
    let (name, body, right) = (mk(ID_NAME), mk(ID_BODY), mk(ID_RIGHT));
    let font = ui::edit_font(hwnd, 12.5);
    for e in [name, body, right] {
        ui::set_font(e, font);
        unsafe {
            let _ = SetWindowSubclass(e, Some(field_proc), 1, 0);
        }
    }
    let brush = unsafe { CreateSolidBrush(ui::colorref(0xffffff)) };
    WIN.with(|x| {
        *x.borrow_mut() = Some(Win {
            hwnd,
            name,
            body,
            right,
            surf: Some(surf),
            fonts: None,
            font,
            brush,
            groups: textproc::load(),
            tab: 0,
            editing: None,
            digits: 0,
            scroll: 0.0,
            status: String::new(),
            hover: None,
            hits: Hits::default(),
        })
    });
    layout();
    true
}

/// 欄の矩形: (名前, 中身, 右側)
fn field_rects(vw: f32, vh: f32) -> [D2D_RECT_F; 3] {
    let y = vh - FORM_H + 28.0;
    let mid = (vw - 24.0 + 110.0) / 2.0;
    [rect(110.0, y, vw - 24.0, y + 20.0), rect(110.0, y + 27.0, mid - 30.0, y + 47.0), rect(mid + 30.0, y + 27.0, vw - 24.0, y + 47.0)]
}

/// 種類で決まる中身の欄の矩形 (囲みでなければ右まで広げる)。
fn body_rect(form: Form, r: &[D2D_RECT_F; 3]) -> D2D_RECT_F {
    if form == Form::Wrap {
        r[1]
    } else {
        rect(r[1].left, r[1].top, r[2].right, r[1].bottom)
    }
}

fn layout() {
    WIN.with(|x| {
        if let Some(s) = x.borrow().as_ref() {
            let (vw, vh) = s.surf.as_ref().map(|x| x.size()).unwrap_or((W, H));
            let form = s.form();
            let r = field_rects(vw, vh);
            for (e, r, on) in [(s.name, r[0], true), (s.body, body_rect(form, &r), form != Form::Name), (s.right, r[2], form == Form::Wrap)] {
                ui::place_child(e, rect(r.left + 5.0, r.top + 2.0, r.right - 5.0, r.bottom - 2.0));
                unsafe {
                    let _ = ShowWindow(e, if on { SW_SHOWNOACTIVATE } else { SW_HIDE });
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
            surf.draw("TzkTextDefWindow", |pen, vw, vh| paint(s, f, pen, vw, vh, &mut hits));
        }
        st.surf = Some(surf);
        st.hits = hits;
    });
}

fn paint(st: &Win, f: &Fonts, pen: &Pen, vw: f32, vh: f32, hits: &mut Hits<Hit>) {
    pen.fill(rect(0.0, 0.0, vw, vh), 0.0, rgba(BG, 1.0));
    pen.text_center("テキスト加工の定義", &f.head, rect(0.0, 8.0, vw, 32.0), rgba(INK, 1.0));
    pen.text_center("「テキスト加工」のパネルに出るボタンを編集できます。変更はその場で保存されます。注釈は名前の（ ）の中に書きます。", &f.note, rect(0.0, 38.0, vw, 52.0), rgba(0x4d4d4d, 1.0));
    // 見出し
    let mut x = 24.0;
    for (i, t) in tabs(&st.groups).iter().enumerate() {
        let r = rect(x, TAB_Y, x + pen.measure(t, &f.label, 200.0).0 + 24.0, TAB_Y + 22.0);
        if r.right > vw - 24.0 {
            break;
        }
        if i == st.tab {
            pen.fill(r, 5.0, rgba(0x2f7ff6, 1.0));
            pen.text_center(t, &f.label, r, rgba(0xffffff, 1.0));
        } else {
            ui::mac_button(pen, &f.label, t, r, st.hover == Some(Hit::Tab(i)), true);
        }
        hits.add(r, Hit::Tab(i));
        x = r.right + 6.0;
    }
    // 表
    let t = rect(24.0, LIST_TOP, vw - 24.0, vh - FORM_H);
    pen.fill(t, 0.0, rgba(0xffffff, 1.0));
    pen.fill(rect(t.left, t.top + HEAD_H, t.right, t.top + HEAD_H + 1.0), 0.0, rgba(0xdcdcdc, 1.0));
    for (i, name) in ["名前", "中身", "例"].iter().enumerate() {
        let x = t.left + COL[i];
        pen.fill(rect(x - 10.0, t.top + 5.0, x - 9.0, t.top + HEAD_H - 5.0), 0.0, rgba(0xdcdcdc, 1.0));
        pen.text(name, &f.small, x, t.top + 5.0, 100.0, rgba(0x4d4d4d, 1.0));
    }
    let top = t.top + HEAD_H + 1.0;
    unsafe {
        pen.rt.PushAxisAlignedClip(&rect(t.left, top, t.right, t.bottom), D2D1_ANTIALIAS_MODE_ALIASED);
    }
    let items = st.items();
    for (i, it) in items.iter().enumerate() {
        let y = top - st.scroll + ROW * i as f32;
        if y + ROW < top || y > t.bottom {
            continue;
        }
        let bg = if st.editing == Some(i) { 0xd4e3fb } else if i % 2 == 1 { 0xf4f4f4 } else { 0xffffff };
        pen.fill(rect(t.left, y, t.right, y + ROW), 0.0, rgba(bg, 1.0));
        let mid = y + ROW / 2.0;
        for (h, glyph, font, l, w, on) in [
            (Hit::Edit(i), "\u{E70F}", &f.icon, 8.0, 26.0, true),
            (Hit::Delete(i), "\u{E74D}", &f.icon, 38.0, 26.0, true),
            (Hit::Up(i), "▲", &f.note, 70.0, 20.0, i > 0),
            (Hit::Down(i), "▼", &f.note, 93.0, 20.0, i + 1 < items.len()),
        ] {
            let b = rect(t.left + l, mid - 9.0, t.left + l + w, mid + 9.0);
            ui::mac_button(pen, font, glyph, b, st.hover == Some(h), on);
            hits.add(b, h);
        }
        let ex = textproc::apply(&it.kind, "文", 1, 1);
        for (c, s, ink) in [(0, it.label.clone(), INK), (1, shown(&it.kind), SUB), (2, ex, INK)] {
            let l = t.left + COL[c];
            let right = if c == 2 { t.right - 12.0 } else { t.left + COL[c + 1] - 10.0 };
            pen.text_clip(&s, &f.label, l, mid - 8.5, (right - l).max(20.0), rgba(ink, 1.0));
        }
    }
    if items.is_empty() {
        pen.text_center("この見出しのボタンはありません。下の欄から追加します", &f.small, rect(t.left, top + 30.0, t.right, top + 50.0), rgba(SUB, 1.0));
    }
    unsafe {
        pen.rt.PopAxisAlignedClip();
    }
    pen.scrollbar(t.right - 7.0, top, t.bottom - top, st.scroll, items.len() as f32 * ROW);
    // 下の欄
    let form = st.form();
    let r = field_rects(vw, vh);
    pen.text(if st.editing.is_some() { "定義を直す" } else { "新しい定義" }, &f.small, 24.0, r[0].top - 21.0, 200.0, rgba(0x4d4d4d, 1.0));
    let label = |s: &str, r: &D2D_RECT_F| {
        let (lw, lh) = pen.measure(s, &f.label, 200.0);
        pen.text(s, &f.label, r.left - 7.0 - lw, (r.top + r.bottom - lh) / 2.0, 200.0, rgba(INK, 1.0));
    };
    label("名前", &r[0]);
    field(pen, r[0]);
    let hint = match form {
        Form::Number => "{n} が数字、{circled} が丸数字（①②③…）、{alpha} が英字（a b c…）、{Alpha} が英字（A B C…）に置き換わります。",
        Form::Bullet => "そのまま行頭に付きます。後ろにスペースが要る場合は含めてください。",
        Form::Wrap => "選んだ文の前と後ろに付きます。",
        Form::Name => "Markdownのチェックは、名前だけを変えられます。",
    };
    if form != Form::Name {
        let b = body_rect(form, &r);
        label(match form { Form::Number => "パターン", Form::Bullet => "行頭の文字", _ => "左側" }, &b);
        field(pen, b);
    }
    if form == Form::Wrap {
        label("右側", &r[2]);
        field(pen, r[2]);
    }
    pen.text(hint, &f.note, r[0].left, r[1].bottom + 5.0, vw - r[0].left - 20.0, rgba(SUB, 1.0));
    let y = r[1].bottom + 24.0;
    let mut px = r[0].left;
    if form == Form::Number {
        let d = rect(px + 78.0, y, px + 78.0 + 92.0, y + 20.0);
        label("ゼロ埋め桁数", &d);
        ui::mac_button(pen, &f.label, &if st.digits == 0 { "0（なし）".to_string() } else { st.digits.to_string() }, d, st.hover == Some(Hit::Digits), true);
        hits.add(d, Hit::Digits);
        px = d.right + 14.0;
    }
    if let Ok(it) = st.item() {
        let s = format!("プレビュー：{}", textproc::apply(&it.kind, SAMPLE, 1, 1).replace('\n', "／"));
        pen.text_clip(&s, &f.label, px, y + 1.5, vw - px - 24.0, rgba(INK, 1.0));
    }
    // 下のボタン
    let by = vh - 60.0;
    let btn = |s: &str, l: f32, h: Hit, hits: &mut Hits<Hit>| {
        let b = rect(l, by, l + pen.measure(s, &f.label, 300.0).0 + 20.0, by + 20.0);
        ui::mac_button(pen, &f.label, s, b, st.hover == Some(h), true);
        hits.add(b, h);
        b.right + 8.0
    };
    let mut l = btn(if st.editing.is_some() { "✓  完了" } else { "＋  追加" }, r[0].left, Hit::Done, hits);
    if st.editing.is_some() {
        l = btn("やめる", l, Hit::Cancel, hits);
    }
    let w = pen.measure("標準の定義に戻す", &f.label, 300.0).0 + 20.0;
    let w2 = pen.measure("テキストで開く", &f.label, 300.0).0 + 20.0;
    let l2 = (vw - 24.0 - w - 8.0 - w2).max(l);
    btn("テキストで開く", l2, Hit::Open, hits);
    btn("標準の定義に戻す", l2 + w2 + 8.0, Hit::Reset, hits);
    if !st.status.is_empty() {
        pen.text_clip(&st.status, &f.small, 26.0, vh - 28.0, vw - 52.0, rgba(INK, 0.85));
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

/// 欄を空にして、新しい定義を足す形に戻す。
fn clear_form() {
    let got = WIN.with(|x| {
        let mut g = x.borrow_mut();
        let s = g.as_mut()?;
        s.editing = None;
        s.digits = 0;
        Some([s.name, s.body, s.right])
    });
    // 欄の字を変えるとEN_CHANGEがすぐ届くので、借りるのを終えてから変える
    for e in got.into_iter().flatten() {
        ui::set_text(e, "");
    }
    layout();
}

/// 出している見出しの定義を変えて保存する。
fn change(f: impl FnOnce(&mut Vec<Item>), msg: String) {
    let Some(groups) = WIN.with(|x| {
        let mut g = x.borrow_mut();
        let s = g.as_mut()?;
        let head = s.head();
        if !s.groups.iter().any(|(h, _)| *h == head) {
            // 標準の見出しは、標準の順に入れる
            let at = HEADS.iter().position(|h| *h == head).unwrap_or(s.groups.len()).min(s.groups.len());
            s.groups.insert(at, (head.clone(), Vec::new()));
        }
        f(&mut s.groups.iter_mut().find(|(h, _)| *h == head)?.1);
        s.hover = None;
        Some(s.groups.clone())
    }) else { return };
    store(&groups, msg);
}

fn store(groups: &Groups, msg: String) {
    match textproc::save(groups) {
        Ok(_) => set_status(msg),
        Err(e) => set_status(format!("保存できませんでした（{e}）")),
    }
    crate::diag(&format!("TEXTDEF saved n={}", groups.iter().map(|g| g.1.len()).sum::<usize>()));
}

fn done() {
    let Some((item, editing)) = WIN.with(|x| x.borrow().as_ref().map(|s| (s.item(), s.editing))) else { return };
    let item = match item {
        Ok(i) => i,
        Err(e) => return set_status(e),
    };
    let msg = format!("「{}」を{}", item.label, if editing.is_some() { "直しました" } else { "追加しました" });
    clear_form();
    change(
        |v| match editing.filter(|&i| i < v.len()) {
            Some(i) => v[i] = item,
            None => v.push(item),
        },
        msg,
    );
}

fn edit(i: usize) {
    let Some((e, it)) = WIN.with(|x| {
        let mut g = x.borrow_mut();
        let s = g.as_mut()?;
        let it = s.items().get(i)?.clone();
        s.editing = Some(i);
        s.digits = 0;
        Some(([s.name, s.body, s.right], it))
    }) else { return };
    let (a, b) = match &it.kind {
        Kind::Number(p) => {
            let (p, d) = split_digits(p);
            WIN.with(|x| {
                if let Some(s) = x.borrow_mut().as_mut() {
                    s.digits = d;
                }
            });
            (p, String::new())
        }
        Kind::Bullet(p) => (p.clone(), String::new()),
        Kind::Wrap(a, z) => (a.clone(), z.clone()),
        Kind::Check => Default::default(),
    };
    for (h, s) in e.into_iter().zip([it.label.as_str(), &a, &b]) {
        ui::set_text(h, s);
    }
    layout();
    set_status("");
    if !ui::test_mode() {
        unsafe {
            let _ = SetFocus(e[0]);
        }
    }
}

fn digits_menu() {
    let Some((hwnd, cur, r)) = WIN.with(|x| x.borrow().as_ref().and_then(|s| Some((s.hwnd, s.digits, s.hits.rect_of(Hit::Digits)?)))) else { return };
    // 1桁はゼロが付かないので出さない
    let choices = [0usize, 2, 3, 4, 5];
    let pick = unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        for (i, d) in choices.iter().enumerate() {
            let lab = if *d == 0 { "0（なし）".to_string() } else { d.to_string() };
            let _ = AppendMenuW(m, MF_STRING | if *d == cur { MF_CHECKED } else { MF_UNCHECKED }, i + 1, &HSTRING::from(lab));
        }
        crate::dictui::popup(m, hwnd, r)
    };
    if let Some(&d) = pick.checked_sub(1).and_then(|i| choices.get(i)) {
        WIN.with(|x| {
            if let Some(s) = x.borrow_mut().as_mut() {
                s.digits = d;
            }
        });
        invalidate();
    }
}

fn press(h: Hit) {
    match h {
        Hit::Tab(i) => {
            WIN.with(|x| {
                if let Some(s) = x.borrow_mut().as_mut() {
                    s.tab = i;
                    s.scroll = 0.0;
                    s.hover = None;
                }
            });
            clear_form();
            set_status("");
        }
        Hit::Edit(i) => edit(i),
        Hit::Up(i) | Hit::Down(i) => {
            let j = if matches!(h, Hit::Up(_)) { i.wrapping_sub(1) } else { i + 1 };
            if WIN.with(|x| x.borrow().as_ref().map(|s| j < s.items().len())).unwrap_or(false) {
                clear_form();
                change(|v| v.swap(i, j), String::new());
            }
        }
        Hit::Delete(i) => {
            let Some(name) = WIN.with(|x| x.borrow().as_ref().and_then(|s| s.items().get(i).map(|it| it.label.clone()))) else { return };
            clear_form();
            change(
                |v| {
                    v.remove(i);
                },
                format!("「{name}」を消しました"),
            );
        }
        Hit::Digits => digits_menu(),
        Hit::Done => done(),
        Hit::Cancel => {
            clear_form();
            set_status("");
        }
        Hit::Open => textproc::open_definitions(),
        Hit::Reset => {
            if crate::updatedlg::ask3("標準の定義に戻す", "定義をすべて標準の内容に戻しますか？（追加・変更した定義は消えます）", "戻す", "戻さない") != Some(true) {
                return;
            }
            let g = textproc::defaults();
            WIN.with(|x| {
                if let Some(s) = x.borrow_mut().as_mut() {
                    s.groups = g.clone();
                    s.tab = 0;
                    s.scroll = 0.0;
                }
            });
            clear_form();
            store(&g, "標準の定義に戻しました".into());
        }
    }
}

pub fn toggle() {
    match WIN.with(|x| x.borrow().as_ref().map(|s| s.hwnd)) {
        Some(h) if unsafe { IsWindowVisible(h).as_bool() && GetForegroundWindow() == h } => return destroy(),
        Some(_) => {}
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

/// 試験用: 見出しtabに、名前と中身 (囲みは「左…右」) を入れて「追加」を押す。
pub fn test_add(tab: usize, name: &str, body: &str, digits: usize) {
    if WIN.with(|x| x.borrow().is_none()) {
        toggle();
    }
    press(Hit::Tab(tab));
    let (a, b) = body.split_once('…').unwrap_or((body, ""));
    let got = WIN.with(|x| {
        let mut g = x.borrow_mut();
        let s = g.as_mut()?;
        s.digits = digits;
        Some([s.name, s.body, s.right])
    });
    if let Some(e) = got {
        for (h, s) in e.into_iter().zip([name, a, b]) {
            ui::set_text(h, s);
        }
    }
    press(Hit::Done);
}

unsafe extern "system" fn field_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    match msg {
        WM_KEYDOWN if wp.0 as u16 == VK_RETURN.0 => {
            done();
            return LRESULT(0);
        }
        WM_KEYDOWN if wp.0 as u16 == VK_ESCAPE.0 => {
            press(Hit::Cancel);
            return LRESULT(0);
        }
        WM_KEYDOWN if wp.0 as u16 == VK_TAB.0 => {
            let next = WIN.with(|x| {
                x.borrow().as_ref().map(|s| match s.form() {
                    Form::Name => s.name,
                    Form::Wrap if hwnd == s.body => s.right,
                    _ if hwnd == s.name => s.body,
                    _ => s.name,
                })
            });
            if let Some(o) = next {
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
            // 「テキストで開く」で直したかもしれないので読み直す (直している途中は、行の番号がずれるのでしない)
            if (wp.0 & 0xffff) != 0 && WIN.with(|x| x.try_borrow().ok().and_then(|g| g.as_ref().map(|s| s.editing.is_none()))) == Some(true) {
                let g = textproc::load();
                WIN.with(|x| {
                    if let Some(s) = x.borrow_mut().as_mut() {
                        s.tab = s.tab.min(tabs(&g).len() - 1);
                        s.groups = g;
                    }
                });
                invalidate();
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_COMMAND => {
            // 打つたびにプレビューを変える
            if ((wp.0 >> 16) & 0xffff) as u32 == EN_CHANGE {
                invalidate();
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp.0 >> 16) & 0xffff) as i16 as f32;
            WIN.with(|x| {
                if let Some(s) = x.borrow_mut().as_mut() {
                    let (_, vh) = s.surf.as_ref().map(|x| x.size()).unwrap_or((W, H));
                    let view = vh - FORM_H - (LIST_TOP + HEAD_H + 1.0);
                    s.scroll = (s.scroll - delta / 120.0 * ROW * 3.0).clamp(0.0, (s.items().len() as f32 * ROW - view).max(0.0));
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
            mm.ptMinTrackSize = POINT { x: (540.0 * d) as i32, y: (420.0 * d) as i32 };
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
                    for e in [s.name, s.body, s.right] {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_from_fields() {
        let it = make_item(Form::Number, "01.", "{n}. ", "", 3).unwrap();
        assert_eq!(it.kind, Kind::Number("{n3}. ".into()));
        assert_eq!(split_digits("{n3}. "), ("{n}. ".to_string(), 3));
        assert_eq!(split_digits("{n} {n2}"), ("{n} {n2}".to_string(), 0));
        assert!(make_item(Form::Number, "x", "第回", "", 0).is_err());
        assert!(make_item(Form::Bullet, "", "・", "", 0).is_err());
        assert!(make_item(Form::Wrap, "「」", "「", "", 0).is_err());
        assert_eq!(make_item(Form::Bullet, "　", "　", "", 0).unwrap().kind, Kind::Bullet("　".into()));
    }
}
