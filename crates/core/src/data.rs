//! TuinazooKeyの同梱データ (ジャンル辞書・絵文字・顔文字・異体字・英字・校正・郵便番号・英語・類語)。
//!
//! 小さい表は開いた時に読む。郵便番号・英語・類語は大きいので、初めて使う時に読む。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[derive(Clone, Debug)]
pub struct GenreWord {
    pub surface: String,
    pub hint: String,
    pub genre: &'static str,
}

#[derive(Default)]
pub struct Data {
    dir: PathBuf,
    pub genre: HashMap<String, Vec<GenreWord>>,
    pub emoji: HashMap<String, Vec<String>>,
    pub kaomoji: HashMap<String, Vec<String>>,
    pub variants: HashMap<char, Vec<char>>,
    /// 異体字・旧字体の側の字 (候補ウィンドウで青く出す字)
    pub variant_chars: std::collections::HashSet<char>,
    /// 読み → (小文字, 大文字, 追加形)
    pub letters: HashMap<String, Vec<String>>,
    /// 誤り → (直し, 指摘)
    pub proofread: Vec<(String, String, String)>,
    pub emoji_picker: Vec<(String, Vec<String>)>,
    pub tips: Vec<String>,
    pub tips_tsuina: Vec<String>,
    /// 郵便番号 → 住所 (読み込み直せるようにMutex)
    postal: std::sync::Mutex<Option<std::sync::Arc<HashMap<String, Vec<String>>>>>,
    /// 同梱の表の代わりに使う住所の表 (設定でダウンロードした物)
    pub postal_file: std::sync::Mutex<Option<PathBuf>>,
    english: OnceLock<HashMap<String, Vec<String>>>,
    synonyms: OnceLock<HashMap<String, Vec<String>>>,
    /// 語義の表 (tuinazookey_meanings.tsv) の中身と各行の始まり。見出しのバイト順に並んでいるので二分探索で引く
    meanings_tab: OnceLock<(String, Vec<u32>)>,
}

fn lines(path: &Path) -> Vec<String> {
    match std::fs::read_to_string(path) {
        Ok(s) => s
            .lines()
            .map(|l| l.trim_start_matches('\u{feff}').trim_end_matches('\r'))
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(|l| l.to_string())
            .collect(),
        Err(_) => Vec::new(),
    }
}

pub const GENRES: [(&str, &str); 5] = [
    ("tuinazookey_tuina.tsv", "ついなちゃん"),
    ("tuinazookey_housoushi.tsv", "方相氏・追儺"),
    ("tuinazookey_yokai.tsv", "妖怪"),
    ("tuinazookey_folklore.tsv", "民俗学"),
    ("tuinazookey_anthropology.tsv", "文化人類学"),
];

impl Data {
    pub fn empty() -> Data {
        Data::default()
    }

    pub fn load(dir: &Path) -> Data {
        let mut d = Data { dir: dir.to_path_buf(), ..Default::default() };
        for (file, genre) in GENRES {
            for l in lines(&dir.join(file)) {
                let mut it = l.split('\t');
                let (Some(r), Some(s)) = (it.next(), it.next()) else { continue };
                let hint = it.next().unwrap_or("").to_string();
                d.genre.entry(r.to_string()).or_default().push(GenreWord { surface: s.to_string(), hint, genre });
            }
        }
        for (file, map) in [("tuinazookey_emoji.tsv", &mut d.emoji), ("tuinazookey_kaomoji.tsv", &mut d.kaomoji)] {
            for l in lines(&dir.join(file)) {
                let mut it = l.split('\t');
                let Some(r) = it.next() else { continue };
                let v: Vec<String> = it.filter(|s| !s.is_empty()).map(|s| s.to_string()).collect();
                if !v.is_empty() {
                    map.entry(r.to_string()).or_default().extend(v);
                }
            }
        }
        for l in lines(&dir.join("tuinazookey_variants.tsv")) {
            let mut it = l.split('\t');
            let Some(base) = it.next().and_then(|s| s.chars().next()) else { continue };
            let v: Vec<char> = it.filter_map(|s| s.chars().next()).collect();
            d.variant_chars.extend(v.iter().copied());
            d.variants.entry(base).or_default().extend(v);
        }
        for l in lines(&dir.join("tuinazookey_letters.tsv")) {
            let f: Vec<&str> = l.split('\t').collect();
            if f.len() >= 4 {
                let mut v: Vec<String> = f[2..].iter().filter(|s| !s.is_empty()).map(|s| s.to_string()).collect();
                // 全角の形の後に半角の形も出す (ａ → a)
                let mut half: Vec<String> = v.iter().map(|s| crate::text::half_width(s)).filter(|h| !v.contains(h)).collect();
                half.dedup();
                v.extend(half);
                d.letters.entry(f[0].to_string()).or_default().extend(v);
            }
        }
        for l in lines(&dir.join("tuinazookey_proofread.tsv")) {
            let f: Vec<&str> = l.split('\t').collect();
            if f.len() >= 2 {
                d.proofread.push((f[0].to_string(), f[1].to_string(), f.get(2).unwrap_or(&"").to_string()));
            }
        }
        for l in lines(&dir.join("tuinazookey_emoji_picker.tsv")) {
            let mut it = l.split('\t');
            let Some(name) = it.next() else { continue };
            d.emoji_picker.push((name.to_string(), it.filter(|s| !s.is_empty()).map(|s| s.to_string()).collect()));
        }
        d.tips = lines(&dir.join("tuinazookey_tips.txt"));
        d.tips_tsuina = lines(&dir.join("tuinazookey_tips_tsuina.txt"));
        d
    }

