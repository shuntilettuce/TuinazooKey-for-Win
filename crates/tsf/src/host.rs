//! 常駐の本体 (tuinazookey-host.exe)。辞書・モデル・学習を1つだけ持ち、各アプリのDLLから変換を頼まれる。
//!
//! つないできたDLL (アプリのスレッド) ごとに1本スレッドを立て、そのスレッドがComposerを1つ持つ。
//! エンジンと学習はsharedのものを皆で使う (鍵で順番に)。
//! 誰もつないでいない時間が続いたら終わる (次にDLLが起こす)。

use std::sync::atomic::{AtomicUsize, Ordering};
use tzk_core::compose::{Composer, Services};
use tzk_core::wire::{self, req, Reader, State, Writer};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::{ipc, shared};

static CONNS: AtomicUsize = AtomicUsize::new(0);
static IN_HOST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 常駐の本体のプロセスか (設定だけを出す --prefs は含まない)。
pub fn in_host() -> bool {
    IN_HOST.load(Ordering::Relaxed)
}

/// 巻物のつなぎも、つないでいる数に数える (巻物を使っている間は本体を終えない)。
pub fn conn_enter() {
    CONNS.fetch_add(1, Ordering::SeqCst);
}

pub fn conn_leave() {
    CONNS.fetch_sub(1, Ordering::SeqCst);
}

