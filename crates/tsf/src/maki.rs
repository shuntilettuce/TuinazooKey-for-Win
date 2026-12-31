//! 巻物 (Mac版の巻物モニター)。フォーカスを取らない浮きウィンドウ。寸法と色はMac版の画面から測った (MAC-DESIGN.md)。
//!
//! 開いた形 (幅1027): 左の軸に「巻く」、読み・変換した字・ローマ字、🍅、打鍵の数、道具のボタン13個。
//! 巻いた形 (幅339): 左の軸に「開く」、🍅、使い方のこつを右から左へ流す。
//! 打ち始めると文字の下に開いた形で出て、確定してから10秒ほどで消える。Ctrlを2回で巻いた形を出し、少しで消える。

use std::cell::RefCell;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::ui::{self, rect, rgba, Hits, Pen};

pub const CLASS: PCWSTR = w!("TzkMakiWindow");

const TIMER_LATCH: usize = 4;
const TIMER_TICK: usize = 5;
const TIMER_ANIM: usize = 6;
const TIMER_OTHER: usize = 7;
/// 開く・巻くの時間 (Mac版の録画から)
const ANIM_ALL_S: f32 = 0.55;

/// Mac版の60fps録画から读んだ、開く途中の割合。
/// (経過秒, 右端の伸び, 左端の寄り, 高さの伸び)。Mac版は20fpsで更新するので、その値をそのまま持つ。
struct Key {
    t: f32,
    right: f32,
    left: f32,
    h: f32,
}
const OPEN_KEYS: [Key; 12] = [
    Key { t: 0.00, right: 0.000, left: 0.000, h: 0.000 },
    Key { t: 0.05, right: 0.137, left: 0.000, h: 0.000 },
    Key { t: 0.10, right: 0.252, left: 0.000, h: 0.273 },
    Key { t: 0.15, right: 0.467, left: 0.000, h: 0.455 },
    Key { t: 0.20, right: 0.567, left: 0.000, h: 0.545 },
    Key { t: 0.25, right: 0.731, left: 0.000, h: 0.682 },
    Key { t: 0.30, right: 0.868, left: 0.000, h: 0.818 },
    Key { t: 0.35, right: 0.972, left: 0.000, h: 0.909 },
    Key { t: 0.40, right: 1.000, left: 0.117, h: 0.955 },
    Key { t: 0.45, right: 1.000, left: 0.717, h: 1.000 },
    Key { t: 0.50, right: 1.000, left: 0.900, h: 1.000 },
    Key { t: 0.55, right: 1.000, left: 1.000, h: 1.000 },
];

fn open_progress(t: f32) -> (f32, f32, f32) {
    let mut k = &OPEN_KEYS[0];
    for key in &OPEN_KEYS {
        if t >= key.t {
            k = key;
        }
    }
    (k.right, k.left, k.h)
}

// ---- 寸法 (Mac版の画面、1pt = 1pxで測った値)
/// 開いた形: 左の軸の左端から右の軸の右端まで、軸の上から下まで
const OPEN_W: f32 = 1027.0;
const OPEN_H: f32 = 122.0;
/// 巻いた形
const ROLL_W: f32 = 339.0;
const ROLL_H: f32 = 100.0;
/// 右の軸から垂れる紐の分
const CORD_W: f32 = 22.0;
/// 左の軸の幅 (紙はここから)、右の軸の幅
const ROD_L: f32 = 18.0;
const ROD_R: f32 = 10.0;
/// 紙は軸より上下に8引っ込む
const INSET: f32 = 8.0;

// ---- 色 (Mac版の画面から拾った値)
pub const PAPER: u32 = 0xedeac6;
pub const PAPER_LINE: u32 = 0xc7c48b;
pub const BAND: u32 = 0x8c8733;
pub const BAND_DARK: u32 = 0x5e5124;
pub const BAND_SOFT: u32 = 0x85795e;
pub const BAND_EDGE: u32 = 0x877c70;
pub const ROD: u32 = 0x615e2e;
pub const ROD_EDGE: u32 = 0x4d4a21;
pub const ROD_TOP: u32 = 0x575430;
pub const ROD_HOLE: u32 = 0x14120f;
pub const KNOB: u32 = 0xf7f2e0;
pub const KNOB_EDGE: u32 = 0xada290;
pub const KNOB_INK: u32 = 0x463420;
pub const CORD: u32 = 0xa62c20;
pub const INK: u32 = 0x291f14;
pub const INK_SOFT: u32 = 0x7a6647;
/// 打ち間違いを直した字
const FIX_RED: u32 = 0xdc2828;
pub const BTN_INK: u32 = 0x3d342b;

/// (ボタンの字, すること, 左, 右, 段)。位置は左の軸の左端から。
/// Windows版は省略せずに名前を出し、字の幅に合わせてボタンを広げる (旧: 「絵⋯」「手⋯」「TEX...」「⋯」)。
const BUTTONS: [(&str, &str, f32, f32, usize); 14] = [
    ("設定を開く", "設定", 713.0, 779.0, 0),
    ("単語登録", "単語の登録", 797.0, 852.0, 0),
    ("文字数", "文字数", 870.0, 915.0, 0),
    ("巻物を消す", "消す", 933.0, 999.0, 0),
    ("再変換", "再変換", 713.0, 777.0, 1),
    ("英語変換", "英語変換", 795.0, 863.0, 1),
    ("シソーラス", "シソーラス", 881.0, 953.0, 1),
    ("意味", "意味", 971.0, 1005.0, 1),
    ("絵文字", "絵文字", 713.0, 757.0, 2),
    ("手書き", "手書き", 761.0, 805.0, 2),
    ("TEXT加工", "TEXT加工", 809.0, 869.0, 2),
    ("付箋に送る", "付箋に送る", 873.0, 937.0, 2),
    ("とらのまき", "虎の巻", 941.0, 1005.0, 2),
    // Windows版だけの道具。履歴を残している時だけ出す (位置はTOP_ROW)
    ("コピー履歴", crate::clipwin::NAME, 0.0, 0.0, 0),
];
const CLIP_BTN: usize = 13;
/// 「コピー履歴」を出す時の、上の段の並び。出さない時は本家と同じ位置のまま
const TOP_ROW: [(usize, f32, f32); 5] = [(0, 713.0, 774.0), (1, 778.0, 828.0), (2, 832.0, 873.0), (CLIP_BTN, 877.0, 940.0), (3, 944.0, 1005.0)];

/// ボタンの左右。出さないボタンはNone。
fn button_span(i: usize) -> Option<(f32, f32)> {
    if crate::clips::on() {
        if let Some((_, l, r)) = TOP_ROW.iter().find(|b| b.0 == i) {
            return Some((*l, *r));
        }
    }
    (i != CLIP_BTN).then_some((BUTTONS[i].2, BUTTONS[i].3))
}
const BTN_TOP: f32 = 23.0;
const BTN_PITCH: f32 = 26.0;
const BTN_H: f32 = 21.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hit {
    Knob,
    Tomato,
    Button(usize),
    Body,
}

struct Fonts {
    reading: IDWriteTextFormat,
    main: IDWriteTextFormat,
    say: IDWriteTextFormat,
    ticker: IDWriteTextFormat,
    small: IDWriteTextFormat,
    tiny: IDWriteTextFormat,
    pomo: IDWriteTextFormat,
    btn: IDWriteTextFormat,
    knob: IDWriteTextFormat,
}

