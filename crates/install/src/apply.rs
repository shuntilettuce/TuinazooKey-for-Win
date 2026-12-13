//! 配布のzipを落として、新しい版を組み立てる。setup・更新の道具・アプリの中の更新から使う。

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

/// いま使っている版のフォルダ (CLSIDの登録から)。
pub fn running_bundle() -> Option<PathBuf> {
    crate::current_bundle()
}

/// 新しい版を組み立てて、CLSIDを向け直す。
///
/// 配布のzipを1つ落として展開する。前の版と同じファイルはハードリンクに置き換えて、
/// 置き場所を増やさない。途中で止まったら何も切り替えない。
pub fn apply(m: &Manifest, current: &Path, p: &Progress) -> Result<(), String> {
    let target = crate::version_dir(&m.version);
    if same_path(&target, current) {
        crate::set_install(&target.join("tuinazookey.dll"), &target.join("x86").join("tuinazookey.dll"))?;
        return Ok(());
    }
    let tmp = crate::app_dir().join(format!("{}.tmp", m.version));
    crate::remove_tree(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|e| format!("置き場所を作れません: {e}"))?;

    // 配布のzipを落として、SHA-256を確かめる
    let zip = crate::app_dir().join(format!("{}.zip", m.version));
    let _ = std::fs::remove_file(&zip);
    p.text("配布のzipを取得しています");
    p.set(0, m.zip_size);
    net::get_file(&m.zip_url(), &zip, |n| p.set(n, m.zip_size))?;
    if hash::sha256_file(&zip) != m.zip_sha {
        let _ = std::fs::remove_file(&zip);
        crate::remove_tree(&tmp);
        return Err("配布のzipの中身が更新の表と違います".into());
    }

    // 展開する (Windowsに入っているtar.exe。zipを読める)
    p.text("展開しています...");
    let ok = std::process::Command::new("tar")
        .args(["-xf"])
        .arg(&zip)
        .arg("-C")
        .arg(&tmp)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    let _ = std::fs::remove_file(&zip);
    if !ok {
        crate::remove_tree(&tmp);
        return Err("配布のzipを展開できませんでした".into());
    }

    // 1つずつ大きさとSHA-256を確かめる
    p.text("ファイルを確かめています...");
    for e in &m.files {
        let f = tmp.join(&e.path);
        let n = std::fs::metadata(&f).map(|x| x.len()).unwrap_or(0);
        if n != e.size || hash::sha256_file(&f) != e.sha {
            crate::remove_tree(&tmp);
            return Err(format!("{} の中身が更新の表と違います", e.path));
        }
    }
    // 前の版と同じ物はハードリンクにする (置き場所を増やさない)
    for e in &m.files {
        let old = current.join(&e.path);
        if std::fs::metadata(&old).map(|x| x.len() == e.size).unwrap_or(false) && hash::sha256_file(&old) == e.sha {
            let new = tmp.join(&e.path);
            let _ = std::fs::remove_file(&new);
            let _ = std::fs::hard_link(&old, &new);
        }
    }

    // 読み込めるか確かめてから置く
    p.text("新しい版を確かめています...");
    let dll = if cfg!(target_pointer_width = "64") { "tuinazookey.dll".to_string() } else { "x86/tuinazookey.dll".to_string() };
    crate::self_test(&tmp.join(&dll), &m.version)?;

    crate::remove_tree(&target);
    std::fs::rename(&tmp, &target).map_err(|e| format!("新しい版を置けません: {e}"))?;

    p.text("登録を切り替えています...");
    crate::set_install(&target.join("tuinazookey.dll"), &target.join("x86").join("tuinazookey.dll"))?;
    let setup = target.join("tuinazookey-setup.exe");
    crate::write_uninstall(&m.version, &setup);
    crate::cleanup_versions(&m.version);
    p.set(m.zip_size, m.zip_size);
    Ok(())
}

fn same_path(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}
