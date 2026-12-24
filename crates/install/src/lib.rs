//! 配置と更新の共通処理。
//!
//! 置き場所は `%LOCALAPPDATA%\TuinazooKey\`。中は3つに分ける。
//!
//!   app\<版>\    DLL・本体・同梱データ。版ごとに丸ごと置く
//!   user\        設定・学習・ユーザ辞書。バックアップはここをコピーする
//!   cache\       索引など、消しても作り直せる物
//!
//! 登録はHKCUのCOM (CLSID) と入力プロファイルだけ。管理者の権限は要らない。
//! 版を上げるときは `app\<新しい版>\` を足してCLSIDを向け直す。実行中のアプリは
//! 前のDLLを持ったまま動き続け、次に起動したアプリから新しい版になる。

use std::path::{Path, PathBuf};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::*;

pub mod apply;
pub mod hash;
pub mod json;
pub mod release;
pub mod manifest;
pub mod net;
pub mod partial;
pub mod ui;

pub const CLSID_STR: &str = "{B3B0E2B4-6C2A-4B2E-9C6E-2B0F2E4D7A11}";
pub const PROFILE_STR: &str = "{9E3A2F11-7C4B-4D2A-8E61-5D0B3C7A9F22}";
pub const NAME: &str = "TuinazooKey";
pub const LANG_SPEC: &str = "0411";

// ------------------------------------------------------------------ 置き場所

/// `%LOCALAPPDATA%\TuinazooKey`。TZK_ROOTで差し替えられる (試験用)。
pub fn root() -> PathBuf {
    if let Some(d) = std::env::var_os("TZK_ROOT") {
        return PathBuf::from(d);
    }
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| std::env::temp_dir().display().to_string());
    PathBuf::from(base).join(NAME)
}

pub fn app_dir() -> PathBuf {
    root().join("app")
}

pub fn version_dir(ver: &str) -> PathBuf {
    app_dir().join(ver)
}

/// 設定と学習。旧 `%APPDATA%\TuinazookeyWin` から1回だけ写す。
pub fn user_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("TZK_USER_DIR") {
        return PathBuf::from(d);
    }
    let d = root().join("user");
    migrate_user_dir(&d);
    d
}

pub fn cache_dir() -> PathBuf {
    root().join("cache")
}

/// 設定と学習を旧フォルダから写す (新しい側に無いファイルだけ)。1プロセス1回。
pub fn migrate_user_dir(to: &Path) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        if std::env::var_os("TZK_USER_DIR").is_some() {
            return;
        }
        let _ = std::fs::create_dir_all(to);
        let Some(base) = std::env::var_os("APPDATA") else { return };
        let old = PathBuf::from(base).join("TuinazookeyWin");
        if !old.is_dir() {
            return;
        }
        copy_missing(&old, to);
    });
}

fn copy_missing(from: &Path, to: &Path) {
    let Ok(rd) = std::fs::read_dir(from) else { return };
    for ent in rd.flatten() {
        let src = ent.path();
        let dst = to.join(ent.file_name());
        match std::fs::metadata(&src) {
            Ok(m) if m.is_dir() => {
                let _ = std::fs::create_dir_all(&dst);
                copy_missing(&src, &dst);
            }
            Ok(m) if m.is_file() && !dst.exists() => {
                let _ = std::fs::copy(&src, &dst);
            }
            _ => {}
        }
    }
}

// ------------------------------------------------------------------ レジストリ

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn open_key(root: HKEY, path: &str, create: bool) -> Option<HKEY> {
    let p = wide(path);
    let mut key = HKEY::default();
    let r = unsafe {
        if create {
            RegCreateKeyExW(root, PCWSTR(p.as_ptr()), 0, None, REG_OPTION_NON_VOLATILE, KEY_READ | KEY_WRITE, None, &mut key, None)
        } else {
            RegOpenKeyExW(root, PCWSTR(p.as_ptr()), 0, KEY_READ, &mut key)
        }
    };
    r.is_ok().then_some(key)
}

fn get_sz(root: HKEY, path: &str, name: Option<&str>) -> Option<String> {
    let key = open_key(root, path, false)?;
    let n = name.map(wide);
    let mut len = 0u32;
    let ok = unsafe { RegGetValueW(root, &HSTRING::from(path), n.as_ref().map(|x| PCWSTR(x.as_ptr())).unwrap_or(PCWSTR::null()), RRF_RT_REG_SZ, None, None, Some(&mut len)) };
    if ok.is_err() || len == 0 {
        let _ = unsafe { RegCloseKey(key) };
        return None;
    }
    let mut buf = vec![0u16; (len as usize + 1) / 2 + 1];
    let mut got = (buf.len() * 2) as u32;
    let r = unsafe {
        RegGetValueW(
            root,
            &HSTRING::from(path),
            n.as_ref().map(|x| PCWSTR(x.as_ptr())).unwrap_or(PCWSTR::null()),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut core::ffi::c_void),
            Some(&mut got),
        )
    };
    let _ = unsafe { RegCloseKey(key) };
    if r.is_err() {
        return None;
    }
    let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..end]))
}

