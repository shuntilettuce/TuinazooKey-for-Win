//! 学習 (読みごとに最近選んだ表記) とユーザー辞書。
//!
//! 学習は追記だけのファイルにする。同時に動く別のアプリ (別のプロセス) が書いても壊れず、
//! ファイルが変わったら読み直す。

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::SystemTime;


const KEEP: usize = 6;

/// 学習の記録。ファイルの行:
/// - `読みTAB表記`: その表記を選んだ
/// - `- TAB読みTAB表記`: その表記の学習を消した
/// - `= TAB読みTAB表記TAB段`: 候補の順位を段 (-3〜3、正で上げる) にした (Ctrl+Shift+↑↓)
#[derive(Default)]
pub struct History {
    map: HashMap<String, Vec<String>>,
    /// 順位の段と、登録した順の番号
    ranks: HashMap<(String, String), (i32, u32)>,
    rank_seq: u32,
    /// 旧字体・異体字を含む語を選んだ回数
    counts: HashMap<(String, String), u32>,
    path: Option<PathBuf>,
    stamp: Option<(SystemTime, u64)>,
}

/// 回数を覚えておく語の数。
const COUNTS: usize = 500;

/// 順位の段の範囲。
pub const RANK_MAX: i32 = 2;

fn mtime(p: &Path) -> Option<(SystemTime, u64)> {
    std::fs::metadata(p).ok().and_then(|m| Some((m.modified().ok()?, m.len())))
}

impl History {
    pub fn open(path: &Path) -> History {
        let mut h = History { path: Some(path.to_path_buf()), ..Default::default() };
        h.reload();
        h
    }

    pub fn memory() -> History {
        History::default()
    }

    fn reload(&mut self) {
        let Some(p) = &self.path else { return };
        self.stamp = mtime(p);
        self.map.clear();
        self.ranks.clear();
        self.counts.clear();
        let Ok(body) = std::fs::read_to_string(p) else { return };
        let mut lines = 0;
        for l in body.lines() {
            lines += 1;
            let mut it = l.split('\t');
            match (it.next(), it.next(), it.next()) {
                (Some("="), Some(r), Some(s)) => {
                    let level = it.next().and_then(|x| x.parse::<i32>().ok()).unwrap_or(0).clamp(-RANK_MAX, RANK_MAX);
                    if level == 0 {
                        self.ranks.remove(&(r.to_string(), s.to_string()));
                    } else {
                        Self::put_rank(&mut self.ranks, &mut self.rank_seq, r, s, level);
                    }
                }
                (Some("+"), Some(r), Some(s)) => {
                    let n = it.next().and_then(|x| x.parse::<u32>().ok()).unwrap_or(1);
                    Self::put_count(&mut self.counts, r, s, n);
                }
                (Some("-"), Some(r), Some(s)) => {
                    self.counts.remove(&(r.to_string(), s.to_string()));
                    if let Some(v) = self.map.get_mut(r) {
                        v.retain(|x| x != s);
                    }
                }
                (Some(r), Some(s), None) if !r.is_empty() && !s.is_empty() => Self::bump(&mut self.map, r, s),
                _ => {}
            }
        }
        // 長くなったら詰めて書き直す
        if lines > 4 * (self.map.len() + self.ranks.len() + self.counts.len()).max(500) {
            let mut out = String::new();
            for (r, v) in &self.map {
                for s in v.iter().rev() {
                    out.push_str(&format!("{r}\t{s}\n"));
                }
            }
            for (r, s, level) in self.ranked() {
                out.push_str(&format!("=\t{r}\t{s}\t{level}\n"));
            }
            for ((r, s), n) in &self.counts {
                out.push_str(&format!("+\t{r}\t{s}\t{n}\n"));
            }
            let tmp = p.with_extension("tmp");
            if std::fs::write(&tmp, out).is_ok() {
                let _ = std::fs::rename(&tmp, p);
                self.stamp = mtime(p);
            }
        }
    }

