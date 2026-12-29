//! 変換中の候補の選び方 (本家2.797と同じ動き)。
//!
//! 候補は文節ごとではなく1つの一覧に並べる。どの候補も「読みの先頭から何字ぶんか」(`Cand::used`) を持ち、
//! 選んだ候補の後ろは変換した形で見せる。→や数字キーで選ぶとその分を決め、残りの読みの一覧へ進む。
//! ←で決めた分に戻る。最後まで決めると打ちかけに戻る (文字は変わらない)。
//!
//! 1番目の候補で↑を押すと、一覧の上に文字種の形が1つずつ出る (ひらがな・カタカナ・半角カタカナ・全角英数・半角英数)。
//! F6〜F10とCtrl+J・K・L・; も、この行を選ぶ動きになる。

use super::*;

/// 一覧の上に出てくる文字種の形の数。
const FORMS: usize = 9;
/// 上に出る順の番号 (下から数える)。
const FORM_HIRA: usize = 1;
const FORM_KATA: usize = 2;
const FORM_HALF_KATA: usize = 3;
/// 全角英数の 先頭だけ大文字・大文字・小文字
const FORM_FULL_CAP: usize = 4;
const FORM_FULL_UPPER: usize = 5;
const FORM_FULL_LOWER: usize = 6;
/// 半角英数の 先頭だけ大文字・大文字・小文字
const FORM_HALF_CAP: usize = 7;
const FORM_HALF_UPPER: usize = 8;
const FORM_HALF_LOWER: usize = 9;

/// 文字種のキー。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Form {
    /// F6、Ctrl+J
    Hira,
    /// F7
    Kata,
    /// Ctrl+K (カタカナと半角カタカナを行き来する)
    KataTurn,
    /// F8
    HalfKata,
    /// Ctrl+L (小文字 → 大文字 → 先頭だけ大文字)
    Full,
    /// F9 (全角英数で確定する)
    FullCommit,
    /// F10、Ctrl+;、Ctrl+' (小文字 → 大文字 → 先頭だけ大文字)
    Half,
}

/// キーの意味。Ctrl+字とATOK式の読み替えを済ませた形。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Op {
    Char(char, bool),
    Space(bool),
    Enter,
    Escape,
    Backspace,
    Delete,
    /// 文節の削除 (Shift+Backspace・Shift+Delete) と、その取り消し (Ctrl+Z)
    CutClause,
    Uncut,
    Next,
    Prev,
    PageDown,
    PageUp,
    Left,
    Right,
    Shrink,
    Extend,
    /// Ctrl+A・Ctrl+E・Ctrl+B・Ctrl+F
    Head,
    Tail,
    Back,
    Forward,
    Form(Form),
    Forget,
    Rank(i32),
    Tab(bool),
    /// 番号の無い一覧 (予測) の行をクリックした
    Row(usize),
    Home,
    End,
    /// 打ちかけの文の途中に空白を入れる (確定しない)
    Insert(char),
    Other,
}

pub(super) fn op(key: Key, m: Mods, cfg: &Config) -> Op {
    if m.ctrl {
        return match key {
            Key::Up if m.shift => Op::Rank(1),
            Key::Down if m.shift => Op::Rank(-1),
            Key::Backspace | Key::Delete => Op::Forget,
            Key::Space if m.shift => Op::Insert('\u{3000}'),
            Key::Char(' ') if m.shift => Op::Insert(' '),
            Key::Char(c) if !m.shift || !c.is_ascii_alphabetic() => match c.to_ascii_lowercase() {
                'h' => Op::Backspace,
                'd' => Op::Delete,
                'm' => Op::Enter,
                'n' => Op::Next,
                'p' => Op::Prev,
                'a' => Op::Head,
                'e' => Op::Tail,
                'b' => Op::Back,
                'f' => Op::Forward,
                'i' => Op::Shrink,
                'o' => Op::Extend,
                'z' if !m.shift => Op::Uncut,
                'j' => Op::Form(Form::Hira),
                'k' => Op::Form(Form::KataTurn),
                'l' => Op::Form(Form::Full),
                ';' | ':' | '\'' => Op::Form(Form::Half),
                _ => Op::Other,
            },
            _ => Op::Other,
        };
    }
    match key {
        Key::Char(c) => Op::Char(c, m.shift),
        Key::Space => Op::Space(m.shift),
        Key::Enter => Op::Enter,
        Key::Escape => Op::Escape,
        Key::Backspace | Key::Delete if m.shift => Op::CutClause,
        Key::Backspace => Op::Backspace,
        Key::Delete => Op::Delete,
        Key::Down => Op::Next,
        Key::Up => Op::Prev,
        Key::PageDown => Op::PageDown,
        Key::PageUp => Op::PageUp,
        Key::Left if m.shift != cfg.atok_keys => Op::Shrink,
        Key::Right if m.shift != cfg.atok_keys => Op::Extend,
        Key::Left => Op::Left,
        Key::Right => Op::Right,
        Key::Home => Op::Home,
        Key::End => Op::End,
        Key::Tab => Op::Tab(m.shift),
        Key::Row(i) => Op::Row(i as usize),
        Key::F(6) => Op::Form(Form::Hira),
        Key::F(7) => Op::Form(Form::Kata),
        Key::F(8) => Op::Form(Form::HalfKata),
        Key::F(9) => Op::Form(Form::FullCommit),
        Key::F(10) => Op::Form(Form::Half),
        Key::F(_) => Op::Other,
    }
}

/// 候補の一覧と、選んでいる行。
#[derive(Clone, Debug, Default)]
pub(super) struct List {
    pub items: Vec<Cand>,
    pub sel: usize,
    /// 候補ウィンドウに見えている先頭
    pub top: usize,
}

/// 選び終えた文節。←で戻れるように、選んだ時の一覧ごと持つ。
#[derive(Clone, Debug)]
pub(super) struct Fixed {
    pub text: String,
    units: Vec<Uc>,
    conv: Box<Conv>,
    learn: Option<(String, String)>,
    /// 声の1段目で別の聞き方を選んだ時の、その語の読み (ほかの時は空)
    said: String,
}

impl Fixed {
    pub fn reading(&self) -> String {
        if !self.said.is_empty() {
            return self.said.clone();
        }
        self.units.iter().map(|u| u.ch).collect()
    }
}

/// 文節の削除の控え。
#[derive(Clone, Debug)]
pub(super) struct Cut {
    fixed: Vec<Fixed>,
    units: Vec<Uc>,
    cursor: usize,
    reconv: Option<ReconvEdit>,
    spoken: Option<misheard::Spoken>,
    /// 声の入った文の候補を選んでいる時に消した。取り消したら、聞き取った表記のまま戻す
    heard: bool,
    /// 消した直後の様子 (選び終えた文節・読み・カーソル)。ここから変わっていれば、取り消せない
    after: (String, String, usize),
}

/// 文節の削除を何回まで取り消せるか
const CUTS: usize = 16;

/// 候補を選んでいる間の状態。
#[derive(Clone, Debug)]
pub(super) struct Conv {
    /// 読み (選び終えた文節の後ろ) の変換
    clauses: Vec<Clause>,
    /// clauses の切れ目を、選んだ候補の後ろを出すのに使えるか (区切りを動かした時は使えない)
    aligned: bool,
    /// 読みの字数
    n: usize,
    /// 区切りの位置 (動かした時・←で戻った時・打っている途中のカーソル)。無ければ読みの終わり
    cursor: Option<usize>,
    pub list: List,
    /// 一覧の上に出した、歴史的仮名遣いと文字種の形の数
    raised: usize,
    /// 文字種の形より先に出す歴史的仮名遣い
    old: &'static [&'static str],
    /// 選んでいる候補の表記・読みの字数・注釈 (見出しやフォルダの行に乗った時は前のまま)
    pub text: String,
    pub used: usize,
    note: String,
    /// 声の1段目で別の聞き方を選んでいる時の、その語の読み (ほかの時は空)
    said: String,
    /// 選んだ候補の後ろの読みの変換 (候補の字数ごと)
    rests: Vec<(usize, Vec<Clause>)>,
    /// フォルダを開いている時の、閉じる前の一覧
    folder: Option<List>,
    /// シソーラスで潜る前の一覧。Escで1段ずつ戻る
    dive: Vec<List>,
    /// 出ている予測から選んでいる (Tab)。打っている文はそのまま見せる
    pub predict: bool,
    /// 声で入れた文の1段目 (どの語として聞き取ったか) を選んでいる時の、2段目に出す一覧
    normal: Option<List>,
    /// 声で入れた文の2段目を選んでいる時の、1段目の姿
    back: Option<Box<Back>>,
}

/// 声で入れた文の2段目に進む前の姿。
#[derive(Clone, Debug)]
struct Back {
    conv: Conv,
    /// 選んだ所の、元の読み
    units: Vec<Uc>,
    /// 選んだ語の読みの字数
    len: usize,
    spoken: Option<misheard::Spoken>,
}

impl Conv {
    pub fn rest_text(&self) -> String {
        self.rest().map(|r| surfaces(r)).unwrap_or_default()
    }

    fn rest(&self) -> Option<&Vec<Clause>> {
        self.rests.iter().find(|(u, _)| *u == self.used).map(|(_, r)| r)
    }

    fn selected(&self) -> Option<&Cand> {
        self.list.items.get(self.list.sel)
    }

    fn selected_kind(&self) -> CandKind {
        self.selected().map(|c| c.kind).unwrap_or_default()
    }

    /// 声で入れた文の1段目を選んでいるか。
    pub fn hearing(&self) -> bool {
        self.normal.is_some()
    }

