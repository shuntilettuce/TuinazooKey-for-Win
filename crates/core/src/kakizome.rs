//! 書き初め (本家2.877) のうち、Windowsに依らない部分: 言葉の行分け、字と落款の置き場所、日付、紙の斑、ファイル名。
//!
//! 位置は紙の左上を (0, 0) とし、下へ行くほどyが大きい。値は本家が書き出した画像に合わせてある。

use crate::dates::Date;

/// 1行の字数
pub const ROW: usize = 8;
/// 行数
pub const ROWS: usize = 4;
/// 名前に描く字数
const NAME: usize = 10;

/// 書き出す画像の大きさ
pub const IMAGE: (u32, u32) = (1024, 1413);
/// 見本の大きさ (画面にはこの半分で出す)
pub const PREVIEW: (f32, f32) = (504.0, 696.0);

/// 色は本家が書き出した画像の値 (sRGB)
pub const PAPER: u32 = 0xfbf7eb;
pub const INK: u32 = 0x29221e;

/// 右へ90度回す字 (ー や括弧など、縦書きで向きが変わる字)
const TURN: &str = "ー―－-〜～~（）()「」『』【】[]｛｝{}〈〉《》<>／/…‥：:；;";
/// マスの右上に寄せる字
const CORNER: &str = "、。，．,.";

/// 見た目の1字ずつに分ける (濁点・異体字の印・絵文字のつなぎは前の字に付ける)。
pub fn clusters(s: &str) -> Vec<String> {
    let joins = |c: char| {
        matches!(c as u32,
            0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x20D0..=0x20FF | 0x3099..=0x309A | 0xFE00..=0xFE0F | 0xE0100..=0xE01EF | 0x1F3FB..=0x1F3FF | 0xE0020..=0xE007F | 0x200D)
    };
    let flag = |c: char| matches!(c as u32, 0x1F1E6..=0x1F1FF);
    let mut v: Vec<String> = Vec::new();
    for c in s.chars() {
        if let Some(last) = v.last_mut() {
            if joins(c) || last.ends_with('\u{200D}') || (flag(c) && last.chars().count() == 1 && last.chars().all(flag)) {
                last.push(c);
                continue;
            }
        }
        v.push(c.to_string());
    }
    v
}

fn blank(s: &str) -> bool {
    s.chars().all(char::is_whitespace)
}

/// 書く言葉。1行が右から1列になる。
#[derive(Default, Clone, PartialEq, Debug)]
pub struct Words {
    pub rows: Vec<Vec<String>>,
    /// 改行を除いた字数
    pub count: usize,
}

