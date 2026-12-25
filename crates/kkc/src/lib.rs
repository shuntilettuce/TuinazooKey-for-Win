//! shuntelligence Open v2のかな漢字変換エンジンを、このプロセスの中で動かす。
//!
//! 辞書とモデルはファイルをメモリに写して (読み取り専用のマップ) 渡す。同じファイルを開いた別のアプリとは
//! OSがページを共有するので、アプリごとに70MBを読み込むことにはならない。辞書の索引はユーザーごとの
//! キャッシュに一度書き、次からはそれを写して使う (開くのが約0.7秒 → 約0.03秒になる)。
//!
//! 文字列はエンジンの決まりどおりUTF-16で渡す。長さはすべてUTF-16の要素数。

use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_void, CString};
use std::path::Path;

/// 提案の種類 (engine.hのKKC_SUGGEST_*)。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Suggest {
    /// 打ち間違いの直し (1位にはしなかったもの)
    Typo,
    /// 打ち間違いの直しで、1位にしたもの (打ったままの形は2位)
    TypoTop,
    Date,
    Address,
    English,
    Alt,
    Mood,
    /// 絵文字・顔文字・記号だけの候補
    Symbol,
    /// 確定の後に出す絵文字・顔文字
    After,
    Other(i32),
}

impl From<i32> for Suggest {
    fn from(k: i32) -> Self {
        match k {
            1 => Suggest::Typo,
            2 => Suggest::Date,
            3 => Suggest::Address,
            4 => Suggest::English,
            5 => Suggest::Alt,
            6 => Suggest::Mood,
            7 => Suggest::Symbol,
            8 => Suggest::TypoTop,
            9 => Suggest::After,
            x => Suggest::Other(x),
        }
    }
}

#[allow(non_camel_case_types)]
#[repr(C)]
pub struct kkc_engine {
    _p: [u8; 0],
}

