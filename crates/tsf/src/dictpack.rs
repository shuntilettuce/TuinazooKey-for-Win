//! 辞書の管理: パックの一覧と、ほかのIMEの形式での読み込み・書き出し。
//! パックは語ごとの名前 (user_dict.tsvの4列目)。語の無いパックも残すため、名前の一覧を user_dict_packs.txt に置く。

use tzk_core::store::UserWord;

fn packs_path() -> std::path::PathBuf {
    crate::shared::user_dir().join("user_dict_packs.txt")
}

/// パックの名前の一覧 (ファイルの順、語にだけある名前は後ろに足す)。
pub fn packs(words: &[UserWord]) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_to_string(packs_path())
        .unwrap_or_default()
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();
    for w in words {
        if !w.pack.is_empty() && !v.contains(&w.pack) {
            v.push(w.pack.clone());
        }
    }
    v
}

pub fn save_packs(v: &[String]) {
    let body: String = v.iter().map(|s| format!("{s}\n")).collect();
    let _ = std::fs::write(packs_path(), body);
}

/// 書き出しの形式。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    /// Microsoft IMEの一覧 (UTF-16LE、読み TAB 単語 TAB 品詞)
    MsIme,
    /// CSV (UTF-8、BOM付き。読み,単語,品詞,パック)
    Csv,
    /// Google日本語入力・Mozc (UTF-8、読み TAB 単語 TAB 品詞 TAB コメント)
    Mozc,
}

pub const FORMATS: [(Format, &str, &str); 3] = [
    (Format::MsIme, "Microsoft IMEの一覧 (.txt)", "txt"),
    (Format::Csv, "CSV (.csv)", "csv"),
    (Format::Mozc, "Google日本語入力・Mozc (.txt)", "txt"),
];

/// 品詞を書き出す先の名前に直す。
fn kind_out(kind: &str, f: Format) -> &'static str {
    match (kind, f) {
        ("人名", Format::Mozc) => "人名",
        ("地名", Format::Mozc) => "地名その他",
        ("短縮よみ", _) => "短縮よみ",
        ("人名", _) => "人名",
        ("地名", _) => "地名その他",
        _ => "名詞",
    }
}

fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// 語を形式に合わせたバイト列にする。
pub fn export(words: &[UserWord], f: Format) -> Vec<u8> {
    let mut out = String::new();
    match f {
        Format::MsIme => out.push_str("!Microsoft IME Dictionary Tool\r\n"),
        Format::Csv => out.push_str("読み,単語,品詞,パック\r\n"),
        Format::Mozc => {}
    }
    for w in words {
        let k = kind_out(&w.kind, f);
        match f {
            Format::MsIme => out.push_str(&format!("{}\t{}\t{}\r\n", w.reading, w.surface, k)),
            Format::Csv => out.push_str(&format!("{},{},{},{}\r\n", csv_field(&w.reading), csv_field(&w.surface), k, csv_field(&w.pack))),
            Format::Mozc => out.push_str(&format!("{}\t{}\t{}\t{}\n", w.reading, w.surface, k, w.pack)),
        }
    }
    match f {
        Format::MsIme => {
            let mut b = vec![0xff, 0xfe];
            for u in out.encode_utf16() {
                b.extend_from_slice(&u.to_le_bytes());
            }
            b
        }
        Format::Csv => {
            let mut b = vec![0xef, 0xbb, 0xbf];
            b.extend_from_slice(out.as_bytes());
            b
        }
        Format::Mozc => out.into_bytes(),
    }
}

fn decode(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xff, 0xfe]) {
        let u: Vec<u16> = bytes[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        String::from_utf16_lossy(&u)
    } else {
        String::from_utf8_lossy(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes)).into_owned()
    }
}

/// CSVの1行を欄に分ける ("…" の中の , と "" を扱う)。
fn csv_split(line: &str) -> Vec<String> {
    let mut v = Vec::new();
    let mut cur = String::new();
    let mut q = false;
    let mut it = line.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '"' if q && it.peek() == Some(&'"') => {
                cur.push('"');
                it.next();
            }
            '"' => q = !q,
            ',' if !q => v.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    v.push(cur);
    v
}

fn kind_in(k: &str) -> &'static str {
    let k = k.trim();
    if k.starts_with("人名") || k == "姓" || k == "名" {
        "人名"
    } else if k.starts_with("地名") {
        "地名"
    } else if k.contains("短縮") {
        "短縮よみ"
    } else {
        "名詞"
    }
}

/// Microsoft IME・Mozc (TAB区切り) かCSVのファイルを読む。パックの名前を付けて返す。
pub fn import(bytes: &[u8], pack: &str) -> Vec<UserWord> {
    let text = decode(bytes);
    let mut out = Vec::new();
    for line in text.lines() {
        let t = line.trim_end_matches('\r');
        if t.trim().is_empty() || t.starts_with('!') || t.starts_with('#') {
            continue;
        }
        let f: Vec<String> = if t.contains('\t') { t.split('\t').map(String::from).collect() } else { csv_split(t) };
        if f.len() < 2 {
            continue;
        }
        let r = tzk_core::text::to_hiragana(f[0].trim());
        let s = f[1].trim().to_string();
        if r.is_empty() || s.is_empty() || r == "読み" || r == "よみ" {
            continue;
        }
        out.push(UserWord { reading: r, surface: s, kind: kind_in(f.get(2).map(|x| x.as_str()).unwrap_or("")).into(), pack: pack.into() });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(r: &str, s: &str, k: &str, p: &str) -> UserWord {
        UserWord { reading: r.into(), surface: s.into(), kind: k.into(), pack: p.into() }
    }

    #[test]
    fn round_trip() {
        let words = vec![w("ついな", "追儺", "名詞", "行事"), w("やまだ", "山田, \"太郎\"", "人名", "")];
        for (f, _, _) in FORMATS {
            let back = import(&export(&words, f), "P");
            assert_eq!(back.len(), 2, "{f:?}");
            assert_eq!(back[1].surface, "山田, \"太郎\"", "{f:?}");
            assert_eq!(back[1].kind, "人名", "{f:?}");
            assert_eq!(back[0].pack, "P");
        }
    }
}
