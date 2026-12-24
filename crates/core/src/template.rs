//! ユーザー辞書の日付と乱数のひな形 (本家2.797と同じ書き方)。
//!
//! 単語の欄に次のように書くと、変換した時の日付や、選ばれた語になる。
//! - `<date format="yyyy年MM月dd日" type="western" language="ja_JP" delta="1" deltaunit="86400">`
//! - `<random type="int" value="1,6">` (`double`・`string`もある)

use crate::dates::{self, Date};
use std::time::{SystemTime, UNIX_EPOCH};

/// ひな形が入っているか。
pub fn has(text: &str) -> bool {
    find(text).is_some()
}

/// ひな形を、いまの日付や乱数の字にする。ひな形が無ければそのまま。
pub fn expand(text: &str) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    expand_at(text, now, &mut random)
}

fn expand_at(text: &str, now: i64, rnd: &mut dyn FnMut() -> f64) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((a, b, t)) = find(rest) {
        out.push_str(&rest[..a]);
        match t {
            Template::Date(d) => out.push_str(&d.text(now)),
            Template::Random(r) => out.push_str(&r.text(rnd())),
        }
        rest = &rest[b..];
    }
    out.push_str(rest);
    out
}

struct DateT {
    format: String,
    /// 和暦で書くか
    japanese: bool,
    english: bool,
    /// ずらす秒数
    shift: i64,
}

enum RandomT {
    Int(i64, i64),
    Double(f64, f64),
    Words(Vec<String>),
}

enum Template {
    Date(DateT),
    Random(RandomT),
}

/// 最初のひな形の始まり・終わりと中身。書き方が違う物は、ただの字として残す。
fn find(text: &str) -> Option<(usize, usize, Template)> {
    let mut from = 0;
    while let Some(i) = text[from..].find('<') {
        let a = from + i;
        let Some(len) = close(&text[a..]) else { return None };
        if let Some(t) = parse(&text[a + 1..a + len - 1]) {
            return Some((a, a + len, t));
        }
        from = a + 1;
    }
    None
}

/// 引用符の外の`>`までの長さ。
fn close(s: &str) -> Option<usize> {
    let mut quoted = false;
    for (i, c) in s.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '>' if !quoted => return Some(i + 1),
            _ => {}
        }
    }
    None
}

fn parse(body: &str) -> Option<Template> {
    let (name, attrs) = body.split_once(' ')?;
    let get = |key: &str| {
        attrs.match_indices(key).find_map(|(i, _)| {
            if i > 0 && !attrs[..i].ends_with(' ') {
                return None;
            }
            let v = attrs[i + key.len()..].strip_prefix("=\"")?;
            Some(v[..v.find('"')?].to_string())
        })
    };
    match name {
        "date" => {
            let japanese = match get("type")?.as_str() {
                "western" => false,
                "japanese" => true,
                _ => return None,
            };
            let english = match get("language")?.as_str() {
                "ja_JP" => false,
                "en_US" => true,
                _ => return None,
            };
            let delta: i64 = get("delta")?.trim().parse().unwrap_or(0);
            let unit: i64 = get("deltaunit")?.trim().parse().unwrap_or(0);
            Some(Template::Date(DateT { format: unescape(&get("format")?), japanese, english, shift: delta.saturating_mul(unit) }))
        }
        "random" => {
            let value = get("value")?;
            let pair = || value.split_once(',').map(|(a, b)| (a.trim().to_string(), b.trim().to_string()));
            Some(Template::Random(match get("type")?.as_str() {
                "int" => {
                    let (a, b) = pair()?;
                    let (a, b) = (a.parse().ok()?, b.parse().ok()?);
                    RandomT::Int(std::cmp::min(a, b), std::cmp::max(a, b))
                }
                "double" => {
                    let (a, b) = pair()?;
                    let (a, b): (f64, f64) = (a.parse().ok()?, b.parse().ok()?);
                    RandomT::Double(a.min(b), a.max(b))
                }
                "string" => RandomT::Words(value.split(',').map(unescape).collect()),
                _ => return None,
            }))
        }
        _ => None,
    }
}

/// ひな形の中で使えない字の書き方を戻す (本家と同じ: \s は空白、\d は引用符、\c はコンマ)。
fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('d') => out.push('"'),
            Some('s') => out.push(' '),
            Some('c') => out.push(','),
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('0') => {}
            Some('b') => out.push('\\'),
            Some(x) => {
                out.push('\\');
                out.push(x);
            }
            None => out.push('\\'),
        }
    }
    out
}

impl RandomT {
    fn text(&self, r: f64) -> String {
        match self {
            RandomT::Int(a, b) => {
                let n = (*b as i128 - *a as i128 + 1) as f64;
                ((*a as i128 + (r * n) as i128).min(*b as i128)).to_string()
            }
            RandomT::Double(a, b) => (a + (b - a) * r).to_string(),
            RandomT::Words(w) => w[((r * w.len() as f64) as usize).min(w.len() - 1)].clone(),
        }
    }
}

