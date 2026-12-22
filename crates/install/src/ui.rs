//! 確認と進捗のダイアログ。Windowsの標準の部品 (BUTTON・Progress) だけで作る。
//!
//! 呼んだスレッドでそのまま動く (中でメッセージを回す)。TSFの側から呼ぶと、
//! アプリのウィンドウの前に出せる。

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::WindowsAndMessaging::*;

const CLASS: PCWSTR = w!("TuinazooKeyInstallDialog");
const PBM_SETPOS: u32 = 0x0402;
const PBM_SETRANGE32: u32 = 0x0406;

/// 閉じた (キャンセルした) 時の番号。
pub const CLOSED: usize = usize::MAX;

#[derive(Clone)]
pub struct Choice {
    pub label: &'static str,
    pub id: usize,
    pub default: bool,
}

/// 進捗。仕事をするスレッドから書き、ダイアログが読む。
pub struct Progress {
    done: AtomicU64,
    total: AtomicU64,
    label: Mutex<String>,
    /// 0: 途中 (中止できる)、1: 中止した、2: 切り替えに入った (もう中止できない)
    state: AtomicU8,
}

impl Progress {
    /// 仕事をする側で作る (tsfの更新ダイアログもこれを使う)。
    pub fn new() -> Progress {
        Progress { done: AtomicU64::new(0), total: AtomicU64::new(0), label: Mutex::new(String::new()), state: AtomicU8::new(0) }
    }
    pub fn set(&self, done: u64, total: u64) {
        self.done.store(done, Ordering::Relaxed);
        self.total.store(total, Ordering::Relaxed);
    }
    pub fn text(&self, s: &str) {
        if let Ok(mut g) = self.label.lock() {
            *g = s.to_string();
        }
    }
    pub fn cancelled(&self) -> bool {
        self.state.load(Ordering::SeqCst) == 1
    }
    pub fn done(&self) -> u64 {
        self.done.load(Ordering::Relaxed)
    }
    pub fn total(&self) -> u64 {
        self.total.load(Ordering::Relaxed)
    }
    /// 中止を頼む。もう切り替えに入っていたら効かない (cancelled() は false のまま)。
    pub fn cancel(&self) {
        let _ = self.state.compare_exchange(0, 1, Ordering::SeqCst, Ordering::SeqCst);
    }
    /// 中止されていたら Err。仕事の区切りごとに見る。
    pub fn check(&self) -> Result<(), String> {
        if self.cancelled() { Err("中止しました".into()) } else { Ok(()) }
    }
    /// 登録の切り替えやインストーラーの起動の直前に呼ぶ。中止されていたら Err、通ったら以後の中止は効かない。
    pub fn commit(&self) -> Result<(), String> {
        match self.state.compare_exchange(0, 2, Ordering::SeqCst, Ordering::SeqCst) {
            Err(1) => Err("中止しました".into()),
            _ => Ok(()),
        }
    }
    pub fn label(&self) -> String {
        self.label.lock().map(|g| g.clone()).unwrap_or_default()
    }
}

struct Dlg {
    hwnd: HWND,
    heading: String,
    body: String,
    choices: Vec<Choice>,
    picked: usize,
    dpi: u32,
    prog: Option<Arc<Progress>>,
    bar: HWND,
    finished: Arc<AtomicBool>,
    fonts: Vec<HFONT>,
}

thread_local! {
    static D: RefCell<Option<Dlg>> = const { RefCell::new(None) };
}

fn scale(dpi: u32) -> i32 {
    dpi as i32
}

