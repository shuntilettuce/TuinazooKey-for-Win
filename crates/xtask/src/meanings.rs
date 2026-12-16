//! 意味パネルの語義の表 (data/tuinazookey_meanings.tsv) を作る。
//!
//! 1行に「見出し TAB 読み TAB 出どころ TAB 語義」。出どころは w (Wiktionary日本語版) か p (Wikipedia日本語版の記事冒頭)。
//! 見出しの順に並べ、引く側は二分探索する。

use std::collections::{BTreeMap, HashSet};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;

type R = Result<(), String>;

/// 1つの語義の長さの上限 (字)。意味パネルに収まる長さにする
const GLOSS_MAX: usize = 120;
/// 1つの見出しに出す語義の数
const SENSES_MAX: usize = 3;

pub fn out_path(root: &Path) -> std::path::PathBuf {
    root.join("data/tuinazookey_meanings.tsv")
}

fn clip(s: &str, n: usize) -> String {
    let s: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let s = s.replace('\t', " ");
    if s.chars().count() <= n {
        return s;
    }
    let mut t: String = s.chars().take(n - 1).collect();
    t.push('…');
    t
}

fn is_kana(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| ('\u{3041}'..='\u{309f}').contains(&c) || c == 'ー')
}

/// kaikki.org の日本語版Wiktionaryの抽出 (raw-wiktextract-data.jsonl.gz) から、日本語の語義を取り出す
pub fn wikt(args: &[String], root: &Path) -> R {
    let src = args.first().ok_or("使い方: xtask meanings-wikt <raw-wiktextract-data.jsonl.gz>")?;
    let f = std::fs::File::open(src).map_err(|e| e.to_string())?;
    let rd = BufReader::new(flate2::read::GzDecoder::new(f));
    // 見出し -> (読み, 語義の並び)
    let mut map: BTreeMap<String, (String, Vec<String>)> = BTreeMap::new();
    let mut n_in = 0usize;
    let mut redirect: BTreeMap<String, String> = BTreeMap::new();
    for line in rd.lines() {
        let line = line.map_err(|e| e.to_string())?;
        let v: serde_json::Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(_) => continue,
        };
        if v["lang_code"] != "ja" {
            continue;
        }
        let Some(word) = v["word"].as_str() else { continue };
        if word.is_empty() || word.chars().count() > 24 {
            continue;
        }
        n_in += 1;
        // 読みは「transliteration」の形だけから取る (活用表の形を読みにしない)。かなの見出しはそれ自体が読み
        let reading = if is_kana(word) {
            word.to_string()
        } else {
            v["forms"]
                .as_array()
                .and_then(|fs| {
                    fs.iter()
                        .filter(|f| f["tags"].as_array().is_some_and(|t| t.iter().any(|t| t == "transliteration")))
                        .filter_map(|f| f["form"].as_str())
                        .map(|s| s.replace('-', ""))
                        .find(|s| is_kana(s))
                })
                .unwrap_or_default()
        };
        let e = map.entry(word.to_string()).or_insert_with(|| (String::new(), Vec::new()));
        if e.0.is_empty() {
            e.0 = reading;
        }
        for s in v["senses"].as_array().into_iter().flatten() {
            if e.1.len() >= SENSES_MAX {
                break;
            }
            // 「やさしいの漢字表記」のような、別の見出しを指すだけの語義は、後で指す先の語義に置き換える
            if let Some(to) = s["form_of"].as_array().and_then(|f| f.first()).and_then(|f| f["word"].as_str()) {
                if to != word {
                    redirect.entry(word.to_string()).or_insert_with(|| to.to_string());
                    continue;
                }
            }
            let Some(g) = s["glosses"].as_array().and_then(|g| g.last()).and_then(|g| g.as_str()) else { continue };
            let g = clip(g.trim_end_matches('。'), GLOSS_MAX);
            if g.chars().count() >= 2 && !e.1.contains(&g) {
                e.1.push(g);
            }
        }
    }
    // 語義の無い見出しは、指す先の語義を借りる
    for (w, to) in &redirect {
        if map.get(w).is_some_and(|e| e.1.is_empty()) {
            if let Some(gs) = map.get(to).map(|e| e.1.clone()).filter(|g| !g.is_empty()) {
                map.get_mut(w).unwrap().1 = gs;
            }
        }
    }
    let mut rows: Vec<String> = map
        .into_iter()
        .filter(|(_, (_, gs))| !gs.is_empty())
        .map(|(w, (r, gs))| format!("{w}\t{r}\tw\t{}", gs.join(" ／ ")))
        .collect();
    // 前に作ったWikipediaの行は残す
    let out = out_path(root);
    rows.extend(read_rows(&out).into_iter().filter(|l| l.split('\t').nth(2) == Some("p")));
    write_rows(&out, rows)?;
    println!("Wiktionary: 日本語の見出し {n_in} 件を読んだ → {}", out.display());
    Ok(())
}

