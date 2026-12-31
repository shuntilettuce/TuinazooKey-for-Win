//! 常駐の本体 (tuinazookey-host.exe)。辞書・モデル・学習を1つだけ持ち、各アプリのDLLから変換を頼まれる。
//!
//! つないできたDLL (アプリのスレッド) ごとに1本スレッドを立て、そのスレッドがComposerを1つ持つ。
//! エンジンと学習はsharedのものを皆で使う (鍵で順番に)。
//! 誰もつないでいない時間が続いたら終わる (次にDLLが起こす)。

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tzk_core::compose::{Composer, Key, Mods, Services, ZenzJob};
use tzk_core::wire::{self, req, Reader, State, Writer};
use tzk_core::Selected;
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
    for v in ipc::OLD_VERSIONS {
        std::thread::spawn(move || listen_old(v));
    }
    tzk_install::cleanup_download();
    std::thread::spawn(|| {
        // 更新プログラムの後片付けと重ならないよう、少し待つ
        std::thread::sleep(std::time::Duration::from_secs(20));
        for name in tzk_install::repair_registered(env!("CARGO_PKG_VERSION")) {
            shared::log(&format!("host: 登録が指すフォルダ {name} を今の版にした"));
        }
    });
    shared::warm_up();
    let raw = first.0 as isize;
    std::thread::spawn(move || listen(name, windows::Win32::Foundation::HANDLE(raw as _)));
    std::thread::spawn(idle_watch);
    crate::update::watch_in_host();
    crate::clips::host_init();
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

/// 前の版のDLLにも答える。更新の後も開いたままのアプリが、前の版の本体を別に起こさずに済む。
/// 前の版の本体が動いている間は名前を取れないので、終わるのを待つ。
fn listen_old(version: &str) {
    let name = ipc::pipe_name_of(version);
    let first = loop {
        if let Some(h) = ipc::create_server(&name, true) {
            break h;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    };
    shared::log(&format!("host: {version} のDLLにも答える"));
    let maki = crate::makiremote::pipe_of(&name);
    std::thread::spawn(move || crate::makiremote::host_listen(maki));
    listen(name, first);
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
            // 履歴を残している間は、いま入っている版の本体だけが残って見張る
            if idle >= limit && !(crate::clips::watching() && !crate::ui::test_mode() && ipc::is_installed()) {
                shared::log("host: idle, exit");
                std::process::exit(0);
            }
        } else {
            idle = 0;
        }
    }
}

/// 背景の zenz の選び直し1件。結果はスレッドが書き、REFINE が取りに来る。
struct RefineSlot<T> {
    generation: u64,
    cancel: Arc<AtomicBool>,
    done: Arc<Mutex<Option<Option<T>>>>,
}

/// REFINE を頼まれた時の状態。
#[derive(Clone, Debug, PartialEq)]
enum RefinePoll<T> {
    Running,
    Done(Option<T>),
    Stale,
}

impl<T> RefineSlot<T> {
    fn new(generation: u64) -> RefineSlot<T> {
        RefineSlot { generation, cancel: Arc::new(AtomicBool::new(false)), done: Arc::new(Mutex::new(None)) }
    }

    fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl<T: Clone> RefineSlot<T> {
    fn poll(&self, generation: u64) -> RefinePoll<T> {
        if self.generation != generation {
            return RefinePoll::Stale;
        }
        match &*self.done.lock().unwrap_or_else(|p| p.into_inner()) {
            None => RefinePoll::Running,
            Some(r) => RefinePoll::Done(r.clone()),
        }
    }
}

/// 走っている (か終わった) 選び直し1件と、その結果。
struct RefineRun<J, T> {
    job: J,
    slot: RefineSlot<T>,
}

impl<J, T> RefineRun<J, T> {
    fn new(job: J, slot: RefineSlot<T>) -> Self {
        RefineRun { job, slot }
    }

