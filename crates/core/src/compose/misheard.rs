//! 声で入れた文の、聞き違いの候補 (Windows版だけの機能)。
//!
//! 聞き取るプログラムは、語ごとに「別の聞き方」を近い順に添えてくる。それを、いま選んでいる範囲の形に組み直す。
//! 候補は2段で選ぶ。1段目はどの語として聞き取ったか、2段目は選んだ語をどう書くか (その読みの、いつもの変換の候補)。
//! 普通の変換は同じ読みの別の表記しか出せないので、音を聞き違えた語は1段目からしか直せない。
//!
//! 打ちかけの文に声を足した時と、声の文に打ち足す時は、見えている表記のまま直す。その間も語ごとに読みを控えておき、
//! 変換する時に読みへ戻すので、足した声も、前に打ってあった字も、同じ2段で選び直せる。

use super::*;

/// 1段目に出す、別の聞き方の数。聞き取ったままの行と合わせて9行 (数字キーで選べる数)。
/// 書き起こしのある211文では、1段目を使わずに直せる文が113、5件から選べば145、8件なら148だった
pub(super) const MOST: usize = 8;

/// 声で入れた文。読みを打ち足したり消したりしても、変わっていない頭の部分では使える。
#[derive(Clone, Debug)]
pub(super) struct Spoken {
    words: Vec<Heard>,
    /// 語の終わり (読みの字数)
    ends: Vec<usize>,
    reading: Vec<char>,
}

impl Spoken {
    pub fn new(words: &[Heard]) -> Spoken {
        let mut reading = Vec::new();
        let mut ends = Vec::with_capacity(words.len());
        for w in words {
            reading.extend(w.said().chars());
            ends.push(reading.len());
        }
        Spoken { words: words.to_vec(), ends, reading }
    }

    /// 読みの from 字目から to 字目までに当たる語 (始め, 終わりの次)。語の途中で切れる所ではNone
    fn range(&self, from: usize, to: usize) -> Option<(usize, usize)> {
        let start = |i: usize| if i == 0 { 0 } else { self.ends[i - 1] };
        let a = (0..self.words.len()).find(|&i| start(i) == from)?;
        let b = self.ends.iter().position(|&e| e == to)? + 1;
        (a < b).then_some((a, b))
    }

    /// now (未確定の文の、はじめからの読み) の from 字目から to 字目までに当たる語。声で入れた時から変わっている所ではNone
    pub fn words(&self, now: &[char], from: usize, to: usize) -> Option<&[Heard]> {
        if now.get(..to).is_none() || now.get(..to) != self.reading.get(..to) {
            return None;
        }
        self.range(from, to).map(|(a, b)| &self.words[a..b])
    }

    /// 読みの from 字目から to 字目までの、文節に分けた形。
    pub fn clauses(&self, now: &[char], from: usize, to: usize) -> Option<Vec<Clause>> {
        self.words(now, from, to).map(join)
    }

    /// 読みの from 字目から to 字目までを除いた文。
    pub fn without(&self, from: usize, to: usize) -> Option<Spoken> {
        let (a, b) = self.range(from, to)?;
        Some(Spoken::new(&[&self.words[..a], &self.words[b..]].concat()))
    }

    /// 語 a〜b の別の聞き方 (表記, 読み)。近い順。同じ読みの別の表記は2段目で選べるので、一番近い物だけにする。
    fn found(words: &[Heard]) -> Vec<(String, String)> {
        let text = |v: &[Heard]| v.iter().map(|w| w.text.as_str()).collect::<String>();
        let said = |v: &[Heard]| v.iter().map(|w| w.said()).collect::<String>();
        let mut all: Vec<(i32, String, String)> = Vec::new();
        for i in 0..words.len() {
            for o in &words[i].others {
                // 置き換わる語。句読点の読み上げやフィラーで語が変わっていて、つながらなければ使えない
                let Some(j) = (i + 1..=words.len()).find(|&j| text(&words[i..j]) == o.was) else { continue };
                all.push((o.cost, text(&words[..i]) + &o.text + &text(&words[j..]), said(&words[..i]) + &o.reading + &said(&words[j..])));
            }
        }
        all.sort_by_key(|f| f.0);
        let own = said(words);
        let mut out: Vec<(String, String)> = Vec::new();
        for (_, t, r) in all {
            if r != own && !out.iter().any(|o| o.1 == r) {
                out.push((t, r));
            }
        }
        out
    }

