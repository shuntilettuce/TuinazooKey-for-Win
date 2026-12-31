# Tuinazookey for Windows

Tuinazookey for Windowsは、macOSの日本語入力TuinazooKey (azooKey-Desktopの非公式フォーク)をTSFに移植したIMEです。Mac版とazooKeyの公式とは無関係の非公式版となります。

変換にはshuntelligence Open v2とMac版と同じzenzモデル (zenz-v3.2-small) を使います。shuntelligenceが候補を作り、zenzが候補を選び直します。zenzを使わない時は、設定の「Windows設定」の「変換モデル」でshuntelligenceを選びます。AI機能 (いい感じ変換・言い換え・続きを書く)を有効化した場合、選んだ文を設定した外部APIまたはローカルLLMに送信します。

## 構造

- `tuinazookey.dll`: 各アプリが読み込むDLL (ARM版のアプリには`tuinazookey_arm64.dll`)
- `tuinazookey-host.exe`: 辞書・モデル・学習を持つ常駐の本体
- `tuinazookey-voice.exe`: 音声入力の聞き取り。使う時だけ本体が起動する
- DLLと本体は名前付きパイプで接続
- 本体に頼めない時はDLLの中で変換
- 設定と学習は`%LOCALAPPDATA%\TuinazooKey\user`に

## 導入

1. [Release](https://github.com/shuntilettuce/TuinazooKey-for-Win/releases/latest)の`tuinazookey-v<版>-win64.zip`だけを落とす
2. zipを右クリックして「すべて展開」する
3. 展開したフォルダの中の`tuinazookey-setup.exe`を実行する
4. 入力方式の一覧に「Tuinazookey」が加わる。`Win+Space`などで切り替える

zipを展開せずに中の`tuinazookey-setup.exe`を開くと入りません。Releaseのほかの添付 (`tuinazookey-update.exe`・`latest.tsv`) は前の版からの更新に使う物で、初めて入れる時は要りません。

`%LOCALAPPDATA%\TuinazooKey\app\<版>`にインストールされます。初めてインストールする時のみ、管理者の確認が1回出ます。

## 更新

1日1回、新しい版を確かめ、見つかるとWindowsの通知で知らせます。通知を押すか設定のウィンドウを開くと「最新版（v0.2.9）がリリースされています」と聞いてくるので、「はい」を選ぶとその場で入ります。管理者の確認は出ません。設定の「詳細設定」＞「アプリ情報」の「更新を確認」から手で確かめることもできます。0.2.5からは、変わったファイルだけをダウンロードします。

0.1.0から更新する場合は、Releaseの`tuinazookey-update.exe`を実行してください。配布の一式をダウンロードして入れ直します。

## 動作環境

- Windows10/11の64bit版 (x64)
- ARM版のWindows11
- 32bitのアプリでも使用可能

どのPCでも落とすzipは同じです。ファイル名は`win64`ですが、ARM版のWindows11にも入ります。インストーラーがPCに合うDLLを選びます。

## ユーザーマニュアル

MANUAL.mdを参照ください。

## ビルド

DEVELOP.mdの手順に従ってください。モデルと辞書はリポジトリに入っていないため、Releaseから取って`assets`に配置してください。

```powershell
$env:CARGO_TARGET_DIR="$PWD\target"
cargo build --release -j 4
```

入力方式と本体だけを作る時は`cargo build -p tzk-tsf --release`。32bitのアプリ用DLLは`cargo build -p tzk-tsf --release --target i686-pc-windows-msvc`。

## ライセンス

MIT License。`LICENSE`を参照。本家TuinazooKey (作者 如月ついな（with 大辺璃 紗季）) とazooKey-Desktop (Copyright (c) 2025 Miwa Keita) の許諾表記、「ついなちゃん」のキャラクター・マークの扱い (MITの対象外)、同梱データのライセンスは`NOTICE.md`に記載しています。

## 文書

- `MANUAL.md`: 使い方
- `DISTRIBUTION.md`: 配布物、導入、更新、アンインストール、設定と学習の置き場所、既知の制限
- `DEVELOP.md`: 開発とビルド
- `ENGINE.md`: 変換エンジン
- `NOTICE.md`: 同梱物のライセンス
