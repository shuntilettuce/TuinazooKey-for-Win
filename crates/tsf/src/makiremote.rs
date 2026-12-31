//! 巻物とポモドーロを常駐の本体 (tuinazookey-host.exe) で1つだけ動かすための口。
//!
//! Mac版は入力の仕組みが1つのプロセスなので、巻物も画面に1つ。Windowsは文字を打つアプリごとに DLL が
//! 読み込まれるので、アプリの中で作るとアプリごとに巻物ができる。そこで巻物は本体のメインスレッドで作り、
//! アプリの DLL は「出す」「打っている文」などを専用のパイプで送る。
//!
//! - 命令のつなぎ: DLL が送り、本体が様子 (巻物の見え方と位置・ポモドーロ) を返す
//! - 知らせのつなぎ: 本体が、巻物のボタンの操作 (再変換など) を、最後に命令を送ったアプリへ送る
//!
//! 試験 (TZK_SNAP_DIR) の間は、今までどおりアプリの中で動かす。

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::Mutex;
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::ipc::{self, Client};

const SEP: char = '\u{1f}';
const WM_CMD: u32 = WM_APP + 0x31;
const WM_ACTION: u32 = WM_APP + 0x32;

fn pipe() -> String {
    pipe_of(&ipc::pipe_name())
}

pub fn pipe_of(name: &str) -> String {
    format!("{name}-maki")
}

// ------------------------------------------------------------------ 様子 (本体から返る)

#[derive(Default, Clone)]
pub struct Snapshot {
    pub maki_visible: bool,
    pub frame: Option<RECT>,
    pub pomo_visible: bool,
    pub pomo: Option<(i64, u32, u32, bool, crate::pomodoro::Phase)>,
}

fn rect_s(r: Option<RECT>) -> String {
    r.map(|r| format!("{},{},{},{}", r.left, r.top, r.right, r.bottom)).unwrap_or_default()
}

fn rect_p(s: &str) -> Option<RECT> {
    let v: Vec<i32> = s.split(',').filter_map(|x| x.parse().ok()).collect();
    (v.len() == 4).then(|| RECT { left: v[0], top: v[1], right: v[2], bottom: v[3] })
}

fn phase_s(p: crate::pomodoro::Phase) -> &'static str {
    use crate::pomodoro::Phase::*;
    match p {
        Focus => "f",
        Break => "b",
        Long => "l",
    }
}

fn phase_p(s: &str) -> crate::pomodoro::Phase {
    use crate::pomodoro::Phase::*;
    match s {
        "b" => Break,
        "l" => Long,
        _ => Focus,
    }
}

impl Snapshot {
    fn now() -> Snapshot {
        Snapshot {
            maki_visible: crate::maki::is_visible(),
            frame: crate::maki::frame(),
            pomo_visible: crate::pomodoro::is_visible(),
            pomo: crate::pomodoro::status(),
        }
    }

    fn encode(&self) -> String {
        let pomo = self.pomo.map(|(a, b, c, d, p)| format!("{a},{b},{c},{},{}", d as u8, phase_s(p))).unwrap_or_default();
        [if self.maki_visible { "1" } else { "0" }.to_string(), rect_s(self.frame), if self.pomo_visible { "1" } else { "0" }.to_string(), pomo].join(&SEP.to_string())
    }

    fn decode(s: &str) -> Snapshot {
        let f: Vec<&str> = s.split(SEP).collect();
        let g = |i: usize| f.get(i).copied().unwrap_or("");
        let pomo = {
            let p: Vec<&str> = g(3).split(',').collect();
            (p.len() == 5).then(|| (p[0].parse().unwrap_or(0), p[1].parse().unwrap_or(0), p[2].parse().unwrap_or(0), p[3] == "1", phase_p(p[4])))
        };
        Snapshot { maki_visible: g(0) == "1", frame: rect_p(g(1)), pomo_visible: g(2) == "1", pomo }
    }
}

// ------------------------------------------------------------------ アプリの DLL の側

