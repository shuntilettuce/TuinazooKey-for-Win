//! 更新の確認とインストール。
//!
//! shunti IMEと同じ作り。設定のウィンドウ (本体の `--prefs`) を開いた時に1日1回と、「更新を確認」で、
//! GitHubのReleaseの一覧から最新の版を探す。新しい版があれば変更点を見せて聞き、配布のzipを落として
//! SHA-256を確かめ、中のインストーラーを動かす。設定のウィンドウはいま入っている版で開くので、
//! 古いDLLを読み込んだアプリの中で更新のウィンドウを出すことはない。通信は別のスレッドで行う。
//!
//! 設定を開かない人には、常駐の本体が1日1回確かめてWindowsの通知で知らせる (`watch_in_host`)。

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};
use tzk_install::release::Release;
use crate::updatedlg;
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::WindowsAndMessaging::*;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const CHECK_EVERY: u64 = 24 * 60 * 60;
/// 確認できなかった時に、設定を開いたままでも次に確かめるまでの間。
const RETRY: std::time::Duration = std::time::Duration::from_secs(10 * 60);
const WM_UPDATE_WAKE: u32 = WM_APP + 41;

struct St {
    checking: bool,
    pending: Option<Release>,
    status: String,
    failed: Option<std::time::Instant>,
}

static ST: Mutex<St> = Mutex::new(St { checking: false, pending: None, status: String::new(), failed: None });
static SHOWING: AtomicBool = AtomicBool::new(false);

