//! 手書きで探す: 読めない漢字を描いて引くカード。フォーカスを取らない浮きウィンドウなので、
//! 打っている文書はフォーカスを持ったまま。候補をクリックすると、その文書に入る。
//!
//! 1画描くごとに照合して、下に候補を並べる (KanjiVGの画と比べる)。「戻す」で1画消し、「消す」で全部消す。

use std::cell::RefCell;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::ui::{self, rect, rgba, Drag, Hits, Pen};

// Mac版の「手書き検索」のパネルで測った値
const W: f32 = 288.0;
const HEAD: f32 = 40.0;
const PAD_X: f32 = 13.0;
const PAD_Y: f32 = 45.0;
const PAD: f32 = 262.0;
const BTN_Y: f32 = 317.0;
const CAND_Y: f32 = 349.0;
const CAND: f32 = 34.0;
const COLS: usize = 8;
const H: f32 = CAND_Y + (CAND + 4.0) * 2.0 + 10.0;
const CLASS: PCWSTR = w!("TuinazookeyHand");

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hit {
    Close,
    Undo,
    Clear,
    Head,
    Pad,
    Cand(usize),
}

struct Hand {
    hwnd: HWND,
    gfx: crate::candwin::Gfx,
    fonts: ui::Fonts,
    title_f: IDWriteTextFormat,
    btn_f: IDWriteTextFormat,
    glyph_f: IDWriteTextFormat,
    /// 画 (描く面の左上からのDIP)
    strokes: Vec<Vec<(f32, f32)>>,
    drawing: bool,
    cands: Vec<String>,
    hover: Option<Hit>,
    hits: Hits<Hit>,
    drag: Drag,
    pos: (i32, i32),
}

thread_local! {
    static HAND: RefCell<Option<Hand>> = const { RefCell::new(None) };
}

fn ensure() -> bool {
    if HAND.with(|h| h.borrow().is_some()) {
        return true;
    }
    ui::register(CLASS, Some(proc_), false);
    let Some(gfx) = crate::candwin::Gfx::new() else { return false };
    let Some(fonts) = ui::fonts(&gfx.dw) else { return false };
    let (Some(title_f), Some(btn_f), Some(glyph_f)) = (ui::text_format(&gfx.dw, 13.0, true), ui::text_format(&gfx.dw, 12.0, false), ui::text_format(&gfx.dw, 20.0, false)) else { return false };
    let Some(hwnd) = ui::create_float(CLASS) else { return false };
    let pos = ui::load_pos("hand_pos").unwrap_or_else(|| {
        let wa = ui::work_area(ui::cursor());
        let d = ui::dpi_of(hwnd);
        (wa.right - ((W + 40.0) * d) as i32, wa.bottom - ((H + 40.0) * d) as i32)
    });
    HAND.with(|h| {
        *h.borrow_mut() = Some(Hand {
            hwnd,
            gfx,
            fonts,
            title_f,
            btn_f,
            glyph_f,
            strokes: Vec::new(),
            drawing: false,
            cands: Vec::new(),
            hover: None,
            hits: Hits::default(),
            drag: Drag::default(),
            pos,
        })
    });
    true
}

fn redraw() {
    HAND.with(|h| {
        let mut g = h.borrow_mut();
        let Some(st) = g.as_mut() else { return };
        let mut hits = Hits::default();
        let (x, y) = st.pos;
        let s = &*st;
        ui::float_with(s.hwnd, &s.gfx, &s.fonts, x, y, W, H, false, |pen| paint(s, pen, &mut hits));
        st.hits = hits;
    });
}

