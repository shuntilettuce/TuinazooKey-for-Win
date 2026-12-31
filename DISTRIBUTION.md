# Tuinazookey for Windows 配布物

Tuinazookey for Windowsは、macOSの日本語入力azooKey-Desktopの非公式フォークTuinazooKeyをWindowsの入力方式(TSF)に移植した非公式版です。azooKeyとTuinazooKeyの公式とは関係ありません。変換にはshuntelligence Open v2とMac版と同じzenzモデル (zenz-v3.2-small) を使います。shuntelligenceが候補を作り、zenzが候補を選び直します。zenzは設定で切れます。

## 配布物

`tuinazookey-setup.exe`と、その横に置く次のファイルです。

- `tuinazookey.dll`: 64bitのアプリ用DLL
- `x86\tuinazookey.dll`: 32bitのアプリ用DLL
- `tuinazookey_arm64.dll`: ARM版のアプリ用DLL
- `tuinazookey_arm64x.dll`: ARM版のWindowsで登録するDLL。中身は無く、呼んだアプリの種類に合わせて上の2つのどちらかへつなぐ
- `tuinazookey-host.exe`: 辞書・モデル・学習を持つ常駐の本体
- `tuinazookey-voice.exe`: 音声入力の聞き取り。音声入力を使う時だけ動く
- `tuinazookey-update.exe`: 0.1.0から移るための更新の道具
- `assets`: 変換モデル、辞書、表記ゆれ、ライセンス
- `data`と文書: 同梱データ、`MANUAL.md`、`NOTICE-KanjiVG.txt`、`NOTICE-dictionaries.txt`、`LICENSE-shuntelligence-engine.txt`、`LICENSE-llama.cpp.txt`

`assets`には`shuntelligence-open-S9.bin`、`shuntelligence-open-XS6.bin`、`kkc_lex_clean.bin`、`kkc_variants_clean.tsv`、`LICENSE.txt`、`zenz\ggml-model-Q5_K_M.gguf`、音声入力の`voice\voice_e3.bin`・`voice\voice_xs3l0.bin`・`voice\LICENSE.txt`が入ります。

## インストール

1. `tuinazookey-setup.exe`を実行してください
2. 入力方式の一覧に「Tuinazookey」が加わります。`Win+Space`で切り替えてください
3. すでに開いているアプリは、開き直すと新しい版になります

インストール先は`%LOCALAPPDATA%\TuinazooKey\app\<版>`です。32bitのアプリ用は`x86`の中に入ります。初めて入れる時だけ、入力方式をWindowsに登録するため管理者の確認が1回出ます。前の版 (Program Files) が入っていれば、その時に消します。

## 更新

常駐の本体が1日1回、GitHubのReleaseから新しい版を確かめ、見つかるとWindowsの通知で知らせます。ダウンロードは通知を押して「はい」を選ぶまで始まりません。設定のウィンドウを開いた時にも1日1回確かめます。設定の「詳細設定」＞「アプリ情報」の「更新を確認」からも確かめられます。見つかると変更点とダウンロードの大きさを見せて聞いてくるので、「はい」を選ぶと新しい版をダウンロードし、GitHubが添付に付けるSHA-256で中身を確かめてから、インストーラーを動かします。0.2.5からは、いま入っている版と同じファイル (zenzのモデルや辞書など) をダウンロードし直さず、変わったファイルだけを配布のzipから取ります。間の版を飛ばしても同じです。うまくいかない時は、zipを丸ごとダウンロードします。すでに開いているアプリは前のDLLのまま動き続け、開き直したアプリから新しい版になります。

Releaseの本文に`<!-- 更新の確認`から`-->`までの行を書くと、ページには出ずに確認の画面の変更点になります。無い時は本文の箇条書きを出します。0.1.1は`latest.tsv`で版を確かめるので、Releaseには`latest.tsv`も置きます。

