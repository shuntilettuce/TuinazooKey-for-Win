//! チップス (使い方のこつ)。巻物の空き時間に1つずつ流す (Mac版の「巻物の空き時間にチップスを表示する」)。
//!
//! 中身はdata/tips.txt。「# 」で始まる行が見出し、ほかの行が1つのこつ。

/// (見出し, こつ)
fn sections() -> &'static Vec<(String, Vec<String>)> {
    use std::sync::OnceLock;
    static S: OnceLock<Vec<(String, Vec<String>)>> = OnceLock::new();
    S.get_or_init(|| {
        let mut out: Vec<(String, Vec<String>)> = Vec::new();
        for line in include_str!("../data/tips.txt").lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            if let Some(h) = line.strip_prefix("# ") {
                out.push((h.to_string(), Vec::new()));
            } else {
                if out.is_empty() {
                    out.push((String::new(), Vec::new()));
                }
                out.last_mut().unwrap().1.push(line.to_string());
            }
        }
        out
    })
}

/// 巻物の欄に回して出すこつ (見出しは除く)。
pub fn all_tips() -> Vec<&'static str> {
    sections().iter().flat_map(|(_, t)| t.iter().map(|s| s.as_str())).collect()
}
