//! ローマ字 → かな。
//!
//! 表は「キーの並び → 出力」の対。Mac版と同じく、打った字をそのまま見える文字の後ろに足し、
//! 表のキーのうち一番長く末尾に合う物を置き換える。出力の末尾の英字は、まだ打ちかけのキーとして残す。
//! キーの `{any character}` は任意の1字に当たり、出力の `{any character}` がその字になる。
//! キーの `{composition-separator}` は確定の時に見る。

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// 標準のローマ字表。MS-IME・Google日本語入力と同じ打ち方を受け付ける。
const BASE: &[(&str, &str)] = &[
    ("a", "あ"), ("i", "い"), ("u", "う"), ("e", "え"), ("o", "お"),
    ("ka", "か"), ("ki", "き"), ("ku", "く"), ("ke", "け"), ("ko", "こ"),
    ("ca", "か"), ("ci", "し"), ("cu", "く"), ("ce", "せ"), ("co", "こ"),
    ("qa", "くぁ"), ("qi", "くぃ"), ("qu", "く"), ("qe", "くぇ"), ("qo", "くぉ"),
    ("kya", "きゃ"), ("kyi", "きぃ"), ("kyu", "きゅ"), ("kye", "きぇ"), ("kyo", "きょ"),
    ("kwa", "くぁ"), ("qwa", "くぁ"), ("qwi", "くぃ"), ("qwu", "くぅ"), ("qwe", "くぇ"), ("qwo", "くぉ"),
    ("ga", "が"), ("gi", "ぎ"), ("gu", "ぐ"), ("ge", "げ"), ("go", "ご"),
    ("gya", "ぎゃ"), ("gyi", "ぎぃ"), ("gyu", "ぎゅ"), ("gye", "ぎぇ"), ("gyo", "ぎょ"),
    ("gwa", "ぐぁ"), ("gwi", "ぐぃ"), ("gwu", "ぐぅ"), ("gwe", "ぐぇ"), ("gwo", "ぐぉ"),
    ("sa", "さ"), ("si", "し"), ("shi", "し"), ("su", "す"), ("se", "せ"), ("so", "そ"),
    ("sya", "しゃ"), ("syi", "しぃ"), ("syu", "しゅ"), ("sye", "しぇ"), ("syo", "しょ"),
    ("sha", "しゃ"), ("shu", "しゅ"), ("she", "しぇ"), ("sho", "しょ"),
    ("swa", "すぁ"), ("swi", "すぃ"), ("swu", "すぅ"), ("swe", "すぇ"), ("swo", "すぉ"),
    ("za", "ざ"), ("zi", "じ"), ("ji", "じ"), ("zu", "ず"), ("ze", "ぜ"), ("zo", "ぞ"),
    ("zya", "じゃ"), ("zyi", "じぃ"), ("zyu", "じゅ"), ("zye", "じぇ"), ("zyo", "じょ"),
    ("ja", "じゃ"), ("ju", "じゅ"), ("je", "じぇ"), ("jo", "じょ"),
    ("jya", "じゃ"), ("jyi", "じぃ"), ("jyu", "じゅ"), ("jye", "じぇ"), ("jyo", "じょ"),
    ("ta", "た"), ("ti", "ち"), ("chi", "ち"), ("tu", "つ"), ("tsu", "つ"), ("te", "て"), ("to", "と"),
    ("tya", "ちゃ"), ("tyi", "ちぃ"), ("tyu", "ちゅ"), ("tye", "ちぇ"), ("tyo", "ちょ"),
    ("cha", "ちゃ"), ("chu", "ちゅ"), ("che", "ちぇ"), ("cho", "ちょ"),
    ("cya", "ちゃ"), ("cyi", "ちぃ"), ("cyu", "ちゅ"), ("cye", "ちぇ"), ("cyo", "ちょ"),
    ("tsa", "つぁ"), ("tsi", "つぃ"), ("tse", "つぇ"), ("tso", "つぉ"),
    ("tha", "てゃ"), ("thi", "てぃ"), ("thu", "てゅ"), ("the", "てぇ"), ("tho", "てょ"),
    ("twa", "とぁ"), ("twi", "とぃ"), ("twu", "とぅ"), ("twe", "とぇ"), ("two", "とぉ"),
    ("da", "だ"), ("di", "ぢ"), ("du", "づ"), ("de", "で"), ("do", "ど"),
    ("dya", "ぢゃ"), ("dyi", "ぢぃ"), ("dyu", "ぢゅ"), ("dye", "ぢぇ"), ("dyo", "ぢょ"),
    ("dha", "でゃ"), ("dhi", "でぃ"), ("dhu", "でゅ"), ("dhe", "でぇ"), ("dho", "でょ"),
    ("dwa", "どぁ"), ("dwi", "どぃ"), ("dwu", "どぅ"), ("dwe", "どぇ"), ("dwo", "どぉ"),
    ("na", "な"), ("ni", "に"), ("nu", "ぬ"), ("ne", "ね"), ("no", "の"),
    ("nya", "にゃ"), ("nyi", "にぃ"), ("nyu", "にゅ"), ("nye", "にぇ"), ("nyo", "にょ"),
    ("ha", "は"), ("hi", "ひ"), ("hu", "ふ"), ("fu", "ふ"), ("he", "へ"), ("ho", "ほ"),
    ("hya", "ひゃ"), ("hyi", "ひぃ"), ("hyu", "ひゅ"), ("hye", "ひぇ"), ("hyo", "ひょ"),
    ("fa", "ふぁ"), ("fi", "ふぃ"), ("fe", "ふぇ"), ("fo", "ふぉ"),
    ("fya", "ふゃ"), ("fyi", "ふぃ"), ("fyu", "ふゅ"), ("fye", "ふぇ"), ("fyo", "ふょ"),
    ("fwa", "ふぁ"), ("fwi", "ふぃ"), ("fwu", "ふぅ"), ("fwe", "ふぇ"), ("fwo", "ふぉ"),
    ("ba", "ば"), ("bi", "び"), ("bu", "ぶ"), ("be", "べ"), ("bo", "ぼ"),
    ("bya", "びゃ"), ("byi", "びぃ"), ("byu", "びゅ"), ("bye", "びぇ"), ("byo", "びょ"),
    ("va", "ゔぁ"), ("vi", "ゔぃ"), ("vu", "ゔ"), ("ve", "ゔぇ"), ("vo", "ゔぉ"),
    ("vya", "ゔゃ"), ("vyi", "ゔぃ"), ("vyu", "ゔゅ"), ("vye", "ゔぇ"), ("vyo", "ゔょ"),
    ("pa", "ぱ"), ("pi", "ぴ"), ("pu", "ぷ"), ("pe", "ぺ"), ("po", "ぽ"),
    ("pya", "ぴゃ"), ("pyi", "ぴぃ"), ("pyu", "ぴゅ"), ("pye", "ぴぇ"), ("pyo", "ぴょ"),
    ("ma", "ま"), ("mi", "み"), ("mu", "む"), ("me", "め"), ("mo", "も"),
    ("mya", "みゃ"), ("myi", "みぃ"), ("myu", "みゅ"), ("mye", "みぇ"), ("myo", "みょ"),
    ("ya", "や"), ("yi", "い"), ("yu", "ゆ"), ("ye", "いぇ"), ("yo", "よ"),
    ("ra", "ら"), ("ri", "り"), ("ru", "る"), ("re", "れ"), ("ro", "ろ"),
    ("rya", "りゃ"), ("ryi", "りぃ"), ("ryu", "りゅ"), ("rye", "りぇ"), ("ryo", "りょ"),
    ("la", "ぁ"), ("li", "ぃ"), ("lu", "ぅ"), ("le", "ぇ"), ("lo", "ぉ"),
    ("xa", "ぁ"), ("xi", "ぃ"), ("xu", "ぅ"), ("xe", "ぇ"), ("xo", "ぉ"),
    ("lya", "ゃ"), ("lyu", "ゅ"), ("lyo", "ょ"), ("xya", "ゃ"), ("xyu", "ゅ"), ("xyo", "ょ"),
    ("lyi", "ぃ"), ("lye", "ぇ"), ("xyi", "ぃ"), ("xye", "ぇ"),
    ("ltu", "っ"), ("xtu", "っ"), ("ltsu", "っ"), ("xtsu", "っ"),
    ("lwa", "ゎ"), ("xwa", "ゎ"), ("lka", "ヵ"), ("xka", "ヵ"), ("lke", "ヶ"), ("xke", "ヶ"),
    ("wa", "わ"), ("wi", "うぃ"), ("wu", "う"), ("we", "うぇ"), ("wo", "を"),
    ("wha", "うぁ"), ("whi", "うぃ"), ("whu", "う"), ("whe", "うぇ"), ("who", "うぉ"),
    ("wyi", "ゐ"), ("wye", "ゑ"),
    ("nn", "ん"), ("n'", "ん"), ("xn", "ん"),
    ("n{any character}", "ん{any character}"),
    ("n{composition-separator}", "ん"),
    ("-", "ー"), (".", "。"), (",", "、"), ("[", "「"), ("]", "」"), ("/", "・"),
    ("~", "〜"), ("?", "？"), ("!", "！"),
    ("z-", "〜"), ("z.", "…"), ("z,", "‥"), ("z/", "・"), ("z[", "『"), ("z]", "』"),
    ("zh", "←"), ("zj", "↓"), ("zk", "↑"), ("zl", "→"),
];

