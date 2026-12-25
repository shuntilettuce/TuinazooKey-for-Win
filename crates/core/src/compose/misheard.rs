//! 声で入れた文の、聞き違いの候補 (Windows版だけの機能)。
//!
//! 聞き取るプログラムは、語ごとに「別の聞き方」を近い順に添えてくる。それを、いま選んでいる範囲の候補に組み直して、
//! 一覧の2番目から並べる。普通の変換は同じ読みの別の表記しか出せないので、音を聞き違えた語はここからしか直せない。

use super::*;

/// 1度に出す数。書き起こしのある211文では、直さずに合う文が113、5件から選べば142、8件でも143だった
pub(super) const MOST: usize = 5;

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

    /// 読みの from 字目から to 字目までの、別の聞き方 (表記, 読み)。近い順。
    /// now は未確定の文の、はじめからの読み。声で入れた時から変わっている所や、語の途中で切れる所では空。
    pub fn others(&self, now: &[char], from: usize, to: usize) -> Vec<(String, String)> {
        if to <= from || now.get(..to).is_none() || now.get(..to) != self.reading.get(..to) {
            return Vec::new();
        }
        let start = |i: usize| if i == 0 { 0 } else { self.ends[i - 1] };
        let (Some(a), Some(b)) = ((0..self.words.len()).find(|&i| start(i) == from), self.ends.iter().position(|&e| e == to)) else {
            return Vec::new();
        };
        let words = &self.words[a..=b];
        let text = |v: &[Heard]| v.iter().map(|w| w.text.as_str()).collect::<String>();
        let said = |v: &[Heard]| v.iter().map(|w| w.said()).collect::<String>();
        let mut found: Vec<(i32, String, String)> = Vec::new();
        for i in 0..words.len() {
            for o in &words[i].others {
                // 置き換わる語。句読点の読み上げやフィラーで語が変わっていて、つながらなければ使えない
                let Some(j) = (i + 1..=words.len()).find(|&j| text(&words[i..j]) == o.was) else { continue };
                found.push((o.cost, text(&words[..i]) + &o.text + &text(&words[j..]), said(&words[..i]) + &o.reading + &said(&words[j..])));
            }
        }
        found.sort_by_key(|f| f.0);
        let own = text(words);
        let mut out: Vec<(String, String)> = Vec::new();
        for (_, t, r) in found {
            if t != own && !out.iter().any(|o| o.0 == t) {
                out.push((t, r));
            }
        }
        out
    }
}