    /// 選んでいる文字種の形の番号 (下から数える)。形の行でなければ0
    fn form(&self) -> usize {
        self.raised.saturating_sub(self.list.sel + self.old.len())
    }

    /// clauses の切れ目が used に合えば、その後ろの文節の番号。
    fn clause_at(&self, used: usize) -> Option<usize> {
        if !self.aligned {
            return None;
        }
        let mut at = 0;
        for (i, c) in self.clauses.iter().enumerate() {
            if at == used {
                return Some(i);
            }
            at += c.reading.chars().count();
        }
        None
    }

    /// 一覧の先頭の側に、文字種の形を k 番目 (下から数える) まで出して選ぶ。
    fn raise_form(&mut self, k: usize, units: &[Uc]) {
        self.raise_to(self.old.len() + k, units);
    }

    /// 一覧の先頭の側に、歴史的仮名遣いと文字種の形を合わせて k 行目 (下から数える) まで出して選ぶ。
    fn raise_to(&mut self, k: usize, units: &[Uc]) {
        let k = k.clamp(1, self.old.len() + FORMS);
        let kana = self.used.min(units.len());
        let roman = self.cursor.unwrap_or(self.n).min(units.len());
        while self.raised < k {
            self.raised += 1;
            let c = match self.old.get(self.raised - 1) {
                Some(s) => Cand::with(*s, "歴史的仮名遣い").used(self.n),
                None => form_cand(self.raised - self.old.len(), &units[..kana], &units[..roman]),
            };
            self.list.items.insert(0, c);
        }
        self.list.sel = self.raised - k;
    }
}

/// 読みの字ごとに打ったキー (無ければ読みを半角にした形) をつないだ英字。
pub(super) fn roman_of(units: &[Uc]) -> String {
    let keys: String = units.iter().map(|u| u.keys.as_str()).collect();
    if keys.is_empty() || !keys.is_ascii() {
        let r: String = units.iter().map(|u| u.ch).collect();
        return text::half_width(&r);
    }
    keys
}

/// 語の頭だけを大文字にする (be-ta → Be-Ta)。
fn capitalize(s: &str) -> String {
    let mut out = String::new();
    let mut head = true;
    for c in s.chars() {
        if c.is_alphabetic() {
            if head {
                out.extend(c.to_uppercase());
            } else {
                out.extend(c.to_lowercase());
            }
            head = false;
        } else {
            out.push(c);
            head = true;
        }
    }
    out
}

/// 文字種の形の候補。k は下から数えた番号、kana・roman はかなの形・英数の形にする読み。
fn form_cand(k: usize, kana: &[Uc], roman: &[Uc]) -> Cand {
    let r: String = kana.iter().map(|u| u.ch).collect();
    let l = roman_of(roman);
    let (t, note, used) = match k {
        FORM_HIRA => (text::to_hiragana(&r), "ひらがな", kana.len()),
        FORM_KATA => (text::to_katakana(&r), "カタカナ", kana.len()),
        FORM_HALF_KATA => (text::to_half_katakana(&r), "半角カタカナ", kana.len()),
        FORM_FULL_CAP => (text::full_width(&capitalize(&l)), "英数", roman.len()),
        FORM_FULL_UPPER => (text::full_width(&l.to_uppercase()), "英数", roman.len()),
        FORM_FULL_LOWER => (text::full_width(&l.to_lowercase()), "英数", roman.len()),
        FORM_HALF_CAP => (capitalize(&l), "英数", roman.len()),
        FORM_HALF_UPPER => (l.to_uppercase(), "英数", roman.len()),
        _ => (l.to_lowercase(), "英数", roman.len()),
    };
    Cand::with(t, note).used(used)
}

/// 歴史的仮名遣いの候補 (本家2.873と同じ)。1番目の候補から↑を押すと、文字種の形より先に出る。下から数えた順に並べる。
fn old_kana(units: &[Uc]) -> &'static [&'static str] {
    let r: String = units.iter().map(|u| u.ch).collect();
    match r.as_str() {
        "うぃ" | "うい" => &["ゐ", "ヰ"],
        "うぇ" | "うえ" => &["ゑ", "ヱ"],
        "ゐ" => &["ヰ"],
        "ゑ" => &["ヱ"],
        _ => &[],
    }
}

/// 日付・顔文字などの後ろに並べる、文字種の形の全部。
pub(super) fn forms(units: &[Uc]) -> Vec<Cand> {
    (1..=FORMS).rev().map(|k| form_cand(k, units, units)).collect()
}

/// 計算・住所・日付・数字の形・打ち間違いの直しは、その時かぎりのものなので学習しない
/// 予測に出す数 (本家2.797と同じ)
const PREDICTIONS: usize = 3;
/// 予測を出し始める読みの字数 (本家と同じ)
const PREDICT_FROM: usize = 2;

const ONCE: [&str; 7] = ["計算", "式と答え", "郵便番号", "日付", "時刻", "乱数", MAYBE_NOTE];

/// 学習しない候補の注釈か。数字表記は「数字表記（漢数字）」のように種類が続く
fn once(note: &str) -> bool {
    ONCE.contains(&note) || note.starts_with("数字表記")
}

impl Composer {
    /// 変換の左の文脈 (確定済みの文と、選び終えた文節)。
    pub(super) fn ctx_left(&self, left: &str) -> String {
        let mut s = left.to_string();
        s.push_str(&self.fixed_text());
        s
    }

    pub(super) fn fixed_text(&self) -> String {
        self.fixed.iter().map(|f| f.text.as_str()).collect()
    }

    /// 選び終えた文節の、元の読みの字数。
    pub(super) fn fixed_len(&self) -> usize {
        self.fixed.iter().map(|f| f.units.len()).sum()
    }

    /// 選び終えた文節の元の読みに、units をつないだ物。
    pub(super) fn whole(&self, units: &[Uc]) -> Vec<char> {
        self.fixed.iter().flat_map(|f| &f.units).chain(units).map(|u| u.ch).collect()
    }

    pub(super) fn fixed_reading(&self) -> String {
        self.fixed.iter().map(|f| f.reading()).collect()
    }

    /// 選び終えた文節の後ろの読み (打ったキーつき)。
    pub(super) fn units(&self) -> Vec<Uc> {
        let ks: Vec<char> = self.head.keys.chars().collect();
        let mut at = 0;
        let mut out = Vec::with_capacity(self.head.units.len() + self.tail.len());
        for u in &self.head.units {
            let end = u.keys_end.clamp(at, ks.len().max(at)).min(ks.len());
            let end = end.max(at.min(ks.len()));
            out.push(Uc { ch: u.ch, keys: ks[at.min(ks.len())..end].iter().collect(), word: u.word });
            at = end;
        }
        out.extend(self.tail.iter().cloned());
        out
    }

    /// カーソルが文の終わりか、終わりの「。」の前にあるか (「。」の後ろの閉じ括弧は数えない。本家2.873と同じ)。
    pub(super) fn at_sentence_end(&self) -> bool {
        let units = self.units();
        let at = match &self.conv {
            Some(c) => c.cursor.unwrap_or(c.n),
            None => self.head.units.len(),
        };
        let rest: String = units.iter().skip(at).map(|u| u.ch).collect();
        rest.is_empty() || rest.strip_prefix(['。', '．', '.']).is_some_and(|r| r.chars().all(|c| "」』）)】〕〉》".contains(c)))
    }