fn fmt(dw: &IDWriteFactory, size: f32, weight: DWRITE_FONT_WEIGHT) -> Option<IDWriteTextFormat> {
    unsafe {
        let f = dw.CreateTextFormat(w!("Yu Gothic UI"), None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("ja-jp")).ok()?;
        let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        Some(f)
    }
}

impl Fonts {
    fn new(dw: &IDWriteFactory) -> Option<Fonts> {
        Some(Fonts {
            reading: fmt(dw, 14.0, DWRITE_FONT_WEIGHT_NORMAL)?,
            main: fmt(dw, 14.0, DWRITE_FONT_WEIGHT_BOLD)?,
            say: fmt(dw, 13.0, DWRITE_FONT_WEIGHT_NORMAL)?,
            ticker: fmt(dw, 12.0, DWRITE_FONT_WEIGHT_NORMAL)?,
            small: fmt(dw, 11.0, DWRITE_FONT_WEIGHT_NORMAL)?,
            tiny: fmt(dw, 9.0, DWRITE_FONT_WEIGHT_NORMAL)?,
            pomo: fmt(dw, 10.0, DWRITE_FONT_WEIGHT_BOLD)?,
            btn: fmt(dw, 10.5, DWRITE_FONT_WEIGHT_NORMAL)?,
            knob: fmt(dw, 9.5, DWRITE_FONT_WEIGHT_NORMAL)?,
        })
    }
}

/// 打っている文。
#[derive(Clone, Default, PartialEq, Debug)]
struct Typing {
    reading: String,
    text: String,
    romaji: String,
    strokes: usize,
    /// 打ち間違いを「置換」で直している時の中身
    fix: Option<tzk_core::compose::Fix>,
}

/// 開く・巻く途中の形。窓の幅と高さを変えながら、最後に左へ寄せる。
struct Anim {
    start: std::time::Instant,
    from_at: (i32, i32),
    to_at: (i32, i32),
    /// 開く途中なら true (終わりに開いた形、false なら巻いた形)
    opening: bool,
    /// 窓の倍率。開く途中に右端が画面の端に届いたら、その分だけ左へ滑らせるのに使う
    dpi: f32,
}

struct Maki {
    hwnd: HWND,
    gfx: crate::candwin::Gfx,
    ui_fonts: ui::Fonts,
    fonts: Fonts,
    /// 巻いた形か
    rolled: bool,
    /// 打ち始めたので出した (確定したら消す)
    auto: bool,
    /// 利用者が「巻物を消す」で閉じた (変換が終わるまで出し直さない)
    closed: bool,
    /// 打ち終わってから消すまでの猶予を数えている
    grace: bool,
    typing: Typing,
    /// ボタンなどの知らせ (次に打つまで出す)
    said: Option<String>,
    /// 置いた所 (物理画素、左の軸の左上)
    at: (i32, i32),
    /// 流している字の、ずらした量 (DIP)
    scroll: f32,
    chip: usize,
    hover: Option<Hit>,
    hits: Hits<Hit>,
    /// 掴んで動かしている間: (押した点の画面座標, 押した時のat)
    grab: Option<(POINT, (i32, i32))>,
    /// 掴んで動かしたか (離した時にボタンを押したことにしない)
    moved: bool,
    /// 開く・巻くの途中
    anim: Option<Anim>,
    /// 出した時に見えていた、ほかの版の巻物 (消すように頼んである)
    others: Vec<isize>,
}