fn enabled() -> bool {
    // 試験と開発では通信しない。手元の一覧を渡した時は、それを読む
    std::env::var_os("TZK_NO_UPDATE").is_none() && (std::env::var_os("TZK_USER_DIR").is_none() || std::env::var_os("TZK_UPDATE_URL").is_some())
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn local_now_text() -> String {
    let t = unsafe { GetLocalTime() };
    format!("{:04}/{:02}/{:02} {:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute)
}

/// 設定に書いた時刻からの秒数。書いていない時と、時計を戻して先の時刻になっている時は、ずっと前とみなす。
fn since(key: &str) -> u64 {
    let t = crate::settings::get(key).and_then(|s| s.parse::<u64>().ok());
    t.and_then(|t| now_secs().checked_sub(t)).unwrap_or(u64::MAX)
}

fn stamp(key: &str) {
    crate::settings::set(key, &now_secs().to_string());
}

fn due() -> bool {
    since("last_update_check") >= CHECK_EVERY
}

fn fetch() -> Result<Release, String> {
    let mut r = tzk_install::release::fetch_latest()?;
    if tzk_install::newer(&r.version, VERSION) {
        // 聞く時に落とす量を見せるので、ここで調べておく
        r.prepare();
    }
    Ok(r)
}

/// 設定の画面に出す、いまの様子。
pub fn status_text() -> String {
    if let Some(s) = ST.lock().ok().map(|g| g.status.clone()).filter(|s| !s.is_empty()) {
        return s;
    }
    match crate::settings::get("last_update_check_text") {
        Some(t) if !t.is_empty() => format!("最終確認 {t}"),
        _ => "まだ確認していません".into(),
    }
}

// ------------------------------------------------------------------ 見張り

/// 見張りのウィンドウ。確かめるのは別のスレッドなので、どのスレッドからも見えるように置く
/// (スレッドごとに置くと起こせず、知らせが20秒おきの見回りまで出なかった)。
static WATCH: AtomicIsize = AtomicIsize::new(0);

/// 設定のウィンドウを開いた時に呼ぶ。見張りのウィンドウを作り、1日1回の確認を始める。
pub fn start() {
    if !enabled() {
        return;
    }
    if WATCH.load(Ordering::SeqCst) != 0 {
        return;
    }
    unsafe {
        let inst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW {
            lpfnWndProc: Some(watch_proc),
            hInstance: inst.into(),
            lpszClassName: w!("TuinazooKeyUpdateWatch"),
            ..Default::default()
        };
        RegisterClassW(&wc);
        let h = CreateWindowExW(WINDOW_EX_STYLE(0), w!("TuinazooKeyUpdateWatch"), &HSTRING::from(""), WS_POPUP, 0, 0, 0, 0, None, None, inst, None).unwrap_or_default();
        if !h.is_invalid() {
            WATCH.store(h.0 as isize, Ordering::SeqCst);
            let _ = SetTimer(h, 1, 20_000, None);
            crate::diag("update: watch ready");
        }
    }
    maybe_check();
}

unsafe extern "system" fn watch_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            pump();
            LRESULT(0)
        }
        WM_UPDATE_WAKE => {
            pump();
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn wake() {
    let h = WATCH.load(Ordering::SeqCst);
    if h != 0 {
        unsafe {
            let _ = PostMessageW(HWND(h as *mut core::ffi::c_void), WM_UPDATE_WAKE, WPARAM(0), LPARAM(0));
        }
    }
}

fn pump() {
    if SHOWING.load(Ordering::SeqCst) {
        return;
    }
    maybe_check();
    // 入力の途中には割り込まない
    if crate::service::is_composing_now() {
        return;
    }
    let m = ST.lock().ok().and_then(|mut g| g.pending.take());
    if let Some(m) = m {
        crate::diag(&format!("update: show v{}", m.version));
        // 見せた時に初めて「今日は確かめた」とする。見せる前に設定を閉じた時は、次に開いた時にまた確かめる
        mark_checked();
        if tzk_install::newer(&m.version, VERSION) {
            // ここで見せた版は、通知でもう一度知らせない
            mark_noticed(&m.version);
            ask_and_install(&m);
        }
    }
}

fn maybe_check() {
    // ほかのアプリ (別のプロセス) が確かめたかもしれないので、設定を読み直す
    crate::settings::refresh_now();
    let mut st = match ST.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    if st.checking || st.pending.is_some() || st.failed.is_some_and(|t| t.elapsed() < RETRY) || !due() {
        return;
    }
    st.checking = true;
    st.status = "確認しています...".into();
    drop(st);
    crate::diag("update: check start");
    std::thread::spawn(|| {
        let r = fetch();
        let mut st = ST.lock().unwrap_or_else(|p| p.into_inner());
        st.checking = false;
        st.failed = None;
        match r {
            Ok(m) if tzk_install::newer(&m.version, VERSION) => {
                st.status = format!("v{}があります", m.version);
                st.pending = Some(m);
            }
            Ok(m) => {
                st.status = format!("最新版です（v{}）", m.version);
                mark_checked();
            }
            // 確かめられなかった日は「確かめた」にしない
            Err(e) => {
                st.status = format!("確認できませんでした：{e}");
                st.failed = Some(std::time::Instant::now());
            }
        }
        let status = st.status.clone();
        drop(st);
        crate::diag(&format!("update: {status}"));
        wake();
    });
}

fn mark_checked() {
    stamp("last_update_check");
    crate::settings::set("last_update_check_text", &local_now_text());
}

// ------------------------------------------------------------------ 常駐の本体からの知らせ

/// 知らせた版を入れていない時に、もう一度知らせるまでの間。
const REMIND: u64 = 7 * 24 * 60 * 60;
/// 通知を押せる間。過ぎたら通知領域のアイコンごと片付ける。
const NOTICE_MS: u32 = 10 * 60 * 1000;
const WM_NOTICE: u32 = WM_APP + 42;

/// 常駐の本体で1日1回確かめ、新しい版があればWindowsの通知で知らせる。
/// ダウンロードはしない。通知を押すと設定が開き、いつもの確認が出る。
pub fn watch_in_host() {
    if !enabled() {
        return;
    }
    std::thread::spawn(|| {
        let (first, step) = if crate::ui::test_mode() { (1, 1) } else { (120, 600) };
        let mut wait = first;
        loop {
            std::thread::sleep(std::time::Duration::from_secs(wait));
            wait = step;
            match look() {
                Ok(Some(version)) => notify(&version),
                Ok(None) => {}
                Err(e) => {
                    crate::shared::log(&format!("update: 確認できませんでした：{e}"));
                    wait = step * 6;
                }
            }
        }
    });
}

/// 知らせる版があれば返す。
fn look() -> Result<Option<String>, String> {
    crate::settings::refresh_now();
    if !crate::settings::bool_of("update_notice", true) || since("update_notice_check") < CHECK_EVERY || !crate::ui::can_notify() {
        return Ok(None);
    }
    let version = tzk_install::release::fetch_latest()?.version;
    // 設定を開いた時の確認 (last_update_check) とは別に数える。同じにすると、設定を開いても確かめなくなる
    stamp("update_notice_check");
    crate::settings::set("last_update_check_text", &local_now_text());
    if !tzk_install::newer(&version, VERSION) || (crate::settings::get("update_notice_version").as_deref() == Some(&version) && since("update_notice_at") < REMIND) {
        return Ok(None);
    }
    mark_noticed(&version);
    Ok(Some(version))
}

fn mark_noticed(version: &str) {
    crate::settings::set("update_notice_version", version);
    stamp("update_notice_at");
}

/// 通知を出し、押されるか時間が過ぎるまで待つ。
fn notify(version: &str) {
    use windows::Win32::UI::Shell::*;
    crate::shared::log(&format!("update: v{version}を通知で知らせる"));
    unsafe {
        let inst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW { lpfnWndProc: Some(notice_proc), hInstance: inst.into(), lpszClassName: w!("TuinazooKeyUpdateNotice"), ..Default::default() };
        RegisterClassW(&wc);
        let Ok(h) = CreateWindowExW(WINDOW_EX_STYLE(0), w!("TuinazooKeyUpdateNotice"), &HSTRING::from(""), WS_POPUP, 0, 0, 0, 0, None, None, inst, None) else { return };
        let mut nid = crate::ui::notice_data(h, &format!("TuinazooKey v{version}が出ています"), "ここを押すと設定が開き、変更点を見てから更新できます。");
        nid.uFlags = nid.uFlags | NIF_MESSAGE;
        nid.uCallbackMessage = WM_NOTICE;
        nid.dwInfoFlags = NIIF_USER | NIIF_NOSOUND;
        if !crate::ui::test_mode() {
            let _ = Shell_NotifyIconW(NIM_ADD, &nid);
        }
        let _ = SetTimer(h, 1, NOTICE_MS, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            DispatchMessageW(&msg);
        }
    }
}

unsafe extern "system" fn notice_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    use windows::Win32::UI::Shell::NIN_BALLOONUSERCLICK;
    let clicked = msg == WM_NOTICE && matches!(lp.0 as u32, NIN_BALLOONUSERCLICK | WM_LBUTTONUP);
    if clicked {
        // 今日もう確かめていても、開いた設定で確認を出す
        crate::settings::set("last_update_check", "0");
        crate::ipc::spawn_prefs();
    }
    if clicked || msg == WM_TIMER {
        crate::ui::notice_remove(hwnd);
        let _ = DestroyWindow(hwnd);
        return LRESULT(0);
    }
    if msg == WM_DESTROY {
        PostQuitMessage(0);
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

// ------------------------------------------------------------------ 手で確かめる

/// 設定の「更新を確認」から呼ぶ (アプリのスレッド)。
pub fn check_manual() {
    let result: Arc<Mutex<Option<Result<Release, String>>>> = Arc::new(Mutex::new(None));
    let r = {
        let result = result.clone();
        updatedlg::progress(
            "最新版を確認しています",
            "インターネットに接続して、最新版があるか確かめています。",
            move |p| {
                p.text("リリースの一覧を取得しています...");
                let got = fetch();
                if let Ok(m) = &got {
                    p.text(&format!("最新版は v{} です", m.version));
                }
                if let Ok(mut g) = result.lock() {
                    *g = Some(got);
                }
                Ok(())
            },
        )
    };
    if let Err(e) = r {
        if e != "中止しました" {
            updatedlg::say("更新を確認できませんでした", &e);
        }
        return;
    }
    let got = result.lock().ok().and_then(|mut g| g.take()).unwrap_or_else(|| Err("確認できませんでした".into()));
    if got.is_ok() {
        mark_checked();
    }
    match got {
        Ok(m) if tzk_install::newer(&m.version, VERSION) => {
            if let Ok(mut st) = ST.lock() {
                st.status = format!("v{}があります", m.version);
            }
            ask_and_install(&m);
        }
        Ok(m) => {
            if let Ok(mut st) = ST.lock() {
                st.status = format!("最新版です（v{}）", m.version);
            }
            updatedlg::say("最新版をお使いです", &format!("お使いの版はv{VERSION}です。新しい版はありません。"));
        }
        Err(e) => updatedlg::say("更新を確認できませんでした", &e),
    }
}

// ------------------------------------------------------------------ 入れる

fn ask_and_install(m: &Release) {
    if SHOWING.swap(true, Ordering::SeqCst) {
        return;
    }
    let notes = if m.changes.is_empty() { "（変更点の説明はありません）".to_string() } else { m.changes.iter().map(|c| format!("・{c}")).collect::<Vec<_>>().join("\n") };
    let mb = if m.size > 0 { format!("（約{} MB）", ((m.download_size() + 524_288) / 1_048_576).max(1)) } else { String::new() };
    let body = format!("{notes}\n\nいまの版はv{VERSION}です。ダウンロードしてインストールしますか？{mb}");
    let yes = updatedlg::ask(&format!("最新版（v{}）がリリースされています", m.version), &body);
    if yes {
        install(m);
    }
    SHOWING.store(false, Ordering::SeqCst);
    wake();
}

fn install(m: &Release) {
    let m2 = m.clone();
    let r = updatedlg::progress(
        &format!("ダウンロードしています...（v{}）", m.version),
        "終わるとインストーラーが開きます。「中止」でいまの版のまま戻せます。",
        move |p| tzk_install::release::download_and_install(&m2, p),
    );
    match r {
        // インストーラーが本体 (この設定のウィンドウも) を止めて入れ直すので、設定のウィンドウは閉じる
        Ok(()) => crate::prefs::destroy(),
        Err(e) if e == "中止しました" => {}
        Err(e) => {
            updatedlg::say("インストールできませんでした", &format!("{e}\n\nお使いの版はそのまま使えます。"));
        }
    }
}
