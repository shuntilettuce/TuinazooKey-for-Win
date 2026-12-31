//! 設定のウィンドウ。Mac版の設定画面 (macOS 13の仮想マシンで撮った画面) に合わせた形:
//! 上に「基本・カスタマイズ・詳細設定」のタブ (と、Mac版に無い「Windows設定」)、その下に見出しと灰色の枠、枠の中に1行ずつ設定を並べる。
//!
//! 行の右端の部品: スイッチ・選ぶ (押すと一覧のメニュー)・数の上げ下げ・ボタン。変えるとすぐ効く。
//! Mac版にあってWindows版で働かない項目 (Zenzai・AI言い換えなど) は出さない。Windows版だけの項目と変換エンジンの設定は「Windows設定」のタブに置いた (Mac版の項目を広げた行はその場に置いた)。
//! キー: Escで閉じる、↑↓ とホイールで送る、Ctrl+Tabでタブを移る。

use std::cell::RefCell;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_ALIASED;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Gdi::{ClientToScreen, InvalidateRect};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, ReleaseCapture, SetCapture, VK_CONTROL, VK_DOWN, VK_ESCAPE, VK_NEXT, VK_PRIOR, VK_SHIFT, VK_TAB, VK_UP};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::settings::{bool_of, get, int_of, set};
use crate::ui::{self, rect, rgba, Hits, Pen, Surface};

// ---- 寸法 (Mac版の画面、1pt = 1px)
const W: f32 = 600.0;
const H: f32 = 500.0;
/// 音量バーの幅と、つまみの半径
const VOL_W: f32 = 170.0;
const VOL_KNOB: f32 = 8.0;
/// 上のタブの帯の高さ (下に1の線)
const BAR: f32 = 66.0;
/// 枠の左右の余白、枠の中の字の余白
const MARGIN: f32 = 20.0;
const INNER: f32 = 10.0;
const ROW: f32 = 36.0;

// ---- 色
const BG: u32 = 0xf6f6f6;
const BAR_LINE: u32 = 0xdedede;
const SEG: u32 = 0xeeeeee;
const SEG_ON: u32 = 0xe5f1fe;
const BLUE: u32 = 0x007aff;
const BOX: u32 = 0xf2f2f2;
const BOX_LINE: u32 = 0xe5e5e5;
const SEP: u32 = 0xe7e7e7;
const INK: u32 = 0x262626;
const SUB: u32 = 0x808080;
const TAB_OFF: u32 = 0x6e6e6e;
const SW_OFF: u32 = 0xd9d9d9;
const SW_ON: u32 = 0x1284ff;

// ------------------------------------------------------------------ 設定の表