/// 二重の子音で「っ」にする子音 (nを除く)。
const SOKUON: &str = "bcdfghjklmpqrstvwxyz";

const NO_SEG: u32 = u32::MAX;

fn h2z(c: char) -> Option<char> {
    Some(match c {
        '!' => '！',
        '"' => '”',
        '#' => '＃',
        '$' => '＄',
        '%' => '％',
        '&' => '＆',
        '\'' => '’',
        '(' => '（',
        ')' => '）',
        '=' => '＝',
        '~' => '〜',
        '|' => '｜',
        '`' => '｀',
        '{' => '『',
        '+' => '＋',
        '*' => '＊',
        '}' => '』',
        '<' => '＜',
        '>' => '＞',
        '?' => '？',
        '_' => '＿',
        '-' => 'ー',
        '^' => '＾',
        '\\' => '＼',
        '¥' => '￥',
        '@' => '＠',
        '[' => '「',
        ';' => '；',
        ':' => '：',
        ']' => '」',
        ',' => '、',
        '.' => '。',
        '/' => '・',
        _ => return None,
    })
}

/// 打った字を表に渡す字にする。句読点は設定で、と。／，と．を切り替える。
fn intended(c: char, punct: u8) -> char {
    match c {
        // Mac版の既定は、バックスラッシュのキーを「¥」として扱う
        '\\' => '￥',
        ',' => if punct == 1 || punct == 2 { '，' } else { '、' },
        '.' => if punct == 1 || punct == 3 { '．' } else { '。' },
        _ => h2z(c).unwrap_or(c),
    }
}

