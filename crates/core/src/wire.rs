//! 常駐の本体 (tuinazookey-host.exe) とアプリの中のDLLがやりとりする形。
//!
//! 1通 = 長さ (u32 LE) + 中身。中身は先頭1バイトが種類で、あとは下のWriterで詰めた値。
//! 依存を増やさないため、決まった型だけを手で詰める。

use crate::compose::{Cand, CandKind, CandView, Key, ListKind, Mods, Span, SpanKind, View};

/// やりとりの版。DLLと本体で違えば、DLLは自分の中で変換する (古い本体が残っていても壊れない)。
///
/// 形を変える時はPROTOを上げ、本体は配布した版の形でも返せるままにする (SPOKENに残し、書く側をprotoで分ける)。
/// 更新の後も開いたままのアプリは、前の版のDLLで話し続ける。shunti IMEの3ea5254と同じ考え方。
pub const PROTO: u32 = 8;
/// 本体が話せる版。4は0.2.2〜0.2.4、7は0.2.5 (5と6は配布していない)。
pub const SPOKEN: [u32; 3] = [4, 7, PROTO];

/// DLLの版に合わせて本体が話す版。話せなければ本体の版を返し、DLLはそれを見てあきらめる。
pub fn agree(dll: u32) -> u32 {
    SPOKEN.iter().rev().copied().find(|v| *v <= dll).unwrap_or(PROTO)
}

#[derive(Default)]
pub struct Writer(pub Vec<u8>);

impl Writer {
    pub fn u8(&mut self, v: u8) -> &mut Self {
        self.0.push(v);
        self
    }
    pub fn u32(&mut self, v: u32) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    pub fn i32(&mut self, v: i32) -> &mut Self {
        self.u32(v as u32)
    }
    pub fn bool(&mut self, v: bool) -> &mut Self {
        self.u8(v as u8)
    }
    pub fn str(&mut self, s: &str) -> &mut Self {
        self.u32(s.len() as u32);
        self.0.extend_from_slice(s.as_bytes());
        self
    }
    pub fn opt_str(&mut self, s: Option<&str>) -> &mut Self {
        match s {
            Some(s) => self.u8(1).str(s),
            None => self.u8(0),
        }
    }
    pub fn key(&mut self, k: Key) -> &mut Self {
        let (tag, v) = match k {
            Key::Char(c) => (0, c as u32),
            Key::Space => (1, 0),
            Key::Enter => (2, 0),
            Key::Backspace => (3, 0),
            Key::Delete => (4, 0),
            Key::Escape => (5, 0),
            Key::Left => (6, 0),
            Key::Right => (7, 0),
            Key::Up => (8, 0),
            Key::Down => (9, 0),
            Key::Home => (10, 0),
            Key::End => (11, 0),
            Key::PageUp => (12, 0),
            Key::PageDown => (13, 0),
            Key::Tab => (14, 0),
            Key::F(n) => (15, n as u32),
            Key::Row(i) => (16, i as u32),
        };
        self.u8(tag).u32(v)
    }
    pub fn mods(&mut self, m: Mods) -> &mut Self {
        self.u8(m.shift as u8 | (m.ctrl as u8) << 1)
    }
    fn cand(&mut self, c: &Cand, proto: u32) -> &mut Self {
        self.str(&c.text).str(&c.note).bool(c.learned).i32(c.rank);
        let kind = match c.kind {
            CandKind::Normal => 0,
            CandKind::Header => 1,
            CandKind::Folder => 2,
            CandKind::CloseFolder => 3,
            // 4までのDLLはこの種類を知らないので、普通の候補として渡す
            CandKind::Rewrite if proto < 7 => 0,
            CandKind::Rewrite => 4,
        };
        self.u8(kind);
        if proto >= 7 {
            self.str(&c.fixed);
        }
        self.u32(c.children.len() as u32);
        for ch in &c.children {
            self.cand(ch, proto);
        }
        self
    }
    pub fn view(&mut self, v: &View, proto: u32) -> &mut Self {
        self.str(&v.text).u32(v.spans.len() as u32);
        for s in &v.spans {
            let k = match s.kind {
                SpanKind::Input => 0,
                SpanKind::Converted => 1,
                SpanKind::Focus => 2,
            };
            self.u32(s.start as u32).u32(s.len as u32).u8(k);
        }
        self.u32(v.caret as u32);
        match &v.cands {
            Some(c) => {
                self.u8(1).u32(c.items.len() as u32);
                for it in &c.items {
                    self.cand(it, proto);
                }
                self.u32(c.sel as u32).u32(c.top as u32).u32(c.page_size as u32).str(&c.title).str(&c.foot).bool(c.grouped);
                if proto >= 7 {
                    self.u8(match c.kind {
                        ListKind::Convert => 0,
                        ListKind::Predict => 1,
                        ListKind::Tools => 2,
                        ListKind::Heard => 3,
                    });
                }
            }
            None => {
                self.u8(0);
            }
        }
        self.u32(v.anchor as u32).str(&v.reading).str(&v.romaji).u32(v.strokes as u32);
        if proto >= 7 {
            self.u32(v.pred.len() as u32);
            for p in &v.pred {
                self.str(p);
            }
        }
        match &v.fix {
            None => self.u8(0),
            Some(f) => {
                self.u8(1).str(&f.typed).str(&f.was).str(&f.now).u32(f.marks.len() as u32);
                for &(a, b) in &f.marks {
                    self.u32(a as u32).u32(b as u32);
                }
                self.str(&f.keys).str(&f.fixed_keys);
                for m in [&f.key_marks, &f.fixed_key_marks] {
                    self.u32(m.len() as u32);
                    for &(a, b) in m.iter() {
                        self.u32(a as u32).u32(b as u32);
                    }
                }
                self
            }
        }
    }
}