impl DateT {
    fn text(&self, now: i64) -> String {
        let secs = now.saturating_add(self.shift).saturating_add(9 * 3600);
        let day = secs.rem_euclid(86_400) as u32;
        let d = dates::from_days(secs.div_euclid(86_400));
        format_date(&self.format, d, (day / 3600, day % 3600 / 60, day % 60), self.japanese, self.english)
    }
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const DAYS_EN: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

/// 日付の書式 (yyyy・MM・dd・EEE・a・HH・mm・ss など、macOSのDateFormatterの書き方)。
fn format_date(fmt: &str, d: Date, (h, mi, s): (u32, u32, u32), japanese: bool, english: bool) -> String {
    let f: Vec<char> = fmt.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    let (era, year) = match dates::era(d) {
        Some((name, y)) if japanese => (name, y),
        _ => ("西暦", d.y),
    };
    let roman = match era {
        "令和" => "Reiwa",
        "平成" => "Heisei",
        "昭和" => "Shōwa",
        _ => "AD",
    };
    let num = |v: i64, w: usize| format!("{v:0w$}");
    let hour12 = if h % 12 == 0 { 12 } else { h % 12 };
    while i < f.len() {
        let c = f[i];
        if c == '\'' {
            // 引用符の中はそのまま。2つ続けると引用符そのもの
            if f.get(i + 1) == Some(&'\'') {
                out.push('\'');
                i += 2;
                continue;
            }
            i += 1;
            while i < f.len() {
                if f[i] == '\'' {
                    if f.get(i + 1) == Some(&'\'') {
                        out.push('\'');
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                out.push(f[i]);
                i += 1;
            }
            continue;
        }
        let n = f[i..].iter().take_while(|x| **x == c).count();
        i += n;
        match c {
            'G' if english => out.push_str(roman),
            'G' => out.push_str(era),
            'y' | 'Y' | 'u' if n == 2 && !japanese => out.push_str(&num(year as i64 % 100, 2)),
            'y' | 'Y' | 'u' => out.push_str(&num(year as i64, n)),
            'M' | 'L' => match (n, english) {
                (1 | 2, _) => out.push_str(&num(d.m as i64, n)),
                (3, true) => out.push_str(&MONTHS[d.m as usize - 1][..3]),
                (_, true) => out.push_str(MONTHS[d.m as usize - 1]),
                (_, false) => out.push_str(&format!("{}月", d.m)),
            },
            'd' => out.push_str(&num(d.d as i64, n)),
            'E' | 'c' | 'e' => {
                let w = dates::weekday_index(d);
                match (n, english) {
                    (1..=3, true) => out.push_str(&DAYS_EN[w][..3]),
                    (_, true) => out.push_str(DAYS_EN[w]),
                    (4, false) => out.push_str(dates::weekday_long(d)),
                    (_, false) => out.push_str(dates::weekday(d)),
                }
            }
            'a' => out.push_str(match (h < 12, english) {
                (true, true) => "AM",
                (false, true) => "PM",
                (true, false) => "午前",
                (false, false) => "午後",
            }),
            'H' => out.push_str(&num(h as i64, n)),
            'h' => out.push_str(&num(hour12 as i64, n)),
            'K' => out.push_str(&num((h % 12) as i64, n)),
            'k' => out.push_str(&num(if h == 0 { 24 } else { h } as i64, n)),
            'm' => out.push_str(&num(mi as i64, n)),
            's' => out.push_str(&num(s as i64, n)),
            _ => out.extend(std::iter::repeat_n(c, n)),
        }
    }
    out
}

/// 0以上1未満の乱数。
fn random() -> f64 {
    use std::hash::{BuildHasher, Hasher};
    // RandomStateは作るたびに違うキーになる
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    (h.finish() >> 11) as f64 / (1u64 << 53) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-12-24 (木) 09:05:07 日本時間
    const NOW: i64 = 1_798_070_707;

    fn at(t: &str, r: f64) -> String {
        expand_at(t, NOW, &mut || r)
    }

    #[test]
    fn dates_in_words() {
        let t = |f: &str, ty: &str, lang: &str, delta: &str, unit: &str| at(&format!("<date format=\"{f}\" type=\"{ty}\" language=\"{lang}\" delta=\"{delta}\" deltaunit=\"{unit}\">"), 0.0);
        assert_eq!(t("yyyy年MM月dd日", "western", "ja_JP", "0", "1"), "2026年12月24日");
        assert_eq!(t("yyyy年MM月dd日", "western", "ja_JP", "1", "86400"), "2026年12月25日");
        assert_eq!(t("Gy年MM月dd日", "japanese", "ja_JP", "0", "1"), "令和8年12月24日");
        assert_eq!(t("yyyy年MM月dd日(EEE)\\sa\\shh:mm:ss", "western", "ja_JP", "0", "1"), "2026年12月24日(木) 午前 09:05:07");
        assert_eq!(t("EEEE,\\sMMMM\\sd", "western", "en_US", "-3", "3600"), "Thursday, December 24");
        assert_eq!(t("M/d H:mm", "western", "ja_JP", "-10", "3600"), "12/23 23:05");
    }

    #[test]
    fn random_in_words() {
        let t = |ty: &str, v: &str, r: f64| at(&format!("<random type=\"{ty}\" value=\"{v}\">"), r);
        assert_eq!(t("int", "1,6", 0.0), "1");
        assert_eq!(t("int", "1,6", 0.999), "6");
        assert_eq!(t("double", "0,1", 0.5), "0.5");
        assert_eq!(t("string", "大吉,吉,凶", 0.4), "吉");
        for _ in 0..200 {
            let n: i64 = expand("<random type=\"int\" value=\"1,6\">").parse().unwrap();
            assert!((1..=6).contains(&n));
        }
    }

    #[test]
    fn mixed_and_broken() {
        assert_eq!(at("出た目は<random type=\"int\" value=\"3,3\">です", 0.0), "出た目は3です");
        for s in ["<date>", "a<b", "<br> <random type=\"x\" value=\"1\">", "<random type=\"int\" value=\"1\">", "＜date＞"] {
            assert!(!has(s), "{s}");
            assert_eq!(expand(s), s);
        }
    }
}