pub fn set_sz(root: HKEY, path: &str, name: Option<&str>, value: &str) -> Result<(), String> {
    let key = open_key(root, path, true).ok_or_else(|| format!("レジストリを開けませんでした：{path}"))?;
    let v = wide(value);
    let bytes = unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, v.len() * 2) };
    let n = name.map(wide);
    let r = unsafe { RegSetValueExW(key, n.as_ref().map(|x| PCWSTR(x.as_ptr())).unwrap_or(PCWSTR::null()), 0, REG_SZ, Some(bytes)) };
    let _ = unsafe { RegCloseKey(key) };
    r.ok().map_err(|e| format!("レジストリに書けませんでした：{e}"))
}

fn delete_tree(root: HKEY, path: &str) {
    let p = wide(path);
    let _ = unsafe { RegDeleteTreeW(root, PCWSTR(p.as_ptr())) };
}

/// いま使われている版のフォルダ。HKCUの登録から読み、無ければHKLM (0.1.0の置き方) と
/// Program Files も見る。TZK_CURRENT_BUNDLE で差し替えられる (試験用)。
pub fn current_bundle() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("TZK_CURRENT_BUNDLE") {
        return Some(PathBuf::from(d));
    }
    let base = format!(r"Software\Classes\CLSID\{CLSID_STR}\InprocServer32");
    let wow = format!(r"Software\Classes\WOW6432Node\CLSID\{CLSID_STR}\InprocServer32");
    let dll = get_sz(HKEY_CURRENT_USER, &base, None)
        .or_else(|| get_sz(HKEY_LOCAL_MACHINE, &base, None))
        .or_else(|| get_sz(HKEY_LOCAL_MACHINE, &wow, None));
    if let Some(dll) = dll {
        let dir = PathBuf::from(dll).parent()?.to_path_buf();
        // 32bitのDLLから見た時は x86 の上
        if dir.file_name().map(|n| n.eq_ignore_ascii_case("x86")).unwrap_or(false) {
            return dir.parent().map(Path::to_path_buf);
        }
        return Some(dir);
    }
    // 0.1.0 は Program Files に置いた
    let base = std::env::var_os("ProgramW6432").or_else(|| std::env::var_os("ProgramFiles"))?;
    let p = PathBuf::from(base).join("Tuinazookey");
    p.join("tuinazookey.dll").exists().then_some(p)
}

pub fn installed_version() -> Option<String> {
    let dir = current_bundle()?;
    let name = dir.file_name()?.to_string_lossy().to_string();
    if name.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false) {
        return Some(name);
    }
    // 版のフォルダを持たない古い置き方 (0.1.0のProgram Files) は、版が読めない。
    // 0.1.0のDLLは版の情報が 0.2.0 になっていて当てにならないので、古いとみなして更新させる。
    Some("0.0.0".into())
}

