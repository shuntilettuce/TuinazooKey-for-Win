//! Extra candidates that need no bundled dictionary: the current time and
//! Greek letters written in kana.

use std::time::{SystemTime, UNIX_EPOCH};

/// 2つの文が、1字の足し・引き・置き換えだけで同じになるか。
/// Mac版の「もしかして」(1字違いの直し) の判定。
pub fn within_one(a: &str, b: &str) -> bool {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if (a.len() as i32 - b.len() as i32).abs() > 1 {
        return false;
    }
    if a.len() == b.len() {
        return a.iter().zip(b.iter()).filter(|(x, y)| x != y).count() <= 1;
    }
    let (long, short) = if a.len() > b.len() { (&a, &b) } else { (&b, &a) };
    let (mut i, mut j) = (0usize, 0usize);
    let mut skipped = false;
    while i < long.len() && j < short.len() {
        if long[i] == short[j] {
            i += 1;
            j += 1;
        } else if skipped {
            return false;
        } else {
            skipped = true;
            i += 1;
        }
    }
    true
}

fn now_hms() -> (u32, u32, u32) {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let day = (secs + 9 * 3600).rem_euclid(86_400);
    (
        (day / 3600) as u32,
        ((day % 3600) / 60) as u32,
        (day % 60) as u32,
    )
}

/// Time wording for a given hour/minute/second, Japanese style.
pub fn time_candidates_at(h: u32, m: u32, s: u32) -> Vec<String> {
    let (ampm, h12) = if h < 12 {
        ("午前", if h == 0 { 12 } else { h })
    } else {
        ("午後", if h == 12 { 12 } else { h - 12 })
    };
    let mut out = vec![
        format!("{:02}:{:02}", h, m),
        format!("{}時{}分", h, m),
        format!("{}{}時{}分", ampm, h12, m),
        format!("{:02}:{:02}:{:02}", h, m, s),
        format!("{}時{}分{}秒", h, m, s),
        format!("{}{}時{}分{}秒", ampm, h12, m, s),
    ];
    out.dedup();
    out
}

/// Current-time candidates forいま / げんざい.
pub fn time_candidates(reading: &str) -> Vec<String> {
    match reading {
        "いま" | "げんざい" | "現在" | "今" => {
            let (h, m, s) = now_hms();
            time_candidates_at(h, m, s)
        }
        _ => Vec::new(),
    }
}


/// 単位の読み → 記号 (Mac版の「計算・単位換算」の候補)。
pub fn unit_candidates(reading: &str) -> Vec<String> {
    let v: &[&str] = match reading {
        "きろぐらむ" => &["kg", "㎏", "キログラム"],
        "ぐらむ" => &["g", "グラム"],
        "みりぐらむ" => &["mg", "㎎", "ミリグラム"],
        "めーとる" => &["m", "メートル"],
        "きろめーとる" => &["km", "㎞", "キロメートル"],
        "せんちめーとる" => &["cm", "㎝", "センチメートル"],
        "みりめーとる" => &["mm", "㎜", "ミリメートル"],
        "りっとる" => &["L", "ℓ", "リットル"],
        "みりりっとる" => &["mL", "㎖", "ミリリットル"],
        "ふぃーと" => &["ft", "フィート"],
        "いんち" => &["in", "インチ"],
        "まいる" => &["mi", "マイル"],
        "ぽんど" => &["lb", "ポンド"],
        "ちょうぶ" => &["町歩", "ha"],
        "へくたーる" => &["ha", "ヘクタール"],
        "まるしー" => &["©", "Ⓒ"],
        _ => &[],
    };
    v.iter().map(|s| s.to_string()).collect()
}

/// 「れいわがんねん」などの元年 → 和暦と西暦。
pub fn era_first_year(reading: &str) -> Vec<String> {
    let (name, year) = match reading {
        "れいわがんねん" => ("令和", 2019),
        "へいせいがんねん" => ("平成", 1989),
        "しょうわがんねん" => ("昭和", 1926),
        "たいしょうがんねん" => ("大正", 1912),
        "めいじがんねん" => ("明治", 1868),
        _ => return Vec::new(),
    };
    vec![format!("{name}元年"), format!("{year}年"), format!("{name}元年（{year}年）")]
}

/// 「しょうわ50ねん」→ 西暦。
pub fn era_year(reading: &str) -> Option<String> {
    const ERAS: [(&str, u32); 5] = [("れいわ", 2019), ("へいせい", 1989), ("しょうわ", 1926), ("たいしょう", 1912), ("めいじ", 1868)];
    let (first, rest) = ERAS.iter().find_map(|(name, y)| Some((*y, reading.strip_prefix(name)?)))?;
    let n: u32 = crate::text::half_width(rest.strip_suffix("ねん")?).parse().ok()?;
    (1..=99).contains(&n).then(|| format!("{}年", first + n - 1))
}
