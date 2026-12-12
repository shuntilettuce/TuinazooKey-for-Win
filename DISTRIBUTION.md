# Tuinazookey for Windows 配布物

Tuinazookey for Windowsは、macOSの日本語入力azooKey-Desktopの非公式フォークTuinazooKeyをWindowsの入力方式(TSF)に移植した非公式版です。azooKeyとTuinazooKeyの公式とは関係ありません。変換エンジンはshuntelligence Open v2で、Mac版のzenzは使いません。

## 配布物

`tuinazookey-setup.exe`と、その横に置く次のファイルです。

- `tuinazookey.dll`: 64bitのアプリ用DLL
- `x86\tuinazookey.dll`: 32bitのアプリ用DLL
- `tuinazookey-host.exe`: 辞書・モデル・学習を持つ常駐の本体
- `assets`: 変換モデル、辞書、表記ゆれ、ライセンス
- `data`と文書: 同梱データ、`MANUAL.md`、`NOTICE-KanjiVG.txt`、`LICENSE-shuntelligence-engine.txt`

`assets`には`shuntelligence-open-S9.bin`、`shuntelligence-open-PureXS2.bin`、`kkc_lex_clean.bin`、`kkc_variants_clean.tsv`、`LICENSE.txt`が入ります。

## インストール

1. `tuinazookey-setup.exe`を実行してください
2. 管理者の確認が出たら「はい」を押してください
3. 入力方式の一覧に「Tuinazookey」が加わります。`Win+Space`で切り替えてください
4. すでに開いているアプリは、開き直すと新しい版になります

インストール先は`C:\Program Files\Tuinazookey`です。32bitのアプリ用は`x86`の中に入ります。

## 更新

1. 新しい版の`tuinazookey-setup.exe`を実行してください
2. すでに開いているアプリを開き直してください

セットアップは常駐の本体`tuinazookey-host.exe`を止めてから、DLL・本体・`assets`・`data`・文書を置き換えます。先に旧版を外す必要はありません。設定と学習は`%APPDATA%\TuinazookeyWin`に残ります。

## アンインストール

1. Windowsの「設定 → アプリ」で「Tuinazookey 日本語入力」を外してください
2. または`tuinazookey-setup.exe --uninstall`を実行してください

`C:\Program Files\Tuinazookey`を消します。設定と学習`%APPDATA%\TuinazookeyWin`は残ります。残った設定と学習も消す時は、アプリを閉じてからそのフォルダを消します。セットアップはこのフォルダを消しません。

## 設定と学習の置き場所

`%APPDATA%\TuinazookeyWin`に置きます。

- `settings.tsv`: 設定。1行に「キー TAB 値」
- `history.tsv`: 学習。選んだ候補と順位。学習を消すと`history.tsv.bak`に控えが残る
- `user_dict.tsv`: 登録した語。1行に「読み TAB 単語 TAB 品詞」
- `system_dict.tsv`: 読み込んだMicrosoft IMEのユーザー辞書
- `notes.txt`・`maki_history.tsv`・`emoji_recent.txt`・`顔文字.txt`: 付箋、巻物の知らせ、最近使った絵文字、自分の顔文字。前の版の`kaomoji.txt`も読みます
- `custom_table.tsv`・`テキスト加工.tsv`: カスタム入力テーブル、テキスト加工の定義
- `postal.tsv`: 設定からダウンロードした郵便番号データ
- `settings_backup.tsv`・`user_dict_backup.tsv`: 設定のウィンドウの「書き出す」で作る写し

## 同梱物とライセンス

ソースコードはMIT Licenseです。`LICENSE`を見てください。

同梱するデータは次のとおりです。

- shuntelligence Open v2のエンジンとモデル: MIT
- KanjiVGの手書きの字形: CC BY-SA 3.0
- JMdictの英語の意味: CC BY-SA 4.0。類語は日本語WordNetとPrinceton WordNet
- 日本郵便の郵便番号データ: 日本郵便は著作権を主張しない
- TuinazooKey Mac版の配布物 (ローマ字の表、絵文字、ジャンル辞書、こつ、アイコン): 本家TuinazooKeyの配布物より

辞書`kkc_lex_clean.bin`と`kkc_variants_clean.tsv`は、独自の部分がMIT、mozc由来の部分がBSD-3-Clause・IPAdicライセンス・パブリックドメインです。詳細は`NOTICE.md`と`assets\LICENSE.txt`を見てください。

## 既知の制限

- 巻物とポモドーロの音は、Mac版の録音ではなくこのプログラムが作る音です
- 郵便番号データは、同梱した時点のものか設定からダウンロードしたものです。自動では更新しません
