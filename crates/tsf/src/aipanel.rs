//! 言い換え案・続きの文のパネル (Mac版と同じ形)。フォーカスを取らない浮きウィンドウ。
//!
//! 言い換え (Ctrl+Shift+5・「文章の書き換え」): 選んだ文の言い換えを外部APIで5つ出す。
//! 「原文から更に遠い書き換えにする」で段階を上げる。数字キーかダブルクリックで採用 (選んだ文を置き換える)。
//! 続き (「続きを書く」): キャレットの前の文に続く文を3つ出す。数字キーかダブルクリックで取り込み (キャレットに入れる)。
//! Windows版にはPCの中で動く言い換えのモデルが無いので、案はいつも外部APIで作る。

use std::cell::RefCell;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::ui::{self, rect, rgba, Hits, Img, Pen};

const CLASS: PCWSTR = w!("TuinazookeyAiPanel");
// Mac版の画面で測った値
const W: f32 = 562.0;
const INK: u32 = 0x242424;
const SUB: u32 = 0x5f5f5f;
const ROW_H: f32 = 26.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Paraphrase,
    Continue,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hit {
    Api,
    Far,
    Close,
    /// 続き: 締めに向かう / 展開を広げる
    Steer(u32),
    Item(usize),
}

struct Fonts {
    title: IDWriteTextFormat,
    small: IDWriteTextFormat,
    item: IDWriteTextFormat,
    btn: IDWriteTextFormat,
}

struct Panel {
    hwnd: HWND,
    gfx: crate::candwin::Gfx,
    ui_fonts: ui::Fonts,
    fonts: Fonts,
    mode: Mode,
    /// 元の文 (言い換え) / ここまでの文 (続き)
    source: String,
    stage: u32,
    status: String,
    items: Vec<String>,
    /// 頼んだ数と返ってきた数
    asked: usize,
    back: usize,
    /// 頼みごとの番号 (古い返事を捨てる)
    round: u32,
    hover: Option<Hit>,
    hits: Hits<Hit>,
    pos: (i32, i32),
    last_click: Option<(usize, std::time::Instant)>,
}

thread_local! {
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
}

fn ensure() -> bool {
    if PANEL.with(|p| p.borrow().is_some()) {
        return true;
    }
    ui::register(CLASS, Some(proc_), false);
    let Some(gfx) = crate::candwin::Gfx::new() else { return false };
    let Some(ui_fonts) = ui::fonts(&gfx.dw) else { return false };
    let (Some(title), Some(small), Some(item), Some(btn)) = (ui::text_format(&gfx.dw, 13.0, true), ui::text_format(&gfx.dw, 10.5, false), ui::text_format(&gfx.dw, 13.0, false), ui::text_format(&gfx.dw, 11.5, false)) else { return false };
    let Some(hwnd) = ui::create_float(CLASS) else { return false };
    PANEL.with(|p| {
        *p.borrow_mut() = Some(Panel {
            hwnd,
            gfx,
            ui_fonts,
            fonts: Fonts { title, small, item, btn },
            mode: Mode::Paraphrase,
            source: String::new(),
            stage: 1,
            status: String::new(),
            items: Vec::new(),
            asked: 0,
            back: 0,
            round: 0,
            hover: None,
            hits: Hits::default(),
            pos: (0, 0),
            last_click: None,
        })
    });
    true
}

fn busy(st: &Panel) -> bool {
    st.back < st.asked
}

fn height(st: &Panel) -> f32 {
    let list = if st.items.is_empty() { 0.0 } else { ROW_H * st.items.len() as f32 + 8.0 };
    192.0 + list
}

fn redraw() {
    PANEL.with(|p| {
        let mut g = p.borrow_mut();
        let Some(st) = g.as_mut() else { return };
        let mut hits = Hits::default();
        let h = height(st);
        let (x, y) = st.pos;
        let s = &*st;
        ui::float_with(s.hwnd, &s.gfx, &s.ui_fonts, x, y, W, h, false, |pen| paint(s, pen, h, &mut hits));
        st.hits = hits;
    });
}

