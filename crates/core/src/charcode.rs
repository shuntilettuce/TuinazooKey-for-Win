//! 文字コードの付箋のうち、Windowsに依らない部分。

/// 文言 (Mac版2.797と同じ)。
pub const NO_SELECTION: &str = "テキストを選んでから「文字コード取得」を押してね";
pub const COPIED: &str = "文字コードをコピーしました";

/// 一覧に出すフォントの数 (残りは「ほかN件」)。
pub const FONT_LIMIT: usize = 3;

/// 選んだ文から空白・改行を除いた字。
pub fn selected_chars(text: &str) -> Vec<char> {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

pub fn hex_bytes(bytes: &[u8]) -> String {
    bytes.iter().map(|x| format!("{x:02X}")).collect::<Vec<_>>().join(" ")
}

pub fn hex_units(units: &[u16]) -> String {
    units.iter().map(|x| format!("{x:04X}")).collect::<Vec<_>>().join(" ")
}

pub fn code(ch: char) -> String {
    format!("U+{:04X}", ch as u32)
}

pub fn head(ch: char) -> String {
    format!("{}（10進数 {}）", code(ch), ch as u32)
}

/// 先頭の1文字のバイト列 (Shift_JISは無ければNone)。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Codes {
    pub utf8: String,
    pub utf16: String,
    pub sjis: Option<String>,
}

impl Codes {
    pub fn of(ch: char, sjis: Option<Vec<u8>>) -> Codes {
        let s = ch.to_string();
        let units: Vec<u16> = s.encode_utf16().collect();
        Codes {
            utf8: hex_bytes(s.as_bytes()),
            utf16: hex_units(&units),
            sjis: sjis.map(|b| hex_bytes(&b)),
        }
    }

    /// "UTF-8: E9 AC BC / UTF-16: 9B3C / Shift_JIS: 8B 53"
    pub fn encodings(&self) -> String {
        let sjis = self.sjis.as_deref().unwrap_or("なし");
        format!("UTF-8: {} / UTF-16: {} / Shift_JIS: {}", self.utf8, self.utf16, sjis)
    }

    /// コピーのボタンでクリップボードへ入れる文。
    pub fn copy_text(&self, ch: char) -> String {
        format!("{} {}\n{}", ch, head(ch), self.encodings())
    }

    /// 大付箋へ貼る時の文。
    pub fn summary(&self, text: &str, ch: char) -> String {
        let shown = if text.is_empty() { ch.to_string() } else { text.to_string() };
        format!("{} {}\n{}", shown, head(ch), self.encodings())
    }
}

/// すべての字を表示できるフォント。families は (フォント名, 表示できる字)。
pub fn fonts_covering(chars: &[char], families: &[(String, Vec<char>)]) -> Vec<String> {
    let mut out: Vec<String> = families
        .iter()
        .filter(|(_, supported)| chars.iter().all(|c| supported.contains(c)))
        .map(|(name, _)| name.clone())
        .collect();
    out.sort_by_key(|n| n.to_lowercase());
    out.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    out
}

/// 一覧に出す分と、残りの件数。
pub fn split_fonts(fonts: &[String], limit: usize) -> (Vec<String>, usize) {
    let shown = fonts.iter().take(limit).cloned().collect();
    let more = fonts.len().saturating_sub(limit);
    (shown, more)
}

/// "「漢」を表示できるフォント"
pub fn fonts_heading(text: &str) -> String {
    format!("「{}」を表示できるフォント", text)
}

/// "いまの表示フォント: Yu Gothic UI"
pub fn display_font_line(font: &str) -> String {
    format!("いまの表示フォント: {}", font)
}

/// "Yu Gothic UIでは代替表示になります"
pub fn fallback_note(font: &str) -> String {
    format!("{}では代替表示になります", font)
}

/// "・ほか4件"
pub fn more_line(more: usize) -> String {
    format!("・ほか{}件", more)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_chars_skip_whitespace() {
        assert_eq!(selected_chars(" 漢\r\n字\tあ　"), vec!['漢', '字', 'あ']);
        assert!(selected_chars(" \r\n\t　").is_empty());
    }

    #[test]
    fn codes_of_kanji() {
        let c = Codes::of('漢', Some(vec![0x8A, 0xBF]));
        assert_eq!(c.utf8, "E6 BC A2");
        assert_eq!(c.utf16, "6F22");
        assert_eq!(c.sjis.as_deref(), Some("8A BF"));
        assert_eq!(code('漢'), "U+6F22");
        assert_eq!(head('漢'), "U+6F22（10進数 28450）");
        assert_eq!(c.encodings(), "UTF-8: E6 BC A2 / UTF-16: 6F22 / Shift_JIS: 8A BF");
    }

    #[test]
    fn codes_of_emoji_and_missing_sjis() {
        let c = Codes::of('🥷', None);
        assert_eq!(c.utf8, "F0 9F A5 B7");
        assert_eq!(c.utf16, "D83E DD77");
        assert_eq!(c.sjis, None);
        assert_eq!(c.encodings(), "UTF-8: F0 9F A5 B7 / UTF-16: D83E DD77 / Shift_JIS: なし");
    }

    #[test]
    fn copy_text_has_code_and_encodings() {
        let c = Codes::of('あ', Some(vec![0x82, 0xA0]));
        let t = c.copy_text('あ');
        assert!(t.contains("あ U+3042（10進数 12354）"));
        assert!(t.contains("UTF-8: E3 81 82 / UTF-16: 3042 / Shift_JIS: 82 A0"));
    }

    #[test]
    fn fonts_must_cover_every_selected_char() {
        let families = vec![
            ("B Font".to_string(), vec!['漢', '字']),
            ("a font".to_string(), vec!['漢']),
            ("Alpha".to_string(), vec!['漢', '字', 'あ']),
            ("A Font".to_string(), vec!['漢', '字']),
            ("B Font".to_string(), vec!['漢', '字']),
        ];
        assert_eq!(fonts_covering(&['漢', '字'], &families), vec!["A Font", "Alpha", "B Font"]);
        assert_eq!(fonts_covering(&['漢', 'あ'], &families), vec!["Alpha"]);
        assert_eq!(fonts_covering(&['字', 'あ'], &families), vec!["Alpha"]);
        assert!(fonts_covering(&['あ', 'い'], &families).is_empty());
    }

    #[test]
    fn font_list_shows_some_and_rest() {
        let fonts: Vec<String> = ["A", "B", "C", "D", "E"].iter().map(|s| s.to_string()).collect();
        let (shown, more) = split_fonts(&fonts, FONT_LIMIT);
        assert_eq!(shown, vec!["A", "B", "C"]);
        assert_eq!(more, 2);
        assert_eq!(more_line(more), "・ほか2件");
        let (shown, more) = split_fonts(&fonts[..2], FONT_LIMIT);
        assert_eq!(shown.len(), 2);
        assert_eq!(more, 0);
    }

    #[test]
    fn sticky_wording() {
        assert_eq!(fonts_heading("漢字"), "「漢字」を表示できるフォント");
        assert_eq!(display_font_line("Yu Gothic UI"), "いまの表示フォント: Yu Gothic UI");
        assert_eq!(fallback_note("Yu Gothic UI"), "Yu Gothic UIでは代替表示になります");
        assert_eq!(NO_SELECTION, "テキストを選んでから「文字コード取得」を押してね");
        assert_eq!(COPIED, "文字コードをコピーしました");
    }
}