thread_local! {
    static MAKI: RefCell<Option<Maki>> = const { RefCell::new(None) };
    /// 巻く・開くを選んだ形 (このセッションの間おぼえる)
    static ROLLED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn history_path() -> std::path::PathBuf {
    let dir = crate::shared::user_dir();
    let _ = std::fs::create_dir_all(&dir);
    dir.join("maki_history.tsv")
}

fn append_history(text: &str) {
    let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let mut body = std::fs::read_to_string(history_path()).unwrap_or_default();
    body.push_str(&format!("{}\t{}\n", ts, text.replace('\n', "\\n")));
    // 新しい30件だけ残す
    let lines: Vec<&str> = body.lines().collect();
    let keep = lines[lines.len().saturating_sub(30)..].join("\n") + "\n";
    let _ = std::fs::write(history_path(), keep);
}

fn latch_ms() -> u32 {
    std::env::var("TZK_LATCH_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(6_000)
}

/// 打ち終わってから巻物を消すまでの猶予。
fn grace_ms() -> u32 {
    std::env::var("TZK_GRACE_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(10_000)
}

/// 巻物の音 (Mac版と同じ波形。sound.rs)。
pub fn play_cue(c: crate::sound::Cue) {
    if crate::settings::bool_of("maki_sound", true) {
        crate::sound::play(c);
    }
}

fn ensure() -> bool {
    if MAKI.with(|m| m.borrow().is_some()) {
        return true;
    }
    ui::register(CLASS, Some(proc_), false);
    let Some(gfx) = crate::candwin::Gfx::new() else { return false };
    let Some(ui_fonts) = ui::fonts(&gfx.dw) else { return false };
    let Some(fonts) = Fonts::new(&gfx.dw) else { return false };
    let Some(hwnd) = ui::create_float(CLASS) else { return false };
    MAKI.with(|m| {
        *m.borrow_mut() = Some(Maki {
            hwnd,
            gfx,
            ui_fonts,
            fonts,
            rolled: ROLLED.with(|r| r.get()),
            auto: false,
            closed: false,
            grace: false,
            typing: Typing::default(),
            said: None,
            at: (0, 0),
            scroll: 0.0,
            chip: next_chip(usize::MAX),
            hover: None,
            hits: Hits::default(),
            grab: None,
            moved: false,
            anim: None,
            others: Vec::new(),
        })
    });
    true
}

fn size(rolled: bool) -> (f32, f32) {
    if rolled {
        (ROLL_W, ROLL_H)
    } else {
        (OPEN_W, OPEN_H)
    }
}

/// 置き場所 (物理画素、左の軸の左上)。Mac版と同じく、入力している字の左端の下に出す。
fn place(hwnd: HWND, rolled: bool) -> (i32, i32) {
    let (w, h) = size(rolled);
    let d = ui::dpi_of(hwnd);
    let (pw, ph) = (((w + CORD_W) * d) as i32, (h * d) as i32);
    let anchor = crate::makiremote::anchor();
    let pt = anchor.map(|r| POINT { x: r.left, y: r.bottom }).unwrap_or_else(ui::cursor);
    let wa = ui::work_area(pt);
    if crate::settings::bool_of("maki_center", false) {
        return ((wa.left + wa.right - pw) / 2, (wa.top + wa.bottom - ph) / 2);
    }
    let Some(a) = anchor else {
        return (wa.right - pw - (24.0 * d) as i32, wa.bottom - ph - (24.0 * d) as i32);
    };
    let mut x = a.left + d as i32;
    let mut y = a.bottom + (87.0 * d) as i32;
    if y + ph > wa.bottom {
        // 下に入らなければ字の上に
        y = a.top - ph - (87.0 * d) as i32;
    }
    // 掴んで動かした分 (Mac版と同じく、文字の位置からのずれとして覚える)
    let (ox, oy) = offset();
    x += (ox as f32 * d) as i32;
    y += (oy as f32 * d) as i32;
    x = x.min(wa.right - pw).max(wa.left);
    y = y.min(wa.bottom - ph).max(wa.top);
    (x, y)
}

/// 掴んで動かしたずれ (DIP)。
fn offset() -> (i64, i64) {
    (crate::settings::int_of("maki_offset_x", 0), crate::settings::int_of("maki_offset_y", 0))
}

/// 巻物：位置をデフォルトに戻す (Ctrl+Shift+1)。
pub fn reset_position() {
    if crate::makiremote::on() {
        crate::makiremote::call("reset_pos", &[]);
        return;
    }
    crate::settings::set("maki_offset_x", "0");
    crate::settings::set("maki_offset_y", "0");
    if is_visible() {
        let at = MAKI.with(|m| m.borrow().as_ref().map(|s| place(s.hwnd, s.rolled)));
        if let Some(at) = at {
            with(|s| s.at = at);
        }
        redraw();
    }
}

/// いまの窓の大きさと置き場所。開く・巻く途中ならその途中の値。
fn geometry(st: &Maki) -> (f32, f32, (i32, i32), bool) {
    let (mut w, mut h) = size(st.rolled);
    let mut at = st.at;
    let mut animating = false;
    if let Some(a) = &st.anim {
        let t = a.start.elapsed().as_secs_f32();
        // 開く時は録画のこま割りのまま。巻く時は同じ道を逆にたどる。
        // right/left/h は「開いた形を1とした割合」なので、どちらの向きでも巻いた形を起点に足す。
        let (right, left, hh) = if a.opening { open_progress(t) } else { open_progress(ANIM_ALL_S - t) };
        let (rw, rh) = size(true);
        let (ow, oh) = size(false);
        w = rw + (ow - rw) * right;
        h = rh + (oh - rh) * hh;
        // 位置も同じ: 巻いた位置から開いた位置へ left の割合で動かす
        let (roll_at, open_at) = if a.opening { (a.from_at, a.to_at) } else { (a.to_at, a.from_at) };
        at.0 = roll_at.0 + ((open_at.0 - roll_at.0) as f32 * left) as i32;
        if open_at.0 < roll_at.0 {
            // 開いた形が画面の右に収まらない: 左端は巻いた位置のまま広げ、右端が収まる所 (開いた形の右端) を越える分だけ左へ
            let fit = open_at.0 + ((ow - w) * a.dpi) as i32;
            at.0 = roll_at.0.min(fit).max(open_at.0);
        }
        at.1 = roll_at.1 + ((open_at.1 - roll_at.1) as f32 * left) as i32;
        animating = true;
    }
    (w, h, at, animating)
}

fn redraw() {
    MAKI.with(|m| {
        let mut g = m.borrow_mut();
        let Some(st) = g.as_mut() else { return };
        let (w, h, at, animating) = geometry(st);
        let mut hits = Hits::default();
        let s = &*st;
        ui::float_with(s.hwnd, &s.gfx, &s.ui_fonts, at.0, at.1, w + CORD_W, h, false, |pen| paint(s, pen, w, h, &mut hits));
        st.hits = if animating { Hits::default() } else { hits };
    });
}

/// 巻物の地: 影、紙と上下の帯、左右の軸、紐。
fn scroll_frame(pen: &Pen, w: f32, h: f32, band: f32) {
    let (l, r) = (ROD_L, w - ROD_R);
    let (t, b) = (INSET, h - INSET);
    // 影 (下に寄った柔らかい影)
    for i in 0..6 {
        let g = 6.0 - i as f32;
        pen.fill(rect(l - g * 0.5, t - g * 0.5 + 3.0, r + g * 0.5, b + g + 3.0), 4.0 + g, rgba(0x000000, 0.018 + 0.004 * i as f32));
    }
    // 上下の帯 (縁・暗い線・帯・暗い線・柔らかい線) と紙
    pen.fill(rect(l, t, r, b), 0.0, rgba(BAND_EDGE, 1.0));
    pen.fill(rect(l, t + 1.0, r, b - 1.0), 0.0, rgba(BAND_DARK, 1.0));
    pen.fill(rect(l, t + 2.0, r, t + 2.0 + band), 0.0, rgba(BAND, 1.0));
    pen.fill(rect(l, b - 2.0 - band, r, b - 2.0), 0.0, rgba(BAND, 1.0));
    let (pt, pb) = (t + 4.0 + band, b - 4.0 - band);
    pen.fill(rect(l, pt - 1.0, r, pb + 1.0), 0.0, rgba(BAND_SOFT, 1.0));
    pen.fill(rect(l, pt, r, pb), 0.0, rgba(PAPER, 1.0));
    // 紙の内側の線 (上下に2、右に1)
    pen.fill(rect(l, pt + 1.0, r, pt + 3.0), 0.0, rgba(PAPER_LINE, 1.0));
    pen.fill(rect(l, pb - 3.0, r, pb - 1.0), 0.0, rgba(PAPER_LINE, 1.0));
    pen.fill(rect(r - 1.0, pt + 1.0, r, pb - 1.0), 0.0, rgba(PAPER_LINE, 1.0));
    // 軸
    rod(pen, 0.0, 0.0, ROD_L, h, 8.0);
    rod(pen, r, 1.0, w, h - 1.0, 4.5);
    // 紐: 右の軸の真ん中から右へ回って垂れ、先に房
    let cy = h / 2.0;
    let pts: Vec<(f32, f32)> = (0..=16)
        .map(|i| {
            let u = i as f32 / 16.0;
            let (x0, y0, x1, y1, x2, y2, x3, y3) = (w - 2.0, cy, w + 12.0, cy + 2.0, w + 17.0, cy + 18.0, w + 15.0, cy + 36.0);
            let v = 1.0 - u;
            (
                v * v * v * x0 + 3.0 * v * v * u * x1 + 3.0 * v * u * u * x2 + u * u * u * x3,
                v * v * v * y0 + 3.0 * v * v * u * y1 + 3.0 * v * u * u * y2 + u * u * u * y3,
            )
        })
        .collect();
    let factory = unsafe { pen.rt.GetFactory() };
    if let Ok(f) = factory {
        pen.polyline(&pts, 2.0, rgba(CORD, 1.0), &f);
    }
    unsafe {
        if let Ok(br) = pen.rt.CreateSolidColorBrush(&rgba(CORD, 1.0), None) {
            pen.rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: w + 14.5, y: cy + 38.0 }, radiusX: 2.8, radiusY: 4.0 }, &br);
        }
    }
}

/// 軸1本: 丸い端の棒、上に穴の開いた口、下は暗い。
fn rod(pen: &Pen, l: f32, t: f32, r: f32, b: f32, rx: f32) {
    let cx = (l + r) / 2.0;
    pen.fill(rect(l, t, r, b), 4.0, rgba(ROD_EDGE, 1.0));
    pen.fill(rect(l + 1.0, t + 1.0, r - 1.0, b - 1.0), 3.5, rgba(ROD, 1.0));
    pen.fill(rect(l + 1.0, b - 6.0, r - 1.0, b - 1.0), 3.0, rgba(ROD_EDGE, 1.0));
    unsafe {
        let el = |x: f32, y: f32, ax: f32, ay: f32, c: u32| {
            if let Ok(br) = pen.rt.CreateSolidColorBrush(&rgba(c, 1.0), None) {
                pen.rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x, y }, radiusX: ax, radiusY: ay }, &br);
            }
        };
        el(cx, t + 4.0, rx - 0.5, 3.5, ROD_EDGE);
        el(cx, t + 4.0, rx - 1.5, 2.6, ROD_TOP);
        el(cx, t + 4.0, (rx * 0.3).max(1.5), 1.0, ROD_HOLE);
    }
}

