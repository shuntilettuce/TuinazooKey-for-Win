//! GitHubのReleaseから最新の版を探し、配布のzipを落として入れる (shunti IMEの更新と同じ作り)。
//!
//! 版はReleaseの一覧 (api.github.com) のタグ `v<版>-win` から読む。配布のzipは `tuinazookey-v<版>-win64.zip`。
//! 落としたzipはGitHubが添付に付けるSHA-256 (digest) と比べてから展開し、中のインストーラーを動かす。
//! 変更点は本文の `<!-- 更新の確認 ... -->` (ページには出ない) の行、無ければ本文の箇条書きから出す。

use crate::json::{self, Json};
use crate::ui::Progress;
use crate::{hash, net};
use std::path::{Path, PathBuf};

const API: &str = "https://api.github.com/repos/shuntilettuce/TuinazooKey-for-Win/releases?per_page=30";
const TAG_PREFIX: &str = "v";
const TAG_SUFFIX: &str = "-win";

#[derive(Clone, Debug, Default)]
pub struct Release {
    pub version: String,
    pub zip_url: String,
    pub zip_name: String,
    pub size: u64,
    /// 添付のSHA-256 (16進の小文字)
    pub sha256: String,
    pub page_url: String,
    pub changes: Vec<String>,
}

/// Releaseの一覧を取ってくる場所。TZK_UPDATE_URL で差し替えられる (試験用。ファイルの名前でもよい)。
fn list_url() -> String {
    std::env::var("TZK_UPDATE_URL").unwrap_or_else(|_| API.to_string())
}

/// 最新の版を調べる。
pub fn fetch_latest() -> Result<Release, String> {
    let body = net::get_text(&list_url())?;
    latest(&body).ok_or_else(|| "Windows版のリリースが見つかりませんでした".to_string())
}

/// Releaseの一覧 (JSON) から、配布のzipがある最新の版。下書きと試用版は見ない。
pub fn latest(body: &str) -> Option<Release> {
    let all = json::parse(body)?;
    let mut best: Option<Release> = None;
    for r in all.as_arr()? {
        if r.get("draft").and_then(Json::as_bool).unwrap_or(false) || r.get("prerelease").and_then(Json::as_bool).unwrap_or(false) {
            continue;
        }
        let Some(tag) = r.get("tag_name").and_then(Json::as_str) else { continue };
        let Some(ver) = tag.strip_prefix(TAG_PREFIX).and_then(|v| v.strip_suffix(TAG_SUFFIX)) else { continue };
        if !crate::manifest::safe_version(ver) {
            continue;
        }
        if let Some(b) = &best {
            if !crate::newer(ver, &b.version) {
                continue;
            }
        }
        let want = format!("tuinazookey-v{ver}-win64.zip");
        let Some(asset) = r.get("assets").and_then(Json::as_arr).and_then(|a| a.iter().find(|x| x.get("name").and_then(Json::as_str) == Some(want.as_str()))) else {
            continue;
        };
        let Some(url) = asset.get("browser_download_url").and_then(Json::as_str) else { continue };
        let sha = asset.get("digest").and_then(Json::as_str).and_then(|d| d.strip_prefix("sha256:")).unwrap_or("").to_ascii_lowercase();
        best = Some(Release {
            version: ver.to_string(),
            zip_url: url.to_string(),
            zip_name: want,
            size: asset.get("size").and_then(Json::as_u64).unwrap_or(0),
            sha256: sha,
            page_url: r.get("html_url").and_then(Json::as_str).unwrap_or("").to_string(),
            changes: change_lines(r.get("body").and_then(Json::as_str).unwrap_or("")),
        });
    }
    best
}

/// 確認の画面に出す変更点 (8行まで)。
pub fn change_lines(md: &str) -> Vec<String> {
    let mut out = Vec::new();
    let tag = "<!-- 更新の確認";
    if let Some(a) = md.find(tag) {
        let rest = &md[a + tag.len()..];
        let inner = rest.find("-->").map(|e| &rest[..e]).unwrap_or(rest);
        for line in inner.lines() {
            let l = line.trim_end();
            let l = l.strip_prefix("- ").or_else(|| l.strip_prefix("・")).unwrap_or(l).trim();
            if !l.is_empty() {
                out.push(l.to_string());
            }
            if out.len() >= 8 {
                break;
            }
        }
        return out;
    }
    for line in md.lines() {
        if line.starts_with("## ") && !out.is_empty() {
            break;
        }
        let Some(l) = line.strip_prefix("- ") else { continue };
        // 「- **見出し**: 説明」は見出しだけ
        let l = match l.strip_prefix("**").and_then(|x| x.find("**").map(|e| &x[..e])) {
            Some(h) => h.to_string(),
            None => l.to_string(),
        };
        let t: String = l.chars().filter(|c| !matches!(c, '`' | '*' | '\r')).collect();
        if !t.trim().is_empty() {
            out.push(t.trim().to_string());
        }
        if out.len() >= 8 {
            break;
        }
    }
    out
}