#[derive(Clone, Copy)]
enum Ctl {
    Toggle { key: &'static str, def: bool },
    /// 選ぶ: (表示, 値)。押すと一覧のメニュー
    Popup { key: &'static str, def: &'static str, opts: &'static [(&'static str, &'static str)] },
    /// 打鍵方式プリセット (選んでから「適用」)
    Preset,
    /// 選んでいるプリセットの名前・説明・「適用」
    PresetInfo,
    /// 入力方式 (ローマ字テーブル・かな入力)
    Table,
    Stepper { key: &'static str, def: i64, min: i64, max: i64, step: i64, unit: &'static str, scale: i64 },
    /// 音量バー (0〜100、真ん中が元の音量)。離すと、その音量で鳴らす
    Volume { key: &'static str, cue: crate::sound::Cue },
    /// 右端のボタン
    Button { label: &'static str, id: u32 },
    /// 左に並ぶボタン (名前の字は出さない)
    Buttons { labels: &'static [(&'static str, u32)] },
    /// 灰色の小さな字 (説明・小見出し)
    Note,
    Sub,
    /// 押すと開く見出し。中の行はRow::withinで付ける。右に、中でオンにしている数を出す
    Fold { id: &'static str },
    /// 右に灰色の値
    Info { id: u32 },
    /// ユーザ辞書: 語の数と「編集」
    Dict,
    /// 押したキーをショートカットとして割り当てる。Deleteで初めの値に戻す
    Hotkey { key: &'static str, def: &'static str },
    /// システムのユーザ辞書: 読み込んだファイルの名前と「読み込む」「リセット」
    SysDict,
    /// 住所データ: 「住所データをダウンロード／更新」と、いま使っているデータ
    Postal,
    /// 字を打つ欄 (右寄せ)。secretなら伏せ字
    Field { key: &'static str, hint: &'static str, def: &'static str, secret: bool },
    /// 「接続テスト」と結果
    AiTest,
}

#[derive(Clone, Copy)]
struct Row {
    label: &'static str,
    ctl: Ctl,
    /// 一段下げる (上の項目に付く項目)
    indent: bool,
    /// この設定がオフの時は薄くして押せなくする
    dep: Option<&'static str>,
    /// この設定がこの値の時だけ出す
    when: Option<(&'static str, &'static str)>,
}

impl Row {
    /// この設定がオンの時だけ出す。
    const fn only(self, key: &'static str) -> Row {
        Row { when: Some((key, "1")), ..self }
    }
    /// 畳んだ見出し (Ctl::Fold) の中に入れる。
    const fn within(self, id: &'static str) -> Row {
        Row { when: Some(("__fold", id)), indent: true, ..self }
    }
}

const fn t(label: &'static str, key: &'static str, def: bool) -> Row {
    Row { label, ctl: Ctl::Toggle { key, def }, indent: false, dep: None, when: None }
}
const fn ti(label: &'static str, key: &'static str, def: bool, dep: &'static str) -> Row {
    Row { label, ctl: Ctl::Toggle { key, def }, indent: true, dep: Some(dep), when: None }
}
const fn td(label: &'static str, key: &'static str, def: bool, dep: &'static str) -> Row {
    Row { label, ctl: Ctl::Toggle { key, def }, indent: false, dep: Some(dep), when: None }
}
const fn r(label: &'static str, ctl: Ctl) -> Row {
    Row { label, ctl, indent: false, dep: None, when: None }
}
/// いい感じ変換で外部APIを選んだ時だけ出す行
const fn api(label: &'static str, ctl: Ctl) -> Row {
    Row { label, ctl, indent: false, dep: None, when: Some(("ai_backend", "!off")) }
}
const fn note(label: &'static str) -> Row {
    Row { label, ctl: Ctl::Note, indent: false, dep: None, when: None }
}
const fn pack_note(label: &'static str, state: &'static str) -> Row {
    Row { label, ctl: Ctl::Note, indent: false, dep: None, when: Some(("__pack_state", state)) }
}

struct Section {
    /// 見出しの印 (Segoe Fluent Iconsの字)
    icon: char,
    name: &'static str,
    rows: &'static [Row],
}

struct Tab {
    icon: char,
    name: &'static str,
    sections: &'static [Section],
}

const A_OPEN_DIR: u32 = 1;
const A_CLEAR_LEARN: u32 = 2;
const A_DICT: u32 = 3;
const A_BACKUP: u32 = 4;
const A_RESTORE: u32 = 5;
const A_KAOMOJI: u32 = 6;
const A_TUINAZIK: u32 = 7;
const I_VERSION: u32 = 1;
const I_ENGINE: u32 = 2;
const I_UPDATE: u32 = 3;
const A_TEXTDEF: u32 = 8;
const A_MAKI_POS: u32 = 9;
const A_SYSDICT_LOAD: u32 = 10;
const A_SYSDICT_RESET: u32 = 11;
const A_POSTAL: u32 = 12;
const A_CUSTOM_TABLE: u32 = 13;
const A_UPDATE: u32 = 14;
const A_PACK_LIST: u32 = 15;
const A_MIC: u32 = 16;
const A_CLIP_CLEAR: u32 = 17;
const A_CLIP_RULES: u32 = 18;

// 言葉と並びはMac版の設定画面のまま (macOS 13の仮想マシンで撮った画面から写した)。
// Mac版の「Zenzai」の所は、Windows版の変換エンジンshuntelligenceの設定に置き換えた。
const TABS: &[Tab] = &[
    Tab {
        icon: '\u{E734}',
        name: "基本",
        sections: &[
            Section {
                icon: '\u{E945}',
                name: "いい感じ変換",
                rows: &[
                    r("いい感じ変換", Ctl::Popup { key: "ai_backend", def: "off", opts: &[("オフ", "off"), ("OpenAI API", "openai"), ("OpenCode Go", "opencode_go"), ("ローカルLLM", "local"), ("OpenAI互換 (その他)", "compatible")] }),
                    r("ショートカット", Ctl::Hotkey { key: "ai_shortcut", def: crate::ai::DEFAULT_SHORTCUT }),
                    note("ショートカットは、クリックして新しいキーを押すと変わります。DeleteでCtrl+Sに戻り、Escで取り消します。"),
                    api("APIキー", Ctl::Field { key: "ai_key", hint: "例:sk-xxxxxxxxxxx", def: "", secret: true }),
                    api("モデル名", Ctl::Field { key: "ai_model", hint: "例: gpt-4o-mini", def: "", secret: false }),
                    api("推論の強さ", Ctl::Popup { key: "ai_effort", def: "", opts: crate::ai::EFFORTS }),
                    api("エンドポイント", Ctl::Field { key: "ai_endpoint", hint: "例:https://openrouter.ai/api/v1/chat/completions", def: crate::ai::DEFAULT_ENDPOINT, secret: false }),
                    Row {
                        label: "ローカルLLMはOllama（既定:http://localhost:11434/v1/chat/completions）、LM Studio（http://localhost:1234/v1/chat/completions）、llama-server（http://localhost:8080/v1/chat/completions）につなぎます。APIキーは空欄のまま使えます。モデル名はOllamaで必要、llama-serverでは空欄でも使えます。",
                        ctl: Ctl::Note,
                        indent: false,
                        dep: None,
                        when: Some(("ai_backend", "local")),
                    },
                    api("", Ctl::AiTest),
                ],
            },
            Section {
                icon: '\u{E82D}',
                name: "ユーザ辞書",
                rows: &[r("TuinazooKeyユーザ辞書", Ctl::Dict), r("システムのユーザ辞書", Ctl::SysDict)],
            },
            Section { icon: '\u{E8CB}', name: "設定の転送", rows: &[r("", Ctl::Buttons { labels: &[("書き出す", A_BACKUP), ("読み込む", A_RESTORE)] })] },
            Section {
                icon: '\u{E765}',
                name: "打鍵方式",
                rows: &[
                    r("打鍵方式プリセット", Ctl::Preset),
                    r("", Ctl::PresetInfo),
                    note("ライブ変換・ローマ字テーブル・学習・句読点変換・もしかして候補・絵文字／顔文字候補・文節キー操作・意味パネルへの→キー移動の組み合わせを、まとめて切り替えます。キー操作の割り当て自体は変わりません（例外はATOK風の文節キー操作で、ATOK式に切り替わります）。多くのプリセットでは各方式の専用ローマ字テーブルに切り替わります。TUINAZIKに戻すときは、入力スタイルの設定でカスタムテーブルを選び直してください。プリセットを適用すると「意味パネルへ→キーで移動する」はTuinazooKey標準でのみ有効になり、それ以外では→キーが文節操作に専念します（設定で手動変更もできます）"),
                    t("文節操作をATOK式にする（矢印キー＝文節の伸縮、Shift＋矢印キー＝文節の移動）", "atok_keys", false),
                ],
            },
            Section {
                icon: '\u{E8BD}',
                name: "変換設定",
                rows: &[
                    t("ライブ変換を有効化", "live", true),
                    t("予測変換を有効化", "prediction", true),
                    r("変換プロフィール", Ctl::Field { key: "profile", hint: "例：田中太郎/高校生", def: "", secret: false }),
                    note("shuntelligenceはあなたのプロフィールを文脈として考慮した変換ができます。名前や仕事、趣味などを入力すると、それに合わせた変換が出やすくなります。（実験的な機能のため、精度が不十分な場合があります）"),
                ],
            },
        ],
    },
    Tab {
        icon: '\u{E9E9}',
        name: "カスタマイズ",
        sections: &[
            Section {
                icon: '\u{E8D2}',
                name: "入力オプション",
                rows: &[
                    t("円記号の代わりにバックスラッシュを入力", "yen_backslash", false),
                    t("スペースは常に半角を入力", "half_space", false),
                    t("Altキーで直接全角英数を入力", "alt_fullwidth", false),
                    r("句読点の種類", Ctl::Popup { key: "punct", def: "0", opts: &[("、と。", "0"), ("，と．", "1"), ("，と。", "2"), ("、と．", "3")] }),
                    t("句読点で文を区切る（句読点変換）", "punct_commit", false),
                    td("「、」でも区切る", "punct_commit_comma", true, "punct_commit"),
                    td("「！」「？」でも区切る", "punct_commit_marks", true, "punct_commit"),
                    td("「‥」「…」でも区切る", "punct_commit_leaders", false, "punct_commit"),
                    t("かなの直後の「\"」で濁点→半濁点→外すを切り替える（濁点循環。JIS配列はShift+2、US配列はShift+'）", "voicing", true),
                    td("濁点循環で、通常入力で出る文字も表示する（オフにすると、かの次はか゚になり、がを飛ばす）", "voicing_all", true, "voicing"),
                    t("縦書きのとき、候補ウィンドウを本文の右側に出す", "vertical_cands_right", true),
                    t("ライブ変換で、続きを打っても変換結果がかなに戻らないようにする", "live_stable", true),
                    t("候補の選択色をTuinazooKeyの朱色にする", "cand_accent", true),
                    t("かなキー2回押しで再変換する（オフのときは「いい感じ変換」）", "kana_double", false),
                    r("再変換で文中に削除だけした後、確定とみなすまでの待ち時間", Ctl::Stepper { key: "reconvert_wait_ms", def: 1000, min: 0, max: 5000, step: 100, unit: "秒", scale: 1000 }),
                    note("再変換した文では、候補を選んだ後の普通のキー入力で全文を確定して次の文へ進みます。矢印キーなどで移動・削除した直後は文中へ挿入できます。文中で削除だけした場合は、この待ち時間内に打てば挿入、過ぎてから打てば確定になります（既定1.0秒）。"),
                    t("選択テキスト加工を使う（Ctrl+Shift+J／巻物の「加工」）", "text_tools", false),
                    t("AI言い換え提案を使う（Ctrl+Shift+5）", "ai_paraphrase", true),
                    r("", Ctl::Buttons { labels: &[("テキスト加工の定義を編集（連番・行頭記号・囲み）", A_TEXTDEF)] }),
                    t("打ち間違いの補正候補に「もしかして」の印を付ける", "typo", true),
                    t("巻物の空き時間にチップスを表示する（使い方・雑学）", "chips", true),
                    t("チップスをついなちゃん表示にする（「ついなちゃんの教え」＋関西弁）", "tsuina_tips", true),
                    t("郵便番号から住所を検索する（7桁の数字で住所候補を出す）", "show_postal", false),
                    t("学習・予測オフモード（配信モード：学習せず、予測と学習候補を出さない）", "stream_mode", false),
                    r("", Ctl::Postal),
                    note("住所データはアプリに同梱済みです。このボタンは最新データへの更新用です。"),
                ],
            },
            Section {
                icon: '\u{E8FD}',
                name: "候補に出すもの",
                rows: &[
                    Row { label: "言葉", ctl: Ctl::Sub, indent: false, dep: None, when: None },
                    t("異体字・旧字体の候補を表示する（國・學・神など）", "show_variants", true),
                    t("新字体を優先する（特別に選ばない限り新字体を先に出す。繰り返し選んだ語は例外）", "new_kanji", true),
                    t("ジャンル辞書の候補を表示する（文学・合成音声・方相氏・妖怪・文化人類学・ついなちゃん）", "show_genre", true),
                    note("文学辞書は、青空文庫「公開中 作家別作品一覧：全て 拡張版」書誌CSV（CC BY 4.0）から本家TuinazooKeyが作成したものです。合成音声辞書は本家TuinazooKeyの合成音声辞書プロジェクトの単語データ（CC BY 4.0、©【鬼っ子ハンターついなちゃん】プロジェクト、Special thanks：Apple-cat 様）で、キャラクター名・製品名などは各権利者の商標です。方相氏・妖怪・文化人類学・ついなちゃんの辞書は本家の作者の許可を得て使用しています。妖怪辞書の出典の一つは、国際日本文化研究センター「怪異・妖怪伝承データベース」です。民俗学の辞書は、本家の作者が國學院大學に確認を取るまで同梱していません。"),
                    t("シソーラス候補を表示する（日本語WordNet）", "show_synonyms", false),
                    t("英語変換候補を表示する（WordNet＋JMdict）", "show_english", false),
                    Row { label: "記号・数字", ctl: Ctl::Sub, indent: false, dep: None, when: None },
                    t("英字・ギリシャ文字の候補を表示する（「おー」でο／Οなど）", "show_letters", true),
                    t("数字の表記バリエーション候補を表示する（漢数字・大字・ローマ数字・全角数字）", "show_numbers", true),
                    t("計算・単位換算の候補を表示する（式だけを打ったとき、結果を候補に出す）", "show_calc", true),
                    Row { label: "絵文字・顔文字", ctl: Ctl::Sub, indent: false, dep: None, when: None },
                    t("絵文字候補を表示する（Unicode絵文字）", "show_emoji", true),
                    ti("変換の先頭に絵文字が来たら、最初の候補の後ろへ下げる", "demote_emoji", true, "show_emoji"),
                    t("顔文字の候補を表示する（「かおもじ」などの読みで候補に出す）", "show_kaomoji", true),
                    r("", Ctl::Buttons { labels: &[("自分の顔文字を編集する（顔文字.txtを開く）", A_KAOMOJI)] }),
                    note("「顔文字.txt」に、1行につき「読み（ひらがな）」と「顔文字」をタブ区切りで書くと、同梱分に足して候補と絵文字ピッカーに出ます。反映にはTuinazooKeyの再起動が要ります。"),
                ],
            },
            Section {
                icon: '\u{E890}',
                name: "候補の見せ方",
                rows: &[
                    t("変換中、ジャンル辞書の候補を辞書名の見出しつきにまとめ、絵文字・顔文字・罫線・日付をフォルダにまとめる", "group_cands", false),
                    t("候補の意味を辞書で表示する（TuinazooKeyの辞書と連携）", "show_meaning", true),
                    note("変換中に候補を選んで少し止まると、候補ウィンドウの横に意味を表示します。引く辞書は同梱の辞書で、端末の外へは送りません。"),
                    t("意味パネル表示中、→キーでもパネルへ移動する（オフにすると→は文節操作のまま）", "dict_arrow", true),
                    note("オフにすると、パネルへの移動はCtrl+Fだけになります。→キーを文節の移動や伸縮に使いたいときにどうぞ。"),
                    t("意味パネル表示中、Ctrl+Fでもパネルへ移動する（オフにするとCtrl+Fは文節移動のまま）", "dict_ctrlf", true),
                ],
            },
            Section {
                icon: '\u{E73E}',
                name: "校正",
                rows: &[
                    t("校正チェック（確定時に、誤りらしい箇所を巻物で知らせる）", "proofread", true),
                    ti("校正：文体の混在（です・ます／だ・である）も知らせる", "proofread_style", true, "proofread"),
                    ti("校正：近い文中で同じ表現が重なっていないかも知らせる", "proofread_repeat", true, "proofread"),
                    ti("「！」「？」の後のスペース2回押しで確定＋全角スペース", "space2", false, "punct_commit"),
                ],
            },
            Section {
                icon: '\u{E8A5}',
                name: "巻物モニター",
                rows: &[
                    t("巻物モニターを表示する（実験的）", "maki_monitor", true),
                    t("巻物モニター：効果音を鳴らす（広げる音・消える音・ボタンの音・パネルを閉じる音）", "maki_sound", true),
                    r("巻物の音の音量", Ctl::Volume { key: "maki_volume", cue: crate::sound::Cue::Unroll }),
                    note("バーの真ん中が元の音量です。左端で無音、右へ行くほど大きくなります。バーを離すと試しに音が鳴ります。"),
                    t("巻物モニター：パスワード入力中は隠す", "maki_secure", false),
                    t("巻物を画面の中央に表示する（カーソルの位置によらない）", "maki_center", false),
                    t("巻物モニター：巻物を消さない（自分で消すまで表示し続ける）", "maki_keep", false),
                    t("Ctrlキーの二度押しで巻物の表示を切り替える", "ctrl_double_maki", true),
                    t("入力メニューに「🌅 書き初めをする 🎍」を表示する", "kakizome_menu", true),
                    t("Ctrlキーを長押ししている間だけ音声入力する（離すと未確定文になります）", "voice_ptt", true),
                    r("", Ctl::Buttons { labels: &[("音声入力の許可を確認する", A_MIC)] }),
                    t("音声入力で「えーと」「あのー」等のフィラーを落とす", "voice_fillers", true),
                    note("音声入力は、入力メニューとCtrl+Shift+8、Caps Lockキーの二度押しでも始められます。声はこのPCの中だけで聞き取り、外へは送りません。単語登録した語は、音声入力でも優先して認識します（新しい登録ほど優先。最大60語まで）。"),
                    t("巻物モニター：読みを表示する", "maki_reading", true),
                    t("巻物モニター：変換した漢字を表示する", "maki_kanji", true),
                    t("巻物モニター：開いた時にアルファベットを表示する", "maki_alpha", true),
                    t("巻物モニター：開いた時に打鍵数を表示する", "maki_strokes", true),
                    t("巻物モニター：閉じた時に打鍵数を表示する", "maki_strokes_rolled", false),
                    t("巻物モニター：「開く」ボタンを表示する", "maki_open_button", true),
                    t("巻物の空き時間にチップスを表示する（使い方・雑学）", "chips", true),
                    t("チップスをついなちゃん表示にする（「ついなちゃんの教え」＋関西弁）", "tsuina_tips", true),
                    r("", Ctl::Buttons { labels: &[("巻物モニターの位置をデフォルトに戻す", A_MAKI_POS)] }),
                ],
            },
            Section {
                icon: '\u{E7BE}',
                name: "学習",
                rows: &[
                    r("履歴学習", Ctl::Popup { key: "learning", def: "1", opts: &[("学習する", "1"), ("学習を停止", "0"), ("学習を無視", "2")] }),
                    r("履歴学習データ", Ctl::Button { label: "リセット", id: A_CLEAR_LEARN }),
                ],
            },
            Section {
                icon: '\u{E765}',
                name: "入力方式",
                rows: &[
                    r("入力方式", Ctl::Table),
                    Row { label: "カスタム入力テーブル", ctl: Ctl::Button { label: "編集", id: A_CUSTOM_TABLE }, indent: false, dep: None, when: Some(("input_table", "custom")) },
                    note("TuinazooKey専用の打鍵方式TUINAZIK（ついな式AZIK）が内蔵されています。標準ローマ字のまま打てる部分も多く、覚えると速く打てます。"),
                    r("", Ctl::Buttons { labels: &[("TUINAZIKに切り替える", A_TUINAZIK)] }),
                    t("TUINAZIK入門パック", "tuinazik_pack", true),
                    pack_note("特殊拡張357件を今の打鍵方式に追加", "normal"),
                    pack_note("今の打鍵方式のまま、TUINAZIKの特殊拡張だけ追加で使えます。例：ktでこと、jbでじぶん、@nでなるほど、h;で本当。今の表に同じ綴りがある物だけ自動で外します。", "normal"),
                    pack_note("TUINAZIKには特殊拡張が元々全部入っているので、入門パックの追加はありません。", "tuinazik"),
                    pack_note("この打鍵方式では入門パックは効きません", "off"),
                    pack_note("ACTはDvorak前提で競合が多く、かな入力ではローマ字短縮の意味が無いため", "off"),
                    r("", Ctl::Buttons { labels: &[("TUINAZIK入門パック 変換リスト一覧を見る", A_PACK_LIST)] }),
                ],
            },
            Section {
                icon: '\u{E92E}',
                name: "キーボード配列",
                rows: &[r("キーボード配列", Ctl::Popup { key: "dvorak", def: "0", opts: &[("QWERTY", "0"), ("Australian", "2"), ("British", "3"), ("Colemak", "4"), ("Dvorak", "5"), ("Dvorak - QWERTY", "1")] }), note("Windowsの配列はQWERTYのまま、ここで選んだ配列の字で入力します。Dvorak - QWERTYは、Ctrlと一緒に押した時だけQWERTYの字になります。")],
            },
        ],
    },
    Tab {
        icon: '\u{E713}',
        name: "詳細設定",
        sections: &[
            Section {
                icon: '\u{E916}',
                name: "ポモドーロタイマー",
                rows: &[
                    r("集中の長さ", Ctl::Stepper { key: "pomo_focus", def: 1500, min: 60, max: 7200, step: 60, unit: "分", scale: 60 }),
                    r("休憩の長さ", Ctl::Stepper { key: "pomo_break", def: 300, min: 60, max: 3600, step: 60, unit: "分", scale: 60 }),
                    r("長休憩の長さ", Ctl::Stepper { key: "pomo_long", def: 900, min: 60, max: 3600, step: 60, unit: "分", scale: 60 }),
                    r("長休憩までのセット数", Ctl::Stepper { key: "pomo_sets", def: 4, min: 1, max: 12, step: 1, unit: "セット", scale: 1 }),
                    t("休憩と集中を自動でつなげる（自動継続）", "pomo_auto", false),
                    t("区切りの合図（声・チャイム）を鳴らす", "pomo_sound", true),
                    r("ポモドーロの音の音量", Ctl::Volume { key: "pomo_volume", cue: crate::sound::Cue::PomoChange }),
                    note("バーの真ん中が元の音量です。左端で無音、右へ行くほど大きくなります。バーを離すと試しに合図音が鳴ります。"),
                    t("区切りを全画面の告知でも知らせる", "pomo_fullscreen", true),
                    t("開始・区切りの知らせをWindowsの通知にも表示する", "pomo_notify", false),
                    t("巻物モニターにポモドーロを表示する（オフの間は、タイマーが動いている時だけ表示）", "pomo_show", true),
                    note("合図はこのプログラムが作るチャイムです。Mac版の声ファイルには対応していません。開始はCtrl+Shift+2、巻物のトマトのボタン、入力メニューから。"),
                ],
            },
            Section {
                icon: '\u{E90F}',
                name: "開発者向け設定",
                rows: &[
                    t("デバッグウィンドウを有効化", "debug_window", false),
                    note("オンにすると、候補を選んでいる時にdを押すと、打ったキー・かかった時間・読みなどの直近の記録が候補ウィンドウに出ます。Shift+Dで候補に戻ります。"),
                    r("アプリデータ", Ctl::Button { label: "エクスプローラーで開く", id: A_OPEN_DIR }),
                ],
            },
            Section {
                icon: '\u{E946}',
                name: "アプリ情報",
                rows: &[
                    r("shuntelligence Version", Ctl::Info { id: I_ENGINE }),
                    r("TuinazooKey Version", Ctl::Info { id: I_VERSION }),
                    r("最終確認", Ctl::Info { id: I_UPDATE }),
                    r("", Ctl::Buttons { labels: &[("更新を確認", A_UPDATE)] }),
                    t("新しい版が出たら、Windowsの通知で知らせる", "update_notice", true),
                    note("1日1回、GitHubで新しい版を確かめます。通知を押すと設定が開き、変更点を見てから更新できます。全画面のゲームなどの間は出しません。"),
                ],
            },
        ],
    },
    // 本家 (Mac版) に無い設定: 変換エンジンshuntelligenceの設定と、Windows版だけの機能
    Tab {
        icon: '\u{E7F4}',
        name: "Windows設定",
        sections: &[
            Section {
                icon: '\u{E950}',
                name: "変換エンジン（shuntelligence）",
                rows: &[
                    r("変換モデル", Ctl::Popup { key: "model", def: "zenz", opts: MODEL_OPTS }),
                    note("zenz：shuntelligence Open v2 (S9) が出した候補から、zenz-v3.2-smallが選び直します。Mac版と同じ変換の癖になります。shuntelligence：zenzを使わずに変換します。軽いモデルにすると、入力中のもたつきが改善されることがあります。"),
                    Row { label: "zenzの推論回数", ctl: Ctl::Popup { key: "zenz_limit", def: "5", opts: &[("1", "1"), ("2", "2"), ("3", "3"), ("5", "5"), ("10", "10")] }, indent: false, dep: None, when: Some(("__zenz", "1")) },
                    r("誤字訂正", Ctl::Popup { key: "typo_fix", def: "1", opts: &[("オフ", "0"), ("候補", "1"), ("置換", "2")] }),
                    note("候補：打ち間違いを直した語を「もしかして」の候補に出します。置換：ライブ変換と変換の結果を直した形にします。"),
                    t("英字の打ち分け", "latin", false),
                    note("ローマ字のまま打った英単語を変換に混ぜます。iphoneと打つとiPhoneを候補に出し、大文字を混ぜて打つとその形のまま出します。"),
                    t("ユーザ辞書の単語は、読みが一致する部分から変換して表示する（文の途中でも）", "user_dict_partial", true),
                ],
            },
            Section {
                icon: '\u{E765}',
                name: "日本語入力の入切",
                rows: &[
                    t("ソフトごとに日本語入力の入切を覚える（ゲームなど）", "app_open_memory", true),
                    t("初めて使うソフトでは日本語入力を入れる", "app_default_open", true),
                ],
            },
            Section {
                icon: '\u{E92E}',
                name: "キー操作",
                rows: &[
                    t("打っている間のCtrl+U・I・O・P・TをMS-IMEの割り当てにする（ひらがな・カタカナ・半角カナ・全角英数・半角英数）", "ctrl_msime", false),
                    note("オフの時は本家と同じ割り当てです。Ctrl+Pは前の候補、Ctrl+IとCtrl+Oは文節の区切りを縮める・伸ばすキーで、Ctrl+UとCtrl+Tは何もしません。"),
                    t("何も入力していない時のCtrl+KとCtrl+Yを、行末までの切り取りと貼り付けにする", "emacs_kill", false),
                    note("本家にあるEmacs式のキーです。Ctrl+Shift+Kは行頭までの切り取りです。続けて押した分はまとめて貼り付けられます。切り取った文はTuinazooKeyの中に覚え、クリップボードは変わりません。オンの間は、アプリのCtrl+K（リンクの挿入など）は使えません。Ctrl+Y（やり直し）は、切り取った文がある間は使えません。"),
                ],
            },
            Section {
                icon: '\u{E77F}',
                name: "クリップボードの履歴",
                rows: &[
                    t("コピーした文・画像・ファイルの履歴を残す", "clip_history", false),
                    r("履歴を開くキー", Ctl::Hotkey { key: "clip_key", def: crate::clips::KEY_DEFAULT }),
                    note("50件・30日まで残し、選ぶと打っていた所に貼り付けます。固定した物は数に入れず、ずっと残します。履歴はこのPCの中だけに残し、外へは送りません。パスワード管理ソフトなどが履歴に残さない印を付けた物は残しません。入力メニューの「クリップボードの履歴」からも開けます。"),
                    r("残っている履歴（固定した物も）", Ctl::Button { label: "すべて消す", id: A_CLIP_CLEAR }),
                ],
            },
            Section {
                icon: '\u{E71B}',
                name: "URLの書き換え",
                rows: &[
                    t("コピーしたURLを書き換える", "clip_rewrite", false),
                    note("コピーした時に、下で選んだ規則でURLを書き換えます。書き換えはこのPCの中で行い、URLのサイトにはつなぎません。"),
                    t("書き換えたら知らせる", "clip_rewrite_notice", true).only("clip_rewrite"),
                    r("余分な印を消す", Ctl::Fold { id: "marks" }).only("clip_rewrite"),
                    t("どのサイトでも、広告や解析の印を消す（utm_…・fbclidなど）", "url_common", true).within("marks"),
                    t("YouTubeの共有の印を消す", "url_youtube", true).within("marks"),
                    t("Xの共有の印を消す", "url_x", true).within("marks"),
                    t("Instagram・Threadsの共有の印を消す", "url_instagram", true).within("marks"),
                    t("Spotifyの共有の印を消す", "url_spotify", true).within("marks"),
                    t("TikTokの共有の印を消す", "url_tiktok", true).within("marks"),
                    t("Amazonの商品のURLを短くする", "url_amazon", true).within("marks"),
                    t("AliExpressの商品のURLを短くする", "url_aliexpress", true).within("marks"),
                    t("Googleの検索結果やFacebookの転送用のURLを、元のURLに戻す", "url_unwrap", true).within("marks"),
                    t("フリマや通販アプリの共有の文から、URLだけを残す", "url_share", true).within("marks"),
                    t("YouTubeの再生リストから開いた動画を、その動画だけのURLにする", "url_playlist", true).within("marks"),
                    r("Discordなどで画像や動画が出るサイトに替える", Ctl::Fold { id: "sites" }).only("clip_rewrite"),
                    r("X", Ctl::Popup { key: "url_x_to", def: "off", opts: &[("替えない", "off"), ("vxtwitter.com", "x_vx"), ("fxtwitter.com", "x_fx")] }).within("sites"),
                    t("Blueskyをfxbsky.appに替える", "url_bluesky", false).within("sites"),
                    t("Instagramをddinstagram.comに替える", "url_insta_dd", false).within("sites"),
                    t("TikTokをtnktok.comに替える", "url_tiktok_tnk", false).within("sites"),
                    t("Redditをredditez.comに替える", "url_reddit_ez", false).within("sites"),
                    note("替える先は、TuinazooKeyとは関係の無い人が運営するサイトです。止まっていることがあります。").within("sites"),
                    r("そのほか", Ctl::Fold { id: "more" }).only("clip_rewrite"),
                    t("YouTubeのURLをyoutu.beの短い形にする", "url_short", false).within("more"),
                    t("スマートフォン版のURLをPC版にする", "url_mobile", false).within("more"),
                    t("%E3…となった日本語のURLを、読める字に戻す", "url_decode", false).within("more"),
                    t("コピーした文の、前と後ろの空白と改行を消す", "url_trim", false).within("more"),
                    t("PDFからコピーした文の、行の途中の改行をつなぐ", "url_pdf", false).within("more"),
                    r("", Ctl::Buttons { labels: &[("自分の規則を編集する（URLの書き換え.txtを開く）", A_CLIP_RULES)] }).only("clip_rewrite"),
                ],
            },
        ],
    },
];

const MODEL_OPTS: &[(&str, &str)] = &[("zenz (zenz-v3.2-small)", "zenz"), ("shuntelligence 標準 (S9)", "standard"), ("shuntelligence 軽い (XS6)", "light")];

fn info(id: u32) -> String {
    match id {
        I_VERSION => format!("v{}", env!("CARGO_PKG_VERSION")),
        I_ENGINE => format!("Open v2 {}", crate::shared::model_name()),
        I_UPDATE => crate::update::status_text(),
        _ => String::new(),
    }
}

/// 試験の番号: タブをまたいで通しで数えた見出しの番号。
fn flat(section: usize) -> Option<(usize, usize)> {
    let mut n = section;
    for (ti, tab) in TABS.iter().enumerate() {
        if n < tab.sections.len() {
            return Some((ti, n));
        }
        n -= tab.sections.len();
    }
    None
}

// ------------------------------------------------------------------ ウィンドウの状態

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Tab(usize),
    /// 見出し, 行, 部品の中の番号 (ボタンの番号・上げ下げの -1/+1)
    Ctl(usize, usize, i32),
}

struct Fonts {
    label: IDWriteTextFormat,
    head: IDWriteTextFormat,
    small: IDWriteTextFormat,
    tab: IDWriteTextFormat,
    tab_on: IDWriteTextFormat,
    btn: IDWriteTextFormat,
    icon: IDWriteTextFormat,
    icon_s: IDWriteTextFormat,
    mono: IDWriteTextFormat,
}

fn fmt(dw: &IDWriteFactory, family: PCWSTR, size: f32, weight: DWRITE_FONT_WEIGHT, wrap: bool) -> Option<IDWriteTextFormat> {
    unsafe {
        let f = dw.CreateTextFormat(family, None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("ja-jp")).ok()?;
        let _ = f.SetWordWrapping(if wrap { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP });
        Some(f)
    }
}

impl Fonts {
    fn new(dw: &IDWriteFactory) -> Option<Fonts> {
        let yu = w!("Yu Gothic UI");
        let icons = if crate::ui::has_font("Segoe Fluent Icons") { w!("Segoe Fluent Icons") } else { w!("Segoe MDL2 Assets") };
        Some(Fonts {
            label: fmt(dw, yu, 13.0, DWRITE_FONT_WEIGHT_NORMAL, true)?,
            head: fmt(dw, yu, 13.0, DWRITE_FONT_WEIGHT_BOLD, false)?,
            small: fmt(dw, yu, 10.0, DWRITE_FONT_WEIGHT_NORMAL, true)?,
            tab: fmt(dw, yu, 10.5, DWRITE_FONT_WEIGHT_NORMAL, false)?,
            tab_on: fmt(dw, yu, 10.5, DWRITE_FONT_WEIGHT_BOLD, false)?,
            btn: fmt(dw, yu, 12.5, DWRITE_FONT_WEIGHT_NORMAL, false)?,
            icon: fmt(dw, icons, 14.0, DWRITE_FONT_WEIGHT_NORMAL, false)?,
            icon_s: fmt(dw, icons, 11.0, DWRITE_FONT_WEIGHT_NORMAL, false)?,
            mono: fmt(dw, w!("Consolas"), 12.5, DWRITE_FONT_WEIGHT_BOLD, false)?,
        })
    }
}

struct Prefs {
    hwnd: HWND,
    /// 描く間だけ取り出すのでOption
    surf: Option<Surface>,
    fonts: Option<Fonts>,
    tab: usize,
    scroll: f32,
    hover: Option<Hit>,
    /// 動かしている音量バー (見出し, 行, 値)
    drag: Option<(usize, usize, i32)>,
    hits: Hits<Hit>,
    /// 部品の矩形 (メニューを出す所)
    places: Vec<(Hit, windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F)>,
    content_h: f32,
    /// 学習を消すの1回目を押した時刻
    armed: Option<(u32, std::time::Instant)>,
    /// プリセットの一覧で選んだもの (「適用」で入れる)
    preset: Option<usize>,
    status: String,
    /// 接続テストの結果
    ai_test: String,
    /// 打っている欄 (EDIT, 設定の名前)
    editing: Option<(HWND, &'static str)>,
    /// キーを待っているショートカットの設定名
    capturing: Option<&'static str>,
}

thread_local! {
    static P: RefCell<Option<Prefs>> = const { RefCell::new(None) };
    /// 開いている見出し (Ctl::Fold)。設定を開き直すと、また畳む
    static OPENED: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
}

const CLASS: PCWSTR = w!("TuinazookeyPrefs");

pub fn toggle() {
    let existing = P.with(|p| p.borrow().as_ref().map(|x| x.hwnd));
    if let Some(h) = existing {
        unsafe {
            if IsWindowVisible(h).as_bool() && GetForegroundWindow() == h {
                let _ = DestroyWindow(h);
            } else {
                ui::show_frame(h);
            }
        }
        return;
    }
    open();
}

fn open() {
    ui::register(CLASS, Some(proc_), true);
    let Some(hwnd) = ui::create_frame(CLASS, "設定", W, H, WINDOW_EX_STYLE(0)) else { return };
    let Some(surf) = Surface::new(hwnd) else {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        return;
    };
    P.with(|p| {
        *p.borrow_mut() = Some(Prefs {
            hwnd,
            surf: Some(surf),
            fonts: None,
            tab: 0,
            scroll: 0.0,
            hover: None,
            drag: None,
            hits: Hits::default(),
            places: Vec::new(),
            content_h: 0.0,
            armed: None,
            preset: None,
            status: String::new(),
            ai_test: String::new(),
            editing: None,
            capturing: None,
        })
    });
    ui::show_frame(hwnd);
    if ui::test_mode() {
        render();
    }
}

// ------------------------------------------------------------------ 描く

fn render() {
    P.with(|p| {
        let mut g = p.borrow_mut();
        let Some(st) = g.as_mut() else { return };
        let Some(mut surf) = st.surf.take() else { return };
        surf.draw("TuinazookeyPrefs", |pen, vw, vh| paint(st, pen, vw, vh));
        st.surf = Some(surf);
    });
}

/// 選ぶ部品の今の値と、並べる選択肢 (表示, 値)。
fn choice_state(ctl: &Ctl, st: &Prefs) -> (Vec<(String, String)>, String) {
    match ctl {
        Ctl::Popup { key, def, opts } => {
            let cur = get(key).unwrap_or_else(|| def.to_string());
            (opts.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(), cur)
        }
        Ctl::Preset => {
            let cur = match st.preset {
                Some(i) => tzk_core::preset::PRESETS.get(i).map(|p| p.id.to_string()).unwrap_or_default(),
                None => crate::shared::current_preset().map(|p| p.id.to_string()).unwrap_or_default(),
            };
            (tzk_core::preset::PRESETS.iter().map(|p| (p.name.to_string(), p.id.to_string())).collect(), cur)
        }
        Ctl::Table => {
            let cur = crate::shared::table_name();
            (crate::langbar::table_choices().into_iter().map(|n| (crate::shared::table_label(&n).to_string(), n)).collect(), cur)
        }
        _ => (Vec::new(), String::new()),
    }
}

/// macOSの小さなスイッチ (26 × 15)。
fn switch(pen: &Pen, right: f32, mid: f32, on: bool, enabled: bool) {
    let a = if enabled { 1.0 } else { 0.45 };
    let r = rect(right - 26.0, mid - 7.5, right, mid + 7.5);
    if on {
        pen.fill(r, 7.5, rgba(SW_ON, a));
    } else {
        pen.fill(r, 7.5, rgba(0xcccccc, a));
        pen.fill(rect(r.left + 0.5, r.top + 0.5, r.right - 0.5, r.bottom - 0.5), 7.0, rgba(SW_OFF, a));
    }
    let kx = if on { right - 7.5 } else { right - 18.5 };
    pen.fill(rect(kx - 6.8, mid - 6.3, kx + 6.8, mid + 7.3), 6.8, rgba(0x000000, 0.10 * a));
    pen.fill(rect(kx - 6.5, mid - 6.5, kx + 6.5, mid + 6.5), 6.5, rgba(0xffffff, 1.0));
}

/// 上下の矢印 (選ぶ部品の印)。
fn chevrons(pen: &Pen, cx: f32, mid: f32, c: u32) {
    let col = rgba(c, 1.0);
    pen.line(cx - 3.0, mid - 1.5, cx, mid - 4.5, 1.2, col);
    pen.line(cx, mid - 4.5, cx + 3.0, mid - 1.5, 1.2, col);
    pen.line(cx - 3.0, mid + 1.5, cx, mid + 4.5, 1.2, col);
    pen.line(cx, mid + 4.5, cx + 3.0, mid + 1.5, 1.2, col);
}

/// 白い小さなボタン (macOSの普通のボタン)。
fn button(pen: &Pen, f: &Fonts, label: &str, l: f32, mid: f32, hot: bool) -> windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F {
    let (tw, th) = pen.measure(label, &f.btn, 1000.0);
    let b = rect(l, mid - 10.0, l + tw + 16.0, mid + 10.0);
    pen.fill(rect(b.left - 0.5, b.top - 0.5, b.right + 0.5, b.bottom + 1.0), 5.5, rgba(0x000000, 0.16));
    pen.fill(b, 5.0, rgba(if hot { 0xf4f4f4 } else { 0xffffff }, 1.0));
    pen.text(label, &f.btn, b.left + 8.0, mid - th / 2.0, 1000.0, rgba(INK, 1.0));
    b
}

fn button_w(pen: &Pen, f: &Fonts, label: &str) -> f32 {
    pen.measure(label, &f.btn, 1000.0).0 + 16.0
}

fn dict_count() -> usize {
    crate::shared::user_words().len()
}

/// ウィンドウの中身を描く (描き先はウィンドウでも、試験の絵でもよい)。
fn paint(st: &mut Prefs, pen: &Pen, vw: f32, vh: f32) {
    if st.fonts.is_none() {
        st.fonts = Fonts::new(pen.dw);
    }
    let Some(f) = st.fonts.take() else { return };
    paint_with(st, &f, pen, vw, vh);
    st.fonts = Some(f);
}

fn paint_with(st: &mut Prefs, f: &Fonts, pen: &Pen, vw: f32, vh: f32) {
    let rt = pen.rt;
    st.hits.clear();
    st.places.clear();
    pen.fill(rect(0.0, 0.0, vw, vh), 0.0, rgba(BG, 1.0));
    // ---- 中身 (タブの帯の下で送る)
    let tab = &TABS[st.tab];
    let (x0, x1) = (MARGIN, vw - MARGIN);
    let (lx, rx) = (x0 + INNER, x1 - INNER);
    unsafe {
        rt.PushAxisAlignedClip(&rect(0.0, BAR + 1.0, vw, vh), D2D1_ANTIALIAS_MODE_ALIASED);
    }
    let base_si: usize = TABS[..st.tab].iter().map(|t| t.sections.len()).sum();
    let mut y = BAR + 1.0 + 12.0 - st.scroll;
    for (si, sec) in tab.sections.iter().enumerate() {
        let gsi = base_si + si;
        // 見出し: 印と太字
        let hc = y + 17.0;
        pen.text_center(&sec.icon.to_string(), &f.icon, rect(x0 + 8.0, hc - 10.0, x0 + 28.0, hc + 10.0), rgba(INK, 1.0));
        let (_, hh) = pen.measure(sec.name, &f.head, 1000.0);
        pen.text(sec.name, &f.head, x0 + 34.0, hc - hh / 2.0, 1000.0, rgba(INK, 1.0));
        y = hc + 18.0;
        // 枠: 先に行の高さを決めてから描く
        let mut heights = Vec::new();
        for row in sec.rows.iter() {
            if !shown(row) {
                heights.push(0.0);
                continue;
            }
            let h = match row.ctl {
                Ctl::AiTest => 40.0 + if st.ai_test.is_empty() { 0.0 } else { 22.0 },
                Ctl::Note | Ctl::Sub => pen.layout(row.label, &f.small, rx - lx - if row.indent { 20.0 } else { 0.0 }).map(|l| l.2).unwrap_or(12.0) + if matches!(row.ctl, Ctl::Sub) { 16.0 } else { 18.0 },
                Ctl::Stepper { .. } => 56.0,
                Ctl::PresetInfo => 0.0,
                Ctl::Buttons { .. } => 38.0,
                _ => {
                    let lw = rx - lx - 120.0 - if row.indent { 20.0 } else { 0.0 };
                    pen.layout(row.label, &f.label, lw).map(|l| l.2).unwrap_or(16.0).max(16.0) + 20.0
                }
            };
            heights.push(h.max(if matches!(row.ctl, Ctl::Note | Ctl::Sub | Ctl::PresetInfo) { 0.0 } else { ROW }));
        }
        // プリセットの組み合わせの説明 (3行)
        let preset_lines: Vec<String> = if sec.rows.iter().any(|r| matches!(r.ctl, Ctl::PresetInfo)) {
            let pick = st.preset.and_then(|i| tzk_core::preset::PRESETS.get(i)).or_else(crate::shared::current_preset);
            let now = crate::shared::current_preset().map(|p| p.name.to_string()).unwrap_or_else(|| "カスタム".into());
            vec![format!("現在の組み合わせ：{}", now), pick.map(|p| p.about.to_string()).unwrap_or_default(), String::new()]
        } else {
            Vec::new()
        };
        for (ri, row) in sec.rows.iter().enumerate() {
            if let Ctl::PresetInfo = row.ctl {
                let mut h = 0.0;
                for l in &preset_lines[..2] {
                    h += pen.layout(l, &f.small, rx - lx).map(|l| l.2).unwrap_or(12.0) + 24.0;
                }
                heights[ri] = h + 38.0;
            }
        }
        let visible = sec.rows.iter().filter(|r| shown(r)).count();
        let box_h: f32 = heights.iter().sum::<f32>() + (visible.saturating_sub(1)) as f32;
        let bx = rect(x0, y, x1, y + box_h);
        pen.fill(bx, 6.0, rgba(BOX_LINE, 1.0));
        pen.fill(rect(bx.left + 1.0, bx.top + 1.0, bx.right - 1.0, bx.bottom - 1.0), 5.0, rgba(BOX, 1.0));
        for (ri, row) in sec.rows.iter().enumerate() {
            if !shown(row) {
                continue;
            }
            let h = heights[ri];
            let mid = y + h / 2.0;
            let enabled = row.dep.map(|k| bool_of(k, false)).unwrap_or(true);
            let ink = rgba(INK, if enabled { 1.0 } else { 0.4 });
            let tx = lx + if row.indent { 20.0 } else { 0.0 };
            let hov = |k: i32| st.hover == Some(Hit::Ctl(gsi, ri, k));
            match row.ctl {
                Ctl::Note => {
                    pen.text(row.label, &f.small, tx, y + 9.0, rx - tx, rgba(SUB, 1.0));
                }
                Ctl::Sub => {
                    pen.text(row.label, &f.small, lx, y + 8.0, rx - lx, rgba(SUB, 1.0));
                }
                Ctl::Fold { id } => {
                    let area = rect(x0 + 2.0, y + 1.0, x1 - 2.0, y + h - 1.0);
                    if hov(0) {
                        pen.fill(area, 5.0, rgba(0x000000, 0.04));
                    }
                    pen.text(row.label, &f.label, tx, mid - 9.5, rx - tx - 100.0, ink);
                    let n = sec.rows.iter().filter(|r| r.when == Some(("__fold", id)) && is_on(r)).count();
                    let v = if n == 0 { "オフ".to_string() } else { format!("{n}個オン") };
                    let (vw_, _) = pen.measure(&v, &f.label, 100.0);
                    pen.text(&v, &f.label, rx - 18.0 - vw_, mid - 9.5, 100.0, rgba(SUB, 1.0));
                    // 閉じていれば右向き、開いていれば下向きの山形
                    let (cx, c) = (rx - 5.0, rgba(0x8e8e8e, 1.0));
                    if folded(id) {
                        pen.line(cx - 2.0, mid - 4.0, cx + 2.0, mid, 1.4, c);
                        pen.line(cx + 2.0, mid, cx - 2.0, mid + 4.0, 1.4, c);
                    } else {
                        pen.line(cx - 4.0, mid - 2.0, cx, mid + 2.0, 1.4, c);
                        pen.line(cx, mid + 2.0, cx + 4.0, mid - 2.0, 1.4, c);
                    }
                    st.hits.add(area, Hit::Ctl(gsi, ri, 0));
                }
                Ctl::Toggle { key, def } => {
                    pen.text(row.label, &f.label, tx, mid - 9.5, rx - tx - 50.0, ink);
                    switch(pen, rx, mid, bool_of(key, def), enabled);
                    if enabled {
                        st.hits.add(rect(rx - 32.0, mid - 12.0, rx + 4.0, mid + 12.0), Hit::Ctl(gsi, ri, 0));
                    }
                }
                Ctl::Popup { .. } | Ctl::Preset | Ctl::Table => {
                    pen.text(row.label, &f.label, tx, mid - 9.5, rx - tx - 200.0, ink);
                    let (opts, cur) = choice_state(&row.ctl, st);
                    let shown = opts.iter().find(|(_, v)| *v == cur).map(|(a, _)| a.clone()).unwrap_or_else(|| "カスタム".into());
                    let (tw, th) = pen.measure(&shown, &f.label, 400.0);
                    let tr = rx - 14.0;
                    let area = rect(tr - tw - 8.0, mid - 11.0, rx + 2.0, mid + 11.0);
                    if hov(0) {
                        pen.fill(area, 5.0, rgba(0x000000, 0.06));
                    }
                    pen.text(&shown, &f.label, tr - tw, mid - th / 2.0, 400.0, ink);
                    chevrons(pen, rx - 4.0, mid, 0x4a4a4a);
                    st.hits.add(area, Hit::Ctl(gsi, ri, 0));
                    st.places.push((Hit::Ctl(gsi, ri, 0), area));
                }
                Ctl::PresetInfo => {
                    let mut yy = y;
                    for l in &preset_lines[..2] {
                        let lh = pen.layout(l, &f.small, rx - lx).map(|l| l.2).unwrap_or(12.0);
                        pen.text(l, &f.small, lx, yy + 12.0, rx - lx, rgba(0x4d4d4d, 1.0));
                        yy += lh + 24.0;
                        pen.fill(rect(lx, yy - 0.5, rx, yy + 0.5), 0.0, rgba(SEP, 1.0));
                    }
                    // 「適用」: 選んだものが今と違う時だけ押せる
                    let now = crate::shared::current_preset().map(|p| p.id);
                    let can = st.preset.and_then(|i| tzk_core::preset::PRESETS.get(i)).map(|p| Some(p.id) != now).unwrap_or(false);
                    let b = button(pen, f, "適用", lx, yy + 19.0, hov(0) && can);
                    if !can {
                        pen.fill(rect(b.left - 1.0, b.top - 1.0, b.right + 1.0, b.bottom + 1.5), 5.5, rgba(BOX, 0.55));
                    }
                    st.hits.add(b, Hit::Ctl(gsi, ri, 0));
                }
                Ctl::Stepper { key, def, min, max, unit, scale, .. } => {
                    pen.text(row.label, &f.label, tx, mid - 9.5, rx - tx - 150.0, ink);
                    let v = int_of(key, def).clamp(min, max);
                    let (uw, _) = pen.measure(unit, &f.label, 100.0);
                    pen.text(unit, &f.label, rx - uw, mid - 9.5, 100.0, ink);
                    let sx = rx - uw - 8.0 - 13.0;
                    let s = rect(sx, mid - 10.0, sx + 13.0, mid + 10.0);
                    pen.fill(rect(s.left - 0.5, s.top - 0.5, s.right + 0.5, s.bottom + 1.0), 4.5, rgba(0x000000, 0.16));
                    pen.fill(s, 4.0, rgba(0xffffff, 1.0));
                    chevrons(pen, sx + 6.5, mid, 0x4a4a4a);
                    // ミリ秒を秒で出す時 (scale 1000) は小数1桁まで
                    let n = if scale == 1000 { format!("{:.1}", v as f64 / 1000.0) } else { format!("{}", v / scale) };
                    let (nw, _) = pen.measure(&n, &f.label, 100.0);
                    pen.text(&n, &f.label, sx - 10.0 - nw, mid - 9.5, 100.0, ink);
                    st.hits.add(rect(sx - 2.0, mid - 12.0, sx + 15.0, mid), Hit::Ctl(gsi, ri, 1));
                    st.hits.add(rect(sx - 2.0, mid, sx + 15.0, mid + 12.0), Hit::Ctl(gsi, ri, -1));
                }
                Ctl::Volume { key, .. } => {
                    pen.text(row.label, &f.label, tx, mid - 9.5, rx - tx - VOL_W - 50.0, ink);
                    let v = st.drag.filter(|d| (d.0, d.1) == (gsi, ri)).map(|d| d.2).unwrap_or_else(|| crate::sound::volume(key) as i32);
                    let (l, r) = (rx - VOL_W + VOL_KNOB, rx - VOL_KNOB);
                    let x = l + (r - l) * v as f32 / 100.0;
                    pen.fill(rect(l - 2.0, mid - 2.0, r + 2.0, mid + 2.0), 2.0, rgba(0x000000, 0.13));
                    pen.fill(rect(l - 2.0, mid - 2.0, x, mid + 2.0), 2.0, rgba(BLUE, 1.0));
                    // 真ん中 (元の音量) の印
                    let c = (l + r) / 2.0;
                    pen.fill(rect(c - 0.5, mid + 6.0, c + 0.5, mid + 10.0), 0.0, rgba(0x000000, 0.35));
                    pen.circle(x, mid + 0.5, VOL_KNOB + 0.5, rgba(0x000000, 0.2));
                    pen.circle(x, mid, VOL_KNOB, rgba(0xffffff, 1.0));
                    let n = v.to_string();
                    let (nw, _) = pen.measure(&n, &f.label, 100.0);
                    pen.text(&n, &f.label, rx - VOL_W - 10.0 - nw, mid - 9.5, 100.0, ink);
                    st.hits.add(rect(rx - VOL_W, mid - 12.0, rx, mid + 12.0), Hit::Ctl(gsi, ri, 0));
                }
                Ctl::Button { label, id } => {
                    pen.text(row.label, &f.label, tx, mid - 9.5, rx - tx - 160.0, ink);
                    let lab = if armed(st, id) { "もう一度押すと消します" } else { label };
                    let bw = button_w(pen, f, lab);
                    let b = button(pen, f, lab, rx - bw, mid, hov(0));
                    st.hits.add(b, Hit::Ctl(gsi, ri, 0));
                }
                Ctl::Buttons { labels } => {
                    let mut bx_ = lx;
                    for (k, (lab, _)) in labels.iter().enumerate() {
                        let b = button(pen, f, lab, bx_, mid, hov(k as i32));
                        st.hits.add(b, Hit::Ctl(gsi, ri, k as i32));
                        bx_ = b.right + 6.0;
                    }
                }
                Ctl::Dict => {
                    pen.text(row.label, &f.label, tx, mid - 9.5, 300.0, ink);
                    let bw = button_w(pen, f, "編集");
                    let b = button(pen, f, "編集", rx - bw, mid, hov(0));
                    st.hits.add(b, Hit::Ctl(gsi, ri, 0));
                    let c = format!("{}件のアイテム", dict_count());
                    let (cw, ch) = pen.measure(&c, &f.label, 300.0);
                    pen.text(&c, &f.label, b.left - 8.0 - cw, mid - ch / 2.0, 300.0, rgba(SUB, 1.0));
                }
                Ctl::Hotkey { key, def } => {
                    pen.text(row.label, &f.label, tx, mid - 9.5, rx - tx - 190.0, ink);
                    let b = rect(rx - 180.0, mid - 12.0, rx, mid + 12.0);
                    pen.fill(b, 5.0, rgba(if st.capturing == Some(key) { 0xdcebff } else if hov(0) { 0xdedede } else { 0xe1e1e1 }, 1.0));
                    let cur = crate::settings::get(key).filter(|v| !v.is_empty()).unwrap_or_else(|| def.to_string());
                    let text = if st.capturing == Some(key) { "ショートカットを入力...".to_string() } else { cur };
                    pen.text_center(&text, &f.label, b, rgba(INK, 1.0));
                    st.hits.add(b, Hit::Ctl(gsi, ri, 0));
                }
                Ctl::SysDict => {
                    pen.text(row.label, &f.label, tx, mid - 9.5, 300.0, ink);
                    let mut bx_ = rx;
                    for (k, lab) in ["リセット", "読み込む"].iter().enumerate() {
                        let bw = button_w(pen, f, lab);
                        let b = button(pen, f, lab, bx_ - bw, mid, hov(1 - k as i32));
                        st.hits.add(b, Hit::Ctl(gsi, ri, 1 - k as i32));
                        bx_ = b.left - 6.0;
                    }
                    let s = crate::shared::system_dict_status();
                    let (sw_, sh_) = pen.measure(&s, &f.label, 300.0);
                    pen.text(&s, &f.label, (bx_ - sw_ - 12.0).min(lx + 260.0), mid - sh_ / 2.0, 300.0, rgba(SUB, 1.0));
                }
                Ctl::Postal => {
                    let b = button(pen, f, "住所データをダウンロード／更新", lx, mid, hov(0));
                    st.hits.add(b, Hit::Ctl(gsi, ri, 0));
                    let s = crate::postal::status();
                    let (_, sh_) = pen.measure(&s, &f.small, 400.0);
                    pen.text(&s, &f.small, b.right + 8.0, mid - sh_ / 2.0, rx - b.right - 8.0, rgba(SUB, 1.0));
                }
                Ctl::Field { key, hint, def, secret } => {
                    pen.text(row.label, &f.label, tx + if secret { 10.0 } else { 0.0 }, mid - 9.5, 200.0, ink);
                    let v = crate::settings::get(key).filter(|v| !v.is_empty()).unwrap_or_else(|| if def.is_empty() { String::new() } else { crate::ai::default_of(key).to_string() });
                    let backend = crate::settings::get("ai_backend").unwrap_or_default();
                    let hint = match (key, backend.as_str()) {
                        ("ai_key", "local") => "空欄可（ローカルLLMでは不要）",
                        ("ai_model", "opencode_go") => "例：deepseek-v4.1-flash",
                        ("ai_model", "local") => "例:gemma4:e4b-it-qat（Ollamaは必須。llama-serverは空でも可）",
                        ("ai_model", "compatible") => "例:gpt-4o-mini",
                        ("ai_endpoint", "local") => "既定はOllama。LM Studioはhttp://localhost:1234/v1/chat/completions、llama-serverはhttp://localhost:8080/v1/chat/completions",
                        _ => hint,
                    };
                    let area = rect(lx + 200.0, mid - 12.0, rx, mid + 12.0);
                    if st.editing.map(|(_, k)| k != key).unwrap_or(true) {
                        let (shown_v, c) = if v.is_empty() { (hint.to_string(), 0xb0b0b0) } else if secret { ("●".repeat(v.chars().count().min(10)), INK) } else { (v.clone(), INK) };
                        let (vw_, vh_) = pen.measure(&shown_v, &f.label, 600.0);
                        pen.text(&shown_v, &f.label, rx - vw_, mid - vh_ / 2.0, 600.0, rgba(c, 1.0));
                    }
                    st.hits.add(area, Hit::Ctl(gsi, ri, 0));
                    st.places.push((Hit::Ctl(gsi, ri, 0), area));
                }
                Ctl::AiTest => {
                    let can = crate::ai::has_key();
                    let b = button(pen, f, "接続テスト", lx, y + 20.0, hov(0) && can);
                    if !can {
                        pen.fill(rect(b.left - 1.0, b.top - 1.0, b.right + 1.0, b.bottom + 1.5), 5.5, rgba(BOX, 0.55));
                    } else {
                        st.hits.add(b, Hit::Ctl(gsi, ri, 0));
                    }
                    if !st.ai_test.is_empty() {
                        pen.fill(rect(lx, y + 39.0, rx, y + 40.0), 0.0, rgba(SEP, 1.0));
                        let red = st.ai_test.starts_with("エラー") || st.ai_test.starts_with("API");
                        pen.text(&st.ai_test, &f.small, lx, y + 46.0, rx - lx, rgba(if red { 0xe0342b } else { 0x2e8b3a }, 1.0));
                    }
                }
                Ctl::Info { id } => {
                        pen.text(row.label, &f.label, tx, mid - 9.5, 300.0, ink);
                        let v = info(id);
                        let (vw_, vh_) = pen.measure(&v, &f.mono, 400.0);
                        pen.text(&v, &f.mono, rx - vw_, mid - vh_ / 2.0, 400.0, rgba(0x8e8e8e, 1.0));
                }
            }
            y += h;
            if sec.rows[ri + 1..].iter().any(|r| shown(r)) {
                pen.fill(rect(lx, y, rx, y + 1.0), 0.0, rgba(SEP, 1.0));
                y += 1.0;
            }
        }
        y += 21.0;
    }
    st.content_h = y + st.scroll - BAR;
    unsafe {
        rt.PopAxisAlignedClip();
    }
    // 送れる時は右に細い印 (macOSの重ねて出す形)
    let view = vh - BAR - 1.0;
    if st.content_h > view {
        let frac = view / st.content_h;
        let top = BAR + 1.0 + st.scroll / st.content_h * view;
        pen.fill(rect(vw - 9.0, top + 3.0, vw - 3.0, top + frac * view - 3.0), 3.0, rgba(0x000000, 0.22));
    }
    // ---- 上の帯とタブ
    pen.fill(rect(0.0, 0.0, vw, BAR), 0.0, rgba(BG, 1.0));
    pen.fill(rect(0.0, BAR, vw, BAR + 1.0), 0.0, rgba(BAR_LINE, 1.0));
    // 4つ目の「Windows設定」はMac版に無いタブなので、右に足して帯を広げた
    const SEG_W: f32 = 404.0;
    let cl = (vw - SEG_W) / 2.0;
    pen.fill(rect(cl, 11.0, cl + SEG_W, 54.0), 9.0, rgba(SEG, 1.0));
    const TAB_X: [(f32, f32); 4] = [(8.0, 74.0), (82.0, 179.0), (190.0, 272.0), (280.0, 396.0)];
    for (i, t) in TABS.iter().enumerate() {
        let (a, b) = TAB_X[i];
        let tr = rect(cl + a, 19.0, cl + b, 46.0);
        let on = i == st.tab;
        if on {
            pen.fill(tr, 6.5, rgba(BLUE, 1.0));
            pen.fill(rect(tr.left + 1.2, tr.top + 1.2, tr.right - 1.2, tr.bottom - 1.2), 5.5, rgba(SEG_ON, 1.0));
        } else if st.hover == Some(Hit::Tab(i)) {
            pen.fill(tr, 6.5, rgba(0x000000, 0.05));
        }
        let tf = if on { &f.tab_on } else { &f.tab };
        let (tw, th) = pen.measure(t.name, tf, 300.0);
        let total = 14.0 + 6.0 + tw;
        let sx = (tr.left + tr.right - total) / 2.0;
        let mid = (tr.top + tr.bottom) / 2.0;
        pen.text_center(&t.icon.to_string(), &f.icon_s, rect(sx, mid - 8.0, sx + 14.0, mid + 8.0), rgba(if on { BLUE } else { TAB_OFF }, 1.0));
        pen.text(t.name, tf, sx + 20.0, mid - th / 2.0, 300.0, rgba(if on { 0x282a2c } else { TAB_OFF }, 1.0));
        st.hits.add(tr, Hit::Tab(i));
    }
    if !st.status.is_empty() {
        let (sw, sh) = pen.measure(&st.status, &f.small, 400.0);
        let r = rect(vw - sw - 28.0, vh - sh - 18.0, vw - 12.0, vh - 8.0);
        pen.fill(r, 6.0, rgba(0x323232, 0.85));
        pen.text(&st.status, &f.small, r.left + 8.0, r.top + 5.0, 400.0, rgba(0xffffff, 1.0));
    }
}

fn armed(st: &Prefs, id: u32) -> bool {
    st.armed.is_some_and(|(i, t)| i == id && t.elapsed().as_secs() < 4)
}

/// 消すボタンを押した。2度目ならtrue (1度目は「もう一度押すと消します」に変えて待つ)。
fn sure(id: u32) -> bool {
    P.with(|p| {
        let mut g = p.borrow_mut();
        let Some(st) = g.as_mut() else { return false };
        if armed(st, id) {
            st.armed = None;
            return true;
        }
        st.armed = Some((id, std::time::Instant::now()));
        unsafe {
            SetTimer(st.hwnd, 1, 4100, None);
        }
        false
    })
}

// ------------------------------------------------------------------ 操作

fn hit_at(x: f32, y: f32) -> Option<Hit> {
    P.with(|p| {
        let g = p.borrow();
        let st = g.as_ref()?;
        st.hits.at(x, y)
    })
}

/// 音量バーをつかむ (fromが行)、または、つかんでいるバーをxまで動かす。つかんでいなければfalse。
fn drag_volume(from: Option<(usize, usize)>, x: f32) -> bool {
    let moved = P.with(|p| {
        let mut g = p.borrow_mut();
        let st = g.as_mut()?;
        let (s, r) = from.or(st.drag.map(|d| (d.0, d.1)))?;
        let a = st.hits.rect_of(Hit::Ctl(s, r, 0))?;
        let (l, w) = (a.left + VOL_KNOB, a.right - a.left - VOL_KNOB * 2.0);
        st.drag = Some((s, r, ((x - l) / w * 100.0).round().clamp(0.0, 100.0) as i32));
        Some(())
    });
    if moved.is_some() {
        invalidate();
    }
    moved.is_some()
}

fn row_of(gsi: usize, ri: usize) -> Option<Row> {
    let (ti, si) = flat(gsi)?;
    TABS[ti].sections[si].rows.get(ri).copied()
}

/// 一覧のメニューを出して、選んだ番号を返す (Windowsのメニュー)。
fn menu(h: Hit, opts: &[(String, String)], cur: &str) -> Option<usize> {
    let (hwnd, place) = P.with(|p| {
        let g = p.borrow();
        let st = g.as_ref()?;
        Some((st.hwnd, st.places.iter().find(|(k, _)| *k == h).map(|(_, r)| *r)?))
    })?;
    unsafe {
        let m = CreatePopupMenu().ok()?;
        for (i, (lab, val)) in opts.iter().enumerate() {
            let flags = MF_STRING | if val == cur { MF_CHECKED } else { MF_UNCHECKED };
            let _ = AppendMenuW(m, flags, i + 1, &HSTRING::from(lab.as_str()));
        }
        let d = ui::dpi_of(hwnd);
        let mut pt = POINT { x: (place.right * d) as i32, y: (place.bottom * d) as i32 };
        let _ = ClientToScreen(hwnd, &mut pt);
        let r = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTALIGN | TPM_TOPALIGN | TPM_NONOTIFY, pt.x, pt.y, 0, hwnd, None);
        let _ = DestroyMenu(m);
        (r.0 > 0).then(|| r.0 as usize - 1)
    }
}

/// 押した。kは試験から選ぶ番号を直に渡す時に使う (メニューを出さない)。
fn act(h: Hit, direct: Option<i32>) {
    finish_edit();
    P.with(|p| {
        if let Some(st) = p.borrow_mut().as_mut() {
            st.capturing = None;
        }
    });
    match h {
        Hit::Tab(i) => {
            P.with(|p| {
                if let Some(st) = p.borrow_mut().as_mut() {
                    st.tab = i;
                    st.scroll = 0.0;
                }
            });
        }
        Hit::Ctl(gsi, ri, k) => {
            let Some(row) = row_of(gsi, ri) else { return };
            match row.ctl {
                Ctl::Toggle { key, def } => set(key, if bool_of(key, def) { "0" } else { "1" }),
                Ctl::Popup { .. } | Ctl::Preset | Ctl::Table => {
                    let (opts, cur) = P.with(|p| p.borrow().as_ref().map(|st| choice_state(&row.ctl, st))).unwrap_or_default();
                    let pick = match direct {
                        Some(i) => Some(i as usize),
                        None => menu(h, &opts, &cur),
                    };
                    let Some(i) = pick else { return };
                    match row.ctl {
                        Ctl::Popup { key, opts, .. } => {
                            if let Some((_, v)) = opts.get(i) {
                                let before = get(key);
                                set(key, v);
                                if key == "model" && before.as_deref() != Some(v) {
                                    crate::shared::reload_engine();
                                    status("モデルを開き直しています");
                                }
                                if key == "maki_theme" {
                                    crate::maki::reload_settings();
                                }
                            }
                        }
                        Ctl::Preset => {
                            P.with(|p| {
                                if let Some(st) = p.borrow_mut().as_mut() {
                                    st.preset = Some(i);
                                }
                            });
                            // 試験は選んですぐ入れる
                            if direct.is_some() {
                                apply_preset();
                            }
                        }
                        _ => {
                            if let Some(n) = crate::langbar::table_choices().get(i) {
                                crate::langbar::choose_table(n);
                            }
                        }
                    }
                }
                Ctl::PresetInfo => apply_preset(),
                Ctl::Stepper { key, def, min, max, step, .. } => {
                    let v = (int_of(key, def) + step * k as i64).clamp(min, max);
                    set(key, &v.to_string());
                }
                Ctl::Volume { key, cue } => {
                    let Some(v) = direct else { return };
                    set(key, &v.clamp(0, 100).to_string());
                    crate::sound::play(cue);
                }
                Ctl::Button { id, .. } => action(id),
                Ctl::Buttons { labels } => {
                    if let Some((_, id)) = labels.get(k as usize) {
                        action(*id);
                    }
                }
                Ctl::Fold { id } => {
                    OPENED.with(|o| {
                        let mut o = o.borrow_mut();
                        match o.iter().position(|x| *x == id) {
                            Some(i) => drop(o.remove(i)),
                            None => o.push(id),
                        }
                    });
                    // 畳むと中身が短くなる。高さを測り直し、下にはみ出した送りを戻す
                    render();
                    scroll_by(0.0);
                }
                Ctl::Dict => crate::dictui::toggle(),
                Ctl::SysDict => action(if k == 0 { A_SYSDICT_LOAD } else { A_SYSDICT_RESET }),
                Ctl::Postal => action(A_POSTAL),
                Ctl::Hotkey { key, .. } => {
                    P.with(|p| {
                        if let Some(st) = p.borrow_mut().as_mut() {
                            st.capturing = Some(key);
                        }
                    });
                }
                Ctl::Field { key, def, secret, .. } => {
                    let area = P.with(|p| p.borrow().as_ref().and_then(|s| s.places.iter().find(|(k, _)| *k == h).map(|(_, r)| *r)));
                    if let Some(a) = area {
                        start_edit(key, def, secret, a);
                    }
                }
                Ctl::AiTest => {
                    set_ai_test("APIリクエスト送信中...");
                    crate::ai::test_connection(|r| set_ai_test(&match r {
                        Ok(_) => "接続成功".to_string(),
                        Err(e) => e,
                    }));
                }
                Ctl::Note | Ctl::Sub | Ctl::Info { .. } => {}
            }
        }
    }
    invalidate();
}

fn apply_preset() {
    let pick = P.with(|p| p.borrow().as_ref().and_then(|st| st.preset));
    if let Some(p) = pick.and_then(|i| tzk_core::preset::PRESETS.get(i)) {
        crate::shared::apply_preset(p);
        status(&format!("{}にしました", p.name));
    }
    P.with(|p| {
        if let Some(st) = p.borrow_mut().as_mut() {
            st.preset = None;
        }
    });
}

/// Windowsの設定「プライバシーとセキュリティ」→「マイク」で、マイクが止められているか (crates/voiceのmic.rsと同じ見方)。
fn mic_denied() -> bool {
    use windows::Win32::System::Registry::{RegGetValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    let off = |root: HKEY, sub: &str| unsafe {
        let path = HSTRING::from(format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone{sub}"));
        let mut buf = [0u16; 16];
        let mut n = std::mem::size_of_val(&buf) as u32;
        RegGetValueW(root, &path, w!("Value"), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as _), Some(&mut n)).is_ok() && String::from_utf16_lossy(&buf).starts_with("Deny")
    };
    off(HKEY_LOCAL_MACHINE, "") || off(HKEY_CURRENT_USER, "") || off(HKEY_CURRENT_USER, r"\NonPackaged")
}

fn open_path(path: &std::path::Path) {
    unsafe {
        let d = HSTRING::from(path.as_os_str());
        ShellExecuteW(None, w!("open"), &d, None, None, SW_SHOWNORMAL);
    }
}

/// TUINAZIK入門パックの変換リストを開く (設定のボタンと入力メニューから)。
pub fn open_pack_list() -> Result<(), &'static str> {
    let pairs = crate::shared::tuinazik_pack_pairs();
    if pairs.is_empty() {
        return Err("この打鍵方式では入門パックは効きません");
    }
    let mut body = format!("# TUINAZIK入門パック 変換リスト（{}件）\n# 綴り\t出力\n", pairs.len());
    for (k, v) in &pairs {
        body.push_str(&format!("{k}\t{v}\n"));
    }
    let dir = crate::shared::user_dir();
    let _ = std::fs::create_dir_all(&dir);
    let p = dir.join("tuinazik_pack_list.txt");
    std::fs::write(&p, body).map_err(|_| "変換リストを書き出せませんでした")?;
    open_path(&p);
    Ok(())
}

fn action(id: u32) {
    match id {
        A_OPEN_DIR => {
            let dir = crate::shared::user_dir();
            let _ = std::fs::create_dir_all(&dir);
            open_path(&dir);
        }
        A_KAOMOJI => {
            let _ = std::fs::create_dir_all(crate::shared::user_dir());
            let p = crate::shared::kaomoji_path();
            if !p.exists() {
                let _ = std::fs::write(
                    &p,
                    "# 自分の顔文字を書くファイルです。\n# 1行に読み（ひらがな）と顔文字をタブで区切って書きます。\n# 顔文字はタブ区切りで複数並べられます。#で始まる行は無視されます。\n# 変更の反映にはTuinazooKeyの再起動（Windowsのサインインし直しなど）が要ります。\n# 例（行頭の#を外すと有効になります）：\n# にこにこ\t(*^_^*)\t(^_^)\n",
                );
            }
            open_path(&p);
        }
        A_CLIP_RULES => {
            let _ = std::fs::create_dir_all(crate::shared::user_dir());
            let p = crate::clips::rules_path();
            if !p.exists() {
                let _ = std::fs::write(
                    &p,
                    "# コピーしたURLを書き換える、自分の規則を書くファイルです。\n# 1行に1つ、タブで区切って書きます。#で始まる行は無視されます。保存すると、次のコピーから効きます。\n# 書き方と例（行頭の#を外すと有効になります）：\n#\n# サイトを替える（サイト、元のサイト、新しいサイト）\n# サイト\tpixiv.net\tphixiv.net\n#\n# URLの項目を消す（項目、サイト、消す名前。「,」で複数。末尾の*はその名前で始まる物すべて）\n# 項目\texample.com\tref,from_*\n#\n# 目印から後ろを消す（以降、サイト、目印）\n# 以降\texample.com\t?\n#\n# 字を置き換える（置き換え、サイト、探す字、置き換える字）。サイトを空にすると、URLでない文にも効きます\n# 置き換え\texample.com\t/en/\t/ja/\n#\n# 文の中のURLだけを残す（URLだけ、サイト）\n# URLだけ\texample.com\n",
                );
            }
            open_path(&p);
        }
        A_MAKI_POS => {
            crate::maki::reset_position();
            status("巻物モニターの位置をデフォルトに戻しました");
        }
        A_MIC => {
            status(if mic_denied() {
                "マイクの許可がありません。開いた画面の「マイクへのアクセス」と「デスクトップアプリがマイクにアクセスできるようにする」をオンにしてください"
            } else {
                "音声入力の許可がそろっています（マイク）"
            });
            unsafe {
                ShellExecuteW(None, w!("open"), w!("ms-settings:privacy-microphone"), None, None, SW_SHOWNORMAL);
            }
        }
        A_TEXTDEF => crate::textdef::toggle(),
        A_SYSDICT_LOAD => match pick_file() {
            Some(p) => match crate::shared::import_system_dict(&p) {
                Some(n) => status(&format!("読み込みました（{n}件）")),
                None => status("有効な単語が見つかりませんでした"),
            },
            None => status("読み込みをキャンセルしました"),
        },
        A_SYSDICT_RESET => {
            crate::shared::reset_system_dict();
            status("システムのユーザ辞書をリセットしました");
        }
        A_CUSTOM_TABLE => crate::tableui::toggle(),
        A_UPDATE => crate::update::check_manual(),
        A_POSTAL => {
            let hwnd = P.with(|p| p.borrow().as_ref().map(|s| s.hwnd.0 as isize)).unwrap_or(0);
            crate::postal::download(move || unsafe {
                let _ = PostMessageW(HWND(hwnd as *mut core::ffi::c_void), WM_APP_REDRAW, WPARAM(0), LPARAM(0));
            });
            invalidate();
        }
        A_TUINAZIK => {
            crate::langbar::choose_table("tuinazik");
            status("TUINAZIKに切り替えました");
        }
        A_PACK_LIST => {
            if let Err(e) = open_pack_list() {
                status(e);
            }
        }
        A_CLEAR_LEARN => {
            if sure(id) {
                let ok = crate::shared::clear_learning();
                status(if ok { "学習を消しました（history.tsv.bakに控え）" } else { "学習を消せませんでした" });
            }
        }
        A_CLIP_CLEAR => {
            if sure(id) {
                crate::clips::clear(true);
                status("クリップボードの履歴を消しました");
            }
        }
        A_DICT => crate::dictui::toggle(),
        A_BACKUP => status(if crate::settings::backup_save() { "書き出しました" } else { "書き出せませんでした" }),
        A_RESTORE => status(if crate::settings::backup_load() { "読み込みました" } else { "書き出した設定がありません" }),
        _ => {}
    }
}

fn status(s: &str) {
    P.with(|p| {
        if let Some(st) = p.borrow_mut().as_mut() {
            st.status = s.to_string();
            unsafe {
                SetTimer(st.hwnd, 2, 3000, None);
            }
        }
    });
}

fn invalidate() {
    P.with(|p| {
        if let Some(st) = p.borrow().as_ref() {
            unsafe {
                let _ = InvalidateRect(st.hwnd, None, false);
            }
        }
    });
    if std::env::var_os("TZK_SNAP_DIR").is_some() {
        render();
    }
}

fn scroll_by(dy: f32) {
    P.with(|p| {
        if let Some(st) = p.borrow_mut().as_mut() {
            let mut rc = RECT::default();
            unsafe {
                let _ = GetClientRect(st.hwnd, &mut rc);
            }
            let dpi = ui::dpi_of(st.hwnd);
            let vh = rc.bottom as f32 / dpi - BAR - 1.0;
            st.scroll = (st.scroll + dy).clamp(0.0, (st.content_h - vh).max(0.0));
        }
    });
    invalidate();
}

/// 試験用: 見出し (タブをまたいだ通し番号) を出し、行の部品を押す。選ぶ部品はk番目を選ぶ。
/// 試験用: 縦に送る位置を決める (設定の見た目を撮るため)。
pub fn test_scroll(v: f32) {
    P.with(|p| {
        if let Some(st) = p.borrow_mut().as_mut() {
            st.scroll = v.max(0.0);
        }
    });
    invalidate();
}

pub fn test_act(section: usize, row: usize, k: i32) {
    if P.with(|p| p.borrow().is_none()) {
        open();
    }
    let Some((ti, _)) = flat(section) else { return };
    act(Hit::Tab(ti), None);
    if row != usize::MAX {
        let direct = row_of(section, row).map(|r| matches!(r.ctl, Ctl::Popup { .. } | Ctl::Preset | Ctl::Table | Ctl::Volume { .. })).unwrap_or(false);
        act(Hit::Ctl(section, row, if direct { 0 } else { k }), direct.then_some(k));
    }
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            render();
            LRESULT(0)
        }
        WM_SIZE => {
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            let mm = &mut *(lp.0 as *mut MINMAXINFO);
            let dpi = ui::dpi_of(hwnd);
            mm.ptMinTrackSize = POINT { x: (520.0 * dpi) as i32, y: (360.0 * dpi) as i32 };
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = ui::mouse_dip(hwnd, lp);
            if let Some(Hit::Ctl(g, r, _)) = hit_at(x, y) {
                if matches!(row_of(g, r).map(|r| r.ctl), Some(Ctl::Volume { .. })) {
                    drag_volume(Some((g, r)), x);
                    SetCapture(hwnd);
                }
            }
            LRESULT(0)
        }
        // 動かしている途中で、ほかのウィンドウにマウスを取られた
        WM_CAPTURECHANGED => {
            let dropped = P.with(|p| p.borrow_mut().as_mut().and_then(|st| st.drag.take()));
            if dropped.is_some() {
                invalidate();
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (x, y) = ui::mouse_dip(hwnd, lp);
            if drag_volume(None, x) {
                return LRESULT(0);
            }
            let h = hit_at(x, y);
            let changed = P.with(|p| {
                let mut g = p.borrow_mut();
                let st = g.as_mut()?;
                (st.hover != h).then(|| st.hover = h)
            });
            if changed.is_some() {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = ui::mouse_dip(hwnd, lp);
            drag_volume(None, x);
            let drag = P.with(|p| p.borrow_mut().as_mut().and_then(|st| st.drag.take()));
            if let Some((g, r, v)) = drag {
                let _ = ReleaseCapture();
                act(Hit::Ctl(g, r, 0), Some(v));
            } else if let Some(h) = hit_at(x, y) {
                act(h, None);
            }
            LRESULT(0)
        }
        WM_APP_REDRAW => {
            invalidate();
            LRESULT(0)
        }
        WM_COMMAND => {
            if (wp.0 & 0xffff) == FIELD_ID && ((wp.0 >> 16) & 0xffff) as u32 == EN_KILLFOCUS {
                finish_edit();
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            finish_edit();
            let delta = ((wp.0 >> 16) & 0xffff) as i16 as f32;
            scroll_by(-delta / 120.0 * 60.0);
            LRESULT(0)
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let vk = wp.0 as u16;
            if capture_shortcut_key(vk as u32) {
                return LRESULT(0);
            }
            if msg == WM_SYSKEYDOWN {
                return DefWindowProcW(hwnd, msg, wp, lp);
            }
            match windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY(vk) {
                VK_ESCAPE => {
                    let _ = DestroyWindow(hwnd);
                }
                VK_DOWN => scroll_by(40.0),
                VK_UP => scroll_by(-40.0),
                VK_NEXT => scroll_by(300.0),
                VK_PRIOR => scroll_by(-300.0),
                VK_TAB if GetKeyState(VK_CONTROL.0 as i32) < 0 => {
                    let back = GetKeyState(VK_SHIFT.0 as i32) < 0;
                    let n = TABS.len();
                    let cur = P.with(|p| p.borrow().as_ref().map(|s| s.tab).unwrap_or(0));
                    act(Hit::Tab(if back { (cur + n - 1) % n } else { (cur + 1) % n }), None);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_TIMER => {
            let _ = KillTimer(hwnd, wp.0);
            if wp.0 == 2 {
                P.with(|p| {
                    if let Some(st) = p.borrow_mut().as_mut() {
                        st.status.clear();
                    }
                });
            }
            invalidate();
            LRESULT(0)
        }
        WM_DESTROY => {
            crate::shared::log("prefs: WM_DESTROY");
            P.with(|p| {
                if let Some(st) = p.borrow_mut().as_mut() {
                    if let Some(s) = st.surf.as_mut() {
                        s.release();
                    }
                }
                *p.borrow_mut() = None;
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// ウィンドウを閉じる (このIMEが外れる時)。
pub fn destroy() {
    let h = P.with(|p| p.borrow().as_ref().map(|s| s.hwnd));
    if let Some(h) = h {
        unsafe {
            let _ = DestroyWindow(h);
        }
    }
}

/// 裏の仕事 (住所データのダウンロード) が終わった時に描き直す。
const WM_APP_REDRAW: u32 = WM_APP + 1;

/// 「読み込む」: Microsoft IMEのユーザー辞書を書き出したテキストを選ぶ。
fn pick_file() -> Option<std::path::PathBuf> {
    use windows::Win32::UI::Controls::Dialogs::*;
    let owner = P.with(|p| p.borrow().as_ref().map(|s| s.hwnd)).unwrap_or_default();
    let mut buf = [0u16; 1024];
    let filter: Vec<u16> = "テキスト (*.txt)\0*.txt\0すべてのファイル\0*.*\0\0".encode_utf16().collect();
    let title: Vec<u16> = "Microsoft IMEのユーザ辞書を書き出したテキストを選択\0".encode_utf16().collect();
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: windows::core::PCWSTR(filter.as_ptr()),
        lpstrFile: windows::core::PWSTR(buf.as_mut_ptr()),
        nMaxFile: buf.len() as u32,
        lpstrTitle: windows::core::PCWSTR(title.as_ptr()),
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    if !unsafe { GetOpenFileNameW(&mut ofn) }.as_bool() {
        return None;
    }
    let n = buf.iter().position(|c| *c == 0).unwrap_or(0);
    Some(std::path::PathBuf::from(String::from_utf16_lossy(&buf[..n])))
}

/// 入門パックの注記をどれにするか (今の打鍵方式で決める)。
fn pack_state() -> &'static str {
    match crate::shared::table_name().as_str() {
        "tuinazik" => "tuinazik",
        "act" => "act",
        "kana_jis" | "kana_us" => "kana",
        _ => "normal",
    }
}

fn folded(id: &str) -> bool {
    OPENED.with(|o| !o.borrow().contains(&id))
}

/// 切り替えと選ぶ行が、オン (初めの選び方と違う物) か。
fn is_on(row: &Row) -> bool {
    match row.ctl {
        Ctl::Toggle { key, def } => bool_of(key, def),
        Ctl::Popup { key, def, .. } => crate::settings::get(key).is_some_and(|v| v != def),
        _ => false,
    }
}

/// この行を出すか (いい感じ変換で外部APIを選んだ時だけの行など)。
fn shown(row: &Row) -> bool {
    row.when
        .map(|(k, v)| {
            if k == "__fold" {
                return !folded(v) && bool_of("clip_rewrite", false);
            }
            if k == "__zenz" {
                return crate::shared::zenz_selected() == (v == "1");
            }
            if k == "__pack_state" {
                let cur = pack_state();
                return match v {
                    "off" => cur == "act" || cur == "kana",
                    _ => cur == v,
                };
            }
            let cur = crate::settings::get(k).unwrap_or_else(|| "off".into());
            match v.strip_prefix('!') {
                Some(not) => cur != not,
                None => cur == v,
            }
        })
        .unwrap_or(true)
}

/// ショートカットのキー待ち中なら、そのキーを割り当てる。待っていなければfalse。
fn capture_shortcut_key(vk: u32) -> bool {
    let Some(key) = P.with(|p| p.borrow().as_ref().and_then(|s| s.capturing)) else { return false };
    if vk == 0x1B {
        P.with(|p| {
            if let Some(st) = p.borrow_mut().as_mut() {
                st.capturing = None;
            }
        });
        invalidate();
        return true;
    }
    if vk == 0x08 || vk == 0x2E {
        crate::settings::set(key, "");
        P.with(|p| {
            if let Some(st) = p.borrow_mut().as_mut() {
                st.capturing = None;
            }
        });
        status("ショートカットを初めの設定に戻しました");
        invalidate();
        return true;
    }
    if crate::keyspec::is_modifier(vk) {
        return true;
    }
    let (ctrl, alt, shift) = unsafe {
        (
            GetKeyState(VK_CONTROL.0 as i32) < 0,
            GetKeyState(windows::Win32::UI::Input::KeyboardAndMouse::VK_MENU.0 as i32) < 0,
            GetKeyState(VK_SHIFT.0 as i32) < 0,
        )
    };
    let vk = if ctrl { crate::shared::keyboard_layout().map_ctrl(vk) } else { vk };
    match crate::keyspec::format_shortcut(vk, ctrl, alt, shift) {
        Some(s) => {
            crate::settings::set(key, &s);
            P.with(|p| {
                if let Some(st) = p.borrow_mut().as_mut() {
                    st.capturing = None;
                }
            });
            status(&format!("ショートカットを{s}にしました"));
            invalidate();
        }
        None => {
            status("CtrlかAltと一緒に押してください");
            invalidate();
        }
    }
    true
}

const FIELD_ID: usize = 900;
const EN_KILLFOCUS: u32 = 0x0200;

/// 欄を押した: その場にEDITを出して打てるようにする。
fn start_edit(key: &'static str, def: &'static str, secret: bool, area: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F) {
    finish_edit();
    let Some(hwnd) = P.with(|p| p.borrow().as_ref().map(|s| s.hwnd)) else { return };
    let e = ui::create_edit(hwnd, FIELD_ID, false);
    unsafe {
        const ES_RIGHT: i32 = 0x0002;
        const ES_PASSWORD: i32 = 0x0020;
        let st = GetWindowLongW(e, GWL_STYLE) | ES_RIGHT | if secret { ES_PASSWORD } else { 0 };
        SetWindowLongW(e, GWL_STYLE, st);
        if secret {
            SendMessageW(e, 0x00CC /* EM_SETPASSWORDCHAR */, WPARAM('●' as usize), LPARAM(0));
        }
    }
    ui::set_font(e, ui::edit_font(hwnd, 13.0));
    ui::place_child(e, rect(area.left, area.top + 2.0, area.right, area.bottom - 2.0));
    ui::set_text(e, &crate::settings::get(key).filter(|v| !v.is_empty()).unwrap_or_else(|| if def.is_empty() { String::new() } else { crate::ai::default_of(key).to_string() }));
    unsafe {
        let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(e);
        SendMessageW(e, 0x00B1 /* EM_SETSEL */, WPARAM(0), LPARAM(-1));
    }
    P.with(|p| {
        if let Some(s) = p.borrow_mut().as_mut() {
            s.editing = Some((e, key));
        }
    });
    invalidate();
}

/// 打っていた欄の字を保存して、欄を消す。
fn finish_edit() {
    let Some((e, key)) = P.with(|p| p.borrow_mut().as_mut().and_then(|s| s.editing.take())) else { return };
    let v = ui::get_text(e).trim().to_string();
    // 初めの値のままなら空で覚える (外部APIを切り替えた時に、そのAPIの初めの値になる)
    let v = if v == crate::ai::default_of(key) { String::new() } else { v };
    crate::settings::set(key, &v);
    unsafe {
        let _ = DestroyWindow(e);
    }
    invalidate();
}

fn set_ai_test(s: &str) {
    P.with(|p| {
        if let Some(st) = p.borrow_mut().as_mut() {
            st.ai_test = s.to_string();
        }
    });
    invalidate();
}




/// 設定のウィンドウが開いているか (設定だけの本体が、閉じたら終わるため)。
pub fn is_open() -> bool {
    P.with(|p| p.borrow().is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 用意した規則は、どれも設定に並び、初めの値も実際の動きと同じ。
    #[test]
    fn url_rules() {
        let rows: Vec<&Row> = TABS.iter().flat_map(|t| t.sections).flat_map(|s| s.rows).collect();
        for r in tzk_core::cliprules::RULES {
            let name = format!("url_{}", r.id);
            let found = rows.iter().find_map(|w| match w.ctl {
                Ctl::Toggle { key, def } if key == name => Some(def),
                Ctl::Popup { key: "url_x_to", opts, .. } if opts.iter().any(|(_, v)| *v == r.id) => Some(false),
                _ => None,
            });
            assert_eq!(found, Some(crate::clips::RULES_ON.contains(&r.id)), "{}", r.id);
        }
    }
}
