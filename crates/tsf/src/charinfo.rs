//! 1文字の情報: 符号位置・UTF-8/UTF-16/Shift_JISのバイト列・表示できるフォント。
//!
//! Mac版2.681の「文字コード取得」に当たる。テキスト加工のパネルから、選んでいる文の
//! 先頭の1文字について、黄色い付箋 (panel::Sticky) で出す。

use windows::Win32::Foundation::RECT;

use crate::panel::{self, Sticky};

/// 文字の情報を、指定の矩形のそばに出す。
pub fn show(ch: char, beside: RECT) {
    panel::show_sticky(&build(ch), beside);
}

/// 試験用: 文字の情報を画面の決まった位置に出す。
pub fn test_show(text: String) {
    crate::diag(&format!("CHARINFO test text={text:?}"));
    let Some(ch) = text.chars().next() else { return };
    let beside = crate::service::caret_anchor().unwrap_or(RECT { left: 200, top: 200, right: 400, bottom: 220 });
    show(ch, beside);
}

pub fn build(ch: char) -> Sticky {
    let s = ch.to_string();
    let units: Vec<u16> = s.encode_utf16().collect();
    Sticky {
        ch,
        utf8: hex(s.as_bytes()),
        utf16: hex_units(&units),
        sjis: shift_jis(ch).map(|b| hex(&b)),
        fonts: capable_fonts(ch),
    }
}

// ------------------------------------------------------------------ フォント

/// この字を表示できるフォント (Mac版の「表示できるフォント」)。
/// Mac版と同じく名前の順に並べ、札には先の3つと残りの数を出す。
fn capable_fonts(ch: char) -> Vec<String> {
    use windows::Win32::Graphics::DirectWrite::*;
    let mut families: Vec<String> = Vec::new();
    if let Ok(dw) = unsafe { DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) } {
        let mut coll: Option<IDWriteFontCollection> = None;
        if unsafe { dw.GetSystemFontCollection(&mut coll, false) }.is_ok() {
            if let Some(coll) = coll {
                let n = unsafe { coll.GetFontFamilyCount() };
                for i in 0..n {
                    let Ok(fam) = (unsafe { coll.GetFontFamily(i) }) else { continue };
                    let Ok(font) = (unsafe { fam.GetFirstMatchingFont(DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL) }) else { continue };
                    let has = unsafe { font.HasCharacter(ch as u32) }.map(|b| b.as_bool()).unwrap_or(false);
                    if has {
                        if let Some(name) = family_name(&fam) {
                            families.push(name);
                        }
                    }
                }
            }
        }
    }
    families.sort_by_key(|n| n.to_lowercase());
    families.dedup();
    families
}

fn family_name(fam: &windows::Win32::Graphics::DirectWrite::IDWriteFontFamily) -> Option<String> {
    use windows::Win32::Foundation::BOOL;
    let names = unsafe { fam.GetFamilyNames().ok()? };
    let mut index = 0u32;
    let mut exists = BOOL(0);
    let mut ok = unsafe { names.FindLocaleName(windows::core::w!("ja-jp"), &mut index, &mut exists) }.is_ok() && exists.as_bool();
    if !ok {
        let mut i = 0u32;
        let mut e = BOOL(0);
        ok = unsafe { names.FindLocaleName(windows::core::w!("en-us"), &mut i, &mut e) }.is_ok() && e.as_bool();
        if ok {
            index = i;
        }
    }
    if !ok {
        index = 0;
    }
    let len = unsafe { names.GetStringLength(index).ok()? };
    let mut buf = vec![0u16; len as usize + 1];
    unsafe { names.GetString(index, &mut buf).ok()? };
    let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..end]))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect::<Vec<_>>().join(" ")
}

fn hex_units(u: &[u16]) -> String {
    u.iter().map(|x| format!("{x:04X}")).collect::<Vec<_>>().join(" ")
}

/// Shift_JIS (Windowsのコードページ932) のバイト列。表に無ければNone。
fn shift_jis(ch: char) -> Option<Vec<u8>> {
    use windows::Win32::Foundation::BOOL;
    use windows::Win32::Globalization::{WideCharToMultiByte, WC_NO_BEST_FIT_CHARS};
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
