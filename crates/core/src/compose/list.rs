//! 候補の一覧を作る (本家2.877の並び)。
//!
//! 読み全体を1つで選ぶ時 (短い文・区切りを動かした時) は、
//!   全体の変換 → カタカナ・ひらがな → 読みの先頭の一部の語 (長い順)
//! 長い文の時は、先頭の文節の候補を前に足す。
//! ギリシャ文字・顔文字と、その後ろの文字種の形は、普通の変換を1画面ほど並べた後に置く。「きのう」などの日付は2番目から並ぶ。

use super::*;
use crate::template;

/// 読み全体を1つで選ぶ字数。これより長い文は先頭の文節から選ぶ
/// (本家の46文の記録: 11字までの文はほとんどが全体、12字の「今日はいい天気ですね」からは文節)
pub(super) const WHOLE_LEN: usize = 11;
/// 先頭の文節の候補の数
const FIRSTS: usize = 5;
/// 旧字体・異体字でも、この回数だけ選んだ語は普通の語と同じに扱う (本家2.877)
const OLD_FORM_KEEP: u32 = 3;
/// 罫線を出す読み・注釈と、入れる位置 (前に置くほかの候補の数)
const RULED_READING: &str = "けいせん";
/// 踊り字の候補 (本家2.873と同じ読みと並び)。
const ITERATION: [(&str, &[&str]); 4] = [
    ("おどりじ", &["ゝ", "ゞ", "ヽ", "ヾ", "々"]),
    ("くりかえし", &["ゝ", "ゞ", "ヽ", "ヾ", "々"]),
    ("どう", &["〃"]),
    ("おなじ", &["々"]),
];
pub(super) const RULED_NOTE: &str = "罫線";
pub(super) const DATE_NOTE: &str = "日付";
const RULED_AT: usize = 7;
/// 顔文字・ギリシャ文字の前に並べる、普通の変換の数 (本家2.877の「ねこ」)
const BEFORE_FACES: usize = 9;
/// 先頭の一部の語を引く長さの上限
const PREFIX_LEN: usize = 10;

/// 読み (units) の候補の一覧。clauses はいま見えている変換、edited は区切りを自分で動かしたか。
/// keep なら、いま見えている形をそのまま1番目に置く (確定を取り消した文と、声で入れた文)。
/// `svc.left`・`svc.right` はこの読みの左右の文にしておく。
pub(super) fn build(svc: &mut Services, units: &[Uc], clauses: &[Clause], edited: bool, keep: bool) -> Vec<Cand> {
    let reading: String = units.iter().map(|u| u.ch).collect();
    let v = raw(svc, units, &reading, clauses, edited, keep);
    let mut v = apply_ranks(svc.hist, units, v);
    let r: Vec<char> = reading.chars().collect();
    let mut learned: Vec<(usize, Vec<String>)> = Vec::new();
    for c in v.iter_mut() {
        if !learned.iter().any(|(u, _)| *u == c.used) {
            let rd: String = r.iter().take(c.used).collect();
            learned.push((c.used, svc.hist.get(&rd).to_vec()));
        }
        c.learned = learned.iter().any(|(u, w)| *u == c.used && w.contains(&c.text));
    }
    if svc.cfg.group_cands {
        let dates = svc.cfg.show_dates && !crate::dates::relative_candidates(&reading).is_empty();
        v = group_candidates(v, dates);
    }
    v
}

/// 順位の段で並べ直す。上げた語は同じ長さの候補の先頭へ (▲▲ が ▲ より前)、下げた語は最後へ (Mac版と同じ)。
pub(super) fn apply_ranks(hist: &History, units: &[Uc], mut v: Vec<Cand>) -> Vec<Cand> {
    let r: Vec<char> = units.iter().map(|u| u.ch).collect();
    let mut lens: Vec<usize> = v.iter().map(|c| c.used).collect();
    lens.sort_unstable();
    lens.dedup();
    for u in lens {
        let rd: String = r.iter().take(u).collect();
        let at: Vec<usize> = (0..v.len()).filter(|&i| v[i].used == u && v[i].kind == CandKind::Normal).collect();
        for &i in &at {
            v[i].rank = hist.rank(&rd, &v[i].text);
        }
        if at.iter().all(|&i| v[i].rank == 0) {
            continue;
        }
        let mut own: Vec<Cand> = at.iter().map(|&i| v[i].clone()).collect();
        own.sort_by_key(|c| -c.rank);
        for (i, c) in at.into_iter().zip(own) {
            v[i] = c;
        }
    }
    v
}

