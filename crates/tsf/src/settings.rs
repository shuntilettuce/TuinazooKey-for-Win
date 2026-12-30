//! 設定の読み書き (%LOCALAPPDATA%\TuinazooKey\user\settings.tsv、1行に「キーTAB値」)。
//!
//! 設定はプロセスの中で共有し、ファイルが変わったら読み直す (別のアプリで変えた設定も届く)。
//! 設定のウィンドウはprefs.rs。

use std::collections::HashMap;

/// Settings are process-wide: the window and the TIP run on different threads.
static CFG: std::sync::OnceLock<std::sync::Mutex<Option<HashMap<String, String>>>> =
    std::sync::OnceLock::new();

fn cache() -> &'static std::sync::Mutex<Option<HashMap<String, String>>> {
    CFG.get_or_init(|| std::sync::Mutex::new(None))
}


fn path_for(name: &str) -> std::path::PathBuf {
    let dir = crate::shared::user_dir();
    let _ = std::fs::create_dir_all(&dir);
    dir.join(name)
}

fn parse_body(body: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for line in body.lines() {
        if let Some((k, v)) = line.split_once('\t') {
            let k = k.trim();
            if !k.is_empty() {
                out.insert(k.to_string(), v.trim().to_string());
            }
        }
    }
    out
}

/// 設定ファイルの変わり目 (更新時刻と長さ)。別のアプリで変えた設定も、このアプリに届くように見る。
static STAMP: std::sync::Mutex<(Option<std::time::Instant>, Option<(std::time::SystemTime, u64)>)> = std::sync::Mutex::new((None, None));

fn file_stamp() -> Option<(std::time::SystemTime, u64)> {
    let m = std::fs::metadata(path_for("settings.tsv")).ok()?;
    Some((m.modified().ok()?, m.len()))
}

/// 300msに1度だけファイルを見て、変わっていれば読み直す。
fn refresh_if_changed() {
    let mut st = STAMP.lock().unwrap_or_else(|e| e.into_inner());
    let now = std::time::Instant::now();
    if st.0.map(|t| now.duration_since(t).as_millis() < 300).unwrap_or(false) {
        return;
    }
    st.0 = Some(now);
    let s = file_stamp();
    if s != st.1 {
        st.1 = s;
        drop(st);
        reset();
    }
}

fn map() -> HashMap<String, String> {
    refresh_if_changed();
    let mut guard = cache().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(m) = guard.as_ref() {
        return m.clone();
    }
    let body = std::fs::read_to_string(path_for("settings.tsv")).unwrap_or_default();
    let m = parse_body(&body);
    *guard = Some(m.clone());
    m
}

fn reset() {
    let mut guard = cache().lock().unwrap_or_else(|e| e.into_inner());
    *guard = None;
}

pub fn get(key: &str) -> Option<String> {
    map().get(key).cloned()
}

pub fn bool_of(key: &str, default: bool) -> bool {
    match map().get(key) {
        Some(v) => v == "1" || v == "true",
        None => default,
    }
}

pub fn int_of(key: &str, default: i64) -> i64 {
    map()
        .get(key)
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(default)
}

fn save(m: &HashMap<String, String>) {
    let mut keys: Vec<&String> = m.keys().collect();
    keys.sort();
    let body: String = keys
        .iter()
        .map(|k| format!("{}\t{}\n", k, m.get(*k).cloned().unwrap_or_default()))
        .collect();
    // 書いている途中の (空の) ファイルをほかのアプリに読ませないよう、別の名前で書いてから置き換える
    let to = path_for("settings.tsv");
    let tmp = to.with_extension(format!("{}.tmp", std::process::id()));
    if std::fs::write(&tmp, &body).is_ok() && std::fs::rename(&tmp, &to).is_ok() {
        return;
    }
    let _ = std::fs::remove_file(&tmp);
    let _ = std::fs::write(&to, body);
}

/// ファイルにいま書いてある設定。読めない時・空の時はNone。
fn on_disk() -> Option<HashMap<String, String>> {
    let m = parse_body(&std::fs::read_to_string(path_for("settings.tsv")).ok()?);
    (!m.is_empty()).then_some(m)
}

pub fn set(key: &str, value: &str) {
    let mut guard = cache().lock().unwrap_or_else(|e| e.into_inner());
    // 覚えている分は古いことがある。それを丸ごと書くと、ほかのアプリで変えた設定が元に戻る
    let was = guard.take();
    let mut m = on_disk().or(was).unwrap_or_default();
    m.insert(key.to_string(), value.to_string());
    save(&m);
    *guard = Some(m);
    drop(guard);
    // 自分で書いた分は読み直さなくてよい
    let mut st = STAMP.lock().unwrap_or_else(|e| e.into_inner());
    st.1 = file_stamp();
}

fn copy(src: &str, dst: &str) -> bool {
    let from = path_for(src);
    if !from.exists() {
        return true;
    }
    std::fs::copy(from, path_for(dst)).is_ok()
}

pub fn backup_save() -> bool {
    copy("settings.tsv", "settings_backup.tsv") && copy("user_dict.tsv", "user_dict_backup.tsv")
}

pub fn backup_load() -> bool {
    let dst = path_for("settings.tsv");
    let src = path_for("settings_backup.tsv");
    if !src.exists() {
        return false;
    }
    if std::fs::copy(src, dst).is_err() {
        return false;
    }
    let _ = copy("user_dict_backup.tsv", "user_dict.tsv");
    reset();
    crate::maki::reload_settings();
    true
}



/// 設定のウィンドウを開く・閉じる。設定は本体 (`tuinazookey-host.exe --prefs`) の独立したウィンドウで開く。
/// アプリの中で開くと、そのアプリが読み込んだ古い版の画面になるため。試験の時と、起こせない時はこの場で開く
pub fn toggle() {
    if crate::ui::test_mode() || crate::host::is_prefs_process() || !crate::ipc::spawn_prefs() {
        crate::prefs::toggle();
    }
}

/// 本体の側: 頼まれるたびに設定ファイルを見る (ほかのアプリで変えた直後の打鍵にも効かせる)。
pub fn refresh_now() {
    STAMP.lock().unwrap_or_else(|e| e.into_inner()).0 = None;
    refresh_if_changed();
}


#[cfg(test)]
mod tests {
    #[test]
    fn set_keeps_what_others_wrote() {
        let d = std::env::temp_dir().join(format!("tzk-settings-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::env::set_var("TZK_USER_DIR", &d);
        super::set("a", "1");
        // ほかのアプリが書く。このプロセスはまだ古い分を覚えている
        std::fs::write(d.join("settings.tsv"), "a\t2\nb\t3\n").unwrap();
        super::set("c", "4");
        let body = std::fs::read_to_string(d.join("settings.tsv")).unwrap();
        let left = std::fs::read_dir(&d).unwrap().count();
        std::fs::remove_dir_all(&d).unwrap();
        assert_eq!(body, "a\t2\nb\t3\nc\t4\n");
        assert_eq!(left, 1, "書きかけのファイルが残っている");
    }
}
