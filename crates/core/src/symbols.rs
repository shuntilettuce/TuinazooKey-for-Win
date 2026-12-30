//! 記号を打って変換した時の候補 (「」→【】、・・・→…)。
//!
//! 並びは本家2.877の記録と同じ。本家にも無い「・・・」「。。。」をまとめて「…」にする候補は、Windowsの標準のIMEに合わせた。

/// 記号と、その後ろに並べる候補 (打ったままの形は1番目に残るので書かない)。
const TABLE: &[(&str, &[&str])] = &[
    ("「」", &["【】", "『』", "＜＞", "（）", "《》", "［］", "〈〉", "〔〕"]),
    ("『』", &["「」", "【】", "＜＞", "（）", "《》", "［］", "〈〉", "〔〕"]),
    ("（）", &["「」", "『』", "［］", "《》", "【】", "〈〉", "〔〕", "()"]),
    ("「", &["(", "『", "＜", "【", "《", "［", "（", "〈", "〔"]),
    ("」", &["》", "』", "）", "＞", "］", ")", "】", "〉", "〕"]),
    ("『", &["「", "【", "＜", "（", "《", "［", "〈", "〔"]),
    ("』", &["」", "】", "＞", "）", "》", "］", "〉", "〕"]),
    ("（", &["「", "『", "［", "《", "【", "〈", "〔", "("]),
    ("）", &["」", "』", "］", "》", "】", "〉", "〕", ")"]),
    ("・", &["･", "•", "…", "‥", "、", "。", "，", "．"]),
    ("。", &["．", "…", ".", "、", "，", "・", "‥", "•"]),
    ("、", &["・", "，", ",", "。", "．", "…", "‥", "•"]),
    ("…", &["‥", "……"]),
    ("‥", &["…"]),
    ("！", &["!", "❗️", "❣️", "¡", "❕"]),
    ("？", &["?", "❓", "❔", "¿"]),
    ("！！", &["!!", "‼︎", "‼️"]),
    ("！？", &["⁉︎", "⁉️", "!?"]),
    ("？！", &["⁈", "?!"]),
    ("？？", &["⁇", "??"]),
    ("〜", &["~"]),
    ("＊", &["*", "※"]),
    ("”", &["’", "“", "„", "\"", "＂", "`", "｀", "'", "＇"]),
    ("→", &["←", "↑", "↓", "↙︎", "↖︎", "↘︎", "↗︎", "↔︎", "↕︎", "↪︎", "↩︎"]),
    ("←", &["→", "↑", "↓", "↙︎", "↖︎", "↘︎", "↗︎", "↔︎", "↕︎", "↪︎", "↩︎"]),
    ("↑", &["↓", "←", "→", "↙︎", "↖︎", "↘︎", "↗︎", "↔︎", "↕︎", "↪︎", "↩︎"]),
    ("↓", &["↑", "←", "→", "↙︎", "↖︎", "↘︎", "↗︎", "↔︎", "↕︎", "↪︎", "↩︎"]),
];

/// 点を並べて打った時の候補。nは点の数 (2から)。
fn dots(n: usize) -> &'static [&'static str] {
    match n {
        2 => &["‥", "…"],
        3..=5 => &["…", "……"],
        _ => &["……", "…"],
    }
}

/// sの最後に同じ点 (・か。) が2つ以上並んでいれば、その数。
fn dots_at_end(s: &str) -> Option<usize> {
    let last = s.chars().last().filter(|c| matches!(c, '・' | '。'))?;
    Some(s.chars().rev().take_while(|c| *c == last).count()).filter(|n| *n >= 2)
}

/// 絵文字の形か (絵文字の候補を切っている時は出さない)。
pub fn is_emoji(s: &str) -> bool {
    s.chars().any(|c| matches!(c, '\u{fe0f}' | '❓' | '❔' | '❕'))
}

/// 読みの全体が記号の時の候補。
pub fn whole(reading: &str) -> Vec<String> {
    let n = reading.chars().count();
    if let Some((_, c)) = TABLE.iter().find(|(r, _)| *r == reading) {
        return c.iter().map(|s| s.to_string()).collect();
    }
    if dots_at_end(reading) == Some(n) {
        return dots(n).iter().map(|s| s.to_string()).collect();
    }
    // そのほかの全角の記号 (＆・％・＃など) は、半角の形
    let wide = |c: char| ('\u{ff01}'..='\u{ff5e}').contains(&c) && !c.is_alphanumeric();
    if n > 0 && reading.chars().all(wide) {
        return vec![crate::text::half_width(reading)];
    }
    Vec::new()
}

/// 文の最後の記号を置き換えた形 (そうか・・・→そうか…、これが「」→これが【】)。shown はいまの変換。
pub fn tail(shown: &str) -> Vec<String> {
    let (run, forms): (usize, &[&str]) = if let Some(n) = dots_at_end(shown) {
        (n, &dots(n)[..])
    } else if let Some((r, c)) = TABLE[..3].iter().find(|(r, _)| shown.ends_with(r)) {
        // かっこの組は、よく使う3つだけ
        (r.chars().count(), if *r == "「」" { &["【】", "『』", "（）"] } else { &c[..3] })
    } else {
        return Vec::new();
    };
    let keep = shown.chars().count() - run;
    if keep == 0 {
        return Vec::new();
    }
    let head: String = shown.chars().take(keep).collect();
    forms.iter().map(|f| format!("{head}{f}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symbols_have_other_forms() {
        assert_eq!(whole("「」")[..3], ["【】", "『』", "＜＞"]);
        assert_eq!(whole("・・・"), ["…", "……"]);
        assert_eq!(whole("。。"), ["‥", "…"]);
        assert_eq!(whole("・・・・・・"), ["……", "…"]);
        assert_eq!(whole("＆"), ["&"]);
        for r in ["", "あ", "あ・・・", "・。", "Ａ", "１"] {
            assert!(whole(r).is_empty(), "{r}");
        }
        // 打ったままの形を2回出さない・同じ物を2回並べない
        for (r, c) in TABLE {
            assert!(!c.contains(r), "{r}");
            assert_eq!(c.iter().collect::<std::collections::HashSet<_>>().len(), c.len(), "{r}");
        }
    }

    #[test]
    fn tail_replaces_only_the_last_symbols() {
        assert_eq!(tail("創価・・・"), ["創価…", "創価……"]);
        assert_eq!(tail("これが「」"), ["これが【】", "これが『』", "これが（）"]);
        for s in ["・・・", "「」", "そうか・", "そうか。", "「挨拶」", ""] {
            assert!(tail(s).is_empty(), "{s}");
        }
    }
}
