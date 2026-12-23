//! 式だけを打った時の計算と、数の書き方の候補。

/// 読み (`12たす32かける2`・`(1+2)*3`・`100わる8`) を計算する。式でなければNone。
pub fn evaluate(reading: &str) -> Option<String> {
    let mut s = String::new();
    let norm = crate::text::half_width(reading)
        .replace("かける", "*")
        .replace("わる", "/")
        .replace("たす", "+")
        .replace("ひく", "-")
        .replace("ぷらす", "+")
        .replace("まいなす", "-")
        .replace('×', "*")
        .replace('÷', "/")
        .replace('ー', "-")
        .replace('−', "-")
        .replace("かっこ", "(")
        .replace("とじ", ")");
    for c in norm.chars() {
        if !c.is_whitespace() && c != ',' {
            s.push(c);
        }
    }
    if !s.chars().any(|c| "+-*/^%".contains(c)) || !s.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    if !s.chars().all(|c| c.is_ascii_digit() || "+-*/^%().".contains(c)) {
        return None;
    }
    // 先頭の - だけは式とみなさない (「-3」は数)
    if s.starts_with('-') && !s[1..].chars().any(|c| "+-*/^%".contains(c)) {
        return None;
    }
    let toks: Vec<char> = s.chars().collect();
    let mut p = Parser { t: &toks, i: 0 };
    let v = p.expr()?;
    if p.i != toks.len() || !v.is_finite() {
        return None;
    }
    Some(format_number(v))
}

struct Parser<'a> {
    t: &'a [char],
    i: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.t.get(self.i).copied()
    }
    fn expr(&mut self) -> Option<f64> {
        let mut v = self.term()?;
        while let Some(c) = self.peek() {
            match c {
                '+' => {
                    self.i += 1;
                    v += self.term()?;
                }
                '-' => {
                    self.i += 1;
                    v -= self.term()?;
                }
                _ => break,
            }
        }
        Some(v)
    }
    fn term(&mut self) -> Option<f64> {
        let mut v = self.power()?;
        while let Some(c) = self.peek() {
            match c {
                '*' => {
                    self.i += 1;
                    v *= self.power()?;
                }
                '/' => {
                    self.i += 1;
                    let d = self.power()?;
                    if d == 0.0 {
                        return None;
                    }
                    v /= d;
                }
                '%' => {
                    self.i += 1;
                    let d = self.power()?;
                    if d == 0.0 {
                        return None;
                    }
                    v %= d;
                }
                _ => break,
            }
        }
        Some(v)
    }
    fn power(&mut self) -> Option<f64> {
        let b = self.unary()?;
        if self.peek() == Some('^') {
            self.i += 1;
            let e = self.power()?;
            return Some(b.powf(e));
        }
        Some(b)
    }
    fn unary(&mut self) -> Option<f64> {
        if self.peek() == Some('-') {
            self.i += 1;
            return Some(-self.unary()?);
        }
        if self.peek() == Some('(') {
            self.i += 1;
            let v = self.expr()?;
            if self.peek() != Some(')') {
                return None;
            }
            self.i += 1;
            return Some(v);
        }
        let start = self.i;
        while let Some(c) = self.peek() {
            if c.is_ascii_digit() || c == '.' {
                self.i += 1;
            } else {
                break;
            }
        }
        if start == self.i {
            return None;
        }
        self.t[start..self.i].iter().collect::<String>().parse().ok()
    }
}