fn h2z_key(k: &str) -> String {
    k.chars().map(|c| h2z(c).unwrap_or(c)).collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Elem {
    Ch(char),
    Any,
    Sep,
    Shift(char),
}

#[derive(Clone, Debug)]
enum OutEl {
    Ch(char),
    Any,
}

#[derive(Clone, Debug)]
struct Rule {
    /// 後ろから並べたキー (先頭が最後の要素)
    rev: Vec<Elem>,
    out: Vec<OutEl>,
    any_count: usize,
    key_exact: usize,
}

impl Rule {
    fn match_piece(&self, added: Piece, prev: &[char]) -> Option<String> {
        let mut resolved: Option<Piece> = None;
        for (i, el) in self.rev.iter().enumerate() {
            let p = if i == 0 {
                added
            } else {
                let idx = i - 1;
                if idx >= prev.len() {
                    return None;
                }
                Piece::Ch(prev[idx])
            };
            match el {
                Elem::Ch(c) => {
                    if p != Piece::Ch(*c) {
                        return None;
                    }
                }
                Elem::Sep => {
                    if p != Piece::Sep {
                        return None;
                    }
                }
                Elem::Shift(_) => return None,
                Elem::Any => match resolved {
                    None => resolved = Some(p),
                    Some(x) if x == p => {}
                    _ => return None,
                },
            }
        }
        let mut out = String::new();
        for o in &self.out {
            match o {
                OutEl::Ch(c) => out.push(*c),
                OutEl::Any => {
                    if let Some(Piece::Ch(c)) = resolved {
                        out.push(c);
                    }
                }
            }
        }
        Some(out)
    }
}

fn parse_key(s: &str) -> Vec<Elem> {
    let cs: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < cs.len() {
        if cs[i] == '{' {
            if let Some(rel) = cs[i + 1..].iter().position(|&c| c == '}') {
                let end = i + 1 + rel;
                let tok: String = cs[i + 1..end].iter().collect();
                let el = match tok.as_str() {
                    "composition-separator" => Some(Elem::Sep),
                    "any character" => Some(Elem::Any),
                    "lbracket" => Some(Elem::Ch('{')),
                    "rbracket" => Some(Elem::Ch('}')),
                    "shift 0" => Some(Elem::Shift('0')),
                    "shift _" => Some(Elem::Shift('_')),
                    _ => None,
                };
                if let Some(el) = el {
                    out.push(el);
                    i = end + 1;
                    continue;
                }
            }
        }
        out.push(Elem::Ch(cs[i]));
        i += 1;
    }
    out
}

fn parse_value(s: &str) -> Vec<OutEl> {
    let cs: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < cs.len() {
        if cs[i] == '{' {
            if let Some(rel) = cs[i + 1..].iter().position(|&c| c == '}') {
                let end = i + 1 + rel;
                let tok: String = cs[i + 1..end].iter().collect();
                let el = match tok.as_str() {
                    "any character" => Some(OutEl::Any),
                    "lbracket" => Some(OutEl::Ch('{')),
                    "rbracket" => Some(OutEl::Ch('}')),
                    _ => None,
                };
                if let Some(el) = el {
                    out.push(el);
                    i = end + 1;
                    continue;
                }
            }
        }
        out.push(OutEl::Ch(cs[i]));
        i += 1;
    }
    out
}

fn better(depth: usize, any: usize, key_exact: usize, best: &Option<(usize, usize, usize, String)>) -> bool {
    match best {
        None => true,
        Some((d, a, k, _)) => depth > *d || (depth == *d && (any < *a || (any == *a && key_exact > *k))),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Piece {
    Ch(char),
    Sep,
}

#[derive(Clone, Default)]
pub struct Table {
    /// 後ろから並べた綴り → 出力 (`{any character}` と `{composition-separator}` を含まない物)
    map: HashMap<String, String>,
    rules: Vec<Rule>,
    max_key: usize,
    /// 入門パックを重ねる時の元の表の綴り
    base_keys: HashSet<String>,
    /// Windowsだけの都合 (nn+母音、kk⌫a) を効かせるか
    windows: bool,
}

impl Table {
    /// 標準の表。Mac版の標準ローマ字に、Windowsだけの綴りを足した物。
    pub fn standard() -> Table {
        let pairs = Table::standard_pairs();
        let mut t = Table::default();
        for (k, v) in &pairs {
            t.insert_rule(k, v);
        }
        t.base_keys = default_pairs().iter().map(|(k, _)| k.clone()).collect();
        t.windows = true;
        t
    }

    /// 標準の表の中身 (カスタム入力テーブルの「デフォルト」のベース)。
    pub fn standard_pairs() -> Vec<(String, String)> {
        let mut v: Vec<(String, String)> = BASE.iter().map(|(k, o)| (k.to_string(), o.to_string())).collect();
        for c in SOKUON.chars() {
            v.push((format!("{c}{c}"), format!("っ{c}")));
        }
        let def = default_pairs();
        let is_def = |k: &str| def.iter().any(|(dk, _)| dk == k);
        // Windowsだけの綴りのうち記号を含む物は、h2zで字が変わるのでその形も足す
        let mut extra: Vec<(String, String)> = Vec::new();
        for (k, o) in &v {
            if k.contains('{') || is_def(k) {
                continue;
            }
            let nk = h2z_key(k);
            if nk != *k && !v.iter().any(|(x, _)| x == &nk) && !extra.iter().any(|(x, _)| x == &nk) {
                extra.push((nk, o.clone()));
            }
        }
        v.extend(extra);
        for (k, o) in def {
            if let Some(e) = v.iter_mut().find(|(x, _)| x == k) {
                e.1 = o.clone();
            } else {
                v.push((k.clone(), o.clone()));
            }
        }
        v
    }

    /// 標準の表に、別の表を重ねる (同じキーは上書き)。
    pub fn layered(over: &[(String, String)]) -> Table {
        let mut t = Table::standard();
        for (k, v) in over {
            t.insert(k, v);
        }
        t.windows = !t.extended();
        t
    }

    /// その表だけ (標準の表を混ぜない)。
    pub fn from_pairs(pairs: &[(String, String)]) -> Table {
        let mut t = Table::default();
        for (k, v) in pairs {
            t.insert(k, v);
        }
        t.windows = !t.extended();
        t
    }

    fn insert_rule(&mut self, key: &str, out: &str) {
        let elems = parse_key(key);
        if elems.is_empty() {
            return;
        }
        self.max_key = self.max_key.max(elems.len());
        let outs = parse_value(out);
        let special = elems.iter().any(|e| !matches!(e, Elem::Ch(_)));
        if !special {
            let mut s = String::new();
            for o in &outs {
                if let OutEl::Ch(c) = o {
                    s.push(*c);
                }
            }
            let rev: String = elems.iter().rev().filter_map(|e| match e {
                Elem::Ch(c) => Some(*c),
                _ => None,
            }).collect();
            self.map.insert(rev, s);
            return;
        }
        let any_count = elems.iter().filter(|e| matches!(e, Elem::Any)).count();
        let key_exact = elems.iter().filter(|e| matches!(e, Elem::Shift(_))).count();
        let rev: Vec<Elem> = elems.into_iter().rev().collect();
        let rule = Rule { rev: rev.clone(), out: outs, any_count, key_exact };
        if let Some(r) = self.rules.iter_mut().find(|r| r.rev == rev) {
            *r = rule;
        } else {
            self.rules.push(rule);
        }
    }

    pub fn insert(&mut self, key: &str, out: &str) {
        self.base_keys.insert(key.to_string());
        self.insert_rule(key, out);
    }

    fn lookup_key(&self, key: &str) -> Option<&String> {
        let rev: String = key.chars().rev().collect();
        self.map.get(&rev)
    }

    /// 拡張ローマ字 (AZIKなど) の表か。l・x・q を小さい字以外に使う
    pub fn extended(&self) -> bool {
        ["kz", "q", "kl"].iter().any(|k| self.lookup_key(k).map(|o| !o.is_ascii()).unwrap_or(false))
    }

    /// 1打ごとの動きをMac版とまったく同じにする表か (TUINAZIK・AZIK・ACTと、入門パックを重ねた表)。
    pub fn mac_exact(&self) -> bool {
        !self.windows
    }

    /// 試験用: 初期設定の表を、本家の記録とそのまま比べられる形で返す。
    #[cfg(test)]
    pub fn mac_default_exact() -> Table {
        Table { windows: false, ..Table::mac_default() }
    }

    /// もとの表に同じ綴りがあるか (入門パックを重ねる時だけ見る)。
    pub fn has_base_key(&self, key: &str) -> bool {
        self.base_keys.contains(key)
    }

    /// Mac版の標準ローマ字の表。入門パックは、Windowsだけの綴りの無いこの表に重ねる。
    pub fn mac_default() -> Table {
        let pairs = default_pairs();
        Table::from_pairs(pairs)
    }

    /// 二つ並んだnで「ん」になる表か。
    fn nn_gives_n(&self) -> bool {
        if self.lookup_key("nn").map(|o| o == "ん").unwrap_or(false) {
            return true;
        }
        self.rules.iter().any(|r| {
            r.rev.len() == 2
                && r.rev[0] == Elem::Any
                && r.rev[1] == Elem::Ch('n')
                && matches!(r.out.first(), Some(OutEl::Ch('ん')))
        })
    }

    fn find_match(&self, added: Piece, prev: &[char], scratch: &mut String) -> Option<(usize, String)> {
        let mut best: Option<(usize, usize, usize, String)> = None;
        if let Piece::Ch(c) = added {
            scratch.clear();
            scratch.push(c);
            let maxd = self.max_key.min(prev.len() + 1);
            for d in 1..=maxd {
                if d > 1 {
                    scratch.push(prev[d - 2]);
                }
                if let Some(o) = self.map.get(scratch.as_str()) {
                    if better(d, 0, 0, &best) {
                        best = Some((d, 0, 0, o.clone()));
                    }
                }
            }
        }
        for r in &self.rules {
            if r.rev.len() > prev.len() + 1 {
                continue;
            }
            if let Some(out) = r.match_piece(added, prev) {
                let depth = r.rev.len();
                if better(depth, r.any_count, r.key_exact, &best) {
                    best = Some((depth, r.any_count, r.key_exact, out));
                }
            }
        }
        best.map(|(d, _, _, out)| (d, out))
    }

    /// 入門パックのうち、もとの表に同じ綴りが無い物だけ足す。
    /// 1打でもMac版と違わないように、Windowsだけの都合 (nn+母音など) は切る。
    pub fn add_tuinazik_pack(&mut self) {
        self.windows = false;
        for (k, v) in tuinazik_pack() {
            if !self.has_base_key(k) {
                self.insert(k, v);
            }
        }
    }
}

/// 入力の1字ぶん。読みの字と、その字が決まった時点で打ち終えていたキーの数。
#[derive(Clone, Debug, PartialEq)]
pub struct Unit {
    pub ch: char,
    pub keys_end: usize,
    frozen: bool,
    seg: u32,
    /// 大文字の後に、表を通さず入れた英字か
    raw: bool,
    /// 表記のまま持っている語の番号 (compose.rsのUcと同じ。無ければ0)
    pub word: u32,
}

impl Unit {
    /// compose.rs が読みを直接入れる時の字。表の照合には使わない。
    pub fn new(ch: char, keys_end: usize) -> Unit {
        Unit { ch, keys_end, frozen: true, seg: NO_SEG, raw: false, word: 0 }
    }
}

/// ローマ字の入力の途中の状態。
#[derive(Clone, Default)]
pub struct Romaji {
    pub units: Vec<Unit>,
    pub pending: String,
    pub keys: String,
    pending_segs: Vec<u32>,
    pending_ends: Vec<usize>,
    seg_start: Vec<usize>,
    win: bool,
    /// `nn` で「ん」を出した後に残した `n`。次が母音なら「な行」にし、それ以外なら捨てる (konnichi → こんにち)
    ghost: bool,
    /// 大文字を打った後か。次の記号・数字までの英字を、表を通さずそのまま入れる (本家2.797の動き)。
    /// 大文字を⌫で消しても続き、普通に打った字を⌫で消すと解ける。確定・取り消しではclearで解ける。
    latin: bool,
    scratch: String,
}

impl Romaji {
    pub fn is_empty(&self) -> bool {
        self.units.is_empty() && self.pending.is_empty()
    }

    pub fn kana(&self) -> String {
        self.units.iter().map(|u| u.ch).collect()
    }

    /// 読みと打ちかけのキーを並べた表示。
    pub fn display(&self) -> String {
        format!("{}{}", self.kana(), self.shown_pending())
    }

    /// 表示する打ちかけのキー (`nn` の後に残した `n` は出さない)。
    pub fn shown_pending(&self) -> &str {
        if self.ghost {
            ""
        } else {
            &self.pending
        }
    }

    fn new_seg(&mut self, start_key: usize) -> u32 {
        self.seg_start.push(start_key);
        (self.seg_start.len() - 1) as u32
    }

    fn clamp_keys_end(&self, ke: usize) -> usize {
        let prev = self.units.last().map(|u| u.keys_end).unwrap_or(0);
        ke.max(prev)
    }

    fn flush_pending_to_units(&mut self) {
        if self.pending.is_empty() {
            return;
        }
        let chars: Vec<char> = self.pending.chars().collect();
        let segs = std::mem::take(&mut self.pending_segs);
        let ends = std::mem::take(&mut self.pending_ends);
        self.pending.clear();
        let mut prev = self.units.last().map(|u| u.keys_end).unwrap_or(0);
        for ((ch, seg), end) in chars.into_iter().zip(segs).zip(ends) {
            let ke = end.max(prev);
            prev = ke;
            self.units.push(Unit { ch, keys_end: ke, frozen: false, seg, raw: false, word: 0 });
        }
    }

    fn pop_live(&mut self) -> Option<(char, u32)> {
        if let Some(c) = self.pending.pop() {
            let seg = self.pending_segs.pop().unwrap_or(NO_SEG);
            self.pending_ends.pop();
            return Some((c, seg));
        }
        if let Some(u) = self.units.last() {
            if !u.frozen {
                let u = self.units.pop().unwrap();
                return Some((u.ch, u.seg));
            }
        }
        None
    }

    fn collect_prev_small(&self, limit: usize, buf: &mut [char; 64]) -> usize {
        let mut n = 0;
        for c in self.pending.chars().rev() {
            if n >= limit {
                return n;
            }
            buf[n] = c;
            n += 1;
        }
        for u in self.units.iter().rev() {
            if n >= limit || u.frozen {
                break;
            }
            buf[n] = u.ch;
            n += 1;
        }
        n
    }

    fn collect_prev_vec(&self, limit: usize) -> Vec<char> {
        let mut out = Vec::new();
        for c in self.pending.chars().rev() {
            if out.len() >= limit {
                return out;
            }
            out.push(c);
        }
        for u in self.units.iter().rev() {
            if out.len() >= limit || u.frozen {
                break;
            }
            out.push(u.ch);
        }
        out
    }

    fn append_output(&mut self, out: &str, seg: u32) {
        if out.is_empty() {
            return;
        }
        let chars: Vec<char> = out.chars().collect();
        let trailing = chars.iter().rev().take_while(|c| c.is_ascii_alphabetic()).count();
        let body_len = chars.len() - trailing;
        let keys = self.keys.chars().count();
        if body_len > 0 {
            self.flush_pending_to_units();
            let ke = self.clamp_keys_end(keys.saturating_sub(trailing));
            for &ch in &chars[..body_len] {
                self.units.push(Unit { ch, keys_end: ke, frozen: false, seg, raw: false, word: 0 });
            }
        }
        if trailing > 0 {
            let base = keys.saturating_sub(trailing);
            for (i, &ch) in chars[body_len..].iter().enumerate() {
                self.pending.push(ch);
                self.pending_segs.push(seg);
                self.pending_ends.push(base + 1 + i);
            }
        }
    }

    /// 表に1つ渡す。合う物があれば置き換え、無ければ字を足す。
    fn apply_piece(&mut self, t: &Table, piece: Piece, is_key: bool) -> bool {
        let limit = t.max_key.saturating_sub(1);
        let mut prev_small = ['\0'; 64];
        let found;
        if limit <= 64 {
            let n = self.collect_prev_small(limit, &mut prev_small);
            let mut scratch = std::mem::take(&mut self.scratch);
            found = t.find_match(piece, &prev_small[..n], &mut scratch);
            self.scratch = scratch;
        } else {
            let prev_heap = self.collect_prev_vec(limit);
            let mut scratch = std::mem::take(&mut self.scratch);
            found = t.find_match(piece, &prev_heap, &mut scratch);
            self.scratch = scratch;
        }
        if let Some((depth, out)) = found {
            let deleted = depth.saturating_sub(1);
            let mut merged: Option<u32> = None;
            for _ in 0..deleted {
                if let Some((_, seg)) = self.pop_live() {
                    merged = Some(seg);
                }
            }
            let keys = self.keys.chars().count();
            let seg = merged.unwrap_or_else(|| self.new_seg(if is_key { keys.saturating_sub(1) } else { keys }));
            self.append_output(&out, seg);
            return true;
        }
        match piece {
            Piece::Ch(c) => {
                let keys = self.keys.chars().count();
                let seg = self.new_seg(if is_key { keys.saturating_sub(1) } else { keys });
                if c.is_ascii_alphabetic() {
                    self.pending.push(c);
                    self.pending_segs.push(seg);
                    self.pending_ends.push(keys);
                } else {
                    self.flush_pending_to_units();
                    let ke = self.clamp_keys_end(keys);
                    self.units.push(Unit { ch: c, keys_end: ke, frozen: false, seg, raw: false, word: 0 });
                }
            }
            Piece::Sep => {}
        }
        false
    }

    /// キーを1つ打つ。
    pub fn push(&mut self, t: &Table, c: char) {
        self.push_styled(t, c, 0);
    }

    /// キーを1つ打つ (句読点の設定つき)。
    pub fn push_styled(&mut self, t: &Table, c: char, punct: u8) {
        self.win = t.windows;
        self.keys.push(c);
        // Shift+英字の後の小文字は、英字のまま入れる (iPhone)
        if self.latin && c.is_ascii_lowercase() {
            self.flush_pending_to_units();
            let keys = self.keys.chars().count();
            self.units.push(Unit { ch: c, keys_end: keys, frozen: true, seg: NO_SEG, raw: true, word: 0 });
            return;
        }
        self.latin = c.is_ascii_uppercase();
        self.feed(t, intended(c, punct));
    }

    /// 表を使わず、その字をそのまま読みに置く (Shift+英字の大文字など)。
    pub fn push_literal(&mut self, c: char) {
        self.latin = c.is_ascii_uppercase();
        if self.ghost {
            self.ghost = false;
            self.pending.pop();
            self.pending_segs.pop();
            self.pending_ends.pop();
        }
        self.keys.push(c);
        let keys = self.keys.chars().count();
        self.flush_pending_to_units();
        self.units.push(Unit { ch: c, keys_end: keys, frozen: true, seg: NO_SEG, raw: false, word: 0 });
    }

    fn feed(&mut self, t: &Table, c: char) {
        if self.ghost {
            self.ghost = false;
            if !matches!(c, 'a' | 'i' | 'u' | 'e' | 'o') {
                self.pending.pop();
                self.pending_segs.pop();
                self.pending_ends.pop();
            }
        }
        // Windowsの都合: nn+母音でな行を打てるように、nnの後のnを隠して残す
        if t.windows && c == 'n' && self.pending == "n" && t.nn_gives_n() {
            let seg = self.pending_segs.pop().unwrap_or(NO_SEG);
            self.pending_ends.pop();
            self.pending.pop();
            let keys = self.keys.chars().count();
            let ke = self.clamp_keys_end(keys);
            self.units.push(Unit { ch: 'ん', keys_end: ke, frozen: false, seg, raw: false, word: 0 });
            let gseg = self.new_seg(keys.saturating_sub(1));
            self.pending.push('n');
            self.pending_segs.push(gseg);
            self.pending_ends.push(keys);
            self.ghost = true;
            return;
        }
        self.apply_piece(t, Piece::Ch(c), true);
    }

    /// 打ちかけのキーを確定させる (変換・確定の前)。`n` は「ん」に、ほかは英字のまま読みに入れる。
    pub fn flush(&mut self, t: &Table) {
        self.win = t.windows;
        if self.ghost {
            self.ghost = false;
            self.pending.pop();
            self.pending_segs.pop();
            self.pending_ends.pop();
        }
        self.apply_piece(t, Piece::Sep, false);
        self.flush_pending_to_units();
    }

    /// 打ちかけのキーを読みに入れる。カーソルを動かす時・ひらがなやカタカナの形にする時。
    /// 本家と同じ動きの表では、`n` も「ん」にせず英字のまま入れる。
    pub fn freeze_pending(&mut self, t: &Table) {
        if t.windows {
            self.flush(t);
            return;
        }
        if self.ghost {
            self.ghost = false;
            self.pending.pop();
            self.pending_segs.pop();
            self.pending_ends.pop();
        }
        self.flush_pending_to_units();
    }

    /// 末尾を1つ消す。打ちかけのキーがあればそれを、無ければ読みの最後の字を。
    pub fn backspace(&mut self) {
        let last = self.pending.chars().last().map(|c| (c, false)).or_else(|| self.units.last().map(|u| (u.ch, u.raw)));
        if let Some((c, raw)) = last {
            self.latin = self.latin && (raw || c.is_ascii_uppercase());
            // Windows向けの表では、英字を全部消したらローマ字に戻す (Shiftの押し間違いを消した後に英字のままにならない)
            if self.win && c.is_ascii_uppercase() {
                let n = self.units.len();
                self.latin = self.latin && n >= 2 && self.units[n - 2].ch.is_ascii_alphabetic() && self.units[n - 2].frozen;
            }
        }
        if self.ghost {
            self.ghost = false;
            self.pending.pop();
            self.pending_segs.pop();
            self.pending_ends.pop();
            self.units.pop();
            self.keys.pop();
            let keys = self.keys.chars().count();
            let seg = self.new_seg(keys.saturating_sub(1));
            self.pending.push('n');
            self.pending_segs.push(seg);
            self.pending_ends.push(keys);
            return;
        }
        if !self.pending.is_empty() {
            let Some(popped) = self.pending.pop() else { return };
            let seg = self.pending_segs.pop().unwrap_or(NO_SEG);
            self.pending_ends.pop();
            self.keys.pop();
            let live = self.keys.chars().count();
            // Windowsの都合: kk⌫a で「か」にできるよう「っ」を戻す
            if self.win && self.pending.is_empty() {
                if let Some(u) = self.units.last() {
                    if !u.frozen && u.ch == 'っ' && u.keys_end == live {
                        self.units.pop();
                        let seg = self.new_seg(live.saturating_sub(1));
                        self.pending.push(popped);
                        self.pending_segs.push(seg);
                        self.pending_ends.push(live);
                        return;
                    }
                }
            }
            let leftover_pending = self.pending_segs.last().copied() == Some(seg);
            let leftover_units = self.units.last().map(|u| !u.frozen && u.seg == seg).unwrap_or(false);
            if leftover_pending || leftover_units {
                self.freeze_segment(seg);
            }
            return;
        }
        let Some(u) = self.units.pop() else { return };
        if u.frozen {
            let keep = self.units.last().map(|x| x.keys_end).unwrap_or(0);
            self.keys = self.keys.chars().take(keep).collect();
            return;
        }
        let seg = u.seg;
        for x in self.units.iter_mut().rev() {
            if !x.frozen && x.seg == seg {
                x.frozen = true;
            } else {
                break;
            }
        }
        let keep = self.units.last().map(|x| x.keys_end).unwrap_or(0);
        self.keys = self.keys.chars().take(keep).collect();
    }

    fn freeze_segment(&mut self, seg: u32) {
        if !self.pending.is_empty() {
            let chars: Vec<char> = self.pending.chars().collect();
            let segs = std::mem::take(&mut self.pending_segs);
            let ends = std::mem::take(&mut self.pending_ends);
            self.pending.clear();
            let mut prev = self.units.last().map(|u| u.keys_end).unwrap_or(0);
            for ((ch, s), end) in chars.into_iter().zip(segs).zip(ends) {
                let ke = end.max(prev);
                prev = ke;
                self.units.push(Unit { ch, keys_end: ke, frozen: s == seg, seg: s, raw: false, word: 0 });
            }
        }
        for u in self.units.iter_mut().rev() {
            if u.seg == seg {
                u.frozen = true;
            } else {
                break;
            }
        }
    }

    /// 読みの各字がキーの何打目までで決まったか (エンジンのset_keys用)。
    pub fn span_ends(&self) -> Vec<i32> {
        self.units.iter().map(|u| u.keys_end as i32).collect()
    }

    pub fn clear(&mut self) {
        *self = Romaji::default();
    }
}

fn parse_sections(text: &str) -> Vec<(String, Vec<(String, String)>)> {
    let mut out: Vec<(String, Vec<(String, String)>)> = Vec::new();
    for raw in text.lines() {
        let line = raw.trim_end_matches('\r');
        if line.starts_with("# ") || line.is_empty() {
            continue;
        }
        if let Some(name) = line.strip_prefix('#') {
            out.push((name.trim().to_string(), Vec::new()));
            continue;
        }
        if let Some((k, v)) = line.split_once('\t') {
            if !k.is_empty() {
                if let Some(last) = out.last_mut() {
                    last.1.push((k.to_string(), v.to_string()));
                }
            }
        }
    }
    out
}

fn sections() -> &'static Vec<(String, Vec<(String, String)>)> {
    static S: OnceLock<Vec<(String, Vec<(String, String)>)>> = OnceLock::new();
    S.get_or_init(|| parse_sections(include_str!("../data/romaji_tables.tsv")))
}

/// Mac版の標準ローマ字のベース。
fn default_pairs() -> &'static [(String, String)] {
    static D: OnceLock<Vec<(String, String)>> = OnceLock::new();
    D.get_or_init(|| {
        sections()
            .iter()
            .find(|(n, _)| n == "default")
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    })
}

/// TUINAZIK入門パックで足す特殊拡張 (本家2.874の357件)。
/// 本家の本体に埋まっている一覧を `tuinazik_pack.tsv` に取り出して、そのまま使う。
pub fn tuinazik_pack() -> &'static [(String, String)] {
    static PACK: OnceLock<Vec<(String, String)>> = OnceLock::new();
    PACK.get_or_init(|| {
        include_str!("../data/tuinazik_pack.tsv")
            .lines()
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .filter_map(|l| l.split_once('\t').map(|(k, v)| (k.to_string(), v.to_string())))
            .collect()
    })
}

