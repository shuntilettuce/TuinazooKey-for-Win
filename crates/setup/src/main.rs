//! Tuinazookey for Windowsのインストールと取り除き。
//!
//!   tuinazookey-setup.exe              この実行ファイルの横にある一式をC:\Program Files\Tuinazookeyに入れる
//!   tuinazookey-setup.exe --uninstall  取り除く (設定と学習 %APPDATA%\TuinazookeyWinは残す)
//!   --quiet                            終わりの知らせのウィンドウを出さない
//!
//! 管理者の権限が要る部分 (Program Filesへの書き込み・COMとTSFの登録) は、自分を管理者として起動し直して行う。
//! ユーザーごとの部分 (開発用のHKCUの登録を消す・入力方式の一覧に足す) は、起動したユーザーのまま行う。
#![windows_subsystem = "windows"]

use std::path::{Path, PathBuf};
use std::process::Command;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_DELAY_UNTIL_REBOOT};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_ICONINFORMATION, MB_OK, SW_HIDE};

const CLSID: &str = "{B3B0E2B4-6C2A-4B2E-9C6E-2B0F2E4D7A11}";
const PROFILE: &str = "{9E3A2F11-7C4B-4D2A-8E61-5D0B3C7A9F22}";
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\TuinazookeyWin";
const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |a: &str| args.iter().any(|x| x == a);
    let quiet = has("--quiet");
    let r = if has("--elevated-install") {
        let src = args.iter().skip_while(|a| *a != "--elevated-install").nth(1).map(PathBuf::from).unwrap_or_else(here);
        machine_install(&src)
    } else if has("--elevated-uninstall") {
        machine_uninstall()
    } else if has("--uninstall") {
        uninstall(quiet)
    } else {
        install(quiet)
    };
    if let Err(e) = r {
        if !quiet && !has("--elevated-install") && !has("--elevated-uninstall") {
            message(&format!("失敗しました。\n\n{e}"), true);
        }
        eprintln!("{e}");
        std::process::exit(1);
    }
}

fn here() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default()
}

fn install_dir() -> PathBuf {
    let base = std::env::var_os("ProgramW6432").or_else(|| std::env::var_os("ProgramFiles")).unwrap_or_else(|| r"C:\Program Files".into());
    PathBuf::from(base).join("Tuinazookey")
}

fn message(text: &str, error: bool) {
    unsafe {
        MessageBoxW(None, &HSTRING::from(text), w!("Tuinazookey"), MB_OK | if error { MB_ICONERROR } else { MB_ICONINFORMATION });
    }
}

// ------------------------------------------------------------------ ユーザーの側

fn install(quiet: bool) -> Result<(), String> {
    let src = here();
    for need in ["tuinazookey.dll", "x86/tuinazookey.dll", "assets/kkc_lex_clean.bin", "data"] {
        if !src.join(need).exists() {
            return Err(format!("{} が見つかりません。配布の一式を展開してから実行してください。", src.join(need).display()));
        }
    }
    // 開発用の登録が残っていると、普通の権限のアプリがProgram FilesのDLLを使わない
    delete_tree(HKEY_CURRENT_USER, &format!(r"Software\Classes\CLSID\{CLSID}"));
    run_elevated(&format!("--elevated-install \"{}\"", src.display()))?;
    layout_or_tip(false)?;
    if !quiet {
        message(
            &format!(
                "インストールしました ({})。\n\nWin + Spaceで「Tuinazookey」を選べます。すでに開いているアプリは、開き直すと新しい版になります。",
                install_dir().display()
            ),
            false,
        );
    }
    Ok(())
}

fn uninstall(quiet: bool) -> Result<(), String> {
    let _ = layout_or_tip(true);
    delete_tree(HKEY_CURRENT_USER, &format!(r"Software\Classes\CLSID\{CLSID}"));
    run_elevated("--elevated-uninstall")?;
    if !quiet {
        message("取り除きました。設定と学習は %APPDATA%\\TuinazookeyWinに残しています。", false);
    }
    Ok(())
}

/// 入力方式の一覧に足す (remove = trueで外す)。input.dllのInstallLayoutOrTipを使う。
fn layout_or_tip(remove: bool) -> Result<(), String> {
    type F = unsafe extern "system" fn(PCWSTR, u32) -> BOOL;
    unsafe {
        let m = LoadLibraryW(w!("input.dll")).map_err(|e| e.to_string())?;
        let p = GetProcAddress(m, windows::core::s!("InstallLayoutOrTip")).ok_or("InstallLayoutOrTipが無い")?;
        let f: F = std::mem::transmute(p);
        let spec = HSTRING::from(format!("0411:{CLSID}{PROFILE}"));
        // 1 = ILOT_UNINSTALL
        if !f(PCWSTR(spec.as_ptr()), if remove { 1 } else { 0 }).as_bool() {
            return Err("入力方式の一覧に足せませんでした".into());
        }
    }
    Ok(())
}

