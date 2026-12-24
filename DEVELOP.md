# 開発の手引き

## 構成

Rustのワークスペースです。道具も試験の手順もRustで書きます。試験のアプリだけは本物のWPFのTextBoxを使うためC#です。

| クレート | 中身 |
|-|-|
| `crates/tsf` | 入力方式の本体 (`tuinazookey.dll`)と常駐の本体`tuinazookey-host.exe` (`src/host.rs`、`src/bin/tuinazookey-host.rs`)。TSFのテキストサービス、言語バー、候補ウィンドウ、道具のウィンドウ |
| `crates/core` | Windowsに依らない部分: 打鍵とかな、変換の状態、学習、候補の組み立て、計算・日付・校正・意味・プリセット。本体とDLLのやりとりの形は`wire.rs` |
| `crates/kkc` | 変換エンジンshuntelligence Open v2 (C++)の組み込み。ENGINE.mdを見る |
| `crates/voice` | 音声入力の聞き取り (`tuinazookey-voice.exe`)。shunti IMEの音声入力のエンジン (C++) の組み込み、マイクの録音、話し声の区切り |
| `crates/setup` | インストールとアンインストールのプログラム (`tuinazookey-setup.exe`) |
| `crates/xtask` | ビルドの後の作業と試験 |

`crates/tsf/src`の主なファイル:

- `service.rs`: テキストサービス。キーの判断 (`decide`)、未確定の文の編集、道具のウィンドウを開く
- `commands.rs`: 入力メニューの項目とCtrl+Shiftのショートカットを名前で動かす
- `shared.rs`: エンジン・データ・学習をプロセスで共有する。設定から変換の設定 (`config`)を作る
- `ipc.rs`: 名前付きパイプ
- `session.rs`: 変換を本体に頼む窓口。頼めない時はこのプロセスで変換
- `host.rs`: 常駐の本体 (`tuinazookey-host.exe`)
- `hearing.rs`: 本体の側の音声入力。`tuinazookey-voice.exe`を起動し、聞き取った語を受け取る。`service/voice.rs`: アプリの側の音声入力。キーの長押し、未確定の文への表示
- `settings.rs`: 設定ファイルの読み書き。ほかのアプリで変えた設定も300msごとに見て読み直す
- `candwin.rs`: 候補ウィンドウ (層のウィンドウにDirect2D)。`panel.rs`: 意味パネルと知らせ。`attrs.rs`: 未確定の文の下線
- `ui.rs`: 道具のウィンドウが共通に使う描き方 (筆・字の形・普通のウィンドウ・浮きウィンドウ・当たり判定・試験の絵)
- 道具のウィンドウ: `prefs.rs`設定、`maki.rs`巻物、`pomodoro.rs`、`toranomaki.rs`虎の巻、`tips.rs`こつ、`canvas.rs`手書き、`notes.rs`付箋、`dictui.rs`単語の登録、`emojipick.rs`絵文字、`textproc.rs`テキスト加工、`tableui.rs`カスタム入力テーブル、`aipanel.rs`言い換えと続き、`modeind.rs`入力モードの印、`toast.rs`知らせの札
- `ai.rs`: 外部APIとのやりとり。`sound.rs`: 音。`recognize.rs`: 手書きの字の照合。`postal.rs`: 郵便番号
- `langbar.rs`: 言語バーのアイコンとメニュー

ウィンドウの作り方は2種:

- 浮きウィンドウ (候補ウィンドウ・巻物・ポモドーロ・虎の巻・手書き・絵文字・テキスト加工・言い換え・意味パネル・知らせの札・入力モードの印): `WS_EX_NOACTIVATE`の層のウィンドウ。フォーカスを取らないので、打っている文書はフォーカスを持ったまま。字は`insert_text`でTSFの編集として入れる
- 普通のウィンドウ (設定・付箋・単語の登録・カスタム入力テーブル): 題名つき。字を打つ欄はWindowsのEDITで、周りをDirect2Dで描く