unsafe fn make_font(dpi: u32, pt: i32, weight: i32) -> HFONT {
    let px = -(pt * dpi as i32 / 72);
    CreateFontW(
        px,
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        DEFAULT_CHARSET.0 as u32,
        OUT_DEFAULT_PRECIS.0 as u32,
        CLIP_DEFAULT_PRECIS.0 as u32,
        CLEARTYPE_QUALITY.0 as u32,
        DEFAULT_PITCH.0 as u32 | FF_DONTCARE.0 as u32,
        w!("Meiryo UI"),
    )
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// 折り返した時の高さ (画素)。
unsafe fn text_height(hdc: HDC, s: &str, font: HFONT, width: i32) -> i32 {
    let old = SelectObject(hdc, font);
    let mut t = wide(s);
    let mut r = RECT { left: 0, top: 0, right: width, bottom: 0 };
    DrawTextW(hdc, &mut t, &mut r, DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX);
    SelectObject(hdc, old);
    (r.bottom - r.top).max(0)
}

/// 確認のダイアログを出す。押されたボタンの id、閉じたら CLOSED。
pub fn choose(caption: &str, heading: &str, body: &str, choices: &[Choice]) -> usize {
    open(caption, heading, body, choices, None)
}

/// 仕事を別のスレッドで動かし、進捗を出しながら待つ。中止したら Err。
pub fn progress(caption: &str, heading: &str, body: &str, work: impl FnOnce(&Progress) -> Result<(), String> + Send + 'static) -> Result<(), String> {
    let p = Arc::new(Progress::new());
    let result: Arc<Mutex<Option<Result<(), String>>>> = Arc::new(Mutex::new(None));
    let finished = Arc::new(AtomicBool::new(false));
    let worker = {
        let (p, result, finished) = (p.clone(), result.clone(), finished.clone());
        std::thread::spawn(move || {
            let r = work(&p);
            if let Ok(mut g) = result.lock() {
                *g = Some(r);
            }
            finished.store(true, Ordering::SeqCst);
        })
    };
    let cancel = Choice { label: "中止", id: 2, default: false };
    let _picked = open(caption, heading, body, &[cancel], Some((p.clone(), result.clone(), finished)));
    if p.cancelled() {
        return Err("中止しました".into());
    }
    // 切り替えに入った後で閉じられた時は、終わるまで待って本当の結果を返す
    let _ = worker.join();
    result.lock().ok().and_then(|mut g| g.take()).unwrap_or_else(|| Err("終わりませんでした".into()))
}

fn open(caption: &str, heading: &str, body: &str, choices: &[Choice], prog: Option<(Arc<Progress>, Arc<Mutex<Option<Result<(), String>>>>, Arc<AtomicBool>)>) -> usize {
    unsafe {
        register();
        let dpi = GetDpiForSystem().max(96);
        let dc = GetDC(None);
        let hf = make_font(dpi, 16, 600);
        let bf = make_font(dpi, 10, 400);
        let width = 480 * dpi as i32 / 96;
        let inner = width - 48 * dpi as i32 / 96;
        let hh = text_height(dc, heading, hf, inner);
        let bh = text_height(dc, body, bf, inner);
        let pad = 24 * dpi as i32 / 96;
        let bar_gap = if prog.is_some() { 74 * dpi as i32 / 96 } else { 0 };
        let client_h = pad + hh + 10 * dpi as i32 / 96 + bh + bar_gap + 16 * dpi as i32 / 96 + 32 * dpi as i32 / 96 + pad;
        let _ = DeleteObject(hf);
        let _ = DeleteObject(bf);
        ReleaseDC(None, dc);

        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
        let mut rc = RECT { left: 0, top: 0, right: width, bottom: client_h };
        let _ = AdjustWindowRectEx(&mut rc, style, false, WS_EX_DLGMODALFRAME | WS_EX_TOPMOST);
        let (ww, wh) = (rc.right - rc.left, rc.bottom - rc.top);
        let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let (x, y) = ((sw - ww) / 2, (sh - wh) / 2);

        let (p, _result, finished) = match prog {
            Some((p, r, f)) => (Some(p), r, f),
            None => (None, Arc::new(Mutex::new(None)), Arc::new(AtomicBool::new(false))),
        };
        let dlg = Dlg {
            hwnd: HWND::default(),
            heading: heading.to_string(),
            body: body.to_string(),
            choices: choices.to_vec(),
            picked: CLOSED,
            dpi,
            prog: p,
            bar: HWND::default(),
            finished,
            fonts: Vec::new(),
        };
        D.with(|d| *d.borrow_mut() = Some(dlg));

        let inst = GetModuleHandleW(None).unwrap_or_default();
        let t = HSTRING::from(caption);
        let Ok(hwnd) = CreateWindowExW(WS_EX_DLGMODALFRAME | WS_EX_TOPMOST, CLASS, &t, style, x, y, ww, wh, None, None, inst, None) else {
            D.with(|d| *d.borrow_mut() = None);
            return CLOSED;
        };
        D.with(|d| {
            if let Some(x) = d.borrow_mut().as_mut() {
                x.hwnd = hwnd;
            }
        });
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);


        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if IsDialogMessageW(hwnd, &msg).as_bool() {
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let picked = D.with(|d| d.borrow_mut().take()).map(|x| x.picked).unwrap_or(CLOSED);
        picked
    }
}

fn register() {
    unsafe {
        let mut wc = WNDCLASSW {
            lpfnWndProc: Some(proc_),
            hInstance: GetModuleHandleW(None).unwrap_or_default().into(),
            lpszClassName: CLASS,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: CreateSolidBrush(COLORREF(0x00ffffff)).into(),
            ..Default::default()
        };
        wc.hIcon = LoadIconW(None, IDI_APPLICATION).unwrap_or_default();
        RegisterClassW(&wc);
    }
}

unsafe fn layout(d: &mut Dlg) {
    let dpi = d.dpi as i32;
    let pad = 24 * dpi / 96;
    let mut rc = RECT::default();
    let _ = GetClientRect(d.hwnd, &mut rc);
    let inner = rc.right - pad * 2;
    let dc = GetDC(d.hwnd);
    let hf = make_font(d.dpi, 16, 600);
    let bf = make_font(d.dpi, 10, 400);
    let hh = text_height(dc, &d.heading, hf, inner);
    let bh = text_height(dc, &d.body, bf, inner);
    ReleaseDC(d.hwnd, dc);
    let btn_h = 30 * dpi / 96;
    let btn_y = rc.bottom - pad - btn_h;
    let mut right = rc.right - pad;
    let mut hides = Vec::new();
    for (i, c) in d.choices.iter().enumerate() {
        let w = (c.label.chars().count() as i32 * 13 + 40).max(84) * dpi / 96;
        let style = WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(if c.default { BS_DEFPUSHBUTTON as u32 } else { BS_PUSHBUTTON as u32 });
        let id = if i == 0 || c.id != 2 { 1000 + i } else { 2 };
        let h = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("BUTTON"),
            &HSTRING::from(c.label),
            style,
            right - w,
            btn_y,
            w,
            btn_h,
            d.hwnd,
            HMENU(id as *mut core::ffi::c_void),
            GetModuleHandleW(None).unwrap_or_default(),
            None,
        )
        .unwrap_or_default();
        if !h.is_invalid() {
            let _ = SendMessageW(h, WM_SETFONT, WPARAM(make_font(d.dpi, 9, 400).0 as usize), LPARAM(1));
            hides.push(h);
        }
        right -= w + 8 * dpi / 96;
    }
    if d.prog.is_some() {
        let bar = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("msctls_progress32"),
            w!(""),
            WS_CHILD | WS_VISIBLE,
            pad,
            rc.bottom - pad - btn_h - 16 * dpi / 96 - 22 * dpi / 96,
            rc.right - pad * 2,
            10 * dpi / 96,
            d.hwnd,
            HMENU::default(),
            GetModuleHandleW(None).unwrap_or_default(),
            None,
        )
        .unwrap_or_default();
        if !bar.is_invalid() {
            let _ = SendMessageW(bar, PBM_SETRANGE32, WPARAM(0), LPARAM(1000));
            d.bar = bar;
        }
        let _ = SetTimer(d.hwnd, 1, 120, None);
    }
    let _ = (hh, bh);
    if let Some(c) = d.choices.iter().find(|c| c.default) {
        let _ = c;
    }
    d.fonts.push(hf);
    d.fonts.push(bf);
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_CREATE => {
            D.with(|d| {
                if let Some(x) = d.borrow_mut().as_mut() {
                    x.hwnd = hwnd;
                    layout(x);
                }
            });
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let _ = SetBkMode(hdc, TRANSPARENT);
            D.with(|d| {
                let mut g = d.borrow_mut();
                let Some(x) = g.as_mut() else { return };
                let dpi = x.dpi as i32;
                let pad = 24 * dpi / 96;
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                let inner = rc.right - pad * 2;
                let hf = make_font(x.dpi, 16, 600);
                let bf = make_font(x.dpi, 10, 400);
                let mut yy = pad;
                SetTextColor(hdc, COLORREF(0x00202020));
                SelectObject(hdc, hf);
                let mut h = wide(&x.heading);
                let mut r = RECT { left: pad, top: yy, right: rc.right - pad, bottom: yy };
                DrawTextW(hdc, &mut h, &mut r, DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX);
                let hh = r.bottom - r.top;
                r.bottom = yy + hh;
                DrawTextW(hdc, &mut h, &mut r, DT_WORDBREAK | DT_NOPREFIX);
                yy += hh + 10 * dpi / 96;
                SetTextColor(hdc, COLORREF(0x00505050));
                SelectObject(hdc, bf);
                let mut b = wide(&x.body);
                let mut r = RECT { left: pad, top: yy, right: inner + pad, bottom: yy };
                DrawTextW(hdc, &mut b, &mut r, DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX);
                let bh = r.bottom - r.top;
                r.bottom = yy + bh;
                DrawTextW(hdc, &mut b, &mut r, DT_WORDBREAK | DT_NOPREFIX);
                yy += bh + 12 * dpi / 96;
                if let Some(p) = x.prog.clone() {
                    SetTextColor(hdc, COLORREF(0x00707070));
                    let lab = p.label();
                    let lab = if lab.is_empty() { "準備しています...".to_string() } else { lab };
                    let mut v = wide(&lab);
                    let mut r = RECT { left: pad, top: yy, right: inner + pad, bottom: yy };
                    DrawTextW(hdc, &mut v, &mut r, DT_CALCRECT | DT_NOPREFIX | DT_END_ELLIPSIS);
                    let mut r = RECT { left: pad, top: yy, right: inner + pad, bottom: yy + 18 * dpi / 96 };
                    DrawTextW(hdc, &mut v, &mut r, DT_NOPREFIX | DT_END_ELLIPSIS);
                }
                let _ = DeleteObject(hf);
                let _ = DeleteObject(bf);
            });
            let _ = EndPaint(hwnd, &mut ps);
            LRESULT(0)
        }
        WM_TIMER => {
            let mut done = false;
            D.with(|d| {
                let mut g = d.borrow_mut();
                let Some(x) = g.as_mut() else { return };
                if wp.0 != 1 {
                    return;
                }
                let Some(p) = x.prog.clone() else { return };
                let total = p.total.load(Ordering::Relaxed);
                let done_n = p.done.load(Ordering::Relaxed);
                if !x.bar.is_invalid() {
                    let pos = if total == 0 { 30 } else { (done_n.min(total) * 1000 / total) as usize };
                    let _ = SendMessageW(x.bar, PBM_SETPOS, WPARAM(pos), LPARAM(0));
                }
                let _ = InvalidateRect(hwnd, None, false);
                done = x.finished.load(Ordering::SeqCst);
            });
            if done {
                let _ = KillTimer(hwnd, 1);
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = (wp.0 & 0xffff) as usize;
            let idx = id.wrapping_sub(1000);
            D.with(|d| {
                let mut g = d.borrow_mut();
                if let Some(x) = g.as_mut() {
                    // 進み具合の窓のボタンは中止だけ
                    if let Some(p) = x.prog.take() {
                        p.cancel();
                        x.picked = CLOSED;
                    } else if id == 2 {
                        x.picked = CLOSED;
                    } else if let Some(c) = x.choices.get(idx) {
                        x.picked = c.id;
                    }
                }
            });
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_CLOSE => {
            D.with(|d| {
                if let Some(p) = d.borrow_mut().as_mut().and_then(|x| x.prog.take()) {
                    p.cancel();
                }
            });
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            D.with(|d| {
                if let Some(x) = d.borrow_mut().as_mut() {
                    for f in x.fonts.drain(..) {
                        let _ = DeleteObject(f);
                    }
                }
            });
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// 使う側の小さな補助 (見つからない時の表示)。
pub fn error(title: &str, body: &str) {
    let _ = choose(title, title, body, &[Choice { label: "閉じる", id: 0, default: true }]);
}

/// `scale` を使わない警告を避ける。
pub fn _unused() {
    let _ = scale(96);
}