/// 左の軸のつまみ (巻く・開く)。
fn knob(pen: &Pen, f: &Fonts, t: f32, b: f32, label: [&str; 2], hot: bool) -> windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F {
    let r = rect(3.0, t, 16.0, b);
    pen.fill(rect(2.0, t - 1.0, 17.0, b + 1.0), 3.5, rgba(0x534a25, 1.0));
    pen.fill(r, 3.0, rgba(if hot { 0xfffaf0 } else { KNOB }, 1.0));
    pen.stroke_w(rect(r.left + 0.5, r.top + 0.5, r.right - 0.5, r.bottom - 0.5), 2.5, rgba(KNOB_EDGE, 1.0), 1.0);
    let cy = (t + b) / 2.0;
    pen.text_center(label[0], &f.knob, rect(r.left, cy - 15.0, r.right, cy - 1.0), rgba(KNOB_INK, 1.0));
    pen.text_center(label[1], &f.knob, rect(r.left, cy - 1.0, r.right, cy + 13.0), rgba(KNOB_INK, 1.0));
    r
}

/// 🍅 (ポモドーロのボタン)。Mac版の絵文字に似せて、赤い実・光・緑のへたを描く。
fn tomato(pen: &Pen, cx: f32, cy: f32) {
    // 止まっている時は、設定の「巻物モニターにポモドーロを表示する」がオンの時だけ出す (Mac版と同じく時間は出さない)
    if crate::pomodoro::status().is_none() && !crate::settings::bool_of("pomo_show", true) {
        return;
    }
    // 休憩中は 🍅 の代わりに ☕ (Mac版と同じ)
    if matches!(crate::pomodoro::status(), Some((_, _, _, _, p)) if p != crate::pomodoro::Phase::Focus) {
        if let Some((l, w, h)) = pen.layout("☕", &pen.f.desc, 100.0) {
            pen.draw(&l, cx - w / 2.0, cy - h / 2.0, rgba(0x6b4a2b, 1.0));
        }
        return;
    }
    unsafe {
        let el = |x: f32, y: f32, ax: f32, ay: f32, c: u32, a: f32| {
            if let Ok(br) = pen.rt.CreateSolidColorBrush(&rgba(c, a), None) {
                pen.rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x, y }, radiusX: ax, radiusY: ay }, &br);
            }
        };
        el(cx, cy + 0.8, 6.4, 5.6, 0xb02e19, 1.0);
        el(cx - 0.3, cy + 0.4, 5.9, 5.1, 0xe9592c, 1.0);
        el(cx - 1.6, cy - 1.2, 3.0, 2.2, 0xef9262, 0.9);
        el(cx - 2.2, cy - 1.8, 1.1, 0.8, 0xfff0e0, 0.9);
        el(cx, cy - 4.6, 3.2, 1.3, 0x566625, 1.0);
        el(cx + 0.4, cy - 5.6, 0.8, 1.4, 0x4a5a20, 1.0);
    }
}

/// 縦の真ん中をcyに合わせて書く。
fn text_mid(pen: &Pen, s: &str, f: &IDWriteTextFormat, x: f32, cy: f32, max_w: f32, c: u32) -> f32 {
    let Some((l, w, h)) = pen.layout(s, f, max_w) else { return 0.0 };
    pen.draw(&l, x, cy - h / 2.0, rgba(c, 1.0));
    w
}

/// 直した所の知らせ (巻いた形で流す文)。打ったままの読み → 直した変換
fn fix_line(ty: &Typing) -> Option<String> {
    ty.fix.as_ref().map(|f| format!("{} → {}", f.typed, f.now))
}

/// 打ったままの読みを描く。打ち間違えた字 (marks) だけ薄い赤の地に赤い字で目立たせる。描き終えた右端を返す
fn text_fix(pen: &Pen, s: &str, marks: &[(usize, usize)], f: &IDWriteTextFormat, x: f32, cy: f32, max_w: f32, c: u32) -> f32 {
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    let mut left = x;
    while i < chars.len() && left - x < max_w {
        let red = marks.iter().any(|&(a, b)| i >= a && i < b);
        let mut j = i + 1;
        while j < chars.len() && marks.iter().any(|&(a, b)| j >= a && j < b) == red {
            j += 1;
        }
        let seg: String = chars[i..j].iter().collect();
        let Some((l, w, h)) = pen.layout(&seg, f, max_w - (left - x)) else { return left };
        if red {
            pen.fill(rect(left - 2.0, cy - h / 2.0 - 1.0, left + w + 2.0, cy + h / 2.0 + 1.0), 3.0, rgba(FIX_RED, 0.16));
        }
        pen.draw(&l, left, cy - h / 2.0, rgba(if red { FIX_RED } else { c }, 1.0));
        left += w + if red { 2.0 } else { 0.0 };
        i = j;
    }
    left
}

/// ポモドーロの残り時間と、終えた集中の数 (● 終えた・○ まだ)。右端をrightに合わせて書き、左端を返す。
fn pomo_text(pen: &Pen, f: &Fonts, right: f32, cy: f32) -> Option<f32> {
    // 止まっている時は、設定の「巻物モニターにポモドーロを表示する」がオンの時だけ集中の長さを出す
    let (rem, done, sets, paused, _) = crate::pomodoro::status()?;
    let rem = rem.max(0);
    let dots: String = (0..sets).map(|i| if i < done { '●' } else { '○' }).collect();
    // 一時停止中は時間の前に ‖ (Mac版と同じ)
    let s = format!("{}{}:{:02} {}", if paused { "‖ " } else { "" }, rem / 60, rem % 60, dots);
    let (l, tw, th) = pen.layout(&s, &f.pomo, 400.0)?;
    pen.draw(&l, right - tw, cy - th / 2.0, rgba(0xa0521f, 1.0));
    Some(right - tw)
}

/// チップス (ついなちゃんの教え) の数。
fn tip_len() -> usize {
    let tsuina = crate::settings::bool_of("tsuina_tips", true);
    let d = crate::shared::data();
    let n = if tsuina { d.tips_tsuina.len() } else { d.tips.len() };
    if n == 0 { crate::tips::all_tips().len() } else { n }
}

/// 次に出すチップスの番号。前と同じにはしない。
fn next_chip(prev: usize) -> usize {
    let n = tip_len();
    if n <= 1 {
        return 0;
    }
    let v = (rand64() >> 33) as usize % n;
    let v = if v == prev % n { (v + 1) % n } else { v };
    crate::diag(&format!("maki chip {v} of {n}"));
    v
}