/// 候補を足す。同じ長さの同じ表記があれば、注釈だけを移す。
fn push(v: &mut Vec<Cand>, c: Cand) {
    if c.text.is_empty() {
        return;
    }
    if let Some(e) = v.iter_mut().find(|x| x.text == c.text && x.used == c.used) {
        if e.note.is_empty() && !c.note.is_empty() {
            e.note = c.note;
        }
        return;
    }
    v.push(c);
}

/// at 番目に入れる。すでに後ろにあれば引き上げ、前にあれば何もしない。入れたらtrue
fn raise(v: &mut Vec<Cand>, at: usize, c: Cand) -> bool {
    let at = at.min(v.len());
    if let Some(i) = v.iter().position(|x| x.text == c.text && x.used == c.used) {
        if i < at {
            return false;
        }
        v.remove(i);
    }
    v.insert(at.min(v.len()), c);
    true
}

/// 「新字体を優先する」で後ろに回す表記か。旧字体・異体字を含み、順位を上げた語・登録した語・3回選んだ語ではない物。
pub(super) fn old_form(svc: &Services, reading: &str, s: &str) -> bool {
    svc.cfg.new_kanji
        && svc.data.has_variant(s)
        && svc.hist.rank(reading, s) <= 0
        && svc.hist.count(reading, s) < OLD_FORM_KEEP
        && !svc.user.iter().any(|w| w.reading == reading && w.surface == s)
}

/// 旧字体・異体字を含む候補を、同じ長さの候補の後ろへ回す (本家2.877)。shown はいま見えている形で、動かさない。
fn new_forms_first(svc: &Services, chars: &[char], shown: &str, v: &mut [Cand]) {
    if !svc.cfg.new_kanji {
        return;
    }
    let mut lens: Vec<usize> = v.iter().map(|c| c.used).collect();
    lens.sort_unstable();
    lens.dedup();
    for u in lens {
        let rd: String = chars.iter().take(u).collect();
        let at: Vec<usize> = (0..v.len()).filter(|&i| v[i].used == u && v[i].text != shown).collect();
        let (new, old): (Vec<Cand>, Vec<Cand>) = at.iter().map(|&i| v[i].clone()).partition(|c| !old_form(svc, &rd, &c.text));
        if old.is_empty() || new.is_empty() {
            continue;
        }
        for (i, c) in at.into_iter().zip(new.into_iter().chain(old)) {
            v[i] = c;
        }
    }
}

