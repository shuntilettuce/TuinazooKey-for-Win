//! クリップボードの履歴の一覧。選ぶと、打っていた所に貼り付ける。
//!
//! 見た目は、絵文字・手書き・とらのまきのウィンドウにそろえる。巻物と同じく、常駐の本体が1つだけ描く (履歴を読み書きするのは本体だけ)。フォーカスを取らないので、
//! キーは打っているアプリのDLLが受けて本体へ送る (makiremote)。試験の間はアプリの中で動かす。

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::{Duration, Instant};
use tzk_core::clips::{Clip, Kind};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Imaging::IWICBitmap;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::ui::{self, rect, rgba, Hits, Pen};
use crate::{clips, makiremote};

pub const CLASS: PCWSTR = w!("TzkClipWindow");
/// コマンドの名前 (入力メニュー・道具の一覧・キーで共通)
pub const NAME: &str = "クリップボードの履歴";
/// 本体から、打っているアプリに貼り付けのキーを送ってもらう時の名前
pub const PASTE: &str = "貼り付けのキー";

const W: f32 = 400.0;
const HEAD: f32 = 45.0;
const ROW: f32 = 40.0;
const ROWS: usize = 8;
/// 一覧の白い面 (手書きの面と同じ余白と縁)
const L: f32 = 14.0;
const R: f32 = W - L;
const BOTTOM: f32 = HEAD + ROW * ROWS as f32 + 2.0;
const H: f32 = BOTTOM + 28.0;
const INK: u32 = 0x242424;
const GRAY: u32 = 0x7f7f7f;
const BLUE: u32 = 0x2f7ff6;
/// 固定した物の★ (とらのまきの「★よく使う」と同じ色)
const STAR: u32 = 0xd35018;

const WM_REFRESH: u32 = WM_APP + 0x41;
const T_WATCH: usize = 1;
const T_PASTE: usize = 2;
const T_CLEAR: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hit {
    Close,
    Clear,
    TurnOn,
    Row(usize),
    Paste,
    Pin,
    Delete,
    /// 見本のカード
    Card,
}

struct Panel {
    hwnd: HWND,
    gfx: crate::candwin::Gfx,
    fonts: ui::Fonts,
    title_f: IDWriteTextFormat,
    star_f: IDWriteTextFormat,
    btn_f: IDWriteTextFormat,
    row_f: IDWriteTextFormat,
    small_f: IDWriteTextFormat,
    body_f: IDWriteTextFormat,
    on: bool,
    items: Vec<Clip>,
    thumbs: HashMap<i64, Option<IWICBitmap>>,
    sel: usize,
    scroll: usize,
    /// 選んでいる物の見本を出しているか、とその絵
    open: bool,
    big: Option<(i64, Option<IWICBitmap>)>,
    /// 「固定以外を消す」を1度押した後か
    sure: bool,
    hover: Option<Hit>,
    hits: Hits<Hit>,
    pos: (i32, i32),
    /// 貼り付け先と、開いた時刻
    target: HWND,
    since: Instant,
    tries: u32,
}

thread_local! {
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
    /// このスレッドから開いたか (アプリの側。キーを打つたびにウィンドウを探さないため)
    static ASKED: Cell<bool> = const { Cell::new(false) };
}

/// 本体の一覧のウィンドウ (記録のスレッドから知らせるため)
static HOST_HWND: AtomicIsize = AtomicIsize::new(0);

fn panel<R>(f: impl FnOnce(&mut Panel) -> R) -> Option<R> {
    PANEL.with(|p| p.borrow_mut().as_mut().map(f))
}

// ------------------------------------------------------------------ 打っているアプリの側

/// 開く (開いていれば閉じる)。
pub fn toggle() {
    if makiremote::on() {
        ASKED.set(makiremote::call("clip_toggle", &[]).is_some());
    } else {
        toggle_here();
    }
}

/// 一覧が出ているか。
pub fn is_open() -> bool {
    if !makiremote::on() {
        return visible();
    }
    // ほかのアプリを押した時などは本体が閉じるので、出ているかは画面を見て確かめる
    if ASKED.get() && !shown_somewhere() {
        ASKED.set(false);
    }
    ASKED.get()
}