/// 巻物を本体に頼むか (アプリの DLL の中で、試験でない時)。
pub fn on() -> bool {
    !crate::host::in_host() && !crate::ui::test_mode() && std::env::var_os("TZK_MAKI_LOCAL").is_none()
}

/// パイプの持ち手はスレッドをまたいで使える (使うのは鍵を持った1スレッドずつ)
struct Held(Client);
unsafe impl Send for Held {}
static CMD: Mutex<Option<Held>> = Mutex::new(None);
static EVENTS_STARTED: AtomicBool = AtomicBool::new(false);
/// 最後に命令を送ったスレッドの、知らせを受ける窓
static LAST_WIN: AtomicIsize = AtomicIsize::new(0);

thread_local! {
    static WIN: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
}

fn connect() -> Option<Client> {
    let name = pipe();
    ipc::connect_or_spawn(&name).or_else(|| {
        crate::ipc::wait_pipe(&name, 300);
        Client::connect(&name)
    })
}

/// このスレッドの、知らせを受ける窓 (メッセージだけの窓)。
fn thread_window() -> isize {
    let h = WIN.with(|w| w.get());
    if h != 0 {
        return h;
    }
    unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if msg == WM_ACTION {
            let s = Box::from_raw(lp.0 as *mut String);
            crate::diag(&format!("maki remote action {s}"));
            crate::commands::run(&s);
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, msg, wp, lp)
    }
    let class = windows::core::w!("TzkMakiRemote");
    crate::ui::register(class, Some(proc_), false);
    let hwnd = unsafe { CreateWindowExW(WINDOW_EX_STYLE(0), class, windows::core::w!(""), WINDOW_STYLE(0), 0, 0, 0, 0, HWND_MESSAGE, None, windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap_or_default(), None) };
    let h = hwnd.map(|h| h.0 as isize).unwrap_or(0);
    WIN.with(|w| w.set(h));
    h
}