fn raw(svc: &mut Services, units: &[Uc], reading: &str, clauses: &[Clause], edited: bool, keep: bool) -> Vec<Cand> {
    let cfg = svc.cfg;
    let data = svc.data;
    let n = units.len();
    let left = svc.left;
    let right = svc.right;
    #[allow(unused_mut)]
    let mut top = surfaces(clauses);
    let first = clauses.first().map(|c| (c.surface.clone(), c.reading.chars().count())).unwrap_or_default();
    let learned = if cfg.hide_learned { Vec::new() } else { svc.hist.get(reading).to_vec() };
    // 読み切れない英字で終わる時 (今日はm) は、そこまでの文節から選ぶ
    let cut = reading.chars().last().map(|c| c.is_ascii_alphabetic()).unwrap_or(false);
    let latin = match svc.engine.as_deref_mut() {
        Some(e) if cfg.latin => latin_hit(e, svc.typed.as_ref(), reading),
        _ => None,
    };
    let whole = edited || latin.is_some() || clauses.len() <= 1 || (n <= WHOLE_LEN && !cut) || !learned.is_empty() || svc.hist.top_ranked(reading).is_some();

    // 前に選んだ表記・順位を上げた表記から始める
    let mut v: Vec<Cand> = Vec::new();
    if whole && clauses.len() > 1 {
        if let Some(s) = svc.hist.top_ranked(reading) {
            push(&mut v, Cand::plain(s).used(n));
        }
        if cfg.learn {
            if let Some(s) = learned.iter().find(|s| !old_form(svc, reading, s)) {
                push(&mut v, Cand::plain(s.clone()).used(n));
            }
        }
    }
    let mut firsts: Vec<Cand> = Vec::new();
    let mut words: Vec<Cand> = Vec::new();
    let mut faces_at = 1;
    let chars: Vec<char> = reading.chars().collect();
    if let Some(e) = svc.engine.as_deref_mut() {
        if !right.is_empty() {
            e.set_right_ctx(right);
        }
        // エンジンの打ち間違いの直しは、この一覧を作る時だけ入れる。ライブ変換・最初の変換・文節の区切りには入れない。
        // 直した読みで区切ると、文節の読みと打った読みがずれて表示が崩れるため。
        // エンジンは直した語を印なしで普通の結果に混ぜて返すので、直しを切った結果と入れた結果を比べ、
        // 入れた時にだけ出た語を直しとみなす
        prime(e, cfg, svc.table, svc.typed.as_ref(), reading, false);
        #[allow(unused_mut)]
        let mut res = e.convert(left, reading, 40);
        let sugg = e.last_suggest();
        let paths = if whole { Vec::new() } else { e.last_paths(10) };
        for p in &paths {
            let Some(c) = path_phrases(reading, p).into_iter().next() else { continue };
            push(&mut firsts, Cand::plain(c.surface.clone()).used(c.reading.chars().count()));
        }
        firsts.retain(|c| c.used < n);
        firsts.truncate(FIRSTS);
        // 上位の経路が同じ先頭の文節ばかりの時は、その文節だけを変換した候補で埋める
        if !whole {
            for s in e.convert(left, &clauses[0].reading, FIRSTS + 3) {
                if firsts.len() < FIRSTS && s != clauses[0].reading {
                    push(&mut firsts, Cand::plain(s).used(first.1));
                }
            }
        }
        #[cfg(test)]
        if let Some(x) = EXT_CANDS.with(|m| m.borrow().get(reading).cloned()) {
            if let Some(t) = x.first() {
                top = t.clone();
            }
            res = x;
        }
        push(&mut v, Cand::plain(top.clone()).used(n));
        for s in &learned {
            push(&mut v, Cand::plain(s.clone()).used(n));
        }
        // 3字までの短い読みは隣のキーの打ち直しが別の普通の語になりやすく (ふね→増え・かっこ→過去)、
        // 的外れな直しばかりになったので出さない。出すのも2個まで
        let fixes: Vec<String> = if cfg.typo && cfg.typo_fix >= 1 && n > 3 && n <= 24 {
            e.set_typo(true, 0.0);
            prime(e, cfg, svc.table, svc.typed.as_ref(), reading, true);
            if !right.is_empty() {
                e.set_right_ctx(right);
            }
            let with = e.convert(left, reading, 12);
            let spans = e.typo_spans();
            e.set_typo(false, 0.0);
            if typo_spans_are_words(data, svc.user, e, reading, &spans) {
                Vec::new()
            } else {
                with.into_iter().filter(|s| !res.contains(s)).take(2).collect()
            }
        } else {
            Vec::new()
        };
        let top_fixed = sugg.iter().any(|(k, _)| *k == Suggest::TypoTop);
        // 1語なら同音語を全部、文なら上位だけ (その後ろに、先頭の一部の語が並ぶ)
        let max = match (whole, clauses.len()) {
            (true, 1) => 40,
            (true, _) => 14,
            _ => 8,
        };
        for (i, s) in res.into_iter().take(max).enumerate() {
            // 1位にした打ち間違いの直しには印を付ける (打ったままの形は2位に残る)
            let c = if i == 0 && top_fixed { Cand::maybe(s, "") } else { Cand::plain(s) };
            push(&mut v, c.used(n));
        }
        drop_mixed_junk(&mut v);
        faces_at = v.len().min(BEFORE_FACES);
        // 提案の口に出たものを候補に戻す (日付・住所は自前で出すので入れない)
        for (k, s) in sugg {
            match k {
                Suggest::Typo => {
                    let at = v.len().min(2);
                    if !v.iter().any(|c| c.text == s) {
                        v.insert(at, Cand::maybe(s, "").used(n));
                    }
                }
                Suggest::English => push(&mut v, Cand::with(s, "英語").used(n)),
                Suggest::Symbol if cfg.show_emoji || cfg.show_kaomoji => push(&mut v, Cand::plain(s).used(n)),
                _ => {}
            }
        }
        // 英字の打ち分け: 打ったキーが辞書の英字の語に当たる時は2番目に (shunti IMEと同じ)
        if let Some(h) = latin {
            // 下の方にあっても引き上げる (OpenAI がエンジンの英字の候補として5番目に出ていた)
            let at = if latin_exact(svc.typed.as_ref(), &h) { 0 } else { 1 };
            v.retain(|c| c.text != h);
            v.insert(v.len().min(at), Cand::plain(h).used(n));
        }
        // 直した語は3番目あたりに入れる (先頭は打ったままの形のまま)
        let mut at = v.len().min(3);
        for s in fixes {
            if !v.iter().any(|c| c.text == s) {
                v.insert(at, Cand::maybe(s, "").used(n));
                at += 1;
            }
        }
        // 読みの先頭の一部の語 (長い順)。先頭の文節の長さは、語をつないだ形も出す
        for m in (1..n.min(PREFIX_LEN + 1)).rev() {
            if voicing::is_mark(chars[m]) {
                continue;
            }
            let r: String = chars[..m].iter().collect();
            let want = if m <= 3 { 24 } else { 12 };
            let all = e.convert(left, &r, want);
            if m == first.1 {
                for s in all.iter().take(8) {
                    push(&mut words, Cand::plain(s.clone()).used(m));
                }
            }
            for p in e.last_paths(want) {
                if let [(_, w)] = p.words.as_slice() {
                    push(&mut words, Cand::plain(String::from_utf16_lossy(w)).used(m));
                }
            }
        }
    } else {
        push(&mut v, Cand::plain(top.clone()).used(n));
    }
    new_forms_first(svc, &chars, &top, &mut v);
    new_forms_first(svc, &chars, &first.0, &mut firsts);
    new_forms_first(svc, &chars, "", &mut words);
    // 顔文字・ギリシャ文字を差し込む所。この後に足した候補の分も後ろへずれるよう、直前の候補を覚えておく
    let mark = v.get(faces_at.saturating_sub(1)).map(|c| c.text.clone());
    // 先頭の候補が絵文字なら、最初の文字の候補の後ろへ下げる
    if cfg.demote_emoji && v.len() > 1 && symbolic(&v[0].text) && !symbolic(reading) && !learned.contains(&v[0].text) {
        if let Some(i) = v.iter().position(|c| !symbolic(&c.text)) {
            let c = v.remove(i);
            v.insert(0, c);
        }
    }
    // 1番目の候補のすぐ後ろ: 計算の答え・単位・絵文字
    let mut near: Vec<Cand> = Vec::new();
    if cfg.show_calc {
        if let Some(r) = calc::evaluate(reading) {
            near.push(Cand::with(r.clone(), "計算"));
            near.push(Cand::with(format!("{}={}", text::half_width(reading).trim_end_matches('='), r), "式と答え"));
        }
    }
    if cfg.show_numbers {
        near.extend(crate::extras::unit_candidates(reading).into_iter().map(|s| Cand::with(s, "単位")));
    }
    if cfg.show_emoji {
        if let Some(es) = data.emoji.get(reading) {
            near.extend(es.iter().map(|s| Cand::with(s.clone(), "絵文字")));
        }
    }
    let mut at = 1;
    for c in near {
        if raise(&mut v, at, c.used(n)) {
            at += 1;
        }
    }
    // 記号のほかの形 (「」→【】、そうか・・・→そうか…) も、1番目の候補のすぐ後ろ
    let mut other = crate::symbols::whole(reading);
    if whole && other.is_empty() {
        other = crate::symbols::tail(&top);
    }
    for s in other.into_iter().filter(|s| cfg.show_emoji || !crate::symbols::is_emoji(s)) {
        if raise(&mut v, at, Cand::plain(s).used(n)) {
            at += 1;
        }
    }
    // 先頭の文節の候補は、いま見えている物を1番目に、ほかは長い順
    if !whole {
        firsts.sort_by_key(|c| std::cmp::Reverse(c.used));
        raise(&mut firsts, 0, Cand::plain(first.0.clone()).used(first.1));
        firsts.append(&mut v);
        v = firsts;
    }
    if cfg.show_variants {
        // Mac版と同じく、元の候補のすぐ後ろに入れる (上から9個の候補について)
        let mut i = 0;
        let mut seen = 0;
        while i < v.len() && seen < 9 {
            seen += 1;
            let used = v[i].used;
            let forms: Vec<String> = data
                .variant_forms(&v[i].text)
                .into_iter()
                .filter(|s| !v.iter().any(|c| &c.text == s && c.used == used))
                .collect();
            for s in forms {
                i += 1;
                v.insert(i, Cand::with(s, VARIANT_NOTE).used(used));
            }
            i += 1;
        }
    }
    if cfg.show_genre {
        if let Some(ws) = data.genre.get(reading) {
            // 本家と同じく、読み全体がジャンル辞書の語と一致したら、その語を注釈つきで1番目から並べる
            // (ほうそうし→方相氏、あみ→Amy。普通の変換で1番目に出た語でも注釈を付けて上に置く)。
            // 11文字を超える読みや英字で終わる読み (うぇいw→www) でも、先頭の文節の候補より前に出す (本家2.877)。
            // 前に選んで1番目に来ている語があれば、その後ろに置く。ライブ変換には混ぜない
            let mut words: Vec<Cand> = Vec::new();
            for w in ws {
                let note = if w.hint.is_empty() { w.genre.to_string() } else { format!("{}・{}", w.genre, w.hint) };
                push(&mut words, Cand::with(w.surface.clone(), note).used(n));
            }
            v.retain(|c| !words.iter().any(|w| c.text == w.text && c.used == n));
            // 普通の変換にも出ていた語の旧字体の形 (ことまち橫丁) は、辞書の語のすぐ後ろに残さず一覧の後ろへ回す
            let old: Vec<String> = words.iter().flat_map(|w| data.variant_forms(&w.text)).collect();
            let (mut back, rest): (Vec<Cand>, Vec<Cand>) = v.into_iter().partition(|c| c.used == n && c.note == VARIANT_NOTE && old.contains(&c.text));
            v = rest;
            v.append(&mut back);
            // 「きょう」などの日付の読みでは、普通の変換と日付を先にする (妖怪辞書の「蟜」を1番目に出さない)
            let after = v.first().is_some_and(|c| c.used == n && learned.contains(&c.text)) || !crate::dates::relative_candidates(reading).is_empty();
            let at = usize::from(after).min(v.len());
            v.splice(at..at, words);
        }
    }
    if cfg.show_dates {
        // 時刻は5番目に1つ。ほかの書き方は変換の後ろに置く
        let mut times = crate::extras::time_candidates(reading).into_iter().map(|s| Cand::with(s, "時刻").used(n));
        if let Some(c) = times.next() {
            raise(&mut v, 4, c);
        }
        for c in times {
            push(&mut v, c);
        }
        for s in crate::extras::era_first_year(reading).into_iter().chain(crate::extras::era_year(reading)) {
            push(&mut v, Cand::with(s, DATE_NOTE).used(n));
        }
    }
    if cfg.show_numbers {
        let (mut front, mut rest) = calc::number_forms_split(reading);
        if front.is_empty() {
            (front, rest) = calc::english_number_forms(reading);
        }
        // 漢数字・大字などが、打ったままの数字と普通の変換の前に並ぶ (本家と同じ)
        for (i, (s, note)) in front.into_iter().enumerate() {
            raise(&mut v, i, Cand::with(s, note).used(n));
        }
        for (s, note) in rest {
            push(&mut v, Cand::with(s, note).used(n));
        }
    }
    // 郵便番号の住所は1番目から並べ、すぐ後ろに半角と全角の数字を続ける (本家2.877)
    if cfg.show_postal && is_postal_reading(reading) {
        let half = text::half_width(reading);
        let digits: String = half.chars().filter(|c| *c != '-').collect();
        let mut at = 0;
        for a in data.postal(&digits) {
            raise(&mut v, at, Cand::with(a, "郵便番号").used(n));
            at += 1;
        }
        if at > 0 {
            for s in [half.clone(), text::full_width(&half)] {
                if let Some(i) = v.iter().position(|c| c.used == n && c.text == s) {
                    let c = v.remove(i);
                    v.insert(at, c);
                    at += 1;
                }
            }
        }
    }
    // ギリシャ文字・顔文字は普通の変換の後ろに置き、その後ろに文字種の形が続く (本家2.877)
    let mut front: Vec<Cand> = Vec::new();
    if cfg.show_letters {
        if let Some(ls) = data.letters.get(reading) {
            // 英字は1番目の候補の後ろに置く
            let (greek, latin): (Vec<_>, Vec<_>) = ls.iter().partition(|s| s.chars().all(|c| ('Α'..='ω').contains(&c)));
            for s in greek {
                push(&mut front, Cand::with(s.clone(), letter_note(s)).used(n));
            }
            for (i, s) in latin.into_iter().enumerate() {
                raise(&mut v, 1 + i, Cand::with(s.clone(), letter_note(s)).used(n));
            }
        }
    }
    if cfg.show_kaomoji {
        if let Some(ks) = data.kaomoji.get(reading) {
            for s in ks {
                push(&mut front, Cand::with(s.clone(), "顔文字").used(n));
            }
        }
    }
    if !front.is_empty() {
        for c in select::forms(units) {
            push(&mut front, c);
        }
        // 先に普通の変換として出ている物は、そこに残す
        let at = mark.and_then(|m| v.iter().position(|c| c.used == n && c.text == m)).map_or(0, |i| i + 1);
        front.retain(|c| !v[..at].iter().any(|x| x.used == n && x.text == c.text));
        v.retain(|c| c.used != n || !front.iter().any(|x| x.text == c.text));
        let at = at.min(v.len());
        v.splice(at..at, front);
    }
    // 踊り字は数字と同じく、その組だけが一覧の前に並ぶ
    let hira = text::to_hiragana(reading);
    if let Some((_, marks)) = ITERATION.iter().find(|(r, _)| *r == hira) {
        for (i, s) in marks.iter().enumerate() {
            raise(&mut v, i, Cand::with(*s, "踊り字").used(n));
        }
    }
    // ユーザ辞書の日付と乱数のひな形: 読み全体が一致した時に、いまの日付などにして1番目から並べる
    let words_of = svc.user.iter().filter(|w| w.reading == reading && template::has(&w.surface));
    for (i, w) in words_of.enumerate() {
        let note = if w.surface.contains("<date ") { DATE_NOTE } else { "乱数" };
        raise(&mut v, i, Cand::with(template::expand(&w.surface), note).used(n));
    }
    // 打ち間違いの直し (Mac版の「もしかして」): ユーザ辞書と学習した語から、読みが1字違いの物
    if cfg.typo {
        let mut targets = vec![(reading.to_string(), n)];
        if !whole {
            targets.push((clauses[0].reading.clone(), first.1));
        }
        for (rd, used) in targets {
            // (直した読み, 表記)
            let mut typo: Vec<(String, String)> = Vec::new();
            for w in svc.user {
                if w.reading != rd && !w.reading.starts_with(rd.as_str()) && crate::extras::within_one(&w.reading, &rd) && !template::has(&w.surface) {
                    typo.push((w.reading.clone(), w.surface.clone()));
                }
            }
            typo.extend(svc.hist.near(&rd));
            for (r, s) in typo {
                if !v.iter().any(|c| c.text == s) {
                    v.push(Cand::maybe(s, r).used(used));
                }
            }
        }
    }
    let (kata, hira) = (text::to_katakana(reading), text::to_hiragana(reading));
    if kata == hira {
        // かなの無い読み (「」や・・・) に、かなの種類の注釈は付けない
        push(&mut v, Cand::plain(kata).used(n));
    } else {
        push(&mut v, Cand::with(kata, "カタカナ").used(n));
        push(&mut v, Cand::with(hira, "ひらがな").used(n));
    }
    // 英語・シソーラスの候補 (設定でオンの時)
    if cfg.show_english {
        for w in data.english(&top).into_iter().chain(data.english(reading)).take(4) {
            push(&mut v, Cand::with(w, ENGLISH_NOTE).used(n));
        }
    }
    if cfg.show_synonyms {
        for w in data.synonyms(&top).into_iter().take(6) {
            push(&mut v, Cand::with(w, THESAURUS_NOTE).used(n));
        }
    }
    // 変体仮名と、長い読みをそのままカタカナにしただけの物は除く
    words.retain(|c| {
        !c.text.chars().any(|c| ('\u{1b000}'..='\u{1b16f}').contains(&c))
            && (c.used < 4 || c.text != text::to_katakana(&reading.chars().take(c.used).collect::<String>()))
    });
    for c in words {
        push(&mut v, c);
    }
    if v.iter().any(|c| c.note == MAYBE_NOTE && c.fixed.is_empty()) {
        fixed_readings(svc, reading, &mut v);
    }
    if text::to_hiragana(reading) == RULED_READING {
        ruled_lines(&mut v, n, svc.hist.get(reading));
    }
    if keep {
        raise(&mut v, 0, Cand::plain(surfaces(clauses)).used(n));
    }
    // 「きのう」「あした」などの日付は、1番目の候補のすぐ後ろに並べる (本家2.874)
    if cfg.show_dates {
        let at = v.len().min(1);
        v.splice(at..at, crate::dates::relative_candidates(reading).into_iter().map(|s| Cand::with(s, DATE_NOTE).used(n)));
    }
    v
}

