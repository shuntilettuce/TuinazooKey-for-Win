//! 選んだ文の道具: 計算・単位換算・郵便番号・英語・類語・文字の種類・加工。候補ウィンドウに一覧で出し、選んだ形に置き換える。

use tzk_core::text::{full_width, half_width, to_hiragana, to_katakana};
use tzk_core::{Cand, CandKind, CandView, Key};

pub enum Step {
    Stay,
    Close,
    Pick(String),
}

pub struct ToolList {
    pub items: Vec<Cand>,
    pub sel: usize,
    pub title: String,
    /// 文を選んでいない時の一覧 (道具のウィンドウを開く)。選ぶと置き換えずにウィンドウを開く
    pub launcher: bool,
}

fn trim2(v: f64) -> String {
    let s = format!("{:.2}", v);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// 単位つきの数を換算する (25℃ → 77°F、180度 → 3.14ラジアン)。
pub fn convert_units(input: &str) -> Option<String> {
    let text = half_width(input.trim());
    let end = text
        .char_indices()
        .take_while(|(i, c)| c.is_ascii_digit() || *c == '.' || *c == ',' || (*i == 0 && (*c == '-' || *c == '+')))
        .map(|(i, c)| i + c.len_utf8())
        .last()?;
    let v: f64 = text[..end].replace(',', "").parse().ok()?;
    let unit = text[end..].trim();
    let (out, name) = match unit {
        "℃" | "度C" | "摂氏" => (v * 9.0 / 5.0 + 32.0, "°F"),
        "°F" | "華氏" => ((v - 32.0) * 5.0 / 9.0, "℃"),
        "°" | "度" => (v.to_radians(), "ラジアン"),
        "インチ" | "inch" | "in" => (v * 2.54, "センチ"),
        "センチ" | "cm" => (v / 2.54, "インチ"),
        "フィート" | "feet" | "ft" => (v * 30.48, "センチ"),
        "メートル" | "m" => (v * 3.28084, "フィート"),
        "マイル" | "mile" | "mi" => (v * 1.609344, "キロメートル"),
        "キロメートル" | "km" => (v / 1.609344, "マイル"),
        "ポンド" | "lb" => (v * 0.45359237, "キログラム"),
        "キログラム" | "kg" | "キロ" => (v * 2.2046226, "ポンド"),
        "ガロン" | "gallon" => (v * 3.785411784, "リットル"),
        "リットル" | "l" | "L" => (v / 3.785411784, "ガロン"),
        "オンス" | "oz" => (v * 28.349523125, "グラム"),
        "グラム" | "g" => (v / 28.349523125, "オンス"),
        "坪" => (v * 3.305785, "平方メートル"),
        "平方メートル" | "㎡" => (v / 3.305785, "坪"),
        "畳" => (v * 1.62, "平方メートル"),
        _ => return None,
    };
    Some(format!("{}{}", trim2(out), name))
}

fn per_line(text: &str, f: impl Fn(&str) -> String) -> String {
    text.lines().map(|l| if l.is_empty() { String::new() } else { f(l) }).collect::<Vec<_>>().join("\n")
}

fn kanji_digits(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '0'..='9' => ['〇', '一', '二', '三', '四', '五', '六', '七', '八', '九'][c as usize - '0' as usize],
            _ => c,
        })
        .collect()
}