/// 本体からの知らせ (巻物のボタンの操作) を受けるスレッドを立てる。
fn start_events() {
    if EVENTS_STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| loop {
        let Some(c) = connect() else {
            std::thread::sleep(std::time::Duration::from_secs(3));
            continue;
        };
        if !c.send(format!("events{SEP}{}", std::process::id()).as_bytes(), 1000) {
            std::thread::sleep(std::time::Duration::from_secs(1));
            continue;
        }
        loop {
            match c.recv(3_600_000) {
                Some(b) => {
                    let s = String::from_utf8_lossy(&b).into_owned();
                    let h = LAST_WIN.load(Ordering::SeqCst);
                    if h != 0 {
                        let p = Box::into_raw(Box::new(s));
                        if unsafe { PostMessageW(HWND(h as _), WM_ACTION, WPARAM(0), LPARAM(p as isize)) }.is_err() {
                            drop(unsafe { Box::from_raw(p) });
                        }
                    }
                }
                None => break,
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    });
}

/// 本体に命令を1つ送り、様子を受け取る。本体に届かなければ None。
pub fn call(cmd: &str, args: &[&str]) -> Option<Snapshot> {
    LAST_WIN.store(thread_window(), Ordering::SeqCst);
    start_events();
    let anchor = crate::service::caret_anchor();
    let composing = crate::service::is_composing_now();
    let mut f = vec![cmd.to_string(), std::process::id().to_string(), rect_s(anchor), if composing { "1" } else { "0" }.to_string()];
    f.extend(args.iter().map(|s| s.to_string()));
    let body = f.join(&SEP.to_string());
    let mut g = CMD.lock().ok()?;
    for _ in 0..2 {
        if g.is_none() {
            *g = connect().map(Held);
        }
        let c = &g.as_ref()?.0;
        if let Some(r) = c.call(body.as_bytes(), 1500) {
            return Some(Snapshot::decode(&String::from_utf8_lossy(&r)));
        }
        *g = None;
    }
    crate::diag(&format!("maki remote: {cmd} not delivered"));
    None
}

/// 様子だけを聞く。
pub fn query() -> Snapshot {
    call("query", &[]).unwrap_or_default()
}

// ------------------------------------------------------------------ 本体の側

/// ほかの版の本体が出している巻物。更新の後も開いたままのアプリは前の版の本体につながっていて、
/// そちらでも巻物が出るので、画面に2つ並ばないように見る。
pub fn other_makis() -> Vec<isize> {
    let mut out = Vec::new();
    let mut at = HWND::default();
    unsafe {
        while let Ok(h) = FindWindowExW(None, at, crate::maki::CLASS, None) {
            if h.is_invalid() {
                break;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if pid != std::process::id() && IsWindowVisible(h).as_bool() {
                out.push(h.0 as isize);
            }
            at = h;
        }
    }
    out
}

/// ほかの版の本体の巻物を消す。相手は0.2.4かもしれないので、前からある命令だけを使う。
pub fn hide_others() {
    std::thread::spawn(|| {
        for name in ipc::other_versions("-maki") {
            // 送り主の番号を空にして、相手のボタンの送り先を変えない
            // 「消す」だけだと利用者が閉じた扱いになり、次の1語で出ない。空の文を送って解く
            // 前の版の名前のパイプは、この本体が持っていることもある (自分には送らない)
            let Some(c) = Client::connect(&name).filter(|c| c.server_pid() != std::process::id()) else { continue };
            for cmd in ["hide", "monitor"] {
                let ok = c.call(format!("{cmd}{SEP}{SEP}{SEP}0").as_bytes(), 500).is_some();
                crate::diag(&format!("maki other {cmd} ok={ok}"));
            }
        }
    });
}

/// 本体の中で、いま命令を送ってきたアプリの文字の位置と、打っている最中か
static HOST_ANCHOR: Mutex<Option<RECT>> = Mutex::new(None);
static HOST_COMPOSING: AtomicBool = AtomicBool::new(false);
static HOST_LAST_PID: AtomicU32 = AtomicU32::new(0);
/// 知らせのつなぎ (pid, パイプ)
static EVENTS: Mutex<Vec<(u32, isize)>> = Mutex::new(Vec::new());
static HOST_WIN: AtomicIsize = AtomicIsize::new(0);

/// 巻物を出す位置に使う、文字の位置 (本体では命令を送ってきたアプリのもの)。
pub fn anchor() -> Option<RECT> {
    if crate::host::in_host() {
        *HOST_ANCHOR.lock().unwrap()
    } else {
        crate::service::caret_anchor()
    }
}

/// 打っている最中か (本体では命令を送ってきたアプリのもの)。
pub fn composing() -> bool {
    if crate::host::in_host() {
        HOST_COMPOSING.load(Ordering::SeqCst)
    } else {
        crate::service::is_composing_now()
    }
}

/// 巻物のボタンの操作。本体なら、最後に命令を送ったアプリに送って、そこで動かす。
pub fn action(name: &str) {
    if !crate::host::in_host() {
        crate::commands::run(name);
        return;
    }
    let pid = HOST_LAST_PID.load(Ordering::SeqCst);
    let mut ev = EVENTS.lock().unwrap();
    // 送れなかったつなぎ (アプリが終わった) は捨てる
    let mut sent = false;
    ev.retain(|(p, h)| {
        if *p != pid || sent {
            return true;
        }
        let ok = ipc::server_write(HANDLE(*h as _), name.as_bytes());
        if ok {
            sent = true;
        } else {
            ipc::close_server(HANDLE(*h as _));
        }
        ok
    });
    drop(ev);
    if !sent {
        crate::diag(&format!("maki host: no app for action {name}"));
        // アプリが無くても動くものは本体で
        if name == "設定" {
            crate::settings::toggle();
        }
    }
}

/// 本体のメインスレッドに、命令を受ける窓を作る。
pub fn host_init() {
    unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if msg == WM_CMD {
            let f = &*(lp.0 as *const Vec<String>);
            let out = &mut *(wp.0 as *mut String);
            *out = run_cmd(f);
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, msg, wp, lp)
    }
    let class = windows::core::w!("TzkHostMaki");
    crate::ui::register(class, Some(proc_), false);
    let hwnd = unsafe { CreateWindowExW(WINDOW_EX_STYLE(0), class, windows::core::w!(""), WINDOW_STYLE(0), 0, 0, 0, 0, HWND_MESSAGE, None, windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap_or_default(), None) };
    if let Ok(h) = hwnd {
        HOST_WIN.store(h.0 as isize, Ordering::SeqCst);
    }
    let name = pipe();
    std::thread::spawn(move || host_listen(name));
}

pub fn host_listen(name: String) {
    loop {
        let Some(h) = ipc::create_server(&name, false) else {
            std::thread::sleep(std::time::Duration::from_millis(200));
            continue;
        };
        if !ipc::accept(h) {
            ipc::close_server(h);
            continue;
        }
        let raw = h.0 as isize;
        std::thread::spawn(move || host_serve(HANDLE(raw as _)));
    }
}

fn host_serve(h: HANDLE) {
    crate::host::conn_enter();
    while let Some(msg) = ipc::server_read(h) {
        let f: Vec<String> = String::from_utf8_lossy(&msg).split(SEP).map(|s| s.to_string()).collect();
        if f.first().map(|s| s == "events").unwrap_or(false) {
            // 知らせのつなぎ: 本体が書くだけ。ここではもう読まない (同じパイプで読みと書きが重ならないように)
            let pid = f.get(1).and_then(|s| s.parse().ok()).unwrap_or(0);
            EVENTS.lock().unwrap().push((pid, h.0 as isize));
            crate::host::conn_leave();
            return;
        }
        let win = HOST_WIN.load(Ordering::SeqCst);
        let mut out = String::new();
        if win != 0 {
            unsafe {
                SendMessageW(HWND(win as _), WM_CMD, WPARAM(&mut out as *mut String as usize), LPARAM(&f as *const Vec<String> as isize));
            }
        }
        if !ipc::server_write(h, out.as_bytes()) {
            break;
        }
    }
    ipc::close_server(h);
    crate::host::conn_leave();
}

/// 本体のメインスレッドで、命令を1つ動かして様子を返す。
fn run_cmd(f: &[String]) -> String {
    let g = |i: usize| f.get(i).map(|s| s.as_str()).unwrap_or("");
    if let Ok(pid) = g(1).parse() {
        HOST_LAST_PID.store(pid, Ordering::SeqCst);
    }
    *HOST_ANCHOR.lock().unwrap() = rect_p(g(2));
    HOST_COMPOSING.store(g(3) == "1", Ordering::SeqCst);
    let a = |i: usize| g(4 + i);
    match g(0) {
        "toggle" => crate::maki::toggle(),
        "hide" => crate::maki::hide(),
        "show_idle" => crate::maki::show_idle(),
        "reload" => crate::maki::reload_settings(),
        "reset_pos" => crate::maki::reset_position(),
        "notify" => crate::maki::notify(a(0)),
        "say" => crate::maki::say(a(0)),
        "monitor" => {
            let marks = |s: &str| -> Vec<(usize, usize)> { s.split(',').filter_map(|p| p.split_once('-')).filter_map(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?))).collect() };
            let fix = (!a(4).is_empty()).then(|| tzk_core::compose::Fix {
                typed: a(4).into(),
                was: a(5).into(),
                now: a(1).into(),
                marks: marks(a(6)),
                keys: a(7).into(),
                key_marks: marks(a(8)),
                fixed_keys: a(9).into(),
                fixed_key_marks: marks(a(10)),
            });
            let v = tzk_core::View { reading: a(0).into(), text: a(1).into(), romaji: a(2).into(), strokes: a(3).parse().unwrap_or(0), fix, ..Default::default() };
            crate::maki::monitor(&v);
        }
        "clip_toggle" => crate::clipwin::toggle_here(),
        "clip_key" => crate::clipwin::key_here(a(0).parse().unwrap_or(0)),
        "clip_hide" => crate::clipwin::hide_here(),
        "pomo_toggle" => crate::pomodoro::toggle(),
        "pomo_hide" => crate::pomodoro::hide(),
        "pomo_alert" => crate::pomodoro::alert(a(0)),
        _ => {}
    }
    Snapshot::now().encode()
}
