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
    rows.extend(font_rows(ch));
    Card { title: s, sub: format!("U+{:04X}", ch as u32), rows }
}

// ------------------------------------------------------------------ フォント

/// この字を表示できるフォント (Mac版の「表示できるフォント」)。
fn font_rows(ch: char) -> Vec<(String, String)> {
    use windows::Win32::Graphics::DirectWrite::*;
    let mut rows = Vec::new();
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
    // 日本語のフォントを先に並べる
    let jp = |n: &str| ["Yu Gothic", "Meiryo", "MS Gothic", "MS Mincho", "BIZ UDP", "UD Digi Kyokasho", "游", "ＭＳ"].iter().any(|p| n.contains(p));
    families.sort_by_key(|n| (!jp(n), n.clone()));
    if let Some(cur) = current_font_name() {
        let capable = families.iter().any(|n| n == &cur);
        let body = if capable { cur.clone() } else { format!("{cur}（代替表示になります）") };
        rows.push(("表示フォント".into(), body));
    }
    if !families.is_empty() {
        let shown: Vec<String> = families.iter().take(6).cloned().collect();
        let mut body = shown.join("・");
        if families.len() > shown.len() {
            body.push_str(&format!(" ほか{}", families.len() - shown.len()));
        }
        rows.push(("この字を表示できるフォント".into(), body));
    }
    rows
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

/// いま文書で使っているフォントの名前 (UIオートメーションの文字属性)。
/// 取れないアプリもあるので、500msで諦める。
fn current_font_name() -> Option<String> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(unsafe { uia_font() });
    });
    rx.recv_timeout(std::time::Duration::from_millis(1200)).ok().flatten()
}

unsafe fn uia_font() -> Option<String> {
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Accessibility::*;
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
    let el = uia.ElementFromHandle(GetForegroundWindow()).ok()?;
    let pat: IUIAutomationTextPattern = el.GetCurrentPatternAs(UIA_TextPatternId).ok()?;
    let sel = pat.GetSelection().ok()?;
    let range = sel.GetElement(0).ok()?;
    let v = range.GetAttributeValue(UIA_FontNameAttributeId).ok()?;
    let s = v.to_string();
    let s = s.trim();
    (!s.is_empty()).then(|| s.to_string())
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



