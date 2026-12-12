# 同梱物のライセンス

このリポジトリのソースコードはMIT License (`LICENSE`)です。
Tuinazookey for Windowsは、azooKey-Desktop (MIT License)の非公式フォークTuinazooKeyの非公式Windows版です。

## ソースに含むもの

| 物 | 出どころ | ライセンス |
|-|-|-|
| `crates/kkc/engine` (shuntelligenceエンジン) | shuntilettuce | MIT (`crates/kkc/engine/LICENSE`) |
| `crates/tsf/data/kanjivg.tsv` (手書きの字形) | KanjiVG、Ulrich Apelほか | CC BY-SA 3.0 (`crates/tsf/data/NOTICE.txt`) |
| `data/tuinazookey_english.tsv` (英語の意味) | JMdict (EDRDG) | CC BY-SA 4.0 |
| `data/tuinazookey_synonyms.tsv` (類語) | 日本語WordNet (NICT)・Princeton WordNet | 日本語WordNetライセンス・WordNet License |
| `data/tuinazookey_emoji*.tsv` (絵文字) | Unicodeの絵文字データ・CLDRの注釈 | Unicode License |
| `data/tuinazookey_postal.tsv` (郵便番号) | 日本郵便の郵便番号データ | 日本郵便は著作権を主張しない |
| `crates/core/data/romaji_tables.tsv`・`data/tuinazookey_*`・`crates/tsf/res` (ローマ字の表・ジャンル辞書・こつ・アイコンなど) | 本家TuinazooKey | 本家TuinazooKeyの配布物より |

## Releaseに添付するもの (リポジトリには入れない)

| 物 | ライセンス |
|-|-|
| 変換モデル`shuntelligence-open-*.bin` | MIT |
| 辞書`kkc_lex_clean.bin`・`kkc_variants_clean.tsv` | 独自部はMIT。mozc由来の部分はBSD-3-Clause・IPAdicライセンス・パブリックドメイン (添付の`LICENSE.txt`) |