fn shown_somewhere() -> bool {
    let mut at = HWND::default();
    unsafe {
        while let Ok(h) = FindWindowExW(None, at, CLASS, None) {
            if h.is_invalid() {
                break;
            }
            if IsWindowVisible(h).as_bool() {
                return true;
            }
            at = h;
        }
    }
    false
}

/// 一覧が使うキーか。ほかのキーを打ったら一覧を閉じ、キーはそのまま使う。
pub fn uses(vk: u32) -> bool {
    matches!(VIRTUAL_KEY(vk as u16), VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT | VK_PRIOR | VK_NEXT | VK_HOME | VK_END | VK_RETURN | VK_ESCAPE | VK_DELETE | VK_APPS) || (0x31..=0x39).contains(&vk)
}

pub fn key(vk: u32) {
    if makiremote::on() {
        makiremote::call("clip_key", &[&vk.to_string()]);
    } else {
        key_here(vk);
    }
}

pub fn hide() {
    if makiremote::on() {
        ASKED.set(false);
        makiremote::call("clip_hide", &[]);
    } else {
        hide_here();
    }
}

// ------------------------------------------------------------------ 描く側

fn visible() -> bool {
    panel(|p| unsafe { IsWindowVisible(p.hwnd).as_bool() }).unwrap_or(false)
}

fn ensure() -> Option<()> {
    if PANEL.with(|p| p.borrow().is_some()) {
        return Some(());
    }
    ui::register(CLASS, Some(proc_), false);
    let gfx = crate::candwin::Gfx::new()?;
    let f = |size: f32, bold: bool| ui::text_format(&gfx.dw, size, bold);
    let body_f = f(12.0, false)?;
    unsafe {
        let _ = body_f.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
    }
    let p = Panel {
        hwnd: ui::create_float(CLASS)?,
        fonts: ui::fonts(&gfx.dw)?,
        title_f: f(13.0, true)?,
        star_f: f(14.0, false)?,
        btn_f: f(11.0, false)?,
        row_f: f(12.5, false)?,
        small_f: f(10.0, false)?,
        body_f,
        gfx,
        on: false,
        items: Vec::new(),
        thumbs: HashMap::new(),
        sel: 0,
        scroll: 0,
        open: false,
        big: None,
        sure: false,
        hover: None,
        hits: Hits::default(),
        pos: (0, 0),
        target: HWND::default(),
        since: Instant::now(),
        tries: 0,
    };
    if crate::host::in_host() {
        HOST_HWND.store(p.hwnd.0 as isize, Ordering::SeqCst);
    }
    PANEL.with(|s| *s.borrow_mut() = Some(p));
    Some(())
}

/// 履歴が変わった時に、出ていれば読み直す (どのスレッドからでも)。
pub fn refresh() {
    let h = HOST_HWND.load(Ordering::SeqCst);
    if h != 0 {
        unsafe {
            let _ = PostMessageW(HWND(h as _), WM_REFRESH, WPARAM(0), LPARAM(0));
        }
    }
}

fn reload(p: &mut Panel) {
    let was = p.items.get(p.sel).map(|c| c.id);
    p.on = clips::on();
    p.items = if p.on { clips::shown() } else { Vec::new() };
    // 選んでいた物が残っていれば、それを選んだままにする
    p.sel = was.and_then(|id| p.items.iter().position(|c| c.id == id)).unwrap_or(p.sel).min(p.items.len().saturating_sub(1));
    p.open &= !p.items.is_empty();
    follow(p);
}

fn follow(p: &mut Panel) {
    p.scroll = p.scroll.clamp((p.sel + 1).saturating_sub(ROWS), p.sel).min(p.items.len().saturating_sub(ROWS));
}

