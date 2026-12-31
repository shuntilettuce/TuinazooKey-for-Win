//! Mac版の入力メニューの項目とショートカットを、名前で1か所から動かす。
//!
//! 入力モードのメニュー・Ctrl+Shiftのショートカット・巻物のボタンが同じ名前で呼ぶ。
//! 選んでいる文を使う物 (再変換・シソーラス変換・英語変換・テキスト加工・文字数・付箋に送る など) は
//! service::maki_actionで文書の編集の中から動かす。

use crate::settings::{bool_of, set};

/// Mac版のショートカット (Ctrl+Shift+キー) と、その名前。打っていない時に効く。
pub const SHORTCUTS: &[(u16, &str)] = &[
    (b'R' as u16, "再変換"),
    (b'A' as u16, "シソーラス"),
    (b'E' as u16, "英語変換"),
    (b'J' as u16, "TEXT加工"),
    (b'5' as u16, "言い換え"),
    (b'U' as u16, "加工を戻す"),
    (b'L' as u16, "文字数"),
    (b'C' as u16, "絵文字"),
    (b'W' as u16, "手書き"),
    (b'X' as u16, "虎の巻"),
    (b'Q' as u16, "付箋"),
    (b'8' as u16, "音声入力"),
    (b'9' as u16, "付箋に送る"),
    (b'0' as u16, "付箋へ移動"),
    (b'T' as u16, "巻物"),
    (b'1' as u16, "巻物の位置"),
    (b'4' as u16, "巻物の効果音"),
    (b'2' as u16, "ポモドーロ"),
    (b'3' as u16, "ポモドーロ停止"),
    (b'S' as u16, "設定"),
    (0x0D, "続きを書く"), // Ctrl+Shift+Enter (Altを使わない控え)
    (0x74, "単語登録"), // F5
    (b'D' as u16, "単語登録"),
    (b'V' as u16, "ライブ変換"),
];

/// ショートカットの名前 (打っていない時)。効かない時はNone (アプリに渡す)。
pub fn shortcut(vk: u16) -> Option<&'static str> {
    let name = SHORTCUTS.iter().find(|(k, _)| *k == vk).map(|(_, n)| *n)?;
    match name {
        // Mac版と同じく、テキスト加工は設定で「選択テキスト加工を使う」をオンにした時だけ。
        // オフの時は同じCtrl+Shift+Jで道具の一覧を開く。
        "TEXT加工" if !bool_of("text_tools", false) => Some("道具の一覧"),
        "ポモドーロ停止" if !crate::pomodoro::is_visible() => None,
        n => Some(n),
    }
}

/// メニューに出す文字 (Mac版と同じく、いまの状態で言葉が変わる物がある)。
pub fn label(name: &str) -> String {
    match name {
        "学習" => if bool_of("stream_mode", false) { "学習オンにする" } else { "学習オフにする" }.into(),
        "ライブ変換" => if bool_of("live", true) { "ライブ変換をオフにする" } else { "ライブ変換をオンにする" }.into(),
        "巻物の効果音" => if bool_of("maki_sound", true) { "巻物の効果音をオフにする" } else { "巻物の効果音をオンにする" }.into(),
        "巻物の中央" => if bool_of("maki_center", false) { "巻物：中央固定をやめる" } else { "巻物：位置を中央に固定する" }.into(),
        "巻物を消さない" => if bool_of("maki_keep", false) { "巻物：自動で消えるように戻す" } else { "巻物：消さないようにする" }.into(),
        "ポモドーロ" => match crate::pomodoro::status() {
            None => "ポモドーロ：開始".into(),
            Some((_, _, _, true, _)) => "ポモドーロ：再開".into(),
            Some(_) => "ポモドーロ：一時停止".into(),
        },
        n => n.into(),
    }
}

fn flip(key: &str, def: bool) -> bool {
    let on = !bool_of(key, def);
    set(key, if on { "1" } else { "0" });
    on
}