/// zipを落として確かめ、展開して中のインストーラーを起こす。起こせたらOk (インストーラーは自分で終わりを知らせる)。
pub fn download_and_install(r: &Release, p: &Progress) -> Result<(), String> {
    if std::env::var_os("TZK_UPDATE_URL").is_none() && !r.zip_url.starts_with("https://") {
        return Err("配布のファイルの場所が https ではありません".into());
    }
    if r.sha256.len() != 64 {
        return Err("配布のファイルの確かめ方（SHA-256）がリリースにありません".into());
    }
    crate::remove_tree(&crate::app_dir().join("download"));
    // 中止した前の回がまだ片付けの途中でも混ざらないように、回ごとに別のフォルダにする
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let dir = crate::app_dir().join("download").join(format!("{}-{ms}", std::process::id()));
    let r = fetch_and_start(r, p, &dir);
    if r.is_err() {
        crate::remove_tree(&dir);
    }
    r
}

fn fetch_and_start(r: &Release, p: &Progress, dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("置き場所を作れません：{e}"))?;
    let zip = dir.join(&r.zip_name);
    p.text("配布のファイルを取得しています");
    p.set(0, r.size);
    net::get_file(&r.zip_url, &zip, |n| {
        p.set(n, r.size);
        !p.cancelled()
    })?;
    p.text("中身を確かめています...");
    if hash::sha256_file(&zip) != r.sha256 {
        return Err("配布のファイルの中身がリリースと違います".into());
    }
    p.check()?;
    p.text("展開しています...");
    let x = dir.join("x");
    std::fs::create_dir_all(&x).map_err(|e| e.to_string())?;
    let ok = std::process::Command::new("tar")
        .arg("-xf")
        .arg(&zip)
        .arg("-C")
        .arg(&x)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    let _ = std::fs::remove_file(&zip);
    if !ok {
        return Err("配布のファイルを展開できませんでした".into());
    }
    let setup = find(&x, "tuinazookey-setup.exe").ok_or("配布のファイルにインストーラーがありません")?;
    p.commit()?;
    p.text("インストーラーを起動しています...");
    std::process::Command::new(&setup).current_dir(setup.parent().unwrap_or(&x)).spawn().map_err(|e| format!("インストーラーを起動できません：{e}"))?;
    Ok(())
}

fn find(dir: &Path, name: &str) -> Option<PathBuf> {
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).ok()?.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if e.file_name().to_string_lossy().eq_ignore_ascii_case(name) {
                return Some(p);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = r#"[
      {"tag_name":"v0.2.0-win","draft":false,"prerelease":true,"html_url":"https://x/p","body":"","assets":[{"name":"tuinazookey-v0.2.0-win64.zip","size":5,"digest":"sha256:AA","browser_download_url":"https://x/a"}]},
      {"tag_name":"v0.1.2-win","draft":false,"prerelease":false,"html_url":"https://x/v012","body":"- **誤字訂正**: 3段階に\n- 英字の打ち分け\n## 導入\n- 入れ方","assets":[{"name":"latest.tsv"},{"name":"tuinazookey-v0.1.2-win64.zip","size":100,"digest":"sha256:ABCDEF","browser_download_url":"https://x/z"}]},
      {"tag_name":"v0.1.1-win","draft":false,"prerelease":false,"html_url":"https://x/v011","body":"","assets":[{"name":"tuinazookey-v0.1.1-win64.zip","size":1,"digest":"sha256:00","browser_download_url":"https://x/y"}]},
      {"tag_name":"windows-v9.9.9","assets":[]}
    ]"#;

    #[test]
    fn picks_newest_stable() {
        let r = latest(LIST).unwrap();
        assert_eq!(r.version, "0.1.2");
        assert_eq!(r.zip_url, "https://x/z");
        assert_eq!(r.sha256, "abcdef");
        assert_eq!(r.size, 100);
        assert_eq!(r.changes, vec!["誤字訂正", "英字の打ち分け"]);
    }

    #[test]
    fn hidden_change_block() {
        let md = "本文\n<!-- 更新の確認\n- 設定を独立した窓に\n・自動更新\n-->\n- ページだけの行";
        assert_eq!(change_lines(md), vec!["設定を独立した窓に", "自動更新"]);
    }
}

#[cfg(test)]
mod live {
    #[test]
    #[ignore]
    fn fetch_from_github() {
        let r = super::fetch_latest().unwrap();
        eprintln!("{} {} {} {} {:?}", r.version, r.zip_url, r.size, r.sha256, r.changes);
    }
}

#[cfg(test)]
mod e2e {
    #[test]
    #[ignore]
    fn download_verify_extract_spawn() {
        let r = super::fetch_latest().unwrap();
        assert_eq!(r.version, "0.1.9");
        assert_eq!(r.changes, vec!["偽の版"]);
        let p = crate::ui::Progress::new();
        super::download_and_install(&r, &p).unwrap();
        assert!(super::find(&crate::app_dir().join("download"), "readme.txt").is_some());
        // 中身を書き換えると断る
        let mut bad = r.clone();
        bad.sha256 = "0".repeat(64);
        assert!(super::download_and_install(&bad, &p).unwrap_err().contains("違います"));
    }
}
