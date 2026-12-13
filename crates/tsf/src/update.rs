//! 更新の確認とインストール。
//!
//! 1日1回、GitHubのReleasesに置いた最新の表 (latest.tsv) を見る。新しい版があれば、
//! 入力の切れ目にダイアログを出す。インストールは `%LOCALAPPDATA%\TuinazooKey\app\<版>\`
//! に組み立ててCLSIDを向け直すだけで、管理者の権限は要らない。
//!
//! ダイアログはアプリのスレッド (TSFが動いているスレッド) で出す。前面のアプリの
//! 前に出せるのはそこだけだから。通信は別のスレッドで行う。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tzk_install::manifest::Manifest;
use tzk_install::ui::{self, Choice};
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::WindowsAndMessaging::*;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const CHECK_EVERY: u64 = 24 * 60 * 60;
const WM_UPDATE_WAKE: u32 = WM_APP + 41;

struct St {
    checking: bool,
    pending: Option<Manifest>,
    status: String,
}

static ST: Mutex<St> = Mutex::new(St { checking: false, pending: None, status: String::new() });
static SHOWING: AtomicBool = AtomicBool::new(false);

fn enabled() -> bool {
    // 試験と開発では通信しない
    std::env::var_os("TZK_USER_DIR").is_none() && std::env::var_os("TZK_NO_UPDATE").is_none()
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn local_now_text() -> String {
    let t = unsafe { GetLocalTime() };
    format!("{:04}/{:02}/{:02} {:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute)
}

fn due() -> bool {
    match crate::settings::get("last_update_check").and_then(|s| s.parse::<u64>().ok()) {
        Some(t) => now_secs().saturating_sub(t) >= CHECK_EVERY,
        None => true,
    }
}

fn fetch() -> Result<Manifest, String> {
    let url = tzk_install::apply::manifest_url();
    let body = tzk_install::net::get_text(&url)?;
    Manifest::parse(&body)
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

thread_local! {
    static WATCH: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
}

/// TSFが動き始めた時に呼ぶ。見張りの窓を作り、1日1回の確認を始める。
pub fn start() {
    if !enabled() {
        return;
    }
    WATCH.with(|c| {
        if c.get() != 0 {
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
                c.set(h.0 as isize);
                let _ = SetTimer(h, 1, 20_000, None);
            }
        }
    });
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
    WATCH.with(|c| {
        let h = c.get();
        if h != 0 {
            unsafe {
                let _ = PostMessageW(HWND(h as *mut core::ffi::c_void), WM_APP + 41, WPARAM(0), LPARAM(0));
            }
        }
    });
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
        if tzk_install::newer(&m.version, VERSION) {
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
    if st.checking || st.pending.is_some() || !due() {
        return;
    }
    st.checking = true;
    st.status = "確認しています...".into();
    drop(st);
    mark_checked();
    std::thread::spawn(|| {
        let r = fetch();
        let mut st = ST.lock().unwrap_or_else(|p| p.into_inner());
        st.checking = false;
        match r {
            Ok(m) if tzk_install::newer(&m.version, VERSION) => {
                st.status = format!("v{} があります", m.version);
                st.pending = Some(m);
            }
            Ok(m) => st.status = format!("最新版です (v{})", m.version),
            Err(e) => st.status = format!("確認できませんでした: {e}"),
        }
        drop(st);
        wake();
    });
}

fn mark_checked() {
    crate::settings::set("last_update_check", &now_secs().to_string());
    crate::settings::set("last_update_check_text", &local_now_text());
}

// ------------------------------------------------------------------ 手で確かめる

/// 設定の「更新を確認」から呼ぶ (アプリのスレッド)。
pub fn check_manual() {
    let result: Arc<Mutex<Option<Result<Manifest, String>>>> = Arc::new(Mutex::new(None));
    let r = {
        let result = result.clone();
        ui::progress(
            "更新の確認",
            "最新版を確認しています",
            "インターネットに接続して、最新版があるか確かめています。",
            move |p| {
                p.text("更新の表を取得しています...");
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
    mark_checked();
    if let Err(e) = r {
        if e != "中止しました" {
            ui::error("更新を確認できませんでした", &e);
        }
        return;
    }
    let got = result.lock().ok().and_then(|mut g| g.take()).unwrap_or_else(|| Err("確認できませんでした".into()));
    match got {
        Ok(m) if tzk_install::newer(&m.version, VERSION) => {
            if let Ok(mut st) = ST.lock() {
                st.status = format!("v{} があります", m.version);
            }
            ask_and_install(&m);
        }
        Ok(m) => {
            if let Ok(mut st) = ST.lock() {
                st.status = format!("最新版です (v{})", m.version);
            }
            ui::choose(
                "更新の確認",
                "最新版をお使いです",
                &format!("お使いの版は v{VERSION} です。新しい版はありません。"),
                &[Choice { label: "閉じる", id: 0, default: true }],
            );
        }
        Err(e) => ui::error("更新を確認できませんでした", &e),
    }
}

// ------------------------------------------------------------------ 入れる

fn ask_and_install(m: &Manifest) {
    if SHOWING.swap(true, Ordering::SeqCst) {
        return;
    }
    let notes = if m.notes.is_empty() { "（内容の説明はありません）".to_string() } else { m.notes.iter().take(4).cloned().collect::<Vec<_>>().join("\n") };
    let body = format!("内容:\n{notes}\n\nインストールしますか？\n（辞書とモデルはそのまま使うので、通信量は変わる部分だけです）");
    let picked = ui::choose(
        "TuinazooKeyの更新",
        &format!("最新版 (v{}) がリリースされています", m.version),
        &body,
        &[Choice { label: "はい", id: 1, default: true }, Choice { label: "あとで", id: 0, default: false }],
    );
    if picked == 1 {
        install(m);
    }
    SHOWING.store(false, Ordering::SeqCst);
    wake();
}

fn install(m: &Manifest) {
    let current = tzk_install::apply::running_bundle().unwrap_or_else(crate::shared::dll_dir);
    let m2 = m.clone();
    let done = tzk_install::apply::running_bundle().is_some();
    let r = ui::progress(
        "TuinazooKeyの更新",
        &format!("インストールしています... (v{})", m.version),
        "ダウンロードが終わるまで、このままお待ちください。「中止」で元の版のまま戻せます。",
        move |p| {
            if !done {
                return Err("いまの版の置き場所が分かりませんでした".into());
            }
            tzk_install::apply::apply(&m2, &current, p)
        },
    );
    match r {
        Ok(()) => {
            ui::choose(
                "インストール完了",
                &format!("v{} をインストールしました", m.version),
                "次に起動したアプリから新しい版になります。いま開いているアプリは、そのまま使い続けられます。",
                &[Choice { label: "閉じる", id: 0, default: true }],
            );
        }
        Err(e) if e == "中止しました" => {}
        Err(e) => {
            ui::error("インストールできませんでした", &format!("{e}\n\nお使いの版はそのまま使えます。"));
        }
    }
}

