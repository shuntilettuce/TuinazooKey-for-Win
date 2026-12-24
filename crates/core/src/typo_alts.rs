//! 物理キーの打ち間違いの直し。打ったキーの並びを1か所だけ打ち直し (隣のキー・余分な1打・入れ替え・抜けた1打)、
//! 今のローマ字の表で読みに直して、エンジンに「読みの打ち直し」(set_alt_readings) として渡す。
//! エンジンの直しはふつうのローマ字 (QWERTY) を前提に読みから作るので、AZIKやACT (Dvorak) では合わない。
//! 打ったキーから作れば、どの表でも同じに効く。shunti IMEの typo_alts と同じ作り。

use crate::keymap::Layout;
use crate::romaji::{Romaji, Table};
use std::collections::HashSet;

const ROWS: [&str; 3] = ["qwertyuiop[]", "asdfghjkl;'", "zxcvbnm,./"];
/// 抜けやすい字 (エンジンのローマ字の直しと同じ)
const DROPPED: &str = "aiueonxtsrkhy";
/// これより長いキーの並びは見ない (打ち直しの数がキーの数に比例して増えるため)
const MAX_KEYS: usize = 64;

/// 隣の物理キー: 同じ段の左右と、上の段の同じ位置と右・下の段の左と同じ位置。
fn neighbors(k: char) -> Vec<char> {
    let mut out = Vec::new();
    for (r, row) in ROWS.iter().enumerate() {
        let Some(j) = row.chars().position(|c| c == k) else { continue };
        let put = |out: &mut Vec<char>, rr: usize, c: isize| {
            if c >= 0 {
                if let Some(x) = ROWS[rr].chars().nth(c as usize) {
                    out.push(x);
                }
            }
        };
        let j = j as isize;
        put(&mut out, r, j - 1);
        put(&mut out, r, j + 1);
        if r > 0 {
            put(&mut out, r - 1, j);
            put(&mut out, r - 1, j + 1);
        }
        if r < 2 {
            put(&mut out, r + 1, j - 1);
            put(&mut out, r + 1, j);
        }
    }
    out
}

/// 選んだ配列の字を打った物理キー (QWERTYの位置)。
fn qwerty_of(c: char, layout: Layout) -> char {
    (' '..='~').find(|&q| layout.map(q) == c).unwrap_or(c)
}

/// 打った字の隣の字。DvorakやColemakの時は、物理キーの隣を選んだ配列の字に読み替える。
fn neighbor_chars(c: char, layout: Layout) -> Vec<char> {
    neighbors(qwerty_of(c, layout)).into_iter().map(|q| layout.map(q)).collect()
}

fn plain_key(c: char) -> bool {
    c.is_ascii_lowercase() || c.is_ascii_digit() || "-';:,./[]".contains(c)
}

/// キーの並びを表に通して読みにする (打ちかけは確定の時と同じに出す)。
fn decode(t: &Table, keys: &[char]) -> Vec<char> {
    let mut r = Romaji::default();
    for &c in keys {
        r.push(t, c);
    }
    r.flush(t);
    r.kana().chars().collect()
}

fn kana_only(s: &[char]) -> bool {
    s.iter().all(|&c| ('\u{3041}'..='\u{3096}').contains(&c) || ('\u{30A1}'..='\u{30FA}').contains(&c) || c == 'ー')
}

/// 読みの打ち直し。keys = 打ったキー、all = 今の読み全体、off = 変換する所の始まり (allの字の位置)。
/// 返すのは all[off..] の打ち直し。キーを表に通した読みが all と合わない時 (カーソルを動かした・大文字を混ぜた等) は None。
pub fn alt_readings(t: &Table, keys: &str, layout: Layout, all: &str, off: usize) -> Option<Vec<String>> {
    let keys: Vec<char> = keys.chars().collect();
    if keys.is_empty() || keys.len() > MAX_KEYS || !keys.iter().all(|&c| plain_key(c)) {
        return None;
    }
    let all: Vec<char> = all.chars().collect();
    let n = all.len();
    if off > n {
        return None;
    }
    let d0 = decode(t, &keys);
    if d0 != all {
        return None;
    }
    // 1か所を直したキーの並び
    let mut vars: Vec<Vec<char>> = Vec::new();
    let k = keys.len();
    for i in 0..k {
        if k > 1 {
            let mut v = keys.clone();
            v.remove(i);
            vars.push(v);
        }
        for nb in neighbor_chars(keys[i], layout) {
            if nb != keys[i] {
                let mut v = keys.clone();
                v[i] = nb;
                vars.push(v);
            }
        }
        if i + 1 < k && keys[i] != keys[i + 1] {
            let mut v = keys.clone();
            v.swap(i, i + 1);
            vars.push(v);
        }
    }
    for i in 0..=k {
        for c in DROPPED.chars() {
            let mut v = keys.clone();
            v.insert(i, c);
            vars.push(v);
        }
        if i > 0 {
            let mut v = keys.clone();
            v.insert(i, keys[i - 1]);
            vars.push(v);
        }
    }
    let reading: String = all[off..].iter().collect();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for v in vars {
        let d = decode(t, &v);
        let m = d.len();
        let mut p = 0;
        while p < n && p < m && d[p] == d0[p] {
            p += 1;
        }
        let mut q = 0;
        while q < n - p && q < m - p && d[m - 1 - q] == d0[n - 1 - q] {
            q += 1;
        }
        if (p == n && m == n) || p < off {
            continue;
        }
        let mid = &d[p..m - q];
        if !kana_only(mid) {
            continue;
        }
        let alt: String = all[off..p].iter().chain(mid.iter()).chain(all[n - q..].iter()).collect();
        if alt != reading && seen.insert(alt.clone()) {
            out.push(alt);
        }
    }
    Some(out)
}

