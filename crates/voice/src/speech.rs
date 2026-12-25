//! 録音を文の切れ目で分け、話している途中から語に直していく。

use crate::ears::{Word, RATE};

/// 声の大きさを見る幅 (20ミリ秒)
const FRAME: usize = RATE / 50;
/// これだけ黙ったら、そこまでを1区切りとして決める (ミリ秒)。途中の短い間では切らない
const PAUSE_MS: usize = 700;
/// 間が無くても、この長さで一番静かな所で切る (秒)
const LONGEST: usize = 14;
/// 声の前後に残す長さ (ミリ秒)。短いと、小さい声の始まりが切れて聞き違える (200で正答率が10%落ちた)
const MARGIN_MS: usize = 500;

#[derive(Default)]
pub struct Speech {
    pcm: Vec<f32>,
    /// 20ミリ秒ごとの大きさ (dB)
    level: Vec<f32>,
    /// いまの区切りの始まり (フレーム)
    from: usize,
    /// 決めた区切りの語
    done: Vec<Word>,
    /// いまの区切りを、どこまで聞き直したか (フレーム)
    heard: usize,
    now: Vec<Word>,
    /// 途中の聞き直しで文が短くなった。1度だけ前の文のまま見せる
    held: bool,
    seed: u32,
}

/// 足す雑音の大きさ (およそ-85dB)
const HISS: f32 = 1e-4;

fn hiss(seed: &mut u32) -> f32 {
    *seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
    HISS * (*seed as i32 as f32 / i32::MAX as f32)
}

fn ms(n: usize) -> usize {
    n / 20
}

impl Speech {
    pub fn push(&mut self, pcm: &[f32]) {
        // 雑音を消すマイクは、黙っている間に全くの0を流す。学習した録音には無い静けさで聞き違えるので、ごく小さい雑音を足す
        for &v in pcm {
            let h = hiss(&mut self.seed);
            self.pcm.push(v + h);
        }
        while (self.level.len() + 1) * FRAME <= self.pcm.len() {
            let f = &self.pcm[self.level.len() * FRAME..][..FRAME];
            let e = f.iter().map(|v| v * v).sum::<f32>() / FRAME as f32;
            self.level.push(10.0 * (e + 1e-10).log10());
        }
    }

    /// 声とみなす大きさ。静かな時の大きさ (下から1割) より12dB上。話しっぱなしなら-45dBを静かな時とみなす
    fn threshold(&self) -> f32 {
        let mut v = self.level.clone();
        v.sort_by(f32::total_cmp);
        v.get(v.len() / 10).copied().unwrap_or(-45.0).clamp(-75.0, -45.0) + 12.0
    }

    /// from 以降の、初めの1区切りで声のある最初と最後のフレーム。物音のような短い物 (60ミリ秒未満) は数えない。
    /// モデルを読み終わるまでの録音は一度に届くので、途中に長い間があればそこまでを見る
    fn voiced(&self, from: usize, to: usize) -> Option<(usize, usize)> {
        let th = self.threshold();
        let (mut first, mut last, mut run) = (None, 0, 0);
        for i in from..to.min(self.level.len()) {
            run = if self.level[i] > th { run + 1 } else { 0 };
            if run >= 3 {
                first.get_or_insert(i - 2);
                last = i;
            } else if first.is_some() && i - last > ms(PAUSE_MS) {
                break;
            }
        }
        first.map(|f| (f, last))
    }

    fn hear(&self, from: usize, to: usize, ear: &mut dyn FnMut(&[f32]) -> Vec<Word>) -> Vec<Word> {
        let Some((a, z)) = self.voiced(from, to) else { return Vec::new() };
        // 押してすぐ話し始めた時など、声の前後の録音が足りなければ静かな音で補う。頭から声だと最初の語を聞き落とす
        let m = ms(MARGIN_MS) * FRAME;
        let (a, z) = (a * FRAME, (z + 1) * FRAME);
        let (head, tail) = (a.saturating_sub(m).max(from * FRAME), (z + m).min(self.pcm.len()));
        let mut seed = 1;
        let mut quiet = |n: usize| (0..n).map(|_| hiss(&mut seed)).collect::<Vec<f32>>();
        let mut pcm = quiet(m - (a - head).min(m));
        pcm.extend_from_slice(&self.pcm[head..tail]);
        pcm.extend(quiet(m - (tail - z).min(m)));
        ear(&pcm)
    }