/// 小さな乱数 (xorshift64*)。種は起動ごとに時刻から作る。
fn rand64() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEED: AtomicU64 = AtomicU64::new(0);
    let mut s = SEED.load(Ordering::Relaxed);
    if s == 0 {
        s = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9e37_79b9_7f4a_7c15)
            | 1;
    }
    s ^= s >> 12;
    s ^= s << 25;
    s ^= s >> 27;
    SEED.store(s, Ordering::Relaxed);
    s.wrapping_mul(0x2545_f491_4f6c_dd1d)
}

fn tip_text(i: usize) -> String {
    // Mac版: ついなちゃん表示なら「ついなちゃんの教え」＋関西弁のチップス、オフなら普通のチップス
    let tsuina = crate::settings::bool_of("tsuina_tips", true);
    let d = crate::shared::data();
    let list: Vec<String> = if tsuina { d.tips_tsuina.clone() } else { d.tips.clone() };
    let list = if list.is_empty() { crate::tips::all_tips().iter().map(|s| s.to_string()).collect() } else { list };
    let t = list.get(i % list.len().max(1)).cloned().unwrap_or_default().replace('\n', " ");
    if tsuina {
        format!("ついなちゃんの教え　{t}")
    } else {
        t
    }
}

fn paint(st: &Maki, pen: &Pen, w: f32, h: f32, hits: &mut Hits<Hit>) {
    let f = &st.fonts;
    hits.add(rect(0.0, 0.0, w, h), Hit::Body);
    if st.rolled {
        scroll_frame(pen, w, h, 3.0);
        // 「開く」ボタン (設定でオフなら出さない)
        if crate::settings::bool_of("maki_open_button", true) {
            knob(pen, f, 17.0, 82.0, ["開", "く"], st.hover == Some(Hit::Knob));
            hits.add(rect(0.0, 0.0, ROD_L, h), Hit::Knob);
        }
        // 閉じた時の打鍵数
        if st.typing.strokes > 0 && crate::settings::bool_of("maki_strokes_rolled", false) {
            let s = format!("{}打鍵", st.typing.strokes);
            if let Some((l, tw, th)) = pen.layout(&s, &f.tiny, 200.0) {
                pen.draw(&l, 309.0 - tw, 80.0 - th / 2.0, rgba(INK_SOFT, 1.0));
            }
        }
        // 🍅 (右上)
        let tx = pomo_text(pen, f, 309.0, 27.0).map(|l| l - 9.0).unwrap_or(319.0);
        tomato(pen, tx, 27.0);
        hits.add(rect(tx - 7.0, 20.0, w - ROD_R - 2.0, 34.0), Hit::Tomato);
        // こつ・知らせを流す
        let line = st.said.clone().or_else(|| fix_line(&st.typing)).unwrap_or_else(|| if crate::settings::bool_of("chips", true) { tip_text(st.chip) } else { String::new() });
        let (cl, cr) = (ROD_L + 4.0, w - ROD_R - 4.0);
        unsafe {
            pen.rt.PushAxisAlignedClip(&rect(cl, INSET + 10.0, cr, h - INSET - 10.0), D2D1_ANTIALIAS_MODE_ALIASED);
        }
        text_mid(pen, &line, &f.ticker, ROD_L + 10.0 - st.scroll.max(0.0), 56.0, 20000.0, INK_SOFT);
        unsafe {
            pen.rt.PopAxisAlignedClip();
        }
        return;
    }
    scroll_frame(pen, w, h, 5.0);
    knob(pen, f, 22.0, 100.0, ["巻", "く"], st.hover == Some(Hit::Knob));
    hits.add(rect(0.0, 0.0, ROD_L, h), Hit::Knob);
    // 読み・変換した字・ローマ字 (知らせがあれば、真ん中の行に知らせ)
    let tx = 28.0;
    let max = 660.0;
    let ty = &st.typing;
    if let Some(s) = &st.said {
        text_mid(pen, s, &f.say, tx, 64.0, max, INK_SOFT);
    } else {
        if crate::settings::bool_of("maki_reading", true) {
            if let Some(fix) = &ty.fix {
                // 打ち間違えた字を目立たせ、矢印で直した語につなぐ
                let end = text_fix(pen, &fix.typed, &fix.marks, &f.reading, tx, 36.5, max, INK_SOFT);
                let rest = max - (end - tx);
                if rest > 40.0 {
                    let (aw, _) = pen.measure(" → ", &f.reading, rest);
                    text_mid(pen, " → ", &f.reading, end + 4.0, 36.5, rest, FIX_RED);
                    text_mid(pen, &fix.now, &f.reading, end + 4.0 + aw, 36.5, rest - aw - 4.0, INK);
                }
            } else {
                text_mid(pen, &ty.reading, &f.reading, tx, 36.5, max, INK_SOFT);
            }
        }
        if crate::settings::bool_of("maki_kanji", true) {
            text_mid(pen, &ty.text, &f.main, tx - 1.0, 63.0, max, INK);
        }
    }
    if crate::settings::bool_of("maki_alpha", true) {
        match ty.fix.as_ref().filter(|x| !x.fixed_keys.is_empty()) {
            // 打ったキーの打ち間違えた所を目立たせ、矢印で直したキーの並びにつなぐ (足したキーも目立たせる)
            Some(fx) => {
                let end = text_fix(pen, &fx.keys, &fx.key_marks, &f.small, tx, 91.0, max, INK_SOFT);
                let rest = max - (end - tx);
                if rest > 40.0 {
                    let (aw, _) = pen.measure(" → ", &f.small, rest);
                    text_mid(pen, " → ", &f.small, end + 4.0, 91.0, rest, FIX_RED);
                    let _ = text_fix(pen, &fx.fixed_keys, &fx.fixed_key_marks, &f.small, end + 4.0 + aw, 91.0, rest - aw - 4.0, INK);
                }
            }
            None => {
                text_mid(pen, &ty.romaji, &f.small, tx, 91.0, max, INK_SOFT);
            }
        }
    }
    // 🍅 と打鍵の数
    // ポモドーロが動いていれば「24:58 ○○○○」を右寄せにして、🍅 をその左に置く (Mac版と同じ)
    let tx = pomo_text(pen, f, 699.0, 35.5).map(|l| l - 10.5).unwrap_or(694.0);
    tomato(pen, tx, 35.5);
    hits.add(rect(tx - 7.0, 29.0, 701.0, 43.0), Hit::Tomato);
    if ty.strokes > 0 && crate::settings::bool_of("maki_strokes", true) {
        let s = format!("{}打鍵", ty.strokes);
        if let Some((l, tw, th)) = pen.layout(&s, &f.tiny, 200.0) {
            pen.draw(&l, 699.0 - tw, 90.5 - th / 2.0, rgba(INK_SOFT, 1.0));
        }
    }
    // 道具のボタン: 白い角丸、下に1の影
    for (i, (label, _, _, _, row)) in BUTTONS.iter().enumerate() {
        let Some((l, r)) = button_span(i) else { continue };
        let t = BTN_TOP + BTN_PITCH * *row as f32;
        let br = rect(l + 1.0, t, r - 1.0, t + BTN_H);
        let hov = st.hover == Some(Hit::Button(i));
        pen.fill(rect(br.left - 0.5, br.top - 0.5, br.right + 0.5, br.bottom + 1.5), 6.0, rgba(0x5e5124, 0.22));
        pen.fill(br, 5.5, rgba(if hov { 0xf4f4f2 } else { 0xffffff }, 1.0));
        unsafe {
            pen.rt.PushAxisAlignedClip(&rect(br.left + 3.0, br.top, br.right - 3.0, br.bottom), D2D1_ANTIALIAS_MODE_ALIASED);
        }
        pen.text_center(label, &f.btn, rect(br.left, br.top, br.right, br.bottom - 0.5), rgba(BTN_INK, 1.0));
        unsafe {
            pen.rt.PopAxisAlignedClip();
        }
        hits.add(br, Hit::Button(i));
    }
}