extern "C" {
    fn kkc_open(lex: *const c_void, lex_size: usize, model: *const c_void, model_size: usize) -> *mut kkc_engine;
    fn kkc_open_index(
        lex: *const c_void,
        lex_size: usize,
        model: *const c_void,
        model_size: usize,
        idx: *const c_void,
        idx_size: usize,
    ) -> *mut kkc_engine;
    fn kkc_index_save(e: *mut kkc_engine, out: *mut c_void, cap: usize) -> usize;
    fn kkc_index_used(e: *mut kkc_engine) -> c_int;
    fn kkc_close(e: *mut kkc_engine);
    fn kkc_set_threads(e: *mut kkc_engine, n: c_int);
    fn kkc_set_typo(e: *mut kkc_engine, on: c_int, bias: f32);
    fn kkc_set_suggest(e: *mut kkc_engine, on: c_int);
    fn kkc_last_suggest(e: *mut kkc_engine, out: *mut u16, cap: c_int, kinds: *mut i32, kcap: c_int) -> c_int;
    fn kkc_set_latin(e: *mut kkc_engine, on: c_int);
    fn kkc_set_latin_mid2(e: *mut kkc_engine, on: c_int);
    fn kkc_latin_word(e: *mut kkc_engine, key: *const u16, nk: c_int, out: *mut u16, cap: c_int) -> c_int;
    fn kkc_typo_spans(e: *mut kkc_engine, out: *mut i32, cap: c_int) -> c_int;
    fn kkc_has_word(e: *mut kkc_engine, r: *const u16, nr: c_int, s: *const u16, ns: c_int) -> c_int;
    fn kkc_read_back(e: *mut kkc_engine, text: *const u16, n: c_int, out: *mut u16, cap: c_int) -> c_int;
    fn kkc_set_alt_readings(e: *mut kkc_engine, buf: *const u16, lens: *const i32, count: c_int, nk: c_int);
    fn kkc_convert(
        e: *mut kkc_engine,
        ctx: *const u16,
        nctx: c_int,
        kana: *const u16,
        nk: c_int,
        maxout: c_int,
        use_model: c_int,
        out: *mut u16,
        cap: c_int,
    ) -> c_int;
    fn kkc_set_keys(e: *mut kkc_engine, keys: *const u16, nkeys: c_int, span_end: *const i32, nk: c_int);
    fn kkc_set_right_ctx(e: *mut kkc_engine, text: *const u16, n: c_int);
    fn kkc_last_segments(e: *mut kkc_engine, ends: *mut i32, lens: *mut i32, cap: c_int) -> c_int;
    fn kkc_last_paths(
        e: *mut kkc_engine,
        pmax: c_int,
        costs: *mut f64,
        counts: *mut i32,
        ends: *mut i32,
        lens: *mut i32,
        wcap: c_int,
        text: *mut u16,
        tcap: c_int,
    ) -> c_int;
    fn kkc_last_paths_pos(e: *mut kkc_engine, pmax: c_int, lids: *mut i32, rids: *mut i32, wcap: c_int) -> c_int;
    fn kkc_last_segment_pos(e: *mut kkc_engine, lids: *mut i32, rids: *mut i32, cap: c_int) -> c_int;
    fn kkc_user_clear(e: *mut kkc_engine);
    fn kkc_user_add_like2(
        e: *mut kkc_engine,
        r: *const u16,
        nr: c_int,
        s: *const u16,
        ns: c_int,
        tr: *const u16,
        ntr: c_int,
        ts: *const u16,
        nts: c_int,
        bonus: c_int,
        flags: c_int,
    ) -> c_int;
    fn kkc_set_variants(e: *mut kkc_engine, tsv: *const u16, n: c_int) -> c_int;
    fn kkc_complete(
        e: *mut kkc_engine,
        prefix: *const u16,
        np: c_int,
        max_extra: c_int,
        maxout: c_int,
        out: *mut u16,
        cap: c_int,
    ) -> c_int;
    fn kkc_complete_words(
        e: *mut kkc_engine,
        prefix: *const u16,
        np: c_int,
        max_extra: c_int,
        maxout: c_int,
        out: *mut u16,
        cap: c_int,
    ) -> c_int;
    fn kkc_has_right_ctx(e: *mut kkc_engine) -> c_int;
}

#[allow(dead_code)]
fn _keep(_: *const c_char) {}

/// ファイルを読み取り専用でメモリに写したもの。
pub struct Mapped {
    ptr: *const u8,
    len: usize,
}

unsafe impl Send for Mapped {}

impl Mapped {
    pub fn open(path: &Path) -> std::io::Result<Mapped> {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Foundation::{CloseHandle, GENERIC_READ};
        use windows::Win32::Storage::FileSystem::{
            CreateFileW, GetFileSizeEx, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_DELETE, FILE_SHARE_READ, OPEN_EXISTING,
        };
        use windows::Win32::System::Memory::{CreateFileMappingW, MapViewOfFile, FILE_MAP_READ, PAGE_READONLY};
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        unsafe {
            let h = CreateFileW(
                PCWSTR(wide.as_ptr()),
                GENERIC_READ.0,
                FILE_SHARE_READ | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::NotFound, format!("{}: {e}", path.display())))?;
            let mut size = 0i64;
            if GetFileSizeEx(h, &mut size).is_err() || size <= 0 {
                let _ = CloseHandle(h);
                return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "empty file"));
            }
            let m = CreateFileMappingW(h, None, PAGE_READONLY, 0, 0, PCWSTR::null());
            let _ = CloseHandle(h);
            let m = m.map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, format!("mapping: {e}")))?;
            let view = MapViewOfFile(m, FILE_MAP_READ, 0, 0, 0);
            let _ = CloseHandle(m);
            if view.Value.is_null() {
                return Err(std::io::Error::new(std::io::ErrorKind::Other, "MapViewOfFile failed"));
            }
            Ok(Mapped { ptr: view.Value as *const u8, len: size as usize })
        }
    }

    pub fn bytes(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
    }
}