pub struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    pub fn new(b: &'a [u8]) -> Reader<'a> {
        Reader { b, at: 0 }
    }
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.b.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(s)
    }
    pub fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|s| s[0])
    }
    pub fn u32(&mut self) -> Option<u32> {
        self.take(4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }
    pub fn i32(&mut self) -> Option<i32> {
        self.u32().map(|v| v as i32)
    }
    pub fn bool(&mut self) -> Option<bool> {
        self.u8().map(|v| v != 0)
    }
    pub fn str(&mut self) -> Option<String> {
        let n = self.u32()? as usize;
        String::from_utf8(self.take(n)?.to_vec()).ok()
    }
    pub fn opt_str(&mut self) -> Option<Option<String>> {
        match self.u8()? {
            0 => Some(None),
            _ => Some(Some(self.str()?)),
        }
    }
    pub fn key(&mut self) -> Option<Key> {
        let tag = self.u8()?;
        let v = self.u32()?;
        Some(match tag {
            0 => Key::Char(char::from_u32(v)?),
            1 => Key::Space,
            2 => Key::Enter,
            3 => Key::Backspace,
            4 => Key::Delete,
            5 => Key::Escape,
            6 => Key::Left,
            7 => Key::Right,
            8 => Key::Up,
            9 => Key::Down,
            10 => Key::Home,
            11 => Key::End,
            12 => Key::PageUp,
            13 => Key::PageDown,
            14 => Key::Tab,
            15 => Key::F(v as u8),
            16 => Key::Row(v as u8),
            _ => return None,
        })
    }
    pub fn mods(&mut self) -> Option<Mods> {
        let b = self.u8()?;
        Some(Mods { shift: b & 1 != 0, ctrl: b & 2 != 0 })
    }
    fn cand(&mut self) -> Option<Cand> {
        let text = self.str()?;
        let note = self.str()?;
        let learned = self.bool()?;
        let rank = self.i32()?;
        let kind = match self.u8()? {
            0 => CandKind::Normal,
            1 => CandKind::Header,
            2 => CandKind::Folder,
            3 => CandKind::CloseFolder,
            _ => CandKind::Rewrite,
        };
        let fixed = self.str()?;
        let n = self.u32()? as usize;
        let mut children = Vec::with_capacity(n.min(256));
        for _ in 0..n {
            children.push(self.cand()?);
        }
        Some(Cand { text, note, learned, rank, kind, children, used: 0, fixed })
    }
    pub fn view(&mut self) -> Option<View> {
        let text = self.str()?;
        let n = self.u32()? as usize;
        let mut spans = Vec::with_capacity(n.min(256));
        for _ in 0..n {
            let start = self.u32()? as usize;
            let len = self.u32()? as usize;
            let kind = match self.u8()? {
                0 => SpanKind::Input,
                1 => SpanKind::Converted,
                _ => SpanKind::Focus,
            };
            spans.push(Span { start, len, kind });
        }
        let caret = self.u32()? as usize;
        let cands = match self.u8()? {
            0 => None,
            _ => {
                let n = self.u32()? as usize;
                let mut items = Vec::with_capacity(n.min(4096));
                for _ in 0..n {
                    items.push(self.cand()?);
                }
                Some(CandView { items, sel: self.u32()? as usize, top: self.u32()? as usize, page_size: self.u32()? as usize, title: self.str()?, foot: self.str()?, grouped: self.bool()?, kind: match self.u8()? {
                    0 => ListKind::Convert,
                    1 => ListKind::Predict,
                    3 => ListKind::Heard,
                    _ => ListKind::Tools,
                } })
            }
        };
        let (anchor, reading, romaji, strokes) = (self.u32()? as usize, self.str()?, self.str()?, self.u32()? as usize);
        let n = self.u32()? as usize;
        let mut pred = Vec::with_capacity(n.min(64));
        for _ in 0..n {
            pred.push(self.str()?);
        }
        let fix = match self.u8()? {
            0 => None,
            _ => {
                let (typed, was, now) = (self.str()?, self.str()?, self.str()?);
                let n = self.u32()? as usize;
                let mut marks = Vec::with_capacity(n.min(64));
                for _ in 0..n {
                    marks.push((self.u32()? as usize, self.u32()? as usize));
                }
                let (keys, fixed_keys) = (self.str()?, self.str()?);
                let mut mm = Vec::new();
                for _ in 0..2 {
                    let n = self.u32()? as usize;
                    let mut v = Vec::with_capacity(n.min(64));
                    for _ in 0..n {
                        v.push((self.u32()? as usize, self.u32()? as usize));
                    }
                    mm.push(v);
                }
                let fixed_key_marks = mm.pop().unwrap_or_default();
                let key_marks = mm.pop().unwrap_or_default();
                Some(crate::compose::Fix { typed, marks, was, now, keys, key_marks, fixed_keys, fixed_key_marks })
            }
        };
        Some(View { text, spans, caret, cands, anchor, reading, romaji, strokes, fix, pred })
    }
}