    fn close(&mut self, at: usize, ear: &mut dyn FnMut(&[f32]) -> Vec<Word>) {
        let w = self.hear(self.from, at, ear);
        self.done.extend(spoken_marks(w));
        self.now.clear();
        self.held = false;
        self.from = at;
        self.heard = at;
    }

    /// 溜まった声を聞き取る。文が変わったら真。
    pub fn step(&mut self, ear: &mut dyn FnMut(&[f32]) -> Vec<Word>) -> bool {
        let n = self.level.len();
        let Some((first, last)) = self.voiced(self.from, n) else {
            // 声が無い間は、頭の無音を溜めない
            self.from = n.saturating_sub(ms(MARGIN_MS) + 3).max(self.from);
            return false;
        };
        if n - last > ms(PAUSE_MS) {
            self.close(last + 1 + ms(MARGIN_MS), ear);
            return true;
        }
        if n - first > LONGEST * 50 {
            // 後ろの半分の、一番静かな所 (100ミリ秒の平均) で切る
            let half = first + LONGEST * 25;
            let at = (half..n - 25).min_by(|&a, &b| self.quiet(a).total_cmp(&self.quiet(b))).unwrap_or(n);
            self.close(at, ear);
            return true;
        }
        // 新しい声が0.3秒溜まるごとに聞き直す
        if last < self.heard + ms(300) {
            return false;
        }
        self.heard = n;
        let w = self.hear(self.from, n, ear);
        let len = |v: &[Word]| v.iter().map(|w| w.text.chars().count()).sum::<usize>();
        self.held = !self.held && len(&w) + 2 < len(&self.now);
        if self.held || w == self.now {
            return false;
        }
        self.now = w;
        true
    }

    fn quiet(&self, i: usize) -> f32 {
        self.level[i.saturating_sub(2)..(i + 3).min(self.level.len())].iter().sum()
    }

    /// 録音を終えた。残りを聞き取って、全部の語を返す。
    pub fn finish(&mut self, ear: &mut dyn FnMut(&[f32]) -> Vec<Word>) -> Vec<Word> {
        let n = self.level.len();
        while let Some((_, last)) = self.voiced(self.from, n).filter(|v| n - v.1 > ms(PAUSE_MS)) {
            self.close(last + 1 + ms(MARGIN_MS), ear);
        }
        self.close(n, ear);
        std::mem::take(&mut self.done)
    }

    pub fn words(&self) -> Vec<Word> {
        self.done.iter().chain(&self.now).cloned().collect()
    }
}

/// 句読点と改行の読み上げを記号にする。文の中でも使う語は、前後に間を置いて言った時だけ。
/// 「はてな」は、「ですか、はてな」のように「か」の後で終わる時も「？」にする。
fn spoken_marks(mut words: Vec<Word>) -> Vec<Word> {
    let mark = |s: &str| Word { text: s.into(), reading: s.into(), ..Word::default() };
    const ALONE: [(&str, &str); 4] = [("まる", "。"), ("てん", "、"), ("はてな", "？"), ("かいぎょう", "\n")];
    let all: String = words.iter().map(|w| w.reading.as_str()).collect();
    if let Some((_, m)) = ALONE.iter().find(|(k, _)| *k == all) {
        return vec![mark(m)];
    }
    if let [.., ask, last] = words.as_mut_slice() {
        if last.reading == "はてな" && ask.reading.ends_with('か') {
            *last = mark("？");
        }
    }
    const MARKS: [(&str, &str); 7] = [("くてん", "。"), ("とうてん", "、"), ("びっくりまーく", "！"), ("かんたんふ", "！"), ("はてなまーく", "？"), ("くえすちょんまーく", "？"), ("ぎもんふ", "？")];
    let mut i = 0;
    while i < words.len() {
        let mut r = String::new();
        for j in i..words.len().min(i + 4) {
            r.push_str(&words[j].reading);
            if let Some((_, m)) = MARKS.iter().find(|(k, _)| *k == r) {
                words.splice(i..=j, [mark(m)]);
                break;
            }
        }
        i += 1;
    }
    words
}