impl Drop for Mapped {
    fn drop(&mut self) {
        use windows::Win32::System::Memory::{UnmapViewOfFile, MEMORY_MAPPED_VIEW_ADDRESS};
        unsafe {
            let _ = UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: self.ptr as *mut c_void });
        }
    }
}

/// 1位の候補の語の区切り (読みの終わりの位置と表記の長さ、どちらもUTF-16)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Segment {
    pub reading_end: usize,
    pub surface_len: usize,
}

/// 上位の経路の1本 (語ごとの読みの終わりと表記、品詞の左右ID)。
#[derive(Debug, Clone)]
pub struct Path16 {
    pub cost: f64,
    pub words: Vec<(usize, Vec<u16>)>,
    pub pos: Vec<(i32, i32)>,
}

pub struct Engine {
    e: *mut kkc_engine,
    // エンジンは渡したメモリを複製しないので、閉じるまで持っておく
    _lex: Mapped,
    _model: Mapped,
    _idx: Option<Mapped>,
    right_ctx: bool,
    // user_add で足した語 (読み -> 表記)。zenz をユーザー辞書の語に当てないための判定に使う
    user_words: HashMap<String, Vec<String>>,
    user_max_len: usize,
    // 直前の変換の読みに、置き換えた字 (`reading16`) があるか
    hidden: bool,
}

unsafe impl Send for Engine {}

pub fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// 読みを渡す形にする。結合文字の濁点・半濁点が付いた字 (あ゙・か゚) は、2字とも辞書に無い字に置き換える。
/// そのまま渡すと、付いている字だけが変換されて「子゚」「カ゚」になる。長さは変わらないので、切れ目の位置はそのまま使える。
fn reading16(s: &str) -> (Vec<u16>, bool) {
    let mut w = utf16(s);
    let mut hidden = false;
    for i in 1..w.len() {
        if matches!(w[i], 0x3099 | 0x309a) && matches!(w[i - 1], 0x3041..=0x3096 | 0x309d..=0x30ff) {
            for u in &mut w[i - 1..=i] {
                *u = HIDE + (*u & 0xff);
            }
            hidden = true;
        }
    }
    (w, hidden)
}

/// `reading16` で置き換えた字を元に戻す。
fn show16(w: &mut [u16]) {
    for u in w.iter_mut().filter(|u| (HIDE..HIDE + 0x100).contains(u)) {
        *u = 0x3000 + (*u & 0xff);
    }
}

/// 置き換えに使う、私用領域の字の始まり (外字はもっと前の番号を使う)。
const HIDE: u16 = 0xf300;

fn split0(buf: &[u16], n: usize) -> Vec<String> {
    buf.split(|&u| u == 0).take(n).map(String::from_utf16_lossy).collect()
}

impl Engine {
    /// 辞書とモデルを開く。`index_cache` に辞書の索引を置く (無ければ作って書く)。
    pub fn open(lex: &Path, model: &Path, index_cache: Option<&Path>) -> Result<Engine, String> {
        let lexm = Mapped::open(lex).map_err(|e| format!("辞書を開けない: {e}"))?;
        let modelm = Mapped::open(model).map_err(|e| format!("モデルを開けない: {e}"))?;
        let idx = index_cache.and_then(|p| Mapped::open(p).ok());
        Self::from_maps(lexm, modelm, idx, index_cache)
    }