fn one_line(s: &str) -> String {
    s.replace(['\r', '\n'], " ")
}

fn paint(st: &Panel, pen: &Pen, h: f32, hits: &mut Hits<Hit>) {
    let f = &st.fonts;
    ui::mac_panel(pen, W, h);
    let title = if st.mode == Mode::Paraphrase { "言い換え案" } else { "続きの文を書く" };
    if let Some((l, _, th)) = pen.layout(title, &f.title, 300.0) {
        pen.draw(&l, 15.0, 23.0 - th / 2.0, rgba(INK, 1.0));
    }
    if st.mode == Mode::Paraphrase {
        pen.text(&format!("段階{}", st.stage), &f.small, 143.0, 17.0, 100.0, rgba(SUB, 1.0));
    }
    // 右上のついなちゃん
    pen.image(Img::Tuina, 0, rect(492.0, 14.0, 546.0, 68.0), 1.0);
    let head = if st.mode == Mode::Paraphrase { "元の文：" } else { "ここまでの文（末尾）：" };
    let src: String = one_line(&st.source);
    let src = if st.mode == Mode::Continue && src.chars().count() > 40 { format!("…{}", src.chars().rev().take(40).collect::<Vec<_>>().into_iter().rev().collect::<String>()) } else { src };
    pen.text(&format!("{head}{src}"), &f.small, 15.0, 43.0, 460.0, rgba(SUB, 1.0));
    pen.text(&st.status, &f.small, 15.0, 76.0, 470.0, rgba(SUB, 1.0));
    // 案
    let mut y = 112.0;
    if !st.items.is_empty() {
        for (i, s) in st.items.iter().enumerate() {
            let r = rect(10.0, y, W - 10.0, y + ROW_H - 2.0);
            if st.hover == Some(Hit::Item(i)) {
                pen.fill(r, 5.0, rgba(0x000000, 0.06));
            }
            pen.text(&format!("{}.", i + 1), &f.small, 16.0, y + 6.0, 30.0, rgba(SUB, 1.0));
            unsafe {
                pen.rt.PushAxisAlignedClip(&rect(34.0, y, W - 14.0, y + ROW_H), windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_ALIASED);
            }
            pen.text(&one_line(s), &f.item, 34.0, y + 3.0, 4000.0, rgba(INK, 1.0));
            unsafe {
                pen.rt.PopAxisAlignedClip();
            }
            hits.add(r, Hit::Item(i));
            y += ROW_H;
        }
        y += 8.0;
    }
    let dim = busy(st);
    let mut btn = |label: &str, l: f32, top: f32, hit: Hit| {
        let (tw, _) = pen.measure(label, &f.btn, 1000.0);
        let r = rect(l, top, l + tw + 28.0, top + 20.0);
        ui::mac_button(pen, &f.btn, label, r, st.hover == Some(hit) && !dim, true);
        if dim {
            pen.fill(rect(r.left - 1.0, r.top - 1.0, r.right + 1.0, r.bottom + 1.5), 5.5, rgba(0xececec, 0.55));
        } else {
            hits.add(r, hit);
        }
        r
    };
    if st.mode == Mode::Paraphrase {
        btn("外部APIでより高度な書き換えをする", 19.0, y + 10.0, Hit::Api);
        btn("原文から更に遠い書き換えにする", 19.0, y + 44.0, Hit::Far);
    } else {
        let r = btn("外部APIで続ける", 19.0, y + 10.0, Hit::Api);
        let r = btn("締めに向かう", r.right + 10.0, y + 10.0, Hit::Steer(1));
        btn("展開を広げる", r.right + 10.0, y + 10.0, Hit::Steer(2));
        btn("別の続きを出す", 19.0, y + 44.0, Hit::Far);
    }
    let hint = if st.mode == Mode::Paraphrase { "数字キーかダブルクリックで採用" } else { "数字キーかダブルクリックで取り込み" };
    let hx = if st.mode == Mode::Paraphrase { 231.0 } else { 150.0 };
    pen.text(hint, &f.small, hx, y + 48.0, 300.0, rgba(SUB, 1.0));
    let close = rect(490.0, y + 44.0, 542.0, y + 64.0);
    ui::mac_button(pen, &f.btn, "閉じる", close, st.hover == Some(Hit::Close), true);
    hits.add(close, Hit::Close);
}