## ビルド

`assets/` (変換モデルと辞書)はリポジトリにありません。GitHubのReleaseから取ってきてリポジトリ直下の`assets/`に置きます。

```powershell
$env:CARGO_TARGET_DIR="$PWD\target"
cargo build -p tzk-tsf --release
```

32bitのアプリ用は`--target i686-pc-windows-msvc`、ARM版のアプリ用は`--target aarch64-pc-windows-msvc --lib`を足します。`xtask package`は3つとも作るので、先に次の2つを用意してください。

- `rustup target add i686-pc-windows-msvc aarch64-pc-windows-msvc`
- Visual StudioのC++のツールのうち、ARM64とARM64ECのもの

## ARM版のWindows

ARM版のWindowsでは、ARM64のアプリとx64のアプリが同じ64bitの登録を見ます。登録できるDLLは1つなので、`tuinazookey_arm64x.dll` (ARM64X) を登録します。中身は無く、ARM64のアプリからの呼び出しは`tuinazookey_arm64.dll`へ、x64のアプリからは`tuinazookey.dll`へつなぎます。32bitのアプリはx64のPCと同じ`x86\tuinazookey.dll`です。どれを登録するかは`tzk_install::dll64_in`がPCの種類を見て決めます。

- 本体・インストーラー・更新の道具はx64のものだけを配り、ARMではエミュレーションで動かします
- llama.cppはMSVCでARM64向けにビルドできないので、`crates/zenz`はARM64では中身の無い`none.rs`になります
- 開発のPCがx64の時は動かして試せません。`.github/workflows/package-test.yml`がGitHubのARMとx64の試験機で配布の一式を入れ、`tests/package.ps1`で登録・読み込み・入力・削除まで確かめます。前の版からの更新は`tests/update.ps1`で確かめます

## xtask

`cargo build -p xtask --release`の後、`target\release\xtask.exe <命令>`。

| 命令 | すること |
|-|-|
| `deploy-dev` | 作ったDLLと本体を`dist`に写し、この利用者(HKCU)の登録をそこへ向ける。使用中のDLLは名前を変えてよける。HKCUの登録はHKLMより優先されるので、インストールした版に戻す時は`tuinazookey-setup.exe`を実行する (開発用の登録を消す) |
| `test-ui <台本>` | 見えないデスクトップで試験のアプリを動かし、台本どおりに打って確かめる。使っている人のフォーカスを取らない |
| `png <bmp>…` | 試験の絵(BMP)をPNGにする |
| `package` | `dist\package`に配布物を作る(64/32bitとARMのDLL、インストールのプログラム、本体、assets、data、文書) |
| `icons` | `crates\tsf\res\mac`のMac版の絵から、アイコン (`crates\tsf\res\*.ico`)と埋め込み用の絵を作る |
| `mac-assets <Resources> <出力>` | Mac版の`.app\Contents\Resources`から、icns・tiff・Assets.car (LZFSEとdeepmap2)の絵をPNGで取り出す。deepmap2の読み方はcarfile-go (MIT)に倣った |
| `import-tables` | Mac版の文字列からローマ字の表を取り出し、`crates\core\data\romaji_tables.tsv`に書く |
| `strings`・`tables` | Mac版の中身を調べる |
| `asm-refs <逆アセンブル> <lo> <hi>` | llvm-objdumpのx86-64の逆アセンブルから、rip相対で[lo, hi)を指す命令を探す。Mac版の音の作り方を読むのに使った |
| `asm-dump <逆アセンブル> <Mach-O> <部分の先頭> <from> <to>` | 逆アセンブルの一部を出し、rip相対の先の定数(f64など)を書き足す |
| `asm-annot <逆アセンブル> <Mach-O> <部分の先頭> <出力>` | 逆アセンブルの一部に、rip相対の先の定数を注記する |
| `crop`・`pix`・`hline`・`vline` | Mac版の絵を調べる小さな道具 |

