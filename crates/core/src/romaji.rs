//! ローマ字 → かな。
//!
//! 表は「キーの並び → 出力」の対。出力の末尾の英字は、まだ打ちかけのキーとして残す (`kk` → `っk`)。
//! キーの末尾の `{any character}` は任意の1字に当たり、出力の `{any character}` がその字になる
//! (`n{any character}` → `ん{any character}`)。azooKeyとTuinazooKeyのカスタム入力テーブルと同じ形。

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

const ANY: &str = "{any character}";
const SEP: &str = "{composition-separator}";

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

#[derive(Clone, Default)]
pub struct Table {
    map: HashMap<String, String>,
    prefixes: HashSet<String>,
    /// キーの末尾が {any character} のもの: 前の部分 → 出力の型
    any: HashMap<String, String>,
}

impl Table {
    /// 標準の表。
    pub fn standard() -> Table {
        let mut t = Table::default();
        for (k, v) in BASE {
            t.insert(k, v);
        }
        for c in SOKUON.chars() {
            let k = format!("{c}{c}");
            t.insert(&k, &format!("っ{c}"));
        }
        t
    }

    /// 標準の表の中身 (カスタム入力テーブルの「デフォルト」のベース)。
    pub fn standard_pairs() -> Vec<(String, String)> {
        let mut v: Vec<(String, String)> = BASE.iter().map(|(k, o)| (k.to_string(), o.to_string())).collect();
        for c in SOKUON.chars() {
            v.push((format!("{c}{c}"), format!("っ{c}")));
        }
        v
    }

    /// 標準の表に、別の表を重ねる (同じキーは上書き)。
    pub fn layered(over: &[(String, String)]) -> Table {
        let mut t = Table::standard();
        for (k, v) in over {
            t.insert(k, v);
        }
        t
    }

    /// その表だけ (標準の表を混ぜない)。
    pub fn from_pairs(pairs: &[(String, String)]) -> Table {
        let mut t = Table::default();
        for (k, v) in pairs {
            t.insert(k, v);
        }
        t
    }

    pub fn insert(&mut self, key: &str, out: &str) {
        if let Some(head) = key.strip_suffix(ANY) {
            self.any.insert(head.to_string(), out.to_string());
            for i in 1..=head.len() {
                self.prefixes.insert(head[..i].to_string());
            }
            return;
        }
        if key.contains(SEP) {
            // {composition-separator} は確定の時に見る
            self.map.insert(key.to_string(), out.to_string());
            return;
        }
        self.map.insert(key.to_string(), out.to_string());
        for (i, _) in key.char_indices().skip(1) {
            self.prefixes.insert(key[..i].to_string());
        }
    }

    fn exact(&self, s: &str) -> Option<&String> {
        self.map.get(s)
    }

    /// 拡張ローマ字 (AZIKなど) の表か。l・x・q を小さい字以外に使う
    pub fn extended(&self) -> bool {
        ["kz", "q", "kl"].iter().any(|k| self.map.get(*k).map(|o| !o.is_ascii()).unwrap_or(false))
    }

    /// sより長いキーがあるか (sで始まる)。
    fn longer(&self, s: &str) -> bool {
        self.prefixes.contains(s)
    }

    /// keyを足すと、今の表の綴りとぶつかるか。
    /// 同じ綴りがある、keyが今の綴りの途中までと同じ (今の綴りがkeyで始まる)、
    /// または今の綴りがkeyの途中までと同じ (keyが今の綴りで始まる) 時に真。
    pub fn conflicts(&self, key: &str) -> bool {
        if key.contains(SEP) || key.ends_with(ANY) {
            return true;
        }
        if self.map.contains_key(key) || self.any.contains_key(key) {
            return true;
        }
        if self.prefixes.contains(key) {
            return true;
        }
        for (i, _) in key.char_indices().skip(1) {
            let p = &key[..i];
            if self.map.contains_key(p) || self.any.contains_key(p) {
                return true;
            }
        }
        false
    }