    /// 読みの from 字目から to 字目までの、別の聞き方 (表記, 読み)。近い順。
    /// now は未確定の文の、はじめからの読み。声で入れた時から変わっている所では空。
    pub fn others(&self, now: &[char], from: usize, to: usize) -> Vec<(String, String)> {
        self.words(now, from, to).map(Self::found).unwrap_or_default()
    }

    /// 読みの from 字目から to 字目までを、表記 text・読み said と聞いた事にした文。
    pub fn choose(&self, from: usize, to: usize, text: &str, said: &str) -> Option<Spoken> {
        let (a, b) = self.range(from, to)?;
        let one = Heard { text: text.into(), reading: said.into(), lid: self.words[a].lid, rid: self.words[b - 1].rid, others: Vec::new() };
        let mut words = self.words.clone();
        words.splice(a..b, [one]);
        Some(Spoken::new(&words))
    }
}

/// 語を文節にまとめる。
fn join(words: &[Heard]) -> Vec<Clause> {
    let mut reading = String::new();
    let mut ends = Vec::with_capacity(words.len());
    for w in words {
        reading.push_str(w.said());
        ends.push((u16len(&reading), w.text.clone()));
    }
    phrases(&reading, &ends, &words.iter().map(|w| (w.lid, w.rid)).collect::<Vec<_>>())
}

/// 見えている表記で持っている文の、ひと続き。
enum Piece {
    /// 声で入れた語 (品詞が分かっている)
    Voice(Heard),
    /// 声の前に打って変換してあった語
    Shown(Vec<Heard>),
    /// 打ったままの字と、途中を直した語の残り
    Typed(Vec<Uc>),
}

impl Composer {
    /// 語を控えて、その表記の字にする。
    pub(super) fn keep(&mut self, w: Heard) -> Vec<Uc> {
        let text = w.text.clone();
        self.kept.push(w);
        let word = self.kept.len() as u32;
        text.chars().map(|ch| Uc { word, ..Uc::new(ch) }).collect()
    }

    /// units の i 字目から始まる、控えた時のまま残っている語。
    fn kept_at(&self, units: &[Uc], i: usize) -> Option<&Heard> {
        let word = units[i].word;
        let w = self.kept.get((word as usize).checked_sub(1)?)?;
        let n = w.text.chars().count();
        let own = units.get(i..i + n)?;
        (own.iter().all(|u| u.word == word) && own.iter().map(|u| u.ch).eq(w.text.chars())).then_some(w)
    }

    /// units の読み。表記で持っている語は、控えた読みにする。
    fn said_of(&self, units: &[Uc]) -> String {
        let mut out = String::new();
        let mut i = 0;
        while i < units.len() {
            match self.kept_at(units, i) {
                Some(w) => {
                    out.push_str(w.said());
                    i += w.text.chars().count();
                }
                None => {
                    out.push(units[i].ch);
                    i += 1;
                }
            }
        }
        out
    }

    /// 選び終えた文節の後ろの読み (打ちかけの字も入れる)。
    pub(super) fn said_reading(&self) -> String {
        let units = self.units();
        let (head, tail) = units.split_at(self.head.units.len());
        match self.head.shown_pending() {
            p if p.is_empty() => self.said_of(&units),
            p => self.said_of(head) + &p + &self.said_of(tail),
        }
    }