pub fn toggle_here() {
    if visible() {
        hide_here();
        return;
    }
    if ensure().is_none() {
        return;
    }
    let near = makiremote::anchor();
    panel(|p| {
        (p.sel, p.scroll, p.open, p.sure, p.hover) = (0, 0, false, false, None);
        p.items.clear();
        reload(p);
        let d = ui::dpi_of(p.hwnd);
        let (pw, ph) = ((W * d) as i32, (H * d) as i32);
        let at = near.map_or_else(ui::cursor, |r| POINT { x: r.left, y: r.bottom });
        let wa = ui::work_area(at);
        let gap = (8.0 * d) as i32;
        let mut y = at.y + gap;
        if y + ph > wa.bottom {
            // 下に入らなければ、文字の上に
            y = near.map_or(at.y, |r| r.top) - ph - gap;
        }
        p.pos = (at.x.min(wa.right - pw - gap).max(wa.left + gap), y.min(wa.bottom - ph - gap).max(wa.top + gap));
        p.target = unsafe { GetForegroundWindow() };
        p.since = Instant::now();
        ui::show_float(p.hwnd);
        if !ui::test_mode() {
            unsafe {
                SetTimer(p.hwnd, T_WATCH, 60, None);
            }
        }
    });
    redraw();
}

pub fn hide_here() {
    panel(|p| {
        unsafe {
            let _ = KillTimer(p.hwnd, T_WATCH);
            let _ = KillTimer(p.hwnd, T_CLEAR);
        }
        ui::hide_float(p.hwnd);
        p.items.clear();
        p.thumbs.clear();
        p.big = None;
    });
}

pub fn destroy() {
    if let Some(p) = PANEL.with(|p| p.borrow_mut().take()) {
        unsafe {
            let _ = DestroyWindow(p.hwnd);
        }
    }
}

/// ほかのウィンドウに移ったか、一覧の外を押したら閉じる (フォーカスを持たないので、自分で見る)。
fn watch() {
    let close = panel(|p| unsafe {
        let fg = GetForegroundWindow();
        if fg != p.target && p.since.elapsed() < Duration::from_millis(500) {
            // 入力メニューから開いた直後は、前のウィンドウに戻るところ
            p.target = fg;
        }
        let pressed = [VK_LBUTTON, VK_RBUTTON].iter().any(|k| GetAsyncKeyState(k.0 as i32) < 0);
        let mut r = RECT::default();
        let _ = GetWindowRect(p.hwnd, &mut r);
        let c = ui::cursor();
        let inside = c.x >= r.left && c.x < r.right && c.y >= r.top && c.y < r.bottom;
        // 巻物の「コピー履歴」を押した時は、押し終わりで閉じる (ここで閉じると、また開いてしまう)
        let mut name = [0u16; 32];
        let n = GetClassNameW(WindowFromPoint(c), &mut name) as usize;
        let inside = inside || name[..n] == *crate::maki::CLASS.as_wide();
        fg != p.target || pressed && !inside && p.since.elapsed() > Duration::from_millis(300)
    });
    if close == Some(true) {
        hide_here();
    }
}

fn redraw() {
    panel(|p| {
        // 見えている分の絵だけを読む
        for c in p.items.iter().skip(p.scroll).take(ROWS).filter(|c| c.kind != Kind::Text) {
            // まだ絵が無い物は覚えない (後から付く)
            if !c.thumb.is_empty() {
                p.thumbs.entry(c.id).or_insert_with(|| clips::thumb(c));
            }
        }
        if let Some(c) = p.items.get(p.sel).filter(|_| p.open) {
            if p.big.as_ref().is_none_or(|(id, _)| *id != c.id) {
                p.big = Some((c.id, clips::preview(c)));
            }
        }
        let mut hits = Hits::default();
        let s = &*p;
        ui::float_with(s.hwnd, &s.gfx, &s.fonts, s.pos.0, s.pos.1, W, H, false, |pen| paint(s, pen, &mut hits));
        p.hits = hits;
    });
}

/// 絵を枠に収める。fillなら枠を埋めて余りを切り、でなければ全体が入る大きさにする。
fn picture(pen: &Pen, b: &IWICBitmap, r: D2D_RECT_F, fill: bool) {
    unsafe {
        let Ok(d) = pen.rt.CreateBitmapFromWicBitmap(b, None) else { return };
        let s = d.GetSize();
        if s.width <= 0.0 || s.height <= 0.0 {
            return;
        }
        let (rw, rh) = (r.right - r.left, r.bottom - r.top);
        let (kx, ky) = (rw / s.width, rh / s.height);
        let (to, from) = if fill {
            let k = kx.max(ky);
            let (w, h) = (rw / k, rh / k);
            let (x, y) = ((s.width - w) / 2.0, (s.height - h) / 2.0);
            (r, rect(x, y, x + w, y + h))
        } else {
            let k = kx.min(ky).min(1.0);
            let (w, h) = (s.width * k, s.height * k);
            let (x, y) = (r.left + (rw - w) / 2.0, r.top + (rh - h) / 2.0);
            (rect(x, y, x + w, y + h), rect(0.0, 0.0, s.width, s.height))
        };
        pen.rt.DrawBitmap(&d, Some(&to), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, Some(&from));
    }
}