    fn from_maps(lexm: Mapped, modelm: Mapped, idx: Option<Mapped>, index_cache: Option<&Path>) -> Result<Engine, String> {
        let e = unsafe {
            match &idx {
                Some(i) => kkc_open_index(
                    lexm.ptr as _,
                    lexm.len,
                    modelm.ptr as _,
                    modelm.len,
                    i.ptr as _,
                    i.len,
                ),
                None => kkc_open(lexm.ptr as _, lexm.len, modelm.ptr as _, modelm.len),
            }
        };
        if e.is_null() {
            return Err("エンジンを開けない (辞書かモデルの形式が違う)".into());
        }
        let mut eng = Engine { e, _lex: lexm, _model: modelm, _idx: idx, right_ctx: false, user_words: HashMap::new(), user_max_len: 0, hidden: false };
        unsafe {
            // 索引が無かった・古かった時は書き直す (次に開くアプリから速くなる)
            if let Some(p) = index_cache {
                if kkc_index_used(e) == 0 {
                    let need = kkc_index_save(e, std::ptr::null_mut(), 0);
                    if need > 0 {
                        let mut buf = vec![0u8; need];
                        if kkc_index_save(e, buf.as_mut_ptr() as _, need) == need {
                            let _ = write_atomic(p, &buf);
                        }
                    }
                }
            }
            // 英字の打ち分けは既定で切る。設定で入れた時は、変換のたびに core が set_latin で入れる。
            kkc_set_latin(e, 0);
            kkc_set_latin_mid2(e, 0);
            // 誤字訂正は既定で切る。候補の一覧を作る時だけ入れる (core の clause_cands_raw)。
            // 変換の区切りに入れると、文節の読みと打った読みがずれて表示が崩れる。
            kkc_set_typo(e, 0, 0.0);
            kkc_set_threads(e, 2);
            eng.right_ctx = kkc_has_right_ctx(e) != 0;
        }
        Ok(eng)
    }

    /// エンジンの打ち間違いの直し (ラティスに直した語を足す)。bias は直した語のコストの上乗せ。
    pub fn set_typo(&mut self, on: bool, bias: f32) {
        unsafe { kkc_set_typo(self.e, on as c_int, bias) }
    }

    pub fn set_threads(&mut self, n: i32) {
        unsafe { kkc_set_threads(self.e, n) }
    }
    /// 提案: オンにすると、打ち間違いの直し・英単語・記号だけの候補などを、候補に混ぜず `last_suggest` に出す。
    pub fn set_suggest(&mut self, on: bool) {
        unsafe { kkc_set_suggest(self.e, on as c_int) }
    }

    /// 直前のconvertの提案 (種類, 表記)。種類は `Suggest`。
    pub fn last_suggest(&mut self) -> Vec<(Suggest, String)> {
        let mut out = vec![0u16; 8192];
        let mut kinds = vec![0i32; 64];
        let n = unsafe { kkc_last_suggest(self.e, out.as_mut_ptr(), out.len() as c_int, kinds.as_mut_ptr(), kinds.len() as c_int) };
        if n <= 0 {
            return Vec::new();
        }
        if self.hidden {
            show16(&mut out);
        }
        let texts = split0(&out, n as usize);
        texts.into_iter().zip(kinds).map(|(t, k)| (Suggest::from(k), t)).collect()
    }

    pub fn has_right_ctx(&self) -> bool {
        self.right_ctx
    }

    /// 表記ゆれの表 (UTF-8のTSV)。
    pub fn set_variants(&mut self, tsv: &str) -> i32 {
        let w = utf16(tsv);
        unsafe { kkc_set_variants(self.e, w.as_ptr(), w.len() as c_int) }
    }

    /// 英字の打ち分け (ローマ字で打った英単語のエッジ)。mid2 = 英字の語の後ろに残ったキーを読み直してつなぐ (IDha → ID + は)。
    pub fn set_latin(&mut self, on: bool, mid2: bool) {
        unsafe {
            kkc_set_latin(self.e, on as c_int);
            kkc_set_latin_mid2(self.e, (on && mid2) as c_int);
        }
    }

    /// 綴り (英字・数字) に当たる辞書の英字の語の表記。無い時と英字の打ち分けが切ってある時は空。
    /// 直前の変換で、打ち間違いを直した所の読みの区間 (UTF-16 の始め・終わり)。
    pub fn typo_spans(&mut self) -> Vec<(usize, usize)> {
        let mut out = vec![0i32; 64];
        let n = unsafe { kkc_typo_spans(self.e, out.as_mut_ptr(), 64) }.max(0) as usize;
        (0..n.min(32)).map(|i| (out[2 * i].max(0) as usize, out[2 * i + 1].max(0) as usize)).collect()
    }

