//! 更新の表 (*.tsv) の読み書き。
//!
//! ```text
//! version	0.1.1
//! base	https://github.com/.../releases/download/v0.1.1-win
//! page	https://github.com/.../releases/tag/v0.1.1-win
//! zip	tuinazookey-v0.1.1-win64.zip
//! zipsize	44214687
//! zipsha	<sha256>
//! note	1行目の説明
//! file	tuinazookey.dll	5155840	<sha256>
//! ```
//!
//! `file` の並びは「置き場所 (版のフォルダからの相対)・大きさ・SHA-256」。
//! 配布のzipは1つだけで、更新もそのzipを落として展開する。

#[derive(Clone, Debug)]
pub struct Entry {
    pub path: String,
    pub size: u64,
    pub sha: String,
}

#[derive(Clone, Debug, Default)]
pub struct Manifest {
    pub version: String,
    pub base: String,
    pub page: String,
    pub notes: Vec<String>,
    pub zip: Option<String>,
    pub zip_size: u64,
    pub zip_sha: String,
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
                "zip" => m.zip = Some(f.get(1).unwrap_or(&"").trim().to_string()).filter(|s| !s.is_empty()),
                "zipsize" => m.zip_size = f.get(1).unwrap_or(&"0").trim().parse().unwrap_or(0),
                "zipsha" => m.zip_sha = f.get(1).unwrap_or(&"").trim().to_lowercase(),
                "note" => {
                    let s = f.get(1).unwrap_or(&"").trim().to_string();
                    if !s.is_empty() {
                        m.notes.push(s);
                    }
                }
                "file" => {
                    if f.len() < 4 {
                        return Err("更新の表の file の行が短い".into());
                    }
                    m.files.push(Entry {
                        path: f[1].trim().to_string(),
                        size: f[2].trim().parse().map_err(|_| "更新の表の大きさが読めない".to_string())?,
                        sha: f[3].trim().to_lowercase(),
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
        // 版名・ファイル名・zip の名前はそのままフォルダの名前とパスになる。置き場所の外を指せないようにする
        if !safe_version(&m.version) {
            return Err(format!("更新の表の版名が正しくない: {}", m.version));
        }
        if let Some(z) = &m.zip {
            if !safe_name(z) {
                return Err(format!("更新の表の zip の名前が正しくない: {z}"));
            }
        }
        for e in &m.files {
            if !safe_rel_path(&e.path) {
                return Err(format!("更新の表のファイルの場所が正しくない: {}", e.path));
            }
        }
        Ok(m)
    }

    /// 置き場所 (版のフォルダ) のURL。base が http でなければフォルダとして扱う (試験用)。
    fn base_url(&self) -> std::path::PathBuf {
        std::path::PathBuf::from(&self.base)
    }

    pub fn zip_url(&self) -> String {
        let name = self.zip.clone().unwrap_or_default();
        if self.base.starts_with("http") {
            format!("{}/{}", self.base.trim_end_matches('/'), name)
        } else {
            self.base_url().join(name).display().to_string()
        }
    }

    pub fn write(&self) -> String {
        let mut s = String::new();
        s.push_str("# TuinazooKey 更新の表 (TAB区切り)\n");
        s.push_str(&format!("version\t{}\n", self.version));
        s.push_str(&format!("base\t{}\n", self.base));
        s.push_str(&format!("page\t{}\n", self.page));
        if let Some(z) = &self.zip {
            s.push_str(&format!("zip\t{z}\n"));
            s.push_str(&format!("zipsize\t{}\n", self.zip_size));
            s.push_str(&format!("zipsha\t{}\n", self.zip_sha));
        }
        for n in &self.notes {
            s.push_str(&format!("note\t{n}\n"));
        }
        for e in &self.files {
            s.push_str(&format!("file\t{}\t{}\t{}\n", e.path, e.size, e.sha));
        }
        s
    }
}

/// 版名: 英数字と . - _ だけ。. で始まらない。
pub fn safe_version(v: &str) -> bool {
    !v.is_empty() && v.len() <= 40 && !v.starts_with('.') && v.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

/// フォルダを含まない 1 つのファイル名。
fn safe_name(n: &str) -> bool {
    !n.is_empty() && n != "." && n != ".." && !n.contains(['/', '\\', ':'])
}

/// 版のフォルダからの相対パス。絶対パス・ドライブ・.. を含まない。区切りは / か \。
fn safe_rel_path(p: &str) -> bool {
    !p.is_empty() && !p.starts_with(['/', '\\']) && p.split(['/', '\\']).all(safe_name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_roundtrips() {
        let body = "version\t0.2.0\nbase\thttps://例/x\npage\thttps://例\nzip\tpkg.zip\nzipsize\t10\nzipsha\tabc\nnote\t1行目\nfile\ttuinazookey.dll\t10\tabc\n";
        let m = Manifest::parse(body).unwrap();
        assert_eq!(m.version, "0.2.0");
        assert_eq!(m.files.len(), 1);
        assert_eq!(m.zip_url(), "https://例/x/pkg.zip");
        let again = Manifest::parse(&m.write()).unwrap();
        assert_eq!(again.version, m.version);
        assert_eq!(again.zip, m.zip);
    }

    #[test]
    fn rejects_paths_outside() {
        let ok = "version\t0.2.0\nbase\thttps://x/y\nfile\tx86/tuinazookey.dll\t1\tab\n";
        assert!(Manifest::parse(ok).is_ok());
        for bad in ["version\t..\\..\\x\n", "version\t.\n", "version\tC:x\n"] {
            let body = format!("{bad}base\thttps://x\nfile\ta\t1\tab\n");
            assert!(Manifest::parse(&body).is_err(), "{bad}");
        }
        for bad in ["../a", "a/../../b", "/a", "C:/a", "\\\\srv\\a"] {
            let body = format!("version\t0.2.0\nbase\thttps://x\nfile\t{bad}\t1\tab\n");
            assert!(Manifest::parse(&body).is_err(), "{bad}");
        }
        assert!(Manifest::parse("version\t0.2.0\nbase\thttps://x\nzip\t../z.zip\nfile\ta\t1\tab\n").is_err());
    }
}
