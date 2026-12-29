# 同梱物のライセンス

Tuinazookey for Windowsは、macOSの日本語IME"TuinazooKey"の非公式Windows版です。表記は本家の使用許諾 (https://kisaragi-an.com/license.html) に合わせています。

配布物には、このファイルと`LICENSE`・`LICENSE-shuntelligence-engine.txt`・`LICENSE-llama.cpp.txt`・`assets\LICENSE.txt`・`NOTICE-KanjiVG.txt`・`NOTICE-dictionaries.txt`・`NOTICE-third-party.txt`・`NOTICE-gousei.txt`・`assets\voice\LICENSE.txt`を同梱しています。

## 本体

- Windows版のソースコード: MIT License (`LICENSE`、Copyright (c) 2026 shuntilettuce)。本家のソースは使わず、本家の動きに合わせて書いたものです
- 本家TuinazooKey: azooKey-Desktop・AzooKeyKanaKanjiConverter (MIT License、Copyright (c) 2025 Miwa Keita) を【鬼っ子ハンターついなちゃん】プロジェクトが改変したものです。TuinazooKeyプロジェクトによる変更部分はMIT License、作者は如月ついな（with 大辺璃 紗季）です。許諾表記の全文は`NOTICE-third-party.txt`にあります
- 変換にはshuntelligence Open v2に加え、zenz-v3.2-small (`assets\zenz\ggml-model-Q5_K_M.gguf`、Keita Miwa (Miwa-Keita) 作、https://huggingface.co/Miwa-Keita/zenz-v3.2-small-gguf、CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/)) を改変せず同梱しています
- llama.cpp (b4846、Copyright (c) 2023-2024 The ggml authors、https://github.com/ggml-org/llama.cpp) をMIT Licenseで同梱しています。全文は`LICENSE-llama.cpp.txt`に配置しています
- 音声入力の聞き取りには、shunti IME (https://github.com/shuntilettuce/Japanese-IME-for-HarmonyOS-next) の音声入力のエンジンとモデルを同梱しています (MIT License、Copyright (c) 2026 shuntilettuce)。本家はmacOSの音声認識を使っており、本家の部品は含みません

## キャラクター・マーク

「ついなちゃん」は合同会社如月庵の登録商標 (登録第6656086号) です。キャラクターとマーク (アプリと入力モードのアイコン、巻物の絵、こつの文言など) は【鬼っ子ハンターついなちゃん】プロジェクト (合同会社如月庵) の著作物で、MIT Licenseの対象外です。許可なく利用・改変・再配布することはできません。

## ソースに含むもの

| 物 | 出どころ | ライセンス |
|-|-|-|
| `crates/kkc/engine` (shuntelligenceエンジン) | shuntilettuce | MIT (`crates/kkc/engine/LICENSE`) |
| `crates/voice/engine` (音声入力のエンジン)・`crates/voice/data/hear_ops.tsv` (聞き間違えやすい音の組) | shuntilettuce | MIT (`crates/voice/engine/LICENSE`) |
| `crates/zenz/llama.cpp` (llama.cpp b4846) | ggml-org、Copyright (c) 2023-2024 The ggml authors (https://github.com/ggml-org/llama.cpp) | MIT (`crates/zenz/llama.cpp/LICENSE`、配布物では`LICENSE-llama.cpp.txt`) |
| `crates/tsf/data/kanjivg.tsv` (手書きの字形) | KanjiVG、Copyright (c) Ulrich Apel | CC BY-SA 3.0。このファイルもCC BY-SA 3.0で配ります (`NOTICE-KanjiVG.txt`) |
| `data/tuinazookey_english.tsv` (英語の意味) | 本家TuinazooKeyより。元はJMdict (EDRDG)・Princeton WordNet 3.0 (Copyright (c) Princeton University) | CC BY-SA 4.0・WordNet License (`NOTICE-dictionaries.txt`) |
| `data/tuinazookey_meanings.tsv` (意味パネルの語義) | ウィクショナリー日本語版 (Wiktextractで抽出)・ウィキペディア日本語版の記事冒頭 (Kiwixのmini版) | CC BY-SA 4.0。このファイルもCC BY-SA 4.0での配布。意味パネルには「出典：ウィクショナリー日本語版（CC BY-SA 4.0）」「出典：ウィキペディア日本語版（CC BY-SA 4.0）」と表記 (`NOTICE-dictionaries.txt`) |
| `data/tuinazookey_synonyms.tsv` (類語) | 本家TuinazooKeyより。元は日本語WordNet (NICT、Francis Bondほか) | 日本語WordNetライセンス (`NOTICE-dictionaries.txt`)。広告や宣伝にNICTの名を使いません |
| `data/tuinazookey_emoji*.tsv` (絵文字) | 本家TuinazooKeyより。元はUnicodeの絵文字データ (emoji-test.txt)・CLDRの日本語注釈 | Unicode License V3 (`NOTICE-third-party.txt`) |
| `data/tuinazookey_literature.tsv` (ジャンル辞書の文学) | 青空文庫「公開中 作家別作品一覧：全て 拡張版」書誌CSV (https://www.aozora.gr.jp/) | CC BY 4.0 (https://creativecommons.org/licenses/by/4.0/deed.ja)。本家TuinazooKeyが書誌CSVを加工したもの (著者の役割を持つ人物に絞り、ほかのジャンル辞書と重なる20件を除外)。Windows版では変更していません |
| `data/tuinazookey_gousei.tsv` (ジャンル辞書の合成音声、1,679語) | 本家TuinazooKeyの合成音声辞書。合成音声辞書プロジェクト、©【鬼っ子ハンターついなちゃん】プロジェクト。Special thanks：Apple-cat 様、えそらび 様、あやかわ豊香🌸 様、ゆきニキ 様、右魔ライト 様、うどんの切れ端 様、飛行式のてぃー 様、VOCALOMAKETS 様、株式会社エーアイ 様、元就（緋惺公式） 様、kenchan（和音マコ配布代行） 様、社畜あしえくん（葦江音綺公式） 様、ANDERSONTART（樋辻澪公式） 様。単語募集ページ：https://kisaragi-an.com/gousei-jisho.html | 単語データはCC BY 4.0 (クレジット表記：合成音声辞書プロジェクト)、ライセンス本文は https://creativecommons.org/licenses/by/4.0/deed.ja 。Windows版では変更していません。収録したキャラクター名・ソフトウェア名・製品名などは各権利者の商標または登録商標です。権利表記は単語募集ページのとおりで、全文を`NOTICE-gousei.txt`に転記しています |
| `data/tuinazookey_tuina.tsv`・`data/tuinazookey_housoushi.tsv`・`data/tuinazookey_anthropology.tsv` (ジャンル辞書のついなちゃん・方相氏／追儺式／節分・文化人類学) | 本家TuinazooKeyのジャンル辞書 | 作者の許可による。ついなちゃん辞書のキャラクターに関わる語は、上のとおりMITの対象外です |
| `data/tuinazookey_yokai.tsv` (ジャンル辞書の妖怪、2,753語) | 本家TuinazooKeyより。妖怪辞書の出典の一つは、国際日本文化研究センター「怪異・妖怪伝承データベース」です。 (https://www.nichibun.ac.jp/YoukaiDB/) | 本家の作者が同センターから収録の許可を得たもので、Windows版では作者の許可を得て使用しています。変更していません |
| `data/fonts/YuJishi-Regular.ttf` (書き初めの勇獅子の筆) | 勇獅子、Copyright 2025 Rwi/@rwiiug (https://r-wings.wixsite.com/home) | SIL Open Font License 1.1 (`data/fonts/OFL-YuJishi.txt`)。変更していません |
| `data/fonts/YujiSyuku-Regular.ttf` (書き初めの凛とした筆) | Yuji Syuku、Copyright 2021 The Yuji Project Authors (https://github.com/Kinutafontfactory/Yuji) | SIL Open Font License 1.1 (`data/fonts/OFL-YujiSyuku.txt`)。変更していません |
| `data/fonts/kouzan-mouhitsu.ttf` (書き初めの衡山の筆) | 衡山毛筆フォント、揮毫：青柳衡山 (https://opentype.jp/kouzanmouhitufont.htm) | 著作権放棄のフリーフォント。商用利用・収録・再配布は自由とされています (`data/fonts/kouzan-mouhitsu-license.txt`)。変更していません |
| `data/tuinazookey_postal.tsv` (郵便番号) | 本家TuinazooKeyより。元は日本郵便の郵便番号データ (https://www.post.japanpost.jp/zipcode/download.html) | 日本郵便は郵便番号データの著作権を主張しないとしています |
| `crates/core/data/romaji_tables.tsv`・`crates/core/data/tuinazik_pack.tsv`・`data/tuinazookey_tips*.txt`・`data/tuinazookey_kaomoji.tsv`・`data/tuinazookey_letters.tsv`・`data/tuinazookey_proofread.tsv`・`data/tuinazookey_variants.tsv`・`crates/tsf/res` (ローマ字の表・こつ・顔文字・英字・校正・異体字の表・アイコンと絵) | 本家TuinazooKey (作者の許可を得て使用) | TuinazooKeyプロジェクトの変更部分としてMIT License。キャラクター・マークは上のとおりMITの対象外 |
| Rustのクレート`windows`ほか (windows-rs) | Microsoft | MIT (`NOTICE-third-party.txt`) |
本家のジャンル辞書のうち、民俗学は同梱していません。

## Releaseに添付するもの (リポジトリには入れない)

| 物 | ライセンス |
|-|-|
| 変換モデル`shuntelligence-open-*.bin` | MIT |
| 音声入力のモデル`voice/voice_e3.bin`・`voice/voice_xs3l0.bin` | MIT (`assets\voice\LICENSE.txt`)。ReazonSpeech v2で学習しました (日本の著作権法第30条の4)。元の音声と書き起こしは含みません |
| 変換モデル`zenz/ggml-model-Q5_K_M.gguf` (zenz-v3.2-small) | CC BY-SA 4.0 (Keita Miwa (Miwa-Keita)、https://huggingface.co/Miwa-Keita/zenz-v3.2-small-gguf)。改変していません |
| 辞書`kkc_lex_clean.bin`・`kkc_variants_clean.tsv` | 独自部はMIT。mozc由来の部分はBSD-3-Clause・IPAdicライセンス・パブリックドメイン (添付の`assets\LICENSE.txt`) |

## 無保証

本家の使用許諾と同じく、Tuinazookey for Windowsは無保証です。使ったことで生じた損害 (データの消失を含む) について、法律が許す範囲で責任を負いません。こまめな保存を。
