//! テキスト加工 (Mac版と同じ形): 選んだ文に連番・行頭記号・囲み・Markdownを付けるパネル。フォーカスを取らない浮きウィンドウ。
//!
//! Ctrl+Shift+Jか巻物の「TEX...」で開く (設定の「選択テキスト加工を使う」がオンの時)。
//! ボタンを押すと、文書で選んでいる文を書き換える。Ctrl+Shift+Uで直前の加工を元に戻す。
//! ボタンの中身は設定の「テキスト加工の定義を編集」(textdef) で変えられる。%APPDATA%\TuinazookeyWin\テキスト加工.tsvに置く。

use std::cell::RefCell;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::ui::{self, rect, rgba, Drag, Hits, Pen};

const CLASS: PCWSTR = w!("TuinazookeyTextProc");
// Mac版の画面で測った値
const W: f32 = 480.0;
const INK: u32 = 0x242424;
const HEAD_INK: u32 = 0x6e6e6e;
const COL_X: [f32; 5] = [19.0, 111.0, 203.0, 295.0, 387.0];
const BTN_W: f32 = 73.0;
const PITCH: f32 = 30.0;

/// 加工の種類
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// 行ごとの連番 ({n}・{alpha}・{Alpha}・{circled}。{n2}〜{n9}はその桁数までゼロで埋める)
    Number(String),
    /// 行頭に付ける
    Bullet(String),
    /// 全体を囲む (左, 右)
    Wrap(String, String),
    /// 行頭に付ける (Markdownのチェック)
    Check,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub label: String,
    pub kind: Kind,
}

/// 見出しと、その中のボタン
pub type Groups = Vec<(String, Vec<Item>)>;

/// 連番の中身に、数の入る所があるか。
pub fn has_number(p: &str) -> bool {
    ["{n}", "{circled}", "{alpha}", "{Alpha}"].iter().any(|t| p.contains(t)) || (2..=9).any(|d| p.contains(&format!("{{n{d}}}")))
}

/// 標準の定義
pub fn defaults() -> Groups {
    let n = |l: &str, p: &str| Item { label: l.into(), kind: Kind::Number(p.into()) };
    let b = |l: &str, p: &str| Item { label: l.into(), kind: Kind::Bullet(p.into()) };
    let wr = |l: &str, a: &str, z: &str| Item { label: l.into(), kind: Kind::Wrap(a.into(), z.into()) };
    vec![
        (
            "連番".into(),
            vec![
                n("1.", "{n}. "),
                n("1)", "{n}) "),
                n("(1)", "({n}) "),
                n("【1】", "【{n}】"),
                n("第1回", "第{n}回 "),
                n("01.", "{n2}. "),
                n("001.", "{n3}. "),
                n("1:", "{n}: "),
                n("1 -", "{n} - "),
                n("A.", "{Alpha}. "),
                n("a.", "{alpha}. "),
                n("①（文字化けの可能性あり）", "{circled}"),
            ],
        ),
        (
            "行頭記号".into(),
            vec![
                b("・", "・"),
                b("☆", "☆"),
                b("★", "★"),
                b("※", "※"),
                b("◆", "◆"),
                b("→", "→"),
                b("✔", "✔"),
                b("▶", "▶"),
                b("🌟 （半角スペース付き）", "🌟 "),
                b("✅️ （半角スペース付き）", "✅️ "),
                b("　（全角スペース）", "　"),
                b(" （半角スペース）", " "),
            ],
        ),
        (
            "囲み".into(),
            vec![
                wr("「」", "「", "」"),
                wr("『』", "『", "』"),
                wr("()", "(", ")"),
                wr("【】", "【", "】"),
                wr("〈〉", "〈", "〉"),
                wr("《》", "《", "》"),
                wr("〝〟（縦用）", "〝", "〟"),
                wr("〝〞（横用）", "〝", "〞"),
                wr("“”", "“", "”"),
                wr("‘’", "‘", "’"),
                wr("[]", "[", "]"),
                wr("{}", "{", "}"),
                wr("\"\"", "\"", "\""),
            ],
        ),
        (
            "Markdown".into(),
            vec![
                wr("**（太字）", "**", "**"),
                wr("*（斜体）", "*", "*"),
                wr("`（コード）", "`", "`"),
                wr("~~（取消線）", "~~", "~~"),
                Item { label: "[ ] チェック".into(), kind: Kind::Check },
            ],
        ),
    ]
}

fn def_path() -> std::path::PathBuf {
    crate::shared::user_dir().join("テキスト加工.tsv")
}

