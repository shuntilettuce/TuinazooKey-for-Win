//! 文字の種類の変換 (ひらがな・カタカナ・全角・半角)。

pub fn to_katakana(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\u{3041}'..='\u{3096}' => char::from_u32(c as u32 + 0x60).unwrap_or(c),
            _ => c,
        })
        .collect()
}

pub fn to_hiragana(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\u{30a1}'..='\u{30f6}' => char::from_u32(c as u32 - 0x60).unwrap_or(c),
            _ => c,
        })
        .collect()
}

/// 半角カタカナ (濁点・半濁点は2字になる)。
pub fn to_half_katakana(s: &str) -> String {
    const FULL: &str = "ァアィイゥウェエォオカガキギクグケゲコゴサザシジスズセゼソゾタダチヂッツヅテデトドナニヌネノハバパヒビピフブプヘベペホボポマミムメモャヤュユョヨラリルレロワヲンヴー。、「」・";
    const HALF: &[&str] = &[
        "ｧ", "ｱ", "ｨ", "ｲ", "ｩ", "ｳ", "ｪ", "ｴ", "ｫ", "ｵ", "ｶ", "ｶﾞ", "ｷ", "ｷﾞ", "ｸ", "ｸﾞ", "ｹ", "ｹﾞ", "ｺ", "ｺﾞ",
        "ｻ", "ｻﾞ", "ｼ", "ｼﾞ", "ｽ", "ｽﾞ", "ｾ", "ｾﾞ", "ｿ", "ｿﾞ", "ﾀ", "ﾀﾞ", "ﾁ", "ﾁﾞ", "ｯ", "ﾂ", "ﾂﾞ", "ﾃ", "ﾃﾞ",
        "ﾄ", "ﾄﾞ", "ﾅ", "ﾆ", "ﾇ", "ﾈ", "ﾉ", "ﾊ", "ﾊﾞ", "ﾊﾟ", "ﾋ", "ﾋﾞ", "ﾋﾟ", "ﾌ", "ﾌﾞ", "ﾌﾟ", "ﾍ", "ﾍﾞ", "ﾍﾟ",
        "ﾎ", "ﾎﾞ", "ﾎﾟ", "ﾏ", "ﾐ", "ﾑ", "ﾒ", "ﾓ", "ｬ", "ﾔ", "ｭ", "ﾕ", "ｮ", "ﾖ", "ﾗ", "ﾘ", "ﾙ", "ﾚ", "ﾛ", "ﾜ",
        "ｦ", "ﾝ", "ｳﾞ", "ｰ", "｡", "､", "｢", "｣", "･",
    ];
    let k = to_katakana(s);
    let mut out = String::new();
    for c in k.chars() {
        match FULL.chars().position(|f| f == c) {
            Some(i) => out.push_str(HALF[i]),
            None => out.push(to_half_ascii(c)),
        }
    }
    out
}

pub fn to_half_ascii(c: char) -> char {
    match c {
        '\u{ff01}'..='\u{ff5e}' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
        '\u{3000}' => ' ',
        _ => c,
    }
}

pub fn to_full_ascii(c: char) -> char {
    match c {
        '!'..='~' => char::from_u32(c as u32 + 0xfee0).unwrap_or(c),
        ' ' => '\u{3000}',
        _ => c,
    }
}

pub fn full_width(s: &str) -> String {
    s.chars().map(to_full_ascii).collect()
}

pub fn half_width(s: &str) -> String {
    s.chars().map(to_half_ascii).collect()
}

pub fn is_kana(c: char) -> bool {
    matches!(c, '\u{3041}'..='\u{3096}' | '\u{30a1}'..='\u{30fa}' | 'ー')
}

pub fn u16len(s: &str) -> usize {
    s.encode_utf16().count()
}

fn char_kind(c: char) -> u8 {
    if c.is_whitespace() {
        return 0;
    }
    if matches!(c, '。' | '、' | '，' | '．' | '！' | '？' | '!' | '?' | '…' | '‥' | '・' | '「' | '」' | '『' | '』' | '（' | '）' | '(' | ')' | '[' | ']' | '｛' | '｝' | '{' | '}' | '【' | '】' | '〈' | '〉' | '《' | '》' | '—' | '〜' | '～' | ':' | '；' | ';' | ',' | '.') {
        return 1;
    }
    if matches!(c, '\u{3041}'..='\u{309f}') || c == 'ー' {
        return 2;
    }
    if matches!(c, '\u{30a0}'..='\u{30ff}' | '\u{ff66}'..='\u{ff9f}') {
        return 3;
    }
    if matches!(c, '\u{4e00}'..='\u{9fff}' | '\u{3400}'..='\u{4dbf}' | '々' | '〆' | '〇') {
        return 4;
    }
    if c.is_ascii_alphanumeric() || matches!(c, 'Ａ'..='Ｚ' | 'ａ'..='ｚ' | '０'..='９') {
        return 5;
    }
    6
}

/// 字種の境目で文を区切ったときの境目 (文字の位置)。先頭の0と末尾の文字数を含む。
/// 句読点は前のまとまりに付ける。
pub fn class_bounds(s: &str) -> Vec<usize> {
    let chars: Vec<char> = s.chars().collect();
    let mut out = vec![0usize];
    if chars.is_empty() {
        return out;
    }
    for i in 1..chars.len() {
        let a = char_kind(chars[i - 1]);
        let b = char_kind(chars[i]);
        if a == b || b == 1 {
            continue;
        }
        out.push(i);
    }
    if *out.last().unwrap() != chars.len() {
        out.push(chars.len());
    }
    out
}
