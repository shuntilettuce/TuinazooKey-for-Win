# Tuinazookey for Windows

Tuinazookey for Windowsは、macOSの日本語入力TuinazooKey (azooKey-Desktopの非公式フォーク)をTSFに移植した非公式版です。Mac版とazooKeyの公式とは関係ありません。

変換エンジンはMac版のzenzに代えてshuntelligence Open v2を使います。AI機能 (いい感じ変換・言い換え・続きを書く)を有効化した場合、選んだ文を設定した外部API (OpenAI・OpenCode Go)に送信します。

## 構造

- `tuinazookey.dll`: 各アプリが読み込むDLL
- `tuinazookey-host.exe`: 辞書・モデル・学習を持つ常駐の本体
- DLLと本体は名前付きパイプでつながります
- 本体に頼めない時はDLLの中で変換します
- 設定と学習は`%APPDATA%\TuinazookeyWin`に置きます

## インストール

1. Releaseの`tuinazookey-setup.exe`を実行してください
2. 管理者の確認が出たら「はい」を押してください
3. 入力方式の一覧に「Tuinazookey」が加わります。`Win+Space`などで切り替えてください

`C:\Program Files\Tuinazookey`に入ります。アンインストールと配布物の説明はDISTRIBUTION.mdをご覧ください。

## 動作環境

- Windows10/11の64ビット版
- 32ビットのアプリでも使えます

## ユーザーマニュアル

MANUAL.mdをご覧ください。

## ビルド

DEVELOP.mdの手順に従ってください。モデルと辞書はリポジトリに入っていません。Releaseから取って`assets`に置いてください。

```powershell
$env:CARGO_TARGET_DIR="$PWD\target"
cargo build --release -j 4
```

入力方式と本体だけを作る時は`cargo build -p tzk-tsf --release`、32ビットのアプリ用DLLは`cargo build -p tzk-tsf --release --target i686-pc-windows-msvc`です。

## ライセンス

MIT Licenseです。`LICENSE`をご覧ください。同梱データのライセンスは`NOTICE.md`にまとめました。

## 文書

- `MANUAL.md`: 使い方
- `DISTRIBUTION.md`: 配布物、インストール、更新、アンインストール、設定と学習の置き場所、既知の制限
- `DEVELOP.md`: 開発とビルド
- `ENGINE.md`: 変換エンジン
- `NOTICE.md`: 同梱物のライセンス