fn read_rows(p: &Path) -> Vec<String> {
    std::fs::read_to_string(p).map(|s| s.lines().filter(|l| !l.starts_with('#') && !l.is_empty()).map(String::from).collect()).unwrap_or_default()
}

fn write_rows(p: &Path, mut rows: Vec<String>) -> R {
    // 見出しの順 (バイト順) に並べる。引く側の二分探索がこの順を前提にする
    rows.sort_by(|a, b| a.split('\t').next().cmp(&b.split('\t').next()).then(a.cmp(b)));
    let mut seen = HashSet::new();
    rows.retain(|r| seen.insert(r.clone()));
    let mut f = std::io::BufWriter::new(std::fs::File::create(p).map_err(|e| e.to_string())?);
    writeln!(f, "# TuinazooKey 意味パネルの語義。見出し TAB 読み TAB 出どころ (w=Wiktionary日本語版、p=Wikipedia日本語版の記事冒頭) TAB 語義").map_err(|e| e.to_string())?;
    writeln!(f, "# どちらもCC BY-SA 4.0。出典と加工の内容は NOTICE-dictionaries.txt。見出しのバイト順に並べる").map_err(|e| e.to_string())?;
    for r in &rows {
        writeln!(f, "{r}").map_err(|e| e.to_string())?;
    }
    println!("{} 行", rows.len());
    Ok(())
}