    /// 読み・表記の語が辞書にあるか。
    pub fn has_word(&mut self, reading: &str, surface: &str) -> bool {
        let (r, s) = (reading16(reading).0, utf16(surface));
        if r.is_empty() || s.is_empty() {
            return false;
        }
        unsafe { kkc_has_word(self.e, r.as_ptr(), r.len() as c_int, s.as_ptr(), s.len() as c_int) != 0 }
    }

    /// 漢字まじりの文に読みを付ける (文書にもとからある文を、変換し直せるようにする)。
    pub fn read_back(&mut self, text: &str) -> String {
        let t = utf16(text);
        if t.is_empty() {
            return String::new();
        }
        let mut out = vec![0u16; t.len() * 8 + 64];
        let n = unsafe { kkc_read_back(self.e, t.as_ptr(), t.len() as c_int, out.as_mut_ptr(), out.len() as c_int) };
        if n <= 0 {
            return text.to_string();
        }
        String::from_utf16_lossy(&out[..n as usize])
    }

    pub fn latin_word(&mut self, key: &str) -> String {
        let k = utf16(key);
        let mut out = vec![0u16; 128];
        let n = unsafe { kkc_latin_word(self.e, k.as_ptr(), k.len() as c_int, out.as_mut_ptr(), 128) };
        String::from_utf16_lossy(&out[..n.max(0) as usize])
    }

    /// 読みの打ち直し (物理キーの打ち間違いを直した読み)。nk = 打ったとおりの読みの字数。直後の1回のconvertにだけ効き、
    /// その変換では打ち間違いのエッジをローマ字の打ち直しの代わりにこれで作る (空でもローマ字の打ち直しを止める)。
    pub fn set_alt_readings(&mut self, alts: &[String], nk: usize) {
        let mut buf = Vec::new();
        let mut lens = Vec::new();
        for a in alts {
            let w = utf16(a);
            lens.push(w.len() as i32);
            buf.extend(w);
        }
        unsafe { kkc_set_alt_readings(self.e, buf.as_ptr(), lens.as_ptr(), lens.len() as c_int, nk as c_int) }
    }

    /// 打ったキーの並びと、読みのi字目がキーの何打目までで決まったか。直後の1回のconvertにだけ効く。
    pub fn set_keys(&mut self, keys: &str, span_end: &[i32]) {
        let k = utf16(keys);
        unsafe { kkc_set_keys(self.e, k.as_ptr(), k.len() as c_int, span_end.as_ptr(), span_end.len() as c_int) }
    }

    /// カーソルの後ろの文。直後の1回のconvertにだけ効く。
    pub fn set_right_ctx(&mut self, text: &str) {
        if !self.right_ctx {
            return;
        }
        let w = utf16(text);
        unsafe { kkc_set_right_ctx(self.e, w.as_ptr(), w.len() as c_int) }
    }