fn timer(id: usize, ms: u32) {
    MAKI.with(|m| {
        if let Some(st) = m.borrow().as_ref() {
            unsafe {
                SetTimer(st.hwnd, id, ms, None);
            }
        }
    });
}

fn kill(id: usize) {
    MAKI.with(|m| {
        if let Some(st) = m.borrow().as_ref() {
            unsafe {
                let _ = KillTimer(st.hwnd, id);
            }
        }
    });
}

fn with<R>(f: impl FnOnce(&mut Maki) -> R) -> Option<R> {
    MAKI.with(|m| m.borrow_mut().as_mut().map(f))
}

/// 出す (出ていなければ、文字の下に置いて開く音)。
fn show(rolled: bool) {
    let shown = is_visible();
    with(|s| {
        s.rolled = rolled;
        s.closed = false;
        s.anim = None;
        if !shown {
            s.at = place(s.hwnd, rolled);
            s.scroll = -60.0;
        }
    });
    if rolled {
        timer(TIMER_TICK, 30);
    }
    with(|s| ui::show_float(s.hwnd));
    redraw();
    if !shown {
        only_one();
        if !rolled {
            // 登場は巻いた形から開く (音と動きを揃える)。
            // 左端は「開いた形が画面に収まる位置」のまま。巻いた形を置き直すと
            // 右端に寄って、開く途中で画面からはみ出す。
            with(|s| {
                s.rolled = true;
                s.anim = None;
            });
            redraw();
            animate_to(false);
            crate::diag(&format!("maki show rolled={rolled} was_shown={shown} entrance"));
            return;
        }
        play_cue(crate::sound::Cue::Unroll);
    }
    crate::diag(&format!("maki show rolled={rolled} was_shown={shown}"));
}

/// 画面の巻物を1つにする。ほかの版の巻物が出ていれば消し、この後に出てきたら自分が消える (後から出た方を残す)。
fn only_one() {
    if !crate::host::in_host() {
        return;
    }
    let now = crate::makiremote::other_makis();
    if !now.is_empty() {
        crate::makiremote::hide_others();
    }
    with(|s| s.others = now);
    timer(TIMER_OTHER, 200);
}

/// 開く・巻くの間を、窓の幅と高さを変えてつなぐ。
fn animate_to(target_rolled: bool) {
    play_cue(if target_rolled { crate::sound::Cue::Rollup } else { crate::sound::Cue::Unroll });
    let Some(hwnd) = with(|s| s.hwnd) else { return };
    with(|s| {
        let mut to_at = place(hwnd, target_rolled);
        // 左端は動かさない。ただし開く時は「開いた形が画面に収まる左端」に合わせる
        // (巻いた位置のままだと、開いた幅が右端からはみ出す)。
        // 開く時は左端をそのままにして広げ、右端が画面の端に届いたら広がる分だけ左へ滑らせる (geometry)。
        // 先に左端を動かすと、巻いた形のまま横に飛んで見える
        let from_at = s.at;
        if target_rolled {
            to_at.0 = s.at.0;
        }
        s.anim = Some(Anim {
            start: std::time::Instant::now(),
            from_at,
            to_at,
            opening: !target_rolled,
            dpi: ui::dpi_of(hwnd),
        });
        crate::diag(&format!("maki anim start opening={} from=({}, {}) to=({}, {})", !target_rolled, from_at.0, from_at.1, to_at.0, to_at.1));
        // 途中は開いた形を描き、窓の幅で切り取る (Mac版と同じ見え方)
        s.rolled = false;
        s.scroll = -60.0;
        s.hits = Hits::default();
        s.hover = None;
    });
    kill(TIMER_TICK);
    kill(TIMER_LATCH);
    timer(TIMER_ANIM, 30);
    redraw();
}

/// Ctrlを2回: 出ていなければ巻いた形で出し、巻いた形なら開き、開いていれば消す。
pub fn toggle() {
    if crate::makiremote::on() {
        crate::makiremote::call("toggle", &[]);
        return;
    }
    if is_visible() {
        if with(|s| s.rolled).unwrap_or(false) {
            animate_to(false);
        } else {
            hide();
        }
        return;
    }
    if !ensure() {
        return;
    }
    with(|s| {
        s.auto = false;
        s.said = None;
        s.chip = next_chip(s.chip);
    });
    show(true);
    if !crate::settings::bool_of("maki_keep", false) {
        timer(TIMER_LATCH, latch_ms());
    }
    crate::diag("maki toggle visible=true");
}

/// 消す。Mac版と同じく「消える音」(Poof) を鳴らす。
/// 利用者が閉じた時は、変換が終わるまで出し直さない。
pub fn hide() {
    if crate::makiremote::on() {
        crate::makiremote::call("hide", &[]);
        return;
    }
    hide_with(true);
}

/// 時が来て消す (打ち終わった・少し経った)。次に打てばまた出る。
fn hide_auto() {
    // 打っている間は消さない (本家は変換が終わるまで出したまま)。
    // 変換が終われば monitor が猶予をはかって、その時に消す。
    if crate::makiremote::composing() {
        timer(TIMER_LATCH, latch_ms());
        return;
    }
    hide_with(false);
}

fn hide_with(closed: bool) {
    let was = is_visible();
    let spot = frame().map(|r| ((r.left + r.right) / 2, (r.top + r.bottom) / 2));
    hide_quiet();
    if let Some((x, y)) = spot {
        crate::smoke::puff(x, y);
    }
    with(|s| s.closed = closed);
    if was {
        play_cue(crate::sound::Cue::Poof);
    }
    crate::diag(&format!("maki hide visible=false closed={closed}"));
}

fn hide_quiet() {
    MAKI.with(|m| {
        if let Some(st) = m.borrow().as_ref() {
            unsafe {
                for t in [TIMER_LATCH, TIMER_TICK, TIMER_ANIM, TIMER_OTHER] {
                    let _ = KillTimer(st.hwnd, t);
                }
                ui::hide_float(st.hwnd);
            }
        }
    });
    with(|s| {
        s.auto = false;
        s.said = None;
        s.hover = None;
        s.grace = false;
        s.anim = None;
    });
}

pub fn is_visible() -> bool {
    if crate::makiremote::on() {
        return crate::makiremote::query().maki_visible;
    }
    MAKI.with(|m| m.borrow().as_ref().map(|s| unsafe { IsWindowVisible(s.hwnd).as_bool() }).unwrap_or(false))
}

#[allow(dead_code)]
pub fn destroy() {
    // 本体の巻物は、アプリが入力をやめても残す
    if crate::makiremote::on() {
        return;
    }
    MAKI.with(|m| {
        if let Some(st) = m.borrow_mut().take() {
            unsafe {
                let _ = DestroyWindow(st.hwnd);
            }
        }
    });
}

