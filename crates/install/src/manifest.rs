//! 更新の内容を書いた表 (latest.tsv)。TAB区切り、1行1項目。
//!
//! ```text
//! version	0.1.1
//! base	https://github.com/.../releases/download/v0.1.1-win
//! page	https://github.com/.../releases/tag/v0.1.1-win
//! note	1行目の説明
//! file	tuinazookey.dll	5155840	<sha256>	tuinazookey.dll
//! ```
//!
//! `file` の並びは「置き場所 (版のフォルダからの相対)・大きさ・SHA-256・配布物の名前」。

use std::path::Path;

#[derive(Clone, Debug)]
pub struct Entry {
    pub path: String,
    pub size: u64,
    pub sha: String,
    pub asset: String,
}

#[derive(Clone, Debug, Default)]
pub struct Manifest {
    pub version: String,
    pub base: String,
    pub page: String,
    pub notes: Vec<String>,
    pub files: Vec<Entry>,
}

impl Manifest {
    pub fn parse(body: &str) -> Result<Manifest, String> {
        let mut m = Manifest::default();
        for line in body.trim_start_matches('\u{feff}').lines() {
            let line = line.trim_end_matches('\r');
            if line.trim().is_empty() || line.starts_with('#') {
                continue;
            }
            let f: Vec<&str> = line.split('\t').collect();
            match f[0] {
                "version" => m.version = f.get(1).unwrap_or(&"").trim().to_string(),
                "base" => m.base = f.get(1).unwrap_or(&"").trim().to_string(),
                "page" => m.page = f.get(1).unwrap_or(&"").trim().to_string(),
                "note" => {
                    let s = f.get(1).unwrap_or(&"").trim().to_string();
                    if !s.is_empty() {
                        m.notes.push(s);
                    }
                }
                "file" => {
                    if f.len() < 5 {
                        return Err("更新の表の file の行が短い".into());
                    }
                    m.files.push(Entry {
                        path: f[1].trim().to_string(),
                        size: f[2].trim().parse().map_err(|_| "更新の表の大きさが読めない".to_string())?,
                        sha: f[3].trim().to_lowercase(),
                        asset: f[4].trim().to_string(),
                    });
                }
                _ => {}
            }
        }
        if m.version.is_empty() || m.files.is_empty() {
            return Err("更新の表が空".into());
        }
        if m.base.is_empty() {
            return Err("更新の表に base がない".into());
        }
        Ok(m)
    }

    pub fn url(&self, e: &Entry) -> String {
        if self.base.starts_with("http") {
            format!("{}/{}", self.base.trim_end_matches('/'), e.asset)
        } else {
            // 試験用: base をフォルダの場所として扱う
            Path::new(&self.base).join(&e.asset).display().to_string()
        }
    }

    pub fn downloads_bytes(&self) -> u64 {
        self.files.iter().map(|e| e.size).sum()
    }

    pub fn write(&self) -> String {
        let mut s = String::new();
        s.push_str("# TuinazooKey 更新の表 (TAB区切り)\n");
        s.push_str(&format!("version\t{}\n", self.version));
        s.push_str(&format!("base\t{}\n", self.base));
        s.push_str(&format!("page\t{}\n", self.page));
        for n in &self.notes {
            s.push_str(&format!("note\t{n}\n"));
        }
        for e in &self.files {
            s.push_str(&format!("file\t{}\t{}\t{}\t{}\n", e.path, e.size, e.sha, e.asset));
        }
        s
    }
}

/// 配布物の名前はフォルダを `_` でつなぐ (`x86/tuinazookey.dll` → `x86_tuinazookey.dll`)。
pub fn asset_name(rel: &str) -> String {
    rel.replace('\\', "/").replace('/', "_")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_roundtrips() {
        let body = "version\t0.2.0\nbase\thttps://例/x\npage\thttps://例\nnote\t1行目\nfile\ttuinazookey.dll\t10\tabc\ttuinazookey.dll\n";
        let m = Manifest::parse(body).unwrap();
        assert_eq!(m.version, "0.2.0");
        assert_eq!(m.files.len(), 1);
        assert_eq!(m.url(&m.files[0]), "https://例/x/tuinazookey.dll");
        let again = Manifest::parse(&m.write()).unwrap();
        assert_eq!(again.version, m.version);
    }

    #[test]
    fn asset_names_are_flat() {
        assert_eq!(asset_name("x86/tuinazookey.dll"), "x86_tuinazookey.dll");
        assert_eq!(asset_name("data/a.tsv"), "data_a.tsv");
    }
}