/// その表の名前で入門パックが効くか。TUINAZIKは元々入っているので追加せず、ACTとかな入力では効かない。
pub fn tuinazik_pack_applies(table_name: &str) -> bool {
    !matches!(table_name, "tuinazik" | "act" | "kana_jis" | "kana_us")
}

/// TuinazooKeyの配布物から取り出した表 (10種)。読み込めた順。
/// 同梱の表 (名前, 行)。名前: tuinazik azik act mozc msime kotoeri kawasemi egbridge vje atok mac
pub fn bundled_tables() -> Vec<(String, Vec<(String, String)>)> {
    sections()
        .iter()
        .filter(|(n, _)| n != "default")
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(t: &Table, keys: &str) -> String {
        let mut r = Romaji::default();
        for c in keys.chars() {
            r.push(t, c);
        }
        r.flush(t);
        r.kana()
    }

    #[test]
    fn standard_romaji() {
        let t = Table::standard();
        assert_eq!(run(&t, "kyouhaiitenkidesune"), "きょうはいいてんきですね");
        assert_eq!(run(&t, "kitte"), "きって");
        assert_eq!(run(&t, "konnnichiha"), "こんにちは");
        assert_eq!(run(&t, "konnichiha"), "こんにちは");
        assert_eq!(run(&t, "shinbun"), "しんぶん");
        assert_eq!(run(&t, "kanya"), "かにゃ");
        assert_eq!(run(&t, "kan'ya"), "かんや");
        assert_eq!(run(&t, "hon"), "ほん");
        assert_eq!(run(&t, "ti-zu"), "ちーず");
        assert_eq!(run(&t, "a."), "あ。");
        assert_eq!(run(&t, "github"), "ぎてゅb");
        assert_eq!(run(&t, "konna"), "こんな");
        assert_eq!(run(&t, "honnyaku"), "ほんやく");
        assert_eq!(run(&t, "sannkaku"), "さんかく");
        assert_eq!(run(&t, "2000en"), "2000えん");
        assert_eq!(run(&t, "qu"), "くぅ");
        assert_eq!(run(&t, "xka"), "ゕ");
        assert_eq!(run(&t, "lke"), "ゖ");
        assert_eq!(run(&t, "kwi"), "くぃ");
        assert_eq!(run(&t, "ny"), "ny");
        assert_eq!(run(&t, ";"), "；");
        assert_eq!(run(&t, "@"), "＠");
    }

    #[test]
    fn display_keeps_pending() {
        let t = Table::standard();
        let mut r = Romaji::default();
        for c in "kak".chars() {
            r.push(&t, c);
        }
        assert_eq!(r.display(), "かk");
        r.backspace();
        assert_eq!(r.display(), "か");
        r.backspace();
        assert_eq!(r.display(), "");
        assert_eq!(r.keys, "");
    }

    #[test]
    fn span_ends_follow_keys() {
        let t = Table::standard();
        let mut r = Romaji::default();
        for c in "kitte".chars() {
            r.push(&t, c);
        }
        assert_eq!(r.kana(), "きって");
        assert_eq!(r.span_ends(), vec![2, 3, 5]);
    }

    fn named(id: &str) -> Table {
        let tables = bundled_tables();
        let (_, pairs) = tables.iter().find(|(n, _)| n == id).unwrap();
        Table::from_pairs(pairs)
    }

    #[test]
    fn bundled_tables_load() {
        let tables = bundled_tables();
        let names: Vec<&str> = tables.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["tuinazik", "azik", "act", "mozc", "msime", "kotoeri", "kawasemi", "egbridge", "vje", "atok", "mac"]);
        assert_eq!(run(&named("msime"), "kakki"), "かっき");
        assert_eq!(run(&named("msime"), "konnnichiha"), "こんにちは");
        assert_eq!(run(&named("mozc"), "zh"), "←");
        for name in &names {
            let t = named(name);
            let ext = matches!(*name, "tuinazik" | "azik" | "act");
            assert_eq!(t.extended(), ext, "{name}");
            assert_eq!(t.windows, !ext, "{name}");
        }
        let s = Table::standard();
        assert!(!s.extended());
        assert!(s.windows);
    }

    #[test]
    fn tuinazik_pack_special_extensions() {
        let pack = tuinazik_pack();
        assert_eq!(pack.len(), 357);
        assert!(pack.iter().any(|(k, v)| k == "dr" && v == "である"));
        assert!(pack.iter().any(|(k, v)| k == "tst" && v == "として"));
        assert!(!pack.iter().any(|(k, _)| k == "tg"));
        assert!(tuinazik_pack_applies("standard"));
        assert!(!tuinazik_pack_applies("tuinazik"));
        assert!(!tuinazik_pack_applies("act"));
        assert!(!tuinazik_pack_applies("kana_jis"));
        assert!(!tuinazik_pack_applies("kana_us"));
        let mut t = Table::standard();
        t.add_tuinazik_pack();
        assert_eq!(run(&t, "kt"), "こと");
        assert_eq!(run(&t, "jb"), "じぶん");
        assert_eq!(run(&t, "@n"), "なるほど");
        assert_eq!(run(&t, "dr"), "である");
        assert_eq!(run(&t, "tst"), "として");
        assert_eq!(run(&t, "h;"), "本当");
    }

    #[test]
    fn tuinazik_pack_skips_only_same_key() {
        // 同じ綴りがある物だけ足さない
        let mut a = Table::from_pairs(&[("kt".into(), "テスト".into())]);
        a.add_tuinazik_pack();
        assert_eq!(run(&a, "kt"), "テスト");
        assert_eq!(run(&a, "jb"), "じぶん");
        assert_eq!(run(&a, "tst"), "として");
        // 途中まで同じだけの物は足す (k があっても kr を足す)
        let mut b = Table::from_pairs(&[("k".into(), "か".into())]);
        b.add_tuinazik_pack();
        assert_eq!(run(&b, "k"), "か");
        assert_eq!(b.lookup_key("kr").map(|s| s.as_str()), Some("から"));
    }

    #[test]
    fn tuinazik_table_has_extensions() {
        // 本家2.797の本体に入っているTUINAZIKの表
        let t = named("tuinazik");
        assert_eq!(run(&t, "kt"), "こと");
        assert_eq!(run(&t, "jb"), "じぶん");
        assert_eq!(run(&t, "h;"), "本当");
        assert_eq!(run(&t, "tst"), "として");
        assert_eq!(run(&t, "dr"), "である");
        assert_eq!(run(&t, ";"), "っ");
        assert_eq!(run(&t, "@;"), "いたしました");
        assert_eq!(run(&t, "kz"), "かん");
        assert_eq!(run(&t, "lwa"), "ぇいあ");
        assert_eq!(run(&t, "qu"), "んう");
    }

    #[test]
    fn dedicated_spellings() {
        // VJEはcu→きゅ、AZIKはkz→かん・q→ん
        assert_eq!(run(&named("vje"), "cu"), "きゅ");
        assert_eq!(run(&named("azik"), "kz"), "かん");
        assert_eq!(run(&named("azik"), "q"), "ん");
        // ことえりの表にcaは無いので、cは打ったまま残る
        assert!(run(&named("kotoeri"), "ka").ends_with('か'));
        // かわせみ・EGBRIDGEのnn→ん でも「こんにちは」は打てる
        assert_eq!(run(&named("kawasemi"), "konnichiha"), "こんにちは");
        assert_eq!(run(&named("egbridge"), "konnnichiha"), "こんにちは");
    }

    #[test]
    fn punctuation_style_changes_piece() {
        let mut t = Table::mac_default();
        t.windows = false;
        for (style, want) in [(0u8, "、。"), (1, "，．"), (2, "，。"), (3, "、．")] {
            let mut r = Romaji::default();
            r.push_styled(&t, ',', style);
            r.push_styled(&t, '.', style);
            assert_eq!(r.display(), want);
        }
        // 表に全角の句読点の行があれば、そちらが優先される (本家の表と同じ)
        let tz = named("tuinazik");
        let mut r = Romaji::default();
        r.push_styled(&tz, ',', 1);
        assert_eq!(r.display(), "、");
    }

    #[test]
    fn backspace_freezes_rest_of_segment() {
        let mut t = Table::standard();
        t.windows = false;
        let mut r = Romaji::default();
        for c in "kitte".chars() {
            r.push(&t, c);
        }
        assert_eq!(r.display(), "きって");
        r.backspace();
        assert_eq!(r.display(), "きっ");
        r.push(&t, 'e');
        assert_eq!(r.display(), "きっえ");
    }

    #[test]
    fn mac_default_and_options() {
        let mut t = Table::mac_default();
        t.windows = false;
        assert_eq!(run(&t, "konnichiha"), "こんいちは");
        assert_eq!(run(&t, "konnnichiha"), "こんにちは");
        assert_eq!(run(&t, "lwa"), "ゎ");
        assert_eq!(run(&t, "n'"), "ん’");
        // Windowsの都合を切ると nn の後に母音でな行にならない (こんに + 打ちかけ)
        let mut s = Table::standard();
        s.windows = false;
        assert_eq!(run(&s, "konnichiha"), "こんいちは");
        assert_eq!(run(&s, "konnnichiha"), "こんにちは");
        // 都合がオンなら kk⌫a は「か」
        let t2 = Table::standard();
        let mut r = Romaji::default();
        for c in "kk".chars() {
            r.push(&t2, c);
        }
        r.backspace();
        r.push(&t2, 'a');
        assert_eq!(r.display(), "か");
        // 標準ローマ字 + 入門パック (Mac版の記録と同じ)
        let mut dp = Table::mac_default();
        dp.windows = false;
        dp.add_tuinazik_pack();
        assert_eq!(run(&dp, "kt"), "こと");
        assert_eq!(run(&dp, "kz"), "kz");
        assert_eq!(run(&dp, "h;"), "本当");
        assert_eq!(run(&dp, ";"), "っ");
        assert_eq!(run(&dp, "cu"), "く");
        assert_eq!(run(&dp, "la"), "ぁ");
        assert_eq!(run(&dp, "qu"), "くぅ");
        assert_eq!(run(&dp, "lwa"), "ゎ");
        assert_eq!(run(&dp, "ka"), "か");
        assert_eq!(run(&dp, "@;"), "いたしました");
        assert_eq!(run(&dp, "q"), "q");
    }

    struct Rec {
        seq: String,
        steps: Vec<(String, String, String)>,
    }

    fn unescape(s: &str) -> String {
        let mut out = String::new();
        let mut it = s.chars();
        while let Some(c) = it.next() {
            if c == '\\' {
                match it.next() {
                    Some('t') => out.push('\t'),
                    Some('n') => out.push('\n'),
                    Some('r') => out.push('\r'),
                    Some('|') => out.push('|'),
                    Some('\\') => out.push('\\'),
                    Some(x) => {
                        out.push('\\');
                        out.push(x);
                    }
                    None => out.push('\\'),
                }
            } else {
                out.push(c);
            }
        }
        out
    }

    fn split_record_fields(s: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut cur = String::new();
        let mut it = s.chars();
        while let Some(c) = it.next() {
            if c == '\\' {
                cur.push(c);
                if let Some(n) = it.next() {
                    cur.push(n);
                }
            } else if c == '\t' {
                out.push(std::mem::take(&mut cur));
            } else {
                cur.push(c);
            }
        }
        out.push(cur);
        out
    }

    fn parse_rec(line: &str) -> Option<Rec> {
        let cols = split_record_fields(line);
        if cols.len() < 2 {
            return None;
        }
        let seq = unescape(&cols[0]);
        let mut steps = Vec::new();
        for c in &cols[1..] {
            let v = unescape(c);
            let mut p = v.splitn(3, '|');
            let committed = p.next().unwrap_or("").to_string();
            let marked = p.next().unwrap_or("").to_string();
            let handled = p.next().unwrap_or("").to_string();
            steps.push((committed, marked, handled));
        }
        Some(Rec { seq, steps })
    }

    fn parse_tokens(seq: &str) -> Vec<String> {
        let toks = ["<bs>", "<space>", "<enter>", "<esc>", "<left>", "<right>"];
        let mut out = Vec::new();
        let mut i = 0;
        let b = seq.as_bytes();
        while i < seq.len() {
            let rest = &seq[i..];
            if rest.starts_with('<') {
                if let Some(t) = toks.iter().find(|t| rest.starts_with(**t)) {
                    out.push((*t).to_string());
                    i += t.len();
                    continue;
                }
            }
            let c = rest.chars().next().unwrap();
            out.push(c.to_string());
            i += c.len_utf8();
            let _ = b;
        }
        out
    }

    fn recorded_config(stem: &str) -> Option<(String, bool)> {
        let s = ["_all", "_m", "_x", "_s", "_u", "_v"].iter().find_map(|e| stem.strip_suffix(e))?;
        let (base, pack) = match s.strip_suffix("_pack") {
            Some(b) => (b, true),
            None => (s, false),
        };
        let base = match base {
            "custom" => "tuinazik",
            x => x,
        };
        match base {
            "default" | "tuinazik" | "azik" | "act" | "mozc" | "msime" | "kotoeri" | "kawasemi" | "egbridge" | "vje" | "atok" | "mac" => Some((base.to_string(), pack)),
            _ => None,
        }
    }

    fn replay_file(text: &str, mut table: Table, mismatches: &mut Vec<(String, String)>) {
        table.windows = false;
        for line in text.lines() {
            let line = line.trim_end_matches('\r');
            if line.is_empty() {
                continue;
            }
            let Some(rec) = parse_rec(line) else { continue };
            let toks = parse_tokens(&rec.seq);
            let mut r = Romaji::default();
            let mut bad = None;
            for (i, tok) in toks.iter().enumerate() {
                if i >= rec.steps.len() {
                    break;
                }
                match tok.as_str() {
                    "<space>" | "<enter>" | "<esc>" => break,
                    "<bs>" => r.backspace(),
                    "<left>" | "<right>" => break,
                    _ => {
                        for ch in tok.chars() {
                            r.push(&table, ch);
                        }
                    }
                }
                let shown = r.display();
                let (_, marked, _) = &rec.steps[i];
                if &shown != marked {
                    bad = Some((rec.seq.clone(), format!("{tok} -> {:?} (want {:?})", shown, marked)));
                    break;
                }
            }
            if let Some(b) = bad {
                mismatches.push(b);
            }
        }
    }

    #[test]
    fn replay_mac_tsv() {
        let Ok(dir) = std::env::var("TZK_MAC_TSV") else { return };
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(_) => return,
        };
        let mut files: Vec<_> = entries.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().map(|x| x == "tsv").unwrap_or(false)).collect();
        files.sort();
        let mut total = 0usize;
        let mut mismatches: Vec<(String, String)> = Vec::new();
        for path in files {
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            let Some((name, pack)) = recorded_config(stem) else { continue };
            let mut table = if name == "default" { Table::mac_default() } else { named(&name) };
            if pack {
                table.add_tuinazik_pack();
            }
            let text = match std::fs::read_to_string(&path) {
                Ok(t) => t,
                Err(_) => continue,
            };
            let before = mismatches.len();
            eprintln!("{stem}: {}行", text.lines().count());
            replay_file(&text, table, &mut mismatches);
            let n = mismatches.len() - before;
            total += n;
            if n > 0 {
                eprintln!("{}: {} mismatches", stem, n);
            }
        }
        if !mismatches.is_empty() {
            for (seq, msg) in mismatches.iter().take(80) {
                eprintln!("{seq}: {msg}");
            }
            panic!("Mac の記録と {} 件違う (全 {} 本)", total, total);
        }
    }

    #[test]
    fn replay_fixture() {
        let fixture = include_str!("../data/mac_recorded.tsv");
        let mut mismatches: Vec<(String, String)> = Vec::new();
        let mut cur: Option<(String, bool, Table)> = None;
        for line in fixture.lines() {
            if line.is_empty() {
                continue;
            }
            let mut it = line.splitn(3, '\t');
            let name = it.next().unwrap_or("");
            let pack = it.next().unwrap_or("0") == "1";
            let rest = it.next().unwrap_or("");
            let need = cur.as_ref().map(|(n, p, _)| n.as_str() != name || *p != pack).unwrap_or(true);
            if need {
                let mut table = if name == "default" { Table::mac_default() } else { named(name) };
                if pack {
                    table.add_tuinazik_pack();
                }
                cur = Some((name.to_string(), pack, table));
            }
            if let Some((_, _, table)) = cur.as_ref() {
                let text = format!("{}\n", rest);
                replay_file(&text, table.clone(), &mut mismatches);
            }
        }
        if !mismatches.is_empty() {
            for (seq, msg) in mismatches.iter().take(40) {
                eprintln!("{seq}: {msg}");
            }
            panic!("記録の写しと {} 件違う", mismatches.len());
        }
    }
}