/// ポモドーロを始めた時: 巻物が出ていなければ開いた形で出す (Mac版と同じ)。
pub fn show_idle() {
    if crate::makiremote::on() {
        crate::makiremote::call("show_idle", &[]);
        return;
    }
    if !ensure() {
        return;
    }
    if is_visible() {
        redraw();
        return;
    }
    with(|s| {
        s.auto = false;
        s.said = None;
    });
    show(false);
    if !crate::settings::bool_of("maki_keep", false) {
        timer(TIMER_LATCH, latch_ms());
    }
}

/// 設定が変わった時に描き直す。
pub fn reload_settings() {
    if crate::makiremote::on() {
        crate::makiremote::call("reload", &[]);
        return;
    }
    if is_visible() {
        redraw();
    }
}

/// 知らせを出す (校正・ポモドーロなど)。巻物が出ていなければ、巻いた形で少しの間だけ出す。
pub fn notify(text: &str) {
    if crate::makiremote::on() {
        crate::makiremote::call("notify", &[text]);
        return;
    }
    append_history(text);
    crate::diag(&format!("maki notify [{}]", text));
    if !ensure() {
        return;
    }
    let shown = is_visible();
    with(|s| {
        s.said = Some(text.replace('\n', "　"));
        s.scroll = -60.0;
    });
    if shown {
        redraw();
        return;
    }
    with(|s| s.auto = false);
    show(true);
    timer(TIMER_LATCH, latch_ms());
}

/// ボタンの結果などを、出ている巻物に書く (出ていなければ知らせとして出す)。
pub fn say(text: &str) {
    if crate::makiremote::on() {
        crate::makiremote::call("say", &[text]);
        return;
    }
    if !is_visible() {
        append_history(text);
        crate::toast::show(text);
        return;
    }
    crate::diag(&format!("maki say [{}]", text));
    with(|s| {
        s.said = Some(text.to_string());
        s.scroll = -60.0;
    });
    redraw();
}

/// 巻物モニター: 打っている文を出す。打ち始めたら文字の下に出し、空になったら消す。
pub fn monitor(view: &tzk_core::View) {
    if crate::makiremote::on() {
        let n = view.strokes.to_string();
        let mk = |m: &[(usize, usize)]| m.iter().map(|(a, b)| format!("{a}-{b}")).collect::<Vec<_>>().join(",");
        let e = tzk_core::compose::Fix::default();
        let f = view.fix.as_ref().unwrap_or(&e);
        let (fm, km, fkm) = (mk(&f.marks), mk(&f.key_marks), mk(&f.fixed_key_marks));
        crate::makiremote::call("monitor", &[&view.reading, &view.text, &view.romaji, &n, &f.typed, &f.was, &fm, &f.keys, &km, &f.fixed_keys, &fkm]);
        return;
    }
    if !crate::settings::bool_of("maki_monitor", true) {
        return;
    }
    // パスワード入力中は隠す (設定でオンの時)
    if crate::settings::bool_of("maki_secure", false) && ui::focus_is_password() {
        if is_visible() {
            hide_quiet();
        }
        return;
    }
    if view.text.is_empty() {
        // 変換が終わった。閉じた状態も解いて、次に打てばまた出す。
        // Mac版と同じく、ここで自動では消さない (自分で閉じるまで残す)。
        with(|s| s.closed = false);
        kill(TIMER_LATCH);
        if is_visible() {
            with(|s| s.typing = Typing::default());
            redraw();
        }
        return;
    }
    if !ensure() {
        return;
    }
    let next = Typing { reading: view.reading.clone(), text: view.text.clone(), romaji: view.romaji.clone(), strokes: view.strokes, fix: view.fix.clone() };
    let shown = is_visible();
    if !shown && with(|s| s.closed).unwrap_or(false) {
        // 利用者が「巻物を消す」で閉じた。変換が終わるまで出し直さない。
        // 打っている文だけ覚えておく (次に出した時に正しい形にする)。
        with(|s| {
            s.said = None;
            s.typing = next;
        });
        return;
    }
    let changed = with(|s| {
        s.said = None;
        s.grace = false;
        let c = s.typing != next;
        s.typing = next;
        if !shown {
            s.auto = true;
        }
        c
    })
    .unwrap_or(false);
    kill(TIMER_LATCH);
    if !shown {
        show(ROLLED.with(|r| r.get()));
    } else {
        follow_monitor();
        if changed {
            redraw();
        }
    }
}

/// 入力欄が巻物と別のモニターに移ったら、巻物もその入力欄の下へ置き直す (Windows版だけ。
/// Mac版は出た時にしか置き場所を決めず、別の画面の入力欄に移っても元の画面に残る)。
fn follow_monitor() {
    use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MonitorFromWindow, MONITOR_DEFAULTTONULL, MONITOR_DEFAULTTONEAREST};
    if crate::settings::bool_of("maki_center", false) {
        return;
    }
    let Some(a) = crate::makiremote::anchor() else { return };
    let Some((hwnd, busy)) = with(|s| (s.hwnd, s.anim.is_some())) else { return };
    if busy {
        return;
    }
    let (caret_mon, maki_mon) = unsafe { (MonitorFromPoint(POINT { x: a.left, y: a.bottom }, MONITOR_DEFAULTTONULL), MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST)) };
    if caret_mon.is_invalid() || caret_mon == maki_mon {
        return;
    }
    crate::diag("maki follow: caret moved to another monitor");
    with(|s| s.at = place(s.hwnd, s.rolled));
    redraw();
}

/// 打っている文を消した (別の欄へ移った時など)。
pub fn monitor_clear() {
    monitor(&tzk_core::View::default());
}

fn press(h: Hit) {
    match h {
        Hit::Knob => {
            let target_rolled = !with(|s| s.rolled).unwrap_or(false);
            animate_to(target_rolled);
        }
        Hit::Tomato => {
            play_cue(crate::sound::Cue::Click);
            crate::pomodoro::toggle();
        }
        Hit::Button(i) => {
            let act = BUTTONS[i].1;
            crate::diag(&format!("maki action={act}"));
            play_cue(crate::sound::Cue::Click);
            match act {
                "設定" => crate::makiremote::action("設定"),
                "単語の登録" => crate::makiremote::action("単語登録"),
                "消す" => hide(),
                a => crate::makiremote::action(a),
            }
        }
        Hit::Body => {}
    }
}

/// 試験用: 開いた形 (1) か巻いた形 (0) で出す。
pub fn test_expand(on: bool) {
    if !ensure() {
        return;
    }
    with(|s| {
        s.typing = Typing { reading: "きょう".into(), text: "経".into(), romaji: "kyou".into(), strokes: 4, fix: None };
    });
    show(!on);
}

/// 試験用: 直した所を見せる。
pub fn test_fix() {
    if !ensure() {
        return;
    }
    with(|s| {
        s.typing = Typing {
            reading: "こにちは".into(),
            text: "こんにちは".into(),
            romaji: "konitiha".into(),
            strokes: 8,
            fix: Some(tzk_core::compose::Fix {
                typed: "こにちは".into(),
                marks: vec![(1, 2)],
                was: "小日は".into(),
                now: "こんにちは".into(),
                keys: "konitiha".into(),
                key_marks: Vec::new(),
                fixed_keys: "konnitiha".into(),
                fixed_key_marks: vec![(2, 3)],
            }),
        };
    });
    show(false);
}