    /// 変換。ctx = 左の文脈、kana = 読み。上位max個の表記。
    pub fn convert(&mut self, ctx: &str, kana: &str, max: usize) -> Vec<String> {
        let c = utf16(ctx);
        let (k, hidden) = reading16(kana);
        self.hidden = hidden;
        if k.is_empty() {
            return Vec::new();
        }
        let split0 = |out: &mut [u16], n: usize| {
            if hidden {
                show16(out);
            }
            split0(out, n)
        };
        let mut cap = 4096usize.max(k.len() * max * 4);
        for _ in 0..3 {
            let mut out = vec![0u16; cap];
            let n = unsafe {
                kkc_convert(
                    self.e,
                    c.as_ptr(),
                    c.len() as c_int,
                    k.as_ptr(),
                    k.len() as c_int,
                    max as c_int,
                    1,
                    out.as_mut_ptr(),
                    cap as c_int,
                )
            };
            if n == -1 {
                cap *= 4;
                continue;
            }
            if n == -3 {
                // モデルの最大長を超えた: 辞書だけで変換する
                let n = unsafe {
                    kkc_convert(
                        self.e,
                        c.as_ptr(),
                        0,
                        k.as_ptr(),
                        k.len() as c_int,
                        max as c_int,
                        0,
                        out.as_mut_ptr(),
                        cap as c_int,
                    )
                };
                return if n > 0 { split0(&mut out, n as usize) } else { Vec::new() };
            }
            return if n > 0 { split0(&mut out, n as usize) } else { Vec::new() };
        }
        Vec::new()
    }

    /// 直前のconvertの1位の候補の語の区切り。
    pub fn last_segments(&mut self) -> Vec<Segment> {
        let mut ends = vec![0i32; 256];
        let mut lens = vec![0i32; 256];
        let n = unsafe { kkc_last_segments(self.e, ends.as_mut_ptr(), lens.as_mut_ptr(), 256) };
        (0..n.max(0) as usize)
            .map(|i| Segment { reading_end: ends[i] as usize, surface_len: lens[i] as usize })
            .collect()
    }

    /// 直前のconvertの1位の候補の語ごとの品詞の左右ID。
    pub fn last_segment_pos(&mut self) -> Vec<(i32, i32)> {
        let mut l = vec![0i32; 256];
        let mut r = vec![0i32; 256];
        let n = unsafe { kkc_last_segment_pos(self.e, l.as_mut_ptr(), r.as_mut_ptr(), 256) };
        (0..n.max(0) as usize).map(|i| (l[i], r[i])).collect()
    }

    /// 直前のconvertの上位の経路。
    pub fn last_paths(&mut self, pmax: usize) -> Vec<Path16> {
        let wcap = 4096usize;
        let tcap = 65536usize;
        let mut costs = vec![0f64; pmax];
        let mut counts = vec![0i32; pmax];
        let mut ends = vec![0i32; wcap];
        let mut lens = vec![0i32; wcap];
        let mut text = vec![0u16; tcap];
        let n = unsafe {
            kkc_last_paths(
                self.e,
                pmax as c_int,
                costs.as_mut_ptr(),
                counts.as_mut_ptr(),
                ends.as_mut_ptr(),
                lens.as_mut_ptr(),
                wcap as c_int,
                text.as_mut_ptr(),
                tcap as c_int,
            )
        };
        if self.hidden {
            show16(&mut text);
        }
        let mut lids = vec![0i32; wcap];
        let mut rids = vec![0i32; wcap];
        unsafe { kkc_last_paths_pos(self.e, pmax as c_int, lids.as_mut_ptr(), rids.as_mut_ptr(), wcap as c_int) };
        let mut out = Vec::new();
        let mut wi = 0usize;
        let mut ti = 0usize;
        for p in 0..n.max(0) as usize {
            let mut words = Vec::new();
            let from = wi;
            for _ in 0..counts[p] as usize {
                let l = lens[wi] as usize;
                words.push((ends[wi] as usize, text[ti..ti + l].to_vec()));
                ti += l;
                wi += 1;
            }
            let pos = (from..wi).map(|k| (lids[k], rids[k])).collect();
            out.push(Path16 { cost: costs[p], words, pos });
        }
        out
    }

    /// 予測: 読みがprefixで始まり、言い切れる形の語の (読み, 表記)。よく使う順に、1つの読みに1つずつ。
    pub fn complete_words(&mut self, prefix: &str, max_extra: usize, max: usize) -> Vec<(String, String)> {
        let p = utf16(prefix);
        let mut out = vec![0u16; 8192];
        let n = unsafe {
            kkc_complete_words(self.e, p.as_ptr(), p.len() as c_int, max_extra as c_int, max as c_int, out.as_mut_ptr(), out.len() as c_int)
        };
        if n <= 0 {
            return Vec::new();
        }
        let v = split0(&out, n as usize * 2);
        v.chunks_exact(2).map(|c| (c[0].clone(), c[1].clone())).collect()
    }