#[allow(dead_code)]
/// DLLの版 (ファイルの版の情報)。0.1.0のように版のフォルダを持たない物でも読める。
pub fn version_of_dll(p: &Path) -> Option<String> {
    use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
    unsafe {
        let name = HSTRING::from(p.as_os_str());
        let size = GetFileVersionInfoSizeW(&name, None);
        if size == 0 {
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        if GetFileVersionInfoW(&name, 0, size, buf.as_mut_ptr() as *mut _).is_err() {
            return None;
        }
        let sub = windows::core::HSTRING::from(r"\");
        let mut ptr: *mut core::ffi::c_void = std::ptr::null_mut();
        let mut len = 0u32;
        if !VerQueryValueW(buf.as_ptr() as *const _, &sub, &mut ptr, &mut len).as_bool() || ptr.is_null() {
            return None;
        }
        let fixed = &*(ptr as *const windows::Win32::Storage::FileSystem::VS_FIXEDFILEINFO);
        if fixed.dwSignature != 0xFEEF04BD {
            return None;
        }
        let ms = fixed.dwFileVersionMS;
        let ls = fixed.dwFileVersionLS;
        Some(format!("{}.{}.{}", (ms >> 16) & 0xffff, ms & 0xffff, (ls >> 16) & 0xffff))
    }
}

/// ARMのPCで、64bitの登録に書くDLL。ARMのPCではARMのアプリもx64のアプリも同じ登録を見るので、
/// どちらからも読めて、ARMなら `tuinazookey_arm64.dll`、x64なら `tuinazookey.dll` へつなぐ物を登録する。
pub const DLL_ARM64X: &str = "tuinazookey_arm64x.dll";

/// PCがARM64か。x64で作ったsetupもARMのPCで動く (エミュレーション) ので、自分の種類では決めない。
pub fn native_arm64() -> bool {
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows::Win32::System::Threading::GetCurrentProcess;
    type Fn2 = unsafe extern "system" fn(HANDLE, *mut u16, *mut u16) -> BOOL;
    const IMAGE_FILE_MACHINE_ARM64: u16 = 0xAA64;
    unsafe {
        // 古いWindows10には無い関数なので、名前で探す
        let Some(p) = GetModuleHandleW(w!("kernel32.dll")).ok().and_then(|m| GetProcAddress(m, windows::core::s!("IsWow64Process2"))) else { return false };
        let f: Fn2 = std::mem::transmute(p);
        let (mut me, mut pc) = (0u16, 0u16);
        f(GetCurrentProcess(), &mut me, &mut pc).as_bool() && pc == IMAGE_FILE_MACHINE_ARM64
    }
}

/// この版のフォルダの中で、64bitの登録に書くDLL。
pub fn dll64_in(dir: &Path) -> PathBuf {
    dll64_for(dir, native_arm64())
}

fn dll64_for(dir: &Path, arm: bool) -> PathBuf {
    let a = dir.join(DLL_ARM64X);
    if arm && a.exists() {
        a
    } else {
        dir.join("tuinazookey.dll")
    }
}

/// CLSIDの登録を、この版のフォルダのDLLへ向ける。64bitと32bitを別々の場所に書く。
pub fn set_install(dir: &Path) -> Result<(), String> {
    let (dll64, dll32) = (dll64_in(dir), dir.join("x86").join("tuinazookey.dll"));
    let base = format!(r"Software\Classes\CLSID\{CLSID_STR}");
    set_sz(HKEY_CURRENT_USER, &base, None, NAME)?;
    set_sz(HKEY_CURRENT_USER, &format!("{base}\\InprocServer32"), None, &dll64.display().to_string())?;
    set_sz(HKEY_CURRENT_USER, &format!("{base}\\InprocServer32"), Some("ThreadingModel"), "Apartment")?;
    let wow = format!(r"Software\Classes\WOW6432Node\CLSID\{CLSID_STR}");
    set_sz(HKEY_CURRENT_USER, &wow, None, NAME)?;
    set_sz(HKEY_CURRENT_USER, &format!("{wow}\\InprocServer32"), None, &dll32.display().to_string())?;
    set_sz(HKEY_CURRENT_USER, &format!("{wow}\\InprocServer32"), Some("ThreadingModel"), "Apartment")?;
    Ok(())
}

pub fn clear_install() {
    delete_tree(HKEY_CURRENT_USER, &format!(r"Software\Classes\CLSID\{CLSID_STR}"));
    delete_tree(HKEY_CURRENT_USER, &format!(r"Software\Classes\WOW6432Node\CLSID\{CLSID_STR}"));
}

const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\TuinazooKey";

pub fn write_uninstall(ver: &str, setup: &Path) {
    let dir = setup.parent().map(|p| p.display().to_string()).unwrap_or_default();
    let _ = set_sz(HKEY_CURRENT_USER, UNINSTALL_KEY, Some("DisplayName"), "TuinazooKey for Windows");
    let _ = set_sz(HKEY_CURRENT_USER, UNINSTALL_KEY, Some("DisplayVersion"), ver);
    let _ = set_sz(HKEY_CURRENT_USER, UNINSTALL_KEY, Some("Publisher"), "TuinazooKey for Windows");
    let _ = set_sz(HKEY_CURRENT_USER, UNINSTALL_KEY, Some("InstallLocation"), &dir);
    let _ = set_sz(HKEY_CURRENT_USER, UNINSTALL_KEY, Some("DisplayIcon"), &setup.display().to_string());
    let _ = set_sz(HKEY_CURRENT_USER, UNINSTALL_KEY, Some("UninstallString"), &format!("\"{}\" --uninstall", setup.display()));
    let _ = set_sz(HKEY_CURRENT_USER, UNINSTALL_KEY, Some("QuietUninstallString"), &format!("\"{}\" --uninstall --quiet", setup.display()));
    let _ = set_sz(HKEY_CURRENT_USER, UNINSTALL_KEY, Some("NoModify"), "1");
    let _ = set_sz(HKEY_CURRENT_USER, UNINSTALL_KEY, Some("NoRepair"), "1");
}

pub fn remove_uninstall() {
    delete_tree(HKEY_CURRENT_USER, UNINSTALL_KEY);
}

// ------------------------------------------------------------------ 入力プロファイル

type InstallLayoutFn = unsafe extern "system" fn(PCWSTR, u32) -> BOOL;

fn layout_call(remove: bool) -> Result<(), String> {
    unsafe {
        let m = windows::Win32::System::LibraryLoader::LoadLibraryW(w!("input.dll")).map_err(|e| e.to_string())?;
        let p = windows::Win32::System::LibraryLoader::GetProcAddress(m, windows::core::s!("InstallLayoutOrTip")).ok_or("InstallLayoutOrTipが見つかりません")?;
        let f: InstallLayoutFn = std::mem::transmute(p);
        let spec = HSTRING::from(format!("{LANG_SPEC}:{CLSID_STR}{PROFILE_STR}"));
        // 1 = ILOT_UNINSTALL
        if !f(PCWSTR(spec.as_ptr()), if remove { 1 } else { 0 }).as_bool() {
            return Err("入力方式の一覧に登録できませんでした".into());
        }
        let _ = windows::Win32::Foundation::FreeLibrary(m);
    }
    Ok(())
}

pub fn register_layout() -> Result<(), String> {
    layout_call(false)
}

pub fn unregister_layout() -> Result<(), String> {
    layout_call(true)
}

// ------------------------------------------------------------------ ファイル

/// 前の版にあって中身が同じ物はハードリンクで済ませ、それ以外を写す。
pub fn install_tree(src: &Path, dst: &Path, prev: Option<&Path>) -> Result<u64, String> {
    std::fs::create_dir_all(dst).map_err(|e| format!("{}: {e}", dst.display()))?;
    let mut n = 0u64;
    let mut stack = vec![PathBuf::new()];
    while let Some(rel) = stack.pop() {
        let dir = src.join(&rel);
        let rd = std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        for ent in rd.flatten() {
            let name = ent.file_name();
            let r = rel.join(&name);
            let from = src.join(&r);
            let to = dst.join(&r);
            let m = ent.metadata().map_err(|e| e.to_string())?;
            if m.is_dir() {
                std::fs::create_dir_all(&to).map_err(|e| format!("{}: {e}", to.display()))?;
                stack.push(r);
                continue;
            }
            if let Some(d) = to.parent() {
                std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
            }
            // 残っていたファイルが前の版とのハードリンクだと、上書きが前の版まで変えてしまう
            let _ = std::fs::remove_file(&to);
            let same = prev
                .map(|p| p.join(&r))
                .map(|p| same_content(&p, &from) && std::fs::hard_link(&p, &to).is_ok())
                .unwrap_or(false);
            if !same {
                if let Err(e) = std::fs::copy(&from, &to) {
                    // 使用中のDLLは上書きできないので、名前を変えて退けてから写す
                    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
                    let ext = to.extension().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
                    let old = to.with_extension(format!("{ext}.old-{stamp}"));
                    if std::fs::rename(&to, &old).is_err() {
                        return Err(format!("{} → {}: {e}", from.display(), to.display()));
                    }
                    std::fs::copy(&from, &to).map_err(|e2| format!("{} → {}: {e2}", from.display(), to.display()))?;
                }
            }
            n += m.len();
        }
    }
    Ok(n)
}

/// 2つのファイルの中身が同じか。大きさだけでは、同じ大きさで中身が違う物 (setupなど) を取り違える。
fn same_content(a: &Path, b: &Path) -> bool {
    use std::io::Read;
    let (Ok(mut x), Ok(mut y)) = (std::fs::File::open(a), std::fs::File::open(b)) else { return false };
    match (x.metadata(), y.metadata()) {
        (Ok(m), Ok(n)) if m.is_file() && n.is_file() && m.len() == n.len() => {}
        _ => return false,
    }
    let (mut p, mut q) = (vec![0u8; 1 << 20], vec![0u8; 1 << 20]);
    loop {
        let Ok(n) = x.read(&mut p) else { return false };
        if n == 0 {
            return matches!(y.read(&mut q), Ok(0));
        }
        if y.read_exact(&mut q[..n]).is_err() || p[..n] != q[..n] {
            return false;
        }
    }
}

pub fn remove_tree(p: &Path) {
    let _ = std::fs::remove_dir_all(p);
}

/// 前の版が退けた `.old-` のファイルを消す (使用中なら残す)。
pub fn cleanup_old_files(dir: &Path) {
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for ent in rd.flatten() {
            let p = ent.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.file_name().map(|n| n.to_string_lossy().contains(".old-")).unwrap_or(false) {
                let _ = std::fs::remove_file(p);
            }
        }
    }
}

/// 古い版のフォルダを消す。いま使う版とその1つ前、まだアプリが読み込んでいる版は残す。
/// Windowsの登録が指すフォルダは消さず、いまの版の中身に置き換える。
pub fn cleanup_versions(keep: &str) {
    cleanup_versions_in(&app_dir(), keep, &registered_paths());
}

/// 機械側 (HKLM) の登録が指すファイル。最初に入れた時に1回だけ書かれ、版を上げても変わらない。
/// 入力方式のアイコンと、管理者として動くアプリのDLLはここから読まれる。
fn registered_paths() -> Vec<PathBuf> {
    let tip = format!(r"Software\Microsoft\CTF\TIP\{CLSID_STR}\LanguageProfile\0x00000411\{PROFILE_STR}");
    let com = format!(r"Software\Classes\CLSID\{CLSID_STR}\InprocServer32");
    let wow = format!(r"Software\Classes\WOW6432Node\CLSID\{CLSID_STR}\InprocServer32");
    [(tip, Some("IconFile")), (com, None), (wow, None)].iter().filter_map(|(k, n)| get_sz(HKEY_LOCAL_MACHINE, k, *n)).map(PathBuf::from).collect()
}

/// 登録が指すファイルを含む、appの直下のフォルダの名前。
fn registered_dirs(app: &Path, files: &[PathBuf]) -> Vec<String> {
    let base = format!("{}\\", app.display()).to_lowercase();
    let mut v: Vec<String> = files
        .iter()
        .filter_map(|f| f.display().to_string().to_lowercase().strip_prefix(&base).and_then(|r| r.split('\\').next().map(str::to_string)))
        .filter(|n| n.starts_with(|c: char| c.is_ascii_digit()))
        .collect();
    v.sort();
    v.dedup();
    v
}

fn cleanup_versions_in(app: &Path, keep: &str, registered: &[PathBuf]) {
    let fixed = registered_dirs(app, registered);
    refresh_registered(app, keep, &fixed);
    let Ok(rd) = std::fs::read_dir(app) else { return };
    let mut vers: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    for e in rd.flatten() {
        let (path, name) = (e.path(), e.file_name().to_string_lossy().to_string());
        // 版の名前でない物 (落とした物を置く download など) は数えないし、消さない
        if !path.is_dir() || name == keep || fixed.contains(&name.to_lowercase()) || !name.starts_with(|c: char| c.is_ascii_digit()) {
            continue;
        }
        if name.ends_with(".tmp") {
            remove_tree(&path);
            continue;
        }
        if let Ok(t) = e.metadata().and_then(|m| m.modified()) {
            vers.push((t, path));
        }
    }
    vers.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, path) in vers.into_iter().skip(1) {
        // 開いたままのアプリは、このフォルダの本体と辞書をまだ使う
        if !dll_in_use(&path) {
            remove_tree(&path);
        }
    }
}

