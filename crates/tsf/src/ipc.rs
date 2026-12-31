//! 常駐の本体とアプリの中のDLLをつなぐ名前付きパイプ。
//!
//! 名前は利用者 (SID) と利用者フォルダごとに決める (試験は別の本体を使う)。
//! ストアアプリ (AppContainer) からもつなげるよう、ALL APPLICATION PACKAGESと低い整合性レベルを許す。
//! DLL側の読み書きは時間を区切る。本体が固まってもアプリは固まらない。

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Security::Authorization::*;
use windows::Win32::Security::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Pipes::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::IO::*;

/// 1通の大きさの上限 (候補の一覧が長くても収まる)
const MAX_MSG: usize = 8 << 20;

fn user_sid() -> Option<String> {
    unsafe {
        let mut tok = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok).ok()?;
        let mut need = 0u32;
        let _ = GetTokenInformation(tok, TokenUser, None, 0, &mut need);
        let mut buf = vec![0u8; need as usize];
        let ok = GetTokenInformation(tok, TokenUser, Some(buf.as_mut_ptr() as _), need, &mut need);
        let _ = CloseHandle(tok);
        ok.ok()?;
        let tu = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut s = windows::core::PWSTR::null();
        ConvertSidToStringSidW(tu.User.Sid, &mut s).ok()?;
        let out = s.to_string().ok();
        let _ = LocalFree(HLOCAL(s.0 as _));
        out
    }
}

fn fnv(s: &str) -> u32 {
    s.bytes().fold(0x811c9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x01000193))
}

const PIPES: &str = r"\\.\pipe\";

/// パイプの名前の、版より前の部分 (利用者と利用者フォルダごと)。
fn pipe_head() -> String {
    let dir = crate::shared::user_dir().to_string_lossy().to_lowercase();
    format!("tuinazookey-{}-{:08x}-", user_sid().unwrap_or_default(), fnv(&dir))
}

/// 本体がこの版のほかに答える、前の版。版を上げる時は、上げる前の版を足す (形が違えばwire.rsのSPOKENにも残す)。
/// 0.2.1までは形が違うので、前の版の本体を使い続ける。
pub const OLD_VERSIONS: [&str; 7] = ["0.2.2", "0.2.3", "0.2.4", "0.2.5", "0.2.6", "0.2.7", "0.2.8"];

pub fn pipe_name() -> String {
    pipe_name_of(env!("CARGO_PKG_VERSION"))
}

/// 版ごとに名前を分け、新しい本体が前の版の名前でも待つ。名前を1つにすると、更新の後も動いている
/// 前の版の本体に、新しいDLLまでつながってしまう。
pub fn pipe_name_of(version: &str) -> String {
    format!("{PIPES}{}{version}", pipe_head())
}

/// 同じ利用者の、ほかの版の本体のパイプ (名前の終わりが tail の物)。
pub fn other_versions(tail: &str) -> Vec<String> {
    let (head, own) = (pipe_head(), format!("{}{tail}", pipe_name()));
    let mut out: Vec<String> = Vec::new();
    unsafe {
        let mut d = WIN32_FIND_DATAW::default();
        let Ok(h) = FindFirstFileW(&HSTRING::from(format!("{PIPES}*")), &mut d) else { return out };
        loop {
            let n = d.cFileName.iter().position(|&c| c == 0).unwrap_or(d.cFileName.len());
            let name = String::from_utf16_lossy(&d.cFileName[..n]);
            let full = format!("{PIPES}{name}");
            if name.starts_with(&head) && name.ends_with(tail) && full != own && !out.contains(&full) {
                out.push(full);
            }
            if FindNextFileW(h, &mut d).is_err() {
                break;
            }
        }
        let _ = FindClose(h);
    }
    out
}

// ------------------------------------------------------------------ 本体の側