/// DLL → 本体
pub mod req {
    pub const HELLO: u8 = 1;
    pub const KEY: u8 = 2;
    pub const EXTRA: u8 = 3;
    pub const RECONVERT: u8 = 4;
    pub const RESET: u8 = 5;
    // 6は使っていない (0.2.5までの音声入力の試作)
    /// 音声入力。返事は、段階 (voice::phase)・知らせ (voice::note)・聞き取っている文の後ろに、いつもの様子
    pub const VOICE: u8 = 8;
    pub const REFINE: u8 = 7;
    /// 確定した文を、未確定の文に戻す (確定の取り消し)。中身は (表記, 読み) の並び
    pub const RESTORE: u8 = 9;
}

/// 音声入力のやりとりの値。
pub mod voice {
    /// 頼み
    pub mod op {
        /// 聞き取りを始める
        pub const START: u8 = 1;
        /// 様子を聞く。聞き取り終わっていれば、本体が文を未確定の文に入れる
        pub const POLL: u8 = 2;
        /// 録音を終えて、最後まで聞き取る
        pub const STOP: u8 = 3;
        /// 聞き取った文を捨てる
        pub const CANCEL: u8 = 4;
        /// 待たずに、ここまでに聞き取った文を未確定の文に入れる
        pub const TAKE: u8 = 5;
        /// 直前に聞き取った文を、もう一度未確定の文に入れる
        pub const RECALL: u8 = 6;
    }
    /// 段階
    pub mod phase {
        pub const IDLE: u8 = 0;
        pub const STARTING: u8 = 1;
        pub const LISTENING: u8 = 2;
        pub const FINISHING: u8 = 3;
    }
    /// 知らせ
    pub mod note {
        pub const NONE: u8 = 0;
        /// 文を未確定の文に入れた
        pub const PUT: u8 = 1;
        /// 聞き取れた文が無かった
        pub const NOTHING: u8 = 2;
        /// 初めて使う時の用意をしている
        pub const PREPARING: u8 = 3;
        pub const NO_MIC: u8 = 4;
        pub const DENIED: u8 = 5;
        pub const NO_ENGINE: u8 = 6;
    }
}

/// 本体の返事: 操作の後のComposerの様子。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    /// 操作の返り値 (key・extra)
    pub ret: bool,
    pub commit: Option<String>,
    pub last_reading: String,
    pub empty: bool,
    pub converting: bool,
    /// zenz の選び直し: 0 = 無し、1 = 頼みたい/待ち、2 = 終わった
    pub refine: u8,
    /// 確定の取り消しで戻した文で、続けて前の確定分まで広げられる
    pub undone: bool,
    /// 文節の削除を取り消せる
    pub uncut: bool,
    pub view: View,
}