impl Words {
    /// 8字を超えた行は次の行へ送る。前後の空の行は除き、間の空の行は残す。
    pub fn new(text: &str) -> Words {
        let mut rows: Vec<Vec<String>> = Vec::new();
        for line in text.replace("\r\n", "\n").replace('\r', "\n").split('\n') {
            let line = clusters(line);
            if line.is_empty() {
                rows.push(Vec::new());
            }
            rows.extend(line.chunks(ROW).map(<[String]>::to_vec));
        }
        let empty = |r: &Vec<String>| r.iter().all(|s| blank(s));
        while rows.last().is_some_and(empty) {
            rows.pop();
        }
        let head = rows.iter().take_while(|r| empty(r)).count();
        rows.drain(..head);
        let count = rows.iter().map(Vec::len).sum();
        Words { rows, count }
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// 紙に入りきらない (入る分は描く)。
    pub fn over(&self) -> bool {
        self.rows.len() > ROWS
    }
}

/// 紙に置く1字。(x, y) は字の墨の真ん中。
#[derive(Clone, PartialEq, Debug)]
pub struct Glyph {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub size: f32,
    /// 右へ90度回す
    pub turn: bool,
}

fn glyph(s: &str, x: f32, y: f32, cell: f32, size: f32) -> Option<Glyph> {
    if blank(s) {
        return None;
    }
    let mut it = s.chars();
    let one = it.next().filter(|_| it.next().is_none());
    let is = |set: &str| one.is_some_and(|c| set.contains(c));
    let off = if is(CORNER) { cell * 0.3 } else { 0.0 };
    Some(Glyph { text: s.to_string(), x: x + off, y: y - off, size, turn: is(TURN) })
}

/// 言葉の字の置き場所。
pub fn main_text(words: &Words, w: f32, h: f32) -> Vec<Glyph> {
    let rows = &words.rows[..words.rows.len().min(ROWS)];
    let n = rows.len().max(1) as f32;
    let m = rows.iter().map(Vec::len).max().unwrap_or(0).max(1) as f32;
    let (left, right, top, bottom) = (0.1 * w, 0.9 * w, 0.925 * h, 0.205 * h);
    let cell = (0.64 * w).min((top - bottom) / m).min((right - left) / (n + (n - 1.0) * 0.18));
    let pitch = 1.18 * cell;
    let block = cell + pitch * (n - 1.0);
    let x0 = left + ((right - left) + block) / 2.0 + 0.015 * w - cell / 2.0;
    let head = (0.935 * h).min(m * cell / 2.0 + 0.53 * h).max(bottom - 0.015 * h + m * cell);
    let y0 = h - (head - cell / 2.0);
    let mut v = Vec::new();
    for (j, row) in rows.iter().enumerate() {
        for (k, s) in row.iter().enumerate() {
            v.extend(glyph(s, x0 - pitch * j as f32, y0 + cell * k as f32, cell, 0.92 * cell));
        }
    }
    v
}

/// 落款の上に添える日付と名前 (日付が右)。
pub fn side_text(date: &str, name: &str, w: f32, h: f32) -> Vec<Glyph> {
    let mut cols = vec![clusters(date)];
    let name = clusters(name.trim());
    if !name.is_empty() {
        cols.push(name.into_iter().take(NAME).collect());
    }
    let base_x = 0.0625 * w + 0.055 * w;
    let base_y = 0.06 * h + 0.15 * w + 0.028 * h;
    let mid = (cols.len() - 1) as f32 / 2.0;
    let mut v = Vec::new();
    for (j, col) in cols.iter().enumerate() {
        let n = col.len().max(1) as f32;
        let cell = ((0.54 * h - base_y) / n).min(0.054 * w);
        let x = base_x + 0.062 * w * (mid - j as f32);
        for (i, s) in col.iter().enumerate() {
            let y = base_y + cell * n - cell / 2.0 - cell * i as f32;
            v.extend(glyph(s, x, h - y, cell, 0.95 * cell));
        }
    }
    v
}

fn kanji(n: i32) -> String {
    const D: [&str; 10] = ["", "一", "二", "三", "四", "五", "六", "七", "八", "九"];
    let (t, o) = ((n / 10) as usize % 10, (n % 10) as usize);
    format!("{}{}{}", if t > 1 { D[t] } else { "" }, if t > 0 { "十" } else { "" }, D[o])
}

/// 「令和八年十二月二十九日」
pub fn date_text(d: Date) -> String {
    let (era, y) = crate::dates::era(d).unwrap_or(("", d.y));
    let year = if y == 1 { "元".into() } else { kanji(y) };
    format!("{era}{year}年{}月{}日", kanji(d.m as i32), kanji(d.d as i32))
}

/// 紙の斑1つ: 円を囲む四角の左上と大きさ、濃さ。
pub struct Speck {
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub alpha: f32,
}

pub const SPECK: u32 = 0xc4b38e;

pub fn specks(w: f32, h: f32) -> Vec<Speck> {
    let mut s: u64 = 0x2545_f491_4f6c_dd1d;
    let mut u = || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        (s % 100_000) as f32 / 100_000.0
    };
    (0..(w * 2.4) as usize)
        .map(|_| {
            let (x, y) = (w * u(), h * u());
            let size = u() * w / 512.0 + 0.6;
            Speck { x, y: h - y - size, size, alpha: u() * 0.04 + 0.025 }
        })
        .collect()
}

