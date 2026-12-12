//! 校正: 確定した文を調べて、誤りらしい所を知らせる。
//!
//! - 表 (tuinazookey_proofread.tsv) に当たる言い回し (ら抜き言葉など)
//! - 文体の混在: その文と、前の文の「です・ます」「だ・である」が違う
//! - 近い文での重なり: 同じ漢字・カタカナの語が、すぐ前の文にもある

use crate::data::Data;

#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    /// 種類: "表記"・"文体"・"重なり"
    pub kind: &'static str,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Style {
    Polite,
    Plain,
}

/// 文の終わりの形から文体を見る (分からなければNone)。
fn style_of(sentence: &str) -> Option<Style> {
    let s = sentence.trim_end_matches(|c: char| "。．.！？!?」』）) 　\n".contains(c));
    const POLITE: [&str; 9] = ["です", "ます", "でした", "ました", "ません", "でしょう", "ましょう", "ください", "ませんでした"];
    const PLAIN: [&str; 8] = ["である", "であった", "だった", "ではない", "だろう", "であろう", "のだ", "なのだ"];
    if POLITE.iter().any(|e| s.ends_with(e)) {
        return Some(Style::Polite);
    }
    if PLAIN.iter().any(|e| s.ends_with(e)) || (s.ends_with('だ') && !s.ends_with("んだ")) {
        return Some(Style::Plain);
    }
    None
}

fn sentences(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in text.chars() {
        cur.push(c);
        if "。．！？!?\n".contains(c) {
            if !cur.trim().is_empty() {
                out.push(std::mem::take(&mut cur));
            } else {
                cur.clear();
            }
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur);
    }
    out
}

/// 漢字・カタカナが2字以上続く所 (内容のある語の目安)。
fn content_words(s: &str) -> Vec<String> {
    let is_w = |c: char| ('\u{4e00}'..='\u{9fff}').contains(&c) || ('\u{30a1}'..='\u{30fa}').contains(&c) || c == 'ー';
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in s.chars().chain(std::iter::once(' ')) {
        if is_w(c) {
            cur.push(c);
        } else {
            if cur.chars().count() >= 2 && !out.contains(&cur) {
                out.push(cur.clone());
            }
            cur.clear();
        }
    }
    out
}

/// committed = いま確定した文、before = その前の文 (カーソルより左)。
pub fn check(data: &Data, committed: &str, before: &str, style: bool, repeat: bool) -> Vec<Notice> {
    let mut out = Vec::new();
    for (bad, good, note) in data.proofread_hits(committed) {
        let n = if note.is_empty() { String::new() } else { format!("（{note}）") };
        out.push(Notice { kind: "表記", text: format!("『{bad}』→『{good}』{n}") });
    }
    // 確定した分を前の文に続けて、文に分け直す (文の途中で確定することが多いので)
    let whole = format!("{before}{committed}");
    let ss = sentences(&whole);
    let Some(last) = ss.last() else { return out };
    if style {
        if let Some(now) = style_of(last) {
            let prev: Vec<Style> = ss.iter().rev().skip(1).take(6).filter_map(|s| style_of(s)).collect();
            let other = prev.iter().filter(|s| **s != now).count();
            // 前の文が同じ文体でそろっていて、この文だけ違う
            if other >= 2 && other * 2 > prev.len() {
                let (a, b) = if now == Style::Polite { ("です・ます", "だ・である") } else { ("だ・である", "です・ます") };
                out.push(Notice { kind: "文体", text: format!("文体の混在：前は『{b}』／今回は『{a}』") });
            }
        }
    }
    if repeat && ss.len() >= 2 {
        let near: String = ss.iter().rev().skip(1).take(2).cloned().collect();
        for w in content_words(last) {
            if near.contains(&w) {
                out.push(Notice { kind: "重なり", text: format!("表現の重なり『{w}』（近くで2回）") });
                break;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn data() -> Data {
        Data::load(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data"))
    }

    #[test]
    fn ranuki() {
        let n = check(&data(), "朝早く起きれる。", "", true, true);
        assert!(n.iter().any(|x| x.kind == "表記" && x.text.contains("起きられる")), "{n:?}");
    }

    #[test]
    fn style_mixing() {
        let d = data();
        let before = "今日は晴れです。明日は雨でしょう。週末は出かけます。";
        let n = check(&d, "それは楽しみだ。", before, true, false);
        assert!(n.iter().any(|x| x.kind == "文体"), "{n:?}");
        // そろっていれば何も言わない
        assert!(check(&d, "それは楽しみです。", before, true, false).is_empty());
    }

    #[test]
    fn repetition() {
        let d = data();
        let n = check(&d, "会議の資料を直した。", "明日の会議に出る。", false, true);
        assert!(n.iter().any(|x| x.kind == "重なり" && x.text.contains("会議")), "{n:?}");
    }
}