    /// 予測: 読みがprefixで始まる辞書の語 (よく使う順)。
    pub fn complete(&mut self, prefix: &str, max_extra: usize, max: usize) -> Vec<String> {
        let p = utf16(prefix);
        let mut out = vec![0u16; 8192];
        let n = unsafe {
            kkc_complete(
                self.e,
                p.as_ptr(),
                p.len() as c_int,
                max_extra as c_int,
                max as c_int,
                out.as_mut_ptr(),
                out.len() as c_int,
            )
        };
        if n > 0 {
            split0(&out, n as usize)
        } else {
            Vec::new()
        }
    }

    pub fn user_clear(&mut self) {
        unsafe { kkc_user_clear(self.e) }
        self.user_words.clear();
        self.user_max_len = 0;
    }

    /// 語を足す。品詞とコストは辞書にある代表語 (like_r, like_s) から写す。足せたらtrue。
    pub fn user_add(&mut self, reading: &str, surface: &str, like_r: &str, like_s: &str, bonus: i32, whole_only: bool) -> bool {
        let r = reading16(reading).0;
        let s = utf16(surface);
        let tr = utf16(like_r);
        let ts = utf16(like_s);
        let ok = unsafe {
            kkc_user_add_like2(
                self.e,
                r.as_ptr(),
                r.len() as c_int,
                s.as_ptr(),
                s.len() as c_int,
                tr.as_ptr(),
                tr.len() as c_int,
                ts.as_ptr(),
                ts.len() as c_int,
                bonus,
                whole_only as c_int,
            ) != 0
        };
        if ok {
            self.user_words.entry(reading.to_string()).or_default().push(surface.to_string());
            self.user_max_len = self.user_max_len.max(reading.chars().count());
        }
        ok
    }

    /// 読み・表記の語が、user_add で足した語 (ユーザー辞書) に当たるか。
    /// 読み全体が一致する語のほか、文節の一部に現れる登録語も見る。
    pub fn is_user_word(&self, reading: &str, surface: &str) -> bool {
        if self.user_words.is_empty() || reading.is_empty() || surface.is_empty() {
            return false;
        }
        if let Some(v) = self.user_words.get(reading) {
            if v.iter().any(|s| s == surface) {
                return true;
            }
        }
        if self.user_max_len < 2 {
            return false;
        }
        let ch: Vec<char> = reading.chars().collect();
        let max = self.user_max_len.min(ch.len());
        for len in 2..=max {
            for start in 0..=ch.len() - len {
                let sub: String = ch[start..start + len].iter().collect();
                if let Some(v) = self.user_words.get(&sub) {
                    if v.iter().any(|s| !s.is_empty() && surface.contains(s.as_str())) {
                        return true;
                    }
                }
            }
        }
        false
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        unsafe { kkc_close(self.e) }
    }
}

fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, path).or_else(|_| {
        let _ = std::fs::remove_file(&tmp);
        Ok(())
    })
}