/// 名前の項目を動かす。
pub fn run(name: &str) {
    crate::diag(&format!("command {name}"));
    match name {
        "道具の一覧" => {
            crate::service::open_tools_now();
        }
        "次の単語へ" => crate::service::word_move(true, false),
        "前の単語へ" => crate::service::word_move(false, false),
        "次の単語まで選択" => crate::service::word_move(true, true),
        "前の単語まで選択" => crate::service::word_move(false, true),
        "再変換" | "シソーラス" | "英語変換" | "加工を戻す" | "文字数" | "付箋に送る" | "付箋へ移動" | "意味" => {
            crate::service::maki_action(match name {
                "再変換" => "再変換",
                "シソーラス" => "シソーラス",
                "英語変換" => "英語変換",
                "加工を戻す" => "加工を戻す",
                "文字数" => "文字数",
                "付箋に送る" => "付箋",
                "付箋へ移動" => "付箋へ移動",
                _ => "意味",
            })
        }
        // パネルを開くだけで、文書の選択は要らない
        "TEXT加工" => crate::textproc::toggle(),
        "言い換え" | "文章の書き換え" if !bool_of("ai_paraphrase", true) => crate::maki::say("設定でAI言い換え提案をオンにしてね"),
        "言い換え" | "文章の書き換え" | "続きを書く" | "いい感じ変換" if !crate::ai::enabled() => crate::maki::say("設定でAIバックエンドをオンにしてね"),
        "言い換え" | "文章の書き換え" => crate::service::maki_action("言い換え"),
        "続きを書く" => crate::service::maki_action("続きを書く"),
        "いい感じ変換" => crate::maki::say(&format!("入力中に{}を押してください", crate::ai::shortcut())),
        "音声入力" => crate::service::voice::toggle(),
        "音声入力の履歴" => crate::service::voice::recall(),
        "絵文字" => crate::emojipick::toggle(crate::service::caret_anchor()),
        "手書き" => crate::canvas::toggle(),
        "虎の巻" => crate::toranomaki::toggle(),
        "付箋" => crate::notes::toggle(),
        "書き初め" => crate::service::open_kakizome(),
        crate::clipwin::NAME if crate::service::is_composing_now() => crate::maki::say("確定してから押してね"),
        crate::clipwin::NAME => crate::clipwin::toggle(),
        crate::clipwin::PASTE => crate::clipwin::send_paste(),
        "巻物" => crate::maki::toggle(),
        "巻物の位置" => crate::maki::reset_position(),
        "巻物の効果音" => {
            let on = flip("maki_sound", true);
            crate::maki::say(if on { "巻物の効果音をオンにしました" } else { "巻物の効果音をオフにしました" });
        }
        "巻物の中央" => {
            let on = flip("maki_center", false);
            crate::maki::say(if on { "巻物を画面中央に固定しました" } else { "巻物の中央固定をやめました" });
        }
        "巻物を消さない" => {
            let on = flip("maki_keep", false);
            crate::maki::say(if on { "巻物は消えなくなります" } else { "巻物は自動で消えるようになります" });
        }
        "学習" => {
            let off = flip("stream_mode", false);
            crate::maki::say(if off { "学習・予測をオフにしました（配信モード）" } else { "学習・予測をオンに戻しました" });
        }
        "ライブ変換" => {
            let on = flip("live", true);
            crate::maki::say(if on { "ライブ変換をオンにしました" } else { "ライブ変換をオフにしました" });
        }
        "ポモドーロ" => crate::pomodoro::toggle(),
        "ポモドーロ停止" => crate::pomodoro::hide(),
        "設定" => crate::settings::toggle(),
        "単語登録" => crate::dictui::toggle(),
        "入門パックの一覧" => {
            if let Err(e) = crate::prefs::open_pack_list() {
                crate::maki::say(e);
            }
        }
        // Mac版はazooKey-Desktopを開くが、Windows版はこのリポジトリを開く
        "GitHub" => {
            crate::ui::open_url("https://github.com/shuntilettuce/TuinazooKey-for-Win");
        }
        _ => {}
    }
}