/// 罫線 (U+2500〜U+257Fの128字) を、ほかの候補の8番目から並べる (本家2.873と同じ)。学習した字は罫線の中の先頭に置く。
fn ruled_lines(v: &mut Vec<Cand>, n: usize, learned: &[String]) {
    for c in '\u{2500}'..='\u{257f}' {
        push(v, Cand::with(c, RULED_NOTE).used(n));
    }
    let ruled = |c: &Cand| c.used == n && c.text.chars().count() == 1 && c.text.starts_with(|x| ('\u{2500}'..='\u{257f}').contains(&x));
    let (mut lines, mut rest): (Vec<Cand>, Vec<Cand>) = std::mem::take(v).into_iter().partition(ruled);
    for c in lines.iter_mut() {
        c.note = RULED_NOTE.into();
    }
    lines.sort_by_cached_key(|c| (learned.iter().position(|s| *s == c.text).unwrap_or(usize::MAX), c.text.clone()));
    let after = rest.split_off(rest.len().min(RULED_AT));
    *v = rest;
    v.append(&mut lines);
    v.extend(after);
}

/// エンジンが直した「もしかして」の候補に、直した読みを入れる (候補ウィンドウの下の帯に出す)。
fn fixed_readings(svc: &mut Services, reading: &str, v: &mut [Cand]) {
    let mut alts: Vec<String> = Vec::new();
    if let Some(t) = svc.typed.as_ref().filter(|t| t.all.ends_with(reading)) {
        let off = t.all.chars().count() - reading.chars().count();
        alts = typo_alts::alt_readings(svc.table, &t.keys, svc.cfg.layout, &t.all, off).unwrap_or_default();
    }
    for c in v.iter_mut().filter(|c| c.note == MAYBE_NOTE && c.fixed.is_empty()) {
        if !c.text.is_empty() && c.text.chars().all(text::is_kana) {
            c.fixed = text::to_hiragana(&c.text);
            continue;
        }
        let Some(e) = svc.engine.as_deref_mut() else { continue };
        if let Some(r) = alts.iter().find(|r| e.has_word(r, &c.text)) {
            c.fixed = r.clone();
        }
    }
}
