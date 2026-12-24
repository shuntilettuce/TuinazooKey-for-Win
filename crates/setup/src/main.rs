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
    if let Some(i) = args.iter().position(|x| x == "--register-tip") {
        let dir = args.get(i + 1).map(PathBuf::from).unwrap_or_default();
        let r = register_tip(&dir);
        if let Err(e) = &r {
            log(&format!("register-tip: {e}"));
        }
        std::process::exit(if r.is_ok() { 0 } else { 1 });
    }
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
    if std::fs::metadata(&p).map(|m| m.len() > 256 << 10).unwrap_or(false) {
        let _ = std::fs::remove_file(&p);
    }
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
        .args(["/F", "/IM", "tuinazookey-host.exe", "/IM", "tuinazookey-voice.exe"])
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    std::thread::sleep(std::time::Duration::from_millis(300));
}

// ------------------------------------------------------------------ 入れる

fn install(quiet: bool) -> Result<(), String> {
    let src = here();
    for need in ["tuinazookey.dll", "x86/tuinazookey.dll", "tuinazookey_arm64.dll", tzk_install::DLL_ARM64X, "tuinazookey-host.exe", "assets/kkc_lex_clean.bin", "data"] {
        if !src.join(need).exists() {
            // 更新用のzip (0.2.1までの tuinazookey-update-<版>.zip) にもsetupが入っていて、展開してそこから開く人がいた (2026-12-17)
            if src.join("tuinazookey.dll").exists() && !src.join("assets").exists() {
                return Err(format!(
                    "このフォルダは更新用の一式で、辞書が入っていません。\nReleaseの「tuinazookey-v{VERSION}-win64.zip」を展開したフォルダの中のtuinazookey-setup.exeを実行してください。"
                ));
            }
            return Err(format!("{}が見つかりません。配布の一式を展開したフォルダで実行してください。", src.join(need).display()));
        }
    }
    let dst = tzk_install::version_dir(VERSION);
    // 前の作りの版 (Program Files) は先に消す。消すと登録も外れるが、この後で入れ直す
    if legacy_install().is_some() {
        remove_legacy();
    }
    let prev = tzk_install::apply::running_bundle();
    log(&format!("install {VERSION} → {} (prev: {prev:?}, arm64: {})", dst.display(), tzk_install::native_arm64()));
    // 動いている変換プロセスを止める (置き換えるファイルをつかんでいる)。入れ終わったら新しい版を起動する
    stop_hosts();
    tzk_install::remove_tree(&dst);
    tzk_install::cleanup_old_files(&dst);
    let bytes = tzk_install::install_tree(&src, &dst, prev.as_deref())?;
    log(&format!("copied {:.1} MB", bytes as f64 / 1048576.0));

    tzk_install::migrate_user_dir(&tzk_install::user_dir());
    // 入力方式の登録が機械に無ければ (初めて入れる時・前の版を消した後)、管理者の権限で1回だけ登録する
    if !tip_registered() {
        match run_elevated(&std::env::current_exe().map_err(|e| e.to_string())?, &format!("--register-tip \"{}\"", dst.display())) {
            Some(0) => log("register-tip: 登録した"),
            Some(c) => return Err(format!("入力方式の登録ができませんでした（終了コード{c}）")),
            None => return Err("入力方式の登録には管理者の許可が要ります。".into()),
        }
    }
    tzk_install::register_layout()?;
    tzk_install::set_install(&dst)?;
    tzk_install::write_uninstall(VERSION, &dst.join("tuinazookey-setup.exe"));
    tzk_install::cleanup_versions(VERSION);
    let _ = std::fs::create_dir_all(tzk_install::user_dir());
    tzk_install::switch_host(&dst);

    if !quiet {
        let mut m = format!(
            "インストールしました（v{VERSION}）。\n\n{d}\n\nWin + Spaceで「TuinazooKey」を選べます。すでに開いているアプリは、開き直すと新しい版になります。\n\n設定と学習は{u}に入っています。",
            d = dst.display(),
            u = tzk_install::user_dir().display()
        );
        if legacy_install().is_some() {
            m.push_str("\n\n以前の版（Program Files）を消せませんでした。いまの版はそちらを使いません。");
        }
        message(&m, false);
    }
    Ok(())
}