fn run_elevated(args: &str) -> Result<(), String> {
    let exe = HSTRING::from(std::env::current_exe().map_err(|e| e.to_string())?.as_os_str());
    let params = HSTRING::from(args);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(exe.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    unsafe {
        ShellExecuteExW(&mut info).map_err(|_| "管理者の権限で動かせませんでした (UACで止めた時もこうなります)".to_string())?;
        WaitForSingleObject(info.hProcess, INFINITE);
        let mut code = 1u32;
        let _ = GetExitCodeProcess(info.hProcess, &mut code);
        let _ = CloseHandle(info.hProcess);
        if code != 0 {
            return Err(format!("管理者の側の作業に失敗しました (終了コード {code})。%TEMP%\\tuinazookey-setup.logを見てください。"));
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ 管理者の側

fn setup_log(s: &str) {
    use std::io::Write;
    let p = std::env::temp_dir().join("tuinazookey-setup.log");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
        let _ = writeln!(f, "{s}");
    }
}

fn machine_install(src: &Path) -> Result<(), String> {
    let r = machine_install_inner(src);
    if let Err(e) = &r {
        setup_log(&format!("install: {e}"));
    }
    r
}

fn machine_install_inner(src: &Path) -> Result<(), String> {
    let dst = install_dir();
    // 常駐の本体を止めてから置き換える (各アプリのIMEが次の打鍵で新しい本体を起こす)
    let _ = Command::new("taskkill").args(["/F", "/IM", "tuinazookey-host.exe"]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
    std::thread::sleep(std::time::Duration::from_millis(300));
    // 前の版が残した退けたDLLを消す (使用中なら残す)
    for d in [dst.clone(), dst.join("x86")] {
        if let Ok(rd) = std::fs::read_dir(&d) {
            for ent in rd.flatten() {
                if ent.file_name().to_string_lossy().contains(".old-") {
                    let _ = std::fs::remove_file(ent.path());
                }
            }
        }
    }
    put(&src.join("tuinazookey.dll"), &dst.join("tuinazookey.dll"))?;
    put(&src.join("x86/tuinazookey.dll"), &dst.join("x86/tuinazookey.dll"))?;
    put(&src.join("tuinazookey-host.exe"), &dst.join("tuinazookey-host.exe"))?;
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    if me.parent() != Some(dst.as_path()) {
        put(&me, &dst.join("tuinazookey-setup.exe"))?;
    }
    for dir in ["assets", "data"] {
        // 配る物から外したファイル (前の版のXS6のモデルなど) は消す
        if let Ok(rd) = std::fs::read_dir(dst.join(dir)) {
            for ent in rd.flatten() {
                if ent.path().is_file() && !src.join(dir).join(ent.file_name()).exists() {
                    let _ = std::fs::remove_file(ent.path());
                }
            }
        }
        copy_dir(&src.join(dir), &dst.join(dir))?;
    }
    for ent in std::fs::read_dir(src).map_err(|e| e.to_string())?.flatten() {
        let n = ent.file_name().to_string_lossy().to_string();
        if n.ends_with(".txt") || n.ends_with(".md") {
            put(&ent.path(), &dst.join(&n))?;
        }
    }
    regsvr(r"System32", &dst.join("tuinazookey.dll"), false)?;
    regsvr(r"SysWOW64", &dst.join("x86/tuinazookey.dll"), false)?;
    write_uninstall_entry(&dst)?;
    Ok(())
}

fn machine_uninstall() -> Result<(), String> {
    let dst = install_dir();
    let _ = Command::new("taskkill").args(["/F", "/IM", "tuinazookey-host.exe"]).status();
    let _ = regsvr(r"System32", &dst.join("tuinazookey.dll"), true);
    let _ = regsvr(r"SysWOW64", &dst.join("x86/tuinazookey.dll"), true);
    delete_tree(HKEY_LOCAL_MACHINE, UNINSTALL_KEY);
    remove_all(&dst);
    Ok(())
}

fn regsvr(sysdir: &str, dll: &Path, unregister: bool) -> Result<(), String> {
    let windir = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let exe = PathBuf::from(windir).join(sysdir).join("regsvr32.exe");
    let mut c = Command::new(exe);
    c.arg("/s");
    if unregister {
        c.arg("/u");
    }
    let st = c.arg(dll).status().map_err(|e| e.to_string())?;
    if !st.success() {
        return Err(format!("regsvr32 {} が {:?} で終わった", dll.display(), st.code()));
    }
    Ok(())
}

/// 使用中のファイルは上書きできないので、名前を変えて退けてから置く。
fn put(from: &Path, to: &Path) -> Result<(), String> {
    if let Some(d) = to.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    if to.exists() && std::fs::remove_file(to).is_err() {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
        let ext = to.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
        std::fs::rename(to, to.with_extension(format!("{ext}.old-{stamp}"))).map_err(|e| format!("{}: {e}", to.display()))?;
    }
    std::fs::copy(from, to).map(|_| ()).map_err(|e| format!("{} → {}: {e}", from.display(), to.display()))
}

fn copy_dir(from: &Path, to: &Path) -> Result<(), String> {
    for ent in std::fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))?.flatten() {
        let p = ent.path();
        if p.is_dir() {
            copy_dir(&p, &to.join(ent.file_name()))?;
        } else {
            put(&p, &to.join(ent.file_name()))?;
        }
    }
    Ok(())
}

/// 消せるものは今消し、使用中のものは再起動の時に消す。
fn remove_all(dir: &Path) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for ent in rd.flatten() {
        let p = ent.path();
        if p.is_dir() {
            remove_all(&p);
        } else if std::fs::remove_file(&p).is_err() {
            unsafe {
                let _ = MoveFileExW(&HSTRING::from(p.as_os_str()), PCWSTR::null(), MOVEFILE_DELAY_UNTIL_REBOOT);
            }
        }
    }
    if std::fs::remove_dir(dir).is_err() {
        unsafe {
            let _ = MoveFileExW(&HSTRING::from(dir.as_os_str()), PCWSTR::null(), MOVEFILE_DELAY_UNTIL_REBOOT);
        }
    }
}

// ------------------------------------------------------------------ レジストリ

fn delete_tree(root: HKEY, path: &str) {
    unsafe {
        let _ = RegDeleteTreeW(root, &HSTRING::from(path));
        let _ = RegDeleteKeyW(root, &HSTRING::from(path));
    }
}

fn set_str(key: HKEY, name: &str, value: &str) -> Result<(), String> {
    let v: Vec<u16> = value.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let bytes = std::slice::from_raw_parts(v.as_ptr() as *const u8, v.len() * 2);
        RegSetValueExW(key, &HSTRING::from(name), 0, REG_SZ, Some(bytes)).ok().map_err(|e| e.to_string())
    }
}