/// 変換プロセスを、いま入れた版 (dir) に入れ替える。
/// 前の版のものを先に止めると、開いたままのアプリがすぐ前の版のものを起こす。新しい版を先に起動しておけば、
/// 前の版が終わった時に前の版のパイプの名前も引き継ぐので、変換プロセスは1つで済む。
pub fn switch_host(dir: &Path) {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
    // 呼んだ側が子プロセスの終わりまで待つことがあるので、できればジョブから外して起動する
    let start = || [DETACHED_PROCESS | CREATE_BREAKAWAY_FROM_JOB, DETACHED_PROCESS].into_iter().find_map(|flags| {
        Command::new(dir.join("tuinazookey-host.exe"))
            // 版のフォルダをつかんだままにしない
            .current_dir(app_dir())
            .creation_flags(flags)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()
    });
    let Some(mut new) = start() else { return };
    std::thread::sleep(std::time::Duration::from_millis(500));
    let _ = Command::new("taskkill")
        .args(["/F", "/IM", "tuinazookey-host.exe", "/FI", &format!("PID ne {}", new.id())])
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    // 同じ版の古いものが動いていると、新しいものは何もせずに終わっている
    if !matches!(new.try_wait(), Ok(None)) {
        let _ = start();
    }
}

/// Windowsの登録が指すフォルダを、いまの版の中身にそろえる。変換プロセスが起動した後に呼ぶ。直したフォルダの名前を返す。
/// 0.2.4までの更新プログラムは登録を見ずに古い版を消すので、そこから更新した人は、ここで直さないと
/// Windowsの「設定」などが前の版で動くか、入力できなくなる。
pub fn repair_registered(version: &str) -> Vec<String> {
    let cur = version_dir(version);
    let is_cur = |d: Option<PathBuf>| d.is_some_and(|d| d.as_os_str().eq_ignore_ascii_case(cur.as_os_str()));
    let here = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
    // 開発中のビルドと、もう次の版に更新された後は触らない
    if in_package() || !is_cur(here) || !is_cur(current_bundle()) {
        return Vec::new();
    }
    let app = app_dir();
    let fixed = registered_dirs(&app, &registered_paths());
    refresh_registered(&app, version, &fixed)
}

