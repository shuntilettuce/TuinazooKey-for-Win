//! SHA-256。WindowsのCNG (bcrypt.dll) で計算する (crateを増やさない)。

use std::io::Read;
use std::path::Path;
use windows::core::w;
use windows::Win32::Security::Cryptography::*;

fn hex(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len() * 2);
    for x in b {
        s.push_str(&format!("{x:02x}"));
    }
    s
}

fn with_hash(mut f: impl FnMut(BCRYPT_HASH_HANDLE) -> bool) -> Option<Vec<u8>> {
    unsafe {
        let mut alg = BCRYPT_ALG_HANDLE::default();
        if BCryptOpenAlgorithmProvider(&mut alg, w!("SHA256"), PCWSTR_NULL, BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS(0)).is_err() {
            return None;
        }
        let mut h = BCRYPT_HASH_HANDLE::default();
        let ok = BCryptCreateHash(alg, &mut h, None, None, 0).is_ok();
        if !ok {
            let _ = BCryptCloseAlgorithmProvider(alg, 0);
            return None;
        }
        if !f(h) {
            let _ = BCryptDestroyHash(h);
            let _ = BCryptCloseAlgorithmProvider(alg, 0);
            return None;
        }
        let mut out = [0u8; 32];
        let r = BCryptFinishHash(h, &mut out, 0).is_ok();
        let _ = BCryptDestroyHash(h);
        let _ = BCryptCloseAlgorithmProvider(alg, 0);
        r.then(|| out.to_vec())
    }
}

use windows::core::PCWSTR;
const PCWSTR_NULL: PCWSTR = PCWSTR(std::ptr::null());

pub fn sha256_bytes(data: &[u8]) -> String {
    with_hash(|h| unsafe { BCryptHashData(h, data, 0).is_ok() }).map(|d| hex(&d)).unwrap_or_default()
}

pub fn sha256_file(p: &Path) -> String {
    let Ok(mut f) = std::fs::File::open(p) else { return String::new() };
    let mut buf = vec![0u8; 256 * 1024];
    let r = with_hash(|h| loop {
        match f.read(&mut buf) {
            Ok(0) => break true,
            Ok(n) => {
                if unsafe { BCryptHashData(h, &buf[..n], 0) }.is_err() {
                    break false;
                }
            }
            Err(_) => break false,
        }
    });
    r.map(|d| hex(&d)).unwrap_or_default()
}
