//! 配布物の取得 (WinHTTP)。リダイレクトを追い、取った量を進捗として返す。

use std::path::Path;
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Networking::WinHttp::*;

struct Url {
    host: Vec<u16>,
    path: Vec<u16>,
    port: u16,
    secure: bool,
}

fn crack(url: &str) -> Result<Url, String> {
    let u: Vec<u16> = url.encode_utf16().chain(Some(0)).collect();
    let mut host = vec![0u16; 256];
    let mut path = vec![0u16; 2048];
    let mut extra = vec![0u16; 1024];
    let mut uc = URL_COMPONENTS {
        dwStructSize: std::mem::size_of::<URL_COMPONENTS>() as u32,
        lpszHostName: PWSTR(host.as_mut_ptr()),
        dwHostNameLength: host.len() as u32,
        lpszUrlPath: PWSTR(path.as_mut_ptr()),
        dwUrlPathLength: path.len() as u32,
        lpszExtraInfo: PWSTR(extra.as_mut_ptr()),
        dwExtraInfoLength: extra.len() as u32,
        ..Default::default()
    };
    unsafe { WinHttpCrackUrl(&u[..u.len() - 1], 0, &mut uc) }.map_err(|_| "URLの形が正しくありません".to_string())?;
    let s = |v: &[u16]| -> Vec<u16> {
        let end = v.iter().position(|c| *c == 0).unwrap_or(v.len());
        v[..end].to_vec()
    };
    let mut p = s(&path);
    let e = s(&extra);
    if !e.is_empty() && e[0] == b'?' as u16 {
        p.extend_from_slice(&e);
    }
    p.push(0);
    let mut h = s(&host);
    h.push(0);
    Ok(Url { host: h, path: p, port: uc.nPort, secure: uc.nScheme == WINHTTP_INTERNET_SCHEME_HTTPS })
}

fn status_of(req: *mut core::ffi::c_void) -> u32 {
    let mut status = 0u32;
    let mut len = 4u32;
    unsafe {
        let _ = WinHttpQueryHeaders(req, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut status as *mut u32 as *mut _), &mut len, std::ptr::null_mut());
    }
    status
}

fn location_of(req: *mut core::ffi::c_void) -> Option<String> {
    let mut buf = vec![0u16; 2048];
    let mut len = (buf.len() * 2) as u32;
    unsafe {
        WinHttpQueryHeaders(req, WINHTTP_QUERY_LOCATION, PCWSTR::null(), Some(buf.as_mut_ptr() as *mut _), &mut len, std::ptr::null_mut()).ok()?;
    }
    let n = (len as usize / 2).min(buf.len());
    let end = buf[..n].iter().position(|c| *c == 0).unwrap_or(n);
    Some(String::from_utf16_lossy(&buf[..end]))
}

/// GETして、受け取った部分を f に渡す。f が false を返したら中止。
/// range = 取る範囲 [始め, 終わり)。範囲を無視して全部を返すサーバー (200) は断る。
fn get(url: &str, range: Option<(u64, u64)>, mut f: impl FnMut(&[u8]) -> bool) -> Result<(), String> {
    let mut url = url.to_string();
    for _ in 0..6 {
        let u = crack(&url)?;
        // 更新の表と更新用のファイルは https だけで取る。http で書き換えられた表を信じると、
        // 表に書いたハッシュごと差し替えられてしまう
        if !u.secure {
            return Err("https 以外の場所からは取得しません".into());
        }
        unsafe {
            let ses = WinHttpOpen(w!("TuinazooKey"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0);
            if ses.is_null() {
                return Err("サーバーにつながりません".into());
            }
            let _ = WinHttpSetTimeouts(ses, 15_000, 15_000, 30_000, 120_000);
            let con = WinHttpConnect(ses, PCWSTR(u.host.as_ptr()), u.port, 0);
            if con.is_null() {
                let _ = WinHttpCloseHandle(ses);
                return Err("サーバーにつながりません".into());
            }
            let flags = if u.secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };
            let req = WinHttpOpenRequest(con, w!("GET"), PCWSTR(u.path.as_ptr()), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), flags);
            if req.is_null() {
                let _ = WinHttpCloseHandle(con);
                let _ = WinHttpCloseHandle(ses);
                return Err("要求を組み立てられません".into());
            }
            // リダイレクトは自分で追い、移転先が https か確かめる (WinHTTP に任せると http へも移る)
            let policy = WINHTTP_OPTION_REDIRECT_POLICY_NEVER.to_le_bytes();
            let _ = WinHttpSetOption(Some(req), WINHTTP_OPTION_REDIRECT_POLICY, Some(&policy));
            let part = range.map(|(a, b)| format!("Range: bytes={a}-{}\r\n", b - 1)).unwrap_or_default();
            let headers: Vec<u16> = format!("Accept: */*\r\nUser-Agent: TuinazooKey\r\n{part}").encode_utf16().collect();
            let mut ok = WinHttpSendRequest(req, Some(&headers), None, 0, 0, 0).is_ok();
            if ok {
                ok = WinHttpReceiveResponse(req, std::ptr::null_mut()).is_ok();
            }
            if !ok {
                let _ = WinHttpCloseHandle(req);
                let _ = WinHttpCloseHandle(con);
                let _ = WinHttpCloseHandle(ses);
                return Err("サーバーから応答がありません".into());
            }
            let status = status_of(req);
            if matches!(status, 301 | 302 | 303 | 307 | 308) {
                let next = location_of(req);
                let _ = WinHttpCloseHandle(req);
                let _ = WinHttpCloseHandle(con);
                let _ = WinHttpCloseHandle(ses);
                match next {
                    Some(n) if !n.is_empty() => {
                        url = if n.starts_with("http") { n } else { format!("https://{}{}", String::from_utf16_lossy(&u.host[..u.host.len() - 1]), n) };
                        continue;
                    }
                    _ => return Err("移転先が分かりません".into()),
                }
            }
            if status != if range.is_some() { 206 } else { 200 } {
                let _ = WinHttpCloseHandle(req);
                let _ = WinHttpCloseHandle(con);
                let _ = WinHttpCloseHandle(ses);
                return Err(format!("サーバーが {status} を返しました"));
            }
            let mut quit = false;
            let mut cut = false;
            loop {
                let mut avail = 0u32;
                // 途中で切れたのを「終わり」と取り違えない
                if WinHttpQueryDataAvailable(req, &mut avail).is_err() {
                    cut = true;
                    break;
                }
                if avail == 0 {
                    break;
                }
                let mut buf = vec![0u8; avail as usize];
                let mut got = 0u32;
                if WinHttpReadData(req, buf.as_mut_ptr() as *mut _, avail, &mut got).is_err() {
                    cut = true;
                    break;
                }
                if got == 0 {
                    break;
                }
                if !f(&buf[..got as usize]) {
                    quit = true;
                    break;
                }
            }
            let _ = WinHttpCloseHandle(req);
            let _ = WinHttpCloseHandle(con);
            let _ = WinHttpCloseHandle(ses);
            if quit {
                return Err("中止しました".into());
            }
            if cut {
                return Err("通信が途中で切れました".into());
            }
            return Ok(());
        }
    }
    Err("移転が多すぎます".into())
}