/// 本体のパイプを1つ作る (first = 最初の1本。ほかの本体がもういれば失敗する)。
pub fn create_server(name: &str, first: bool) -> Option<HANDLE> {
    unsafe {
        let sid = user_sid()?;
        // 自分・SYSTEM・ストアアプリ (制限つきも) に読み書きを許し、低い整合性レベルからも書けるようにする
        let sddl = HSTRING::from(format!("D:(A;;GA;;;{sid})(A;;GA;;;SY)(A;;GA;;;AC)(A;;GA;;;S-1-15-2-2)S:(ML;;NW;;;LW)"));
        let mut sd = PSECURITY_DESCRIPTOR::default();
        ConvertStringSecurityDescriptorToSecurityDescriptorW(&sddl, SDDL_REVISION_1, &mut sd, None).ok()?;
        let sa = SECURITY_ATTRIBUTES { nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd.0, bInheritHandle: FALSE };
        let mut open = PIPE_ACCESS_DUPLEX;
        if first {
            open |= FILE_FLAG_FIRST_PIPE_INSTANCE;
        }
        let h = CreateNamedPipeW(&HSTRING::from(name), open, PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, PIPE_UNLIMITED_INSTANCES, 64 << 10, 64 << 10, 0, Some(&sa));
        let _ = LocalFree(HLOCAL(sd.0));
        (!h.is_invalid()).then_some(h)
    }
}

/// つながるまで待つ。
pub fn accept(h: HANDLE) -> bool {
    unsafe { ConnectNamedPipe(h, None).is_ok() || GetLastError() == ERROR_PIPE_CONNECTED }
}

fn read_exact_blocking(h: HANDLE, buf: &mut [u8]) -> bool {
    let mut at = 0;
    while at < buf.len() {
        let mut n = 0u32;
        if unsafe { ReadFile(h, Some(&mut buf[at..]), Some(&mut n), None) }.is_err() || n == 0 {
            return false;
        }
        at += n as usize;
    }
    true
}

/// 本体の側: 1通読む (相手が切れたらNone)。
pub fn server_read(h: HANDLE) -> Option<Vec<u8>> {
    let mut len = [0u8; 4];
    if !read_exact_blocking(h, &mut len) {
        return None;
    }
    let n = u32::from_le_bytes(len) as usize;
    if n > MAX_MSG {
        return None;
    }
    let mut buf = vec![0u8; n];
    read_exact_blocking(h, &mut buf).then_some(buf)
}

pub fn server_write(h: HANDLE, body: &[u8]) -> bool {
    let mut msg = Vec::with_capacity(body.len() + 4);
    msg.extend_from_slice(&(body.len() as u32).to_le_bytes());
    msg.extend_from_slice(body);
    let mut n = 0u32;
    unsafe { WriteFile(h, Some(&msg), Some(&mut n), None).is_ok() && n as usize == msg.len() }
}

pub fn close_server(h: HANDLE) {
    unsafe {
        let _ = FlushFileBuffers(h);
        let _ = DisconnectNamedPipe(h);
        let _ = CloseHandle(h);
    }
}

// ------------------------------------------------------------------ DLLの側

pub struct Client {
    h: HANDLE,
    ev: HANDLE,
}

impl Drop for Client {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.h);
            let _ = CloseHandle(self.ev);
        }
    }
}

impl Client {
    /// つなぐ。本体がいなければNone (起こすのは呼んだ側)。
    pub fn connect(name: &str) -> Option<Client> {
        unsafe {
            let h = CreateFileW(&HSTRING::from(name), (GENERIC_READ | GENERIC_WRITE).0, FILE_SHARE_NONE, None, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, None).ok()?;
            let ev = CreateEventW(None, TRUE, FALSE, PCWSTR::null()).ok()?;
            Some(Client { h, ev })
        }
    }

    /// 時間を区切って、重ねた読み書きを1回する。
    fn io(&self, write: bool, buf: &mut [u8], ms: u32) -> Option<usize> {
        unsafe {
            let mut ov = OVERLAPPED { hEvent: self.ev, ..Default::default() };
            let _ = ResetEvent(self.ev);
            let mut n = 0u32;
            let r = if write { WriteFile(self.h, Some(buf), None, Some(&mut ov)) } else { ReadFile(self.h, Some(buf), None, Some(&mut ov)) };
            if r.is_err() && GetLastError() != ERROR_IO_PENDING {
                return None;
            }
            if WaitForSingleObject(self.ev, ms) != WAIT_OBJECT_0 {
                let _ = CancelIoEx(self.h, Some(&ov));
                let _ = GetOverlappedResult(self.h, &ov, &mut n, TRUE);
                return None;
            }
            GetOverlappedResult(self.h, &ov, &mut n, FALSE).ok()?;
            (n > 0).then_some(n as usize)
        }
    }

    fn exact(&self, write: bool, buf: &mut [u8], deadline: std::time::Instant) -> bool {
        let mut at = 0;
        while at < buf.len() {
            let left = deadline.saturating_duration_since(std::time::Instant::now()).as_millis() as u32;
            if left == 0 {
                return false;
            }
            match self.io(write, &mut buf[at..], left) {
                Some(n) => at += n,
                None => return false,
            }
        }
        true
    }