#[allow(dead_code)]
fn cstr(s: &str) -> CString {
    CString::new(s).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn assets() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets")
    }

    fn open() -> Engine {
        let a = assets();
        let idx = std::env::temp_dir().join("tzk_test_lex.idx");
        Engine::open(&a.join("kkc_lex_clean.bin"), &a.join("shuntelligence-open-S9.bin"), Some(&idx)).unwrap()
    }

    #[test]
    fn converts_sentence() {
        let mut e = open();
        let c = e.convert("", "きょうはいいてんきです", 5);
        assert_eq!(c[0], "今日はいい天気です");
        let segs = e.last_segments();
        assert!(!segs.is_empty());
        assert_eq!(segs.last().unwrap().reading_end, 11);
        let total: usize = segs.iter().map(|s| s.surface_len).sum();
        assert_eq!(total, c[0].encode_utf16().count());
    }

    /// 設定で選べる2つのモデルが、どれも開けて変換できる。
    #[test]
    fn every_model_converts() {
        let a = assets();
        for m in ["shuntelligence-open-S9.bin", "shuntelligence-open-XS6.bin"] {
            let idx = std::env::temp_dir().join("tzk_test_lex.idx");
            let mut e = Engine::open(&a.join("kkc_lex_clean.bin"), &a.join(m), Some(&idx)).unwrap_or_else(|x| panic!("{m}: {x:?}"));
            let t = std::time::Instant::now();
            let c = e.convert("", "きょうはいいてんきです", 5);
            eprintln!("{m}: {:?} {:?}", c.first(), t.elapsed());
            assert_eq!(c[0], "今日はいい天気です", "{m}");
        }
    }

    /// 同じプロセスで同時に開いても壊れない (エンジンの共有の表は、最初に使った時に作られる)。
    /// ファイルは先に開いておき、初期化と最初の変換が重なるようにする。
    #[test]
    fn opens_from_many_threads() {
        const N: usize = 6;
        let a = assets();
        let go = std::sync::Barrier::new(N);
        std::thread::scope(|s| {
            for _ in 0..N {
                s.spawn(|| {
                    let maps = (Mapped::open(&a.join("kkc_lex_clean.bin")).unwrap(), Mapped::open(&a.join("shuntelligence-open-XS6.bin")).unwrap());
                    let idx = Mapped::open(&std::env::temp_dir().join("tzk_test_lex.idx")).ok();
                    go.wait();
                    let mut e = Engine::from_maps(maps.0, maps.1, idx, None).unwrap();
                    go.wait();
                    e.set_typo(true, 0.0);
                    assert!(!e.convert("", "ひゃくえんとkyou", 5).is_empty());
                });
            }
        });
    }

    /// 濁点・半濁点を付けた字は、そのままの字で出る。切れ目の長さも合う。
    #[test]
    fn keeps_combining_marks() {
        let mut e = open();
        for (kana, want) in [
            ("こ\u{309a}", "こ\u{309a}"),
            ("あ\u{3099}", "あ\u{3099}"),
            ("きょうはか\u{309a}きく", "か\u{309a}"),
            ("ん\u{3099}あ\u{3099}あ\u{3099}", "ん\u{3099}あ\u{3099}あ\u{3099}"),
        ] {
            for s in e.convert("", kana, 8) {
                assert!(s.contains(want), "{kana}: {s}");
            }
            let c = e.convert("", kana, 8);
            let segs = e.last_segments();
            assert_eq!(segs.last().unwrap().reading_end, utf16(kana).len());
            assert_eq!(segs.iter().map(|s| s.surface_len).sum::<usize>(), utf16(&c[0]).len());
            for p in e.last_paths(8) {
                let s: Vec<u16> = p.words.iter().flat_map(|w| w.1.clone()).collect();
                assert!(String::from_utf16_lossy(&s).contains(want));
            }
        }
        assert!(e.user_add("こ\u{309a}ん", "語", "はしら", "柱", 2000, false));
        assert!(e.convert("", "こ\u{309a}ん", 8).iter().any(|s| s == "語"));
        assert_eq!(e.convert("", "きょうは", 1), ["今日は"]);
    }

    #[test]
    fn user_word_and_complete() {
        let mut e = open();
        assert!(e.user_add("ついなちゃん", "ついなちゃん🔥", "はしら", "柱", 2000, true));
        let c = e.convert("", "ついなちゃん", 5);
        assert!(c.iter().any(|s| s == "ついなちゃん🔥"), "{c:?}");
        let p = e.complete("こんにち", 6, 5);
        assert!(p.iter().any(|s| s == "こんにちは"), "{p:?}");
    }
}