fn set_dword(key: HKEY, name: &str, value: u32) -> Result<(), String> {
    unsafe { RegSetValueExW(key, &HSTRING::from(name), 0, REG_DWORD, Some(&value.to_le_bytes())).ok().map_err(|e| e.to_string()) }
}

/// 「設定 → アプリ」の一覧に出す。
fn write_uninstall_entry(dst: &Path) -> Result<(), String> {
    unsafe {
        let mut key = HKEY::default();
        RegCreateKeyExW(HKEY_LOCAL_MACHINE, &HSTRING::from(UNINSTALL_KEY), 0, None, REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut key, None)
            .ok()
            .map_err(|e| e.to_string())?;
        let setup = dst.join("tuinazookey-setup.exe");
        let r = (|| {
            set_str(key, "DisplayName", "Tuinazookey日本語入力")?;
            set_str(key, "DisplayVersion", VERSION)?;
            set_str(key, "Publisher", "Tuinazookey for Windows")?;
            set_str(key, "InstallLocation", &dst.display().to_string())?;
            set_str(key, "DisplayIcon", &format!("{},0", dst.join("tuinazookey.dll").display()))?;
            set_str(key, "UninstallString", &format!("\"{}\" --uninstall", setup.display()))?;
            set_str(key, "QuietUninstallString", &format!("\"{}\" --uninstall --quiet", setup.display()))?;
            set_dword(key, "NoModify", 1)?;
            set_dword(key, "NoRepair", 1)?;
            let mb = dir_size(dst) / 1024;
            set_dword(key, "EstimatedSize", mb as u32)
        })();
        let _ = RegCloseKey(key);
        r
    }
}

fn dir_size(d: &Path) -> u64 {
    std::fs::read_dir(d)
        .map(|rd| rd.flatten().map(|e| if e.path().is_dir() { dir_size(&e.path()) } else { e.metadata().map(|m| m.len()).unwrap_or(0) }).sum())
        .unwrap_or(0)
}