音を聞いて確かめるには、`TZK_SOUND_DIR=<場所>`を付けて`cargo test --release -p tzk-tsf sound`を走らせます。8つの音がWAVで書き出されます。

## 試験

- 単体: `cargo test --release -p tzk-install -p tzk-core -p tzk-tsf`
- 画面: `xtask test-ui basic.txt` (台本は`tests\*.txt`)。台本の命令:
  - `type 文字`、`key [shift+][ctrl+][alt+]名前`、`keyrepeat [修飾+]名前` (押しっぱなしの繰り返し)、`expect 期待する文`、`show`、`clear`、`settext`、`selectall`、`wait ミリ秒`
  - `set キー 値`: 設定を変える。特別なキー: `preset!`・`table!`・`picker!`・`cand!` (候補のクリック)・`prefs!` (設定のウィンドウ)・`tool!` (道具のウィンドウ)
- 環境変数`TZK_SNAP_DIR`を付けると、ウィンドウを画面の外に出し、描くたびに絵をBMPで書き出す。普通のウィンドウの絵には子のEDITは写らない
- 環境変数`TZK_SOFT_DRAW`を付けると、GPUの無いPCと同じくCPUで描く。閉じる時に落ちないかは、台本の最後の`exit=`で見る (0以外は異常終了)
- 試験ごとに`TZK_USER_DIR`で設定と学習を別の場所にする
- 試すDLLは`dist\tuinazookey.dll`。環境変数`TZK_DLL`で、登録してあるDLL (インストール後の`%LOCALAPPDATA%\TuinazooKey\app\<版>\tuinazookey.dll`など)を指せる。登録していないDLLを渡すと、TSFは登録先のDLLを使うので台本は空振りする

- 台本の`# 声: 文`の行は、Windowsの日本語の読み上げで文をWAVにし、マイクの代わりに聞かせる (`TZK_VOICE_WAV`)。日本語の声が無いPCでは台本を飛ばす
- 音声入力の精度は`tuinazookey-voice.exe --wav assets <キャッシュ> <wav>…`で確かめる。優先する語は環境変数`TZK_VOICE_WORDS`の表 (読み TAB 表記) で渡す

記録は`%TEMP%\tuinazookey.log`です。panicも場所と中身をここに書きます。

## インストーラ

`tuinazookey-setup.exe`は利用者の権限で動きます。入力方式の登録がPCに無い時 (初めてのインストールなど) だけ、管理者の確認が1回出ます。

1. 一式を`%LOCALAPPDATA%\TuinazooKey\app\<版>`に写す (前の版と同じファイルはハードリンクで済ませる)
2. 旧`%APPDATA%\TuinazookeyWin`の設定と学習を`%LOCALAPPDATA%\TuinazooKey\user`に写す
3. HKCUのCOM (CLSID) を64bitと32bitのDLLへ向け、`InstallLayoutOrTip`で入力方式の一覧に加える
4. アンインストールの項目をHKCUに書く

版を上げるときは`app\<版>`を足してCLSIDを向け直すだけなので、実行中のアプリは止まりません。古い版は2つまで残し、それより前は消します。

PC全体の登録(HKLM)は、最初に入れた版のフォルダを指したまま変わりません。Windowsの「設定」や管理者で動くアプリはそこからDLLを読むので、そのフォルダは消さずに今の版の中身にそろえます。更新の時と、変換プロセスが起動して20秒後に行います。

更新の後も、開いたままのアプリは前の版のDLLで動き続けます。今の版の変換プロセスは、前の版のパイプの名前でも待ち、前の版の形で答えます。インストーラーと更新プログラムは、最後に変換プロセスを今の版に入れ替えます。

