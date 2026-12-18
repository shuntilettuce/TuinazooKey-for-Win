//! 意味パネルの中身: 候補の語について、同梱のデータで引けることをまとめる。
//!
//! Mac版はmacOSの辞書アプリを引くが、Windowsには同じ国語辞典が無い。そこで、手元にあるデータを引く。
//! - 英語の訳語 (JMdict)
//! - 類語 (日本語WordNet)
//! - ジャンル辞書の説明
//! - 校正の注意
//! - 異体字
//! - 字ごとの画数 (KanjiVG) と符号位置
//!
//! 端末の外へは何も送らない。

use crate::data::Data;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meaning {
    pub word: String,
    pub reading: String,
    /// (見出し, 中身)
    pub sections: Vec<(String, String)>,
}

impl Meaning {
    pub fn is_empty(&self) -> bool {
        self.sections.is_empty()
    }
}

/// 候補の語の意味。strokes = 字の画数を返す関数 (KanjiVGを持っている側が渡す)。
pub fn lookup(data: &Data, word: &str, reading: &str, note: &str, strokes: &dyn Fn(char) -> Option<usize>) -> Meaning {
    let mut m = Meaning { word: word.to_string(), reading: reading.to_string(), sections: Vec::new() };
    if word.trim().is_empty() {
        return m;
    }
    // ジャンル辞書の説明は、その候補がジャンル辞書から出た時 (候補の注釈がジャンルの名前で始まる時) だけ出す。
    // 普通の変換で出た「赤子」に妖怪の説明を出さないため。見出しに出どころを書き、国語辞典の説明と取り違えないようにする
    if let Some(ws) = data.genre.get(reading) {
        for w in ws.iter().filter(|w| w.surface == word && (note == w.genre || note.starts_with(&format!("{}・", w.genre)))) {
            let body = if w.hint.is_empty() { format!("{}の語", w.genre) } else { w.hint.clone() };
            m.sections.push((format!("ジャンル辞書（{}）", w.genre), body));
        }
    }
    // 語義 (Wiktionary・Wikipediaの記事冒頭)
    for (src, text) in data.meanings(word) {
        let h = if src == 'p' { "意味（Wikipedia）" } else { "意味（Wiktionary）" };
        m.sections.push((h.into(), text));
    }
    let en = data.english(word);
    if !en.is_empty() {
        m.sections.push(("英語".into(), en.into_iter().take(8).collect::<Vec<_>>().join("; ")));
    }
    // 類語は表記で引く (読みで引くと同じ読みの別の語 (幹事・感じ) の類語が混ざる)
    let syn = data.synonyms(word);
    if !syn.is_empty() {
        m.sections.push(("シソーラス".into(), syn.into_iter().take(10).collect::<Vec<_>>().join("・")));
    }
    for (bad, good, note) in data.proofread_hits(word) {
        let n = if note.is_empty() { String::new() } else { format!(" ({note})") };
        m.sections.push(("注意".into(), format!("{bad} → {good}{n}")));
    }
    let vars = data.variant_forms_with_compat(word);
    if !vars.is_empty() {
        // 互換漢字 (U+F900〜FAFF) は見た目が同じことが多いので、符号位置を添える
        let shown: Vec<String> = vars
            .into_iter()
            .take(6)
            .map(|v| {
                let compat: Vec<String> = v.chars().filter(|c| ('\u{f900}'..='\u{faff}').contains(c)).map(|c| format!("U+{:04X}", c as u32)).collect();
                if compat.is_empty() {
                    v
                } else {
                    format!("{v}（互換漢字 {}）", compat.join(" "))
                }
            })
            .collect();
        m.sections.push(("異体字".into(), shown.join("・")));
    }
    // 字の情報: 漢字は画数、1字だけの語は符号位置も
    let chars: Vec<char> = word.chars().collect();
    let kanji: Vec<String> = chars
        .iter()
        .filter(|c| ('\u{4e00}'..='\u{9fff}').contains(*c) || ('\u{3400}'..='\u{4dbf}').contains(*c))
        .filter_map(|c| strokes(*c).map(|n| format!("{c}{n}画")))
        .collect();
    if !kanji.is_empty() && kanji.len() <= 6 {
        m.sections.push(("画数".into(), kanji.join("・")));
    }
    if chars.len() == 1 || (chars.len() <= 3 && chars.iter().all(|c| !c.is_alphanumeric())) {
        let code: Vec<String> = chars.iter().map(|c| format!("U+{:04X}", *c as u32)).collect();
        // 1字の漢字・記号・絵文字だけ (かなの1字はいらない)
        if !chars.iter().all(|c| crate::text::is_kana(*c)) {
            m.sections.push(("文字".into(), code.join(" ")));
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn kanji_word_has_english_and_strokes() {
        let d = Data::load(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data"));
        let m = lookup(&d, "漢字", "かんじ", "", &|c| match c {
            '漢' => Some(13),
            '字' => Some(6),
            _ => None,
        });
        let get = |h: &str| m.sections.iter().find(|(x, _)| x == h).map(|(_, b)| b.clone()).unwrap_or_default();
        assert!(get("英語").contains("kanji"), "{m:?}");
        assert_eq!(get("画数"), "漢13画・字6画");
        // 読みの同じ別の語 (幹事) の類語は混ぜない
        assert!(!get("シソーラス").contains("秘書"), "{m:?}");
        assert!(get("異体字").contains("互換漢字"), "{m:?}");
        // ら抜き言葉は注意が出る
        let m = lookup(&d, "食べれる", "たべれる", "", &|_| None);
        assert!(m.sections.iter().any(|(h, b)| h == "注意" && b.contains("食べられる")));
    }
}

#[cfg(test)]
mod genre_gate {
    use super::lookup;
    use crate::data::Data;
    use std::path::PathBuf;

    #[test]
    fn genre_only_from_genre_candidate() {
        // 普通の変換で出た「夏目漱石」には文学辞書の説明を出さず、文学辞書から出た「夏目漱石」には出どころ付きで出す
        let d = Data::load(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data"));
        let plain = lookup(&d, "夏目漱石", "なつめそうせき", "", &|_| None);
        assert!(!plain.sections.iter().any(|(h, _)| h.starts_with("ジャンル辞書")), "{plain:?}");
        let g = lookup(&d, "夏目漱石", "なつめそうせき", "文学・青空文庫収録作家", &|_| None);
        assert!(g.sections.iter().any(|(h, b)| h == "ジャンル辞書（文学）" && b.contains("青空文庫")), "{g:?}");
    }
}

#[cfg(test)]
mod wikt {
    use super::lookup;
    use crate::data::Data;
    use std::path::PathBuf;

    #[test]
    fn wiktionary_meaning() {
        let d = Data::load(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data"));
        let m = lookup(&d, "優しい", "やさしい", "", &|_| None);
        let s = m.sections.iter().find(|(h, _)| h == "意味（Wiktionary）").map(|x| x.1.clone()).unwrap_or_default();
        assert!(s.contains("思いやり"), "{m:?}");
        // 表の最初と最後の見出しも引ける (二分探索の端)
        assert!(lookup(&d, "存在しない見出しです", "", "", &|_| None).sections.iter().all(|(h, _)| !h.starts_with("意味")));
    }
}
