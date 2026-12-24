//! 更新用のファイルを落として、新しい版を組み立てる。setup・更新の道具・アプリの中の更新から使う。
//!
//! 表は配布の一式のzip (tuinazookey-vX-win64.zip) を指す。0.2.3までは1つ前の版との差分のzipを
//! 指していて、版を飛ばした人は足りないファイルが出て更新できなかった。

use crate::manifest::Manifest;
use crate::ui::Progress;
use crate::{hash, net};
use std::path::{Path, PathBuf};

/// 更新の表を取ってくる場所。TZK_UPDATE_URL で差し替えられる (試験用)。
pub fn manifest_url() -> String {
    if let Ok(u) = std::env::var("TZK_UPDATE_URL") {
        return u;
    }
    "https://github.com/shuntilettuce/TuinazooKey-for-Win/releases/latest/download/latest.tsv".into()
}

/// いま使っている版のフォルダ。
pub fn running_bundle() -> Option<PathBuf> {
    crate::current_bundle()
}

/// 新しい版を組み立てて、CLSIDを向け直す。途中で止まったら何も切り替えない。
pub fn apply(m: &Manifest, current: &Path, p: &Progress) -> Result<(), String> {
    // 試験 (TZK_UPDATE_URL) のほかは、更新用のファイルも https からだけ取る
    if std::env::var_os("TZK_UPDATE_URL").is_none() && !m.base.starts_with("https://") {
        return Err("更新用のファイルの場所が https ではありません".into());
    }
    let target = crate::version_dir(&m.version);
    if same_path(&target, current) {
        crate::set_install(&target)?;
        return Ok(());
    }
    let tmp = crate::app_dir().join(format!("{}.tmp", m.version));
    let zip = crate::app_dir().join(format!("{}.zip", m.version));
    let made = assemble(m, current, &tmp, &zip, p).and_then(|_| {
        // 読み込めるか確かめてから置く
        p.text("新しい版を確かめています...");
        let dll = if cfg!(target_pointer_width = "64") { "tuinazookey.dll" } else { "x86/tuinazookey.dll" };
        crate::self_test(&tmp.join(dll), &m.version)?;
        // ここから先は切り替えなので、中止は効かない
        p.commit()
    });
    if let Err(e) = made {
        crate::remove_tree(&tmp);
        return Err(e);
    }

    crate::remove_tree(&target);
    std::fs::rename(&tmp, &target).map_err(|e| format!("新しい版を置けません：{e}"))?;

    p.text("登録を切り替えています...");
    crate::set_install(&target)?;
    let setup = target.join("tuinazookey-setup.exe");
    crate::write_uninstall(&m.version, &setup);
    crate::cleanup_versions(&m.version);
    crate::switch_host(&target);
    p.set(m.zip_size, m.zip_size);
    Ok(())
}

/// 表のとおりの一式を tmp に作る。登録や今の版には触らない。
fn assemble(m: &Manifest, current: &Path, tmp: &Path, zip: &Path, p: &Progress) -> Result<(), String> {
    crate::remove_tree(tmp);
    // いまの版と同じファイルは使い回し、変わった物だけをzipから取る。できない時は、下で丸ごと落とす
    if m.zip.is_some() {
        p.text("変わったファイルを調べています...");
        let small = zip.with_extension("part");
        let r = crate::partial::plan_from(m.clone(), &m.zip_url(), current).and_then(|plan| crate::partial::build(&plan, &m.zip_url(), tmp, &small, p));
        let _ = std::fs::remove_file(&small);
        p.check()?;
        if r.is_ok() {
            return Ok(());
        }
        crate::remove_tree(tmp);
    }
    std::fs::create_dir_all(tmp).map_err(|e| format!("置き場所を作れません：{e}"))?;

    // 配布のzipを落として、SHA-256を確かめて展開する
    if m.zip.is_some() {
        let _ = std::fs::remove_file(zip);
        p.text("更新用のファイルを取得しています");
        p.set(0, m.zip_size);
        let got = net::get_file(&m.zip_url(), zip, |n| {
            p.set(n, m.zip_size);
            !p.cancelled()
        });
        if let Err(e) = got {
            let _ = std::fs::remove_file(zip);
            return Err(e);
        }
        if hash::sha256_file(zip) != m.zip_sha {
            let _ = std::fs::remove_file(zip);
            return Err("更新用のファイルの中身が更新の表と違います".into());
        }
        p.text("展開しています...");
        let ok = std::process::Command::new("tar")
            .args(["-xf"])
            .arg(zip)
            .arg("-C")
            .arg(tmp)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        let _ = std::fs::remove_file(zip);
        if !ok {
            return Err("更新用のファイルを展開できませんでした".into());
        }
    }

    // 1つずつ確かめる。zipに無い物は、前の版に同じ物があればハードリンクで済ませる
    p.text("ファイルを確かめています...");
    for e in &m.files {
        p.check()?;
        let f = tmp.join(&e.path);
        if f.exists() {
            let n = std::fs::metadata(&f).map(|x| x.len()).unwrap_or(0);
            if n != e.size || hash::sha256_file(&f) != e.sha {
                return Err(format!("{} の中身が更新の表と違います", e.path));
            }
            continue;
        }
        let old = current.join(&e.path);
        let same = std::fs::metadata(&old).map(|x| x.len() == e.size).unwrap_or(false) && hash::sha256_file(&old) == e.sha;
        if !same {
            return Err(format!("{} が更新用のファイルにありません。zipから入れ直してください", e.path));
        }
        if let Some(d) = f.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        // 同じ物はハードリンクで済ませる。Program Files からはハードリンクを作れないことが
        // あるので、その時は写す
        if std::fs::hard_link(&old, &f).is_err() {
            std::fs::copy(&old, &f).map_err(|e| format!("{}: {e}", f.display()))?;
        }
    }
    Ok(())
}

fn same_path(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 実物で確かめる: TZK_T_MANIFEST の表で、TZK_T_CURRENT (版を飛ばした古い版のフォルダ) から一式を作れるか。
    #[test]
    #[ignore]
    fn assemble_from_skipped_version() {
        let v = |k: &str| std::env::var(k).unwrap();
        let m = Manifest::parse(&std::fs::read_to_string(v("TZK_T_MANIFEST")).unwrap()).unwrap();
        let d = std::env::temp_dir().join(format!("tzk-skip-{}", std::process::id()));
        let r = assemble(&m, Path::new(&v("TZK_T_CURRENT")), &d.join("tmp"), &d.join("a.zip"), &Progress::new());
        crate::remove_tree(&d);
        r.unwrap();
    }

    #[test]
    fn cancelled_download_stops() {
        let d = std::env::temp_dir().join(format!("tzk-cancel-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("x.zip"), "zip").unwrap();
        let m = Manifest { version: "9.9.9".into(), base: d.display().to_string(), zip: Some("x.zip".into()), ..Default::default() };
        let p = Progress::new();
        p.cancel();
        assert_eq!(assemble(&m, &d, &d.join("tmp"), &d.join("a.zip"), &p), Err("中止しました".into()));
        assert!(!d.join("a.zip").exists());
        crate::remove_tree(&d);
    }
}
