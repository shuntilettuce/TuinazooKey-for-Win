//! 0.1.0 から 0.1.1 へ移るための小さな更新の道具。
//!
//! 辞書とモデルは今ある物をそのまま使うので、落とすのは変わったファイルだけ。
//! 置き場所とCLSIDの切り替えはアプリの中の更新と同じ処理を通す。
//!
//!   tuinazookey-update.exe           確認して、聞いてから入れる
//!   --yes                            聞かずに入れる
#![windows_subsystem = "windows"]

use tzk_install::ui::{self, Choice};

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// いま入っている版 (この道具の版ではなく、登録されている版)。
fn running_version() -> String {
    tzk_install::installed_version().unwrap_or_else(|| VERSION.to_string())
}

fn log_panic(s: &str) {
    use std::io::Write;
    let p = std::env::temp_dir().join("tuinazookey-update.log");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
        let _ = writeln!(f, "{s}");
    }
}

fn main() {
    std::panic::set_hook(Box::new(|i| log_panic(&format!("PANIC {i}"))));
    let args: Vec<String> = std::env::args().skip(1).collect();
    let yes = args.iter().any(|a| a == "--yes");
    if let Err(e) = run(yes) {
        ui::error("更新できませんでした", &format!("{e}\n\nいまの版はそのまま使えます。"));
    }
}

fn run(yes: bool) -> Result<(), String> {
    let Some(current) = tzk_install::apply::running_bundle() else {
        return Err("TuinazooKeyの置き場所が見つかりませんでした。配布のzipからセットアップをやり直してください。".into());
    };
    let got_m = std::sync::Arc::new(std::sync::Mutex::new(None));
    let got = {
        let got_m = got_m.clone();
        ui::progress(
            "TuinazooKeyの更新",
            "最新版を確認しています",
            "インターネットに接続して、最新版があるか確かめています。",
            move |p| {
                p.text("更新の表を取得しています...");
                let body = tzk_install::net::get_text(&tzk_install::apply::manifest_url())?;
                let parsed = tzk_install::manifest::Manifest::parse(&body)?;
                p.text(&format!("最新版は v{} です", parsed.version));
                if let Ok(mut g) = got_m.lock() {
                    *g = Some(parsed);
                }
                Ok(())
            },
        )
    };
    let m = match got {
        Ok(()) => got_m.lock().ok().and_then(|mut g| g.take()).ok_or("更新の表を読めませんでした")?,
        Err(e) => return Err(e),
    };
    let running = running_version();
    if !tzk_install::newer(&m.version, &running) {
        ui::choose(
            "TuinazooKeyの更新",
            "最新版をお使いです",
            &format!("お使いの版は v{running} です。新しい版はありません。"),
            &[Choice { label: "閉じる", id: 0, default: true }],
        );
        return Ok(());
    }
    if !yes {
        let notes = if m.notes.is_empty() { "（内容の説明はありません）".to_string() } else { m.notes.iter().take(4).cloned().collect::<Vec<_>>().join("\n") };
        let picked = ui::choose(
            "TuinazooKeyの更新",
            &format!("最新版 (v{}) がリリースされています", m.version),
            &format!("内容:\n{notes}\n\nインストールしますか？\n（辞書とモデルはそのまま使うので、通信量は変わる部分だけです）"),
            &[Choice { label: "はい", id: 1, default: true }, Choice { label: "あとで", id: 0, default: false }],
        );
        if picked != 1 {
            return Ok(());
        }
    }
    let (m2, cur) = (m.clone(), current.clone());
    let r = ui::progress(
        "TuinazooKeyの更新",
        &format!("インストールしています... (v{})", m.version),
        "ダウンロードが終わるまで、このままお待ちください。「中止」で元の版のまま戻せます。",
        move |p| tzk_install::apply::apply(&m2, &cur, p),
    );
    match r {
        Ok(()) => {
            ui::choose(
                "インストール完了",
                &format!("v{} をインストールしました", m.version),
                "次に起動したアプリから新しい版になります。いま開いているアプリは、そのまま使い続けられます。",
                &[Choice { label: "閉じる", id: 0, default: true }],
            );
            Ok(())
        }
        Err(e) => Err(e),
    }
}