/// 本家と同じ7つのフィラーを落とす。
pub fn drop_fillers(words: Vec<Word>) -> Vec<Word> {
    const FILLERS: [&str; 7] = ["えーと", "えっと", "あのー", "あのう", "うーん", "えー", "あー"];
    let mut out = Vec::with_capacity(words.len());
    let mut i = 0;
    'next: while i < words.len() {
        let mut t = String::new();
        let mut hit = 0;
        for j in i..words.len().min(i + 3) {
            t.push_str(&words[j].text);
            // 「ええと」「えーっと」「あのお」も同じ言葉
            let same = t.replace("えーっと", "えーと").replace("ええと", "えーと").replace("あのお", "あのう");
            if FILLERS.contains(&same.as_str()) {
                hit = j + 1;
            }
        }
        if hit > i {
            i = hit;
            continue 'next;
        }
        out.push(words[i].clone());
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &str) -> Vec<Word> {
        s.split('|').map(|t| Word { text: t.into(), reading: t.into(), lid: 1, rid: 1, others: Vec::new() }).collect()
    }
    fn text(v: &[Word]) -> String {
        v.iter().map(|w| w.text.as_str()).collect()
    }
    /// 声の代わりの音。aが無音、bが声
    fn sound(plan: &[(char, usize)]) -> Vec<f32> {
        plan.iter().flat_map(|&(k, ms)| (0..ms * RATE / 1000).map(move |i| if k == 'b' { 0.2 * (i as f32 * 0.3).sin() } else { 0.0005 * (i as f32 * 0.7).sin() })).collect()
    }

    #[test]
    fn fillers() {
        assert_eq!(text(&drop_fillers(w("えーと|今日|は|あの|ー|雨"))), "今日は雨");
        assert_eq!(text(&drop_fillers(w("え|えと|あの|人|は|ええ|そう"))), "あの人はええそう");
        assert_eq!(text(&drop_fillers(w("うーん|どう|か|な"))), "どうかな");
    }

    #[test]
    fn marks() {
        assert_eq!(text(&spoken_marks(w("すごい|びっくり|まーく"))), "すごい！");
        assert_eq!(text(&spoken_marks(w("まる"))), "。");
        assert_eq!(text(&spoken_marks(w("まる|い"))), "まるい");
        assert_eq!(text(&spoken_marks(w("はて|な"))), "？");
        assert_eq!(text(&spoken_marks(w("いい|です|か|はてな"))), "いいですか？");
        assert_eq!(text(&spoken_marks(w("はてな|ぶろぐ"))), "はてなぶろぐ");
        assert_eq!(text(&spoken_marks(w("かいぎょう"))), "\n");
        assert_eq!(text(&spoken_marks(w("かいぎょう|する"))), "かいぎょうする");
    }

    /// 間を置いても、前の区切りの語が残る。無音だけなら何も聞き取らない
    #[test]
    fn pauses_keep_what_was_said() {
        let mut s = Speech::default();
        let mut lens = Vec::new();
        let mut ear = |p: &[f32]| {
            lens.push(p.len() * 1000 / RATE);
            w("声")
        };
        for c in sound(&[('a', 500), ('b', 1000), ('a', 1500), ('b', 1000), ('a', 100)]).chunks(RATE / 10) {
            s.push(c);
            s.step(&mut ear);
        }
        assert_eq!(text(&s.words()), "声声");
        assert_eq!(text(&s.finish(&mut ear)), "声声");
        assert!(lens.iter().all(|&n| n <= 1000 + 2 * MARGIN_MS), "{lens:?}");

        let mut s = Speech::default();
        s.push(&sound(&[('a', 3000)]));
        assert!(!s.step(&mut |_| panic!("無音を聞き取った")));
        assert!(s.finish(&mut |_| panic!("無音を聞き取った")).is_empty());
    }

    /// 録音が一度に届いても、間で区切って聞き取る
    #[test]
    fn late_sound_is_split_at_pauses() {
        let plan = [('a', 500), ('b', 1000), ('a', 1500), ('b', 400), ('a', 1500), ('b', 1000), ('a', 100)];
        for steps in [0, 9] {
            let mut s = Speech::default();
            let mut ear = |p: &[f32]| {
                assert!(p.len() * 1000 / RATE <= 1000 + 2 * MARGIN_MS);
                w("声")
            };
            s.push(&sound(&plan));
            for _ in 0..steps {
                s.step(&mut ear);
            }
            assert_eq!(text(&s.finish(&mut ear)), "声声声");
        }
    }

    /// 間を置かずに話し続けても、1度に聞き取る長さが伸び続けない
    #[test]
    fn long_speech_is_cut() {
        let mut s = Speech::default();
        let mut longest = 0;
        for c in sound(&[('a', 300), ('b', 20000), ('a', 60), ('b', 20000)]).chunks(RATE / 10) {
            s.push(c);
            s.step(&mut |p| {
                longest = longest.max(p.len() / RATE);
                w("声")
            });
        }
        assert!(longest <= LONGEST + 1, "{longest}");
    }
}