/// ストアアプリから起動されたか。その時の書き込みは、そのアプリ専用の写しに入り、ほかのアプリからは見えない。
fn in_package() -> bool {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentPackageFullName(len: *mut u32, name: *mut u16) -> u32;
    }
    const APPMODEL_ERROR_NO_PACKAGE: u32 = 15700;
    let mut n = 0u32;
    unsafe { GetCurrentPackageFullName(&mut n, std::ptr::null_mut()) != APPMODEL_ERROR_NO_PACKAGE }
}

/// app の下の names のフォルダを、版 keep の中身にする。直したフォルダの名前を返す。
fn refresh_registered(app: &Path, keep: &str, names: &[String]) -> Vec<String> {
    let cur = app.join(keep);
    if !cur.join("tuinazookey.dll").exists() {
        return Vec::new();
    }
    let mut done = Vec::new();
    for name in names.iter().filter(|n| *n != keep) {
        let dir = app.join(name);
        cleanup_old_files(&dir);
        if same_tree(&cur, &dir) {
            continue;
        }
        if old_dll_in_use(&cur, &dir) {
            // ここで飛ばすと、Windowsの「設定」などが前の版のDLLを読み続ける (2026-12-24)。
            // 前の版の本体と辞書は、読み込み済みのアプリがまだ使うので残す
            if !refresh_dlls(&cur, &dir) {
                continue;
            }
        } else {
            remove_tree(&dir);
            // 中身はハードリンクなので、置き場所は増えない
            let _ = install_tree(&cur, &dir, Some(&cur));
        }
        done.push(name.clone());
    }
    done
}