/// 一覧の白い面。
fn sheet(pen: &Pen) {
    pen.fill(rect(L, HEAD, R, BOTTOM), 0.0, rgba(0xd9d9d9, 1.0));
    pen.fill(rect(L + 1.0, HEAD + 1.0, R - 1.0, BOTTOM - 1.0), 0.0, rgba(0xffffff, 1.0));
}

fn paint(p: &Panel, pen: &Pen, hits: &mut Hits<Hit>) {
    ui::mac_panel(pen, W, H);
    if let Some((l, _, th)) = pen.layout(NAME, &p.title_f, 220.0) {
        pen.draw(&l, L, 22.0 - th / 2.0, rgba(INK, 1.0));
    }
    let mut button = |label: &str, r: D2D_RECT_F, h: Hit| {
        ui::mac_button(pen, &p.btn_f, label, r, p.hover == Some(h), true);
        hits.add(r, h);
    };
    button("閉じる", rect(R - 52.0, 13.0, R, 33.0), Hit::Close);
    if p.on && !p.open && p.items.iter().any(|c| !c.pinned) {
        let label = if p.sure { "もう一度押すと消えます" } else { "固定以外を消す" };
        button(label, rect(R - 192.0, 13.0, R - 70.0, 33.0), Hit::Clear);
    }
    sheet(pen);
    if !p.on {
        for (i, s) in ["コピーした文・画像・ファイルを50件まで残し、", "ここから選んで貼り付けられます。", "このPCの中だけに残し、外へは送りません。"].iter().enumerate() {
            let y = HEAD + 86.0 + 22.0 * i as f32;
            pen.text_center(s, &p.row_f, rect(L, y, R, y + 22.0), rgba(INK, 1.0));
        }
        let y = HEAD + 168.0;
        button("履歴を残す", rect(W / 2.0 - 50.0, y, W / 2.0 + 50.0, y + 22.0), Hit::TurnOn);
        return;
    }
    if p.items.is_empty() {
        pen.text_center("まだ履歴がありません。コピーした物がここに残ります", &p.btn_f, rect(L, HEAD + 30.0, R, HEAD + 50.0), rgba(GRAY, 1.0));
        return;
    }
    if let Some(c) = p.items.get(p.sel).filter(|_| p.open) {
        return card(p, c, pen, hits);
    }
    for (i, c) in p.items.iter().enumerate().skip(p.scroll).take(ROWS) {
        let y = HEAD + 1.0 + ROW * (i - p.scroll) as f32;
        let r = rect(L + 1.0, y, R - 1.0, y + ROW);
        let inner = rect(r.left + 3.0, r.top + 2.0, r.right - 3.0, r.bottom - 2.0);
        if i == p.sel {
            pen.fill(inner, 5.0, rgba(BLUE, 1.0));
            pen.fill(rect(inner.left + 2.0, inner.top + 2.0, inner.right - 2.0, inner.bottom - 2.0), 4.0, rgba(0xffffff, 1.0));
        } else if p.hover == Some(Hit::Row(i)) {
            pen.fill(inner, 5.0, rgba(0x000000, 0.08));
        }
        if i < 9 {
            pen.text_center(&(i + 1).to_string(), &p.btn_f, rect(r.left + 6.0, y, r.left + 26.0, y + ROW), rgba(GRAY, 1.0));
        }
        let mut x = r.left + 32.0;
        if c.kind != Kind::Text {
            let t = rect(x, y + 5.0, x + 30.0, y + ROW - 5.0);
            match p.thumbs.get(&c.id).and_then(|b| b.as_ref()) {
                Some(b) => picture(pen, b, t, c.kind != Kind::Files),
                None => pen.fill(t, 4.0, rgba(0x000000, 0.08)),
            }
            if c.kind == Kind::Video {
                play_mark(pen, t);
            }
            x = t.right + 9.0;
        }
        let right = r.right - 14.0 - if c.pinned { 20.0 } else { 0.0 };
        let (_, th) = pen.measure("あ", &p.row_f, 40.0);
        pen.text_clip(&c.label(), &p.row_f, x, y + (ROW - th) / 2.0, right - x, rgba(INK, 1.0));
        if c.pinned {
            pen.text_center("★", &p.star_f, rect(r.right - 32.0, y, r.right - 10.0, y + ROW), rgba(STAR, 1.0));
        }
        hits.add(r, Hit::Row(i));
    }
    pen.scrollbar(R - 7.0, HEAD + 3.0, BOTTOM - HEAD - 6.0, p.scroll as f32 * ROW, p.items.len() as f32 * ROW);
    foot(p, pen, "クリックかEnter・数字で貼り付け　右クリックか→で固定と消去");
}

