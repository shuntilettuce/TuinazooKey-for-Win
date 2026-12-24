//! キーの位置から字を決める: かな入力 (JIS・USのキーボード) と、QWERTYのキーボードでDvorakとして打つ時の読み替え。
//!
//! かな入力は、キーの刻印 (いまのキー配列の字) ではなく位置 (Windowsの仮想キー) で仮名を決める。
//! 濁点・半濁点は、前の字と合わせて1字にする (か + ゛ → が)。そのためのローマ字の表 (`kana_table`) も作る。

/// かな入力のキーボード。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KanaLayout {
    /// 日本語 (JIS) キーボード
    Jis,
    /// 英語 (US) キーボード。JISにあってUSに無い2つのキー (¥ と ろ) は、` (ろ) とShift+\ (ー) に置く
    Us,
}

// 仮想キー (WindowsのVK_*)
const OEM_1: u8 = 0xBA;
const OEM_PLUS: u8 = 0xBB;
const OEM_COMMA: u8 = 0xBC;
const OEM_MINUS: u8 = 0xBD;
const OEM_PERIOD: u8 = 0xBE;
const OEM_2: u8 = 0xBF;
const OEM_3: u8 = 0xC0;
const OEM_4: u8 = 0xDB;
const OEM_5: u8 = 0xDC;
const OEM_6: u8 = 0xDD;
const OEM_7: u8 = 0xDE;
const OEM_102: u8 = 0xE2;

/// 英字・数字のキー (両方の配列で同じ)。
fn common(vk: u8, shift: bool) -> Option<char> {
    let c = match (vk, shift) {
        (b'1', _) => 'ぬ',
        (b'2', _) => 'ふ',
        (b'3', false) => 'あ',
        (b'3', true) => 'ぁ',
        (b'4', false) => 'う',
        (b'4', true) => 'ぅ',
        (b'5', false) => 'え',
        (b'5', true) => 'ぇ',
        (b'6', false) => 'お',
        (b'6', true) => 'ぉ',
        (b'7', false) => 'や',
        (b'7', true) => 'ゃ',
        (b'8', false) => 'ゆ',
        (b'8', true) => 'ゅ',
        (b'9', false) => 'よ',
        (b'9', true) => 'ょ',
        (b'0', false) => 'わ',
        (b'0', true) => 'を',
        (b'Q', _) => 'た',
        (b'W', _) => 'て',
        (b'E', false) => 'い',
        (b'E', true) => 'ぃ',
        (b'R', _) => 'す',
        (b'T', _) => 'か',
        (b'Y', _) => 'ん',
        (b'U', _) => 'な',
        (b'I', _) => 'に',
        (b'O', _) => 'ら',
        (b'P', _) => 'せ',
        (b'A', _) => 'ち',
        (b'S', _) => 'と',
        (b'D', _) => 'し',
        (b'F', _) => 'は',
        (b'G', _) => 'き',
        (b'H', _) => 'く',
        (b'J', _) => 'ま',
        (b'K', _) => 'の',
        (b'L', _) => 'り',
        (b'Z', false) => 'つ',
        (b'Z', true) => 'っ',
        (b'X', _) => 'さ',
        (b'C', _) => 'そ',
        (b'V', _) => 'ひ',
        (b'B', _) => 'こ',
        (b'N', _) => 'み',
        (b'M', _) => 'も',
        (OEM_COMMA, false) => 'ね',
        (OEM_COMMA, true) => '、',
        (OEM_PERIOD, false) => 'る',
        (OEM_PERIOD, true) => '。',
        (OEM_2, false) => 'め',
        (OEM_2, true) => '・',
        (OEM_MINUS, _) => 'ほ',
        _ => return None,
    };
    Some(c)
}

