//! 選んだ字の情報: 符号位置・UTF-8/UTF-16/Shift_JISのバイト列・表示できるフォント。
//!
//! Mac版2.797の「文字コード取得」に当たる。テキスト加工のパネルから、選んでいる文について、
//! 黄色い付箋 (panel::Sticky) で出す。

use windows::Win32::Foundation::RECT;

use crate::panel::{self, Sticky};

/// 選んだ文の情報を、指定の矩形のそばに出す。
pub fn show(text: &str, beside: RECT) {
    let chars = tzk_core::charcode::selected_chars(text);
    if chars.is_empty() {
        return;
    }
    panel::show_sticky(&build(&chars), beside);
}

/// 試験用: 文の情報を画面の決まった位置に出す。
pub fn test_show(text: String) {
    crate::diag(&format!("CHARINFO test text={text:?}"));
    let beside = crate::service::caret_anchor().unwrap_or(RECT { left: 200, top: 200, right: 400, bottom: 220 });
    show(&text, beside);
}

pub fn build(chars: &[char]) -> Sticky {
    let ch = chars.first().copied().unwrap_or('\0');
    let text: String = chars.iter().collect();
    let mut unique = chars.to_vec();
    unique.sort_unstable();
    unique.dedup();
    let (fonts, display_has) = font_support(&unique, crate::ui::UI_FONT);
    Sticky {
        ch,
        text,
        codes: tzk_core::charcode::Codes::of(ch, shift_jis(ch)),
        fonts,
        display_font: crate::ui::UI_FONT.to_string(),
        font_fallback: !display_has,
    }
}

// ------------------------------------------------------------------ フォント

/// すべての字を表示できるフォント (Mac版の「表示できるフォント」) と、
/// 今の表示フォントがすべての字を持つか。
fn font_support(chars: &[char], display_font: &str) -> (Vec<String>, bool) {
    use windows::Win32::Foundation::BOOL;
    use windows::Win32::Graphics::DirectWrite::*;
    let mut families: Vec<(String, Vec<char>)> = Vec::new();
    let mut display_has = false;
    if let Ok(dw) = unsafe { DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) } {
        let mut coll: Option<IDWriteFontCollection> = None;
        if unsafe { dw.GetSystemFontCollection(&mut coll, false) }.is_ok() {
            if let Some(coll) = coll {
                let name = windows::core::HSTRING::from(display_font);
                let (mut index, mut exists) = (0u32, BOOL(0));
                if unsafe { coll.FindFamilyName(&name, &mut index, &mut exists) }.is_ok() && exists.as_bool() {
                    if let Ok(fam) = unsafe { coll.GetFontFamily(index) } {
                        if let Ok(font) = unsafe { fam.GetFirstMatchingFont(DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL) } {
                            display_has = chars.iter().all(|c| unsafe { font.HasCharacter(*c as u32) }.map(|b| b.as_bool()).unwrap_or(false));
                        }
                    }
                }
                let n = unsafe { coll.GetFontFamilyCount() };
                for i in 0..n {
                    let Ok(fam) = (unsafe { coll.GetFontFamily(i) }) else { continue };
                    let Ok(font) = (unsafe { fam.GetFirstMatchingFont(DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL) }) else { continue };
                    let supported: Vec<char> = chars
                        .iter()
                        .copied()
                        .filter(|c| unsafe { font.HasCharacter(*c as u32) }.map(|b| b.as_bool()).unwrap_or(false))
                        .collect();
                    if supported.len() == chars.len() {
                        if let Some(name) = family_name(&fam) {
                            families.push((name, supported));
                        }
                    }
                }
            }
        }
    }
    (tzk_core::charcode::fonts_covering(chars, &families), display_has)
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
