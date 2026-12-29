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

const KANJI_DIGITS: [char; 10] = ['零', '一', '二', '三', '四', '五', '六', '七', '八', '九'];
/// 大字 (本家2.877から肆・陸・漆・捌・玖まで使う)
const DAIJI: [char; 10] = ['零', '壱', '弐', '参', '肆', '伍', '陸', '漆', '捌', '玖'];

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

/// 数字の書き方の1つと、候補に付ける注釈。
pub type NumberForm = (String, &'static str);

/// 量として読む桁数の上限 (これより長い数字は、1字ずつの形だけ)。
const QUANTITY_LEN: usize = 16;

/// 丸数字 (0〜50)。
fn circled(n: u64) -> Option<char> {
    let u = match n {
        0 => 0x24EA,
        1..=20 => 0x2460 + n - 1,
        21..=35 => 0x3251 + n - 21,
        36..=50 => 0x32B1 + n - 36,
        _ => return None,
    };
    char::from_u32(u as u32)
}

/// 半角の数字 (`12345`) の書き方の全部 (本家2.877と同じ並び)。同じ表記は先の物だけを残す。
fn forms_of(half: &str) -> Vec<NumberForm> {
    let each = |d: &[char; 10], zero: char| -> String { half.chars().map(|c| if c == '0' { zero } else { d[c as usize - '0' as usize] }).collect() };
    // 0で始まる数 (007) も、量の形を出す
    let n = half.parse::<u64>().ok().filter(|_| half.len() <= QUANTITY_LEN);
    let mut v: Vec<NumberForm> = Vec::new();
    if let Some(n) = n {
        v.push((kanji_number(n, &KANJI_DIGITS, ['十', '百', '千'], ["万", "億", "兆", "京"]), "数字表記（漢数字）"));
        v.push((kanji_number(n, &DAIJI, ['拾', '佰', '仟'], ["萬", "億", "兆", "京"]), "数字表記（大字）"));
    }
    v.push((each(&KANJI_DIGITS, '零'), "数字表記（漢数字・桁読み）"));
    v.push((each(&KANJI_DIGITS, '〇'), "数字表記（漢数字・〇）"));
    v.push((each(&DAIJI, '零'), "数字表記（大字・桁読み）"));
    if let Some(n) = n {
        v.extend(circled(n).map(|c| (c.to_string(), "数字表記（丸数字）")));
        if let Some(r) = roman_letters(n) {
            let wide = crate::text::full_width(&r);
            v.push((r, "数字表記（ローマ数字・半角）"));
            v.push((wide, "数字表記（ローマ数字・全角）"));
        }
        if (1..=12).contains(&n) {
            v.extend(char::from_u32(0x215F + n as u32).map(|c| (c.to_string(), "数字表記（ローマ数字・合字）")));
        }
    }
    v.push((crate::text::full_width(half), "数字表記（全角数字）"));
    v.push((half.to_string(), "数字表記（半角数字）"));
    let mut seen = std::collections::HashSet::new();
    v.retain(|(s, _)| seen.insert(s.clone()));
    v
}

/// 数字だけの読み (`12345`) の書き方。一覧の前に並べる物と、変換の後ろに足す物。
pub fn number_forms_split(reading: &str) -> (Vec<NumberForm>, Vec<NumberForm>) {
    let half = crate::text::half_width(reading);
    if half.is_empty() || !half.chars().all(|c| c.is_ascii_digit()) {
        return Default::default();
    }
    let front = forms_of(&half);
    let mut rest = Vec::new();
    if let Some(n) = half.parse::<u64>().ok().filter(|n| *n >= 1000 && half.len() <= QUANTITY_LEN && !half.starts_with('0')) {
        rest.push((group3(n), "数字表記"));
    }
    (front, rest)
}

/// 英語の数の読み (わん・さーてぃーん) と数。本家2.877の表。
const ENGLISH: [(u64, &str); 29] = [
    (0, "ぜろ じーろ"),
    (1, "わん うぁん"),
    (2, "つー とぅー つう"),
    (3, "すりー すりい"),
    (4, "ふぉー ふおー ふぉお"),
    (5, "ふぁいぶ ふぁいゔ"),
    (6, "しっくす"),
    (7, "せぶん せゔん"),
    (8, "えいと"),
    (9, "ないん"),
    (10, "てん"),
    (11, "いれぶん いれゔん"),
    (12, "とぅえるぶ とぅえるゔ つぇるぶ つえるぶ"),
    (13, "さーてぃーん さーてぃん さてぃーん"),
    (14, "ふぉーてぃーん ふぉーてぃん ふおーてぃーん"),
    (15, "ふぃふてぃーん ふぃふてぃん ふいふてぃーん"),
    (16, "しっくすてぃーん しっくすてぃん"),
    (17, "せぶんてぃーん せゔんてぃーん せぶんてぃん せゔんてぃん"),
    (18, "えいてぃーん えいてぃん"),
    (19, "ないんてぃーん ないんてぃん"),
    (20, "とぅえんてぃー とぅえんてぃ つぇんてぃー"),
    (30, "さーてぃー さーてぃ"),
    (40, "ふぉーてぃー ふぉーてぃ"),
    (50, "ふぃふてぃー ふぃふてぃ"),
    (60, "しっくすてぃー しっくすてぃ"),
    (70, "せぶんてぃー せゔんてぃー せぶんてぃ"),
    (80, "えいてぃー えいてぃ"),
    (90, "ないんてぃー ないんてぃ"),
    (100, "はんどれっど"),
];
const THOUSAND: &str = "さうざんど";

fn english_word(s: &str) -> Option<u64> {
    ENGLISH.iter().find(|(_, w)| w.split(' ').any(|w| w == s)).map(|(n, _)| *n)
}

/// 量として読む英語の数 (1〜9999)。
fn english_quantity(s: &str) -> Option<u64> {
    if let Some(n) = english_word(s) {
        return Some(n);
    }
    if s == THOUSAND {
        return Some(1000);
    }
    // 前は1〜9 (無ければ1)、後ろは無いか、その桁に収まる数
    for (unit, value) in [(THOUSAND, 1000), ("はんどれっど", 100)] {
        if let Some((head, tail)) = s.split_once(unit) {
            let k = if head.is_empty() { 1 } else { english_word(head).filter(|n| (1..=9).contains(n))? };
            let r = if tail.is_empty() { 0 } else { english_quantity(tail).filter(|n| (1..value).contains(n))? };
            return Some(k * value + r);
        }
    }
    let tens = ENGLISH.iter().filter(|(n, _)| (20..=90).contains(n));
    let (n, w) = tens.flat_map(|(n, ws)| ws.split(' ').map(move |w| (*n, w))).filter(|(_, w)| s.starts_with(w)).max_by_key(|(_, w)| w.len())?;
    english_word(&s[w.len()..]).filter(|k| (1..=9).contains(k)).map(|k| n + k)
}

/// 1字ずつ読んだ英語の数字 (わんつーすりー→123)。2字から。
fn english_digits(s: &str) -> Option<String> {
    let words: Vec<(u64, &str)> = ENGLISH.iter().filter(|(n, _)| *n <= 9).flat_map(|(n, ws)| ws.split(' ').map(move |w| (*n, w))).collect();
    let (mut rest, mut out) = (s, String::new());
    while !rest.is_empty() {
        let (n, w) = words.iter().filter(|(_, w)| rest.starts_with(w)).max_by_key(|(_, w)| w.len())?;
        out.push((b'0' + *n as u8) as char);
        rest = &rest[w.len()..];
    }
    (out.len() >= 2).then_some(out)
}

fn spell(n: u64) -> String {
    const ONES: [&str; 20] = [
        "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen",
        "sixteen", "seventeen", "eighteen", "nineteen",
    ];
    const TENS: [&str; 10] = ["", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
    let more = |r: u64| if r == 0 { String::new() } else { format!(" {}", spell(r)) };
    match n {
        0..=19 => ONES[n as usize].to_string(),
        20..=99 if n % 10 == 0 => TENS[n as usize / 10].to_string(),
        20..=99 => format!("{}-{}", TENS[n as usize / 10], ONES[n as usize % 10]),
        100..=999 => format!("{} hundred{}", ONES[n as usize / 100], more(n % 100)),
        _ => format!("{} thousand{}", spell(n / 1000), more(n % 1000)),
    }
}

/// 英語の読み (わん・とぅえんてぃーすりー・わんつーすりー) の数の書き方 (本家2.877)。一覧の前に並べる物と、変換の後ろに足す物。
pub fn english_number_forms(reading: &str) -> (Vec<NumberForm>, Vec<NumberForm>) {
    let s: String = crate::text::to_hiragana(reading).chars().filter(|c| !matches!(c, ' ' | '\u{3000}' | '・' | '-')).collect();
    let (half, word) = if let Some(n) = english_quantity(&s) {
        (n.to_string(), spell(n))
    } else if let Some(d) = english_digits(&s) {
        let w = d.bytes().map(|b| spell(u64::from(b - b'0'))).collect::<Vec<_>>().join(" ");
        (d, w)
    } else {
        return Default::default();
    };
    // 前は全角数字・全角のローマ数字・漢数字の順。英数字だけの形・合字・丸数字は、普通の変換の後ろに置く
    let at = |note: &str| match note {
        "数字表記（全角数字）" => 0,
        "数字表記（ローマ数字・全角）" => 1,
        "数字表記（半角数字）" => 10,
        "数字表記（ローマ数字・半角）" => 11,
        "数字表記（ローマ数字・合字）" => 12,
        "数字表記（丸数字）" => 13,
        _ => 2,
    };
    let mut v = forms_of(&half);
    v.push((word, "数字表記（英語）"));
    v.sort_by_key(|(_, note)| if *note == "数字表記（英語）" { 14 } else { at(note) });
    v.into_iter().partition(|(_, note)| at(note) < 10 && *note != "数字表記（英語）")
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
        let join = |v: Vec<NumberForm>| v.into_iter().map(|(s, _)| s).collect::<Vec<_>>().join(" ");
        // 本家2.877の並び
        let head = |s: &str| join(number_forms_split(s).0);
        assert_eq!(head("123"), "百二十三 壱佰弐拾参 一二三 壱弐参 CXXIII ＣＸＸＩＩＩ １２３ 123");
        assert_eq!(head("1"), "一 壱 ① I Ｉ Ⅰ １ 1");
        assert_eq!(head("12"), "十二 壱拾弐 一二 壱弐 ⑫ XII ＸＩＩ Ⅻ １２ 12");
        assert_eq!(head("０"), "零 〇 ⓪ ０ 0");
        assert_eq!(head("10"), "十 壱拾 一零 一〇 壱零 ⑩ X Ｘ Ⅹ １０ 10");
        assert_eq!(head("19"), "十九 壱拾玖 一九 壱玖 ⑲ XIX ＸＩＸ １９ 19");
        assert_eq!(head("100"), "百 壱佰 一零零 一〇〇 壱零零 C Ｃ １００ 100");
        assert_eq!(head("2026"), "二千二十六 弐仟弐拾陸 二零二六 二〇二六 弐零弐陸 MMXXVI ＭＭＸＸＶＩ ２０２６ 2026");
        assert_eq!(head("4000"), "四千 肆仟 四零零零 四〇〇〇 肆零零零 ４０００ 4000");
        assert_eq!(head("12345"), "一万二千三百四十五 壱萬弐仟参佰肆拾伍 一二三四五 壱弐参肆伍 １２３４５ 12345");
        assert_eq!(head("110000"), "十一万 壱拾壱萬 一一零零零零 一一〇〇〇〇 壱壱零零零零 １１００００ 110000");
        assert_eq!(head("11111111"), "千百十一万千百十一 壱仟壱佰壱拾壱萬壱仟壱佰壱拾壱 一一一一一一一一 壱壱壱壱壱壱壱壱 １１１１１１１１ 11111111");
        assert_eq!(head("007"), "七 漆 零零七 〇〇七 零零漆 ⑦ VII ＶＩＩ Ⅶ ００７ 007");
        assert_eq!(head("00"), "零 零零 〇〇 ⓪ ００ 00");
        assert_eq!(head("21"), "二十一 弐拾壱 二一 弐壱 ㉑ XXI ＸＸＩ ２１ 21");
        assert_eq!(head("40"), "四十 肆拾 四零 四〇 肆零 ㊵ XL ＸＬ ４０ 40");
        assert_eq!(head("50"), "五十 伍拾 五零 五〇 伍零 ㊿ L Ｌ ５０ 50");
        assert_eq!(head("51"), "五十一 伍拾壱 五一 伍壱 LI ＬＩ ５１ 51");
        assert_eq!(
            head("1234567890123456"),
            "千二百三十四兆五千六百七十八億九千十二万三千四百五十六 壱仟弐佰参拾肆兆伍仟陸佰漆拾捌億玖仟壱拾弐萬参仟肆佰伍拾陸 \
             一二三四五六七八九零一二三四五六 一二三四五六七八九〇一二三四五六 壱弐参肆伍陸漆捌玖零壱弐参肆伍陸 １２３４５６７８９０１２３４５６ 1234567890123456"
        );
        // 17字からは1字ずつの形だけ
        assert_eq!(number_forms_split("12345678901234567").0.len(), 5);
        assert_eq!(number_forms_split("12345").1, vec![("12,345".to_string(), "数字表記")]);
        assert!(number_forms_split("12a").0.is_empty() && number_forms_split("1.5").0.is_empty());
        assert_eq!(number_forms_split("5").0[0], ("五".to_string(), "数字表記（漢数字）"));
    }

    #[test]
    fn english_numbers() {
        let join = |v: &[NumberForm]| v.iter().map(|(s, _)| s.as_str()).collect::<Vec<_>>().join(" ");
        let both = |s: &str| {
            let (f, r) = english_number_forms(s);
            format!("{} | {}", join(&f), join(&r))
        };
        // 本家2.877の並び
        assert_eq!(both("わん"), "１ Ｉ 一 壱 | 1 I Ⅰ ① one");
        assert_eq!(both("てん"), "１０ Ｘ 十 壱拾 一零 一〇 壱零 | 10 X Ⅹ ⑩ ten");
        assert_eq!(both("はんどれっど"), "１００ Ｃ 百 壱佰 一零零 一〇〇 壱零零 | 100 C one hundred");
        assert_eq!(both("わんつーすりー"), "１２３ ＣＸＸＩＩＩ 百二十三 壱佰弐拾参 一二三 壱弐参 | 123 CXXIII one two three");
        assert_eq!(both("セブンティーン"), "１７ ＸＶＩＩ 十七 壱拾漆 一七 壱漆 | 17 XVII ⑰ seventeen");
        assert_eq!(both("ぜろ"), "０ 零 〇 | 0 ⓪ zero");
        let num = |s: &str| english_number_forms(s).1.iter().find(|x| x.1 == "数字表記（半角数字）").map(|x| x.0.clone()).unwrap_or_default();
        assert_eq!(num("とぅえんてぃーすりー"), "23");
        assert_eq!(num("ないんてぃないん"), "99");
        assert_eq!(num("つーさうざんどすりーはんどれっどふぁいぶ"), "2305");
        assert_eq!(num("わん・つー・すりー"), "123");
        assert_eq!(num("ぜろわん"), "01");
        assert!(both("つーさうざんどすりーはんどれっどふぁいぶ").ends_with("two thousand three hundred five"));
        assert!(both("とぅえんてぃーすりー").ends_with("twenty-three"));
        for s in ["", "わ", "わんこ", "てんわん", "てんはんどれっど", "はんどれっどはんどれっど", "とぅえんてぃーてん", "つえんてぃー", "きょう"] {
            assert_eq!(both(s), " | ", "{s}");
        }
    }
}