fn foot(p: &Panel, pen: &Pen, s: &str) {
    pen.text(s, &p.small_f, L, BOTTOM + 7.0, R - L, rgba(GRAY, 1.0));
}

fn play_mark(pen: &Pen, t: D2D_RECT_F) {
    let (x, y) = ((t.left + t.right) / 2.0, (t.top + t.bottom) / 2.0);
    pen.circle(x, y, 9.0, rgba(0x000000, 0.65));
    // 右向きの三角を、縦の線を並べて描く
    for i in 0..7 {
        let h = 4.0 - i as f32 * 4.0 / 7.0;
        pen.fill(rect(x - 2.5 + i as f32, y - h, x - 1.4 + i as f32, y + h), 0.0, rgba(0xffffff, 1.0));
    }
}

/// 選んでいる物の見本と、貼り付け・固定・消去。一覧の代わりに出す。
fn card(p: &Panel, c: &Clip, pen: &Pen, hits: &mut Hits<Hit>) {
    let r = rect(L, HEAD, R, BOTTOM);
    // 白い面の外を押したら、一覧に戻る
    hits.add(r, Hit::Card);
    let area = rect(r.left + 12.0, r.top + 12.0, r.right - 12.0, r.bottom - 48.0);
    unsafe {
        pen.rt.PushAxisAlignedClip(&area, D2D1_ANTIALIAS_MODE_ALIASED);
    }
    if c.kind == Kind::Text {
        let head: String = c.text.chars().take(2000).collect();
        pen.text(&head, &p.body_f, area.left, area.top, area.right - area.left, rgba(INK, 1.0));
    } else {
        let name = match c.kind {
            Kind::Image => String::new(),
            _ => c.paths.join("\n"),
        };
        let (_, th) = if name.is_empty() { (0.0, 0.0) } else { pen.measure(&name, &p.small_f, area.right - area.left) };
        let top = area.bottom - th.min(60.0);
        pen.text(&name, &p.small_f, area.left, top, area.right - area.left, rgba(GRAY, 1.0));
        if let Some(b) = p.big.as_ref().filter(|(id, _)| *id == c.id).and_then(|(_, b)| b.as_ref()) {
            picture(pen, b, rect(area.left, area.top, area.right, top - if name.is_empty() { 0.0 } else { 6.0 }), false);
        }
    }
    unsafe {
        pen.rt.PopAxisAlignedClip();
    }
    let y = r.bottom - 34.0;
    let mut x = r.left + 12.0;
    for (label, w, h) in [("貼り付け", 84.0, Hit::Paste), (if c.pinned { "固定を外す" } else { "固定" }, 84.0, Hit::Pin), ("消去", 64.0, Hit::Delete)] {
        let b = rect(x, y, x + w, y + 22.0);
        ui::mac_button(pen, &p.btn_f, label, b, p.hover == Some(h), true);
        hits.add(b, h);
        x += w + 10.0;
    }
    foot(p, pen, "Enterで貼り付け　Escか←で一覧に戻る");
}

// ------------------------------------------------------------------ 操作