/// 同じファイル (ハードリンク) か、中身が同じか。
fn same_file(a: &Path, b: &Path) -> bool {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION};
    let id = |p: &Path| {
        let f = std::fs::File::open(p).ok()?;
        let mut i = BY_HANDLE_FILE_INFORMATION::default();
        unsafe { GetFileInformationByHandle(windows::Win32::Foundation::HANDLE(f.as_raw_handle() as _), &mut i) }.ok()?;
        Some((i.dwVolumeSerialNumber, i.nFileIndexHigh, i.nFileIndexLow))
    };
    matches!((id(a), id(b)), (Some(x), Some(y)) if x == y) || same_content(a, b)
}

/// cur のファイルが全部、dir にも同じ中身であるか。
fn same_tree(cur: &Path, dir: &Path) -> bool {
    let mut stack = vec![PathBuf::new()];
    while let Some(rel) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(cur.join(&rel)) else { return false };
        for ent in rd.flatten() {
            let r = rel.join(ent.file_name());
            if ent.path().is_dir() {
                stack.push(r);
            } else if !same_file(&ent.path(), &dir.join(&r)) {
                return false;
            }
        }
    }
    true
}

/// dir の、curとは違う版のDLLを、まだアプリが使っているか。
/// 今の版のDLLはcurとハードリンクでつながり、ほぼいつも使用中に見えるので数えない。
fn old_dll_in_use(cur: &Path, dir: &Path) -> bool {
    let left = |d: PathBuf| std::fs::read_dir(d).map(|r| r.flatten().any(|e| e.file_name().to_string_lossy().contains(".dll.old-"))).unwrap_or(false);
    APP_DLLS.iter().any(|n| locked(&dir.join(n)) && !same_file(&cur.join(n), &dir.join(n))) || left(dir.to_path_buf()) || left(dir.join("x86"))
}

/// アプリに読み込まれるDLL (64bit・32bit・ARM)。
const APP_DLLS: [&str; 4] = ["tuinazookey.dll", "x86/tuinazookey.dll", "tuinazookey_arm64.dll", DLL_ARM64X];

/// dirのDLLだけをcurの物に替える。使用中のDLLは名前を変えて退ける (読み込み済みのアプリはそのまま動く)。
/// 替えた物があればtrue。
fn refresh_dlls(cur: &Path, dir: &Path) -> bool {
    let mut any = false;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    for n in APP_DLLS {
        let (from, to) = (cur.join(n), dir.join(n));
        if !from.exists() || same_file(&from, &to) {
            continue;
        }
        any = true;
        if let Some(d) = to.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let old = to.with_extension(format!("dll.old-{stamp}"));
        let moved = to.exists() && std::fs::rename(&to, &old).is_ok();
        if std::fs::hard_link(&from, &to).is_err() && std::fs::copy(&from, &to).is_err() && moved {
            // 置けなければ元に戻す。DLLが無いと、そこから読むアプリで入力できなくなる
            let _ = std::fs::rename(&old, &to);
        }
        let _ = std::fs::remove_file(&old);
    }
    any
}

/// この版のDLLを読み込んでいるアプリがあるか (読み込まれているDLLは書き込み用に開けない)。
fn dll_in_use(dir: &Path) -> bool {
    APP_DLLS.iter().any(|n| locked(&dir.join(n)))
}

fn locked(f: &Path) -> bool {
    f.exists() && std::fs::OpenOptions::new().write(true).open(f).is_err()
}

// ------------------------------------------------------------------ 版の比較

/// aがbより新しいか (1.2.10 > 1.2.9)。
pub fn newer(a: &str, b: &str) -> bool {
    let num = |s: &str| -> Vec<u64> {
        s.split(|c: char| !c.is_ascii_digit())
            .filter(|x| !x.is_empty())
            .map(|x| x.parse().unwrap_or(0))
            .collect()
    };
    let (x, y) = (num(a), num(b));
    for i in 0..x.len().max(y.len()) {
        let (p, q) = (x.get(i).copied().unwrap_or(0), y.get(i).copied().unwrap_or(0));
        if p != q {
            return p > q;
        }
    }
    false
}

