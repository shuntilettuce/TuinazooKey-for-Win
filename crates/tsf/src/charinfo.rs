//! 1文字の情報: 符号位置・UTF-8/UTF-16/Shift_JISのバイト列・画数・異体字・辞書の説明。
//!
//! Mac版2.681の「文字コード取得」に当たる。テキスト加工のパネルから、選んでいる文の
//! 先頭の1文字について出す。パネルは意味パネルと同じ形で、押すと符号位置をコピーする。

use windows::Win32::Foundation::RECT;

use crate::panel::{self, Card};

/// 文字の情報を、指定の矩形のそばに出す。
pub fn show(ch: char, beside: RECT) {
    let card = build(ch);
    panel::show_char(&card, beside);
}

/// 試験用: 文字の情報を画面の決まった位置に出す。
pub fn test_show(text: String) {
    crate::diag(&format!("CHARINFO test text={text:?}"));
    let Some(ch) = text.chars().next() else { return };
    let beside = crate::service::caret_anchor().unwrap_or(RECT { left: 200, top: 200, right: 400, bottom: 220 });
    show(ch, beside);
}

pub fn build(ch: char) -> Card {    let s = ch.to_string();
    let mut rows: Vec<(String, String)> = Vec::new();
    rows.push(("10進".into(), (ch as u32).to_string()));
    rows.push(("UTF-8".into(), hex(s.as_bytes())));
    let units: Vec<u16> = s.encode_utf16().collect();
    rows.push(("UTF-16".into(), hex_units(&units)));
    rows.push(("Shift_JIS".into(), shift_jis(ch).map(|b| hex(&b)).unwrap_or_else(|| "なし".into())));

    // 意味パネルと同じ資料 (画数・異体字・英語・類語・注意)。符号位置は上で出すので落とす
    let data = crate::shared::data();
    let m = tzk_core::meaning::lookup(data, &s, "", &|c| crate::recognize::stroke_count(c));
    for (head, body) in m.sections {
        if head != "文字" {
            rows.push((head, body));
        }
    }
    // ジャンル辞書は読みで引くので、1文字の時は表記で拾う
    if !rows.iter().any(|(h, _)| h == "説明") {
        for ws in data.genre.values() {
            if let Some(w) = ws.iter().find(|w| w.surface == s) {
                let body = if w.hint.is_empty() { w.genre.to_string() } else { format!("{} ({})", w.hint, w.genre) };
                rows.push(("説明".into(), body));
                break;
            }
        }
    }
    Card { title: s, sub: format!("U+{:04X}", ch as u32), rows }
}

/// 付箋へ送る時の1行。
pub fn summary(c: &Card) -> String {
    let mut s = format!("{} {}", c.title, c.sub);
    for (h, b) in &c.rows {
        s.push_str(&format!(" / {h} {b}"));
    }
    s
}

fn hex(b: &[u8]) -> String {    b.iter().map(|x| format!("{x:02X}")).collect::<Vec<_>>().join(" ")
}

fn hex_units(u: &[u16]) -> String {
    u.iter().map(|x| format!("{x:04X}")).collect::<Vec<_>>().join(" ")
}

/// Shift_JIS (Windowsのコードページ932) のバイト列。表に無ければNone。
fn shift_jis(ch: char) -> Option<Vec<u8>> {
    use windows::Win32::Globalization::{WideCharToMultiByte, WC_NO_BEST_FIT_CHARS};
    use windows::Win32::Foundation::BOOL;
    let mut buf = [0u16; 2];
    let w = ch.encode_utf16(&mut buf);
    let mut out = [0u8; 8];
    let mut used = BOOL(0);
    let n = unsafe {
        WideCharToMultiByte(932, WC_NO_BEST_FIT_CHARS, w, Some(&mut out[..w.len().min(2) * 2]), windows::core::PCSTR::null(), Some(&mut used))
    };
    if n <= 0 || used.as_bool() {
        return None;
    }
    Some(out[..n as usize].to_vec())
}


