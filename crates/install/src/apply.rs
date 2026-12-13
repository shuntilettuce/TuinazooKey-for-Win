//! 更新の表どおりに新しい版を組み立てる。setup・更新の道具・アプリの中の更新から使う。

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
/// `current` は、いま使っている版のフォルダ。中身が同じファイルはハードリンクで済ませ、
/// 足りない物だけ落とす。途中で止まったら何も切り替えない。
pub fn apply(m: &Manifest, current: &Path, p: &Progress) -> Result<(), String> {
    let target = crate::version_dir(&m.version);
    if same_path(&target, current) {
        // もうこの版で動いている。登録だけ確かめる
        crate::set_install(&target.join("tuinazookey.dll"), &target.join("x86").join("tuinazookey.dll"))?;
        return Ok(());
    }
    let tmp = crate::app_dir().join(format!("{}.tmp", m.version));
    crate::remove_tree(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|e| format!("置き場所を作れません: {e}"))?;

    // 1回目: そのまま使える物と、落とす物に分ける
    p.text("ファイルを確かめています...");
    let mut reuse: Vec<(&crate::manifest::Entry, PathBuf)> = Vec::new();
    let mut fetch: Vec<&crate::manifest::Entry> = Vec::new();
    let mut total = 0u64;
    for e in &m.files {
        let src = current.join(&e.path);
        let ok = std::fs::metadata(&src).map(|x| x.len() == e.size).unwrap_or(false) && hash::sha256_file(&src) == e.sha;
        if ok {
            reuse.push((e, src));
        } else {
            total += e.size;
            fetch.push(e);
        }
    }
    p.set(0, total);

    // そのまま使える物はハードリンク (別のドライブなら写す)
    for (e, src) in &reuse {
        let dst = tmp.join(&e.path);
        if let Some(d) = dst.parent() {
            std::fs::create_dir_all(d).map_err(|x| x.to_string())?;
        }
        if std::fs::hard_link(src, &dst).is_err() {
            std::fs::copy(src, &dst).map_err(|x| format!("{}: {x}", src.display()))?;
        }
    }

    // 足りない物を落とす
    let mut done = 0u64;
    for e in &fetch {
        if p.cancelled() {
            crate::remove_tree(&tmp);
            return Err("中止しました".into());
        }
        p.text(&format!("{} を取得しています", e.path));
        let dst = tmp.join(&e.path);
        let base = done;
        let got = net::get_file(&m.url(e), &dst, |n| p.set(base + n, total))?;
        if got != e.size || hash::sha256_file(&dst) != e.sha {
            crate::remove_tree(&tmp);
            return Err(format!("{} の中身が更新の表と違います", e.path));
        }
        done += got;
        p.set(done, total);
    }

    // 読み込めるか確かめてから置く
    p.text("新しい版を確かめています...");
    let dll = if cfg!(target_pointer_width = "64") { format!("tuinazookey.dll") } else { format!("x86/tuinazookey.dll") };
    crate::self_test(&tmp.join(&dll), &m.version)?;

    crate::remove_tree(&target);
    std::fs::rename(&tmp, &target).map_err(|e| format!("新しい版を置けません: {e}"))?;

    p.text("登録を切り替えています...");
    crate::set_install(&target.join("tuinazookey.dll"), &target.join("x86").join("tuinazookey.dll"))?;
    let setup = target.join("tuinazookey-setup.exe");
    crate::write_uninstall(&m.version, &setup);
    crate::cleanup_versions(&m.version);
    p.set(total, total);
    Ok(())
}

fn same_path(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

