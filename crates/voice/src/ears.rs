//! 聞き取りのエンジン。音響モデルと変換モデルと音の辞書を開き、録音から語の並びを返す。

use std::ffi::{c_char, c_void, CStr, CString};
use std::path::Path;
use windows::core::HSTRING;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Memory::*;

pub const RATE: usize = 16000;

extern "C" {
    fn tzv_open(ph: *const u8, nl: usize, model: *const u8, nm: usize, e3: *const u8, n3: usize, ops: *const c_char, var: *const u16, nv: usize, lex: *const u8, nx: usize) -> *mut c_void;
    fn tzv_words_clear(h: *mut c_void);
    fn tzv_word_add(h: *mut c_void, r: *const u16, nr: i32, s: *const u16, ns: i32, cost: i32) -> i32;
    fn tzv_recognize(h: *mut c_void, pcm: *const f32, n: i32, ms: *mut f64) -> *const c_char;
    fn tzv_make_lex_ph(lex: *const u8, n: usize, out: *mut usize) -> *mut u8;
    fn tzv_free(p: *mut u8);
}

/// 読み取り専用で開いたファイル。終わるまで閉じない。
pub fn map(path: &Path) -> std::io::Result<&'static [u8]> {
    unsafe {
        let file = CreateFileW(&HSTRING::from(path), FILE_GENERIC_READ.0, FILE_SHARE_READ | FILE_SHARE_DELETE, None, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, None)?;
        let mut len = 0i64;
        GetFileSizeEx(file, &mut len)?;
        let m = CreateFileMappingW(file, None, PAGE_READONLY, 0, 0, None);
        let _ = CloseHandle(file);
        let m = m?;
        let p = MapViewOfFile(m, FILE_MAP_READ, 0, 0, 0);
        let _ = CloseHandle(m);
        if p.Value.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        Ok(std::slice::from_raw_parts(p.Value as *const u8, len as usize))
    }
}

/// 聞き取った1語。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Word {
    pub text: String,
    pub reading: String,
    pub lid: i32,
    pub rid: i32,
    /// この語から始まる所の、別の聞き方 (聞き違いの候補)。近い順
    pub others: Vec<Other>,
}

/// 別の聞き方。was (この語からつないだ表記) を text に置き換える。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Other {
    pub was: String,
    pub text: String,
    pub reading: String,
    /// 聞き取った文とのコストの差 (小さいほど近い)
    pub cost: i32,
}

pub struct Ears(*mut c_void);

unsafe impl Send for Ears {}

fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// 音の辞書。変換の辞書から1回だけ作り、cacheに置いて使い回す (約68MB)。
fn sound_dict(lex: &'static [u8], cache: &Path, making: &dyn Fn()) -> Result<&'static [u8], String> {
    // 辞書が替わったら作り直す。中身はすべて読まずに、大きさと、間を空けて拾った中身で見分ける
    let mut h = lex.len() as u64 ^ 0xcbf29ce484222325;
    for c in lex.chunks(8).step_by(509) {
        for &b in c {
            h = (h ^ b as u64).wrapping_mul(0x100000001b3);
        }
    }
    let path = cache.join(format!("voice-dict-{h:016x}.bin"));
    if let Ok(m) = map(&path) {
        return Ok(m);
    }
    making();
    std::fs::create_dir_all(cache).map_err(|e| e.to_string())?;
    let mut n = 0;
    let made = unsafe {
        let p = tzv_make_lex_ph(lex.as_ptr(), lex.len(), &mut n);
        if p.is_null() {
            return Err("音の辞書を作れない".into());
        }
        let v = std::slice::from_raw_parts(p, n).to_vec();
        tzv_free(p);
        v
    };
    for e in std::fs::read_dir(cache).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().starts_with("voice-dict-") {
            let _ = std::fs::remove_file(e.path());
        }
    }
    // 書き終えてから名前を付ける (途中で落ちた物を使わない)
    let tmp = cache.join(format!("voice-dict-{}.tmp", std::process::id()));
    let kept = std::fs::write(&tmp, &made).and_then(|_| std::fs::rename(&tmp, &path)).and_then(|_| map(&path));
    let _ = std::fs::remove_file(&tmp);
    // 書けない時は、作った物をそのまま使う
    Ok(kept.unwrap_or_else(|_| made.leak()))
}

/// 聞き間違えやすい音の組。多い順に並べ、4列目はその順番だけを表す (モデルは順番で組を見分けるので、並びを変えない)
const OPS: &str = include_str!("../data/hear_ops.tsv");

impl Ears {
    /// assets: 辞書とモデルのフォルダ。cache: 音の辞書を置くフォルダ。making: 音の辞書を作り始める時に呼ぶ (数秒かかる)。
    pub fn open(assets: &Path, cache: &Path, making: &dyn Fn()) -> Result<Ears, String> {
        let at = |n: &str| map(&assets.join(n)).map_err(|e| format!("{n}: {e}"));
        let text = |n: &str| std::fs::read_to_string(assets.join(n)).map_err(|e| format!("{n}: {e}"));
        let lex = at("kkc_lex_clean.bin")?;
        let (model, e3) = (at("voice/voice_xs3l0.bin")?, at("voice/voice_e3.bin")?);
        let ops = CString::new(OPS).map_err(|e| e.to_string())?;
        let var = utf16(&text("kkc_variants_clean.tsv")?);
        let ph = sound_dict(lex, cache, making)?;
        let h = unsafe { tzv_open(ph.as_ptr(), ph.len(), model.as_ptr(), model.len(), e3.as_ptr(), e3.len(), ops.as_ptr(), var.as_ptr(), var.len(), lex.as_ptr(), lex.len()) };
        if h.is_null() {
            return Err("モデルを開けない".into());
        }
        Ok(Ears(h))
    }

    /// 優先して聞き取る語 (読み, 表記) を入れ替える。
    pub fn set_words(&mut self, words: &[(String, String)]) {
        unsafe { tzv_words_clear(self.0) };
        for (r, s) in words {
            let (r, s) = (utf16(r), utf16(s));
            unsafe { tzv_word_add(self.0, r.as_ptr(), r.len() as i32, s.as_ptr(), s.len() as i32, WORD_COST) };
        }
    }

    /// 録音 (16kHz、モノラル) を語に分けて返す。2つ目は音響と変換にかかったミリ秒。
    pub fn hear(&mut self, pcm: &[f32]) -> (Vec<Word>, [f64; 2]) {
        let mut ms = [0.0; 2];
        let out = unsafe { CStr::from_ptr(tzv_recognize(self.0, pcm.as_ptr(), pcm.len() as i32, ms.as_mut_ptr())) };
        let words = out
            .to_string_lossy()
            .lines()
            .filter_map(|l| {
                let mut f = l.split('\t');
                let mut w = Word { text: f.next()?.into(), reading: f.next()?.into(), lid: f.next()?.parse().ok()?, rid: f.next()?.parse().ok()?, others: Vec::new() };
                while let (Some(was), Some(text), Some(reading), Some(cost)) = (f.next(), f.next(), f.next(), f.next()) {
                    w.others.push(Other { was: was.into(), text: text.into(), reading: reading.into(), cost: cost.parse().ok()? });
                }
                Some(w)
            })
            .collect();
        (words, ms)
    }
}

/// 単語登録した語のコスト。変換で登録語に付ける値 (代表語「柱」から1500を引いた物) と同じくらいにする。
const WORD_COST: i32 = 2500;