/// 試験用: 巻く・開くのアニメーションを動かす。
pub fn test_animate(rolled: bool) {
    if !ensure() {
        return;
    }
    animate_to(rolled);
}

/// 試験用: 道具のボタンを押す。
pub fn test_tool(i: usize) {
    press(Hit::Button(i.min(BUTTONS.len() - 1)));
}

/// 試験用: ウィンドウに実際のマウスの押しを送る (DIPの位置)。当たり判定を通す。
pub fn test_click(x: f32, y: f32) {
    let Some(hwnd) = with(|s| s.hwnd) else { return };
    let d = ui::dpi_of(hwnd);
    let cx = ((x + ui::SHADOW) * d) as i32;
    let cy = ((y + ui::SHADOW) * d) as i32;
    let lp = LPARAM(((cx & 0xffff) | (cy << 16)) as isize);
    unsafe {
        PostMessageW(hwnd, WM_LBUTTONDOWN, WPARAM(1), lp);
        PostMessageW(hwnd, WM_LBUTTONUP, WPARAM(0), lp);
    }
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEMOVE => {
            ui::track_leave(hwnd);
            let (x, y) = ui::float_mouse(hwnd, lp);
            // 掴んで動かしている
            let dragging = with(|s| {
                let (p0, at0) = s.grab?;
                let p = ui::cursor();
                let (dx, dy) = (p.x - p0.x, p.y - p0.y);
                if !s.moved && dx.abs() + dy.abs() < 4 {
                    return Some(false);
                }
                s.moved = true;
                s.at = (at0.0 + dx, at0.1 + dy);
                Some(true)
            })
            .flatten();
            if let Some(m) = dragging {
                if m {
                    redraw();
                }
                return LRESULT(0);
            }
            let changed = with(|s| {
                let h = s.hits.at(x, y).filter(|h| *h != Hit::Body);
                let changed = s.hover != h;
                s.hover = h;
                changed
            })
            .unwrap_or(false);
            // マウスを乗せている間は消さない
            let _ = KillTimer(hwnd, TIMER_LATCH);
            if changed {
                redraw();
            }
            LRESULT(0)
        }
        ui::WM_MOUSELEAVE => {
            with(|s| s.hover = None);
            let (auto, grace) = with(|s| (s.auto, s.grace)).unwrap_or((true, false));
            if (grace || !auto) && !crate::settings::bool_of("maki_keep", false) {
                SetTimer(hwnd, TIMER_LATCH, if grace { grace_ms() } else { latch_ms() }, None);
            }
            redraw();
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let p = ui::cursor();
            with(|s| {
                s.grab = Some((p, s.at));
                s.moved = false;
            });
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetCapture(hwnd);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();
            let grab = with(|s| (s.grab.take(), std::mem::take(&mut s.moved), s.at, s.rolled)).unwrap_or((None, false, (0, 0), false));
            if let (Some(_), true, at, rolled) = grab {
                // 動かした分を、決まった位置からのずれとして覚える
                let (dx, dy) = (crate::settings::int_of("maki_offset_x", 0), crate::settings::int_of("maki_offset_y", 0));
                let base = place(hwnd, rolled);
                let d = ui::dpi_of(hwnd);
                crate::settings::set("maki_offset_x", &(dx + ((at.0 - base.0) as f32 / d) as i64).to_string());
                crate::settings::set("maki_offset_y", &(dy + ((at.1 - base.1) as f32 / d) as i64).to_string());
                return LRESULT(0);
            }
            let (x, y) = ui::float_mouse(hwnd, lp);
            if let Some(h) = with(|s| s.hits.at(x, y)).flatten() {
                press(h);
            }
            LRESULT(0)
        }
        WM_TIMER => {
            match wp.0 {
                TIMER_LATCH => {
                    let _ = KillTimer(hwnd, TIMER_LATCH);
                    hide_auto();
                }
                TIMER_TICK => {
                    // 巻いた形: こつ・知らせを右から左へ流す。流れきったら次のこつ
                    let go = with(|s| {
                        if !s.rolled {
                            return false;
                        }
                        let text = s.said.clone().or_else(|| fix_line(&s.typing)).unwrap_or_else(|| tip_text(s.chip));
                        let room = ROLL_W - ROD_L - ROD_R - 20.0;
                        let w = text.chars().map(|c| if c.is_ascii() { 7.0 } else { 13.0 }).sum::<f32>();
                        if w <= room {
                            s.scroll = -60.0;
                            return false;
                        }
                        s.scroll += 1.0;
                        if s.scroll > w + 40.0 {
                            s.scroll = -room;
                            if s.said.is_none() {
                                s.chip = next_chip(s.chip);
                            }
                        }
                        true
                    })
                    .unwrap_or(false);
                    if go {
                        redraw();
                    } else {
                        let _ = KillTimer(hwnd, TIMER_TICK);
                    }
                }
                TIMER_ANIM => {
                    let done = with(|s| {
                        let Some(a) = &s.anim else { return true };
                        if a.start.elapsed().as_secs_f32() < ANIM_ALL_S {
                            return false;
                        }
                        let rolled = !a.opening;
                        let to_at = a.to_at;
                        s.anim = None;
                        s.rolled = rolled;
                        s.at = to_at;
                        ROLLED.with(|r| r.set(rolled));
                        true
                    })
                    .unwrap_or(true);
                    if done {
                        let _ = KillTimer(hwnd, TIMER_ANIM);
                        if with(|s| s.rolled).unwrap_or(false) {
                            timer(TIMER_TICK, 30);
                        }
                    }
                    redraw();
                }
                TIMER_OTHER => {
                    let now = crate::makiremote::other_makis();
                    let newer = with(|s| {
                        s.others.retain(|h| now.contains(h));
                        now.iter().any(|h| !s.others.contains(h))
                    });
                    if newer.unwrap_or(false) {
                        hide_with(false);
                    }
                }
                _ => {
                    let _ = KillTimer(hwnd, wp.0);
                }
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// 出ている巻物の矩形 (画面の物理画素、軸と紐を含む)。出ていなければNone。
pub fn frame() -> Option<windows::Win32::Foundation::RECT> {
    if crate::makiremote::on() {
        return crate::makiremote::query().frame;
    }
    if !is_visible() {
        return None;
    }
    with(|s| {
        let (w, h, at, _) = geometry(s);
        let d = ui::dpi_of(s.hwnd);
        windows::Win32::Foundation::RECT { left: at.0, top: at.1, right: at.0 + ((w + CORD_W) * d) as i32, bottom: at.1 + (h * d) as i32 }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_progress_follows_mac() {
        let cases = [
            (0.0, 0.0, 0.0, 0.0),
            (0.05, 0.137, 0.0, 0.0),
            (0.15, 0.467, 0.0, 0.455),
            (0.40, 1.0, 0.117, 0.955),
            (0.55, 1.0, 1.0, 1.0),
        ];
        for (t, r, l, h) in cases {
            let (a, b, c) = open_progress(t);
            assert!((a - r).abs() < 1e-4 && (b - l).abs() < 1e-4 && (c - h).abs() < 1e-4, "t={t}: {a} {b} {c}");
        }
        assert_eq!(open_progress(9.0), (1.0, 1.0, 1.0));
    }
}



