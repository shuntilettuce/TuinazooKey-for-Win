//! TuinazooKey for Windows のインストールとアンインストール。
//!
//!   tuinazookey-setup.exe              この実行ファイルの下の一式を %LOCALAPPDATA%\TuinazooKey\app\<版>\ に入れる
//!   tuinazookey-setup.exe --uninstall  削除する (設定と学習 %LOCALAPPDATA%\TuinazooKey\user は聞いてから消す)
//!   --quiet                            終わりの知らせのウィンドウを出さない
//!
//! 管理者の権限は要らない。COMの登録はHKCU、入力プロファイルは利用者の一覧に対して行う。
//! 版を上げるときは app\<版>\ を足してCLSIDを向け直すだけなので、実行中のアプリは止まらない。
#![windows_subsystem = "windows"]

use std::path::{Path, PathBuf};
use windows::core::{w, HSTRING};
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, IDYES, MB_DEFBUTTON2, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONQUESTION, MB_OK, MB_YESNO};

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |a: &str| args.iter().any(|x| x == a);
    let quiet = has("--quiet");
    let r = if has("--uninstall") || has("--elevated-uninstall") {
        uninstall(quiet)
    } else {
        install(quiet)
    };
    if let Err(e) = r {
        if !quiet {
            message(&format!("できませんでした。\n\n{e}"), true);
        }
        log(&format!("error: {e}"));
        std::process::exit(1);
    }
}

fn log(s: &str) {
    use std::io::Write;
    let p = std::env::temp_dir().join("tuinazookey-setup.log");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
        let _ = writeln!(f, "[{}] {s}", std::process::id());
    }
}

fn here() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default()
}

fn message(text: &str, error: bool) {
    unsafe {
        MessageBoxW(None, &HSTRING::from(text), w!("TuinazooKey"), MB_OK | if error { MB_ICONERROR } else { MB_ICONINFORMATION });
    }
}

fn ask(text: &str) -> bool {
    unsafe { MessageBoxW(None, &HSTRING::from(text), w!("TuinazooKey"), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES }
}

fn stop_hosts() {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let _ = std::process::Command::new("taskkill")
        .args(["/F", "/IM", "tuinazookey-host.exe"])
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    std::thread::sleep(std::time::Duration::from_millis(300));
}

// ------------------------------------------------------------------ 入れる

fn install(quiet: bool) -> Result<(), String> {
    let src = here();
    for need in ["tuinazookey.dll", "x86/tuinazookey.dll", "tuinazookey-host.exe", "assets/kkc_lex_clean.bin", "data"] {
        if !src.join(need).exists() {
            return Err(format!("{} が見つかりません。配布の一式を展開したフォルダで実行してください。", src.join(need).display()));
        }
    }
    let dst = tzk_install::version_dir(VERSION);
    let prev = tzk_install::apply::running_bundle();
    log(&format!("install {VERSION} → {} (prev: {prev:?})", dst.display()));
    // 前の版の本体を止める (次の打鍵で新しい本体が起きる)
    stop_hosts();
    tzk_install::remove_tree(&dst);
    tzk_install::cleanup_old_files(&dst);
    let bytes = tzk_install::install_tree(&src, &dst, prev.as_deref())?;
    log(&format!("copied {:.1} MB", bytes as f64 / 1048576.0));

    tzk_install::migrate_user_dir(&tzk_install::user_dir());
    tzk_install::register_layout()?;
    tzk_install::set_install(&dst.join("tuinazookey.dll"), &dst.join("x86").join("tuinazookey.dll"))?;
    tzk_install::write_uninstall(VERSION, &dst.join("tuinazookey-setup.exe"));
    tzk_install::cleanup_versions(VERSION);
    let _ = std::fs::create_dir_all(tzk_install::user_dir());

    if !quiet {
        let mut m = format!(
            "インストールしました (v{VERSION})。\n\n{d}\n\nWin + Space で「TuinazooKey」を選べます。すでに開いているアプリは、開き直すと新しい版になります。\n\n設定と学習は {u} に入っています。",
            d = dst.display(),
            u = tzk_install::user_dir().display()
        );
        if legacy_install().is_some() {
            m.push_str("\n\n以前の版 (Program Files) が残っています。いまの版はそちらを使いません。要らなくなったら、Windowsの設定の「アプリ」から古い方を削除してください。");
        }
        message(&m, false);
    }
    Ok(())
}

/// 0.1.0 が入れた Program Files の置き場所 (残っていれば)。
fn legacy_install() -> Option<PathBuf> {
    let base = std::env::var_os("ProgramW6432").or_else(|| std::env::var_os("ProgramFiles"))?;
    let p = PathBuf::from(base).join("Tuinazookey");
    p.join("tuinazookey.dll").exists().then_some(p)
}

// ------------------------------------------------------------------ 消す

fn uninstall(quiet: bool) -> Result<(), String> {
    stop_hosts();
    let _ = tzk_install::unregister_layout();
    tzk_install::clear_install();
    tzk_install::remove_uninstall();
    let root = tzk_install::root();
    let user = tzk_install::user_dir();
    tzk_install::remove_tree(&root.join("app"));
    tzk_install::remove_tree(&root.join("cache"));
    let keep_user = quiet || !ask("設定と学習も消しますか？\n\n「いいえ」を選ぶと、次にインストールしたときに前のまま使えます。");
    if !keep_user {
        tzk_install::remove_tree(&user);
    }
    if !quiet {
        message(if keep_user { "削除しました。設定と学習は残しています。" } else { "削除しました。" }, false);
    }
    Ok(())
}