    /// 1通送って、返事を1通受け取る。msを過ぎたらNone (このつなぎはもう使わない)。
    pub fn call(&self, body: &[u8], ms: u32) -> Option<Vec<u8>> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(ms as u64);
        let mut msg = Vec::with_capacity(body.len() + 4);
        msg.extend_from_slice(&(body.len() as u32).to_le_bytes());
        msg.extend_from_slice(body);
        if !self.exact(true, &mut msg, deadline) {
            return None;
        }
        let mut len = [0u8; 4];
        if !self.exact(false, &mut len, deadline) {
            return None;
        }
        let n = u32::from_le_bytes(len) as usize;
        if n > MAX_MSG {
            return None;
        }
        let mut buf = vec![0u8; n];
        self.exact(false, &mut buf, deadline).then_some(buf)
    }
}

/// 本体につなぐ。いなければ起こす。
pub fn connect_or_spawn(name: &str) -> Option<Client> {
    if let Some(c) = Client::connect(name) {
        return Some(c);
    }
    let own = crate::shared::dll_dir();
    // 更新の後も開いたままのアプリは、いま入っている版の本体を起こす (前の版の名前でも待っている)。
    // 前の版に戻した時などで答えが無ければ、自分の版の本体を起こす
    let newer = installed_dll_dir().filter(|d| is_sibling_version(d, &own));
    for dir in newer.iter().chain([&own]) {
        if spawn_exe_in(dir, "") && wait_pipe(name, 1500) {
            if let Some(c) = Client::connect(name) {
                return Some(c);
            }
        }
    }
    None
}

/// このプロセスのDLLが、いま入っている版か。
pub fn is_installed() -> bool {
    installed_dll_dir().is_some_and(|d| d == crate::shared::dll_dir())
}

/// 同じ app の下の、別の版のフォルダか。開発中のビルドや試験は、入っている版の本体を起こさない。
fn is_sibling_version(installed: &std::path::Path, own: &std::path::Path) -> bool {
    let low = |p: &std::path::Path| p.to_string_lossy().to_lowercase();
    match (installed.parent(), own.parent()) {
        (Some(a), Some(b)) => low(a) == low(b) && low(installed) != low(own) && a.file_name().is_some_and(|n| n.eq_ignore_ascii_case("app")),
        _ => false,
    }
}

/// 設定だけを出す本体 (`--prefs`) を起こす。設定は、どのアプリが古いDLLを読み込んでいても、いま入っている版で開く
pub fn spawn_prefs() -> bool {
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(windows::Win32::UI::WindowsAndMessaging::ASFW_ANY);
    }
    // 更新の後も、開いたままのアプリは前の版のDLLを持ち続ける。DLLの隣の本体で開くと前の版の設定が出るので、
    // 登録されている (いま入っている) 版のDLLの隣の本体で開く
    // (試験では、入っている版を起こさない)
    let dir = installed_dll_dir().filter(|_| !crate::ui::test_mode()).unwrap_or_else(crate::shared::dll_dir);
    spawn_exe_in(&dir, " --prefs")
}

/// 登録されている64bitのDLLのフォルダ (いま入っている版)。利用者ごとの登録を先に、無ければ全体の登録を見る。
fn installed_dll_dir() -> Option<std::path::PathBuf> {
    use windows::Win32::System::Registry::*;
    let key: HSTRING = format!(r"Software\Classes\CLSID\{}\InprocServer32", crate::CLSID_STR).into();
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let mut buf = vec![0u16; 1024];
        let mut n = (buf.len() * 2) as u32;
        // 32bitのアプリからも64bitの登録を見る
        let r = unsafe { RegGetValueW(root, &key, PCWSTR::null(), RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut n)) };
        if r.is_ok() {
            let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            let p = std::path::PathBuf::from(String::from_utf16_lossy(&buf[..len]));
            if let Some(d) = p.parent() {
                if d.join("tuinazookey-host.exe").exists() {
                    return Some(d.to_path_buf());
                }
            }
        }
    }
    None
}