    /// 未確定の文に、かなでない表記 (再変換した文の漢字など) が入っているか。
    pub(super) fn has_surface(&self) -> bool {
        self.units().iter().any(|u| u.keys.is_empty() && matches!(u.ch, '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '々'))
    }

    /// 見えている表記のまま直す状態にする。after_chosen なら、選んでいる文節の後ろにカーソルを置く。
    /// 違えば、一覧を開く前のカーソルの所に置く。
    pub(super) fn edit_shown(&mut self, after_chosen: bool) {
        // 声の入った文では、後から変換し直せるように、読みを控える
        let words = if self.spoken.is_some() { self.keep_shown() } else { Vec::new() };
        let fixed = self.fixed_text();
        let (text, at) = match self.conv.take() {
            Some(c) => {
                let text = format!("{fixed}{}{}", c.text, c.rest_text());
                let n = text.chars().count();
                let tail: String = self.units().iter().skip(c.cursor.unwrap_or(c.n)).map(|u| u.ch).collect();
                let at = if after_chosen {
                    fixed.chars().count() + c.text.chars().count()
                } else if text.ends_with(&tail) {
                    n - tail.chars().count()
                } else {
                    n
                };
                (text, at)
            }
            None => {
                let text = fixed + &self.body_text();
                let n = text.chars().count();
                (text, n)
            }
        };
        self.fixed.clear();
        self.preview = None;
        debug_assert!(words.is_empty() || words.iter().map(|u| u.ch).eq(text.chars()), "{words:?} {text}");
        let units = if words.iter().map(|u| u.ch).eq(text.chars()) { words } else { text.chars().map(Uc::new).collect() };
        self.put_units(units, Some(at));
    }

    /// いま見えている表記を、語ごとに読みを控えた字にする。見えている形と並びは変えない。
    fn keep_shown(&mut self) -> Vec<Uc> {
        // 控える語。読みを控えない字は Err
        let mut out: Vec<Result<Heard, Uc>> = Vec::new();
        let own = self.units();
        let now = self.whole(&own);
        let mut at = 0;
        let spoken = self.spoken.as_ref();
        // 元の読みの n 字が、表記 text・読み reading で見えている
        let mut put = |out: &mut Vec<Result<Heard, Uc>>, text: &str, reading: &str, n: usize| {
            let was = spoken.and_then(|s| s.words(&now, at, at + n)).unwrap_or_default();
            at += n;
            if !was.is_empty() && was.iter().map(|w| w.text.as_str()).collect::<String>() == text {
                out.extend(was.iter().cloned().map(Ok));
            } else if !text.is_empty() {
                let (lid, rid) = (was.first().map_or(0, |w| w.lid), was.last().map_or(0, |w| w.rid));
                out.push(Ok(Heard { text: text.into(), reading: reading.into(), lid, rid, others: Vec::new() }));
            }
        };
        let len = |s: &str| s.chars().count();
        for f in &self.fixed {
            put(&mut out, &f.text, &f.reading(), f.units.len());
        }
        if let Some(c) = &self.conv {
            let said = match c.selected() {
                Some(s) if c.predict => s.fixed.clone(),
                _ => self.selected_reading(),
            };
            put(&mut out, &c.text, &said, c.used);
            for r in c.rest().into_iter().flatten() {
                put(&mut out, &r.surface, &r.reading, len(&r.reading));
            }
        } else if let Some(p) = &self.preview {
            for r in p {
                put(&mut out, &r.surface, &r.reading, len(&r.reading));
            }
        } else {
            let split = !self.tail.is_empty();
            let (head, tail) = own.split_at(self.head.units.len());
            let join = |v: &[(String, String)]| v.iter().map(|x| x.1.as_str()).collect::<String>();
            let mut side = |out: &mut Vec<Result<Heard, Uc>>, live: &Option<String>, segs: &[(String, String)], units: &[Uc]| match live {
                Some(l) if join(segs) == *l => segs.iter().for_each(|(r, s)| put(out, s, r, len(r))),
                Some(l) => put(out, l, &units.iter().map(|u| u.ch).collect::<String>(), units.len()),
                None => out.extend(units.iter().map(|u| Err(Uc { word: u.word, ..Uc::new(u.ch) }))),
            };
            match &self.live {
                // 打ちかけの字まで含むカタカナ語
                Some(l) if self.live_whole => side(&mut out, &self.live, &[(text::to_hiragana(l), l.clone())], head),
                _ => {
                    side(&mut out, &self.live, if split { &self.split_segs.0 } else { &self.live_segs }, head);
                    out.extend(self.head.shown_pending().chars().map(|c| Err(Uc::new(c))));
                }
            }
            side(&mut out, &self.tail_live, &self.split_segs.1, tail);
        }
        out.into_iter().flat_map(|w| w.map_or_else(|u| vec![u], |w| self.keep(w))).collect()
    }

    /// 選ぶのをやめた時、声の入った文を、見えていた表記のまま直す状態に戻す。cursor は読みでの区切りの位置。
    fn leave_heard(&mut self, cursor: Option<usize>) -> bool {
        let units = self.units();
        let (now, base) = (self.whole(&units), self.fixed_len());
        let Some(words) = self.spoken.as_ref().and_then(|s| s.words(&now, base, now.len())).map(<[Heard]>::to_vec) else { return false };
        let cursor = cursor.filter(|c| *c < units.len());
        let (mut out, mut at, mut end) = (Vec::new(), None, 0);
        for w in words {
            end += w.said().chars().count();
            out.extend(self.keep(w));
            if at.is_none() && cursor.is_some_and(|c| end >= c) {
                at = Some(out.len());
            }
        }
        self.put_units(out, at);
        self.reconv = Some(ReconvEdit::Typing(Instant::now()));
        true
    }

    /// 読みを入れ直す。cursor より後ろはカーソルの後ろに置く。
    pub(super) fn put_units(&mut self, v: Vec<Uc>, cursor: Option<usize>) {
        let at = cursor.unwrap_or(v.len()).min(v.len());
        self.head.clear();
        let mut n = 0;
        for u in &v[..at] {
            self.head.keys.push_str(&u.keys);
            n += u.keys.chars().count();
            let mut unit = Unit::new(u.ch, n);
            unit.word = u.word;
            self.head.units.push(unit);
        }
        self.tail = v[at..].to_vec();
        self.clear_live();
    }

    /// カーソルを読みの i 字目へ動かす (打ちかけの字はそのまま読みに入れる)。
    pub(super) fn move_cursor(&mut self, i: usize, svc: &mut Services) {
        self.head.freeze_pending(svc.table);
        self.preview = None;
        let u = self.units();
        self.put_units(u, Some(i));
        self.update_live(svc);
    }

    /// 結合文字の濁点と、付いている字の間には止まらないようにする。
    pub(super) fn off_mark(&self, to: usize, back: bool) -> usize {
        let units = self.units();
        let mut to = to;
        while to > 0 && units.get(to).is_some_and(|u| voicing::is_mark(u.ch)) {
            to = if back { to - 1 } else { to + 1 };
        }
        to
    }

    /// いまの様子 (文節の削除を取り消せるかを見る)。
    fn sign(&self) -> (String, String, usize) {
        let at = match &self.conv {
            Some(c) if !c.predict => c.cursor.unwrap_or(c.n),
            _ => self.head.units.len(),
        };
        (self.fixed_text(), self.reading(), at)
    }

    /// 文節の削除を取り消せるか。
    pub fn can_uncut(&self) -> bool {
        self.cuts.last().is_some_and(|c| c.after == self.sign())
    }

    /// カーソルの後ろの1文節を消す (本家2.874のShift+Delete)。候補を選んでいる間は、選んでいる所から1文節を消し、
    /// 残りの読みの一覧を開き直す。消す長さは、残りの読みを変換し直した時の先頭の候補の長さ。
    pub(super) fn cut_clause(&mut self, svc: &mut Services) {
        let selecting = self.is_converting();
        if self.preview.is_some() || (!selecting && self.tail.is_empty()) {
            return;
        }
        if !selecting {
            self.conv = None;
            self.head.freeze_pending(svc.table);
        }
        let mut units = self.units();
        let n = units.len();
        let at = if selecting { 0 } else { self.head.units.len() };
        if at >= n {
            return;
        }
        let before = if selecting { String::new() } else { self.shown().0 };
        let len = self.first_clause_len(&units, at, &before, svc);
        let mut cut = Cut {
            fixed: self.fixed.clone(),
            units: units.clone(),
            cursor: self.sign().2,
            reconv: self.reconv,
            spoken: self.spoken.clone(),
            heard: selecting && self.heard_clauses(&units, 0, units.len()).is_some(),
            after: Default::default(),
        };
        // 残りの声の文は、聞き取った表記のまま残す
        let from = self.fixed_len() + at;
        if let Some(s) = self.spoken.as_ref().and_then(|s| s.without(from, from + len)) {
            self.spoken = Some(s);
        }
        units.drain(at..at + len);
        self.conv = None;
        if !self.reconv_editing() {
            self.reconv = None;
        }
        let open = selecting && !units.is_empty();
        self.put_units(units, (!selecting).then_some(at));
        if open {
            let units = self.units();
            let clauses = self.convert_units(&units, units.len(), None, None, svc);
            self.open(clauses, None, true, false, svc);
        } else if !self.nothing_left() {
            self.update_live(svc);
        }
        cut.after = self.sign();
        self.cuts.push(cut);
        if self.cuts.len() > CUTS {
            self.cuts.remove(0);
        }
    }

    /// 読みの at 字目から後ろを変換した時の、先頭の候補の長さ。before は、その前に見えている未確定の文。
    fn first_clause_len(&self, units: &[Uc], at: usize, before: &str, svc: &mut Services) -> usize {
        let heard = self.heard_clauses(units, at, units.len());
        let units = &units[at..];
        let r: String = units.iter().map(|u| u.ch).collect();
        let left = self.ctx_left(svc.left) + before;
        let right = svc.right;
        let items = with_ctx(svc, &left, right, |s| {
            s.typed = None;
            let clauses = heard.unwrap_or_else(|| split_clauses(s, s.left.to_string(), &r, None, None, true));
            list::build(s, units, &clauses, false, false)
        });
        items.iter().find(|c| c.kind == CandKind::Normal).map_or(units.len(), |c| c.used).clamp(1, units.len())
    }

    /// 文節の削除を取り消す (本家のCommand+Z)。消した後に何か変えていれば、何もしない。
    pub(super) fn uncut(&mut self, svc: &mut Services) -> bool {
        if !self.can_uncut() {
            self.cuts.clear();
            return false;
        }
        let c = self.cuts.pop().unwrap();
        self.conv = None;
        self.preview = None;
        self.fixed = c.fixed;
        self.spoken = c.spoken;
        self.reconv = c.reconv.filter(|r| matches!(r, ReconvEdit::Moved | ReconvEdit::Deleted(_) | ReconvEdit::Typing(_)));
        self.put_units(c.units, Some(c.cursor));
        if !c.heard || !self.leave_heard(Some(c.cursor)) {
            self.update_live(svc);
        }
        true
    }

    /// 濁点サイクル: カーソルの前の字の濁点・半濁点を1つ進める。かなでなければ何もせずfalse。
    /// 次のキーまでは、ライブ変換に戻さずに付けた形を見せる (本家2.874と同じ)。
    pub(super) fn turn_voicing(&mut self, svc: &mut Services) -> bool {
        if self.reconv.is_some() || (self.conv.is_none() && !self.head.shown_pending().is_empty()) {
            return false;
        }
        let mut units = self.units();
        let n = units.len();
        let mut at = match &self.conv {
            Some(c) => c.cursor.filter(|c| *c < n).unwrap_or(n),
            None => self.head.units.len().min(n),
        };
        // 選んでいる候補の終わりがかな・々・踊り字なら、読みではなくその字に付ける (ひとびと → 人々 → 人々゙)
        if let Some(c) = self.conv.as_ref().filter(|c| !c.predict && at == n && c.used >= n && voicing::on_surface(&c.text)) {
            // 打ったキーは、1字の候補の時だけ残す
            let keys: String = if c.text.chars().nth(1).is_none() { units.iter().map(|u| u.keys.as_str()).collect() } else { String::new() };
            units = c.text.chars().map(Uc::new).collect();
            units[0].keys = keys;
            at = units.len();
        }
        let text: Vec<char> = units[..at].iter().map(|u| u.ch).collect();
        let Some((cut, put)) = voicing::next(&text, svc.cfg.voicing_all) else { return false };
        // 打ったキーは、かなを打った時のまま残す
        let mut keys = units[at - cut].keys.clone();
        let put: Vec<Uc> = put.into_iter().map(|ch| Uc { keys: std::mem::take(&mut keys), ..Uc::new(ch) }).collect();
        let to = at - cut + put.len();
        units.splice(at - cut..at, put);
        self.conv = None;
        self.preview = None;
        self.put_units(units, Some(to));
        true
    }

    /// 打ちかけの文のカーソルの所に空白を入れる。候補を選んでいる時は、選んだ文節に決めて、そのすぐ後ろに入れる。
    pub(super) fn insert_space(&mut self, c: char, svc: &mut Services) {
        let mut at = 0;
        if self.spoken.is_some() && (self.is_converting() || self.preview.is_some()) {
            // 声の入った文は、見えている表記のまま直す
            self.edit_shown(true);
            self.reconv = Some(ReconvEdit::Typing(Instant::now()));
            at = self.head.units.len();
        } else if self.is_converting() {
            self.pick(svc);
            self.conv = None;
        } else {
            self.conv = None;
            self.preview = None;
            self.head.freeze_pending(svc.table);
            at = self.head.units.len();
        }
        let mut units = self.units();
        units.insert(at.min(units.len()), Uc { keys: " ".into(), ..Uc::new(c) });
        self.put_units(units, Some(at + 1));
        self.update_live(svc);
    }

    /// 最後に選んだ文節を、選ぶ前の読みに戻す (Backspace)。
    pub(super) fn unfix_last(&mut self) -> bool {
        let Some(f) = self.fixed.pop() else { return false };
        let at = f.units.len();
        let mut u = f.units;
        let head = self.head.units.len();
        u.extend(self.units());
        self.put_units(u, Some(at + head));
        true
    }

    /// 選び終えた文節を全部、読みに戻す。
    fn unfix_all(&mut self) {
        let mut u: Vec<Uc> = std::mem::take(&mut self.fixed).into_iter().flat_map(|f| f.units).collect();
        u.extend(self.units());
        self.put_units(u, None);
    }

    /// 選び終えた文節の選び方を学習する (確定の時)。
    pub(super) fn learn_fixed(&self, svc: &mut Services) {
        if !svc.cfg.learn {
            return;
        }
        for (r, s) in self.fixed.iter().filter_map(|f| f.learn.as_ref()) {
            remember(svc, r, s);
        }
    }

    // ---------------------------------------------------------------- 一覧を開く

    /// 打っている途中から、候補を選ぶ状態に入る。edit は区切りを動かす向き (Shift+←→)。
    pub(super) fn open_select(&mut self, edit: i32, svc: &mut Services) {
        let keys_whole = self.keys();
        let live = self.shown_live();
        self.head.flush(svc.table);
        self.unglue(svc);
        let units = self.units();
        let n = units.len();
        if n == 0 {
            // 最後まで選び終えた所: 最後の文節を選び直す
            if self.pop_fixed() {
                if edit != 0 {
                    self.edit_segment(edit, svc);
                }
                self.settle(svc);
            }
            return;
        }
        let inside = !self.tail.is_empty() && !self.head.units.is_empty();
        let at = self.head.units.len();
        let cursor = match edit {
            0 => inside.then_some(at),
            e if e < 0 => Some(if self.tail.is_empty() { n } else { at }.saturating_sub(1).max(1)),
            // 打ち終わりの所から伸ばすと、1字から始まる
            _ => Some(if self.tail.is_empty() { 1 } else { (at + 1).min(n) }),
        };
        let clauses = match (self.preview.take(), cursor) {
            (Some(p), None) => p,
            _ => {
                let t = cursor.unwrap_or(n);
                let keys = if t == n { keys_whole.or_else(|| self.keys()) } else { None };
                let live = live.filter(|_| cursor.is_none());
                self.convert_units(&units, t, keys, live, svc)
            }
        };
        self.open(clauses, cursor, cursor.is_none(), edit != 0, svc);
    }

    /// いま見えているライブ変換 (表記と語の区切り)。zenzがまだ選び直していない時・打ちかけの字がある時はNone
    fn shown_live(&self) -> Option<(String, Vec<(String, String)>)> {
        if self.live_whole || self.zenz_due || !self.tail.is_empty() || !self.head.shown_pending().is_empty() {
            return None;
        }
        self.live.clone().map(|l| (l, self.live_segs.clone()))
    }

    /// ライブ変換がオフの時の1回目のスペース: 変換した形だけを見せる。
    pub(super) fn start_preview(&mut self, svc: &mut Services) {
        let keys = self.keys();
        self.head.flush(svc.table);
        self.unglue(svc);
        let keys = keys.or_else(|| self.keys());
        let units = self.units();
        if units.is_empty() || self.preview.is_some() {
            return;
        }
        self.preview = Some(self.convert_units(&units, units.len(), keys, None, svc));
    }

    /// 読みの先頭から t 字を変換して文節に分ける。
    fn convert_units(
        &self,
        units: &[Uc],
        t: usize,
        keys: Option<(String, Vec<i32>)>,
        live: Option<(String, Vec<(String, String)>)>,
        svc: &mut Services,
    ) -> Vec<Clause> {
        if let Some(c) = self.heard_clauses(units, 0, t).filter(|_| live.is_none()) {
            return c;
        }
        let r: String = units[..t].iter().map(|u| u.ch).collect();
        let after: String = units[t..].iter().map(|u| u.ch).collect::<String>() + svc.right;
        svc.typed = None;
        // 式・郵便番号は読み全体を1つの文節にする (候補に答え・住所が出る)
        if (svc.cfg.show_calc && calc::evaluate(&r).is_some()) || (svc.cfg.show_postal && is_postal_reading(&r)) {
            return vec![Clause { surface: live.map(|l| l.0).unwrap_or_else(|| r.clone()), reading: r }];
        }
        let left = self.ctx_left(svc.left);
        with_ctx(svc, &left, &after, |s| split_clauses(s, s.left.to_string(), &r, keys, live, true))
    }

    /// clauses を読み (cursor まで) の変換として、一覧を作って開く。edited は区切りを自分で動かした時
    /// (その長さの候補だけにする)。
    fn open(&mut self, clauses: Vec<Clause>, cursor: Option<usize>, aligned: bool, edited: bool, svc: &mut Services) {
        let units = self.units();
        let n = units.len();
        let t = cursor.unwrap_or(n).min(n);
        let left = self.ctx_left(svc.left);
        let after: String = units[t..].iter().map(|u| u.ch).collect::<String>() + svc.right;
        let typed = typed_of(&units[..t]);
        let undone = matches!(self.reconv, Some(ReconvEdit::Undone(_)));
        // 声で入れた短い文は、聞き取った語を1番目に置く (ジャンル辞書の同じ読みの語などを先に出さない)
        let heard = self.spoken.is_some() && (clauses.len() == 1 || t <= list::WHOLE_LEN || svc.data.genre.contains_key(&units[..t].iter().map(|u| u.ch).collect::<String>()));
        let mut items = with_ctx(svc, &left, &after, |s| {
            s.typed = typed;
            list::build(s, &units[..t], &clauses, edited, heard || (undone && aligned && self.fixed.is_empty()))
        });
        if self.reconv.is_some() && !undone && svc.cfg.paraphrase {
            items.push(Cand::special(REWRITE, CandKind::Rewrite));
        }
        // カーソルが途中にある時は、選んでいる間はカーソルを終わりに置いて考える
        if !self.tail.is_empty() {
            self.put_units(units.clone(), None);
        }
        self.clear_live();
        self.preview = None;
        // 見出しとフォルダは飛ばして、普通の候補から始める
        let sel = items.iter().position(|c| c.kind == CandKind::Normal).unwrap_or_else(|| snap_sel(&items, 0));
        let first = items.iter().find(|c| c.kind == CandKind::Normal).cloned().unwrap_or_else(|| Cand::plain("").used(t));
        let old = old_kana(&self.units());
        let mut list = List { items, sel, top: 0 };
        let heard = self.heard_rows(&units[..t], &first);
        let normal = heard.map(|items| std::mem::replace(&mut list, List { items, sel: 0, top: 0 }));
        self.conv = Some(Conv {
            clauses,
            aligned,
            n,
            cursor,
            list,
            raised: 0,
            old,
            text: first.text,
            used: first.used,
            note: first.note,
            said: String::new(),
            rests: Vec::new(),
            folder: None,
            dive: Vec::new(),
            predict: false,
            normal,
            back: None,
        });
        self.settle(svc);
    }

    /// 声で入れた文の1段目の行: 聞き取ったままの形と、音の近い別の聞き方。迷いの無かった所ではNone (そのまま2段目を出す)。
    /// units は一覧を作った読み、first は1番目の候補。
    fn heard_rows(&self, units: &[Uc], first: &Cand) -> Option<Vec<Cand>> {
        let s = self.spoken.as_ref()?;
        let (now, from) = (self.whole(units), self.fixed_len());
        // 1番目の候補と同じ範囲 (短い文は文全体、長い文は先頭の文節) を選び直す
        let used = first.used;
        let new = s.others(&now, from, from + used).into_iter().take(misheard::MOST);
        let mut rows = vec![first.clone()];
        rows.extend(new.map(|(t, r)| Cand { fixed: r, ..Cand::plain(t).used(used) }));
        (rows.len() > 1).then_some(rows)
    }

    /// 1段目で選んでいる語に決めて、2段目 (その語の変換の候補) を開く。1段目でなければfalse。
    fn choose_heard(&mut self, svc: &mut Services) -> bool {
        self.settle(svc);
        let from = self.fixed_len();
        let Some(conv) = self.conv.as_mut().filter(|c| c.hearing()) else { return false };
        let old = conv.clone();
        let mut own = self.units();
        let after = own.split_off(old.used.min(own.len()));
        let len = if old.said.is_empty() { own.len() } else { old.said.chars().count() };
        let mut back = Back { conv: old, units: own, len, spoken: self.spoken.clone() };
        let said = back.conv.said.clone();
        if said.is_empty() {
            // 聞き取ったままの語: 一覧はもう出来ている
            let conv = self.conv.as_mut().unwrap();
            conv.list = conv.normal.take().unwrap();
            conv.back = Some(Box::new(back));
            return true;
        }
        let text = back.conv.text.clone();
        let Some(spoken) = self.spoken.as_ref().and_then(|s| s.choose(from, from + back.conv.used, &text, &said)) else { return false };
        back.spoken = self.spoken.replace(spoken);
        let mut units: Vec<Uc> = said.chars().map(Uc::new).collect();
        units.extend(after);
        let mut clauses = vec![Clause { reading: said, surface: text }];
        // 区切りを自分で動かした所は、その長さのまま変換する
        let edited = back.conv.cursor.is_some_and(|c| c < back.conv.n);
        if !edited {
            clauses.extend(back.conv.rest().cloned().unwrap_or_default());
        }
        self.conv = None;
        self.put_units(units, None);
        self.open(clauses, edited.then_some(len), !edited, edited, svc);
        if let Some(conv) = self.conv.as_mut() {
            // 短くなって文全体を1つで選ぶ形に変わった時も、1段目は繰り返さない
            if let Some(l) = conv.normal.take() {
                conv.list = l;
            }
            conv.back = Some(Box::new(back));
        }
        true
    }

    /// 2段目から1段目に戻る。2段目でなければfalse。
    fn unchoose_heard(&mut self, svc: &mut Services) -> bool {
        let Some(b) = self.conv.as_mut().and_then(|c| c.back.take()) else { return false };
        let mut units = b.units;
        units.extend(self.units().split_off(b.len));
        self.spoken = b.spoken;
        let same = b.conv.n == units.len();
        self.put_units(units, None);
        if same {
            self.conv = Some(b.conv);
        } else {
            // 決めた後に打ち足していた: 変換し直す
            let units = self.units();
            self.conv = None;
            let clauses = self.convert_units(&units, units.len(), None, None, svc);
            self.open(clauses, None, true, false, svc);
        }
        true
    }

    /// 選んでいる行に合わせて、表記と、その後ろの変換をそろえる。
    pub(super) fn settle(&mut self, svc: &mut Services) {
        let left = self.ctx_left(svc.left);
        let units = self.units();
        let page = svc.cfg.page_size.max(1);
        let base = self.fixed_len();
        let now = self.whole(&units);
        let Some(conv) = self.conv.as_mut() else { return };
        // 選んだ行が見えるように、見えている先頭を1行ずつずらす
        let l = &mut conv.list;
        if l.sel < l.top {
            l.top = l.sel;
        } else if l.sel >= l.top + page {
            l.top = l.sel + 1 - page;
        }
        l.top = l.top.min(l.items.len().saturating_sub(page));
        if let Some(c) = conv.list.items.get(conv.list.sel).filter(|c| c.kind == CandKind::Normal) {
            conv.text = c.text.clone();
            conv.used = c.used.clamp(1, conv.n.max(1));
            conv.note = c.note.clone();
            conv.said = if conv.hearing() { c.fixed.clone() } else { String::new() };
        }
        let used = conv.used;
        if used >= conv.n || conv.rest().is_some() {
            return;
        }
        let heard = || self.spoken.as_ref().and_then(|s| s.clauses(&now, base + used, now.len()));
        let rest = match conv.clause_at(used).map(|i| conv.clauses[i..].to_vec()).or_else(heard) {
            Some(v) => v,
            None => {
                let r: String = units[used..].iter().map(|u| u.ch).collect();
                let l = format!("{left}{}", conv.text);
                let right = svc.right;
                // 後ろの変換は、選ぶたびに待たせないようにエンジンだけでする
                let z = svc.zenz.take();
                let v = with_ctx(svc, &l, right, |s| split_clauses(s, s.left.to_string(), &r, None, None, true));
                svc.zenz = z;
                v
            }
        };
        self.conv.as_mut().unwrap().rests.push((used, rest));
    }

    // ---------------------------------------------------------------- 選ぶ・戻る

    /// 選んでいる候補に決めて、残りの読みの一覧へ進む。残りが無ければ打ちかけに戻る。
    fn pick(&mut self, svc: &mut Services) {
        let Some(conv) = self.conv.take() else { return };
        let mut units = self.units();
        let back = units.split_off(conv.used.min(units.len()));
        let rest = conv.rest().cloned();
        let learn = learnable(&conv, &units, svc);
        self.fixed.push(Fixed { text: conv.text.clone(), units, said: conv.said.clone(), conv: Box::new(conv), learn });
        let done = back.is_empty();
        self.put_units(back, None);
        if !done {
            let rest = rest.unwrap_or_else(|| {
                let u = self.units();
                self.convert_units(&u, u.len(), None, None, svc)
            });
            self.open(rest, None, true, false, svc);
        }
    }

    /// 最後に選んだ文節に戻る (←)。
    pub(super) fn pop_fixed(&mut self) -> bool {
        // 後ろの読みの、いま見えている形
        self.fixed.last().is_some() && {
            let shown = match &self.conv {
                Some(_) => None,
                None => Some(self.body_text()),
            };
            let f = self.fixed.pop().unwrap();
            let more = self.units();
            let mut conv = *f.conv;
            let own = f.units.len();
            let mut units = f.units;
            let old = conv.n - own.min(conv.n);
            if more.len() != old || (old > 0 && shown.is_some()) {
                // 選んだ後に打ち足した: 後ろは、いま見えている形のまま
                let reading: String = more.iter().map(|u| u.ch).collect();
                conv.rests.clear();
                if !more.is_empty() {
                    conv.rests.push((own, vec![Clause { surface: shown.unwrap_or_else(|| reading.clone()), reading }]));
                }
                conv.aligned = false;
                conv.n = own + more.len();
            }
            units.extend(more);
            conv.cursor = Some(conv.used);
            self.put_units(units, None);
            self.conv = Some(conv);
            true
        }
    }

    /// 区切りを1字動かす (Shift+←→)。選んでいる候補の長さから動かす。
    fn edit_segment(&mut self, d: i32, svc: &mut Services) {
        let units = self.units();
        let n = units.len();
        let Some(conv) = self.conv.as_ref() else { return };
        if n == 0 {
            return;
        }
        let to = if d > 0 && conv.cursor.is_none() && conv.used >= n {
            // 打ち終わりの所から伸ばすと、1字から始まる
            1
        } else {
            (conv.used as i32 + d).clamp(1, n as i32) as usize
        };
        let from = conv.used;
        let to = self.off_mark(to, d < 0).max(1);
        let conv = self.conv.as_ref().unwrap();
        if conv.cursor == Some(to) && from == to {
            return;
        }
        self.conv = None;
        let clauses = self.convert_units(&units, to, None, None, svc);
        self.open(clauses, Some(to), false, true, svc);
    }

    /// 選ぶのをやめて、打ちかけに戻る。区切りを動かしていれば、カーソルはそこに残る。
    fn leave(&mut self) -> Option<Conv> {
        let conv = self.conv.take()?;
        let cursor = conv.cursor.filter(|c| *c < conv.n);
        // 読みを入れ直すと打ちかけの状態 (大文字の後の英字) が消えるので、カーソルが動いた時だけ
        if cursor.is_some() {
            let u = self.units();
            self.put_units(u, cursor);
        }
        Some(conv)
    }

    /// 選んだ形で全部を確定する。
    pub(super) fn finish(&mut self, svc: &mut Services) {
        let Some(conv) = self.conv.take() else { return };
        self.learn_fixed(svc);
        let units = self.units();
        if svc.cfg.learn {
            if let Some((r, s)) = learnable(&conv, &units[..conv.used.min(units.len())], svc) {
                remember(svc, &r, &s);
            }
        }
        let out = format!("{}{}{}", self.fixed_text(), conv.text, conv.rest_text());
        let own = match conv.selected() {
            Some(c) if conv.predict => c.fixed.clone(),
            _ if !conv.said.is_empty() => conv.said.chars().chain(units.iter().skip(conv.used).map(|u| u.ch)).collect(),
            _ => units.iter().map(|u| u.ch).collect(),
        };
        let reading = self.fixed_reading() + &own;
        self.reset();
        self.commit = Some(out);
        self.commit_reading = reading;
    }

    /// いまの文を確定してから、打った字で新しい入力を始める。
    /// 「ー」は確定せず、いまの語の続きとして読みに足す (本家2.873と同じ。「'」はAZIKの長音)。
    pub(super) fn commit_then_type(&mut self, c: char, shift: bool, svc: &mut Services) {
        if matches!(c, 'ー' | '-' | '\'' | '’' | '‘') {
            if self.spoken.is_some() && (self.conv.is_some() || self.preview.is_some()) {
                self.edit_shown(false);
                self.reconv = Some(ReconvEdit::Typing(Instant::now()));
            }
            self.leave();
            self.preview = None;
            self.type_char(c, shift, svc);
            return;
        }
        if self.conv.is_some() {
            self.finish(svc);
        } else {
            self.finish_input(svc);
        }
        let done = self.commit.take();
        if c.is_ascii_graphic() {
            self.typed.push(c);
        }
        self.strokes = 1;
        self.type_char(c, shift, svc);
        self.commit = done;
    }

    // ---------------------------------------------------------------- 文字種の形

    /// 打っている途中の文字種のキー。
    pub(super) fn input_form(&mut self, f: Form, svc: &mut Services) {
        if f == Form::FullCommit {
            self.commit_full_roman(svc);
            return;
        }
        let none_left = self.head.is_empty() && self.tail.is_empty();
        let all_kata = none_left && self.fixed.iter().all(|x| x.conv.form() == FORM_KATA);
        let inside = !self.tail.is_empty() && !self.head.is_empty();
        // かなの形は、全体をその形に決める (続けて打てる。Backspaceで後ろから変換に戻る)
        let kana = match f {
            Form::Hira => Some(FORM_HIRA),
            Form::Kata => Some(FORM_KATA),
            Form::HalfKata => Some(FORM_HALF_KATA),
            Form::KataTurn => Some(if all_kata { FORM_HALF_KATA } else { FORM_KATA }),
            _ => None,
        };
        if let Some(k) = kana {
            let live = if self.fixed.is_empty() { self.shown_live() } else { None };
            // 打ちかけのnは「ん」にしない (本家と同じ)
            self.head.freeze_pending(svc.table);
            self.unfix_all();
            self.unglue(svc);
            let units = self.units();
            if units.is_empty() {
                return;
            }
            let z = svc.zenz.take();
            let clauses = match self.preview.take() {
                Some(p) => p,
                None => self.convert_units(&units, units.len(), None, live, svc),
            };
            // 文節ごとに決めて、←で後ろの文節から選び直せるようにする。長い文は全体で1つ
            self.fix_form(k, clauses, svc);
            svc.zenz = z;
            // カーソルが途中にあった時は、次の字で確定する (本家と同じ)
            self.after_esc = inside;
            return;
        }
        let k = if f == Form::Full { FORM_FULL_LOWER } else { FORM_HALF_LOWER };
        let live = if none_left { None } else { self.shown_live() };
        self.head.flush(svc.table);
        if none_left {
            self.unfix_all();
        }
        self.unglue(svc);
        let units = self.units();
        if units.is_empty() {
            return;
        }
        let cursor = inside.then_some(self.head.units.len());
        let clauses = match self.preview.take().filter(|_| cursor.is_none()) {
            Some(p) => p,
            None => self.convert_units(&units, cursor.unwrap_or(units.len()), None, live, svc),
        };
        self.open(clauses, cursor, cursor.is_none(), false, svc);
        let units = self.units();
        if let Some(conv) = self.conv.as_mut() {
            conv.raise_form(k, &units);
        }
        self.settle(svc);
    }

    /// 読みの全部を、文字種の形 k に決める。
    fn fix_form(&mut self, k: usize, clauses: Vec<Clause>, svc: &mut Services) {
        const MAX: usize = 4;
        let units = self.units();
        let clauses = if clauses.len() > MAX {
            vec![Clause { reading: units.iter().map(|u| u.ch).collect(), surface: surfaces(&clauses) }]
        } else {
            clauses
        };
        let one = clauses.len() == 1;
        self.open(clauses, None, true, false, svc);
        while self.conv.is_some() {
            let units = self.units();
            let conv = self.conv.as_mut().unwrap();
            conv.raise_form(k, &units);
            self.settle(svc);
            self.pick(svc);
            if !one {
                // 文を丸ごとカタカナにした時は、文節の形を学習しない
                if let Some(f) = self.fixed.last_mut() {
                    f.learn = None;
                }
            }
        }
    }

    /// 選んでいる途中の文字種のキー: 一覧の上に隠れている形の行を選ぶ。
    fn select_form(&mut self, f: Form, svc: &mut Services) {
        if f == Form::FullCommit {
            self.commit_full_roman(svc);
            return;
        }
        self.choose_heard(svc);
        let units = self.units();
        let Some(conv) = self.conv.as_mut() else { return };
        let now = conv.form();
        let k = match f {
            Form::Hira => FORM_HIRA,
            Form::Kata => FORM_KATA,
            Form::HalfKata => FORM_HALF_KATA,
            Form::KataTurn => match now {
                FORM_KATA => FORM_HALF_KATA,
                _ => FORM_KATA,
            },
            Form::Full => match now {
                FORM_FULL_LOWER => FORM_FULL_UPPER,
                FORM_FULL_UPPER => FORM_FULL_CAP,
                _ => FORM_FULL_LOWER,
            },
            _ => match now {
                FORM_HALF_LOWER => FORM_HALF_UPPER,
                FORM_HALF_UPPER => FORM_HALF_CAP,
                // 本家は、1番目の候補からは大文字、2番目からは先頭だけ大文字で始まる
                0 if conv.raised == 0 && conv.list.sel == 0 => FORM_HALF_UPPER,
                0 if conv.raised == 0 && conv.list.sel == 1 => FORM_HALF_CAP,
                _ => FORM_HALF_LOWER,
            },
        };
        conv.folder = None;
        // いま選んでいる長さで作り直す (全角英数で全体を選んだ後のひらがなは、全体のひらがな)
        let raised = conv.raised.max(conv.old.len() + k);
        conv.list.items.drain(..conv.raised);
        conv.raised = 0;
        conv.raise_to(raised, &units);
        conv.raise_form(k, &units);
    }

    /// F9: 選び終えた文節の後ろを全角英数にして確定する。
    fn commit_full_roman(&mut self, svc: &mut Services) {
        self.conv = None;
        self.head.freeze_pending(svc.table);
        self.unglue(svc);
        let units = self.units();
        self.learn_fixed(svc);
        let out = self.fixed_text() + &text::full_width(&roman_of(&units).to_lowercase());
        let reading = self.fixed_reading() + &units.iter().map(|u| u.ch).collect::<String>();
        self.reset();
        self.commit = Some(out);
        self.commit_reading = reading;
    }

    // ---------------------------------------------------------------- 予測・英語・類語

    /// 打っている読みの続きを引き直す。1打ごとに呼ぶ。
    /// 出す条件と順番は本家2.797の予測変換と同じ: 読みが2字から、3件まで。学習した語・ユーザ辞書・辞書の語が先で、
    /// ジャンル辞書に続きの語があれば、最後の1件をそのために空ける。
    pub(super) fn update_pred(&mut self, svc: &mut Services) {
        // 予測を選んでいる間は、一覧の方が持っている
        if !svc.cfg.predict || self.conv.is_some() || self.preview.is_some() || self.reconv.is_some() || !self.tail.is_empty() {
            self.pred.clear();
            self.pred_of.clear();
            return;
        }
        // 打ちかけの英字は除いて引く
        let kana: String = self.head.kana().chars().filter(|c| !matches!(c, '・' | '･' | '＝' | '=' | ' ' | '\u{3000}')).collect();
        let of = text::to_hiragana(kana.trim_end_matches(|c: char| c.is_ascii_alphabetic()));
        if of == self.pred_of {
            return;
        }
        self.pred.clear();
        self.pred_of = of;
        let of = self.pred_of.as_str();
        if of.chars().count() < PREDICT_FROM {
            return;
        }
        let longer = |r: &str| r.len() > of.len() && r.starts_with(of);
        let mut genre: Vec<(String, String)> = Vec::new();
        if svc.cfg.show_genre {
            for (r, ws) in svc.data.genre.iter().filter(|(r, _)| longer(r)) {
                genre.extend(ws.iter().map(|w| (r.clone(), w.surface.clone())));
            }
            genre.sort();
        }
        let mut words: Vec<(String, String)> = if svc.cfg.hide_learned { Vec::new() } else { svc.hist.starting_with(of, 8) };
        let mut own: Vec<_> = svc.user.iter().filter(|w| longer(&w.reading) && !crate::template::has(&w.surface)).collect();
        own.sort_by_key(|w| w.reading.chars().count());
        words.extend(own.into_iter().take(8).map(|w| (w.reading.clone(), w.surface.clone())));
        if let Some(e) = svc.engine.as_deref_mut() {
            words.extend(e.complete_words(of, 8, 8));
        }
        // 順位を下げた語は出さない
        words.retain(|(r, s)| svc.hist.rank(r, s) >= 0);
        let first = if genre.is_empty() { PREDICTIONS } else { PREDICTIONS - 1 };
        for (list, max) in [(words, first), (genre, PREDICTIONS)] {
            for w in list {
                if self.pred.len() >= max {
                    break;
                }
                if !self.pred.iter().any(|p| p.1 == w.1) {
                    self.pred.push(w);
                }
            }
        }
    }

    /// 出ている予測から選び始める (Tabは先頭から、Shift+Tabは最後から)。出ていなければ何もしない。
    pub(super) fn start_predict(&mut self, at: usize, svc: &mut Services) {
        if at >= self.pred.len() {
            return;
        }
        let n = self.units().len();
        let items: Vec<Cand> = std::mem::take(&mut self.pred).into_iter().map(|(r, s)| Cand { fixed: r, ..Cand::plain(s).used(n) }).collect();
        self.pred_of.clear();
        self.conv = Some(Conv {
            clauses: Vec::new(),
            aligned: true,
            n,
            cursor: None,
            text: items[at].text.clone(),
            used: n,
            note: String::new(),
            said: String::new(),
            list: List { items, sel: at, top: 0 },
            raised: 0,
            old: &[],
            rests: Vec::new(),
            folder: None,
            dive: Vec::new(),
            predict: true,
            normal: None,
            back: None,
        });
        self.settle(svc);
    }

    /// 予測を選んでいる間のキー。Tabで次、Shift+Tabで前。Enterで確定し、字を打つと確定して続ける。
    /// Escは選ぶのをやめる。ほかのキーは、選ぶのをやめて打っている途中の動きになる (本家と同じ)。
    pub(super) fn key_predict(&mut self, o: Op, svc: &mut Services) {
        let Some(conv) = self.conv.as_mut() else { return };
        let n = conv.list.items.len();
        match o {
            Op::Tab(back) => {
                conv.list.sel = (conv.list.sel + if back { n - 1 } else { 1 }) % n;
                self.settle(svc);
            }
            Op::Row(i) if i < n => {
                conv.list.sel = i;
                self.settle(svc);
                self.finish(svc);
            }
            Op::Enter => self.finish(svc),
            Op::Char(c, shift) => self.commit_then_type(c, shift, svc),
            Op::Escape => self.conv = None,
            _ => {
                self.conv = None;
                self.key_input(o, svc);
            }
        }
    }

    /// シソーラスで潜る (Mac版と同じく、シソーラスの候補を選んでいる時にもう一度Ctrl+Shift+A)。
    /// 選んでいる語の類語に候補を入れ替える。類語が無ければ足元に知らせる。Escで戻る。
    fn dive_synonym(&mut self, svc: &mut Services) -> bool {
        let Some(conv) = self.conv.as_mut() else { return false };
        let (word, used) = (conv.text.clone(), conv.used);
        let mut next: Vec<Cand> = vec![Cand::with(word.clone(), THESAURUS_NOTE).used(used)];
        for w in svc.data.synonyms(&word).into_iter().take(10) {
            if !next.iter().any(|c| c.text == w) {
                next.push(Cand::with(w, THESAURUS_NOTE).used(used));
            }
        }
        if next.len() < 2 {
            self.foot = "潜れる語がありません".into();
            return true;
        }
        let old = std::mem::replace(&mut conv.list, List { items: next, sel: 1, top: 0 });
        conv.dive.push(old);
        self.settle(svc);
        true
    }

    /// Mac版のCtrl+Shift+E (英語) とCtrl+Shift+A (シソーラス): 選んでいる候補の英語・類語を一覧の末尾に足して、その先頭を選ぶ。
    /// 打っている途中なら、まず一覧を開く。足せる物が無ければfalse。
    pub fn extra(&mut self, english: bool, svc: &mut Services) -> bool {
        if self.is_empty() {
            return false;
        }
        if self.conv.as_ref().map(|c| c.predict).unwrap_or(true) {
            self.conv = None;
            self.open_select(0, svc);
        }
        let opened = self.choose_heard(svc);
        let Some(conv) = self.conv.as_ref() else { return false };
        if !english && conv.selected().map(|c| c.note == THESAURUS_NOTE).unwrap_or(false) {
            return self.dive_synonym(svc);
        }
        let reading = self.selected_reading();
        let conv = self.conv.as_mut().unwrap();
        let used = conv.used;
        let mut keys: Vec<String> = vec![conv.text.clone(), reading];
        // 一覧の先頭の側が日付などの時は、いま見えていた表記でも引く
        if let Some(i) = conv.clause_at(used).or((used >= conv.n && conv.aligned).then_some(conv.clauses.len())) {
            keys.insert(1, surfaces(&conv.clauses[..i]));
        }
        keys.dedup();
        let mut add: Vec<Cand> = Vec::new();
        for k in &keys {
            let words = if english { svc.data.english(k) } else { svc.data.synonyms(k) };
            for w in words.into_iter().take(if english { 6 } else { 10 }) {
                if !add.iter().any(|c| c.text == w) {
                    add.push(Cand::with(w, if english { ENGLISH_NOTE } else { THESAURUS_NOTE }).used(used));
                }
            }
        }
        let mut any = None;
        for c in add {
            if let Some(i) = conv.list.items.iter().position(|x| x.text == c.text && x.used == c.used) {
                any.get_or_insert(i);
                continue;
            }
            any.get_or_insert(conv.list.items.len());
            conv.list.items.push(c);
        }
        let Some(at) = any else {
            if opened {
                self.unchoose_heard(svc);
            }
            return false;
        };
        conv.list.sel = at;
        self.settle(svc);
        true
    }

    /// 選んでいる候補の読み。
    pub(super) fn selected_reading(&self) -> String {
        match &self.conv {
            Some(c) if !c.said.is_empty() => c.said.clone(),
            c => self.units().iter().take(c.as_ref().map(|c| c.used).unwrap_or(0)).map(|u| u.ch).collect(),
        }
    }

    // ---------------------------------------------------------------- フォルダ

    /// 選んでいるフォルダ項目を開いて、中身の一覧にする。
    fn open_folder(&mut self) -> bool {
        let Some(conv) = self.conv.as_mut() else { return false };
        if conv.folder.is_some() {
            return false;
        }
        let Some(cand) = conv.selected().filter(|c| c.kind == CandKind::Folder && !c.children.is_empty()) else { return false };
        let mut contents = cand.children.clone();
        contents.push(Cand::special(CLOSE_FOLDER, CandKind::CloseFolder));
        let parent = std::mem::replace(&mut conv.list, List { items: contents, sel: 0, top: 0 });
        conv.folder = Some(parent);
        true
    }

    /// 開いているフォルダを閉じて、元の候補と選択位置に戻す。
    fn close_folder(&mut self) -> bool {
        let Some(conv) = self.conv.as_mut() else { return false };
        let Some(saved) = conv.folder.take() else { return false };
        conv.list = saved;
        true
    }

    // ---------------------------------------------------------------- キー

    /// 候補を選んでいる間のキー。
    pub(super) fn key_conv(&mut self, o: Op, down_key: bool, svc: &mut Services) -> bool {
        self.select_op(o, down_key, svc);
        self.settle(svc);
        true
    }

    fn select_op(&mut self, o: Op, down_key: bool, svc: &mut Services) {
        let page = svc.cfg.page_size.max(1);
        let units = self.units();
        let conv = self.conv.as_mut().unwrap();
        let kind = conv.selected_kind();
        let last = conv.list.items.len().saturating_sub(1);
        // 候補を選んでいる間は、Tabで次、Shift+Tabで前の候補へ (本家2.877)。一番上では動かない
        let o = match o {
            Op::Tab(false) => Op::Next,
            Op::Tab(true) if conv.list.items[..conv.list.sel.min(last + 1)].iter().any(selectable) => Op::Prev,
            o => o,
        };
        match o {
            Op::Char(c @ '1'..='9', _) => {
                let k = c as usize - '1' as usize;
                let Some(at) = digit_item(&conv.list.items, conv.list.top, page, k) else { return };
                conv.list.sel = at;
                self.settle(svc);
                self.accept(svc);
            }
            // 区切りを動かした後・←で戻った後は、区切りの所に打ち足す (本家と同じ)
            Op::Char(c, shift) if self.fixed.is_empty() && conv.cursor.is_some_and(|c| c < conv.n) => {
                self.leave();
                self.type_char(c, shift, svc);
            }
            Op::Char(c, shift) => self.commit_then_type(c, shift, svc),
            Op::Rank(d) => self.rank(d, svc),
            // 「！」「？」の後のスペース2回目: 確定して全角スペース (Mac版の設定)
            Op::Space(false)
                if svc.cfg.space2
                    && !conv.hearing()
                    && conv.cursor.is_none()
                    && conv.list.sel == conv.raised
                    && (conv.text.clone() + &conv.rest_text()).ends_with(['！', '？', '!', '?']) =>
            {
                self.finish(svc);
                if let Some(c) = self.commit.as_mut() {
                    c.push('\u{3000}');
                }
            }
            // フォルダ項目を選んで下キーなら中を見る (Spaceの候補送りでは開かない)
            Op::Next if down_key && kind == CandKind::Folder => {
                self.open_folder();
            }
            Op::Space(_) | Op::Next | Op::Prev => {
                let back = matches!(o, Op::Space(true) | Op::Prev);
                let turns = conv.folder.is_some() || conv.hearing();
                if back {
                    // 1番目より上は、歴史的仮名遣いと文字種の形を1つずつ出す
                    let above = conv.list.items[..conv.list.sel.min(last + 1)].iter().any(selectable);
                    if above || turns {
                        conv.list.sel = move_sel(&conv.list.items, conv.list.sel, -1);
                    } else if conv.raised < conv.old.len() + FORMS && conv.dive.is_empty() {
                        let k = conv.raised + 1;
                        conv.raise_to(k, &units);
                    }
                } else {
                    let next = move_sel(&conv.list.items, conv.list.sel, 1);
                    // 最後の次は1番目の候補に戻る (上に出した形には回らない)
                    conv.list.sel = if next <= conv.list.sel && !turns { snap_sel(&conv.list.items, conv.raised) } else { next };
                }
            }
            Op::PageDown => {
                let l = &mut conv.list;
                l.top = (l.top + page).min((last + 1).saturating_sub(page));
                l.sel = snap_sel(&l.items, (l.sel + page).min(last));
            }
            Op::PageUp => {
                if conv.list.sel >= page {
                    conv.list.sel -= page;
                    conv.list.top = conv.list.top.saturating_sub(page).min(conv.list.sel);
                    conv.list.sel = snap_sel(&conv.list.items, conv.list.sel);
                } else if conv.folder.is_none() && conv.dive.is_empty() && !conv.hearing() {
                    conv.raise_form(FORMS, &units);
                } else {
                    conv.list.sel = snap_sel(&conv.list.items, 0);
                }
            }
            Op::Head => {
                // 声で入れた文で語を選び直していた時は、元の語に戻しながら最初の文節まで戻る
                if conv.back.is_some() || self.fixed.iter().any(|f| f.conv.back.is_some()) {
                    while self.unchoose_heard(svc) || self.pop_fixed() {}
                }
                // 最初の文節の1番目の候補へ
                if let Some(first) = self.fixed.first() {
                    let mut c = *first.conv.clone();
                    self.unfix_all();
                    let units = self.units();
                    if c.n != units.len() {
                        // 選んだ後に打ち足していた: 変換し直す
                        let clauses = self.convert_units(&units, units.len(), None, None, svc);
                        self.open(clauses, None, true, false, svc);
                        return;
                    }
                    c.cursor = None;
                    self.conv = Some(c);
                }
                self.close_folder();
                let conv = self.conv.as_mut().unwrap();
                conv.dive.truncate(1);
                if let Some(l) = conv.dive.pop() {
                    conv.list = l;
                }
                conv.list.items.drain(..conv.raised.min(conv.list.items.len()));
                conv.raised = 0;
                conv.cursor = None;
                conv.list.top = 0;
                conv.list.sel = snap_sel(&conv.list.items, 0);
            }
            Op::Tail => conv.list.sel = if selectable(&conv.list.items[last]) { last } else { conv.list.sel },
            Op::Right | Op::Forward => match kind {
                CandKind::Folder => {
                    self.open_folder();
                }
                _ if conv.folder.is_some() || kind == CandKind::Rewrite => {}
                _ => self.pick(svc),
            },
            Op::Left | Op::Back => {
                if self.close_folder() || self.unchoose_heard(svc) {
                    return;
                }
                if !self.fixed.is_empty() {
                    self.pop_fixed();
                }
            }
            Op::Shrink => self.edit_segment(-1, svc),
            Op::Extend => self.edit_segment(1, svc),
            Op::Form(f) => self.select_form(f, svc),
            Op::Enter => match kind {
                CandKind::Folder => {
                    self.open_folder();
                }
                CandKind::CloseFolder => {
                    self.close_folder();
                }
                // 言い換え案のパネルは、文書に出す側 (TSF) が開く
                CandKind::Rewrite => {}
                _ if self.choose_heard(svc) => {}
                _ => self.finish(svc),
            },
            Op::Escape => {
                if let Some(l) = conv.dive.pop() {
                    conv.list = l;
                    return;
                }
                if self.close_folder() || self.unchoose_heard(svc) {
                    return;
                }
                let conv = self.leave().unwrap();
                self.after_esc = true;
                let undone = matches!(self.reconv, Some(ReconvEdit::Undone(_))) && self.fixed.is_empty();
                if (!svc.cfg.live || undone) && conv.aligned && self.tail.is_empty() {
                    // ライブ変換がオフの時は、変換した形だけを見せる段に戻る。確定を取り消した文は、戻した形に戻る
                    self.preview = Some(conv.clauses);
                    if self.spoken.is_some() {
                        self.reconv = Some(ReconvEdit::Typing(Instant::now()));
                    }
                    return;
                }
                if !self.leave_heard(conv.cursor) {
                    self.update_live(svc);
                }
            }
            Op::Backspace => {
                self.leave();
                self.erase_back(svc);
            }
            Op::Delete => {
                // 選んでいる候補の後ろの1字を消す
                let used = conv.used;
                self.conv = None;
                let mut u = units;
                if used < u.len() {
                    u.remove(used);
                }
                self.put_units(u, Some(used));
                self.update_live(svc);
            }
            Op::CutClause => self.cut_clause(svc),
            Op::Uncut => drop(self.uncut(svc)),
            Op::Forget => {
                // 学習した語を忘れる
                let reading = self.selected_reading();
                let conv = self.conv.as_mut().unwrap();
                let cur = conv.text.clone();
                if svc.hist.forget(&reading, &cur) {
                    let i = conv.list.sel;
                    if let Some(x) = conv.list.items.get_mut(i) {
                        x.learned = false;
                    }
                    self.foot = format!("『{cur}』の学習を削除しました");
                } else {
                    self.foot = "学習語ではありません".into();
                }
            }
            Op::Tab(_) | Op::Row(_) | Op::Home | Op::End | Op::Insert(_) | Op::Other => {}
        }
    }

    /// 数字キーで選んだ行に決める。
    fn accept(&mut self, svc: &mut Services) {
        let Some(conv) = self.conv.as_ref() else { return };
        match conv.selected_kind() {
            CandKind::Folder => {
                self.open_folder();
            }
            CandKind::CloseFolder => {
                self.close_folder();
            }
            CandKind::Header | CandKind::Rewrite => {}
            CandKind::Normal => {
                if !self.choose_heard(svc) {
                    self.pick(svc);
                }
            }
        }
    }

    /// この候補の順位を上げ下げして覚える (次に変換した時から効く)。
    fn rank(&mut self, d: i32, svc: &mut Services) {
        let units = self.units();
        let reading = self.selected_reading();
        let conv = self.conv.as_mut().unwrap();
        // 1段目の並びは聞こえ方で決まるので、順位は付けない
        if conv.folder.is_some() || !conv.dive.is_empty() || conv.selected_kind() != CandKind::Normal || conv.hearing() {
            return;
        }
        let (cur, used) = (conv.text.clone(), conv.used);
        let word = if d > 0 { "上げ" } else { "下げ" };
        let want = svc.hist.rank(&reading, &cur) + d;
        if want.abs() > crate::store::RANK_MAX {
            self.foot = format!("『{cur}』の順位はこれ以上{word}られません");
            return;
        }
        let level = svc.hist.set_rank(&reading, &cur, want);
        self.foot = if level == 0 {
            format!("『{cur}』の順位を標準に戻しました")
        } else {
            format!("『{cur}』の順位を{word}ました（{}）", rank_mark(level))
        };
        // 並べ直して、選んでいる語に付いていく (Mac版と同じくすぐ動かす)。上に出した文字種の形はそのまま上に置く
        let raised = conv.raised;
        let own = conv.list.items.split_off(raised.min(conv.list.items.len()));
        let own = list::apply_ranks(svc.hist, &units, own);
        conv.list.items.extend(own);
        let at = conv.list.items.iter().skip(raised).position(|c| selectable(c) && c.text == cur && c.used == used);
        conv.list.sel = snap_sel(&conv.list.items, at.map(|i| i + raised).unwrap_or(conv.list.sel));
        let page = svc.cfg.page_size.max(1);
        conv.list.top = conv.list.sel / page * page;
    }
}

/// 選んだ組を覚える。旧字体・異体字を含む語は、選んだ回数も数える (「新字体を優先する」の例外になる)
fn remember(svc: &mut Services, reading: &str, surface: &str) {
    svc.hist.record(reading, surface);
    if svc.data.has_variant(surface) {
        svc.hist.add_count(reading, surface);
    }
}

/// 学習する組 (読み, 表記)。はじめから見えていた形のまま決めた時は、前に学習した語だけを覚え直す。
fn learnable(conv: &Conv, units: &[Uc], svc: &mut Services) -> Option<(String, String)> {
    // 聞き違えた読みと正しい語の組は覚えない (かなの変換が崩れる)
    if conv.predict || once(&conv.note) || conv.text.is_empty() || !conv.said.is_empty() {
        return None;
    }
    // 一覧の上に出した形で学習するのは、語を丸ごとカタカナにした時だけ
    if conv.form() > 0 && (conv.form() != FORM_KATA || conv.clauses.len() > 1) {
        return None;
    }
    let reading: String = units.iter().take(conv.used).map(|u| u.ch).collect();
    if reading.is_empty() || reading == conv.text {
        return None;
    }
    let shown = conv.clause_at(conv.used).or((conv.aligned && conv.used >= conv.n).then_some(conv.clauses.len()));
    let same = shown.map(|i| surfaces(&conv.clauses[..i]) == conv.text).unwrap_or(false);
    if same && !svc.hist.get(&reading).iter().any(|s| *s == conv.text) {
        return None;
    }
    Some((reading, conv.text.clone()))
}

/// 打ったキーと読み (英字の打ち分け・打ち間違いの直し用)。
pub(super) fn typed_of(units: &[Uc]) -> Option<Typed> {
    let mut keys = String::new();
    let mut ends = Vec::with_capacity(units.len());
    for u in units {
        keys.push_str(&u.keys);
        ends.push(keys.chars().count() as i32);
    }
    // かな入力ではキーが仮名なので渡さない
    if keys.is_empty() || !keys.is_ascii() {
        return None;
    }
    Some(Typed { keys, ends, all: units.iter().map(|u| u.ch).collect() })
}
