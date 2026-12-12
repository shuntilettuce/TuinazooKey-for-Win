//! Verb and adjective conjugation for registered words.

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    None,
    Godan,
    Ichidan,
    Sahen,
    Kahen,
    Adjective,
}

pub fn from_index(i: usize) -> Kind {
    match i {
        1 => Kind::Godan,
        2 => Kind::Ichidan,
        3 => Kind::Sahen,
        4 => Kind::Kahen,
        5 => Kind::Adjective,
        _ => Kind::None,
    }
}

pub fn name(kind: Kind) -> &'static str {
    match kind {
        Kind::None => "なし",
        Kind::Godan => "五段",
        Kind::Ichidan => "一段",
        Kind::Sahen => "サ変",
        Kind::Kahen => "カ変",
        Kind::Adjective => "形容詞",
    }
}

fn godan_forms(word: &str) -> Option<Vec<String>> {
    let chars: Vec<char> = word.chars().collect();
    let last = *chars.last()?;
    let stem: String = chars[..chars.len() - 1].iter().collect();
    let (i, a, te, ta) = match last {
        'う' => ('い', 'わ', "って", "った"),
        'く' => ('き', 'か', "いて", "いた"),
        'ぐ' => ('ぎ', 'が', "いで", "いだ"),
        'す' => ('し', 'さ', "して", "した"),
        'つ' => ('ち', 'た', "って", "った"),
        'ぬ' => ('に', 'な', "んで", "んだ"),
        'ぶ' => ('び', 'ば', "んで", "んだ"),
        'む' => ('み', 'ま', "んで", "んだ"),
        'る' => ('り', 'ら', "って", "った"),
        _ => return None,
    };
    Some(vec![
        format!("{}{}ます", stem, i),
        format!("{}{}", stem, ta),
        format!("{}{}", stem, te),
        format!("{}{}ない", stem, a),
    ])
}

fn ichidan_forms(word: &str) -> Option<Vec<String>> {
    let stem = word.strip_suffix('る')?;
    Some(vec![
        format!("{}ます", stem),
        format!("{}た", stem),
        format!("{}て", stem),
        format!("{}ない", stem),
    ])
}

fn sahen_forms(word: &str) -> Option<Vec<String>> {
    let stem = word.strip_suffix("する")?;
    Some(vec![
        format!("{}します", stem),
        format!("{}した", stem),
        format!("{}して", stem),
        format!("{}しない", stem),
    ])
}

fn kahen_forms(word: &str) -> Option<Vec<String>> {
    let stem = word.strip_suffix("くる")?;
    Some(vec![
        format!("{}きます", stem),
        format!("{}きた", stem),
        format!("{}きて", stem),
        format!("{}こない", stem),
    ])
}

fn adjective_forms(word: &str) -> Option<Vec<String>> {
    let stem = word.strip_suffix('い')?;
    Some(vec![
        format!("{}く", stem),
        format!("{}かった", stem),
        format!("{}くない", stem),
    ])
}

pub fn forms(word: &str, kind: Kind) -> Option<Vec<String>> {
    match kind {
        Kind::Godan => godan_forms(word),
        Kind::Ichidan => ichidan_forms(word),
        Kind::Sahen => sahen_forms(word),
        Kind::Kahen => kahen_forms(word),
        Kind::Adjective => adjective_forms(word),
        Kind::None => None,
    }
}

/// Inflected (reading, surface) pairs. Both must conjugate for the same kind.
pub fn conjugate_pair(reading: &str, surface: &str, kind: Kind) -> Vec<(String, String)> {
    let Some(r) = forms(reading, kind) else {
        return Vec::new();
    };
    let Some(s) = forms(surface, kind) else {
        return Vec::new();
    };
    if r.len() != s.len() {
        return Vec::new();
    }
    r.into_iter().zip(s).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn godan() {
        let got = conjugate_pair("かく", "書く", Kind::Godan);
        assert_eq!(
            got,
            vec![
                ("かきます".to_string(), "書きます".to_string()),
                ("かいた".to_string(), "書いた".to_string()),
                ("かいて".to_string(), "書いて".to_string()),
                ("かかない".to_string(), "書かない".to_string()),
            ]
        );
        let got = conjugate_pair("かえる", "帰る", Kind::Godan);
        assert_eq!(got[1].1, "帰った");
        let got = conjugate_pair("およぐ", "泳ぐ", Kind::Godan);
        assert_eq!(got[2].1, "泳いで");
    }

    #[test]
    fn ichidan_sahen_kahen() {
        let got = conjugate_pair("たべる", "食べる", Kind::Ichidan);
        assert_eq!(got[0], ("たべます".to_string(), "食べます".to_string()));
        assert_eq!(got[3], ("たべない".to_string(), "食べない".to_string()));
        let got = conjugate_pair("する", "する", Kind::Sahen);
        assert_eq!(got[1], ("した".to_string(), "した".to_string()));
        let got = conjugate_pair("くる", "くる", Kind::Kahen);
        assert_eq!(got[0], ("きます".to_string(), "きます".to_string()));
        assert_eq!(got[3], ("こない".to_string(), "こない".to_string()));
    }

    #[test]
    fn adjectives_and_mismatch() {
        let got = conjugate_pair("たかい", "高い", Kind::Adjective);
        assert_eq!(
            got,
            vec![
                ("たかく".to_string(), "高く".to_string()),
                ("たかかった".to_string(), "高かった".to_string()),
                ("たかくない".to_string(), "高くない".to_string()),
            ]
        );
        assert!(conjugate_pair("かく", "書く", Kind::Adjective).is_empty());
        assert!(conjugate_pair("かく", "書く", Kind::None).is_empty());
    }
}