/// 文字として取る (更新の表)。
pub fn get_text(url: &str) -> Result<String, String> {
    Ok(String::from_utf8_lossy(&get_bytes(url)?).into_owned())
}

/// 小さいファイルを、そのままの中身で取る。
pub fn get_bytes(url: &str) -> Result<Vec<u8>, String> {
    if !url.starts_with("http") {
        return std::fs::read(url).map_err(|e| format!("読めません：{e}"));
    }
    let mut out = Vec::new();
    get(url, None, |b| {
        out.extend_from_slice(b);
        true
    })?;
    Ok(out)
}

/// ファイルの [start, end) だけを取る。progress には取った量を渡し、falseを返したら中止する。
pub fn get_range(url: &str, start: u64, end: u64, mut progress: impl FnMut(u64) -> bool) -> Result<Vec<u8>, String> {
    if start >= end {
        return Err("取る範囲が空です".into());
    }
    let want = (end - start) as usize;
    let mut out = Vec::new();
    if url.starts_with("http") {
        let mut over = false;
        get(url, Some((start, end)), |b| {
            out.extend_from_slice(b);
            over = out.len() > want;
            !over && progress(out.len() as u64)
        })
        .map_err(|e| if over { "頼んだ範囲より多く届きました".to_string() } else { e })?;
    } else {
        use std::io::{Read, Seek, SeekFrom};
        let mut f = std::fs::File::open(url).map_err(|e| format!("読めません：{e}"))?;
        f.seek(SeekFrom::Start(start)).map_err(|e| format!("読めません：{e}"))?;
        f.take(want as u64).read_to_end(&mut out).map_err(|e| format!("読めません：{e}"))?;
        if !progress(out.len() as u64) {
            return Err("中止しました".into());
        }
    }
    if out.len() != want {
        return Err("通信が途中で切れました".into());
    }
    Ok(out)
}

/// ファイルとして取る。取った量の合計を返す。progress が false を返したら中止する。
pub fn get_file(url: &str, dst: &Path, mut progress: impl FnMut(u64) -> bool) -> Result<u64, String> {
    if let Some(d) = dst.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("保存先を作れません：{e}"))?;
    }
    if !url.starts_with("http") {
        std::fs::copy(url, dst).map_err(|e| format!("写せません：{e}"))?;
        let n = std::fs::metadata(dst).map(|m| m.len()).unwrap_or(0);
        if !progress(n) {
            return Err("中止しました".into());
        }
        return Ok(n);
    }
    let mut file = std::fs::File::create(dst).map_err(|e| format!("保存先を作れません：{e}"))?;
    let mut total = 0u64;
    let mut err = None;
    let r = get(url, None, |b| {
        use std::io::Write;
        if let Err(e) = file.write_all(b) {
            err = Some(format!("書き込めません：{e}"));
            return false;
        }
        total += b.len() as u64;
        progress(total)
    });
    if let Some(e) = err {
        return Err(e);
    }
    r?;
    Ok(total)
}