fn spawn_exe_in(dir: &std::path::Path, args: &str) -> bool {
    let exe = dir.join("tuinazookey-host.exe");
    // 32bitのDLLはx86の中にいるので、一つ上も見る
    let exe = if exe.exists() { exe } else { dir.parent().map(|p| p.join("tuinazookey-host.exe")).unwrap_or(exe) };
    if !exe.exists() {
        return false;
    }
    let mut cmd: Vec<u16> = format!("\"{}\"{args}", exe.display()).encode_utf16().chain(Some(0)).collect();
    let si = STARTUPINFOW { cb: std::mem::size_of::<STARTUPINFOW>() as u32, ..Default::default() };
    let mut pi = PROCESS_INFORMATION::default();
    unsafe {
        let ok = CreateProcessW(None, windows::core::PWSTR(cmd.as_mut_ptr()), None, None, false, CREATE_NO_WINDOW | DETACHED_PROCESS | CREATE_BREAKAWAY_FROM_JOB, None, None, &si, &mut pi);
        // ジョブから外せない時は、外さずに起こす
        let ok = ok.is_ok() || CreateProcessW(None, windows::core::PWSTR(cmd.as_mut_ptr()), None, None, false, CREATE_NO_WINDOW | DETACHED_PROCESS, None, None, &si, &mut pi).is_ok();
        if ok {
            let _ = CloseHandle(pi.hProcess);
            let _ = CloseHandle(pi.hThread);
        }
        ok
    }
}

/// 本体のパイプが出来るまで、少しだけ待つ。
pub fn wait_pipe(name: &str, ms: u32) -> bool {
    // WaitNamedPipeW は、パイプがまだ1つも無い (本体が起動中) と待たずにすぐ失敗する。
    // 起こした直後はパイプが出来るまで少しずつ見て待つ
    let end = std::time::Instant::now() + std::time::Duration::from_millis(ms as u64);
    loop {
        let left = end.saturating_duration_since(std::time::Instant::now()).as_millis() as u32;
        if unsafe { WaitNamedPipeW(&HSTRING::from(name), left.max(1)).as_bool() } {
            return true;
        }
        if left == 0 {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
}

impl Client {
    /// パイプの向こうの本体の番号。分からなければ0。
    pub fn server_pid(&self) -> u32 {
        let mut pid = 0u32;
        let _ = unsafe { GetNamedPipeServerProcessId(self.h, &mut pid) };
        pid
    }

    /// 試験用: パイプの向こうの本体を落とす。
    pub fn kill_server(&self) {
        unsafe {
            let mut pid = 0u32;
            if GetNamedPipeServerProcessId(self.h, &mut pid).is_ok() && pid != 0 {
                if let Ok(p) = OpenProcess(PROCESS_TERMINATE, false, pid) {
                    let _ = TerminateProcess(p, 1);
                    let _ = CloseHandle(p);
                }
            }
        }
    }
}

impl Client {
    /// 1通だけ送る (返事を待たない)。
    pub fn send(&self, body: &[u8], ms: u32) -> bool {
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(ms as u64);
        let mut msg = Vec::with_capacity(body.len() + 4);
        msg.extend_from_slice(&(body.len() as u32).to_le_bytes());
        msg.extend_from_slice(body);
        self.exact(true, &mut msg, deadline)
    }

    /// 1通受け取る。ms を過ぎるか切れたら None。
    pub fn recv(&self, ms: u32) -> Option<Vec<u8>> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(ms as u64);
        let mut len = [0u8; 4];
        if !self.exact(false, &mut len, deadline) {
            return None;
        }
        let n = u32::from_le_bytes(len) as usize;
        if n > MAX_MSG {
            return None;
        }
        let mut buf = vec![0u8; n];
        self.exact(false, &mut buf, deadline).then_some(buf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    /// 版を上げた時に、1つ前の版をOLD_VERSIONSに足し忘れない。
    #[test]
    fn previous_version_is_listed() {
        let v: Vec<u32> = env!("CARGO_PKG_VERSION").split('.').map(|n| n.parse().unwrap()).collect();
        assert!(!OLD_VERSIONS.contains(&env!("CARGO_PKG_VERSION")));
        assert!(v[2] == 0 || OLD_VERSIONS.contains(&format!("{}.{}.{}", v[0], v[1], v[2] - 1).as_str()));
    }

    #[test]
    fn only_installed_versions_use_the_newest_host() {
        let app = Path::new(r"C:\u\TuinazooKey\app");
        assert!(is_sibling_version(&app.join("0.2.6"), &app.join("0.2.5")));
        assert!(!is_sibling_version(&app.join("0.2.5"), &app.join("0.2.5")));
        assert!(!is_sibling_version(&app.join("0.2.5"), Path::new(r"C:\dev\dist")));
        assert!(!is_sibling_version(Path::new(r"C:\dev\a"), Path::new(r"C:\dev\b")));
    }
}