- やりとりの形を変えたら`wire.rs`の`PROTO`を上げ、配布した版の形を`SPOKEN`に残す
- 版を上げたら、上げる前の版を`ipc.rs`の`OLD_VERSIONS`に足す (足し忘れは単体の試験で分かる)
- 前の版の変換プロセスが動いている間は、終わるまで待ってから名前を引き継ぐ。その間は変換プロセスが2つになり、巻物は後から出した方だけを残す

`--uninstall`で外します。`--quiet`で確認を出しません。記録は`%TEMP%\tuinazookey-setup.log`です。

## 更新の配布物

リリースは版ごとに1つだけ。添付は3つ。

1. `tuinazookey-v<版>-win64.zip` … 人が入れる一式。どの版からの更新もこれを使う
2. `latest.tsv` … 更新の表。1のzipと、その中の全部のファイルのSHA-256。0.2.5からの更新は、これといま入っている版を比べて、変わったファイルだけをzipから取る (`crates/install/src/partial.rs`)。0.1.1の自動更新と`tuinazookey-update.exe`も読む。zipを差し替えた時は、必ずこれも作り直して差し替える (合わないと、更新はzipを丸ごと落とす)。`version`・`base`・`page`・`zip`・`zipsize`・`zipsha`・`note`・`file`の行
3. `tuinazookey-update.exe` … 0.1.0のように自動更新を持たない版から移る道具。毎回添付する

手順 (版を x.y.z にする時):

1. 8つの`Cargo.toml`と`crates/setup/setup.rc`・`crates/tsf/res/tuinazookey.rc`の版を上げる
2. `cargo build --release` → `xtask package`
3. `dist\package` に入って `C:\Windows\System32\tar.exe -a -c -f ..\tuinazookey-v<版>-win64.zip *`。`-C dist\package .` で作ると中の名前が `./` で始まり、エクスプローラーの展開が「無効です」と言って開けない (0.2.1で起きた)
   - Git Bashの`tar.exe`はGNU tarで、`-a`でもzipを作らずtarになる。必ずWindowsのtar.exeを使う
4. `xtask manifest release-notes\<版>-loop.txt <zip>`
   - 添付する前に `xtask release-check dist\tuinazookey-v<版>-win64.zip` を通す。初めての人の手順そのまま (エクスプローラーの仕組みで展開→展開したフォルダのsetup→入った版で打って変換・確定) を試す。通らなければ出さない
   - latest.tsvができる。0.2.3までは1つ前の版との差分のzip (`tzk-delta-<版>.zip`) を作って表から指していたが、版を飛ばした人の更新が「LICENSE が更新用のファイルにありません」で失敗したのでやめた
5. リリースに3つを添付する。Latestにする
   - 添付した後に `xtask release-check v<版>-win` を通す。Releaseから実際に落として同じ手順を試す。終わったら `xtask deploy-dev` で開発中の版に戻す
6. 本文は利用者が書く。勝手に書き換えない

0.2.0からのアプリはReleaseの一覧 (api.github.com) から最新の版を探し、一式のzipを落としてsetupを起動する (0.2.5からは変わったファイルだけを取る)。0.1.1と`tuinazookey-update.exe`は`releases/latest/download/latest.tsv`を読む。`TZK_UPDATE_URL`を付けると、その場所から読ませられる (試験用)。

### 2026-12-13 に落ち着いた形

- 版: 0.1.1 (`v0.1.1-win`)。中身は`5684f9d`
- 添付: 一式・差分・latest.tsv・update.exeの4つ。0.1.0→0.1.1の差分は6.5MB
- 置き場所: `%LOCALAPPDATA%\TuinazooKey\app\<版>`。登録はHKCUのCLSID (64bitと`WOW6432Node`)
- 0.1.0のProgram Filesは版のフォルダを持たないので、版を0.0.0とみなして必ず更新させる
- Program Filesからはハードリンクを作れないので、写しに切り替える
- 使用中のDLLは名前を変えて退けてから写す (同じ版の入れ直しができる)