/// 打ち直しの1つ。keys は直したキーの並び、reading はその読み。
/// typed_marks は打ったキーのうち消した・置き換えたキーの範囲、fixed_marks は直したキーのうち足した・置き換えたキーの範囲 (どちらもキーの位置)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeyFix {
    pub keys: String,
    pub reading: String,
    pub typed_marks: Vec<(usize, usize)>,
    pub fixed_marks: Vec<(usize, usize)>,
}

/// 読みの [a, b) (字の位置) の中だけを変える1か所の打ち直しを並べる (巻物で「どのキーをどう直したか」を見せる)。
pub fn key_fixes(t: &Table, keys: &str, layout: Layout, a: usize, b: usize) -> Vec<KeyFix> {
    let keys: Vec<char> = keys.chars().collect();
    if keys.is_empty() || keys.len() > MAX_KEYS || !keys.iter().all(|&c| plain_key(c)) {
        return Vec::new();
    }
    let d0 = decode(t, &keys);
    let n = d0.len();
    let k = keys.len();
    // (直したキー, 打ったキーの印, 直したキーの印)
    let mut vars: Vec<(Vec<char>, (usize, usize), (usize, usize))> = Vec::new();
    for i in 0..k {
        if k > 1 {
            let mut v = keys.clone();
            v.remove(i);
            vars.push((v, (i, i + 1), (0, 0)));
        }
        for nb in neighbor_chars(keys[i], layout) {
            if nb != keys[i] {
                let mut v = keys.clone();
                v[i] = nb;
                vars.push((v, (i, i + 1), (i, i + 1)));
            }
        }
        if i + 1 < k && keys[i] != keys[i + 1] {
            let mut v = keys.clone();
            v.swap(i, i + 1);
            vars.push((v, (i, i + 2), (i, i + 2)));
        }
    }
    for i in 0..=k {
        let mut ins: Vec<char> = DROPPED.chars().collect();
        if i > 0 {
            ins.push(keys[i - 1]);
        }
        for c in ins {
            let mut v = keys.clone();
            v.insert(i, c);
            vars.push((v, (0, 0), (i, i + 1)));
        }
    }
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (v, tm, fm) in vars {
        let d = decode(t, &v);
        let m = d.len();
        let mut p = 0;
        while p < n && p < m && d[p] == d0[p] {
            p += 1;
        }
        let mut q = 0;
        while q < n - p && q < m - p && d[m - 1 - q] == d0[n - 1 - q] {
            q += 1;
        }
        // 変わった所が [a, b) の近く (前後1字まで) に収まるものだけ
        if (p == n && m == n) || p + 1 < a || n - q > b + 1 || !kana_only(&d[p..m - q]) {
            continue;
        }
        let reading: String = d.iter().collect();
        if !seen.insert(reading.clone()) {
            continue;
        }
        let mark = |r: (usize, usize)| if r.1 > r.0 { vec![r] } else { Vec::new() };
        out.push(KeyFix { keys: v.iter().collect(), reading, typed_marks: mark(tm), fixed_marks: mark(fm) });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::romaji::bundled_tables;

    fn named(id: &str) -> Table {
        bundled_tables().into_iter().find(|(x, _)| x == id).map(|(_, p)| Table::from_pairs(&p)).unwrap()
    }

    #[test]
    fn qwerty_neighbor() {
        let t = Table::standard();
        // saukou の a は s の隣のキーではないが、sa→さ の a を入れ替え・余分な1打などで さいこう に届く
        let alts = alt_readings(&t, "saikoi", Layout::Qwerty, "さいこい", 0).unwrap();
        assert!(alts.contains(&"さいこう".to_string()), "{alts:?}");
        // 読みが合わない (打ったキーと別の読み) 時は作らない
        assert!(alt_readings(&t, "saikou", Layout::Qwerty, "さいこい", 0).is_none());
    }

    #[test]
    fn azik_uses_its_table() {
        // AZIKの kz = かん。隣の kx は AZIK で別の字になるので、表を通して読みを作る
        let t = named("azik");
        let d: String = decode(&t, &"kzsz".chars().collect::<Vec<_>>()).into_iter().collect();
        let alts = alt_readings(&t, "kzsz", Layout::Qwerty, &d, 0).unwrap();
        assert!(!alts.is_empty());
        assert!(alts.iter().all(|a| a.chars().count() >= 1));
    }

    #[test]
    fn dvorak_neighbors_are_physical() {
        // Dvorakの o (QWERTYの s の位置) の隣は a (QWERTYの a)・e (QWERTYの d)
        let nb = neighbor_chars('o', Layout::Dvorak);
        assert!(nb.contains(&'a') && nb.contains(&'e'), "{nb:?}");
    }

    #[test]
    fn suffix_only() {
        let t = Table::standard();
        let alts = alt_readings(&t, "kyouhasaikoi", Layout::Qwerty, "きょうはさいこい", 4).unwrap();
        assert!(alts.contains(&"さいこう".to_string()), "{alts:?}");
        assert!(alts.iter().all(|a| a.chars().count() <= 5));
    }
}