    fn bump(map: &mut HashMap<String, Vec<String>>, r: &str, s: &str) {
        let v = map.entry(r.to_string()).or_default();
        v.retain(|x| x != s);
        v.insert(0, s.to_string());
        v.truncate(KEEP);
    }

    /// 別のプロセスが書いていたら読み直す。
    pub fn refresh(&mut self) {
        if let Some(p) = &self.path {
            if mtime(p) != self.stamp {
                self.reload();
            }
        }
    }

    pub fn get(&self, reading: &str) -> &[String] {
        self.map.get(reading).map(|v| v.as_slice()).unwrap_or(&[])
    }

    /// 読みが1字違いの、学習した語の (読み, 表記) (もしかして用)。新しい順。
    pub fn near(&self, reading: &str) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        for (r, xs) in &self.map {
            if r != reading && !r.starts_with(reading) && crate::extras::within_one(r, reading) {
                for s in xs {
                    if !out.iter().any(|(_, x)| x == s) {
                        out.push((r.clone(), s.clone()));
                    }
                }
            }
        }
        out
    }

    fn append(&mut self, line: &str) {
        let Some(p) = &self.path else { return };
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
            let _ = f.write_all(line.as_bytes());
        }
        self.stamp = mtime(p);
    }

    pub fn record(&mut self, reading: &str, surface: &str) {
        if reading.is_empty() || surface.is_empty() || reading.contains('\t') || surface.contains('\t') {
            return;
        }
        if self.get(reading).first().map(|s| s == surface).unwrap_or(false) {
            return;
        }
        Self::bump(&mut self.map, reading, surface);
        self.append(&format!("{reading}\t{surface}\n"));
    }

    pub fn forget(&mut self, reading: &str, surface: &str) -> bool {
        let Some(v) = self.map.get_mut(reading) else { return false };
        let before = v.len();
        v.retain(|x| x != surface);
        if v.len() == before {
            return false;
        }
        self.counts.remove(&(reading.to_string(), surface.to_string()));
        self.append(&format!("-\t{reading}\t{surface}\n"));
        true
    }

    fn put_count(counts: &mut HashMap<(String, String), u32>, r: &str, s: &str, n: u32) {
        let key = (r.to_string(), s.to_string());
        if counts.len() >= COUNTS && !counts.contains_key(&key) {
            return;
        }
        let c = counts.entry(key).or_default();
        *c = c.saturating_add(n);
    }

    /// この語を選んだ回数 (旧字体・異体字を含む語だけを数える)。
    pub fn count(&self, reading: &str, surface: &str) -> u32 {
        if self.counts.is_empty() {
            return 0;
        }
        self.counts.get(&(reading.to_string(), surface.to_string())).copied().unwrap_or(0)
    }

    pub fn add_count(&mut self, reading: &str, surface: &str) {
        if reading.is_empty() || surface.is_empty() || reading.contains('\t') || surface.contains('\t') {
            return;
        }
        Self::put_count(&mut self.counts, reading, surface, 1);
        self.append(&format!("+\t{reading}\t{surface}\n"));
    }

    /// 候補の順位の段 (0 = 標準)。
    pub fn rank(&self, reading: &str, surface: &str) -> i32 {
        self.ranks.get(&(reading.to_string(), surface.to_string())).map(|x| x.0).unwrap_or(0)
    }

    /// 順位を変えた語の (読み, 表記, 段)。登録した順。
    pub fn ranked(&self) -> Vec<(String, String, i32)> {
        let mut v: Vec<_> = self.ranks.iter().collect();
        v.sort_by_key(|(_, (_, n))| *n);
        v.into_iter().map(|((r, s), (level, _))| (r.clone(), s.clone(), *level)).collect()
    }

    /// 段を変えても、登録した順は変えない。
    fn put_rank(ranks: &mut HashMap<(String, String), (i32, u32)>, seq: &mut u32, r: &str, s: &str, level: i32) {
        *seq += 1;
        let n = *seq;
        ranks.entry((r.to_string(), s.to_string())).and_modify(|x| x.0 = level).or_insert((level, n));
    }

    /// 読みの候補のうち、順位をいちばん上げた表記 (上げたものが無ければNone)。
    pub fn top_ranked(&self, reading: &str) -> Option<String> {
        self.ranks
            .iter()
            .filter(|((r, _), (lv, _))| r == reading && *lv > 0)
            .max_by_key(|(_, (lv, _))| *lv)
            .map(|((_, s), _)| s.clone())
    }

    /// 順位の段を変える。返り値は変えた後の段。
    pub fn set_rank(&mut self, reading: &str, surface: &str, level: i32) -> i32 {
        let level = level.clamp(-RANK_MAX, RANK_MAX);
        if reading.is_empty() || surface.is_empty() || reading.contains('\t') || surface.contains('\t') {
            return 0;
        }
        if level == 0 {
            self.ranks.remove(&(reading.to_string(), surface.to_string()));
        } else {
            Self::put_rank(&mut self.ranks, &mut self.rank_seq, reading, surface, level);
        }
        self.append(&format!("=\t{reading}\t{surface}\t{level}\n"));
        level
    }

    /// 予測用: 読みがprefixで始まる学習語の (読み, 表記)。読みの短い順。
    pub fn starting_with(&self, prefix: &str, max: usize) -> Vec<(String, String)> {
        let mut out: Vec<(usize, String, String)> = Vec::new();
        for (r, v) in &self.map {
            if r.len() > prefix.len() && r.starts_with(prefix) {
                if let Some(s) = v.first() {
                    out.push((r.chars().count(), r.clone(), s.clone()));
                }
            }
        }
        out.sort();
        out.into_iter().map(|(_, r, s)| (r, s)).take(max).collect()
    }
}