/// 前の作りの版 (Program Files)。アプリの一覧の登録が残っている時だけ。
/// 削除した後も、使用中で消せなかったファイルが残る事があるので、ファイルの有る無しでは見ない
fn legacy_install() -> Option<PathBuf> {
    use windows::Win32::System::Registry::{RegCloseKey, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ};
    let mut k = HKEY::default();
    let ok = unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\TuinazookeyWin"), 0, KEY_READ, &mut k) }.is_ok();
    if ok {
        unsafe { let _ = RegCloseKey(k); }
    }
    let base = std::env::var_os("ProgramW6432").or_else(|| std::env::var_os("ProgramFiles"))?;
    let p = PathBuf::from(base).join("Tuinazookey");
    (ok && p.join("tuinazookey-setup.exe").exists()).then_some(p)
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


/// 前の作りの版 (Program Files に管理者の権限で入れたもの) を、その版の削除で静かに消す。
/// 管理者の確認が1回出る。断られた・失敗した時は残したまま進める (いまの版はそちらを使わない)。
fn remove_legacy() {
    let Some(dir) = legacy_install() else { return };
    let exe = dir.join("tuinazookey-setup.exe");
    if !exe.exists() {
        log("legacy: 削除の実行ファイルが無い");
        return;
    }
    match run_elevated(&exe, "--uninstall --quiet") {
        Some(_) => log("legacy: 削除 終わった"),
        None => log("legacy: 管理者の確認が断られた"),
    }
}

/// 管理者の権限で exe を動かし、終わるまで待つ。断られた時は None、終われば終了コード。
fn run_elevated(exe: &Path, params: &str) -> Option<u32> {
    use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
    let file = HSTRING::from(exe.as_os_str());
    let par = HSTRING::from(params);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: windows::core::PCWSTR(file.as_ptr()),
        lpParameters: windows::core::PCWSTR(par.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    unsafe {
        if ShellExecuteExW(&mut info).is_err() || info.hProcess.is_invalid() {
            return None;
        }
        let done = WaitForSingleObject(info.hProcess, 120_000) == WAIT_OBJECT_0;
        let mut code = 1u32;
        let _ = GetExitCodeProcess(info.hProcess, &mut code);
        let _ = CloseHandle(info.hProcess);
        done.then_some(code)
    }
}

/// 入力方式 (TSFのTIP) の登録が機械にあるか。TSFはTIPの登録をHKLMからしか読まないので、
/// 最初の1回だけは管理者の権限で登録する (版を上げる時はCLSIDをHKCUで向け直すだけで済む)。
fn tip_registered() -> bool {
    use windows::Win32::System::Registry::{RegCloseKey, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ};
    let key = HSTRING::from(format!(r"Software\Microsoft\CTF\TIP\{}\LanguageProfile\0x00000411\{}", tzk_install::CLSID_STR, tzk_install::PROFILE_STR));
    let mut k = HKEY::default();
    let ok = unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, &key, 0, KEY_READ, &mut k) }.is_ok();
    if ok {
        unsafe {
            let _ = RegCloseKey(k);
        }
    }
    ok
}

/// `--register-tip <版のフォルダ>` (管理者の権限で動く): 64bitと32bitのDLLを regsvr32 で登録する。
fn register_tip(dir: &Path) -> Result<(), String> {
    let sys = PathBuf::from(std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()));
    for (reg, dll) in [(sys.join(r"System32\regsvr32.exe"), tzk_install::dll64_in(dir)), (sys.join(r"SysWOW64\regsvr32.exe"), dir.join(r"x86\tuinazookey.dll"))] {
        let st = std::process::Command::new(&reg).arg("/s").arg(&dll).status().map_err(|e| e.to_string())?;
        if !st.success() {
            return Err(format!("{}の登録ができませんでした（{st}）", dll.display()));
        }
    }
    Ok(())
}