impl ToolList {
    pub fn for_text(text: &str) -> ToolList {
        let mut v: Vec<Cand> = Vec::new();
        let mut add = |t: String, note: &str| {
            if !t.is_empty() && t != text && !v.iter().any(|c| c.text == t) {
                v.push(Cand { text: t, note: note.into(), learned: false, rank: 0, kind: CandKind::Normal, children: Vec::new(), used: 0 });
            }
        };
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return ToolList { items: Vec::new(), sel: 0, title: String::new(), launcher: false };
        }
        let data = crate::shared::data();
        if let Some(r) = tzk_core::calc::evaluate(trimmed) {
            add(r.clone(), "計算");
            add(format!("{}={}", half_width(trimmed), r), "式と答え");
        }
        if let Some(u) = convert_units(trimmed) {
            add(u, "単位換算");
        }
        let digits: String = half_width(trimmed).chars().filter(|c| *c != '-').collect();
        if digits.len() == 7 && digits.chars().all(|c| c.is_ascii_digit()) {
            for a in data.postal(&digits) {
                add(a, "郵便番号");
            }
        }
        if trimmed.chars().count() <= 20 && !trimmed.contains('\n') {
            for e in data.english(trimmed).into_iter().take(6) {
                add(e, "英語");
            }
            for s in data.synonyms(trimmed).into_iter().take(10) {
                add(s, "シソーラス");
            }
            for s in data.variant_forms(trimmed) {
                add(s, tzk_core::compose::VARIANT_NOTE);
            }
        }
        add(to_katakana(text), "カタカナ");
        add(to_hiragana(text), "ひらがな");
        add(full_width(text), "全角");
        add(half_width(text), "半角");
        add(
            text.lines().enumerate().map(|(i, l)| format!("{}. {}", i + 1, l)).collect::<Vec<_>>().join("\n"),
            "連番",
        );
        add(format!("「{}」", text), "かぎかっこ");
        add(format!("『{}』", text), "二重かぎかっこ");
        add(per_line(text, |l| format!("・{}", l)), "行頭記号");
        add(per_line(text, |l| format!("## {}", l)), "Markdown見出し");
        add(per_line(text, |l| format!("**{}**", l)), "Markdown太字");
        add(text.replace(' ', "\u{3000}"), "全角スペース");
        add(kanji_digits(text), "漢数字");
        add(text.chars().rev().collect(), "逆順");
        let n = text.chars().filter(|c| !c.is_whitespace()).count();
        let title = format!("{}文字・原稿用紙 約{:.1}枚", n, n as f32 / 400.0);
        ToolList { items: v, sel: 0, title, launcher: false }
    }

    /// 文を選んでいない時: 道具のウィンドウの一覧。
    pub fn launcher() -> ToolList {
        let items = LAUNCH.iter().map(|(name, note)| Cand { text: name.to_string(), note: note.to_string(), learned: false, rank: 0, kind: CandKind::Normal, children: Vec::new(), used: 0 }).collect();
        ToolList { items, sel: 0, title: "道具（文を選ぶと加工の一覧）".into(), launcher: true }
    }

    pub fn view(&self) -> CandView {
        let items = self
            .items
            .iter()
            .map(|c| Cand { text: c.text.replace('\n', " ⏎ ").chars().take(40).collect(), note: c.note.clone(), learned: false, rank: 0, kind: CandKind::Normal, children: Vec::new(), used: 0 })
            .collect();
        CandView { items, sel: self.sel, top: self.sel / 9 * 9, page_size: 9, title: self.title.clone(), foot: String::new(), grouped: false }
    }

    pub fn key(&mut self, k: Key) -> Step {
        let n = self.items.len().max(1);
        match k {
            Key::Down => self.sel = (self.sel + 1) % n,
            Key::Up => self.sel = (self.sel + n - 1) % n,
            Key::PageDown => self.sel = ((self.sel / 9 + 1) * 9).min(n - 1),
            Key::PageUp => self.sel = (self.sel / 9 * 9).saturating_sub(9),
            Key::Enter => return Step::Pick(self.items[self.sel].text.clone()),
            Key::Char(c @ '1'..='9') => {
                let i = self.sel / 9 * 9 + (c as usize - '1' as usize);
                if i < self.items.len() {
                    return Step::Pick(self.items[i].text.clone());
                }
            }
            _ => return Step::Close,
        }
        Step::Stay
    }
}

pub fn close() {}

/// 道具のウィンドウ (名前, 説明)。
pub const LAUNCH: [(&str, &str); 8] = [
    ("絵文字・顔文字", "クリックで入れる"),
    ("巻物", "Ctrlを2回"),
    ("ポモドーロ", "Ctrl+Shift+2"),
    ("付箋", ""),
    ("手書きで探す", ""),
    ("とらのまき", "定型文"),
    ("単語の登録", ""),
    ("設定", ""),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units() {
        assert_eq!(convert_units("25℃").as_deref(), Some("77°F"));
        assert_eq!(convert_units("1インチ").as_deref(), Some("2.54センチ"));
        assert_eq!(convert_units("180度").as_deref(), Some("3.14ラジアン"));
        assert_eq!(convert_units("こんにちは"), None);
    }
}