/// Kiwix のWikipedia日本語版 (mini、ZIM形式) から、記事の冒頭の1文を取り出す。
/// Wiktionaryに無い見出しだけを足す (Wiktionaryの行が先)
pub fn wiki(args: &[String], root: &Path) -> R {
    use std::io::{Read, Seek, SeekFrom};
    let src = args.first().ok_or("使い方: xtask meanings-wiki <wikipedia_ja_all_mini_*.zim>")?;
    let mut f = std::io::BufReader::new(std::fs::File::open(src).map_err(|e| e.to_string())?);
    let mut rd = |f: &mut std::io::BufReader<std::fs::File>, at: u64, n: usize| -> Result<Vec<u8>, String> {
        f.seek(SeekFrom::Start(at)).map_err(|e| e.to_string())?;
        let mut b = vec![0u8; n];
        f.read_exact(&mut b).map_err(|e| e.to_string())?;
        Ok(b)
    };
    let u32le = |b: &[u8], i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    let u64le = |b: &[u8], i: usize| u64::from_le_bytes(b[i..i + 8].try_into().unwrap());
    let h = rd(&mut f, 0, 80)?;
    if u32le(&h, 0) != 72173914 {
        return Err("ZIMではありません".into());
    }
    let (n_entry, n_cluster) = (u32le(&h, 24) as usize, u32le(&h, 28) as usize);
    let (url_ptr, cluster_ptr, mime_pos, checksum) = (u64le(&h, 32), u64le(&h, 48), u64le(&h, 56), u64le(&h, 72));
    let main_page = u32le(&h, 64);
    // MIMEの一覧 (0で終わる文字列の並び、空の文字列で終わり)
    let mb = rd(&mut f, mime_pos, 4096)?;
    let mimes: Vec<String> = mb.split(|&c| c == 0).take_while(|s| !s.is_empty()).map(|s| String::from_utf8_lossy(s).into_owned()).collect();
    let html = mimes.iter().position(|m| m.starts_with("text/html")).ok_or("text/htmlがありません")? as u16;
    let ub = rd(&mut f, url_ptr, n_entry * 8)?;
    let cb = rd(&mut f, cluster_ptr, n_cluster * 8)?;
    let cpos: Vec<u64> = (0..n_cluster).map(|i| u64le(&cb, i * 8)).collect();
    // 記事の項目 (クラスタ, ブロブ, 見出し) を集め、クラスタの順に並べて1つずつ解く
    let mut arts: Vec<(u32, u32, String)> = Vec::new();
    for i in 0..n_entry {
        if i as u32 == main_page {
            continue;
        }
        let e = rd(&mut f, u64le(&ub, i * 8), 512)?;
        let mime = u16::from_le_bytes([e[0], e[1]]);
        let ns = e[3];
        if mime != html || !(ns == b'C' || ns == b'A') {
            continue;
        }
        let (cl, bl) = (u32le(&e, 8), u32le(&e, 12));
        let rest = &e[16..];
        let mut parts = rest.split(|&c| c == 0);
        let url = String::from_utf8_lossy(parts.next().unwrap_or(&[])).into_owned();
        let title = String::from_utf8_lossy(parts.next().unwrap_or(&[])).into_owned();
        let title = if title.is_empty() { url } else { title };
        let t = title.replace('_', " ");
        if t.chars().count() > 24 || t.contains(['(', '（', ':', '/']) {
            continue;
        }
        arts.push((cl, bl, t));
    }
    arts.sort();
    println!("記事 {} 件", arts.len());
    let have_w: HashSet<String> =
        read_rows(&out_path(root)).iter().filter(|l| l.split('\t').nth(2) == Some("w")).filter_map(|l| l.split('\t').next().map(String::from)).collect();
    let mut rows: Vec<String> = read_rows(&out_path(root)).into_iter().filter(|l| l.split('\t').nth(2) == Some("w")).collect();
    let a = root.join("assets");
    let mut eng = tzk_kkc::Engine::open(&a.join("kkc_lex_clean.bin"), &a.join("shuntelligence-open-XS6.bin"), None)?;
    let (mut xz, mut added) = (0usize, 0usize);
    let mut i = 0;
    while i < arts.len() {
        let cl = arts[i].0 as usize;
        let mut j = i;
        while j < arts.len() && arts[j].0 as usize == cl {
            j += 1;
        }
        let end = if cl + 1 < n_cluster { cpos[cl + 1] } else { checksum };
        let raw = rd(&mut f, cpos[cl], (end - cpos[cl]) as usize)?;
        let (comp, ext) = (raw[0] & 0x0f, raw[0] & 0x10 != 0);
        let data: Vec<u8> = match comp {
            0 | 1 => raw[1..].to_vec(),
            5 => {
                let mut out = Vec::new();
                let mut src = &raw[1..];
                match ruzstd::decoding::StreamingDecoder::new(&mut src) {
                    Ok(mut d) => {
                        let _ = d.read_to_end(&mut out);
                    }
                    Err(_) => {}
                }
                out
            }
            _ => {
                xz += 1;
                Vec::new()
            }
        };
        if !data.is_empty() {
            let w = if ext { 8 } else { 4 };
            let off = |k: usize| -> usize { if ext { u64le(&data, k * 8) as usize } else { u32le(&data, k * 4) as usize } };
            let nb = off(0) / w - 1;
            for (_, bl, title) in &arts[i..j] {
                let b = *bl as usize;
                if b >= nb || have_w.contains(title) {
                    continue;
                }
                let (s, e) = (off(b), off(b + 1));
                if e > data.len() || s > e {
                    continue;
                }
                let page = String::from_utf8_lossy(&data[s..e]);
                if let Some((reading, gloss)) = lead(title, &page) {
                    // 変換の辞書にある語 (読みと表記が一致する語) だけ。候補に出ない記事名は引かれないので入れない
                    if reading.is_empty() || !eng.has_word(&reading, title) {
                        continue;
                    }
                    rows.push(format!("{title}\t{reading}\tp\t{gloss}"));
                    added += 1;
                }
            }
        }
        i = j;
    }
    println!("Wikipedia: {added} 行を足した (xzのクラスタ {xz} 個は読めず)");
    write_rows(&out_path(root), rows)
}

