//! 設定で決めるショートカットの表し方 (「Ctrl+S」のような文字列)。

pub fn is_modifier(vk: u32) -> bool {
    matches!(vk, 0x10 | 0x11 | 0x12 | 0xA0..=0xA5 | 0x5B | 0x5C)
}

fn key_name(vk: u32) -> String {
    match vk {
        0x41..=0x5A | 0x30..=0x39 => char::from_u32(vk).map(|c| c.to_string()).unwrap_or_default(),
        0x70..=0x87 => format!("F{}", vk - 0x70 + 1),
        0x20 => "Space".into(),
        0x0D => "Enter".into(),
        0x09 => "Tab".into(),
        0x1B => "Esc".into(),
        0x08 => "Backspace".into(),
        0x2E => "Delete".into(),
        0x2D => "Insert".into(),
        0x24 => "Home".into(),
        0x23 => "End".into(),
        0x21 => "PageUp".into(),
        0x22 => "PageDown".into(),
        0x25 => "Left".into(),
        0x26 => "Up".into(),
        0x27 => "Right".into(),
        0x28 => "Down".into(),
        0xBA => "Semicolon".into(),
        0xBB => "Plus".into(),
        0xBC => "Comma".into(),
        0xBD => "Minus".into(),
        0xBE => "Period".into(),
        0xBF => "Slash".into(),
        0xC0 => "Backquote".into(),
        0xDB => "LBracket".into(),
        0xDC => "Backslash".into(),
        0xDD => "RBracket".into(),
        0xDE => "Quote".into(),
        _ => format!("VK{vk:02X}"),
    }
}

fn vk_from_name(name: &str) -> Option<u32> {
    let up = name.trim().to_ascii_uppercase();
    if up.len() == 1 {
        let c = up.as_bytes()[0];
        if c.is_ascii_alphanumeric() {
            return Some(c as u32);
        }
    }
    if let Some(n) = up.strip_prefix('F') {
        if let Ok(v) = n.parse::<u32>() {
            if (1..=24).contains(&v) {
                return Some(0x70 + v - 1);
            }
        }
    }
    if let Some(h) = up.strip_prefix("VK") {
        return u32::from_str_radix(h, 16).ok();
    }
    Some(match up.as_str() {
        "SPACE" => 0x20,
        "ENTER" => 0x0D,
        "TAB" => 0x09,
        "ESC" | "ESCAPE" => 0x1B,
        "BACKSPACE" => 0x08,
        "DELETE" | "DEL" => 0x2E,
        "INSERT" | "INS" => 0x2D,
        "HOME" => 0x24,
        "END" => 0x23,
        "PAGEUP" | "PGUP" => 0x21,
        "PAGEDOWN" | "PGDN" => 0x22,
        "LEFT" => 0x25,
        "UP" => 0x26,
        "RIGHT" => 0x27,
        "DOWN" => 0x28,
        "SEMICOLON" => 0xBA,
        "PLUS" => 0xBB,
        "COMMA" => 0xBC,
        "MINUS" => 0xBD,
        "PERIOD" => 0xBE,
        "SLASH" => 0xBF,
        "BACKQUOTE" | "TILDE" => 0xC0,
        "LBRACKET" => 0xDB,
        "BACKSLASH" => 0xDC,
        "RBRACKET" => 0xDD,
        "QUOTE" => 0xDE,
        _ => return None,
    })
}

/// 押されたキーをショートカットの文字列にする。修飾キー無しの普通のキーは受け付けない。
pub fn format_shortcut(vk: u32, ctrl: bool, alt: bool, shift: bool) -> Option<String> {
    if is_modifier(vk) || vk == 0x1B {
        return None;
    }
    let fkey = (0x70..=0x87).contains(&vk);
    if !ctrl && !alt && !fkey {
        return None;
    }
    let mut parts: Vec<String> = Vec::new();
    if ctrl {
        parts.push("Ctrl".into());
    }
    if alt {
        parts.push("Alt".into());
    }
    if shift {
        parts.push("Shift".into());
    }
    parts.push(key_name(vk));
    Some(parts.join("+"))
}

pub fn parse_shortcut(spec: &str) -> Option<(u32, bool, bool, bool)> {
    let spec = spec.trim();
    if spec.is_empty() {
        return None;
    }
    let mut ctrl = false;
    let mut alt = false;
    let mut shift = false;
    let parts: Vec<&str> = spec.split('+').map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
    let (key, mods) = parts.split_last()?;
    for m in mods {
        match m.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => ctrl = true,
            "alt" => alt = true,
            "shift" => shift = true,
            _ => return None,
        }
    }
    let vk = vk_from_name(key)?;
    Some((vk, ctrl, alt, shift))
}

pub fn shortcut_matches(spec: &str, vk: u32, ctrl: bool, alt: bool, shift: bool) -> bool {
    matches!(parse_shortcut(spec), Some((k, c, a, s)) if k == vk && c == ctrl && a == alt && s == shift)
}