pub fn is_visible() -> bool {
    PANEL.with(|p| p.borrow().as_ref().map(|s| unsafe { IsWindowVisible(s.hwnd).as_bool() }).unwrap_or(false))
}

/// パネルを開く。sourceは元の文 (言い換え) かここまでの文 (続き)。
pub fn open(mode: Mode, source: &str) {
    if !ensure() {
        return;
    }
    PANEL.with(|p| {
        let mut g = p.borrow_mut();
        let Some(st) = g.as_mut() else { return };
        st.mode = mode;
        st.source = source.to_string();
        st.stage = 1;
        st.items.clear();
        st.asked = 0;
        st.back = 0;
        st.round += 1;
        st.status = if mode == Mode::Paraphrase { "Windows版ではPC内処理が使えません\n下のボタンから外部APIで案を出せます".into() } else { "下のボタンから外部APIで続きを作れます".into() };
        let d = ui::dpi_of(st.hwnd);
        let a = crate::service::caret_anchor();
        let pt = a.map(|r| POINT { x: r.left, y: r.bottom }).unwrap_or_else(ui::cursor);
        let wa = ui::work_area(pt);
        let (pw, ph) = ((W * d) as i32, (330.0 * d) as i32);
        let mut y = pt.y + (12.0 * d) as i32;
        if y + ph > wa.bottom {
            y = (a.map(|r| r.top).unwrap_or(pt.y) - (height(st) * d) as i32 - (8.0 * d) as i32).max(wa.top);
        }
        st.pos = ((pt.x - (6.0 * d) as i32).min(wa.right - pw).max(wa.left), y);
        ui::show_float(st.hwnd);
    });
    redraw();
    crate::diag(&format!("AIPANEL opened mode={mode:?}"));
    // 鍵が入っていれば、すぐに外部APIで案を出す
    if crate::ai::has_key() {
        request(0);
    }
}