fn paint(st: &Hand, pen: &Pen, hits: &mut Hits<Hit>) {
    // Mac版の「手書き検索」: 灰色の地・見出し・閉じる・白い面に点線の十字・全消し・一画消す
    ui::mac_panel(pen, W, H);
    hits.add(rect(0.0, 0.0, W, HEAD), Hit::Head);
    if let Some((l, _, th)) = pen.layout("手書き検索", &st.title_f, 200.0) {
        pen.draw(&l, 14.0, 22.0 - th / 2.0, rgba(0x242424, 1.0));
    }
    let close = rect(218.0, 13.0, 269.0, 33.0);
    ui::mac_button(pen, &st.btn_f, "閉じる", close, st.hover == Some(Hit::Close), true);
    hits.add(close, Hit::Close);
    // 描く面
    let pad = rect(PAD_X, PAD_Y, PAD_X + PAD, PAD_Y + PAD);
    pen.fill(pad, 0.0, rgba(0xd9d9d9, 1.0));
    pen.fill(rect(pad.left + 1.0, pad.top + 1.0, pad.right - 1.0, pad.bottom - 1.0), 0.0, rgba(0xffffff, 1.0));
    let (cx, cy) = (PAD_X + PAD / 2.0, PAD_Y + PAD / 2.0);
    let dash = rgba(0xd8d8d8, 1.0);
    let mut d = PAD_Y + 2.0;
    while d < PAD_Y + PAD - 2.0 {
        pen.line(cx, d, cx, (d + 4.0).min(PAD_Y + PAD - 2.0), 1.0, dash);
        d += 7.0;
    }
    let mut d = PAD_X + 2.0;
    while d < PAD_X + PAD - 2.0 {
        pen.line(d, cy, (d + 4.0).min(PAD_X + PAD - 2.0), cy, 1.0, dash);
        d += 7.0;
    }
    hits.add(pad, Hit::Pad);
    for s in &st.strokes {
        let pts: Vec<(f32, f32)> = s.iter().map(|&(x, y)| (x + PAD_X, y + PAD_Y)).collect();
        pen.polyline(&pts, 4.0, rgba(0x1a1a1a, 1.0), &st.gfx.d2d);
    }
    // 全消し・一画消す
    let enabled = !st.strokes.is_empty();
    for (h, label, l, r) in [(Hit::Clear, "全消し", 18.0, 89.0), (Hit::Undo, "一画消す", 108.0, 179.0)] {
        let b = rect(l, BTN_Y, r, BTN_Y + 20.0);
        ui::mac_button(pen, &st.btn_f, label, b, st.hover == Some(h), enabled);
        if enabled {
            hits.add(b, h);
        }
    }
    // 似た字 (Mac版はmacOS 27から。Windows版はこのPCの中で探す)
    if st.cands.is_empty() {
        let msg = if st.strokes.is_empty() { "描くと候補が出ます" } else { "候補が見つかりませんでした" };
        pen.text(msg, &pen.f.desc, 14.0, CAND_Y + 2.0, W - 28.0, rgba(0x7f7f7f, 1.0));
    }
    let cw = PAD / COLS as f32;
    for (i, c) in st.cands.iter().enumerate().take(COLS * 2) {
        let (col, row) = (i % COLS, i / COLS);
        let top = CAND_Y + row as f32 * (CAND + 4.0);
        let r = rect(PAD_X + col as f32 * cw + 1.5, top, PAD_X + (col + 1) as f32 * cw - 1.5, top + CAND);
        let hov = st.hover == Some(Hit::Cand(i));
        pen.fill(rect(r.left - 0.5, r.top - 0.5, r.right + 0.5, r.bottom + 1.0), 5.5, rgba(0x000000, 0.17));
        pen.fill(r, 5.0, rgba(if hov { 0xf2f2f2 } else { 0xffffff }, 1.0));
        pen.text_center(c, &st.glyph_f, r, rgba(0x242424, 1.0));
        hits.add(r, Hit::Cand(i));
    }
}

fn recognize() {
    HAND.with(|h| {
        if let Some(st) = h.borrow_mut().as_mut() {
            let input: Vec<Vec<(i32, i32)>> = st.strokes.iter().map(|s| s.iter().map(|&(x, y)| (x as i32, y as i32)).collect()).collect();
            st.cands = if input.is_empty() { Vec::new() } else { crate::recognize::recognize(&input, COLS * 2) };
            crate::diag(&format!("handwriting strokes={} cands=[{}]", input.len(), st.cands.join("|")));
        }
    });
}

pub fn toggle() {
    if is_visible() {
        hide();
        return;
    }
    if !ensure() {
        return;
    }
    HAND.with(|h| {
        if let Some(st) = h.borrow_mut().as_mut() {
            st.strokes.clear();
            st.cands.clear();
            ui::show_float(st.hwnd);
        }
    });
    redraw();
    crate::diag("handwriting shown");
}

pub fn hide() {
    // Mac版の「パネルを閉じる音」
    if is_visible() {
        crate::maki::play_cue(crate::sound::Cue::PanelClose);
    }
    HAND.with(|h| {
        if let Some(st) = h.borrow().as_ref() {
            ui::hide_float(st.hwnd);
        }
    });
}