/// 落款の四角。
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Seal {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub const SEAL_PAPER: u32 = 0xfefcf6;
pub const SEAL_INK: u32 = 0xd35018;
/// 枠の線: (太さ (幅に対する比), 最小の太さ, 色, 濃さ)
pub const SEAL_LINES: [(f32, f32, u32, f32); 2] = [(0.075, 1.5, 0xcb4515, 1.0), (0.03, 1.0, 0xdf6024, 0.55)];
/// 枠の線は四角からこれだけ内側 (幅に対する比)
pub const SEAL_INSET: f32 = 0.035;
/// 朱が欠けた所: (左から, 下から, 半径)。高さは四角の高さ、ほかは幅に対する比
pub const SEAL_WORN: [(f32, f32, f32); 8] =
    [(0.04, 0.92, 0.03), (0.96, 0.78, 0.026), (0.08, 0.10, 0.028), (0.90, 0.16, 0.024), (0.52, 0.97, 0.022), (0.03, 0.48, 0.02), (0.97, 0.40, 0.02), (0.62, 0.04, 0.022)];
pub const SEAL_WORN_ALPHA: f32 = 0.65;

impl Seal {
    pub fn new(w: f32, h: f32) -> Seal {
        let (sw, sh) = (0.125 * w, 0.15 * w);
        Seal { x: 0.055 * w, y: h - 0.06 * h - sh, w: sw, h: sh }
    }

    /// 「ついな」「ずぅきぃ」の字。
    pub fn text(&self) -> Vec<Glyph> {
        let s = (0.42 * self.w).min(0.9 * self.h / 4.0);
        let (mx, my) = (self.x + self.w / 2.0, self.y + self.h / 2.0);
        let mut v = Vec::new();
        for (col, word) in ["ついな", "ずぅきぃ"].iter().enumerate() {
            let second = col == 1;
            let pitch = if second { 0.86 * s } else { s };
            let x = mx + if second { 0.035 * self.w } else { 0.0 } + (0.5 - col as f32) * 0.44 * self.w;
            let n = word.chars().count() as f32;
            let up = n * pitch / 2.0 + if second { 0.0 } else { 0.38 * s } - 0.22 * s - pitch / 2.0;
            for (i, c) in word.chars().enumerate() {
                let f = match c {
                    'つ' | 'ず' | 'き' => 1.18,
                    'ぅ' | 'ぃ' => 0.78,
                    _ => 1.0,
                };
                v.push(Glyph { text: c.to_string(), x, y: my - up + pitch * i as f32, size: 1.02 * s * f, turn: false });
            }
        }
        v
    }
}

/// 保存するファイルの名前。言葉の頭の6字を付ける。
pub fn file_name(text: &str, d: Date, hms: (u32, u32, u32)) -> String {
    // Windowsのファイル名に使えない字は除く
    let head: String = clusters(text).into_iter().filter(|s| !blank(s) && !s.chars().any(|c| c.is_control() || "\\/:*?\"<>|".contains(c))).take(6).collect();
    let head = head.trim_end_matches('.');
    let sep = if head.is_empty() { "" } else { "_" };
    format!("書き初め_{:04}{:02}{:02}_{:02}{:02}{:02}{sep}{head}.png", d.y, d.m, d.d, hms.0, hms.1, hms.2)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(s: &str) -> Vec<String> {
        Words::new(s).rows.iter().map(|r| r.concat()).collect()
    }

    #[test]
    fn words_are_split_into_rows() {
        assert_eq!(rows("謹賀新年"), ["謹賀新年"]);
        assert_eq!(rows("一二三四五六七八九"), ["一二三四五六七八", "九"]);
        assert_eq!(rows("\r\n一富士\r\n\r\n二鷹\r三茄子\n \n"), ["一富士", "", "二鷹", "三茄子"]);
        assert!(Words::new(" \n　").is_empty());
        let w = Words::new("一\n二\n三\n四\n五");
        assert_eq!((w.count, w.over()), (5, true));
        assert_eq!(main_text(&w, 504.0, 696.0).len(), 4);
        let w = Words::new(&"春".repeat(32));
        assert_eq!((w.count, w.over()), (32, false));
        assert_eq!(clusters("か\u{3099}👍🏽👨‍👩‍👧🇯🇵é葛\u{E0100}").len(), 6);
    }

    /// 日付は和暦の漢数字。1年は元年。
    #[test]
    fn dates_in_kanji() {
        let t = |y, m, d| date_text(Date { y, m, d });
        assert_eq!(t(2026, 12, 29), "令和八年十二月二十九日");
        assert_eq!(t(2019, 5, 1), "令和元年五月一日");
        assert_eq!(t(2028, 1, 10), "令和十年一月十日");
        assert_eq!(t(2038, 10, 31), "令和二十年十月三十一日");
    }

    /// 空白はマスを空けるだけで描かない。「ー」は回し、「、」は右上に寄せる。
    #[test]
    fn glyphs_on_the_paper() {
        let g = main_text(&Words::new("春 ー、"), 504.0, 696.0);
        assert_eq!(g.iter().map(|g| (g.text.as_str(), g.turn)).collect::<Vec<_>>(), [("春", false), ("ー", true), ("、", false)]);
        assert!(g[1].y - g[0].y > g[0].size * 2.0);
        assert!(g[2].x > g[1].x);
        // 名前は日付の左
        let s = side_text("令和八年", " 鬼瓦ついな ", 504.0, 696.0);
        assert_eq!(s.len(), 9);
        assert!(s[4].x < s[0].x);
        assert_eq!(side_text("令和八年", "  ", 504.0, 696.0).len(), 4);
        assert_eq!(Seal::new(1024.0, 1413.0).text().len(), 7);
        assert_eq!(specks(504.0, 696.0).len(), 1209);
    }

    #[test]
    fn file_names() {
        let d = Date { y: 2026, m: 12, d: 9 };
        assert_eq!(file_name("謹賀新年\n一陽来復", d, (6, 39, 5)), "書き初め_20261209_063905_謹賀新年一陽.png");
        assert_eq!(file_name("a/b:c 春?", d, (23, 0, 0)), "書き初め_20261209_230000_abc春.png");
        assert_eq!(file_name("//", d, (0, 0, 0)), "書き初め_20261209_000000.png");
    }
}