impl State {
    /// 版protoの形で書く (protoはagreeで決めた物)。
    pub fn write(&self, w: &mut Writer, proto: u32) {
        w.bool(self.ret).opt_str(self.commit.as_deref()).str(&self.last_reading).bool(self.empty).bool(self.converting);
        if proto >= 7 {
            w.u8(self.refine);
        }
        if proto >= 8 {
            w.bool(self.undone).bool(self.uncut);
        }
        w.view(&self.view, proto);
    }
    pub fn read(r: &mut Reader) -> Option<State> {
        Some(State { ret: r.bool()?, commit: r.opt_str()?, last_reading: r.str()?, empty: r.bool()?, converting: r.bool()?, refine: r.u8()?, undone: r.bool()?, uncut: r.bool()?, view: r.view()? })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let v = View {
            text: "今日は".into(),
            spans: vec![Span { start: 0, len: 2, kind: SpanKind::Focus }],
            caret: 3,
            cands: Some(CandView { items: vec![Cand { text: "今日".into(), note: "学習".into(), learned: true, rank: -1, fixed: "きょう".into(), ..Cand::default() }, Cand { kind: CandKind::Rewrite, ..Cand::default() }], sel: 0, top: 0, page_size: 9, title: "t".into(), foot: "f".into(), grouped: false, kind: ListKind::Predict }),
            anchor: 1,
            reading: "きょうは".into(),
            romaji: "kyouha".into(),
            strokes: 6,
            fix: Some(crate::compose::Fix { typed: "きょうわ".into(), marks: vec![(3, 4)], was: "今日わ".into(), now: "今日は".into(), keys: "kyouwa".into(), key_marks: vec![(4, 5)], fixed_keys: "kyouha".into(), fixed_key_marks: vec![(4, 5)] }),
            pred: vec!["今日の".into(), "京都".into()],
        };
        let s = State { ret: true, commit: Some("確定".into()), last_reading: "かくてい".into(), empty: false, converting: true, refine: 2, undone: true, uncut: false, view: v };
        let mut w = Writer::default();
        s.write(&mut w, PROTO);
        w.key(Key::F(7)).key(Key::Row(2)).key(Key::Char('あ')).mods(Mods { shift: true, ctrl: false });
        let mut r = Reader::new(&w.0);
        assert_eq!(State::read(&mut r), Some(s));
        assert_eq!(r.key(), Some(Key::F(7)));
        assert_eq!(r.key(), Some(Key::Row(2)));
        assert_eq!(r.key(), Some(Key::Char('あ')));
        assert_eq!(r.mods(), Some(Mods { shift: true, ctrl: false }));
        assert_eq!(r.u8(), None);
    }

    #[test]
    fn agrees_on_a_released_proto() {
        assert_eq!([4, 7, 8, 9].map(agree), [4, 7, 8, 8]);
        // 配布していない5・6と、古すぎる2は、DLLの版と違う番号が返るのでDLLがあきらめる
        assert_eq!([2, 5, 6].map(agree), [8, 4, 4]);
    }

    /// 0.2.4の読み方 (v0.2.4-winのwire.rsと同じ順) で、版4の返事が最後まで読める。
    #[test]
    fn proto4_is_what_0_2_4_reads() {
        fn cand(r: &mut Reader) -> Option<(String, u8, usize)> {
            let text = r.str()?;
            let (_note, _learned, _rank, kind) = (r.str()?, r.bool()?, r.i32()?, r.u8()?);
            let n = r.u32()? as usize;
            for _ in 0..n {
                cand(r)?;
            }
            Some((text, kind, n))
        }
        let child = Cand { text: "子".into(), fixed: "こ".into(), ..Cand::default() };
        let items = vec![Cand { text: "今日".into(), fixed: "きょう".into(), children: vec![child], ..Cand::default() }, Cand { text: "書き換え".into(), kind: CandKind::Rewrite, ..Cand::default() }];
        let v = View { text: "今日は".into(), cands: Some(CandView { items, sel: 1, top: 0, page_size: 9, title: "t".into(), foot: "f".into(), grouped: true, kind: ListKind::Predict }), anchor: 1, reading: "きょうは".into(), romaji: "kyouha".into(), strokes: 6, pred: vec!["今日の".into()], ..View::default() };
        let s = State { ret: true, commit: Some("確定".into()), last_reading: "かくてい".into(), empty: false, converting: true, refine: 1, undone: true, uncut: true, view: v };
        let mut w = Writer::default();
        s.write(&mut w, 4);
        let mut r = Reader::new(&w.0);
        assert_eq!((r.bool(), r.opt_str(), r.str(), r.bool(), r.bool()), (Some(true), Some(Some("確定".into())), Some("かくてい".into()), Some(false), Some(true)));
        assert_eq!((r.str(), r.u32(), r.u32(), r.u8(), r.u32()), (Some("今日は".into()), Some(0), Some(0), Some(1), Some(2)));
        assert_eq!(cand(&mut r), Some(("今日".into(), 0, 1)));
        assert_eq!(cand(&mut r), Some(("書き換え".into(), 0, 0)));
        assert_eq!((r.u32(), r.u32(), r.u32(), r.str(), r.str(), r.bool()), (Some(1), Some(0), Some(9), Some("t".into()), Some("f".into()), Some(true)));
        assert_eq!((r.u32(), r.str(), r.str(), r.u32()), (Some(1), Some("きょうは".into()), Some("kyouha".into()), Some(6)));
        assert_eq!((r.u8(), r.u8()), (Some(0), None));
    }
}
