//! Relative date candidates: きょう / あした / らいげつand similar words
//! expand to calendar dates in several Japanese formats.

use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Date {
    pub y: i32,
    pub m: u32,
    pub d: u32,
}

fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y } as i64;
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn civil_from_days(z: i64) -> Date {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    Date {
        y: (y + if m <= 2 { 1 } else { 0 }) as i32,
        m,
        d,
    }
}

fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

/// Today in Japan time (UTC+9).
pub fn today() -> Date {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    civil_from_days((secs + 9 * 3600).div_euclid(86_400))
}

pub fn add_days(date: Date, n: i64) -> Date {
    civil_from_days(days_from_civil(date.y, date.m, date.d) + n)
}

fn add_months(date: Date, n: i32) -> Date {
    let mut y = date.y;
    let mut m = date.m as i32 + n;
    while m > 12 {
        m -= 12;
        y += 1;
    }
    while m < 1 {
        m += 12;
        y -= 1;
    }
    Date {
        y,
        m: m as u32,
        d: date.d.min(days_in_month(y, m as u32)),
    }
}

/// 1970-01-01からの日数の日。
pub fn from_days(days: i64) -> Date {
    civil_from_days(days)
}

/// 曜日の番号 (日曜が0)。
pub fn weekday_index(date: Date) -> usize {
    (days_from_civil(date.y, date.m, date.d) + 4).rem_euclid(7) as usize
}

/// Weekday as the single kanji used by Japanese calendars.
pub fn weekday(date: Date) -> &'static str {
    // 1970-01-01 was a Thursday.
    let w = (days_from_civil(date.y, date.m, date.d) + 4).rem_euclid(7);
    ["日", "月", "火", "水", "木", "金", "土"][w as usize]
}

pub fn weekday_long(date: Date) -> &'static str {
    ["日曜日", "月曜日", "火曜日", "水曜日", "木曜日", "金曜日", "土曜日"]
        [(days_from_civil(date.y, date.m, date.d) + 4).rem_euclid(7) as usize]
}

/// (era name, era year) for dates from 1926-12-25 onward.
pub fn era(date: Date) -> Option<(&'static str, i32)> {
    let d = days_from_civil(date.y, date.m, date.d);
    if d >= days_from_civil(2019, 5, 1) {
        Some(("令和", date.y - 2018))
    } else if d >= days_from_civil(1989, 1, 8) {
        Some(("平成", date.y - 1988))
    } else if d >= days_from_civil(1926, 12, 25) {
        Some(("昭和", date.y - 1925))
    } else {
        None
    }
}

fn date_for(reading: &str) -> Option<Date> {
    let base = today();
    let d = match reading {
        "きょう" | "今日" | "ひづけ" => base,
        "あした" | "あす" | "明日" => add_days(base, 1),
        "きのう" | "さくじつ" | "昨日" => add_days(base, -1),
        "おととい" => add_days(base, -2),
        "いっさくじつ" => add_days(base, -2),
        "さきおととい" => add_days(base, -3),
        "あさって" => add_days(base, 2),
        "しあさって" => add_days(base, 3),
        _ => return week_date(reading, base).or_else(|| weekday_date(reading, base)),
    };
    Some(d)
}

const WEEKDAYS: [&str; 7] = ["にちようび", "げつようび", "かようび", "すいようび", "もくようび", "きんようび", "どようび"];

/// 「らいしゅうのげつようび」→ その週の日。週は日曜から始まる (本家2.797と同じ)。
fn week_date(reading: &str, base: Date) -> Option<Date> {
    let (day, k) = [("こんしゅうの", 0), ("らいしゅうの", 1), ("せんしゅうの", -1)].iter().find_map(|(p, k)| Some((reading.strip_prefix(p)?, *k)))?;
    let want = WEEKDAYS.iter().position(|n| *n == day)? as i64;
    let now = (days_from_civil(base.y, base.m, base.d) + 4).rem_euclid(7);
    Some(add_days(base, want - now + 7 * k))
}

/// 「げつようび」→ 今日か、次に来るその曜日の日。
fn weekday_date(reading: &str, base: Date) -> Option<Date> {
    let want = WEEKDAYS.iter().position(|n| *n == reading)?;
    (0..7).map(|k| add_days(base, k)).find(|d| weekday(*d) == ["日", "月", "火", "水", "木", "金", "土"][want])
}

/// 月をさす読み (らいげつ)。
fn month_for(reading: &str) -> Option<Date> {
    let k = match reading {
        "こんげつ" => 0,
        "らいげつ" => 1,
        "さらいげつ" => 2,
        "せんげつ" => -1,
        "せんせんげつ" => -2,
        _ => return None,
    };
    Some(add_months(today(), k))
}

/// 年をさす読み (らいねん)。
fn year_for(reading: &str) -> Option<Date> {
    let k = match reading {
        "ことし" | "今年" => 0,
        "らいねん" => 1,
        "さらいねん" => 2,
        "さくねん" | "きょねん" => -1,
        "おととし" => -2,
        "さきおととし" => -3,
        _ => return None,
    };
    let base = today();
    Some(Date { y: base.y + k, ..base })
}