pub fn hide() {
    PANEL.with(|p| {
        if let Some(s) = p.borrow_mut().as_mut() {
            s.round += 1;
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

/// 外部APIに案を頼む。steerは続きの向き (0ふつう、1締め、2展開)。
fn request(steer: u32) {
    let Some((mode, source, stage, round)) = PANEL.with(|p| p.borrow().as_ref().map(|s| (s.mode, s.source.clone(), s.stage, s.round))) else { return };
    if !crate::ai::has_key() {
        set_status("APIが未設定のため、外部APIは使えません");
        return;
    }
    let prompts = if mode == Mode::Paraphrase { crate::ai::paraphrase_prompts(&source, stage) } else { crate::ai::continue_prompts(&source, steer) };
    let n = prompts.len();
    PANEL.with(|p| {
        if let Some(s) = p.borrow_mut().as_mut() {
            s.items.clear();
            s.asked = n;
            s.back = 0;
            s.status = format!("思案中…（0/{n}）");
        }
    });
    redraw();
    for (sys, user) in prompts {
        crate::ai::ask(sys, user, move |r| got(round, r));
    }
}

fn set_status(s: &str) {
    PANEL.with(|p| {
        if let Some(st) = p.borrow_mut().as_mut() {
            st.status = s.to_string();
        }
    });
    redraw();
}

/// 返事が1つ来た。
fn got(round: u32, r: Result<String, String>) {
    let mut errs: Option<String> = None;
    let live = PANEL.with(|p| {
        let mut g = p.borrow_mut();
        let Some(st) = g.as_mut() else { return false };
        if st.round != round {
            return false;
        }
        st.back += 1;
        match r {
            Ok(s) if !s.is_empty() && !st.items.contains(&s) && s != st.source => st.items.push(s),
            Ok(_) => {}
            Err(e) => errs = Some(e),
        }
        let (n, k) = (st.asked, st.back);
        st.status = if k < n {
            format!("思案中…（{k}/{n}）")
        } else if !st.items.is_empty() {
            String::new()
        } else if st.mode == Mode::Continue {
            "続きが作れませんでした".into()
        } else if let Some(e) = errs.as_ref().filter(|e| e.starts_with("エラー: APIキー") || e.starts_with("APIが未設定")) {
            e.clone()
        } else {
            "案を出せませんでした（通信エラーの可能性があります）".into()
        };
        true
    });
    if live {
        redraw();
    }
}

/// i番目の案を使う。
fn pick(i: usize) {
    let Some((mode, text)) = PANEL.with(|p| p.borrow().as_ref().and_then(|s| s.items.get(i).map(|t| (s.mode, t.clone())))) else { return };
    crate::diag(&format!("AIPANEL pick {i}"));
    hide();
    match mode {
        Mode::Paraphrase => crate::service::transform_selection(Box::new(move |_| text.clone())),
        Mode::Continue => {
            if !crate::service::insert_at_selection(&text) {
                crate::maki::notify("入力先の欄が見つかりません。文書の欄をクリックしてから押してください");
            }
        }
    }
}

/// パネルが出ている時の数字キーとEsc (打っていない時)。使ったらtrue。
pub fn key(vk: u32) -> bool {
    if !is_visible() {
        return false;
    }
    match vk {
        0x31..=0x39 => {
            let i = (vk - 0x31) as usize;
            if PANEL.with(|p| p.borrow().as_ref().map(|s| i < s.items.len()).unwrap_or(false)) {
                pick(i);
                return true;
            }
            false
        }
        0x1b => {
            hide();
            true
        }
        _ => false,
    }
}

fn press(h: Hit) {
    match h {
        Hit::Close => hide(),
        Hit::Api => request(0),
        Hit::Steer(k) => request(k),
        Hit::Far => {
            PANEL.with(|p| {
                if let Some(s) = p.borrow_mut().as_mut() {
                    if s.mode == Mode::Paraphrase {
                        s.stage += 1;
                    }
                }
            });
            request(0);
        }
        Hit::Item(i) => {
            let now = std::time::Instant::now();
            let double = PANEL.with(|p| {
                let mut g = p.borrow_mut();
                let s = g.as_mut()?;
                let d = matches!(s.last_click, Some((k, t)) if k == i && now.duration_since(t).as_millis() < 500);
                s.last_click = Some((i, now));
                Some(d)
            });
            if double == Some(true) {
                pick(i);
            }
        }
    }
}

/// 試験用: 案を置いてi番目を使う。
pub fn test_pick(items: &[&str], i: usize) {
    PANEL.with(|p| {
        if let Some(s) = p.borrow_mut().as_mut() {
            s.items = items.iter().map(|s| s.to_string()).collect();
        }
    });
    redraw();
    pick(i);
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
                let h = st.hits.at(x, y);
                (st.hover != h).then(|| st.hover = h)
            });
            if changed.is_some() {
                redraw();
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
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

/// このキーをパネルが使うか (キーを渡すかどうかを決める時に呼ぶ。何も変えない)。
pub fn wants(vk: u32) -> bool {
    if !is_visible() {
        return false;
    }
    match vk {
        0x31..=0x39 => PANEL.with(|p| p.borrow().as_ref().map(|s| ((vk - 0x31) as usize) < s.items.len()).unwrap_or(false)),
        0x1b => true,
        _ => false,
    }
}