const FILE_NOTE: &str = "# テキスト加工の定義。1行に「見出しTABボタンの名前TAB種類TAB中身（囲みはTAB右側）」。\n# 種類は連番・行頭・囲み・チェック。連番の中身には{n}、{circled}、{alpha}、{Alpha}のいずれかを含めてください。{n2}や{n3}は、その桁数までゼロで埋めます。\n# 行頭に付ける文字は、そのまま行頭に付きます。後ろにスペースが要る場合は含めてください。\n";

/// 定義のファイルの中身: 見出しTAB名前TAB種類 (連番・行頭・囲み・チェック) TAB中身 [TAB右側]
fn to_file(groups: &Groups, note: &str) -> String {
    let mut s = String::from(note);
    for (head, items) in groups {
        for it in items {
            let (k, body) = match &it.kind {
                Kind::Number(p) => ("連番", p.clone()),
                Kind::Bullet(p) => ("行頭", p.clone()),
                Kind::Wrap(a, z) => ("囲み", format!("{a}\t{z}")),
                Kind::Check => ("チェック", String::new()),
            };
            s.push_str(&format!("{head}\t{}\t{k}\t{body}\n", it.label));
        }
    }
    s
}

/// 定義を保存し、出ているパネルに映す。ファイルの頭に書いてある説明 (#の行) は残す。
pub fn save(groups: &Groups) -> std::io::Result<()> {
    let p = def_path();
    let old = std::fs::read_to_string(&p).unwrap_or_default();
    let note: String = old.lines().filter(|l| l.starts_with('#')).map(|l| format!("{l}\n")).collect();
    let _ = std::fs::create_dir_all(crate::shared::user_dir());
    let tmp = p.with_extension("tmp");
    std::fs::write(&tmp, to_file(groups, if note.is_empty() { FILE_NOTE } else { &note }))?;
    std::fs::rename(&tmp, &p)?;
    if is_visible() {
        PANEL.with(|p| {
            if let Some(st) = p.borrow_mut().as_mut() {
                st.groups = load();
                st.hover = None;
            }
        });
        redraw();
    }
    Ok(())
}

pub fn load() -> Groups {
    std::fs::read_to_string(def_path()).map(|b| parse(&b)).unwrap_or_else(|_| defaults())
}

fn parse(body: &str) -> Groups {
    let mut out: Groups = Vec::new();
    for line in body.lines() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() < 3 {
            continue;
        }
        let body = f.get(3).copied().unwrap_or("");
        let kind = match f[2] {
            "連番" if has_number(body) => Kind::Number(body.into()),
            "行頭" if !body.is_empty() => Kind::Bullet(body.into()),
            "囲み" => Kind::Wrap(body.into(), f.get(4).copied().unwrap_or("").into()),
            "チェック" => Kind::Check,
            _ => continue,
        };
        let item = Item { label: f[1].into(), kind };
        match out.iter_mut().find(|(h, _)| h == f[0]) {
            Some((_, v)) => v.push(item),
            None => out.push((f[0].into(), vec![item])),
        }
    }
    if out.is_empty() {
        defaults()
    } else {
        out
    }
}

/// 定義のファイルを開く (無ければ標準の内容で作る)。
pub fn open_definitions() {
    let p = def_path();
    if !p.exists() {
        let _ = save(&defaults());
    }
    unsafe {
        windows::Win32::UI::Shell::ShellExecuteW(None, w!("open"), &HSTRING::from(p.as_os_str()), None, None, SW_SHOWNORMAL);
    }
}

fn circled(n: i64) -> String {
    match n {
        0 => "⓪".into(),
        1..=20 => char::from_u32(0x2460 + n as u32 - 1).map(String::from).unwrap_or_default(),
        21..=35 => char::from_u32(0x3251 + n as u32 - 21).map(String::from).unwrap_or_default(),
        36..=50 => char::from_u32(0x32b1 + n as u32 - 36).map(String::from).unwrap_or_default(),
        _ => format!("({n})"),
    }
}

fn alpha(n: i64, upper: bool) -> String {
    let mut n = n.max(1);
    let mut s = Vec::new();
    while n > 0 {
        n -= 1;
        s.push((if upper { b'A' } else { b'a' } + (n % 26) as u8) as char);
        n /= 26;
    }
    s.iter().rev().collect()
}

