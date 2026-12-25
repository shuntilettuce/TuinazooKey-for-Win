//! 確定の取り消し (本家2.874): 確定した文を未確定に戻す時の、戻す範囲。
//!
//! 直前の確定分だけでなく、その文の頭まで戻す。長さはUTF-16で数える (本家と同じ)。

/// ここまでの長さなら、文を丸ごと戻す
const WHOLE: usize = 40;
/// 長い文でも、戻すのはここまで
const LIMIT: usize = 80;
/// 長い文を読点などで切る時、切った後ろに残す長さ
const KEEP: usize = 12;

const SPACE: u16 = 0x3000;
const NONE: u16 = 0;

fn is_newline(c: u16) -> bool {
    matches!(c, 0x0a | 0x0d | 0x2028 | 0x2029)
}

fn is_space(c: u16) -> bool {
    matches!(c, 0x20 | 0x09 | SPACE | 0xa0)
}

fn is_end(c: u16) -> bool {
    matches!(char::from_u32(c as u32), Some('。' | '！' | '？'))
}

/// 句読点・記号だけでない字か。
fn has_word(s: &str) -> bool {
    s.chars().any(|c| {
        !c.is_whitespace()
            && !c.is_ascii_punctuation()
            && !matches!(c, '\u{2010}'..='\u{2027}' | '\u{3001}'..='\u{3003}' | '\u{3008}'..='\u{3011}' | '\u{3014}'..='\u{301f}' | '\u{30fb}')
            && !matches!(c, '\u{ff01}'..='\u{ff0f}' | '\u{ff1a}'..='\u{ff20}' | '\u{ff3b}'..='\u{ff40}' | '\u{ff5b}'..='\u{ff65}')
    })
}

/// 改行のかたまりを読む。t[i] は改行。返すのは (改行の数, その次の字の位置)。間の空白は飛ばし、CR LFは1つと数える。
fn newlines(t: &[u16], i: usize) -> (usize, usize) {
    let (mut n, mut j, mut next) = (0, i, i);
    while j < t.len() {
        if is_newline(t[j]) {
            j += if t[j] == 0x0d && t.get(j + 1) == Some(&0x0a) { 2 } else { 1 };
            n += 1;
            next = j;
        } else if matches!(t[j], 0x20 | 0x09) {
            j += 1;
        } else {
            break;
        }
    }
    (n, next)
}

/// カーソルの前の文 t の、いまの文の頭の位置。
fn sentence_start(t: &[u16]) -> usize {
    let closing = |c: u16| is_end(c) || c == '、' as u16;
    let trailing = t.iter().rev().take_while(|c| closing(**c)).count();
    let n = t.len() - trailing;
    let mut start = 0;
    let mut i = 0;
    while i < n {
        let c = t[i];
        if is_end(c) || c == 0x09 || c == 0xfffc {
            start = i + 1;
        } else if is_newline(c) {
            let before = t[..i].iter().rev().find(|c| !is_newline(**c) && !is_space(**c)).copied().unwrap_or(NONE);
            let (count, next) = newlines(t, i);
            // 空行・文の終わり・字下げの前なら、そこで文が切れる。ほかの改行は、行を折り返しただけと見る
            if count >= 2 || is_end(before) || t.get(next) == Some(&SPACE) {
                start = next.min(n);
            }
            i = next.max(i + 1);
            continue;
        }
        i += 1;
    }
    if n - start + trailing <= WHOLE {
        return start;
    }
    let seps: Vec<usize> = (start..n).filter(|&p| closing(t[p]) || matches!(t[p], 0xff0c | 0x20 | SPACE)).map(|p| p + 1).collect();
    let mut at = match seps.iter().rev().find(|p| n - **p >= KEEP).or(seps.first()) {
        Some(p) => *p,
        None => start,
    };
    if n - at > LIMIT {
        at = seps.iter().copied().find(|p| *p >= n - LIMIT && *p < n).unwrap_or_else(|| word_start(t, n - LIMIT, n));
    }
    at
}

/// 語の途中で切らないように、かなの後ろの漢字などが始まる所まで進める。
fn word_start(t: &[u16], at: usize, n: usize) -> usize {
    let kana = |c: u16| (0x3041..=0x309f).contains(&c);
    (at.max(1)..n.min(at + 10)).find(|&p| kana(t[p - 1]) && !kana(t[p])).unwrap_or(at)
}

/// カーソルの前の文 before の、どこから戻すか (UTF-16の位置)。last は直前に確定した文。
/// カーソルの前が last で終わっていない時 (後ろの改行と空白は見ない) と、last が記号だけの時はNone。
pub fn start(before: &[u16], last: &str) -> Option<usize> {
    if !has_word(last) {
        return None;
    }
    let last: Vec<u16> = last.encode_utf16().collect();
    let trimmed = before.len() - before.iter().rev().take_while(|c| is_newline(**c) || is_space(**c)).count();
    let own = [before.len(), trimmed].into_iter().find(|e| before[..*e].ends_with(&last))? - last.len();
    let mut at = sentence_start(before).min(own);
    // 2つで1字になる字の途中では切らない
    if at > 0 && at < before.len() && (0xdc00..0xe000).contains(&before[at]) {
        at -= 1;
    }
    Some(at)
}