/// ユーザー辞書の1語。品詞は活用の種類で持つ (名詞ならNoun)。
#[derive(Clone, Debug, PartialEq, Default)]
pub struct UserWord {
    pub reading: String,
    pub surface: String,
    pub kind: String,
    /// 辞書の管理で分けるパックの名前。空なら未収録
    pub pack: String,
}

pub fn load_user_dict(path: &Path) -> Vec<UserWord> {
    let Ok(body) = std::fs::read_to_string(path) else { return Vec::new() };
    body.lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let mut it = l.split('\t');
            let r = it.next()?.trim();
            let s = it.next()?.trim();
            if r.is_empty() || s.is_empty() {
                return None;
            }
            let kind = it.next().unwrap_or("名詞").trim();
            let pack = it.next().unwrap_or("").trim();
            Some(UserWord { reading: r.into(), surface: s.into(), kind: if kind.is_empty() { "名詞" } else { kind }.into(), pack: pack.into() })
        })
        .collect()
}

pub fn save_user_dict(path: &Path, words: &[UserWord]) -> std::io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let mut out = String::from("# 読み\t単語\t品詞\tパック\n");
    for w in words {
        if w.pack.is_empty() {
            out.push_str(&format!("{}\t{}\t{}\n", w.reading, w.surface, w.kind));
        } else {
            out.push_str(&format!("{}\t{}\t{}\t{}\n", w.reading, w.surface, w.kind, w.pack));
        }
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, out)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_is_mru_and_survives_reload() {
        let p = std::env::temp_dir().join(format!("tzk_hist_{}.tsv", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let mut h = History::open(&p);
        h.record("はし", "箸");
        h.record("はし", "橋");
        h.record("はし", "箸");
        assert_eq!(h.get("はし"), ["箸", "橋"]);
        let mut h2 = History::open(&p);
        assert_eq!(h2.get("はし"), ["箸", "橋"]);
        assert!(h2.forget("はし", "箸"));
        h.refresh();
        assert_eq!(h.get("はし"), ["橋"]);
        let _ = std::fs::remove_file(&p);
    }
}