pub fn is_visible() -> bool {
    HAND.with(|h| h.borrow().as_ref().map(|s| unsafe { IsWindowVisible(s.hwnd).as_bool() }).unwrap_or(false))
}

pub fn destroy() {
    HAND.with(|h| {
        if let Some(st) = h.borrow_mut().take() {
            unsafe {
                let _ = DestroyWindow(st.hwnd);
            }
        }
    });
}

fn press(hit: Hit) {
    match hit {
        Hit::Close => hide(),
        Hit::Undo | Hit::Clear => {
            HAND.with(|h| {
                if let Some(st) = h.borrow_mut().as_mut() {
                    if hit == Hit::Undo {
                        st.strokes.pop();
                    } else {
                        st.strokes.clear();
                    }
                }
            });
            recognize();
            redraw();
        }
        Hit::Cand(i) => {
            let text = HAND.with(|h| h.borrow().as_ref().and_then(|s| s.cands.get(i).cloned()));
            if let Some(t) = text {
                // 文書に入れて、次の字のために面を空ける (ウィンドウは開いたまま)
                crate::insert_text(&t);
                HAND.with(|h| {
                    if let Some(st) = h.borrow_mut().as_mut() {
                        st.strokes.clear();
                        st.cands.clear();
                    }
                });
                redraw();
            }
        }
        Hit::Head | Hit::Pad => {}
    }
}

/// 試験用: 画を足して照合する (描く面の0〜PADの座標)。
pub fn test_stroke(points: &[(f32, f32)]) {
    if !is_visible() {
        toggle();
    }
    HAND.with(|h| {
        if let Some(st) = h.borrow_mut().as_mut() {
            st.strokes.push(points.to_vec());
        }
    });
    recognize();
    redraw();
}

/// 試験用: 候補を押したことにする。
pub fn test_pick(i: usize) {
    press(Hit::Cand(i));
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEMOVE => {
            ui::track_leave(hwnd);
            let (x, y) = ui::float_mouse(hwnd, lp);
            let changed = HAND.with(|h| {
                let mut g = h.borrow_mut();
                let st = g.as_mut()?;
                if let Some(pos) = st.drag.moved() {
                    st.pos = pos;
                    return Some(());
                }
                if st.drawing {
                    let p = ((x - PAD_X).clamp(0.0, PAD), (y - PAD_Y).clamp(0.0, PAD));
                    let last = st.strokes.last_mut()?;
                    // 近すぎる点は捨てる (描き直しの回数を減らす)
                    if last.last().map(|q| (q.0 - p.0).abs() + (q.1 - p.1).abs() >= 2.0).unwrap_or(true) {
                        last.push(p);
                        return Some(());
                    }
                    return None;
                }
                let hv = st.hits.at(x, y).filter(|h| !matches!(h, Hit::Head | Hit::Pad));
                (st.hover != hv).then(|| st.hover = hv)
            });
            if changed.is_some() {
                redraw();
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = ui::float_mouse(hwnd, lp);
            let started = HAND.with(|h| {
                let mut g = h.borrow_mut();
                let st = g.as_mut()?;
                match st.hits.at(x, y) {
                    Some(Hit::Head) => st.drag.start(hwnd),
                    Some(Hit::Pad) => {
                        st.drawing = true;
                        st.strokes.push(vec![(x - PAD_X, y - PAD_Y)]);
                        let _ = SetCapture(hwnd);
                        return Some(());
                    }
                    _ => {}
                }
                None
            });
            if started.is_some() {
                redraw();
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (dragged, drew) = HAND.with(|h| {
                let mut g = h.borrow_mut();
                let Some(st) = g.as_mut() else { return (None, false) };
                let drew = std::mem::take(&mut st.drawing);
                (st.drag.end().then_some(st.pos), drew)
            });
            if let Some((x, y)) = dragged {
                ui::save_pos("hand_pos", x, y);
                return LRESULT(0);
            }
            if drew {
                let _ = ReleaseCapture();
                recognize();
                redraw();
                return LRESULT(0);
            }
            let (x, y) = ui::float_mouse(hwnd, lp);
            if let Some(h) = HAND.with(|h| h.borrow().as_ref().and_then(|s| s.hits.at(x, y))) {
                press(h);
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            // 右クリックで1画戻す
            press(Hit::Undo);
            LRESULT(0)
        }
        ui::WM_MOUSELEAVE => {
            let had = HAND.with(|h| h.borrow_mut().as_mut().and_then(|s| s.hover.take()));
            if had.is_some() {
                redraw();
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