/// 加工した文。start・stepは連番の開始と増分。
pub fn apply(kind: &Kind, text: &str, start: i64, step: i64) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    match kind {
        Kind::Wrap(a, z) => format!("{a}{text}{z}"),
        Kind::Bullet(p) => lines.iter().map(|l| if l.trim().is_empty() { l.to_string() } else { format!("{p}{l}") }).collect::<Vec<_>>().join("\n"),
        Kind::Check => lines.iter().map(|l| if l.trim().is_empty() { l.to_string() } else { format!("- [ ] {l}") }).collect::<Vec<_>>().join("\n"),
        Kind::Number(p) => {
            let mut k = 0;
            lines
                .iter()
                .map(|l| {
                    if l.trim().is_empty() {
                        return l.to_string();
                    }
                    let n = start + step * k;
                    k += 1;
                    let zeros = (2..=9usize).fold(p.clone(), |s, d| s.replace(&format!("{{n{d}}}"), &format!("{n:0d$}")));
                    let pre = zeros
                        .replace("{n}", &n.to_string())
                        .replace("{circled}", &circled(n))
                        .replace("{alpha}", &alpha(n, false))
                        .replace("{Alpha}", &alpha(n, true));
                    format!("{pre}{l}")
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
    }
}

// ------------------------------------------------------------------ パネル

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hit {
    Head,
    Close,
    Start,
    Step,
    Rewrite,
    Continue,
    Lookup,
    CharCode,
    Item(usize, usize),
}

struct Fonts {
    title: IDWriteTextFormat,
    head: IDWriteTextFormat,
    btn: IDWriteTextFormat,
    num: IDWriteTextFormat,
}

struct Panel {
    hwnd: HWND,
    gfx: crate::candwin::Gfx,
    ui_fonts: ui::Fonts,
    fonts: Fonts,
    groups: Vec<(String, Vec<Item>)>,
    start: i64,
    step: i64,
    hover: Option<Hit>,
    hits: Hits<Hit>,
    drag: Drag,
    pos: (i32, i32),
}

thread_local! {
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
}

fn height(groups: &[(String, Vec<Item>)]) -> f32 {
    let mut y = 98.0 + 12.0;
    for (_, items) in groups {
        y += 30.0 + PITCH * items.len().div_ceil(5) as f32 - 5.0;
    }
    y + 12.0
}

fn ensure() -> bool {
    if PANEL.with(|p| p.borrow().is_some()) {
        return true;
    }
    ui::register(CLASS, Some(proc_), false);
    let Some(gfx) = crate::candwin::Gfx::new() else { return false };
    let Some(ui_fonts) = ui::fonts(&gfx.dw) else { return false };
    let (Some(title), Some(head), Some(btn), Some(num)) = (ui::text_format(&gfx.dw, 13.0, true), ui::text_format(&gfx.dw, 10.5, true), ui::text_format(&gfx.dw, 10.5, false), ui::text_format(&gfx.dw, 12.0, false)) else { return false };
    let Some(hwnd) = ui::create_float(CLASS) else { return false };
    PANEL.with(|p| {
        *p.borrow_mut() = Some(Panel {
            hwnd,
            gfx,
            ui_fonts,
            fonts: Fonts { title, head, btn, num },
            groups: load(),
            start: 1,
            step: 1,
            hover: None,
            hits: Hits::default(),
            drag: Drag::default(),
            pos: (0, 0),
        })
    });
    true
}

fn redraw() {
    PANEL.with(|p| {
        let mut g = p.borrow_mut();
        let Some(st) = g.as_mut() else { return };
        let mut hits = Hits::default();
        let h = height(&st.groups);
        let (x, y) = st.pos;
        let s = &*st;
        ui::float_with(s.hwnd, &s.gfx, &s.ui_fonts, x, y, W, h, false, |pen| paint(s, pen, h, &mut hits));
        st.hits = hits;
    });
}

fn field(pen: &Pen, f: &IDWriteTextFormat, v: i64, l: f32) -> windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F {
    let r = rect(l, 15.0, l + 41.0, 37.0);
    pen.fill(r, 0.0, rgba(0xc8c8c8, 1.0));
    pen.fill(rect(r.left + 1.0, r.top + 1.0, r.right - 1.0, r.bottom - 1.0), 0.0, rgba(0xffffff, 1.0));
    pen.text_center(&v.to_string(), f, r, rgba(INK, 1.0));
    r
}

fn paint(st: &Panel, pen: &Pen, h: f32, hits: &mut Hits<Hit>) {
    let f = &st.fonts;
    ui::mac_panel(pen, W, h);
    hits.add(rect(0.0, 0.0, W, 44.0), Hit::Head);
    if let Some((l, _, th)) = pen.layout("テキスト加工", &f.title, 200.0) {
        pen.draw(&l, 14.0, 24.0 - th / 2.0, rgba(INK, 1.0));
    }
    for (label, x) in [("開始", 141.0), ("増分", 221.0)] {
        let (_, th) = pen.measure(label, &f.btn, 100.0);
        pen.text(label, &f.btn, x, 26.0 - th / 2.0, 100.0, rgba(INK, 1.0));
    }
    hits.add(field(pen, &f.num, st.start, 169.0), Hit::Start);
    hits.add(field(pen, &f.num, st.step, 249.0), Hit::Step);
    let close = rect(409.0, 15.0, 461.0, 35.0);
    ui::mac_button(pen, &f.btn, "閉じる", close, st.hover == Some(Hit::Close), true);
    hits.add(close, Hit::Close);
    // AIと 調べる
    let heading = |s: &str, x: f32, y: f32| pen.text(s, &f.head, x, y, 300.0, rgba(HEAD_INK, 1.0));
    heading("AIによるテキスト加工", 15.0, 56.0);
    heading("調べる", 291.0, 56.0);
    for (hit, label, l) in [(Hit::Rewrite, "文章の書き換え", COL_X[0]), (Hit::Continue, "続きを書く", COL_X[1]), (Hit::CharCode, "文字コード", COL_X[2]), (Hit::Lookup, "辞書で調べる", COL_X[3])] {
        let r = rect(l, 78.0, l + BTN_W, 98.0);
        button(pen, &f.btn, label, r, st.hover == Some(hit));
        hits.add(r, hit);
    }
    let mut y = 110.0;
    for (gi, (head, items)) in st.groups.iter().enumerate() {
        heading(head, 15.0, y);
        y += 30.0;
        for (ii, it) in items.iter().enumerate() {
            let (c, row) = (ii % 5, ii / 5);
            let top = y + PITCH * row as f32 - 9.0;
            let r = rect(COL_X[c], top, COL_X[c] + BTN_W, top + 20.0);
            button(pen, &f.btn, &it.label, r, st.hover == Some(Hit::Item(gi, ii)));
            hits.add(r, Hit::Item(gi, ii));
        }
        y += PITCH * items.len().div_ceil(5) as f32 - 5.0;
    }
}

/// 名前が長ければ「…」で切る (Mac版と同じ)。
fn button(pen: &Pen, f: &IDWriteTextFormat, label: &str, r: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F, hot: bool) {
    let room = r.right - r.left - 10.0;
    let mut s = label.to_string();
    if pen.measure(&s, f, 1000.0).0 > room {
        let cs: Vec<char> = label.chars().collect();
        let mut n = cs.len();
        while n > 1 {
            n -= 1;
            s = cs[..n].iter().collect::<String>() + "…";
            if pen.measure(&s, f, 1000.0).0 <= room {
                break;
            }
        }
    }
    ui::mac_button(pen, f, &s, r, hot, true);
}

pub fn is_visible() -> bool {
    PANEL.with(|p| p.borrow().as_ref().map(|s| unsafe { IsWindowVisible(s.hwnd).as_bool() }).unwrap_or(false))
}

/// 開く (出ていれば閉じる)。文字の下に出す。
pub fn toggle() {
    if is_visible() {
        hide();
        return;
    }
    if !ensure() {
        return;
    }
    PANEL.with(|p| {
        let mut g = p.borrow_mut();
        let Some(st) = g.as_mut() else { return };
        st.groups = load();
        let d = ui::dpi_of(st.hwnd);
        let (pw, ph) = ((W * d) as i32, (height(&st.groups) * d) as i32);
        let a = crate::service::caret_anchor();
        let pt = a.map(|r| POINT { x: r.left, y: r.bottom }).unwrap_or_else(ui::cursor);
        let wa = ui::work_area(pt);
        let mut x = pt.x;
        let mut y = pt.y + (24.0 * d) as i32;
        if y + ph > wa.bottom {
            y = (a.map(|r| r.top).unwrap_or(pt.y) - ph - (8.0 * d) as i32).max(wa.top);
        }
        x = x.min(wa.right - pw).max(wa.left);
        st.pos = ui::load_pos("textproc_pos").unwrap_or((x, y));
        ui::show_float(st.hwnd);
    });
    redraw();
    crate::diag("TEXTPROC panel opened");
}

pub fn hide() {
    if is_visible() {
        crate::maki::play_cue(crate::sound::Cue::PanelClose);
    }
    PANEL.with(|p| {
        if let Some(s) = p.borrow().as_ref() {
            ui::hide_float(s.hwnd);
        }
    });
}

pub fn destroy() {
    PANEL.with(|p| {
        if let Some(s) = p.borrow_mut().take() {
            unsafe {
                let _ = DestroyWindow(s.hwnd);
            }
        }
    });
}

/// 開始・増分: 押すと数を選ぶメニュー。
fn pick_number(hwnd: HWND, cur: i64, from: i64) -> Option<i64> {
    unsafe {
        let m = CreatePopupMenu().ok()?;
        for v in from..=30 {
            let flags = MF_STRING | if v == cur { MF_CHECKED } else { MF_UNCHECKED };
            let _ = AppendMenuW(m, flags, (v + 100) as usize, &HSTRING::from(v.to_string()));
        }
        let pt = ui::cursor();
        let got = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY, pt.x, pt.y, 0, hwnd, None);
        let _ = DestroyMenu(m);
        (got.0 > 0).then(|| got.0 as i64 - 100)
    }
}

fn press(h: Hit) {
    match h {
        Hit::Head => {}
        Hit::Close => hide(),
        Hit::Start | Hit::Step => {
            let Some((hwnd, cur)) = PANEL.with(|p| p.borrow().as_ref().map(|s| (s.hwnd, if h == Hit::Start { s.start } else { s.step }))) else { return };
            if let Some(v) = pick_number(hwnd, cur, if h == Hit::Start { 0 } else { 1 }) {
                PANEL.with(|p| {
                    if let Some(s) = p.borrow_mut().as_mut() {
                        if h == Hit::Start {
                            s.start = v;
                        } else {
                            s.step = v;
                        }
                    }
                });
                redraw();
            }
        }
        Hit::Rewrite | Hit::Continue => crate::commands::run(if h == Hit::Rewrite { "言い換え" } else { "続きを書く" }),
        Hit::Lookup => crate::service::maki_action("意味"),
        Hit::CharCode => crate::service::maki_action("文字コード"),
        Hit::Item(g, i) => {
            let got = PANEL.with(|p| p.borrow().as_ref().and_then(|s| s.groups.get(g).and_then(|(_, v)| v.get(i)).map(|it| (it.kind.clone(), s.start, s.step))));
            if let Some((kind, start, step)) = got {
                crate::maki::play_cue(crate::sound::Cue::Click);
                crate::service::transform_selection(Box::new(move |t| apply(&kind, t, start, step)));
            }
        }
    }
}

/// 試験用: 見出しgのi番目のボタンを押す。
pub fn test_press(g: usize, i: usize) {
    if !is_visible() {
        toggle();
    }
    press(Hit::Item(g, i));
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEMOVE => {
            ui::track_leave(hwnd);
            let (x, y) = ui::float_mouse(hwnd, lp);
            let changed = PANEL.with(|p| {
                let mut g = p.borrow_mut();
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
            PANEL.with(|p| {
                if let Some(st) = p.borrow_mut().as_mut() {
                    if st.hits.at(x, y) == Some(Hit::Head) {
                        st.drag.start(hwnd);
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let dragged = PANEL.with(|p| {
                let mut g = p.borrow_mut();
                let st = g.as_mut()?;
                st.drag.end().then_some(st.pos)
            });
            if let Some((x, y)) = dragged {
                ui::save_pos("textproc_pos", x, y);
                return LRESULT(0);
            }
            let (x, y) = ui::float_mouse(hwnd, lp);
            if let Some(h) = PANEL.with(|p| p.borrow().as_ref().and_then(|s| s.hits.at(x, y))) {
                press(h);
            }
            LRESULT(0)
        }
        ui::WM_MOUSELEAVE => {
            if PANEL.with(|p| p.borrow_mut().as_mut().and_then(|s| s.hover.take())).is_some() {
                redraw();
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numbering() {
        assert_eq!(apply(&Kind::Number("{n}. ".into()), "a\nb", 1, 1), "1. a\n2. b");
        assert_eq!(apply(&Kind::Number("{circled}".into()), "a\n\nb", 1, 2), "①a\n\n③b");
        assert_eq!(apply(&Kind::Wrap("「".into(), "」".into()), "x", 1, 1), "「x」");
        assert_eq!(apply(&Kind::Number("{n2}-{n4}. ".into()), "a", 7, 1), "07-0007. a");
    }

    #[test]
    fn definitions_round_trip() {
        assert_eq!(parse(&to_file(&defaults(), FILE_NOTE)), defaults());
        assert!(has_number("第{n3}回") && !has_number("{m}"));
    }
}