/// 仮想キーとShiftから、かな入力の字。
pub fn kana_of(layout: KanaLayout, vk: u8, shift: bool) -> Option<char> {
    if let Some(c) = common(vk, shift) {
        return Some(c);
    }
    let c = match layout {
        KanaLayout::Jis => match (vk, shift) {
            (OEM_7, _) => 'へ',     // ^
            (OEM_5, _) => 'ー',     // ¥
            (OEM_3, false) => '゛', // @
            (OEM_3, true) => '゛',
            (OEM_4, false) => '゜', // [
            (OEM_4, true) => '「',
            (OEM_PLUS, _) => 'れ',  // ;
            (OEM_1, _) => 'け',     // :
            (OEM_6, false) => 'む', // ]
            (OEM_6, true) => '」',
            (OEM_102, _) => 'ろ',   // \ (ろ)
            _ => return None,
        },
        KanaLayout::Us => match (vk, shift) {
            (OEM_PLUS, _) => 'へ',  // =
            (OEM_4, false) => '゛', // [
            (OEM_4, true) => '「',
            (OEM_6, false) => '゜', // ]
            (OEM_6, true) => '」',
            (OEM_1, _) => 'れ',     // ;
            (OEM_7, _) => 'け',     // '
            (OEM_5, false) => 'む', // \
            (OEM_5, true) => 'ー',
            (OEM_3, _) => 'ろ',     // `
            _ => return None,
        },
    };
    Some(c)
}

const DAKU: [(&str, &str); 5] = [
    ("かきくけこ", "がぎぐげご"),
    ("さしすせそ", "ざじずぜぞ"),
    ("たちつてと", "だぢづでど"),
    ("はひふへほ", "ばびぶべぼ"),
    ("う", "ゔ"),
];

/// かな入力のための表: 字はそのまま出し、濁点・半濁点は前の字と合わせる。
pub fn kana_table() -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = Vec::new();
    let all = "ぬふあうえおやゆよわほへーたていすかんなにらせ゛゜むちとしはきくまのりれけつさそひこみもねるめろぁぃぅぇぉゃゅょをっ、。・「」";
    for c in all.chars() {
        v.push((c.to_string(), c.to_string()));
    }
    for (plain, voiced) in DAKU {
        for (p, d) in plain.chars().zip(voiced.chars()) {
            v.push((format!("{p}゛"), d.to_string()));
        }
    }
    for (p, d) in "はひふへほ".chars().zip("ぱぴぷぺぽ".chars()) {
        v.push((format!("{p}゜"), d.to_string()));
    }
    v
}

/// 設定の「キーボード配列」。QWERTYの位置で打った字を、選んだ配列の字に読み替える。
/// 値は設定`dvorak`の数 (0と1は、QWERTYとDvorakの2つだった時のまま)。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Qwerty,
    /// 字はDvorak、Ctrlと一緒の時はQWERTY
    DvorakQwerty,
    Australian,
    British,
    Colemak,
    Dvorak,
}

const QWERTY_KEYS: &str = "qwertyuiop[]asdfghjkl;'zxcvbnm,./-=QWERTYUIOP{}ASDFGHJKL:\"ZXCVBNM<>?_+";
const DVORAK_KEYS: &str = "',.pyfgcrl/=aoeuidhtns-;qjkxbmwvz[]\"<>PYFGCRL?+AOEUIDHTNS_:QJKXBMWVZ{}";
const COLEMAK_KEYS: &str = "qwfpgjluy;[]arstdhneio'zxcvbkm,./-=QWFPGJLUY:{}ARSTDHNEIO\"ZXCVBKM<>?_+";

impl Layout {
    pub fn from_setting(v: i32) -> Layout {
        match v {
            1 => Layout::DvorakQwerty,
            2 => Layout::Australian,
            3 => Layout::British,
            4 => Layout::Colemak,
            5 => Layout::Dvorak,
            _ => Layout::Qwerty,
        }
    }

    /// 打った字 (QWERTYのキーボードでの字) を、この配列の字にする。
    pub fn map(self, c: char) -> char {
        let to = match self {
            // オーストラリアの配列は、字の並びがアメリカのQWERTYと同じ
            Layout::Qwerty | Layout::Australian => return c,
            // イギリスの配列は、Shift+3がポンド記号になる
            Layout::British => return if c == '#' { '£' } else { c },
            Layout::DvorakQwerty | Layout::Dvorak => DVORAK_KEYS,
            Layout::Colemak => COLEMAK_KEYS,
        };
        QWERTY_KEYS.chars().position(|x| x == c).and_then(|i| to.chars().nth(i)).unwrap_or(c)
    }

