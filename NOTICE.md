# 同梱物のライセンス

このリポジトリのソースコードはMIT License (`LICENSE`)です。
Tuinazookey for Windowsは、azooKey-Desktop (MIT License)の非公式フォークTuinazooKeyの非公式Windows版です。azooKey-Desktopの許諾表記は`NOTICE-third-party.txt`にあります。

配布物には、このファイルと`NOTICE-KanjiVG.txt`・`NOTICE-dictionaries.txt`・`NOTICE-third-party.txt`を入れます。

## ソースに含むもの

| 物 | 出どころ | ライセンス |
|-|-|-|
| `crates/kkc/engine` (shuntelligenceエンジン) | shuntilettuce | MIT (`crates/kkc/engine/LICENSE`) |
| `crates/tsf/data/kanjivg.tsv` (手書きの字形) | KanjiVG、Ulrich Apelほか | CC BY-SA 3.0 (`NOTICE-KanjiVG.txt`) |
| `data/tuinazookey_english.tsv` (英語の意味) | JMdict (EDRDG)・Princeton WordNet 3.0 | CC BY-SA 4.0・WordNet License (`NOTICE-dictionaries.txt`) |
| `data/tuinazookey_meanings.tsv` (意味パネルの語義) | Wiktionary日本語版 (Wiktextractで抽出)・Wikipedia日本語版の記事冒頭 (Kiwixのmini版) | CC BY-SA 4.0 (`NOTICE-dictionaries.txt`) |
| `data/tuinazookey_synonyms.tsv` (類語) | 日本語WordNet (NICT、Francis Bondほか) | 日本語WordNetライセンス (`NOTICE-dictionaries.txt`) |
| `data/tuinazookey_emoji*.tsv` (絵文字) | Unicodeの絵文字データ・CLDRの注釈 | Unicode License V3 (`NOTICE-third-party.txt`) |
| Rustのクレート`windows`ほか (windows-rs) | Microsoft | MIT (`NOTICE-third-party.txt`) |
| `data/tuinazookey_postal.tsv` (郵便番号) | 日本郵便の郵便番号データ | 日本郵便は著作権を主張しない |
| `crates/core/data/romaji_tables.tsv`・`data/tuinazookey_*`・`crates/tsf/res` (ローマ字の表・ジャンル辞書・こつ・アイコンなど) | 本家TuinazooKey | 本家TuinazooKeyの配布物より |

## Releaseに添付するもの (リポジトリには入れない)

| 物 | ライセンス |
|-|-|
| 変換モデル`shuntelligence-open-*.bin` | MIT |
| 辞書`kkc_lex_clean.bin`・`kkc_variants_clean.tsv` | 独自部はMIT。mozc由来の部分はBSD-3-Clause・IPAdicライセンス・パブリックドメイン (添付の`LICENSE.txt`) |