    /// 7桁の郵便番号 → 住所。
    pub fn postal(&self, code: &str) -> Vec<String> {
        let mut g = self.postal.lock().unwrap_or_else(|p| p.into_inner());
        let map = g.get_or_insert_with(|| {
            let file = self.postal_file.lock().ok().and_then(|f| f.clone()).filter(|p| p.exists()).unwrap_or_else(|| self.dir.join("tuinazookey_postal.tsv"));
            let mut m: HashMap<String, Vec<String>> = HashMap::new();
            for l in lines(&file) {
                if let Some((k, v)) = l.split_once('\t') {
                    let e = m.entry(k.to_string()).or_default();
                    if !e.iter().any(|x| x == v) {
                        e.push(v.to_string());
                    }
                }
            }
            std::sync::Arc::new(m)
        });
        map.get(code).cloned().unwrap_or_default()
    }

    /// 住所の表を読み直す (次に引いた時)。
    pub fn reload_postal(&self) {
        *self.postal.lock().unwrap_or_else(|p| p.into_inner()) = None;
    }

    /// 表記 → 英単語 (よく使う順)。
    /// 語義 (出どころ, 語義の文)。出どころは w=Wiktionary日本語版、p=Wikipedia日本語版の記事冒頭
    pub fn meanings(&self, surface: &str) -> Vec<(char, String)> {
        let (body, starts) = self.meanings_tab.get_or_init(|| {
            let body = std::fs::read_to_string(self.dir.join("tuinazookey_meanings.tsv")).unwrap_or_default();
            let mut starts = Vec::new();
            let mut at = 0usize;
            for l in body.split_inclusive('\n') {
                if !l.starts_with('#') && l.contains('\t') {
                    starts.push(at as u32);
                }
                at += l.len();
            }
            (body, starts)
        });
        let line = |i: usize| -> &str {
            let s = &body[starts[i] as usize..];
            s.split('\n').next().unwrap_or("").trim_end_matches('\r')
        };
        let head = |i: usize| line(i).split('\t').next().unwrap_or("");
        let (mut lo, mut hi) = (0usize, starts.len());
        while lo < hi {
            let mid = (lo + hi) / 2;
            if head(mid).as_bytes() < surface.as_bytes() {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        let mut i = lo;
        let mut out = Vec::new();
        while i < starts.len() && head(i) == surface {
            let f: Vec<&str> = line(i).split('\t').collect();
            if f.len() >= 4 {
                out.push((f[2].chars().next().unwrap_or('w'), f[3].to_string()));
            }
            i += 1;
        }
        out
    }

    pub fn english(&self, surface: &str) -> Vec<String> {
        let map = self.english.get_or_init(|| {
            let mut m: HashMap<String, Vec<String>> = HashMap::new();
            for l in lines(&self.dir.join("tuinazookey_english.tsv")) {
                let f: Vec<&str> = l.split('\t').collect();
                if f.len() >= 3 {
                    let words: Vec<String> = f[2..].iter().filter(|s| !s.is_empty()).map(|s| s.to_string()).collect();
                    m.entry(f[0].to_string()).or_default().extend(words.iter().cloned());
                    if !f[1].is_empty() && f[1] != "きごう" {
                        m.entry(f[1].to_string()).or_default().extend(words);
                    }
                }
            }
            m
        });
        let mut v = map.get(surface).cloned().unwrap_or_default();
        let mut seen = std::collections::HashSet::new();
        v.retain(|s| seen.insert(s.clone()));
        v
    }

    /// 読みか表記 → 類語 (表記)。
    pub fn synonyms(&self, key: &str) -> Vec<String> {
        let map = self.synonyms.get_or_init(|| {
            let mut m: HashMap<String, Vec<String>> = HashMap::new();
            for l in lines(&self.dir.join("tuinazookey_synonyms.tsv")) {
                let f: Vec<&str> = l.split('\t').collect();
                if f.len() < 4 {
                    continue;
                }
                let words: Vec<String> = f[4..]
                    .iter()
                    .filter_map(|s| s.split('=').next())
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string())
                    .collect();
                for k in [f[0], f[2]] {
                    if !k.is_empty() {
                        m.entry(k.to_string()).or_default().extend(words.iter().cloned());
                    }
                }
            }
            m
        });
        let mut v = map.get(key).cloned().unwrap_or_default();
        let mut seen = std::collections::HashSet::new();
        v.retain(|s| s != key && seen.insert(s.clone()));
        v
    }

    /// 表記の中の字を異体字・旧字体にしたもの (1字ずつ替えた形と、全部替えた形)。
    pub fn variant_forms(&self, surface: &str) -> Vec<String> {
        let chars: Vec<char> = surface.chars().collect();
        let mut out = Vec::new();
        let mut all = chars.clone();
        let mut hits = 0;
        for (i, c) in chars.iter().enumerate() {
            if let Some(vs) = self.variants.get(c) {
                hits += 1;
                all[i] = vs[0];
                for v in vs {
                    let mut x = chars.clone();
                    x[i] = *v;
                    out.push(x.into_iter().collect::<String>());
                }
            }
        }
        if hits > 1 {
            out.insert(0, all.into_iter().collect());
        }
        out
    }

    /// 確定した文の中の、校正の表に当たる所 (誤り, 直し, 指摘)。
    pub fn proofread_hits(&self, text: &str) -> Vec<(String, String, String)> {
        self.proofread.iter().filter(|(w, _, _)| text.contains(w.as_str())).cloned().collect()
    }
}