    /// Ctrlと一緒に打った字を、この配列の字にする。「Dvorak - QWERTY」ではQWERTYのまま。
    pub fn ctrl_char(self, c: char) -> char {
        if matches!(self, Layout::Colemak | Layout::Dvorak) {
            self.map(c)
        } else {
            c
        }
    }

    /// Ctrlと一緒に打った英字のキー (仮想キー) を、この配列の字のキーにする。
    pub fn map_ctrl(self, vk: u32) -> u32 {
        if !matches!(self, Layout::Colemak | Layout::Dvorak) || !(0x41..=0x5A).contains(&vk) {
            return vk;
        }
        match self.map((vk as u8 as char).to_ascii_lowercase()) {
            c if c.is_ascii_lowercase() => c.to_ascii_uppercase() as u32,
            _ => vk,
        }
    }
}

/// QWERTYの位置で打った字を、Dvorakの字に読み替える (ACTのため)。
pub fn dvorak(c: char) -> char {
    Layout::Dvorak.map(c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::romaji::{Romaji, Table};

    fn typ(keys: &[(u8, bool)]) -> String {
        let t = Table::from_pairs(&kana_table());
        let mut r = Romaji::default();
        for &(vk, s) in keys {
            r.push(&t, kana_of(KanaLayout::Jis, vk, s).unwrap());
        }
        r.flush(&t);
        r.kana()
    }

    #[test]
    fn jis_kana() {
        // T G @ = か き ゛ → かぎ
        assert_eq!(typ(&[(b'T', false), (b'G', false), (OEM_3, false)]), "かぎ");
        // F [ = は ゜ → ぱ
        assert_eq!(typ(&[(b'F', false), (OEM_4, false)]), "ぱ");
        // Shift+Z = っ、Shift+. = 。
        assert_eq!(typ(&[(b'Z', true), (OEM_PERIOD, true)]), "っ。");
        assert_eq!(kana_of(KanaLayout::Jis, OEM_102, false), Some('ろ'));
        assert_eq!(kana_of(KanaLayout::Us, OEM_3, false), Some('ろ'));
    }

    #[test]
    fn dvorak_map() {
        assert_eq!("hello".chars().map(dvorak).collect::<String>(), "d.nnr");
        assert_eq!(dvorak('s'), 'o');
    }

    #[test]
    fn layouts() {
        for t in [DVORAK_KEYS, COLEMAK_KEYS] {
            assert_eq!(t.chars().count(), QWERTY_KEYS.chars().count());
            let mut a: Vec<char> = t.chars().collect();
            let mut b: Vec<char> = QWERTY_KEYS.chars().collect();
            a.sort_unstable();
            b.sort_unstable();
            assert_eq!(a, b);
        }
        let typ = |l: Layout, s: &str| s.chars().map(|c| l.map(c)).collect::<String>();
        assert_eq!(typ(Layout::Colemak, "asdfghjkl;"), "arstdhneio");
        assert_eq!(typ(Layout::Colemak, "qwertyuiop"), "qwfpgjluy;");
        assert_eq!(typ(Layout::Colemak, "SKN"), "REK");
        assert_eq!(typ(Layout::British, "a#3"), "a£3");
        assert_eq!(typ(Layout::Australian, "a#'"), "a#'");
        // Ctrlと一緒の時: Dvorak - QWERTYは打ったキーのまま
        assert_eq!(Layout::DvorakQwerty.map_ctrl(0x53), 0x53);
        assert_eq!(Layout::Dvorak.map_ctrl(0x3B), 0x3B);
        assert_eq!(Layout::Dvorak.map_ctrl(0x53), b'O' as u32);
        assert_eq!(Layout::Colemak.map_ctrl(0x44), b'S' as u32);
    }
}