/// 新しいDLLを実際に読み込んで、版の文字列を確かめる。
pub fn self_test(dll: &Path, want: &str) -> Result<(), String> {
    type VerFn = unsafe extern "system" fn(*mut u16, i32) -> i32;
    unsafe {
        let h = windows::Win32::System::LibraryLoader::LoadLibraryW(&HSTRING::from(dll.as_os_str())).map_err(|e| format!("新しいDLLを読み込めません：{e}"))?;
        let p = windows::Win32::System::LibraryLoader::GetProcAddress(h, windows::core::s!("TzkVersionString"));
        let Some(p) = p else {
            let _ = windows::Win32::Foundation::FreeLibrary(h);
            return Err("新しいDLLに版の情報がありません".into());
        };
        let f: VerFn = std::mem::transmute(p);
        let mut buf = [0u16; 64];
        let n = f(buf.as_mut_ptr(), buf.len() as i32);
        let _ = windows::Win32::Foundation::FreeLibrary(h);
        if n <= 0 {
            return Err("新しいDLLが版を答えません".into());
        }
        let got = String::from_utf16_lossy(&buf[..(n as usize).min(buf.len())]);
        if got.trim() != want {
            return Err(format!("新しいDLLの版が {} でした（{} を期待）", got.trim(), want));
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ 小さな表示

pub fn message(text: &str, error: bool) {
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::*;
        MessageBoxW(None, &HSTRING::from(text), w!("TuinazooKey"), MB_OK | if error { MB_ICONERROR } else { MB_ICONINFORMATION });
    }
}




/// 更新で落とした配布の一式 (app\download) を消す。インストーラーがそこから動くので、
/// 落としてから1時間たった物だけ (入れている途中の物は消さない)。
pub fn cleanup_download() {
    let d = app_dir().join("download");
    let old = std::fs::metadata(&d)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .map(|e| e.as_secs() > 3600)
        .unwrap_or(false);
    if old {
        remove_tree(&d);
    }
}

#[cfg(test)]
mod update_tests {
    use super::*;

    /// ARMのPCだけ、つなぐDLLを登録する。つなぐDLLの無い古い一式ならx64のまま。
    #[test]
    fn arm_registers_the_bridge() {
        let d = temp("arm");
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(dll64_for(&d, true), d.join("tuinazookey.dll"));
        std::fs::write(d.join(DLL_ARM64X), "x").unwrap();
        assert_eq!(dll64_for(&d, true), d.join(DLL_ARM64X));
        assert_eq!(dll64_for(&d, false), d.join("tuinazookey.dll"));
        remove_tree(&d);
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tzk-install-{name}-{}", std::process::id()));
        remove_tree(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn same_size_different_content_is_copied() {
        let d = temp("same-size");
        let (src, prev, dst) = (d.join("src"), d.join("prev"), d.join("dst"));
        for (dir, setup) in [(&src, "new!"), (&prev, "old!")] {
            std::fs::create_dir_all(dir).unwrap();
            std::fs::write(dir.join("setup.exe"), setup).unwrap();
            std::fs::write(dir.join("dict"), "same").unwrap();
        }
        install_tree(&src, &dst, Some(&prev)).unwrap();
        assert_eq!(std::fs::read_to_string(dst.join("setup.exe")).unwrap(), "new!");
        assert_eq!(std::fs::read_to_string(dst.join("dict")).unwrap(), "same");
        assert_eq!(std::fs::read_to_string(prev.join("setup.exe")).unwrap(), "old!");
        remove_tree(&d);
    }

    #[test]
    fn cleanup_keeps_previous_and_in_use() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = temp("cleanup");
        for v in ["0.2.0", "0.2.1", "0.2.2", "0.2.3", "download", "0.2.4", "0.2.5.tmp"] {
            std::fs::create_dir_all(d.join(v)).unwrap();
            std::fs::write(d.join(v).join("tuinazookey.dll"), v).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        // 0.2.0 はアプリが読み込んだまま (書き込みを許さない開き方で代える)
        let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(d.join("0.2.0/tuinazookey.dll")).unwrap();
        cleanup_versions_in(&d, "0.2.4", &[]);
        let left = |v: &str| d.join(v).join("tuinazookey.dll").exists();
        assert!(left("0.2.4") && left("0.2.3") && left("download") && left("0.2.0"));
        assert!(!left("0.2.2") && !left("0.2.1") && !left("0.2.5.tmp"));
        drop(held);
        remove_tree(&d);
    }

    /// 登録が指す最初の版のフォルダは、消えていても今の版の中身で戻る。
    #[test]
    fn registered_version_is_kept_with_current_files() {
        let d = temp("registered");
        for v in ["0.2.1", "0.2.2", "0.2.3", "0.2.4"] {
            std::fs::create_dir_all(d.join(v).join("x86")).unwrap();
            std::fs::write(d.join(v).join("tuinazookey.dll"), v).unwrap();
            std::fs::write(d.join(v).join("x86/tuinazookey.dll"), v).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        // 0.1.1は消えた後、よそのフォルダは対象外
        let reg = [d.join("0.1.1\\x86\\tuinazookey.dll"), d.join("0.1.1\\tuinazookey.dll"), PathBuf::from("C:\\よそ\\0.1.0\\tuinazookey.dll")];
        let read = |v: &str| std::fs::read_to_string(d.join(v)).unwrap_or_default();
        for _ in 0..2 {
            cleanup_versions_in(&d, "0.2.4", &reg);
            assert_eq!((read("0.1.1/tuinazookey.dll").as_str(), read("0.1.1/x86/tuinazookey.dll").as_str()), ("0.2.4", "0.2.4"));
            assert!(read("0.2.4/tuinazookey.dll") == "0.2.4" && read("0.2.3/tuinazookey.dll") == "0.2.3" && !d.join("0.2.1").exists() && !d.join("0.2.2").exists());
        }
        // 登録先が1つ前の版の時も、今の版の中身になる
        cleanup_versions_in(&d, "0.2.4", &[d.join("0.2.3\\x86\\tuinazookey.dll")]);
        assert_eq!(read("0.2.3/x86/tuinazookey.dll"), "0.2.4");
        remove_tree(&d);
    }

    /// 登録が指すフォルダのDLLを使っているアプリがあっても、DLLは今の版になる。前の版の本体は残る。
    #[test]
    fn registered_version_in_use_gets_current_dlls() {
        use windows::Win32::System::LibraryLoader::{LoadLibraryExW, DONT_RESOLVE_DLL_REFERENCES};
        let d = temp("registered-use");
        for v in ["0.2.4", "0.2.5"] {
            std::fs::create_dir_all(d.join(v).join("x86")).unwrap();
            for f in ["tuinazookey.dll", "x86/tuinazookey.dll", "tuinazookey-host.exe"] {
                std::fs::write(d.join(v).join(f), v).unwrap();
            }
        }
        let read = |v: &str| std::fs::read_to_string(d.join(v)).unwrap_or_default();
        let load = |p: PathBuf| unsafe { LoadLibraryExW(&HSTRING::from(p.as_os_str()), None, DONT_RESOLVE_DLL_REFERENCES) }.unwrap();
        // アプリが読み込んでいるDLL。普段の更新と同じく、別のフォルダとハードリンクでつながった物にする
        let real = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32\\version.dll");
        let used = d.join("0.2.4/x86/tuinazookey.dll");
        std::fs::copy(&real, d.join("app.dll")).unwrap();
        // 今の版のDLLも、ほかのアプリが使っている
        let (new, new_reg) = (d.join("0.2.5").join(DLL_ARM64X), d.join("0.2.4").join(DLL_ARM64X));
        std::fs::copy(d.join("app.dll"), &new).unwrap();
        let held_new = load(new.clone());
        std::fs::remove_file(&used).unwrap();
        std::fs::hard_link(d.join("app.dll"), &used).unwrap();
        let held = load(d.join("app.dll"));
        assert!(dll_in_use(&d.join("0.2.4")));
        cleanup_versions_in(&d, "0.2.5", &[d.join("0.2.4\\tuinazookey.dll")]);
        assert_eq!((read("0.2.4/tuinazookey.dll").as_str(), read("0.2.4/x86/tuinazookey.dll").as_str()), ("0.2.5", "0.2.5"));
        assert!(same_file(&new, &new_reg) && locked(&new_reg));
        assert_eq!(read("0.2.4/tuinazookey-host.exe"), "0.2.4");
        assert_eq!(read("0.2.5/tuinazookey.dll"), "0.2.5");
        unsafe { windows::Win32::Foundation::FreeLibrary(held) }.unwrap();
        // 使うアプリが無くなれば、次の回で全部が今の版になり、退けた物も残らない
        cleanup_versions_in(&d, "0.2.5", &[d.join("0.2.4\\tuinazookey.dll")]);
        assert_eq!(read("0.2.4/tuinazookey-host.exe"), "0.2.5");
        let left = |p: &str| std::fs::read_dir(d.join(p)).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().contains(".old-")).count();
        assert_eq!((left("0.2.4"), left("0.2.4/x86")), (0, 0));
        unsafe { windows::Win32::Foundation::FreeLibrary(held_new) }.unwrap();
        remove_tree(&d);
    }

    /// 0.2.4までの更新プログラムで上げた後。登録が指すフォルダは、消えているか前の版のまま残っている。
    #[test]
    fn registered_version_is_repaired_after_old_updater() {
        let d = temp("registered-repair");
        for v in ["0.2.4", "0.2.5"] {
            std::fs::create_dir_all(d.join(v).join("x86")).unwrap();
            for f in ["tuinazookey.dll", "x86/tuinazookey.dll", "tuinazookey-host.exe"] {
                std::fs::write(d.join(v).join(f), v).unwrap();
            }
        }
        let names = ["0.2.1".to_string(), "0.2.4".to_string(), "0.2.5".to_string()];
        assert_eq!(refresh_registered(&d, "0.2.5", &names), ["0.2.1", "0.2.4"]);
        for v in ["0.2.1", "0.2.4"] {
            assert!(same_tree(&d.join("0.2.5"), &d.join(v)));
        }
        // そろっていれば何もしない。今の版のフォルダが無い時も触らない
        assert!(refresh_registered(&d, "0.2.5", &names).is_empty());
        assert!(refresh_registered(&d, "0.2.6", &names).is_empty());
        assert_eq!(std::fs::read_to_string(d.join("0.2.1/tuinazookey.dll")).unwrap(), "0.2.5");
        remove_tree(&d);
    }

    #[test]
    fn cancel_and_commit_exclude_each_other() {
        let p = ui::Progress::new();
        p.cancel();
        assert!(p.cancelled() && p.check().is_err() && p.commit().is_err());
        let p = ui::Progress::new();
        assert!(p.commit().is_ok());
        p.cancel();
        assert!(!p.cancelled());
    }
}
