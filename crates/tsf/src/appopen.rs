//! ソフトごとに日本語入力の入切を覚える (app_open.tsv)。
//! IMEはソフトのプロセスの中で動くので、自分のプロセスの実行ファイル名がそのソフトの名前になる。
//! ゲームを起動した時に日本語入力が入っていてWASDが打てない、ということを防ぐ。

use std::collections::BTreeMap;
use std::path::PathBuf;

const FILE: &str = "app_open.tsv";

fn path() -> PathBuf {
    crate::shared::user_dir().join(FILE)
}

/// このプロセスの実行ファイル名 (小文字)。
pub fn exe() -> Option<String> {
    let p = std::env::current_exe().ok()?;
    Some(p.file_name()?.to_string_lossy().to_lowercase())
}

fn read() -> BTreeMap<String, bool> {
    std::fs::read_to_string(path())
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let (k, v) = l.split_once('\t')?;
            Some((k.to_string(), v.trim() == "1"))
        })
        .collect()
}

/// 覚えている入切。覚えていなければNone。
pub fn get(exe: &str) -> Option<bool> {
    read().get(exe).copied()
}

/// 入切を覚える。同じ値なら書かない。
pub fn put(exe: &str, on: bool) {
    let mut m = read();
    if m.get(exe) == Some(&on) {
        return;
    }
    m.insert(exe.to_string(), on);
    let body: String = m.iter().map(|(k, v)| format!("{k}\t{}\n", if *v { 1 } else { 0 })).collect();
    let p = path();
    let tmp = p.with_extension("tmp");
    if std::fs::write(&tmp, body).is_ok() {
        let _ = std::fs::rename(&tmp, &p);
    }
}

/// 有効化した時に入れる状態。設定「ソフトごとに入切を覚える」がオフなら、いつも入れる。
pub fn initial() -> bool {
    let first = crate::settings::bool_of("app_default_open", true);
    if !crate::settings::bool_of("app_open_memory", true) {
        return true;
    }
    exe().and_then(|e| get(&e)).unwrap_or(first)
}

/// 入切が変わった時に呼ぶ。
pub fn changed(on: bool) {
    if crate::settings::bool_of("app_open_memory", true) {
        if let Some(e) = exe() {
            put(&e, on);
        }
    }
}
