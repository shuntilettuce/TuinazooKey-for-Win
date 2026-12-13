//! 住所データ (郵便番号): 同梱の表を使い、設定の「住所データをダウンロード／更新」で日本郵便の最新の表に入れ替える。
//!
//! Mac版と同じく、日本郵便のutf_ken_all.zipを取ってきて、%LOCALAPPDATA%\TuinazooKey\user\postal.tsv (郵便番号TAB住所) にする。
//! zipはWindowsに入っているtar.exeで開く。

use std::sync::Mutex;

const URL: &str = "https://www.post.japanpost.jp/service/search/zipcode/download/utf/zip/utf_ken_all.zip";

static STATE: Mutex<Option<String>> = Mutex::new(None);

pub fn user_path() -> std::path::PathBuf {
    crate::shared::user_dir().join("postal.tsv")
}

fn count(path: &std::path::Path) -> usize {
    std::fs::read_to_string(path).map(|s| s.lines().filter(|l| !l.is_empty()).count()).unwrap_or(0)
}

/// 設定のウィンドウに出す、いまの様子。
pub fn status() -> String {
    if let Some(s) = STATE.lock().ok().and_then(|g| g.clone()) {
        return s;
    }
    let p = user_path();
    if p.exists() {
        return format!("ダウンロードしたデータを使用中（{}件の郵便番号）", count(&p));
    }
    let n = count(&crate::shared::bundle_dir("data").join("tuinazookey_postal.tsv"));
    if n == 0 {
        "データ未取得".into()
    } else {
        format!("同梱データを使用中（{}件の郵便番号）", n)
    }
}

fn set(s: Option<String>) {
    if let Ok(mut g) = STATE.lock() {
        *g = s;
    }
}

/// 取ってきて入れ替える (裏で動かす)。doneは終わった時に設定のウィンドウを描き直すため。
pub fn download(done: impl FnOnce() + Send + 'static) {
    set(Some("ダウンロード中...".into()));
    std::thread::spawn(move || {
        let r = fetch();
        set(match r {
            Ok(n) => {
                crate::shared::reload_postal();
                Some(format!("ダウンロードしたデータを使用中（{}件の郵便番号）", n))
            }
            Err(e) => Some(e),
        });
        done();
    });
}

fn fetch() -> Result<usize, String> {
    let dir = std::env::temp_dir().join(format!("tzk_postal_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|_| "保存先が見つかりませんでした".to_string())?;
    let zip = dir.join("utf_ken_all.zip");
    let hr = unsafe {
        windows::Win32::System::Com::Urlmon::URLDownloadToFileW(None, &windows::core::HSTRING::from(URL), &windows::core::HSTRING::from(zip.as_os_str()), 0, None)
    };
    if hr.is_err() {
        return Err("ダウンロードに失敗しました".into());
    }
    let head = std::fs::read(&zip).unwrap_or_default();
    if !head.starts_with(b"PK") {
        return Err("zipではない応答が返りました（サーバ側で弾かれた可能性）".into());
    }
    use std::os::windows::process::CommandExt;
    let ok = std::process::Command::new("tar")
        .arg("-xf")
        .arg(&zip)
        .arg("-C")
        .arg(&dir)
        .creation_flags(0x0800_0000)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    let csv = std::fs::read_dir(&dir)
        .ok()
        .and_then(|it| it.filter_map(|e| e.ok()).map(|e| e.path()).find(|p| p.extension().map(|x| x.eq_ignore_ascii_case("csv")).unwrap_or(false)));
    let Some(csv) = csv.filter(|_| ok) else { return Err("解凍に失敗しました".into()) };
    let bytes = std::fs::read(&csv).unwrap_or_default();
    let body = String::from_utf8_lossy(&bytes);
    let mut out = String::new();
    let mut n = 0;
    for line in body.lines() {
        let f: Vec<&str> = line.split(',').map(|s| s.trim_matches('"')).collect();
        if f.len() < 9 || f[2].len() != 7 {
            continue;
        }
        let town = if f[8] == "以下に掲載がない場合" { "" } else { f[8] };
        out.push_str(&format!("{}\t{}{}{}\n", f[2], f[6], f[7], town));
        n += 1;
    }
    let _ = std::fs::remove_dir_all(&dir);
    if n == 0 {
        return Err(format!("データを読み取れませんでした（CSV {} バイト）。ダウンロードをやり直してください", bytes.len()));
    }
    let _ = std::fs::create_dir_all(crate::shared::user_dir());
    std::fs::write(user_path(), out).map_err(|_| "保存先が見つかりませんでした".to_string())?;
    Ok(n)
}