/// 日・月・年をさす読みの候補 (並びは本家2.797と同じ)。
pub fn relative_candidates(reading: &str) -> Vec<String> {
    let both = |d: Date, f: &dyn Fn(String) -> String| {
        let mut v = vec![f(format!("{}年", d.y))];
        if let Some((name, year)) = era(d) {
            v.push(f(format!("{name}{year}年")));
        }
        v
    };
    if let Some(d) = year_for(reading) {
        return both(d, &|y| y);
    }
    if let Some(d) = month_for(reading) {
        return both(d, &|y| format!("{y}{}月", d.m));
    }
    let Some(d) = date_for(reading) else {
        return Vec::new();
    };
    let (w, wl) = (weekday(d), weekday_long(d));
    let md = format!("{}月{}日", d.m, d.d);
    let days = |y: String| vec![format!("{y}{md}（{w}）"), format!("{y}{md}{wl}"), format!("{y}{md}")];
    let mut out: Vec<String> = both(d, &|y| y).into_iter().flat_map(days).collect();
    out.push(format!("{}/{:02}/{:02}", d.y, d.m, d.d));
    out.push(format!("{}-{:02}-{:02}", d.y, d.m, d.d));
    out.extend(days(String::new()));
    out.push(format!("{}/{}", d.m, d.d));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_round_trip() {
        assert_eq!(
            civil_from_days(0),
            Date {
                y: 1970,
                m: 1,
                d: 1
            }
        );
        let leap = Date {
            y: 2024,
            m: 2,
            d: 29,
        };
        assert_eq!(
            civil_from_days(days_from_civil(leap.y, leap.m, leap.d)),
            leap
        );
        assert_eq!(
            civil_from_days(days_from_civil(2026, 12, 10)),
            Date {
                y: 2026,
                m: 12,
                d: 10
            }
        );
    }

    #[test]
    fn weekdays_and_eras() {
        assert_eq!(weekday(Date { y: 2026, m: 12, d: 10 }), "木");
        assert_eq!(weekday_long(Date { y: 2026, m: 12, d: 10 }), "木曜日");
        assert_eq!(era(Date { y: 2019, m: 4, d: 30 }), Some(("平成", 31)));
        assert_eq!(era(Date { y: 2019, m: 5, d: 1 }), Some(("令和", 1)));
        assert_eq!(era(Date { y: 1989, m: 1, d: 8 }), Some(("平成", 1)));
        assert_eq!(era(Date { y: 1989, m: 1, d: 7 }), Some(("昭和", 64)));
    }

    #[test]
    fn month_clamp() {
        let d = Date {
            y: 2026,
            m: 1,
            d: 31,
        };
        assert_eq!(
            add_months(d, 1),
            Date {
                y: 2026,
                m: 2,
                d: 28
            }
        );
        assert_eq!(
            add_months(Date { y: 2024, m: 1, d: 31 }, 1),
            Date {
                y: 2024,
                m: 2,
                d: 29
            }
        );
    }

    #[test]
    fn relative_formats() {
        let t = today();
        let got = relative_candidates("きょう");
        println!("today {} {:?}", weekday(t), got);
        assert_eq!(
            got.first().map(|s| s.as_str()),
            Some(format!("{}年{}月{}日（{}）", t.y, t.m, t.d, weekday(t)).as_str())
        );
        assert!(got.len() >= 9, "{:?}", got);
        assert!(got.iter().any(|s| s.contains(&format!("{}月{}日", t.m, t.d))));
        if let Some((name, year)) = era(t) {
            let want = format!("{}{}年{}月{}日", name, year, t.m, t.d);
            assert!(got.iter().any(|s| s == &want), "{:?}", got);
        }
        let m = relative_candidates("らいげつ");
        assert_eq!(m.len(), 2, "{m:?}");
        assert!(m[0].ends_with('月') && m[1].starts_with("令和"), "{m:?}");
        assert!(relative_candidates("ことし")[0].ends_with('年'));
        assert_eq!(relative_candidates("げつようび").len(), 12);
        assert!(relative_candidates("zzz").is_empty());
        assert_eq!(date_for("しあさって"), Some(add_days(t, 3)));
    }

    #[test]
    fn week_words() {
        // 2026-12-24は木曜日。週は日曜 (12-20) から土曜 (12-26) まで
        let base = Date { y: 2026, m: 12, d: 24 };
        let day = |r: &str| week_date(r, base).map(|d| (d.m, d.d));
        assert_eq!(day("こんしゅうのにちようび"), Some((12, 20)));
        assert_eq!(day("こんしゅうのもくようび"), Some((12, 24)));
        assert_eq!(day("こんしゅうのどようび"), Some((12, 26)));
        assert_eq!(day("らいしゅうのげつようび"), Some((12, 28)));
        assert_eq!(week_date("らいしゅうのきんようび", base), Some(Date { y: 2027, m: 1, d: 1 }));
        assert_eq!(day("せんしゅうのすいようび"), Some((12, 16)));
        assert_eq!(day("こんしゅうの"), None);
        assert_eq!(day("らいしゅうのよてい"), None);
        assert_eq!(relative_candidates("らいしゅうのかようび").len(), 12);
    }
}