    fn cancel(&self) {
        self.slot.cancel();
    }
}

/// REFINE が来た時の進み方。
#[derive(Debug, PartialEq)]
enum RefineStep<J, T> {
    /// 新しく始める (前の物は古いので捨てた)
    Start,
    /// まだ背景の評価が終わっていない
    Running,
    /// 終わった (結果は None のこともある)
    Done(J, Option<T>),
}

/// REFINE 1回分の状態遷移。古い世代の結果は印を立てて捨てる。
fn refine_step<J, T: Clone>(run: &mut Option<RefineRun<J, T>>, generation: u64) -> RefineStep<J, T> {
    let Some(r) = run.take() else { return RefineStep::Start };
    match r.slot.poll(generation) {
        RefinePoll::Running => {
            *run = Some(r);
            RefineStep::Running
        }
        RefinePoll::Done(res) => RefineStep::Done(r.job, res),
        RefinePoll::Stale => {
            r.cancel();
            RefineStep::Start
        }
    }
}

struct Conn {
    /// つなぎの番号 (音声入力を始めた物を見分ける)
    id: u64,
    /// このつなぎで話す版 (HELLOで決める)
    proto: u32,
    comp: Composer,
    refine: Option<RefineRun<ZenzJob, Selected>>,
}

impl Default for Conn {
    fn default() -> Conn {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Conn { id: NEXT.fetch_add(1, Ordering::Relaxed), proto: wire::PROTO, comp: Composer::default(), refine: None }
    }
}

impl Conn {
    fn cancel_refine(&mut self) {
        if let Some(r) = self.refine.take() {
            r.cancel();
        }
    }
}

impl Drop for Conn {
    fn drop(&mut self) {
        crate::hearing::leave(self.id);
        self.cancel_refine();
    }
}

fn serve(h: windows::Win32::Foundation::HANDLE) {
    let mut conn = Conn::default();
    while let Some(msg) = ipc::server_read(h) {
        let Some(reply) = handle(&mut conn, &msg) else { break };
        if !ipc::server_write(h, &reply) {
            break;
        }
    }
    conn.cancel_refine();
    ipc::close_server(h);
}

/// 打鍵が zenz を使うか。ライブ変換の打鍵は使わない (止まったら REFINE で選び直す)。
fn key_needs_zenz(comp: &Composer, key: Key, m: Mods) -> bool {
    let cfg = shared::config();
    if !cfg.zenz {
        return false;
    }
    if !cfg.live || comp.is_converting() {
        return true;
    }
    // 字を足す・消す・確定するだけのキー以外は、変換を始めることがある
    !matches!(key, Key::Char(_) | Key::Backspace | Key::Delete | Key::Enter | Key::Escape | Key::Home | Key::End) || m.ctrl
}

fn handle(conn: &mut Conn, msg: &[u8]) -> Option<Vec<u8>> {
    let mut r = Reader::new(msg);
    let mut w = Writer::default();
    let kind = r.u8()?;
    if kind != req::REFINE && kind != req::VOICE {
        conn.cancel_refine();
    }
    if kind == req::HELLO {
        conn.proto = wire::agree(r.u32()?);
        shared::log(&format!("host: connected proto={}", conn.proto));
        w.u32(conn.proto);
        return Some(w.0);
    }
    crate::settings::refresh_now();
    let mut refine = 0u8;
    let ret = match kind {
        req::KEY => {
            let (key, m, left, right) = (r.key()?, r.mods()?, r.str()?, r.str()?);
            let cfg = shared::config();
            // 前の版のDLLはREFINEを頼まないので、前の版と同じく打鍵の中で選ばせる
            let can_refine = conn.proto >= 7;
            let use_zenz = if can_refine { key_needs_zenz(&conn.comp, key, m) } else { cfg.zenz };
            let zenz_defer = can_refine && cfg.zenz && cfg.live;
            let ret = with_svc(&mut conn.comp, &left, &right, use_zenz, zenz_defer, |c, svc| c.key(key, m, svc));
            if conn.comp.take_refine_wanted() {
                refine = 1;
            }
            ret
        }
        req::EXTRA => {
            let (english, left, right) = (r.bool()?, r.str()?, r.str()?);
            let z = shared::config().zenz;
            with_svc(&mut conn.comp, &left, &right, z, false, |c, svc| c.extra(english, svc))
        }
        req::RECONVERT => {
            let (reading, left, right) = (r.str()?, r.str()?, r.str()?);
            let z = shared::config().zenz;
            with_svc(&mut conn.comp, &left, &right, z, false, |c, svc| c.reconvert(&reading, svc));
            true
        }
        req::RESTORE => {
            let n = r.u32()?;
            let mut words = Vec::new();
            for _ in 0..n {
                words.push((r.str()?, r.str()?));
            }
            let (left, right) = (r.str()?, r.str()?);
            with_svc(&mut conn.comp, &left, &right, false, false, |c, svc| c.restore(&words, svc));
            true
        }
        req::RESET => {
            conn.comp.reset();
            true
        }
        req::VOICE => {
            let (what, left, right) = (r.u8()?, r.str()?, r.str()?);
            let got = crate::hearing::ask(conn.id, what);
            if let Some(words) = &got.put {
                conn.cancel_refine();
                with_svc(&mut conn.comp, &left, &right, false, false, |c, svc| c.hear(words, svc));
            }
            w.u8(got.phase).u8(got.note).str(&got.text);
            true
        }
        req::REFINE => {
            let (left, right) = (r.str()?, r.str()?);
            refine = handle_refine(conn, &left, &right);
            true
        }
        _ => return None,
    };
    let cfg = shared::config();
    let st = State {
        ret,
        commit: conn.comp.take_commit(),
        last_reading: conn.comp.last_reading().to_string(),
        empty: conn.comp.is_empty(),
        converting: conn.comp.is_converting(),
        refine,
        undone: conn.comp.is_undone(),
        uncut: conn.comp.is_empty() && conn.comp.can_uncut(),
        view: conn.comp.view(&cfg),
    };
    st.write(&mut w, conn.proto);
    Some(w.0)
}

fn handle_refine(conn: &mut Conn, left: &str, right: &str) -> u8 {
    let gen = conn.comp.generation();
    match refine_step(&mut conn.refine, gen) {
        RefineStep::Running => return 1,
        RefineStep::Done(job, Some(sel)) => {
            let changed = with_svc_flat(&mut conn.comp, left, right, |c, svc| c.apply_zenz(&job, &sel, svc));
            return if changed { 2 } else { 0 };
        }
        RefineStep::Done(_, None) => return 0,
        RefineStep::Start => {}
    }
    let job = with_svc(&mut conn.comp, left, right, false, false, |c, svc| c.zenz_job(svc));
    let Some(job) = job else { return 0 };
    let slot = spawn_refine(&job);
    conn.refine = Some(RefineRun::new(job, slot));
    1
}

/// 背景の選び直しをあきらめるまでの長さ (DLLが結果を待つ長さと同じ)。
const REFINE_MAX: std::time::Duration = std::time::Duration::from_millis(2000);

fn spawn_refine(job: &ZenzJob) -> RefineSlot<Selected> {
    let slot = RefineSlot::new(job.generation);
    let cancel = slot.cancel.clone();
    let done = slot.done.clone();
    let job = job.clone();
    std::thread::spawn(move || {
        let result = if cancel.load(Ordering::Relaxed) {
            None
        } else {
            shared::with_zenz(true, |z| {
                if cancel.load(Ordering::Relaxed) {
                    return None;
                }
                z.and_then(|z| z.select_within(&job.left, &job.right, &job.reading, &job.nbest, job.limit, Some(REFINE_MAX), Some(&cancel)))
            })
        };
        *done.lock().unwrap_or_else(|p| p.into_inner()) = Some(result);
    });
    slot
}

fn with_svc<R>(comp: &mut Composer, left: &str, right: &str, use_zenz: bool, zenz_defer: bool, f: impl FnOnce(&mut Composer, &mut Services) -> R) -> R {
    let cfg = shared::config();
    let table = shared::table();
    let data = shared::data();
    let mut hist = shared::history().lock().unwrap_or_else(|p| p.into_inner());
    let user = shared::user_words_cached();
    shared::with_engine_wait(|engine| {
        if use_zenz {
            shared::with_zenz_soon(cfg.zenz && engine.is_some(), |zenz| {
                let mut svc = Services { engine, data, hist: &mut hist, table: &table, cfg: &cfg, user: &user, left, right, typed: None, zenz, zenz_defer };
                f(comp, &mut svc)
            })
        } else {
            let mut svc = Services { engine, data, hist: &mut hist, table: &table, cfg: &cfg, user: &user, left, right, typed: None, zenz: None, zenz_defer };
            f(comp, &mut svc)
        }
    })
}

/// zenz もエンジンも要らない処理 (REFINE の結果を当てる) 用。
fn with_svc_flat<R>(comp: &mut Composer, left: &str, right: &str, f: impl FnOnce(&mut Composer, &mut Services) -> R) -> R {
    let cfg = shared::config();
    let table = shared::table();
    let data = shared::data();
    let mut hist = shared::history().lock().unwrap_or_else(|p| p.into_inner());
    let user = shared::user_words_cached();
    let mut svc = Services { engine: None, data, hist: &mut hist, table: &table, cfg: &cfg, user: &user, left, right, typed: None, zenz: None, zenz_defer: false };
    f(comp, &mut svc)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_key_refine_state_machine() {
        let mut run: Option<RefineRun<&str, u8>> = None;
        // 何も無ければ新しく始める (REFINE の返事は 1)
        assert_eq!(refine_step(&mut run, 5), RefineStep::Start);
        let slot = RefineSlot::new(5);
        let flag = slot.cancel.clone();
        run = Some(RefineRun::new("job", slot));
        // 背景の評価中は待ち (1)
        assert_eq!(refine_step(&mut run, 5), RefineStep::Running);
        assert!(!flag.load(Ordering::Relaxed));
        // 終わっていれば結果を当てる (変われば 2、無ければ 0)
        *run.as_ref().unwrap().slot.done.lock().unwrap_or_else(|p| p.into_inner()) = Some(Some(9));
        assert_eq!(refine_step(&mut run, 5), RefineStep::Done("job", Some(9)));
        assert!(run.is_none());
        let slot = RefineSlot::new(5);
        *slot.done.lock().unwrap_or_else(|p| p.into_inner()) = Some(None);
        run = Some(RefineRun::new("job", slot));
        assert_eq!(refine_step(&mut run, 5), RefineStep::Done("job", None));
        // キーで世代が進んだ古い結果は捨てる (印を立てて Start)
        let slot = RefineSlot::new(5);
        let flag = slot.cancel.clone();
        *slot.done.lock().unwrap_or_else(|p| p.into_inner()) = Some(Some(9));
        run = Some(RefineRun::new("old", slot));
        assert_eq!(refine_step(&mut run, 6), RefineStep::Start);
        assert!(flag.load(Ordering::Relaxed));
        assert!(run.is_none());
    }
}