    /// 選び終えた文節の後ろに、読みの分からない漢字があるか。
    pub(super) fn has_unread(&self) -> bool {
        self.said_reading().chars().any(|c| matches!(c, '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '々'))
    }

    /// units (選び終えた文節の後ろの読み) の from 字目から to 字目までが声の文のままなら、その文節。
    pub(super) fn heard_clauses(&self, units: &[Uc], from: usize, to: usize) -> Option<Vec<Clause>> {
        let base = self.fixed_len();
        self.spoken.as_ref()?.clauses(&self.whole(units), base + from, base + to)
    }

    /// 表記で持っている文を、変換できるように読みへ戻す。見えていた語は表記を保ち、打ったままの字は変換する。
    /// 変換した形は preview に入る。表記で持っている語が無ければ、何もしない。
    pub(super) fn unglue(&mut self, svc: &mut Services) {
        let units = self.units();
        let mut pieces: Vec<(Piece, usize, usize)> = Vec::new();
        let mut i = 0;
        while i < units.len() {
            let kept = self.kept_at(&units, i).cloned();
            let to = i + kept.as_ref().map_or(1, |w| w.text.chars().count());
            match (kept, pieces.last_mut()) {
                (Some(w), Some((Piece::Shown(v), _, end))) if w.lid == 0 => {
                    v.push(w);
                    *end = to;
                }
                (Some(w), _) if w.lid == 0 => pieces.push((Piece::Shown(vec![w]), i, to)),
                (Some(w), _) => pieces.push((Piece::Voice(w), i, to)),
                (None, Some((Piece::Typed(v), _, end))) => {
                    v.push(units[i].clone());
                    *end = to;
                }
                (None, _) => pieces.push((Piece::Typed(vec![units[i].clone()]), i, to)),
            }
            i = to;
        }
        if pieces.iter().all(|p| matches!(p.0, Piece::Typed(_))) {
            return;
        }
        let at = self.head.units.len();
        let mut left = self.ctx_left(svc.left);
        // 語と、声で入れた語か
        let mut words: Vec<(Heard, bool)> = Vec::new();
        let mut put: Vec<Uc> = Vec::new();
        let mut caret = 0;
        for (piece, from, to) in pieces {
            let after: String = units[to..].iter().map(|u| u.ch).collect::<String>() + svc.right;
            let before = put.len();
            let typed = matches!(piece, Piece::Typed(_));
            let new: Vec<(Heard, bool)> = match piece {
                Piece::Voice(w) => vec![(w, true)],
                Piece::Shown(v) => {
                    let reading: String = v.iter().map(|w| w.said()).collect();
                    let text: String = v.iter().map(|w| w.text.as_str()).collect();
                    let segs: Vec<_> = v.iter().map(|w| (w.said().to_string(), w.text.clone())).collect();
                    let w = with_ctx(svc, &left, &after, |s| {
                        s.typed = None;
                        live_words(s, s.left, &reading, &text, &segs)
                    });
                    as_heard(&reading, w)
                }
                Piece::Typed(mut v) => {
                    v.iter_mut().for_each(|u| u.word = 0);
                    let reading: String = v.iter().map(|u| u.ch).collect();
                    let w = with_ctx(svc, &left, &after, |s| {
                        s.typed = select::typed_of(&v);
                        match s.typed.as_ref().and_then(|t| english_katakana(s.data, &t.keys, &reading)) {
                            Some(k) => (vec![(u16len(&reading), k)], Vec::new()),
                            None => convert_words(s, s.left, &reading),
                        }
                    });
                    put.extend(v);
                    as_heard(&reading, w)
                }
            };
            for (w, _) in &new {
                left.push_str(&w.text);
                if !typed {
                    put.extend(w.said().chars().map(Uc::new));
                }
            }
            if at > from {
                // 語の途中にあったカーソルは、語の後ろに置く
                caret = if typed { before + at.min(to) - from } else { put.len() };
            }
            words.extend(new);
        }
        svc.typed = None;
        let mut clauses = join(&words.iter().map(|w| w.0.clone()).collect::<Vec<_>>());
        // 声の混ざらない文節は、いつもの変換と同じに、前に選んだ表記・順位を上げた表記にする
        if svc.cfg.learn {
            svc.hist.refresh();
        }
        let mut i = 0;
        for c in clauses.iter_mut() {
            let n = c.reading.len();
            let mut len = 0;
            let from = i;
            while len < n {
                len += words[i].0.said().len();
                i += 1;
            }
            if words[from..i].iter().any(|w| w.1) {
                continue;
            }
            let was = c.surface.clone();
            favorite(svc, c);
            if c.surface != was {
                let one = Heard { text: c.surface.clone(), reading: c.reading.clone(), lid: words[from].0.lid, rid: words[i - 1].0.rid, others: Vec::new() };
                words.splice(from..i, [(one, false)]);
                i = from + 1;
            }
        }
        self.put_units(put, Some(caret));
        self.spoken = Some(Spoken::new(&words.into_iter().map(|w| w.0).collect::<Vec<_>>()));
        self.preview = Some(clauses);
    }
}

/// 変換した語を、聞き取った語と同じ形にする。
fn as_heard(reading: &str, (words, pos): Words) -> Vec<(Heard, bool)> {
    let r: Vec<u16> = reading.encode_utf16().collect();
    let mut from = 0;
    let one = |(i, (end, text)): (usize, (usize, String))| {
        let end = end.clamp(from, r.len());
        let (lid, rid) = pos.get(i).copied().unwrap_or((0, 0));
        let w = Heard { text, reading: String::from_utf16_lossy(&r[from..end]), lid, rid, others: Vec::new() };
        from = end;
        (w, false)
    };
    words.into_iter().enumerate().map(one).collect()
}