fn act(h: Hit) {
    let id = panel(|p| p.items.get(p.sel).map(|c| c.id)).flatten();
    match h {
        Hit::Close => return hide_here(),
        Hit::Card => return,
        Hit::TurnOn => {
            crate::settings::set("clip_history", "1");
            panel(reload);
        }
        Hit::Clear => {
            // 押し間違えて全部消さないよう、2度押させる
            let sure = panel(|p| {
                unsafe {
                    SetTimer(p.hwnd, T_CLEAR, 4000, None);
                }
                std::mem::replace(&mut p.sure, true)
            });
            if sure == Some(true) {
                clips::clear(false);
                panel(|p| {
                    p.sure = false;
                    reload(p);
                });
            }
        }
        Hit::Row(i) => {
            panel(|p| p.sel = i);
            return paste();
        }
        Hit::Paste => return paste(),
        Hit::Pin => {
            id.map(clips::toggle_pin);
            panel(|p| {
                p.open = false;
                reload(p);
            });
        }
        Hit::Delete => {
            id.map(clips::remove);
            panel(|p| {
                p.open = false;
                reload(p);
            });
        }
    }
    redraw();
}

/// 一覧のキー。
pub fn key_here(vk: u32) {
    let Some((n, on, open)) = panel(|p| (p.items.len(), p.on, p.open)) else { return };
    let vkk = VIRTUAL_KEY(vk as u16);
    match vkk {
        VK_ESCAPE if !open => return hide_here(),
        VK_RETURN if !on => return act(Hit::TurnOn),
        _ if n == 0 => return,
        VK_RETURN => return paste(),
        VK_DELETE => return act(Hit::Delete),
        _ => {}
    }
    if (0x31..=0x39).contains(&vk) {
        let i = (vk - 0x31) as usize;
        if !open && i < n {
            act(Hit::Row(i));
        }
        return;
    }
    panel(|p| {
        match vkk {
            VK_ESCAPE | VK_LEFT => p.open = false,
            VK_RIGHT => p.open = true,
            VK_APPS => p.open = !p.open,
            VK_UP => p.sel = p.sel.saturating_sub(1),
            VK_DOWN => p.sel = (p.sel + 1).min(n - 1),
            VK_PRIOR => p.sel = p.sel.saturating_sub(ROWS),
            VK_NEXT => p.sel = (p.sel + ROWS).min(n - 1),
            VK_HOME => p.sel = 0,
            VK_END => p.sel = n - 1,
            _ => {}
        }
        follow(p);
    });
    redraw();
}

/// 選んでいる物をクリップボードに入れ直し、打っていた所に貼り付ける。
fn paste() {
    let Some((hwnd, Some(c))) = panel(|p| (p.hwnd, p.items.get(p.sel).cloned())) else { return };
    hide_here();
    if !clips::restore(hwnd, c.id) {
        crate::maki::say(if c.paths.is_empty() { "クリップボードを使えませんでした。もう一度試してね" } else { "元のファイルが見つかりませんでした" });
        return;
    }
    if ui::test_mode() {
        // 試験では、本物のキーを送らずに文を入れる
        crate::diag(&format!("CLIP paste {:?} {}", c.kind, c.label()));
        if c.kind == Kind::Text {
            crate::service::commit_replacing(&c.text);
        }
        return;
    }
    panel(|p| {
        p.tries = 0;
        unsafe {
            SetTimer(p.hwnd, T_PASTE, 30, None);
        }
    });
}

/// 貼り付けのキーを送る。押したままの修飾キーがあれば、離すまで少し待つ (Ctrl+Shift+Vなどになってしまう)。
fn paste_tick() {
    let ready = panel(|p| unsafe {
        p.tries += 1;
        let held = [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN].iter().any(|k| GetAsyncKeyState(k.0 as i32) < 0);
        if held && p.tries < 30 {
            return None;
        }
        let _ = KillTimer(p.hwnd, T_PASTE);
        // 待つ間にほかのウィンドウへ移っていたら送らない。クリップボードには入っている
        (!held && GetForegroundWindow() == p.target).then_some(p.target)
    });
    let Some(Some(target)) = ready else { return };
    // 管理者で動いているアプリには、本体からはキーを送れない。そのアプリの中から送ってもらう
    if crate::host::in_host() && elevated(target) {
        makiremote::action(PASTE);
    } else {
        send_paste();
    }
}

