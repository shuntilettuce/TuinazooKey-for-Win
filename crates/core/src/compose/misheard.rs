//! 声で入れた文の、聞き違いの候補 (Windows版だけの機能)。
//!
//! 聞き取るプログラムは、語ごとに「別の聞き方」を近い順に添えてくる。それを、いま選んでいる範囲の形に組み直す。
//! 候補は2段で選ぶ。1段目はどの語として聞き取ったか、2段目は選んだ語をどう書くか (その読みの、いつもの変換の候補)。
//! 普通の変換は同じ読みの別の表記しか出せないので、音を聞き違えた語は1段目からしか直せない。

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

    /// 語 a〜b の別の聞き方 (表記, 読み)。近い順。同じ読みの別の表記は2段目で選べるので、一番近い物だけにする。
    fn found(&self, a: usize, b: usize) -> Vec<(String, String)> {
        let words = &self.words[a..b];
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
        if now.get(..to).is_none() || now.get(..to) != self.reading.get(..to) {
            return Vec::new();
        }
        self.range(from, to).map(|(a, b)| self.found(a, b)).unwrap_or_default()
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