0.1.0から移る場合は、Releaseの`tuinazookey-update.exe`を実行してください。配布の一式を落として入れ直すので、間の版を飛ばしても更新できます。管理者の確認は出ません。

## アンインストール

1. Windowsの「設定 → アプリ」で「TuinazooKey for Windows」を外してください
2. または`tuinazookey-setup.exe --uninstall`を実行してください

`%LOCALAPPDATA%\TuinazooKey\app`と`cache`を消します。設定と学習`%LOCALAPPDATA%\TuinazooKey\user`を消すかどうかは、その場で聞きます。

## 設定と学習の置き場所

`%LOCALAPPDATA%\TuinazooKey\user`に置きます。

- `settings.tsv`: 設定。1行に「キー TAB 値」
- `history.tsv`: 学習。選んだ候補と順位。学習を消すと`history.tsv.bak`に控えが残る
- `user_dict.tsv`: 登録した語。1行に「読み TAB 単語 TAB 品詞」
- `system_dict.tsv`: 読み込んだMicrosoft IMEのユーザー辞書
- `notes.txt`・`maki_history.tsv`・`emoji_recent.txt`・`顔文字.txt`: 付箋、巻物の知らせ、最近使った絵文字、自分の顔文字。前の版の`kaomoji.txt`も読みます
- `clips`: クリップボードの履歴のフォルダ。設定でオンにした時だけ使います
- `URLの書き換え.txt`: コピーしたURLを書き換える自分の規則。設定から開いた時にできます
- `custom_table.tsv`・`テキスト加工.tsv`: カスタム入力テーブル、テキスト加工の定義
- `postal.tsv`: 設定からダウンロードした郵便番号データ
- `settings_backup.tsv`・`user_dict_backup.tsv`: 設定のウィンドウの「書き出す」で作る写し

## 同梱物とライセンス

ソースコードはMIT Licenseです。`LICENSE`を見てください。

同梱するデータは次のとおりです。

- shuntelligence Open v2のエンジンとモデル: MIT
- zenz-v3.2-small (`zenz\ggml-model-Q5_K_M.gguf`、Keita Miwa (Miwa-Keita) 作): CC BY-SA 4.0、改変せず同梱
- 音声入力のエンジンとモデル: MIT (`voice\LICENSE.txt`)
- llama.cpp (b4846): MIT (`LICENSE-llama.cpp.txt`)
- KanjiVGの手書きの字形: CC BY-SA 3.0
- JMdictの英語の意味: CC BY-SA 4.0。類語は日本語WordNetとPrinceton WordNet
- 日本郵便の郵便番号データ: 日本郵便は著作権を主張しない
- TuinazooKey Mac版の配布物 (ローマ字の表、絵文字、ジャンル辞書、こつ、アイコン): 本家TuinazooKeyの配布物より

辞書`kkc_lex_clean.bin`と`kkc_variants_clean.tsv`は、独自の部分がMIT、mozc由来の部分がBSD-3-Clause・IPAdicライセンス・パブリックドメインです。詳細は`NOTICE.md`と`assets\LICENSE.txt`を見てください。

## 既知の制限

- ARM版のWindowsでは、変換の本体 (`tuinazookey-host.exe`) と音声入力 (`tuinazookey-voice.exe`) はx64のものがエミュレーションで動きます。本体に頼めない時にDLLの中で行う変換では、zenzを使いません
- ARM版のWindows10には対応していません
- 巻物とポモドーロの音は、Mac版の録音ではなくこのプログラムが作る音です
- 郵便番号データは、同梱した時点のものか設定からダウンロードしたものです。自動では更新しません
- 配布物に署名はしていません。更新はHTTPSとSHA-256で確かめていますが、配布元が乗っ取られた場合は防げません
- 0.1.0を`C:\Program Files\Tuinazookey`に入れたままの場合は、その写しが残ります。いまの版はそちらを使いません。要らなくなったら、Windowsの「設定 → アプリ」から古い方を消してください