/// 記事のHTMLから、最初の段落の1文目と読みを取り出す
fn lead(title: &str, page: &str) -> Option<(String, String)> {
    let mut rest = page;
    while let Some(p) = rest.find("<p") {
        let after = &rest[p..];
        let body_start = after.find('>')? + 1;
        let close = after.find("</p>")?;
        let text = plain(&after[body_start..close.max(body_start)]);
        rest = &after[close + 4..];
        if text.chars().count() < 10 {
            continue;
        }
        if text.contains("曖昧さ回避") || text.contains("以下のもの") || text.trim_end_matches('。').ends_with("を指す") {
            return None;
        }
        let first = match text.find('。') {
            Some(k) => &text[..k],
            None => text.as_str(),
        };
        // 「東京タワー（とうきょうタワー、…）は、」のような頭は、パネルの見出しと重なるので落とす
        let body = match first.find("は、") {
            Some(k) if first[..k].trim_start_matches('『').starts_with(title) && first[..k].chars().count() <= 80 => &first[k + "は、".len()..],
            _ => first,
        };
        let gloss = clip(body, GLOSS_MAX);
        let mut reading = String::new();
        if let Some(r) = text.trim_start_matches('『').strip_prefix(title).map(|r| r.trim_start_matches('』')) {
            if let Some(r) = r.strip_prefix('（').or_else(|| r.strip_prefix('(')) {
                // 読みはかな (カタカナはひらがなにし、空白と・を落とす)
                let cand: String = r.chars().take_while(|c| !"、,）)；;".contains(*c)).filter(|c| !" 　・".contains(*c)).map(|c| if ('\u{30a1}'..='\u{30f6}').contains(&c) { char::from_u32(c as u32 - 0x60).unwrap_or(c) } else { c }).collect();
                if is_kana(&cand) {
                    reading = cand;
                }
            }
        }
        return Some((reading, gloss));
    }
    None
}

/// タグを落とし、文字参照を戻し、[1] のような注の印を消す
fn plain(html: &str) -> String {
    let mut s = String::new();
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => s.push(c),
            _ => {}
        }
    }
    let mut t = String::new();
    let mut it = s.split('&');
    t.push_str(it.next().unwrap_or(""));
    for part in it {
        if let Some(k) = part.find(';') {
            let (ent, tail) = (&part[..k], &part[k + 1..]);
            let ch = match ent {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "nbsp" => Some(' '),
                "#39" | "apos" => Some('\''),
                _ if ent.starts_with("#x") => u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32),
                _ if ent.starts_with('#') => ent[1..].parse().ok().and_then(char::from_u32),
                _ => None,
            };
            match ch {
                Some(c) => {
                    t.push(c);
                    t.push_str(tail);
                }
                None => {
                    t.push('&');
                    t.push_str(part);
                }
            }
        } else {
            t.push('&');
            t.push_str(part);
        }
    }
    // [1] [注 1] のような注の印
    let mut out = String::new();
    let mut chars = t.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '[' {
            let look: String = chars.clone().take_while(|&x| x != ']').collect();
            if look.chars().count() <= 6 && chars.clone().nth(look.chars().count()) == Some(']') {
                for _ in 0..=look.chars().count() {
                    chars.next();
                }
                continue;
            }
        }
        out.push(c);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}