pub fn format_number(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        let s = format!("{:.10}", v);
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

fn group3(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

const KANJI_DIGITS: [char; 10] = ['〇', '一', '二', '三', '四', '五', '六', '七', '八', '九'];
const DAIJI: [char; 10] = ['零', '壱', '弐', '参', '四', '伍', '六', '七', '八', '九'];

fn kanji_number(mut n: u64, digits: &[char; 10], ten: [char; 3], big: [&str; 4]) -> String {
    if n == 0 {
        return digits[0].to_string();
    }
    let mut groups = Vec::new();
    while n > 0 {
        groups.push((n % 10000) as u32);
        n /= 10000;
    }
    let mut out = String::new();
    for (gi, g) in groups.iter().enumerate().rev() {
        if *g == 0 {
            continue;
        }
        let mut part = String::new();
        let d = [g / 1000, (g / 100) % 10, (g / 10) % 10, g % 10];
        for (i, x) in d.iter().enumerate() {
            if *x == 0 {
                continue;
            }
            if i < 3 {
                if *x > 1 || digits[1] != '一' {
                    part.push(digits[*x as usize]);
                }
                part.push(ten[2 - i]);
            } else {
                part.push(digits[*x as usize]);
            }
        }
        out.push_str(&part);
        if gi > 0 {
            out.push_str(big[gi - 1]);
        }
    }
    out
}

fn roman(n: u64) -> Option<String> {
    if n == 0 || n >= 4000 {
        return None;
    }
    let table = [
        (1000, "Ⅿ"), (900, "ⅭⅯ"), (500, "Ⅾ"), (400, "ⅭⅮ"), (100, "Ⅽ"), (90, "ⅩⅭ"), (50, "Ⅼ"), (40, "ⅩⅬ"),
        (10, "Ⅹ"), (9, "Ⅸ"), (5, "Ⅴ"), (4, "Ⅳ"), (1, "Ⅰ"),
    ];
    if n <= 12 {
        return char::from_u32(0x215F + n as u32).map(|c| c.to_string());
    }
    let mut n = n;
    let mut s = String::new();
    for (v, r) in table {
        while n >= v {
            s.push_str(r);
            n -= v;
        }
    }
    Some(s)
}

/// 英字で書いたローマ数字 (X・XII)。
fn roman_letters(mut n: u64) -> Option<String> {
    if n == 0 || n >= 4000 {
        return None;
    }
    let mut s = String::new();
    for (v, r) in [
        (1000, "M"), (900, "CM"), (500, "D"), (400, "CD"), (100, "C"), (90, "XC"), (50, "L"), (40, "XL"), (10, "X"), (9, "IX"), (5, "V"),
        (4, "IV"), (1, "I"),
    ] {
        while n >= v {
            s.push_str(r);
            n -= v;
        }
    }
    Some(s)
}

/// 数字だけの読み (`12345`) の書き方。打ったままの数字の前に並べる物 (本家2.797と同じ並び) と、後ろに足す物。
pub fn number_forms_split(reading: &str) -> (Vec<String>, Vec<String>) {
    let half = crate::text::half_width(reading);
    if half.is_empty() || half.len() > 16 || !half.chars().all(|c| c.is_ascii_digit()) {
        return Default::default();
    }
    let Ok(n) = half.parse::<u64>() else { return Default::default() };
    let each = |d: &[char; 10], zero: char| -> String {
        half.chars().map(|c| if c == '0' { zero } else { d[c as usize - '0' as usize] }).collect()
    };
    let mut front = Vec::new();
    // 0で始まる数 (007・番号) は量ではないので、1字ずつの形だけ
    if !half.starts_with('0') {
        front.push(kanji_number(n, &KANJI_DIGITS, ['十', '百', '千'], ["万", "億", "兆", "京"]));
        front.push(kanji_number(n, &DAIJI, ['拾', '佰', '仟'], ["萬", "億", "兆", "京"]));
    }
    front.push(each(&KANJI_DIGITS, '零'));
    front.push(each(&DAIJI, '零'));
    if (1..=20).contains(&n) && !half.starts_with('0') {
        front.extend(char::from_u32(0x2460 + n as u32 - 1).map(|c| c.to_string()));
    }
    if !half.starts_with('0') {
        front.extend(roman_letters(n));
    }
    let mut rest = vec![half.clone(), crate::text::full_width(&half)];
    if n >= 1000 && !half.starts_with('0') {
        rest.push(group3(n));
    }
    rest.push(each(&KANJI_DIGITS, '〇'));
    rest.extend(roman(n));
    let mut seen = std::collections::HashSet::new();
    front.retain(|s| seen.insert(s.clone()));
    rest.retain(|s| seen.insert(s.clone()));
    (front, rest)
}

/// 数字だけの読みの書き方の全部。
pub fn number_forms(reading: &str) -> Vec<String> {
    let (mut v, rest) = number_forms_split(reading);
    v.extend(rest);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates() {
        assert_eq!(evaluate("12たす32").as_deref(), Some("44"));
        assert_eq!(evaluate("100ひく7").as_deref(), Some("93"));
        assert_eq!(evaluate("12かける32").as_deref(), Some("384"));
        assert_eq!(evaluate("100/8").as_deref(), Some("12.5"));
        assert_eq!(evaluate("1たす2かける3").as_deref(), Some("7"));
        assert_eq!(evaluate("(1+2)*3").as_deref(), Some("9"));
        assert_eq!(evaluate("2^10").as_deref(), Some("1024"));
        assert_eq!(evaluate("１＋１").as_deref(), Some("2"));
        assert_eq!(evaluate("きょう"), None);
        assert_eq!(evaluate("-3"), None);
        assert_eq!(evaluate("1/0"), None);
    }

    #[test]
    fn numbers() {
        let f = number_forms("12345");
        assert!(f.contains(&"12,345".to_string()));
        assert!(f.contains(&"一万二千三百四十五".to_string()));
        assert!(f.contains(&"一二三四五".to_string()));
        let f = number_forms("4");
        assert!(f.contains(&"Ⅳ".to_string()));
        assert!(f.contains(&"④".to_string()));
        assert!(number_forms("12a").is_empty());
        // 本家2.797の並び
        let head = |s: &str| number_forms_split(s).0.join(" ");
        assert_eq!(head("10"), "十 壱拾 一零 壱零 ⑩ X");
        assert_eq!(head("100"), "百 壱佰 一零零 壱零零 C");
        assert_eq!(head("1000"), "千 壱仟 一零零零 壱零零零 M");
        assert_eq!(head("1000001"), "百万一 壱佰萬壱 一零零零零零一 壱零零零零零壱");
    }
}
