//! 濁点サイクル (本家2.873): かなの直後の「"」で、濁点 → 半濁点 → 外す、と回す。
//!
//! 字の対応と飛ばし方は、本家の表と処理を読んで同じにした。1字の濁点の字が無い時は、結合文字の濁点・半濁点を付ける (あ゙・か゚)。

/// 結合文字の濁点・半濁点。
pub const DAKUTEN: char = '\u{3099}';
pub const HANDAKUTEN: char = '\u{309a}';

const VOICED: [&str; 2] = [
    "うかきくけこさしすせそたちつてとはひふへほウカキクケコサシスセソタチツテトハヒフヘホワヰヱヲゝヽ",
    "ゔがぎぐげござじずぜぞだぢづでどばびぶべぼヴガギグゲゴザジズゼゾダヂヅデドバビブベボヷヸヹヺゞヾ",
];
const HALF_VOICED: [&str; 2] = ["はひふへほハヒフヘホ", "ぱぴぷぺぽパピプペポ"];
/// 普通に打てる字も飛ばさない字 (設定がオフの時)
const ALWAYS_ALL: &str = "はひふへほハヒフヘホヰヱゝヽ";
pub fn is_mark(c: char) -> bool {
    c == DAKUTEN || c == HANDAKUTEN
}

fn map(t: &[&str; 2], c: char) -> Option<char> {
    t[0].chars().position(|x| x == c).and_then(|i| t[1].chars().nth(i))
}

fn unmap(t: &[&str; 2], c: char) -> Option<char> {
    t[1].chars().position(|x| x == c).and_then(|i| t[0].chars().nth(i))
}

/// 選んでいる候補の字に、そのまま濁点を付けるか (本家2.874)。終わりの字がかな・々・踊り字なら付ける。
/// 違えば (人人・動など) 読みのほうに付く。
pub fn on_surface(s: &str) -> bool {
    next(&s.chars().collect::<Vec<char>>(), true).is_some()
}

/// 読みの終わりの字を1つ進める。返すのは (取り除く字数, 代わりに置く字)。かなでなければNone。
/// all は、普通に打てる字 (が など) も回すか。
pub fn next(text: &[char], all: bool) -> Option<(usize, Vec<char>)> {
    let last = *text.last()?;
    let (cut, base, now) = if is_mark(last) {
        (2, *text.get(text.len().checked_sub(2)?)?, if last == DAKUTEN { 1 } else { 2 })
    } else if let Some(b) = unmap(&VOICED, last) {
        (1, b, 1)
    } else if let Some(b) = unmap(&HALF_VOICED, last) {
        (1, b, 2)
    } else {
        (1, last, 0)
    };
    if !matches!(base, '\u{3041}'..='\u{3096}' | '\u{30a1}'..='\u{30fa}' | '\u{30fd}' | '\u{30fe}' | '\u{309d}' | '\u{309e}' | '々') {
        return None;
    }
    let mut to = (now + 1) % 3;
    // 普通に打てる濁点の字は飛ばす (か → か゚ → か)
    if !all && to == 1 && !ALWAYS_ALL.contains(base) && map(&VOICED, base).is_some() {
        to = 2;
    }
    let v = match to {
        1 => map(&VOICED, base).map(|c| vec![c]).unwrap_or_else(|| vec![base, DAKUTEN]),
        2 => map(&HALF_VOICED, base).map(|c| vec![c]).unwrap_or_else(|| vec![base, HANDAKUTEN]),
        _ => vec![base],
    };
    Some((cut, v))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(s: &str, all: bool) -> String {
        let mut v: Vec<char> = s.chars().collect();
        let Some((cut, add)) = next(&v, all) else { return "-".into() };
        v.truncate(v.len() - cut);
        v.extend(add);
        v.into_iter().collect()
    }

    #[test]
    fn cycles_like_the_mac() {
        for (all, steps) in [
            (true, &["か", "が", "か\u{309a}", "か"][..]),
            (true, &["は", "ば", "ぱ", "は"]),
            (true, &["あ", "あ\u{3099}", "あ\u{309a}", "あ"]),
            (true, &["ヰ", "ヸ", "ヰ\u{309a}", "ヰ"]),
            (true, &["ゝ", "ゞ", "ゝ\u{309a}", "ゝ"]),
            (true, &["ン", "ン\u{3099}", "ン\u{309a}", "ン"]),
            (false, &["か", "か\u{309a}", "か"]),
            (false, &["は", "ば", "ぱ", "は"]),
            (false, &["あ", "あ\u{3099}", "あ\u{309a}", "あ"]),
            (false, &["ヱ", "ヹ", "ヱ\u{309a}", "ヱ"]),
            (false, &["ヽ", "ヾ", "ヽ\u{309a}", "ヽ"]),
            (true, &["人々", "人々\u{3099}", "人々\u{309a}", "人々"]),
            (false, &["々", "々\u{3099}", "々\u{309a}", "々"]),
        ] {
            for w in steps.windows(2) {
                assert_eq!(turn(w[0], all), w[1], "{} {all}", w[0]);
            }
        }
        // 打った「が」は、設定がオフでも半濁点に進む
        assert_eq!(turn("いが", false), "いか\u{309a}");
        for s in ["", "ー", "・", "。", "漢", "a", "1", "\u{3099}"] {
            assert_eq!(turn(s, true), "-", "{s:?}");
        }
    }

    #[test]
    fn surfaces_that_take_marks() {
        for (s, want) in [("ヰ", true), ("ゝ", true), ("人々", true), ("人びと", true), ("人々\u{3099}", true), ("人人", false), ("動", false), ("", false)] {
            assert_eq!(on_surface(s), want, "{s}");
        }
    }
}