/// 本体の入口。戻らない。
pub fn run() -> ! {
    let name = ipc::pipe_name();
    // 1本目が作れなければ、もう本体がいる
    let Some(first) = ipc::create_server(&name, true) else {
        shared::log("host: already running");
        std::process::exit(0);
    };
    shared::log(&format!("host: start pid={} pipe={name}", std::process::id()));
    IN_HOST.store(true, Ordering::Relaxed);
    unsafe {
        // 巻物とポモドーロをこのプロセスで描く (画像・文字の描画と、画面ごとの倍率に要る)
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    crate::makiremote::host_init();
    tzk_install::cleanup_download();
    shared::warm_up();
    let raw = first.0 as isize;
    std::thread::spawn(move || listen(name, windows::Win32::Foundation::HANDLE(raw as _)));
    std::thread::spawn(idle_watch);
    // ウィンドウ (巻物など) を持つ時のためのメッセージの輪
    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    std::process::exit(0);
}

fn listen(name: String, first: windows::Win32::Foundation::HANDLE) {
    let mut next = Some(first);
    loop {
        let h = match next.take().or_else(|| ipc::create_server(&name, false)) {
            Some(h) => h,
            None => {
                std::thread::sleep(std::time::Duration::from_millis(200));
                continue;
            }
        };
        if !ipc::accept(h) {
            ipc::close_server(h);
            continue;
        }
        let raw = h.0 as isize;
        std::thread::spawn(move || {
            CONNS.fetch_add(1, Ordering::SeqCst);
            serve(windows::Win32::Foundation::HANDLE(raw as _));
            CONNS.fetch_sub(1, Ordering::SeqCst);
        });
    }
}

/// 誰もつないでいない時間が続いたら終わる。
fn idle_watch() {
    let limit = if crate::ui::test_mode() { 15 } else { 30 * 60 };
    let mut idle = 0u64;
    loop {
        std::thread::sleep(std::time::Duration::from_secs(1));
        if CONNS.load(Ordering::SeqCst) == 0 {
            idle += 1;
            if idle >= limit {
                shared::log("host: idle, exit");
                std::process::exit(0);
            }
        } else {
            idle = 0;
        }
    }
}

fn serve(h: windows::Win32::Foundation::HANDLE) {
    let mut comp = Composer::new();
    while let Some(msg) = ipc::server_read(h) {
        let Some(reply) = handle(&mut comp, &msg) else { break };
        if !ipc::server_write(h, &reply) {
            break;
        }
    }
    ipc::close_server(h);
}

fn handle(comp: &mut Composer, msg: &[u8]) -> Option<Vec<u8>> {
    let mut r = Reader::new(msg);
    let mut w = Writer::default();
    let kind = r.u8()?;
    if kind == req::HELLO {
        w.u32(wire::PROTO);
        return Some(w.0);
    }
    crate::settings::refresh_now();
    let ret = match kind {
        req::KEY => {
            let (key, m, left, right) = (r.key()?, r.mods()?, r.str()?, r.str()?);
            with_svc(comp, &left, &right, |c, svc| c.key(key, m, svc))
        }
        req::EXTRA => {
            let (english, left, right) = (r.bool()?, r.str()?, r.str()?);
            with_svc(comp, &left, &right, |c, svc| c.extra(english, svc))
        }
        req::RECONVERT => {
            let (reading, left, right) = (r.str()?, r.str()?, r.str()?);
            with_svc(comp, &left, &right, |c, svc| c.reconvert(&reading, svc));
            true
        }
        req::RESET => {
            comp.reset();
            true
        }
        req::INSERT_TEXT => {
            let (text, left, right) = (r.str()?, r.str()?, r.str()?);
            with_svc(comp, &left, &right, |c, svc| c.insert_text(&text, svc));
            true
        }
        _ => return None,
    };
    let cfg = shared::config();
    let st = State { ret, commit: comp.take_commit(), last_reading: comp.last_reading().to_string(), empty: comp.is_empty(), converting: comp.is_converting(), view: comp.view(&cfg) };
    st.write(&mut w);
    Some(w.0)
}

fn with_svc<R>(comp: &mut Composer, left: &str, right: &str, f: impl FnOnce(&mut Composer, &mut Services) -> R) -> R {
    let cfg = shared::config();
    let table = shared::table();
    let data = shared::data();
    let mut hist = shared::history().lock().unwrap_or_else(|p| p.into_inner());
    let user = shared::user_words_cached();
    shared::with_engine_wait(|engine| {
        shared::with_zenz(cfg.zenz && engine.is_some(), |zenz| {
            let mut svc = Services { engine, data, hist: &mut hist, table: &table, cfg: &cfg, user: &user, left, right, typed: None, zenz };
            f(comp, &mut svc)
        })
    })
}

static PREFS_PROCESS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 設定だけを出している本体か。
pub fn is_prefs_process() -> bool {
    PREFS_PROCESS.load(Ordering::Relaxed)
}

/// `--prefs`: 設定のウィンドウだけを出し、閉じたら終わる。もう開いていれば、それを前に出して終わる。
pub fn run_prefs() -> ! {
    use windows::core::w;
    unsafe {
        if let Ok(h) = FindWindowW(w!("TuinazookeyPrefs"), None) {
            if !h.is_invalid() {
                let _ = ShowWindow(h, SW_RESTORE);
                let _ = SetForegroundWindow(h);
                std::process::exit(0);
            }
        }
    }
    PREFS_PROCESS.store(true, Ordering::Relaxed);
    shared::log(&format!("host: prefs pid={}", std::process::id()));
    unsafe {
        // アプリの中で開く時はアプリが済ませている COM の準備 (画像・文字の描画に要る)
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    crate::prefs::toggle();
    shared::log(&format!("host: prefs open={}", crate::prefs::is_open()));
    // 1日1回の更新の確認 (shunti IMEと同じく、設定の窓を開いた時に)
    crate::update::start();
    unsafe {
        // 設定から開いた窓 (ユーザ辞書・入力テーブルなど) がすべて閉じるまで回す
        let _ = SetTimer(None, 0, 500, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
            if !crate::prefs::is_open() && !any_window_shown() {
                break;
            }
        }
    }
    std::process::exit(0);
}

fn any_window_shown() -> bool {
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows::Win32::System::Threading::GetCurrentThreadId;
    unsafe extern "system" fn f(h: HWND, l: LPARAM) -> BOOL {
        if IsWindowVisible(h).as_bool() {
            *(l.0 as *mut bool) = true;
            return BOOL(0);
        }
        BOOL(1)
    }
    let mut seen = false;
    unsafe {
        let _ = EnumThreadWindows(GetCurrentThreadId(), Some(f), LPARAM(&mut seen as *mut bool as isize));
    }
    seen
}