/// 戻す文。改行は外してつなぐ。
pub fn join(t: &[u16]) -> String {
    String::from_utf16_lossy(&t.iter().copied().filter(|c| !is_newline(*c)).collect::<Vec<u16>>())
}

/// 戻す文を、確定した時の読みが分かる所で分ける。recent は確定した文 (表記, 読み) を古い順に並べたもの。
/// 返すのは、(表記, 読み) の並び (読みが分からない所は空) と、戻した分を除いた recent の長さ。
pub fn pieces(text: &str, recent: &[(String, String)]) -> (Vec<(String, String)>, usize) {
    let body = text.trim_end();
    let mut out = Vec::new();
    if body.len() < text.len() {
        let rest = text[body.len()..].to_string();
        out.push((rest.clone(), rest));
    }
    let mut rest = body;
    let mut k = recent.len();
    while k > 0 && !rest.is_empty() {
        let (s, r) = &recent[k - 1];
        let Some(more) = rest.strip_suffix(s.as_str()).filter(|_| !s.is_empty()) else { break };
        out.push((s.clone(), r.clone()));
        rest = more;
        k -= 1;
    }
    if !rest.is_empty() {
        out.push((rest.to_string(), String::new()));
    }
    out.reverse();
    (out, k)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn back(before: &str, last: &str) -> Option<String> {
        let t: Vec<u16> = before.encode_utf16().collect();
        start(&t, last).map(|at| join(&t[at..]))
    }

    /// 本家2.874で記録した動き。
    #[test]
    fn like_the_mac() {
        for (before, last, want) in [
            ("経端雨", "雨", Some("経端雨")),
            ("今日はいい天気です。明日は雨です。", "明日は雨です。", Some("明日は雨です。")),
            ("今日はいい天気です！明日は雨ですか", "か", Some("明日は雨ですか")),
            ("はい、いいえ、ソウ", "ソウ", Some("はい、いいえ、ソウ")),
            ("明日今日\n", "今日", Some("明日今日")),
            ("明日\n今日", "今日", Some("明日今日")),
            ("明日　 今日", "今日", Some("明日　 今日")),
            ("はい・いいえ「今日」", "「今日」", Some("はい・いいえ「今日」")),
            ("明日？今日", "今日", Some("今日")),
            ("これは元からある文です今日", "今日", Some("これは元からある文です今日")),
            ("元からある文です。今日", "今日", Some("今日")),
            ("abc 今日", "今日", Some("abc 今日")),
            ("あ\n明日\n今日", "今日", Some("あ明日今日")),
            ("明日。今日。", "明日。今日。", Some("明日。今日。")),
            // 戻さない (キーはアプリに渡る)
            ("明日。今日", "今日。", None),
            ("明日。", "今日。", None),
            ("明日。。", "。", None),
            ("明日今x日", "今日", None),
            ("", "今日", None),
        ] {
            assert_eq!(back(before, last).as_deref(), want, "{before:?}");
        }
    }

    #[test]
    fn lines_and_paragraphs() {
        for (before, want) in [
            ("明日。\n今日", "今日"),
            ("明日\n\n今日", "今日"),
            ("明日\r\n今日", "明日今日"),
            ("明日\r\n \r\n今日", "今日"),
            ("明日\n　今日", "　今日"),
            ("あ\n\nい\n今日", "い今日"),
            ("明日\t今日", "今日"),
            ("明日。今日\n\n", "今日"),
        ] {
            assert_eq!(back(before, "今日").as_deref(), Some(want), "{before:?}");
        }
    }

    #[test]
    fn long_sentences_are_cut() {
        // 40字までは丸ごと。長い文は、後ろに12字以上残る最後の読点の後ろから
        let a = "あ".repeat(37);
        assert_eq!(back(&format!("{a}、今日"), "今日").unwrap().chars().count(), 40);
        let long = format!("{}、{}、今日", "あ".repeat(20), "い".repeat(20));
        assert_eq!(back(&long, "今日").unwrap(), format!("{}、今日", "い".repeat(20)));
        // 読点が無ければ80字まで
        let six = "今日はいい天気ですね".repeat(6);
        assert_eq!(back(&six, "今日はいい天気ですね").unwrap(), six);
        let ten = "今日はいい天気ですね".repeat(10);
        let got = back(&ten, "今日はいい天気ですね").unwrap();
        assert!(got.chars().count() <= 80 && got.starts_with("今日は"), "{got}");
        // 一度に確定した長い文は、短く切らない
        assert_eq!(back(&ten, &ten).unwrap(), ten);
    }

    #[test]
    fn readings_come_from_what_was_committed() {
        let p = |s: &str, r: &str| (s.to_string(), r.to_string());
        let recent = [p("一昨日。", "おととい。"), p("明日", "あした"), p("今日", "きょう")];
        assert_eq!(pieces("明日今日", &recent), (vec![p("明日", "あした"), p("今日", "きょう")], 1));
        assert_eq!(pieces("は明日今日 ", &recent), (vec![p("は", ""), p("明日", "あした"), p("今日", "きょう"), p(" ", " ")], 1));
        assert_eq!(pieces("昨今日", &recent), (vec![p("昨", ""), p("今日", "きょう")], 2));
        assert_eq!(pieces("日", &recent), (vec![p("日", "")], 3));
    }
}