    /// TUINAZIK入門パックの特殊拡張を、ぶつからない物だけ足す。
    pub fn add_tuinazik_pack(&mut self) {
        let conflicts: Vec<bool> = tuinazik_pack().iter().map(|(k, _)| self.conflicts(k)).collect();
        for ((k, v), bad) in tuinazik_pack().iter().zip(conflicts) {
            if !bad {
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
}

/// ローマ字の入力の途中の状態。
#[derive(Clone, Default)]
pub struct Romaji {
    pub units: Vec<Unit>,
    pub pending: String,
    pub keys: String,
    /// `nn` で「ん」を出した後に残した `n`。次が母音なら「な行」にし、それ以外なら捨てる (konnichi → こんにち)
    ghost: bool,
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

    fn emit(&mut self, out: &str) {
        let keys = self.keys.chars().count();
        // 出力の末尾の英字は打ちかけのキーに戻す
        let split = out
            .char_indices()
            .rev()
            .take_while(|(_, c)| c.is_ascii_alphabetic())
            .last()
            .map(|(i, _)| i)
            .unwrap_or(out.len());
        let (kana, rest) = out.split_at(split);
        for ch in kana.chars() {
            self.units.push(Unit { ch, keys_end: keys - rest.chars().count() });
        }
        self.pending = rest.to_string();
    }

    /// キーを1つ打つ。
    pub fn push(&mut self, t: &Table, c: char) {
        self.keys.push(c);
        let c = c.to_ascii_lowercase();
        self.feed(t, c);
    }

    /// 表を使わず、その字をそのまま読みに置く (Shift+英字の大文字など)。
    pub fn push_literal(&mut self, c: char) {
        self.keys.push(c);
        let keys = self.keys.chars().count();
        self.units.push(Unit { ch: c, keys_end: keys });
    }

    fn feed(&mut self, t: &Table, c: char) {
        if self.ghost {
            self.ghost = false;
            if !matches!(c, 'a' | 'i' | 'u' | 'e' | 'o') {
                self.pending.clear();
            }
        }
        let s = format!("{}{}", self.pending, c);
        // nnは「ん」。表にnnの行が無くても、n{any character} で「ん」を出す表 (MS-IME・Mozcほか) なら同じに扱う
        let nn_is_n = t.exact("nn").map(|o| o == "ん").unwrap_or(false) || t.any.get("n").map(|o| o.starts_with('ん')).unwrap_or(false);
        if s == "nn" && nn_is_n {
            self.pending.clear();
            self.emit("ん");
            self.pending = "n".into();
            self.ghost = true;
            return;
        }
        if t.longer(&s) {
            self.pending = s;
            return;
        }
        if let Some(out) = t.exact(&s).cloned() {
            self.pending.clear();
            self.emit(&out);
            return;
        }
        // sでは何にも当たらない: 打ちかけの部分を先に片付けてからcを打ち直す
        if !self.pending.is_empty() {
            let p = std::mem::take(&mut self.pending);
            if let Some(tpl) = t.any.get(&p).cloned() {
                let out = tpl.replace(ANY, "");
                self.emit(&out);
                // {any character} の字は打ち直す
                let pend = std::mem::take(&mut self.pending);
                for pc in pend.chars() {
                    self.feed(t, pc);
                }
                self.feed(t, c);
                return;
            }
            if let Some(out) = t.exact(&p).cloned() {
                self.emit(&out);
                let pend = std::mem::take(&mut self.pending);
                for pc in pend.chars() {
                    self.feed(t, pc);
                }
                self.feed(t, c);
                return;
            }
            // 当たらないキーはそのまま英字として残す
            let mut chars = p.chars();
            if let Some(first) = chars.next() {
                self.emit_literal(first);
                let rest: String = chars.collect();
                for pc in rest.chars() {
                    self.feed(t, pc);
                }
            }
            self.feed(t, c);
            return;
        }
        // 表に無い1字
        if t.any.contains_key(&s) || t.longer(&s) {
            self.pending = s;
        } else {
            self.emit_literal(c);
        }
    }

    fn emit_literal(&mut self, c: char) {
        let keys = self.keys.chars().count();
        self.units.push(Unit { ch: c, keys_end: keys - self.pending.chars().count() });
    }

    /// 打ちかけのキーを確定させる (変換・確定の前)。`n` は「ん」に、ほかは英字のまま読みに入れる。
    pub fn flush(&mut self, t: &Table) {
        if self.ghost {
            self.ghost = false;
            self.pending.clear();
        }
        if self.pending.is_empty() {
            return;
        }
        let p = std::mem::take(&mut self.pending);
        let sep = format!("{p}{SEP}");
        if let Some(out) = t.exact(&sep).cloned().or_else(|| t.exact(&p).cloned()) {
            let keys = self.keys.chars().count();
            for ch in out.chars().filter(|c| !c.is_ascii_alphabetic()) {
                self.units.push(Unit { ch, keys_end: keys });
            }
            return;
        }
        let keys = self.keys.chars().count();
        for ch in p.chars() {
            self.units.push(Unit { ch, keys_end: keys });
        }
    }

    /// 末尾を1つ消す。打ちかけのキーがあればそれを、無ければ読みの最後の字を。
    pub fn backspace(&mut self) {
        if self.ghost {
            // 「ん」を消し、最初の n は打ちかけに戻す (n n ⌫ a で「な」)
            self.ghost = false;
            self.units.pop();
            self.keys.pop();
            self.pending = "n".into();
            return;
        }
        if self.pending.pop().is_some() {
            self.keys.pop();
            // 「っk」の k を消した時は「っ」も戻し、打ちかけの k に戻す (k k ⌫ a で「か」)
            if self.pending.is_empty() {
                let live = self.keys.chars().count();
                if self.units.last().map(|u| u.ch == 'っ' && u.keys_end == live).unwrap_or(false) {
                    self.units.pop();
                    self.pending = self.keys.clone();
                }
            }
            return;
        }
        if let Some(u) = self.units.pop() {
            let keep = self.units.last().map(|u| u.keys_end).unwrap_or(0);
            let _ = u;
            self.keys = self.keys.chars().take(keep).collect();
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

/// TUINAZIK入門パックで足す特殊拡張 (本家2.797の356件)。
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
    let mut out: Vec<(String, Vec<(String, String)>)> = Vec::new();
    for line in include_str!("../data/romaji_tables.tsv").lines() {
        if line.starts_with("# ") {
            continue;
        }
        if let Some(name) = line.strip_prefix('#') {
            out.push((name.trim().to_string(), Vec::new()));
            continue;
        }
        let mut it = line.split('\t');
        let k = it.next().unwrap_or("");
        let v = it.next().unwrap_or("");
        if !k.is_empty() && !v.is_empty() {
            if let Some(last) = out.last_mut() {
                last.1.push((k.to_string(), v.to_string()));
            }
        }
    }
    out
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
        assert_eq!(run(&t, "konnnichiha"), "こんにちは");
        assert_eq!(run(&t, "2000en"), "2000えん");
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
    }

    #[test]
    fn tuinazik_pack_special_extensions() {
        let pack = tuinazik_pack();
        assert_eq!(pack.len(), 356);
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
        // 標準の綴りとぶつかる物 (xt は xtu とぶつかる) は足さない
        assert_eq!(run(&t, "xtu"), "っ");
        assert_eq!(run(&t, "cha"), "ちゃ");
    }

    #[test]
    fn tuinazik_pack_skips_conflicts() {
        // 同じ綴りがある物と、今の綴りの途中までと同じ物は足さない
        let mut t = Table::from_pairs(&[("h;".into(), "テスト".into()), ("k".into(), "か".into())]);
        t.add_tuinazik_pack();
        assert_eq!(run(&t, "h;"), "テスト");
        assert!(t.map.get("kt").is_none());
        assert_eq!(run(&t, "k"), "か");
        assert_eq!(run(&t, "tst"), "として");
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
    }

    #[test]
    fn dedicated_spellings() {
        // VJEはcu→きゅ、AZIKはkz→かん・q→ん、ACTはDvorakの記号
        assert_eq!(run(&named("vje"), "cu"), "きゅ");
        assert_eq!(run(&named("azik"), "kz"), "かん");
        assert_eq!(run(&named("act"), "z{"), "【");
        // ことえりの表にcaは無いので、cは打ったまま残る
        assert!(run(&named("kotoeri"), "ka").ends_with('か'));
        // かわせみ・EGBRIDGEのnn→ん でも「こんにちは」は打てる
        assert_eq!(run(&named("kawasemi"), "konnichiha"), "こんにちは");
        assert_eq!(run(&named("egbridge"), "konnnichiha"), "こんにちは");
    }
}