pub fn send_paste() {
    if ui::test_mode() {
        return;
    }
    let key = |vk: VIRTUAL_KEY, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: vk, wScan: unsafe { MapVirtualKeyW(vk.0 as u32, MAPVK_VK_TO_VSC) } as u16, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, time: 0, dwExtraInfo: 0 },
        },
    };
    let v = [key(VK_CONTROL, false), key(VK_V, false), key(VK_V, true), key(VK_CONTROL, true)];
    unsafe {
        SendInput(&v, std::mem::size_of::<INPUT>() as i32);
    }
}

/// そのウィンドウのアプリが、管理者で動いているか。調べられない時も管理者とみなす。
fn elevated(hwnd: HWND) -> bool {
    use windows::Win32::Security::*;
    use windows::Win32::System::Threading::*;
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return true };
        let mut tok = HANDLE::default();
        let opened = OpenProcessToken(h, TOKEN_QUERY, &mut tok).is_ok();
        let _ = CloseHandle(h);
        if !opened {
            return true;
        }
        let mut e = TOKEN_ELEVATION::default();
        let mut n = 0;
        let ok = GetTokenInformation(tok, TokenElevation, Some(&mut e as *mut _ as *mut _), std::mem::size_of::<TOKEN_ELEVATION>() as u32, &mut n).is_ok();
        let _ = CloseHandle(tok);
        !ok || e.TokenIsElevated != 0
    }
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEMOVE => {
            ui::track_leave(hwnd);
            let (x, y) = ui::float_mouse(hwnd, lp);
            let changed = panel(|p| {
                let h = p.hits.at(x, y).filter(|h| *h != Hit::Card);
                std::mem::replace(&mut p.hover, h) != h
            });
            if changed == Some(true) {
                redraw();
            }
            LRESULT(0)
        }
        ui::WM_MOUSELEAVE => {
            if panel(|p| p.hover.take().is_some()) == Some(true) {
                redraw();
            }
            LRESULT(0)
        }
        WM_LBUTTONUP | WM_RBUTTONUP => {
            let (x, y) = ui::float_mouse(hwnd, lp);
            let Some((hit, open)) = panel(|p| (p.hits.at(x, y), p.open)) else { return LRESULT(0) };
            match hit {
                Some(Hit::Row(i)) if msg == WM_RBUTTONUP => {
                    panel(|p| (p.sel, p.open) = (i, true));
                    redraw();
                }
                Some(h) if msg == WM_LBUTTONUP => act(h),
                None if open => {
                    panel(|p| p.open = false);
                    redraw();
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp.0 >> 16) & 0xffff) as i16;
            panel(|p| {
                if !p.open {
                    let max = p.items.len().saturating_sub(ROWS);
                    p.scroll = if delta < 0 { (p.scroll + 2).min(max) } else { p.scroll.saturating_sub(2) };
                    p.hover = None;
                }
            });
            redraw();
            LRESULT(0)
        }
        WM_TIMER => {
            match wp.0 {
                T_WATCH => watch(),
                T_PASTE => paste_tick(),
                T_CLEAR => {
                    let _ = KillTimer(hwnd, T_CLEAR);
                    panel(|p| p.sure = false);
                    redraw();
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_REFRESH => {
            if visible() {
                panel(reload);
                redraw();
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// 試験用: 「text 文」「image」「file 場所」で足す。「list」で一覧を記録に書く。「menu 番号」で見本を出す。
pub fn test(what: &str, arg: &str) {
    match what {
        "menu" => {
            panel(|p| (p.sel, p.open) = (arg.parse().unwrap_or(0).min(p.items.len().saturating_sub(1)), !p.items.is_empty()));
            redraw();
        }
        "press" => act(match arg {
            "pin" => Hit::Pin,
            "delete" => Hit::Delete,
            "clear" => Hit::Clear,
            "on" => Hit::TurnOn,
            _ => Hit::Close,
        }),
        "list" => {
            let v: Vec<String> = clips::shown().iter().map(|c| format!("{}{}", if c.pinned { "*" } else { "" }, c.label())).collect();
            crate::service::commit_replacing(&v.join("／"));
        }
        _ => {
            clips::test_add(what, arg);
            if visible() {
                panel(reload);
                redraw();
            }
        }
    }
}
