//! 未確定文字列の状態と、キーごとの動き。
//!
//! TSFには依存しない。キーを受けて状態を変え、表示 (`View`) と確定した文字列を返す。
//! 変換はエンジン (`tzk_kkc::Engine`) に任せる。エンジンが無い (開けなかった) 時は、かなのまま扱う。

use crate::calc;
use crate::data::Data;
use crate::pos;
use crate::romaji::{Romaji, Table, Unit};
use crate::store::{History, UserWord};
use crate::text::{self, u16len};
use crate::typo_alts;
use tzk_kkc::{Engine, Path16, Suggest};
use tzk_zenz::{Selected, Zenz};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Space,
    Enter,
    Backspace,
    Delete,
    Escape,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    Tab,
    /// F6〜F10 (ひらがな・カタカナ・半角カタカナ・全角英数・半角英数)
    F(u8),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub shift: bool,
    pub ctrl: bool,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub live: bool,
    /// ライブ変換で、続きを打っても変換結果がかなに戻らないようにする (Mac版の設定)
    pub live_stable: bool,
    pub learn: bool,
    /// 0 = 。、 1 = ．， 2 = 。，  3 = ．、
    pub punct: u8,
    /// 矢印キーで文節の伸縮、Shift+矢印で文節の移動 (ATOK式)
    pub atok_keys: bool,
    pub page_size: usize,
    /// 再変換した文の途中で削除だけした後、打った字を挿入とみなす時間 (ミリ秒)。過ぎてから打つと全文を確定する (本家2.797、既定1.0秒)
    pub reconvert_wait_ms: u32,
    pub show_emoji: bool,
    pub show_kaomoji: bool,
    pub show_genre: bool,
    pub show_variants: bool,
    pub show_letters: bool,
    pub show_numbers: bool,
    pub show_calc: bool,
    pub show_postal: bool,
    pub show_dates: bool,
    pub predict: bool,
    /// 打ち間違いを直した候補 (もしかして)
    pub typo: bool,
    /// 変換エンジンの打ち間違いの直し。0: 使わない、1: 候補に出す、2: 変換結果を置き換える
    pub typo_fix: u8,
    /// 句読点を打った所で、そこまでを変換して確定する
    pub punct_commit: bool,
    /// 句読点での確定に「、」も使う
    pub punct_commit_comma: bool,
    /// 句読点での確定に「！」「？」も使う
    pub punct_commit_marks: bool,
    /// 句読点での確定に「…」「‥」も使う
    pub punct_commit_leaders: bool,
    /// スペースは常に半角
    pub half_space: bool,
    /// 学習した候補と予測を出さない (配信モード)
    pub hide_learned: bool,
    /// 変換の先頭に絵文字・顔文字が来たら、最初の文字の候補の後ろへ下げる
    pub demote_emoji: bool,
    /// 候補の末尾に英語 (英語変換候補を表示する)
    pub show_english: bool,
    /// 候補の末尾にシソーラス (シソーラス候補を表示する)
    pub show_synonyms: bool,
    /// 「！」「？」の後のスペース2回で確定と全角スペース
    pub space2: bool,
    /// 英字の打ち分け: ローマ字のまま打った英単語 (iPhone・GitHub) を変換に混ぜる
    pub latin: bool,
    /// キーをDvorakとして読み替えている (打ち間違いの隣のキーを物理キーで見る)
    pub dvorak: bool,
    /// 変換中の候補で、ジャンル辞書を見出し行つきにまとめ、絵文字・顔文字をフォルダにまとめる
    pub group_cands: bool,
    /// AI変換 (zenz) で候補を検証する
    pub zenz: bool,
    /// zenz が候補を評価する回数の上限
    pub zenz_limit: usize,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            live: true,
            live_stable: true,
            learn: true,
            punct: 0,
            atok_keys: false,
            page_size: 9,
            reconvert_wait_ms: 1000,
            show_emoji: true,
            show_kaomoji: true,
            show_genre: true,
            show_variants: true,
            show_letters: true,
            show_numbers: true,
            show_calc: true,
            show_postal: true,
            show_dates: true,
            predict: true,
            typo: true,
            typo_fix: 1,
            punct_commit: false,
            punct_commit_comma: false,
            punct_commit_marks: false,
            punct_commit_leaders: false,
            half_space: false,
            hide_learned: false,
            demote_emoji: true,
            show_english: false,
            show_synonyms: false,
            space2: false,
            latin: false,
            dvorak: false,
            group_cands: false,
            zenz: true,
            zenz_limit: 5,
        }
    }
}

/// キー処理に要るものをまとめて渡す。
pub struct Services<'a> {
    pub engine: Option<&'a mut Engine>,
    pub data: &'a Data,
    pub hist: &'a mut History,
    pub table: &'a Table,
    pub cfg: &'a Config,
    /// ユーザ辞書の語 (もしかして用)
    pub user: &'a [UserWord],
    /// 未確定文字列より左の文 (確定済み)
    pub left: &'a str,
    /// 未確定文字列より右の文
    pub right: &'a str,
    /// 打ったキーと、その時の読み全体 (Composerが変換の前に入れる。打ち分け・打ち間違いの直し用)
    pub typed: Option<Typed>,
    /// zenz (AI変換)。設定がオフ、モデルが無い時はNone
    pub zenz: Option<&'a mut Zenz>,
}

/// 打ったキーの並び (keys)、読みのi字目が何打目までで決まったか (ends)、読み全体 (all)。
#[derive(Clone, Default)]
pub struct Typed {
    pub keys: String,
    pub ends: Vec<i32>,
    pub all: String,
}

/// 異体字・旧字体の候補に付ける印 (Mac版と同じ文言)。
pub const VARIANT_NOTE: &str = "異体字・旧字体";
/// Ctrl+Shift+Eで足した英語の候補の印 (Mac版の「英語 · 半角」)
pub const ENGLISH_NOTE: &str = "英語 · 半角";
/// Ctrl+Shift+Aで足したシソーラスの候補の印 (Mac版は朱の字で出す)
pub const THESAURUS_NOTE: &str = "シソーラス ▶";
/// 開いた絵文字・顔文字フォルダの中で、元の候補に戻る行の文言
pub const CLOSE_FOLDER: &str = "フォルダを閉じる";

/// 候補の行の種類。見出し行は選べず、フォルダ項目は中身を開ける。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CandKind {
    #[default]
    Normal,
    /// ジャンル辞書の見出し行 (選べない行、辞書名)
    Header,
    /// 絵文字・顔文字をまとめたフォルダ項目
    Folder,
    /// 開いたフォルダの中の「フォルダを閉じる」行
    CloseFolder,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cand {
    pub text: String,
    pub note: String,
    /// 学習した語 (候補ウィンドウに「学習」の札を付け、Ctrl+Deleteで忘れられる)
    pub learned: bool,
    /// 順位の段 (Ctrl+Shift+↑↓。正で上げる)
    pub rank: i32,
    /// 行の種類
    pub kind: CandKind,
    /// フォルダ項目の中身 (kind が Folder の時だけ使う)
    pub children: Vec<Cand>,
}

impl Cand {
    fn plain(t: impl Into<String>) -> Cand {
        Cand { text: t.into(), note: String::new(), learned: false, rank: 0, kind: CandKind::Normal, children: Vec::new() }
    }
    fn with(t: impl Into<String>, note: impl Into<String>) -> Cand {
        Cand { text: t.into(), note: note.into(), learned: false, rank: 0, kind: CandKind::Normal, children: Vec::new() }
    }
    fn special(t: impl Into<String>, kind: CandKind) -> Cand {
        Cand { text: t.into(), note: String::new(), learned: false, rank: 0, kind, children: Vec::new() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpanKind {
    /// 打っている途中 (点線の下線)
    Input,
    /// 変換した文節 (細い下線)
    Converted,
    /// いま選んでいる文節 (太い下線・色)
    Focus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub len: usize,
    pub kind: SpanKind,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CandView {
    pub items: Vec<Cand>,
    pub sel: usize,
    /// 見えている先頭の行
    pub top: usize,
    pub page_size: usize,
    /// 候補ウィンドウの見出し (予測・文節の読み など)
    pub title: String,
    /// 下の帯に出す知らせ (順位を変えた時など。空なら案内)
    pub foot: String,
    /// 辞書名の見出し・絵文字フォルダ・注釈のチップを出す (設定group_candsの変換中の候補)
    pub grouped: bool,
}

impl CandView {
    /// 先頭から数えて k 番目 (0始まり) の選べる候補の、items の中の位置。
    pub fn digit_item(&self, k: usize) -> Option<usize> {
        digit_item(&self.items, self.top, self.page_size.max(1), k)
    }

    /// items の i 番目が、先頭から数えて何番目 (0始まり) の選べる候補か。
    pub fn row_number(&self, i: usize) -> Option<usize> {
        row_number(&self.items, self.top, self.page_size.max(1), i)
    }
}

/// 見出し行以外は選べる。
fn selectable(c: &Cand) -> bool {
    c.kind != CandKind::Header
}

/// 見えている頁の中で、先頭から数えて k 番目 (0始まり) の選べる候補の位置。
fn digit_item(items: &[Cand], top: usize, page: usize, k: usize) -> Option<usize> {
    let end = top.checked_add(page)?.min(items.len());
    if top >= end {
        return None;
    }
    items[top..end].iter().enumerate().filter(|(_, c)| selectable(c)).nth(k).map(|(n, _)| top + n)
}

/// items の i 番目が、見えている頁の中で先頭から数えて何番目 (0始まり) の選べる候補か。
fn row_number(items: &[Cand], top: usize, page: usize, i: usize) -> Option<usize> {
    let end = top.checked_add(page)?.min(items.len());
    if i < top || i >= end || !selectable(items.get(i)?) {
        return None;
    }
    Some(items[top..i].iter().filter(|c| selectable(c)).count())
}

/// 選べる次の行へ動かす (見出し行は飛ばす)。dir は +1 か -1。
fn move_sel(items: &[Cand], from: usize, dir: isize) -> usize {
    let n = items.len();
    if n == 0 {
        return from;
    }
    for k in 1..=n {
        let i = (from as isize + dir * k as isize).rem_euclid(n as isize) as usize;
        if selectable(&items[i]) {
            return i;
        }
    }
    from
}

/// いま選んでいるのが見出し行なら、そのまま次の選べる行へずらす。
fn snap_sel(items: &[Cand], sel: usize) -> usize {
    if items.get(sel).map(selectable).unwrap_or(true) {
        sel
    } else {
        move_sel(items, sel, 1)
    }
}

/// 表示する未確定文字列。位置はUTF-16。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    pub text: String,
    pub spans: Vec<Span>,
    pub caret: usize,
    pub cands: Option<CandView>,
    /// 候補ウィンドウを、いま選んでいる文節の先頭 (UTF-16) に合わせる
    pub anchor: usize,
    /// 打ちかけの読み (巻物などに出す)
    pub reading: String,
    /// 打った英字 (ローマ字)
    pub romaji: String,
    /// この入力で押したキーの数
    pub strokes: usize,
    /// 打ち間違いを「置換」で直してライブ変換に出している時の中身 (巻物に出す)
    pub fix: Option<Fix>,
}

/// 「置換」で直した所。typed は打ったままの読み、marks は直した字の範囲 (typed の字の位置)、
/// was は直さなかった時の変換、now は直した変換
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fix {
    pub typed: String,
    pub marks: Vec<(usize, usize)>,
    pub was: String,
    pub now: String,
    /// 打ったキーと、打ち間違えたキーの範囲 (キーの位置)。直したキーの並びが分からなければ fixed_keys は空
    pub keys: String,
    pub key_marks: Vec<(usize, usize)>,
    pub fixed_keys: String,
    pub fixed_key_marks: Vec<(usize, usize)>,
}

#[derive(Clone, Debug)]
struct Clause {
    reading: String,
    surface: String,
    cands: Option<Vec<Cand>>,
    sel: usize,
    /// 候補ウィンドウに見えている先頭 (Mac版と同じく、選んだ行が見えるように1行ずつずらす)
    top: usize,
    /// フォルダを開いている時に、閉じる前の候補と選択位置
    folder: Option<FolderSaved>,
}

#[derive(Clone, Debug)]
struct FolderSaved {
    items: Vec<Cand>,
    sel: usize,
    top: usize,
}

#[derive(Clone, Debug)]
struct Fork {
    /// まとめる文節の範囲 [lo, hi)
    lo: usize,
    hi: usize,
    /// まとめた時の表記
    text: String,
    prob: f32,
}

#[derive(Clone, Debug)]
struct Conv {
    clauses: Vec<Clause>,
    focus: usize,
    list_open: bool,
    /// 予測の一覧 (Tab) のときはtrue。確定しても学習しない
    predict: bool,
    /// 読み全体の別表記 (区切りの違う候補)。文節が2つ以上に割れた時、文節0の候補に混ぜる
    whole: Vec<String>,
    /// その時の読み全体
    whole_reading: String,
    /// 文節の境界をまたぐ別の経路 (fork)。lo の文節の候補に混ぜ、選ぶと lo..hi をまとめる
    forks: Vec<Fork>,
    /// fork でまとめる前の状態 (Shift+←→ で元に戻す)
    merge_backup: Option<MergeBackup>,
    /// シソーラスで潜る前の候補 (文節の番号・候補・選んでいた位置)。Escで1段ずつ戻る
    dive: Vec<(usize, Vec<Cand>, usize)>,
}

#[derive(Clone, Debug)]
struct MergeBackup {
    clauses: Vec<Clause>,
    whole: Vec<String>,
    forks: Vec<Fork>,
    whole_reading: String,
}

#[derive(Default)]
pub struct Composer {
    head: Romaji,
    /// カーソルより後ろの読み (入力中にカーソルを戻した時)
    tail: Vec<Unit>,
    live: Option<String>,
    /// live を「置換」で直した時の中身 (live と now が同じ間だけ見せる)
    live_fix: Option<Fix>,
    /// liveを作った時の読み (ライブ変換の安定化に使う)
    live_kana: String,
    /// liveの語の区切り (読み, 表記)。長く打った時に前の方を変換し直さずに使い回す
    live_segs: Vec<(String, String)>,
    /// live_segsを作った時の左の文脈
    live_left: String,
    /// live が打ちかけの字まで含む (英単語のカタカナ語)
    live_whole: bool,
    /// 候補ウィンドウの下の帯に出す知らせ (次のキーで消す)
    foot: String,
    conv: Option<Conv>,
    commit: Option<String>,
    /// 確定した文の読み (再変換に使う)
    commit_reading: String,
    /// F6〜F10を続けて押した回数 (英字の大小を巡回する)
    fcycle: (u8, usize),
    /// この入力で打った英字 (巻物にローマ字として出す)
    typed: String,
    /// この入力で押したキーの数 (巻物の「打鍵」)
    strokes: usize,
    /// 再変換した文を編集している時の状態 (本家2.797の再変換の動き)
    reconv: Option<ReconvEdit>,
    /// ライブ変換の zenz の結果 (読み, 左の文脈, 右の文脈, 表記, 語の区切り)
    zenz_live: Option<(String, String, String, String, Vec<(String, String)>)>,
}

/// 再変換した文の上での直前の操作。
#[derive(Clone, Copy, Debug, PartialEq)]
enum ReconvEdit {
    /// 変換し直した直後 (候補を選んでいる)
    Fresh,
    /// 矢印・修飾キーで動いた後。打った字は文中に挿入する
    Moved,
    /// 削除だけした後。待ち時間の内なら挿入、過ぎたら全文を確定して次の文へ
    Deleted(std::time::Instant),
}

fn push_unique(v: &mut Vec<Cand>, c: Cand) {
    if c.text.is_empty() {
        return;
    }
    if let Some(e) = v.iter_mut().find(|x| x.text == c.text) {
        if e.note.is_empty() && !c.note.is_empty() {
            e.note = c.note;
        }
        return;
    }
    v.push(c);
}

impl Composer {
    pub fn new() -> Composer {
        Composer::default()
    }

    pub fn is_empty(&self) -> bool {
        self.head.is_empty() && self.tail.is_empty() && self.conv.is_none()
    }

    pub fn is_converting(&self) -> bool {
        self.conv.is_some()
    }

    /// 確定した文字列を取り出す (キー処理の後に呼ぶ)。
    pub fn take_commit(&mut self) -> Option<String> {
        self.commit.take()
    }

    /// 最後に確定した文の読み。
    pub fn last_reading(&self) -> &str {
        &self.commit_reading
    }

    /// 読みを入れる (再変換)。打ったキーは無いものとして扱う。
    pub fn set_reading(&mut self, reading: &str) {
        self.reset();
        for ch in reading.chars() {
            self.head.units.push(Unit::new(ch, 0));
        }
    }

    /// 読みを入れて、すぐに変換する (再変換)。
    pub fn reconvert(&mut self, reading: &str, svc: &mut Services) {
        self.set_reading(reading);
        self.start_convert(svc);
        if self.conv.is_some() {
            self.reconv = Some(ReconvEdit::Fresh);
        }
    }

    /// 読み変換を通さず、そのままの表記を未確定の文として入れる (音声入力など)。
    pub fn insert_text(&mut self, text: &str, svc: &mut Services) {
        if text.is_empty() {
            return;
        }
        if self.conv.is_some() {
            self.reset();
        }
        self.head.flush(svc.table);
        self.live = None;
        self.live_kana.clear();
        self.live_segs.clear();
        self.live_fix = None;
        self.live_whole = false;
        self.head.keys.clear();
        for ch in text.chars() {
            self.head.units.push(Unit::new(ch, 0));
        }
        self.typed.clear();
    }

    pub fn reset(&mut self) {
        let r = std::mem::take(&mut self.commit_reading);
        *self = Composer::default();
        self.commit_reading = r;
    }

    /// いま打っている読みの字数 (計測用)。
    pub fn last_reading_len(&self) -> usize {
        self.reading().chars().count()
    }

    fn reading(&self) -> String {
        let mut s = self.head.kana();
        s.extend(self.tail.iter().map(|u| u.ch));
        s
    }

    /// 打ったキー (エンジンの英字の打ち分け用)。カーソルを動かした後は使わない。
    fn keys(&self) -> Option<(String, Vec<i32>)> {
        // かな入力ではキーが仮名なので渡さない (英字のまま打った語の候補はローマ字の時だけ)
        if self.tail.is_empty() && self.head.pending.is_empty() && !self.head.keys.is_empty() && self.head.keys.is_ascii() {
            Some((self.head.keys.clone(), self.head.span_ends()))
        } else {
            None
        }
    }

    // ---------------------------------------------------------------- 表示

    pub fn view(&self, cfg: &Config) -> View {
        let mut v = self.view_inner(cfg);
        if !self.is_empty() {
            v.romaji = self.typed.clone();
            v.strokes = self.strokes;
            if self.conv.is_none() && self.tail.is_empty() {
                v.fix = self.live_fix.clone().filter(|f| self.live.as_deref() == Some(f.now.as_str()));
            }
        }
        v
    }

    fn view_inner(&self, cfg: &Config) -> View {
        if let Some(c) = &self.conv {
            let mut v = View::default();
            let mut at = 0;
            for (i, cl) in c.clauses.iter().enumerate() {
                let s = selected_text(cl);
                let len = u16len(&s);
                if i == c.focus {
                    v.anchor = at;
                }
                v.spans.push(Span {
                    start: at,
                    len,
                    kind: if i == c.focus && c.clauses.len() > 1 { SpanKind::Focus } else { SpanKind::Converted },
                });
                if c.clauses.len() == 1 {
                    v.spans[0].kind = SpanKind::Focus;
                }
                v.text.push_str(&s);
                at += len;
                v.reading.push_str(&cl.reading);
            }
            v.caret = at;
            if c.list_open {
                let cl = &c.clauses[c.focus];
                if let Some(items) = &cl.cands {
                    v.cands = Some(CandView {
                        items: items.clone(),
                        sel: cl.sel,
                        top: cl.top,
                        page_size: cfg.page_size.max(1),
                        title: if c.predict { "予測".into() } else { cl.reading.clone() },
                        foot: self.foot.clone(),
                        grouped: cfg.group_cands && !c.predict,
                    });
                }
            }
            return v;
        }
        let head = self.head.kana();
        let tail: String = self.tail.iter().map(|u| u.ch).collect();
        let mut v = View::default();
        if let (Some(live), true) = (&self.live, self.tail.is_empty()) {
            v.text = if self.live_whole { live.clone() } else { format!("{}{}", live, self.head.shown_pending()) };
        } else {
            v.text = format!("{}{}{}", head, self.head.shown_pending(), tail);
        }
        v.caret = u16len(&v.text) - u16len(&tail);
        v.spans.push(Span { start: 0, len: u16len(&v.text), kind: SpanKind::Input });
        v.reading = format!("{}{}{}", head, self.head.shown_pending(), tail);
        v
    }

    // ---------------------------------------------------------------- キー

    /// キーを処理する。使わないキーならfalse (アプリに渡す)。
    pub fn key(&mut self, key: Key, m: Mods, svc: &mut Services) -> bool {
        self.foot.clear();
        if self.is_empty() {
            self.reconv = None;
        }
        // 巻物に出すローマ字と打鍵の数 (新しい入力の始まりで数え直す)
        if self.is_empty() {
            self.typed.clear();
            self.strokes = 0;
        }
        self.strokes += 1;
        if let Key::Char(c) = key {
            if !m.ctrl && c.is_ascii_graphic() {
                self.typed.push(c);
            }
        }
        if let Some(e) = svc.engine.as_deref_mut() {
            // 打ち間違いの直しは「もしかして」の印を付けて出す (提案の口から受けて候補に戻す)。
            // エンジンの誤字訂正は、候補の一覧を作る時だけ入れる (clause_cands_raw)。
            e.set_suggest(true);
        }
        if self.reconv.is_some() {
            if let Some(r) = self.reconv_key(key, m, svc) {
                if self.is_empty() {
                    self.reconv = None;
                }
                return r;
            }
        }
        if self.conv.is_some() {
            let r = self.key_conv(key, m, svc);
            self.follow(svc.cfg.page_size.max(1));
            return r;
        }
        if self.is_empty() {
            return match key {
                Key::Char(c) if !m.ctrl => {
                    self.type_char(c, m.shift, svc);
                    true
                }
                // 日本語入力の時のスペースは全角 (Shiftで半角)。「常に半角」の設定なら逆
                Key::Space if !m.ctrl => {
                    if svc.cfg.half_space != m.shift {
                        return false;
                    }
                    self.commit = Some("\u{3000}".into());
                    self.commit_reading.clear();
                    true
                }
                _ => false,
            };
        }
        self.key_input(key, m, svc)
    }

    fn type_char(&mut self, c: char, shift: bool, svc: &mut Services) {
        // Shift+英字は大文字の英字をそのまま入れる (Mac版と同じ)
        if shift && c.is_ascii_alphabetic() {
            if svc.table.mac_exact() {
                // 打ちかけを確定せず、Mac版と同じく大文字を表に通す (続く英字はそのまま入る)
                self.head.push(svc.table, c.to_ascii_uppercase());
            } else {
                self.head.flush(svc.table);
                self.head.push_literal(c.to_ascii_uppercase());
            }
            self.update_live(svc);
            return;
        }
        self.head.push_styled(svc.table, c, svc.cfg.punct);
        self.update_live(svc);
        if self.tail.is_empty() && self.head.shown_pending().is_empty() && self.punct_ends(svc.cfg) {
            // 句読点での確定: そこまでを変換して確定する (ライブ変換の時はいま見えている形)
            let reading = self.reading();
            let out = match self.live.take() {
                Some(l) => l,
                None => {
                    let left = svc.left.to_string();
                    let clauses = split_clauses(svc, left, &reading, self.keys(), true);
                    surfaces(&clauses)
                }
            };
            self.reset();
            self.commit = Some(out);
            self.commit_reading = reading;
        }
    }

    /// 打った字が、句読点での確定の区切りか。
    fn punct_ends(&self, cfg: &Config) -> bool {
        if !cfg.punct_commit || self.head.units.len() < 2 {
            return false;
        }
        let Some(last) = self.head.units.last().map(|u| u.ch) else { return false };
        matches!(last, '。' | '．')
            || (cfg.punct_commit_comma && matches!(last, '、' | '，'))
            || (cfg.punct_commit_marks && matches!(last, '！' | '？' | '!' | '?'))
            || (cfg.punct_commit_leaders && matches!(last, '…' | '‥'))
    }

    fn update_live(&mut self, svc: &mut Services) {
        let prev = self.live.take().map(|t| (t, std::mem::take(&mut self.live_kana)));
        // 再変換した文を表記のまま直している間は、ライブ変換で書き換えない
        if matches!(self.reconv, Some(ReconvEdit::Moved | ReconvEdit::Deleted(_))) {
            return;
        }
        if !svc.cfg.live || !self.tail.is_empty() {
            return;
        }
        let kana = self.head.kana();
        if kana.is_empty() {
            return;
        }
        // 英単語のつもりで打って読み切れなかった時 (top → とp) は、そのカタカナ語にする (本家2.797のtop→トップ)
        self.live_whole = false;
        let shown = format!("{kana}{}", self.head.shown_pending());
        if let Some(k) = english_katakana(svc.data, &self.head.keys, &shown) {
            self.live = Some(k);
            self.live_kana = kana;
            self.live_segs.clear();
            // カタカナ語が打ちかけの字まで含むので、表示で打ちかけの字を足さない
            self.live_whole = true;
            return;
        }
        // 安定化: 打ちかけのローマ字が増えただけなら、前の変換結果に打ちかけの字を足して見せる
        if svc.cfg.live_stable {
            if let Some((pt, pk)) = &prev {
                if let Some(rest) = kana.strip_prefix(pk.as_str()) {
                    if !rest.is_empty() && rest.is_ascii() {
                        self.live = Some(format!("{pt}{rest}"));
                        // 表示は「前の結果 + 増えた字」だが、対応する読みは今の全部に進める。
                        // 前の読みのままにすると、次の字で同じ部分をもう一度足して二重になる。
                        self.live_kana = kana;
                        return;
                    }
                }
            }
        }
        let full_typed = self.keys_for_live().map(|(keys, ends)| Typed { keys, ends, all: kana.clone() });
        if svc.engine.is_some() && live_keep() == 0 {
            calibrate(svc);
        }
        // 長く打つほど1打ごとに読み全体を変換し直して重くなる (130字で1打50ms)。shunti IMEと同じく、前の結果の語のうち
        // 末尾から keep 字より前の分と、句読点までの分は使い回し、後ろだけを変換し直す (使い回した表記を左の文脈にして)。
        // スペースで変換する時は全体を変換するので、変換の結果は変わらない
        let (pre_n, pre_s, pre_segs) = self.reusable_prefix(&kana, svc.left);
        let tail: String = kana.chars().skip(pre_n).collect();
        let key_off = match (&full_typed, pre_n) {
            (Some(t), n) if n > 0 && t.ends.len() == kana.chars().count() => t.ends[n - 1] as usize,
            _ => 0,
        };
        svc.typed = match &full_typed {
            Some(t) if pre_n == 0 => Some(t.clone()),
            Some(t) if key_off > 0 => Some(Typed {
                keys: t.keys.chars().skip(key_off).collect(),
                ends: t.ends[pre_n..].iter().map(|e| e - key_off as i32).collect(),
                all: tail.clone(),
            }),
            _ => None,
        };
        let left_own = format!("{}{}", svc.left, pre_s);
        let left = left_own.as_str();
        let kana_full = kana;
        let kana = tail;
        // 打ち間違いの直しを「置換」にした時は、ライブ変換の結果も直した形にする
        let fix = svc.cfg.typo_fix == 2;
        prime_svc(svc, &kana, fix);
        let Some(e) = svc.engine.as_deref_mut() else { return };
        if !svc.right.is_empty() {
            e.set_right_ctx(svc.right);
        }
        if fix {
            e.set_typo(true, 0.0);
        }
        let top = e.convert(left, &kana, 1).into_iter().next();
        let sugg = e.last_suggest();
        let top_segs = e.last_segments();
        let mut segs = pre_segs.clone();
        if let Some(t) = &top {
            segs.extend(split_segments(&kana, t, &top_segs));
        }
        let spans = if fix { e.typo_spans() } else { Vec::new() };
        if fix {
            e.set_typo(false, 0.0);
        }
        let mut top = top;
        self.live_fix = None;
        if let (Some(t), false) = (&top, spans.is_empty()) {
            // 直さなかった時の変換と違う時だけ、直したと見せる
            let was = e.convert(left, &kana, 1).into_iter().next().unwrap_or_default();
            let was_segs = e.last_segments();
            if was != *t && typo_spans_are_words(svc.data, svc.user, e, &kana, &spans) {
                // 打った読みの区間が辞書の語なら、直さずに打った読みの変換にする
                top = if was.is_empty() { None } else { Some(was) };
                segs = pre_segs.clone();
                if let Some(t) = &top {
                    segs.extend(split_segments(&kana, t, &was_segs));
                }
            } else if was != *t {
                let k16: Vec<u16> = kana.encode_utf16().collect();
                let ci = |u: usize| String::from_utf16_lossy(&k16[..u.min(k16.len())]).chars().count();
                let marks = spans.iter().map(|&(a, b)| (ci(a), ci(b))).filter(|(a, b)| b > a).collect();
                let mut fx = Fix { typed: kana.clone(), marks, was, now: t.clone(), ..Default::default() };
                // どのキーをどう直したか: 直した区間だけを変える打ち直しのうち、変換すると同じ形になるもの
                if let (Some(ty), Some(&(a, b))) = (svc.typed.as_ref(), fx.marks.first()) {
                    let all = crate::typo_alts::key_fixes(svc.table, &ty.keys, svc.cfg.dvorak, a, b);
                    // 読みが直した語そのもの (かなの語) なら変換せずに決める。無ければ、前の方の打ち直しだけ変換して照らす
                    let hira = crate::text::to_hiragana(t);
                    let exact: Vec<_> = all.iter().filter(|k| k.reading == hira).cloned().collect();
                    let pick = if !exact.is_empty() { exact } else { all.into_iter().take(24).collect() };
                    let fix_t0 = std::time::Instant::now();
                    for kf in pick {
                        // 印のためだけに変換を何十回もしない (32字の読みで1回12ms、24回で300ms近く打鍵が止まった)
                        if kf.reading != hira && fix_t0.elapsed().as_millis() > FIX_BUDGET_MS {
                            break;
                        }
                        if kf.reading == hira || e.convert(left, &kf.reading, 1).into_iter().next().as_deref() == Some(t.as_str()) {
                            fx.keys = ty.keys.clone();
                            fx.key_marks = kf.typed_marks;
                            fx.fixed_keys = kf.keys;
                            fx.fixed_key_marks = kf.fixed_marks;
                            // 読みで違う字だけを印にする (エンジンは直した語全体を返す)。字が抜けた時は、抜けた所の次の字に
                            let (x, y): (Vec<char>, Vec<char>) = (kana.chars().collect(), kf.reading.chars().collect());
                            let mut p = 0;
                            while p < x.len() && p < y.len() && x[p] == y[p] {
                                p += 1;
                            }
                            let mut q = 0;
                            while q < x.len() - p && q < y.len() - p && x[x.len() - 1 - q] == y[y.len() - 1 - q] {
                                q += 1;
                            }
                            let end = (x.len() - q).max(p + 1).min(x.len());
                            if end > p {
                                fx.marks = vec![(p, end)];
                            }
                            break;
                        }
                    }
                }
                // 使い回した前の方の分を足して、読み全体の位置にそろえる
                if pre_n > 0 {
                    let sh = |v: &mut Vec<(usize, usize)>, d: usize| v.iter_mut().for_each(|m| *m = (m.0 + d, m.1 + d));
                    sh(&mut fx.marks, pre_n);
                    fx.typed = kana_full.clone();
                    fx.was = format!("{pre_s}{}", fx.was);
                    fx.now = format!("{pre_s}{}", fx.now);
                    if let Some(ft) = &full_typed {
                        let head: String = ft.keys.chars().take(key_off).collect();
                        if !fx.keys.is_empty() {
                            fx.keys = ft.keys.clone();
                            sh(&mut fx.key_marks, key_off);
                        }
                        if !fx.fixed_keys.is_empty() {
                            fx.fixed_keys = format!("{head}{}", fx.fixed_keys);
                            sh(&mut fx.fixed_key_marks, key_off);
                        }
                    }
                }
                self.live_fix = Some(fx);
            }
        }
        // AI変換 (zenz): 打ち間違いの直しを当てた後の、直していない変換の候補から選び直す。
        // 直した形を置き換えた時は触らない。長い読みは重いのでライブ変換では当てない。
        // 計算・郵便番号・日付・ユーザー辞書・学習・ジャンル辞書・記号・英字・打ち間違いの直しは
        // zenz に任せず、もとの1位を残す
        let typo_fixed = fix && !spans.is_empty();
        let zenz_skip = match &top {
            Some(t) => {
                zenz_skip(svc.cfg, svc.data, svc.hist, svc.user, e, &kana, t, &sugg, typo_fixed)
                    || (svc.cfg.latin
                        && latin_hit(e, svc.typed.as_ref(), &kana)
                            .map(|h| h.as_str() == t.as_str() || latin_exact(svc.typed.as_ref(), &h))
                            .unwrap_or(false))
            }
            None => true,
        };
        if svc.cfg.zenz && svc.zenz.is_some() && self.live_fix.is_none() && top.is_some() && !zenz_skip && kana_full.chars().count() <= 40 {
            let right = svc.right;
            let cached = self.zenz_live.as_ref().and_then(|(rd, lf, rt, text, zsegs)| {
                (*rd == kana && *lf == left && *rt == right).then(|| (text.clone(), zsegs.clone()))
            });
            if let Some((text, zsegs)) = cached {
                top = Some(text);
                segs = pre_segs.clone();
                segs.extend(zsegs);
            } else if let Some(z) = svc.zenz.as_deref_mut() {
                e.set_typo(false, 0.0);
                prime(e, svc.cfg, svc.table, svc.typed.as_ref(), &kana, false);
                if !right.is_empty() {
                    e.set_right_ctx(right);
                }
                let nbest = e.convert(left, &kana, svc.cfg.zenz_limit.max(8));
                if !nbest.is_empty() {
                    let sel = z.select(left, right, &kana, &nbest, svc.cfg.zenz_limit);
                    // モデルが N-best の外の文を書いた時は使わず、エンジンの1位を残す
                    if let Some(i) = sel.from_nbest {
                        let tail_segs = zenz_tail_segs(e, &kana, &sel, i);
                        top = Some(sel.text.clone());
                        segs = pre_segs.clone();
                        segs.extend(tail_segs.iter().cloned());
                        self.zenz_live = Some((kana.clone(), left.to_string(), right.to_string(), sel.text, tail_segs));
                    }
                }
            }
        }
        if let Some(top) = top {
            self.live = Some(format!("{pre_s}{top}"));
            self.live_kana = kana_full;
            self.live_segs = segs;
            self.live_left = svc.left.to_string();
        }
    }

    /// 前のライブ変換の語のうち、変換し直さずに使い回せる前の方 (読みの字数, 表記, 語)。
    /// 末尾から keep 字より前の語と、句読点の後ろの区切りまでの語。打った読みの頭が前の語の読みと同じ時だけ
    fn reusable_prefix(&self, kana: &str, left: &str) -> (usize, String, Vec<(String, String)>) {
        if self.live_left != left || NO_REUSE.load(std::sync::atomic::Ordering::Relaxed) {
            return (0, String::new(), Vec::new());
        }
        let k: Vec<char> = kana.chars().collect();
        let n = k.len();
        let keep = live_keep().max(KEEP);
        let punct = |c: char| matches!(c, '、' | '。' | '，' | '．' | '！' | '？' | '!' | '?');
        let (mut r, mut best) = (0usize, 0usize);
        for (i, (rd, _)) in self.live_segs.iter().enumerate() {
            let m = rd.chars().count();
            if m == 0 || r + m >= n || k[r..r + m].iter().copied().ne(rd.chars()) {
                break;
            }
            r += m;
            let by_len = n > keep * 2 && r + keep <= n;
            let by_punct = punct(k[r - 1]) && !punct(k[r]);
            if by_len || by_punct {
                best = i + 1;
            }
        }
        let segs: Vec<(String, String)> = self.live_segs[..best].to_vec();
        let pre_n = segs.iter().map(|(r, _)| r.chars().count()).sum();
        let pre_s = segs.iter().map(|(_, s)| s.as_str()).collect();
        (pre_n, pre_s, segs)
    }

    /// 打ったキーと読み全体 (変換の前にServicesに入れる)。
    fn typed(&self) -> Option<Typed> {
        self.keys().map(|(keys, ends)| Typed { keys, ends, all: self.reading() })
    }

    fn keys_for_live(&self) -> Option<(String, Vec<i32>)> {
        if !self.tail.is_empty() || self.head.keys.is_empty() || !self.head.keys.is_ascii() {
            return None;
        }
        // 打ちかけのキーは読みに入っていないので、そこまでのキーを渡す
        let n = self.head.units.last().map(|u| u.keys_end).unwrap_or(0);
        Some((self.head.keys.chars().take(n).collect(), self.head.span_ends()))
    }


    /// 再変換した文の上のキー (本家2.797)。候補を選んだ後の普通のキーは全文を確定して次の文へ進む (いつもの動き)。
    /// 矢印・修飾キーで動いたり削除したりすると、変換し直した表記のまま文中を直せる。削除だけした後は、待ち時間の内に
    /// 打てば挿入、過ぎてから打てば全文を確定して次の文を始める。Noneならいつもの処理に任せる
    fn reconv_key(&mut self, key: Key, m: Mods, svc: &mut Services) -> Option<bool> {
        let state = self.reconv?;
        if let Some(conv) = &self.conv {
            if conv.predict {
                return None;
            }
            let into_edit = !m.ctrl && !m.shift && matches!(key, Key::Left | Key::Right | Key::Backspace | Key::Delete);
            if !into_edit {
                if matches!(key, Key::Char(_)) || key == Key::Escape {
                    self.reconv = None;
                }
                return None;
            }
            // 表記のまま、キャレットを末尾に置いて直す状態へ
            let text = surfaces(&conv.clauses);
            self.conv = None;
            self.head = Default::default();
            self.tail.clear();
            self.live = None;
            self.live_kana.clear();
            self.live_segs.clear();
            self.live_fix = None;
            for ch in text.chars() {
                self.head.units.push(Unit::new(ch, 0));
            }
            self.reconv = Some(match key {
                Key::Left => {
                    if let Some(u) = self.head.units.pop() {
                        self.tail.insert(0, u);
                    }
                    ReconvEdit::Moved
                }
                Key::Right => ReconvEdit::Moved,
                Key::Backspace => {
                    self.head.backspace();
                    ReconvEdit::Deleted(std::time::Instant::now())
                }
                _ => ReconvEdit::Deleted(std::time::Instant::now()),
            });
            return Some(true);
        }
        match key {
            Key::Char(c) if !m.ctrl => {
                let late = matches!(state, ReconvEdit::Deleted(t) if t.elapsed().as_millis() > svc.cfg.reconvert_wait_ms as u128);
                if !late {
                    return None;
                }
                // 待ち時間を過ぎた: 直した文を確定し、打った字から次の文を始める
                self.head.flush(svc.table);
                let mut text: String = self.head.units.iter().map(|u| u.ch).collect();
                text.extend(self.tail.iter().map(|u| u.ch));
                self.reset();
                self.commit = Some(text);
                self.commit_reading.clear();
                self.type_char(c, m.shift, svc);
                Some(true)
            }
            Key::Backspace | Key::Delete if !m.ctrl => {
                if state != ReconvEdit::Moved {
                    self.reconv = Some(ReconvEdit::Deleted(std::time::Instant::now()));
                }
                None
            }
            Key::Left | Key::Right | Key::Home | Key::End => {
                self.reconv = Some(ReconvEdit::Moved);
                None
            }
            _ => {
                if m.ctrl || m.shift {
                    self.reconv = Some(ReconvEdit::Moved);
                }
                None
            }
        }
    }
    fn key_input(&mut self, key: Key, m: Mods, svc: &mut Services) -> bool {
        match key {
            Key::Char(c) => {
                if m.ctrl {
                    return true; // 入力中のCtrl+英字はアプリに渡さない
                }
                self.type_char(c, m.shift, svc);
            }
            Key::Backspace => {
                if m.ctrl {
                    self.head.clear();
                } else {
                    self.head.backspace();
                }
                self.update_live(svc);
            }
            Key::Delete => {
                if !self.tail.is_empty() {
                    self.tail.remove(0);
                }
                self.update_live(svc);
            }
            Key::Left => {
                self.head.flush(svc.table);
                if let Some(u) = self.head.units.pop() {
                    self.tail.insert(0, u);
                    self.head.keys.clear();
                }
                self.live = None;
            }
            Key::Right => {
                if !self.tail.is_empty() {
                    let u = self.tail.remove(0);
                    self.head.units.push(u);
                    self.head.keys.clear();
                }
                self.update_live(svc);
            }
            Key::Home => {
                self.head.flush(svc.table);
                let mut units = std::mem::take(&mut self.head.units);
                units.append(&mut self.tail);
                self.tail = units;
                self.head.keys.clear();
                self.live = None;
            }
            Key::End => {
                self.head.units.append(&mut self.tail);
                self.head.keys.clear();
                self.update_live(svc);
            }
            Key::Escape => {
                self.reset();
            }
            Key::Enter => {
                let settled = self.head.units.len();
                self.head.flush(svc.table);
                let reading = self.reading();
                let out = if self.tail.is_empty() {
                    match self.live.take() {
                        // ライブ変換の結果に入っていない打ちかけの字 (かABCのABC、kanのん) を足して確定する
                        Some(l) if !self.live_whole => {
                            let rest: String = self.head.units.iter().skip(settled).map(|u| u.ch).collect();
                            format!("{l}{rest}")
                        }
                        Some(l) => l,
                        None => self.head.kana(),
                    }
                } else {
                    reading.clone()
                };
                self.reset();
                self.commit = Some(out);
                self.commit_reading = reading;
            }
            Key::Space | Key::Down if !m.ctrl => {
                if key == Key::Down && svc.cfg.predict {
                    self.start_predict(svc);
                } else {
                    self.start_convert(svc);
                }
            }
            Key::Tab => {
                if svc.cfg.predict {
                    self.start_predict(svc);
                }
            }
            Key::F(n) => self.start_fkey(n, svc),
            _ => {}
        }
        if self.is_empty() && self.commit.is_none() {
            self.live = None;
        }
        true
    }

    // ---------------------------------------------------------------- 変換

    fn start_convert(&mut self, svc: &mut Services) {
        let keys = self.keys();
        self.head.flush(svc.table);
        let reading = self.reading();
        if reading.is_empty() {
            return;
        }
        let keys = keys.or_else(|| self.keys());
        svc.typed = self.typed();
        // 式・郵便番号は読み全体を1つの文節にする (候補の先頭に答え・住所が出る)
        let digits: String = text::half_width(&reading).chars().filter(|c| *c != '-').collect();
        let whole = (svc.cfg.show_calc && calc::evaluate(&reading).is_some())
            || (svc.cfg.show_postal && digits.len() == 7 && digits.chars().all(|c| c.is_ascii_digit()));
        let clauses = if whole {
            let mut cl = Clause { reading: reading.clone(), surface: reading.clone(), cands: None, sel: 0, top: 0, folder: None };
            let items = clause_cands(svc, svc.left, svc.right, &reading, &reading, true);
            cl.surface = items[0].text.clone();
            cl.cands = Some(items);
            vec![cl]
        } else {
            split_clauses(svc, svc.left.to_string(), &reading, keys, true)
        };
        // 読み全体の別表記と、文節の境界をまたぐ別経路 (fork)。
        // 文節が2つ以上に割れた時だけ、候補に混ぜて、区切りを直さなくても選べるようにする。
        let (whole_alts, forks) = if clauses.len() > 1 && reading.chars().count() <= 12 {
            let full = surfaces(&clauses);
            let mut alts = Vec::new();
            let mut forks = Vec::new();
            if let Some(e) = svc.engine.as_deref_mut() {
                if !svc.right.is_empty() {
                    e.set_right_ctx(svc.right);
                }
                alts = e.convert(svc.left, &reading, 30);
                let paths = e.last_paths(40);
                forks = build_forks(&clauses, &paths);
            }
            alts.retain(|s| s != &full);
            alts.truncate(12);
            (alts, forks)
        } else {
            (Vec::new(), Vec::new())
        };
        self.conv = Some(Conv {
            clauses,
            focus: 0,
            list_open: false,
            predict: false,
            whole: whole_alts,
            whole_reading: reading.clone(),
            forks,
            merge_backup: None,
            dive: Vec::new(),
        });
        self.live = None;
    }

    /// シソーラスで潜る (Mac版と同じく、シソーラスの候補を選んでいる時にもう一度Ctrl+Shift+A)。
    /// 選んでいる語の類語に候補を入れ替える。類語が無ければ足元に知らせる。Escで戻る。
    fn dive_synonym(&mut self, svc: &mut Services) -> bool {
        let page = svc.cfg.page_size.max(1);
        let conv = self.conv.as_mut().unwrap();
        let focus = conv.focus;
        let cl = &mut conv.clauses[focus];
        let Some(cands) = cl.cands.as_mut() else { return false };
        let word = cands[cl.sel].text.clone();
        let mut next: Vec<Cand> = vec![Cand::with(word.clone(), THESAURUS_NOTE)];
        for w in svc.data.synonyms(&word).into_iter().take(10) {
            if !next.iter().any(|c| c.text == w) {
                next.push(Cand::with(w, THESAURUS_NOTE));
            }
        }
        if next.len() < 2 {
            self.foot = "潜れる語がありません".into();
            return true;
        }
        let old = std::mem::replace(cands, next);
        conv.dive.push((focus, old, cl.sel));
        cl.sel = 1;
        cl.surface = cl.cands.as_ref().unwrap()[1].text.clone();
        conv.list_open = true;
        self.follow(page);
        true
    }

    /// 潜る前の候補に1段戻る。戻れたらtrue。
    fn back_from_dive(&mut self) -> bool {
        let Some(conv) = self.conv.as_mut() else { return false };
        let Some((focus, cands, sel)) = conv.dive.pop() else { return false };
        if focus >= conv.clauses.len() {
            conv.dive.clear();
            return false;
        }
        conv.focus = focus;
        let cl = &mut conv.clauses[focus];
        cl.surface = cands[sel].text.clone();
        cl.cands = Some(cands);
        cl.sel = sel;
        conv.list_open = true;
        true
    }

    /// Mac版のCtrl+Shift+E (英語) とCtrl+Shift+A (シソーラス): 変換中の文節の候補の末尾に足して、その先頭を選ぶ。
    /// 打っている途中なら、まず変換する。足せる物が無ければfalse。
    pub fn extra(&mut self, english: bool, svc: &mut Services) -> bool {
        if self.is_empty() {
            return false;
        }
        if self.conv.is_none() {
            self.start_convert(svc);
        }
        if self.conv.is_none() {
            return false;
        }
        self.ensure_cands(svc);
        if !english {
            let conv = self.conv.as_ref().unwrap();
            let cl = &conv.clauses[conv.focus];
            if cl.cands.as_ref().and_then(|c| c.get(cl.sel)).map(|c| c.note == THESAURUS_NOTE).unwrap_or(false) {
                return self.dive_synonym(svc);
            }
        }
        let page = svc.cfg.page_size.max(1);
        let conv = self.conv.as_mut().unwrap();
        let cl = &mut conv.clauses[conv.focus];
        let Some(cands) = cl.cands.as_mut() else { return false };
        let mut keys: Vec<String> = vec![cl.surface.clone(), cl.reading.clone()];
        keys.dedup();
        let mut add: Vec<Cand> = Vec::new();
        for k in &keys {
            let words = if english { svc.data.english(k) } else { svc.data.synonyms(k) };
            for w in words.into_iter().take(if english { 6 } else { 10 }) {
                if !add.iter().any(|c| c.text == w) {
                    add.push(if english { Cand::with(w, ENGLISH_NOTE) } else { Cand::with(w, THESAURUS_NOTE) });
                }
            }
        }
        let first = cands.len();
        let mut any = None;
        for c in add {
            if let Some(i) = cands.iter().position(|x| x.text == c.text) {
                any.get_or_insert(i);
                continue;
            }
            any.get_or_insert(cands.len());
            cands.push(c);
        }
        let Some(at) = any.or((cands.len() > first).then_some(first)) else { return false };
        cl.sel = at;
        cl.surface = cands[at].text.clone();
        conv.list_open = true;
        self.follow(page);
        true
    }

    fn start_predict(&mut self, svc: &mut Services) {
        self.head.flush(svc.table);
        let reading = self.reading();
        if reading.is_empty() {
            return;
        }
        let mut items: Vec<Cand> = Vec::new();
        let live = self.live.clone();
        let learned = if svc.cfg.hide_learned { Vec::new() } else { svc.hist.starting_with(&reading, 4) };
        for s in learned {
            push_unique(&mut items, Cand::with(s, "学習"));
        }
        if let Some(e) = svc.engine.as_deref_mut() {
            for s in e.complete(&reading, 8, 12) {
                push_unique(&mut items, Cand::plain(s));
            }
            if items.is_empty() {
                for s in e.convert(svc.left, &reading, 5) {
                    push_unique(&mut items, Cand::plain(s));
                }
            }
        }
        if svc.cfg.show_genre {
            for (r, ws) in svc.data.genre.iter() {
                if r.starts_with(&reading) && r.chars().count() <= reading.chars().count() + 6 {
                    for w in ws {
                        push_unique(&mut items, Cand::with(w.surface.clone(), format!("{}・{}", w.genre, w.hint)));
                    }
                }
                if items.len() > 30 {
                    break;
                }
            }
        }
        // 打ったところまでの変換は続きの語の後に置く
        if let Some(l) = live {
            push_unique(&mut items, Cand::plain(l));
        }
        push_unique(&mut items, Cand::plain(reading.clone()));
        let clause = Clause { reading, surface: items[0].text.clone(), cands: Some(items), sel: 0, top: 0, folder: None };
        self.conv = Some(Conv { clauses: vec![clause], focus: 0, list_open: true, predict: true, whole: Vec::new(), whole_reading: String::new(), forks: Vec::new(), merge_backup: None, dive: Vec::new() });
        self.live = None;
    }

    fn start_fkey(&mut self, n: u8, svc: &mut Services) {
        let keys = self.head.keys.clone();
        self.head.flush(svc.table);
        let reading = self.reading();
        if reading.is_empty() {
            return;
        }
        let forms = fkey_forms(&reading, if self.tail.is_empty() { &keys } else { "" });
        let idx = fkey_index(n, &mut self.fcycle, &forms);
        let clause = Clause { reading, surface: forms[idx].text.clone(), cands: Some(forms), sel: idx, top: 0, folder: None };
        self.conv = Some(Conv { clauses: vec![clause], focus: 0, list_open: false, predict: false, whole: Vec::new(), whole_reading: String::new(), forks: Vec::new(), merge_backup: None, dive: Vec::new() });
        self.live = None;
    }

    /// 選んだ候補が候補ウィンドウに見えるように、見えている先頭をずらす (Mac版と同じく1行ずつ)。
    fn follow(&mut self, page: usize) {
        if let Some(conv) = self.conv.as_mut() {
            for cl in conv.clauses.iter_mut() {
                let n = cl.cands.as_ref().map(|c| c.len()).unwrap_or(0);
                if cl.sel < cl.top {
                    cl.top = cl.sel;
                } else if cl.sel >= cl.top + page {
                    cl.top = cl.sel + 1 - page;
                }
                cl.top = cl.top.min(n.saturating_sub(page));
            }
        }
    }

    /// いま選んでいる候補の行の種類。
    fn selected_kind(&self) -> Option<CandKind> {
        let conv = self.conv.as_ref()?;
        let cl = conv.clauses.get(conv.focus)?;
        cl.cands.as_ref()?.get(cl.sel).map(|c| c.kind)
    }

    /// 選んでいるフォルダ項目を開いて、中身の一覧にする。
    fn open_folder(&mut self) -> bool {
        let Some(conv) = self.conv.as_mut() else { return false };
        let cl = &mut conv.clauses[conv.focus];
        if cl.folder.is_some() {
            return false;
        }
        let Some(items) = cl.cands.as_ref() else { return false };
        let Some(cand) = items.get(cl.sel) else { return false };
        if cand.kind != CandKind::Folder || cand.children.is_empty() {
            return false;
        }
        let mut contents = cand.children.clone();
        contents.push(Cand::special(CLOSE_FOLDER, CandKind::CloseFolder));
        let sel = cl.sel;
        let top = cl.top;
        let parent = std::mem::replace(&mut cl.cands, Some(contents)).unwrap_or_default();
        cl.folder = Some(FolderSaved { items: parent, sel, top });
        cl.sel = 0;
        cl.top = 0;
        conv.list_open = true;
        true
    }

    /// 開いているフォルダを閉じて、元の候補と選択位置に戻す。
    fn close_folder(&mut self) -> bool {
        let Some(conv) = self.conv.as_mut() else { return false };
        let cl = &mut conv.clauses[conv.focus];
        let Some(saved) = cl.folder.take() else { return false };
        cl.cands = Some(saved.items);
        cl.sel = saved.sel;
        cl.top = saved.top;
        true
    }

    fn key_conv(&mut self, key: Key, m: Mods, svc: &mut Services) -> bool {
        let page = svc.cfg.page_size.max(1);
        let atok = svc.cfg.atok_keys;
        match key {
            Key::Char(c) => {
                if m.ctrl {
                    return true;
                }
                let open = self.conv.as_ref().map(|c| c.list_open).unwrap_or(false);
                if open && ('1'..='9').contains(&c) {
                    let n = c as usize - '1' as usize;
                    let mut picked = false;
                    let mut fork_pick = false;
                    let mut done = false;
                    let mut open_folder = false;
                    let mut close_folder = false;
                    {
                        let conv = self.conv.as_mut().unwrap();
                        let cl = &mut conv.clauses[conv.focus];
                        if let Some(items) = &cl.cands {
                            if let Some(at) = digit_item(items, cl.top, page, n) {
                                cl.sel = at;
                                picked = true;
                                let kind = items[at].kind;
                                fork_pick = kind == CandKind::Normal && items[at].note == SEG_NOTE;
                                open_folder = kind == CandKind::Folder;
                                close_folder = kind == CandKind::CloseFolder;
                                done = conv.predict || conv.clauses.len() == 1;
                            }
                        }
                        if picked && !open_folder && !close_folder {
                            conv.list_open = false;
                            if done && !fork_pick {
                                self.finish(svc);
                            } else if !fork_pick && conv.focus + 1 < conv.clauses.len() {
                                conv.focus += 1;
                            }
                        }
                    }
                    if open_folder {
                        self.open_folder();
                    } else if close_folder {
                        self.close_folder();
                    } else if picked && fork_pick {
                        self.take_whole(svc);
                    }
                    return true;
                }
                // 変換中に打ったら、いまの変換を確定して続きを打つ
                self.finish(svc);
                let done = self.commit.take();
                self.type_char(c, m.shift, svc);
                self.commit = done;
            }
            Key::Up | Key::Down if m.ctrl && m.shift => {
                // この候補の順位を上げ下げして覚える (次に変換した時から効く)
                self.ensure_cands(svc);
                let conv = self.conv.as_mut().unwrap();
                if conv.predict {
                    return true;
                }
                conv.list_open = true;
                let cl = &mut conv.clauses[conv.focus];
                let cur = cl.cands.as_ref().and_then(|c| c.get(cl.sel)).map(|c| c.text.clone()).unwrap_or(cl.surface.clone());
                let old = svc.hist.rank(&cl.reading, &cur);
                let want = old + if key == Key::Up { 1 } else { -1 };
                if want.abs() > crate::store::RANK_MAX {
                    self.foot = format!("『{cur}』の順位はこれ以上{}られません", if key == Key::Up { "上げ" } else { "下げ" });
                    return true;
                }
                let level = svc.hist.set_rank(&cl.reading, &cur, want);
                self.foot = if level == 0 {
                    format!("『{cur}』の順位を標準に戻しました")
                } else {
                    format!("『{cur}』の順位を{}ました（{}）", if key == Key::Up { "上げ" } else { "下げ" }, rank_mark(level))
                };
                // 並べ直して、選んでいる語に付いていく (Mac版と同じくすぐ動かす)
                if let Some(items) = cl.cands.take() {
                    let mut items = apply_ranks(svc.hist, &cl.reading, items);
                    for c in items.iter_mut() {
                        c.rank = svc.hist.rank(&cl.reading, &c.text);
                    }
                    let sel = items.iter().position(|c| selectable(c) && c.text == cur).unwrap_or(0);
                    cl.sel = snap_sel(&items, sel);
                    let page = svc.cfg.page_size.max(1);
                    cl.top = cl.sel / page * page;
                    cl.cands = Some(items);
                }
            }
            // 「！」「？」の後のスペース2回目: 確定して全角スペース (Mac版の設定)
            Key::Space if svc.cfg.space2 && !m.ctrl && self.conv.as_ref().map(|c| !c.list_open && surfaces(&c.clauses).ends_with(['！', '？', '!', '?'])).unwrap_or(false) => {
                self.finish(svc);
                if let Some(c) = self.commit.as_mut() {
                    c.push('\u{3000}');
                }
            }
            Key::Space | Key::Down | Key::Up => {
                let back = key == Key::Up || (key == Key::Space && m.shift);
                self.ensure_cands(svc);
                // フォルダ項目を選んで下キーなら中を見る (Spaceの候補送りでは開かない)
                if key == Key::Down
                    && !m.ctrl
                    && self.conv.as_ref().map(|c| !c.predict).unwrap_or(false)
                    && self.selected_kind() == Some(CandKind::Folder)
                {
                    self.open_folder();
                    return true;
                }
                let conv = self.conv.as_mut().unwrap();
                let cl = &mut conv.clauses[conv.focus];
                let dir = if !conv.list_open && !conv.predict {
                    conv.list_open = true;
                    if key == Key::Up { -1 } else { 1 }
                } else if back {
                    -1
                } else {
                    1
                };
                if let Some(items) = cl.cands.as_deref() {
                    cl.sel = move_sel(items, cl.sel, dir);
                }
            }
            Key::PageDown | Key::PageUp => {
                self.ensure_cands(svc);
                let conv = self.conv.as_mut().unwrap();
                conv.list_open = true;
                let cl = &mut conv.clauses[conv.focus];
                let n = cl.cands.as_ref().map(|c| c.len()).unwrap_or(1);
                // 見えている1画面ぶん送る
                if key == Key::PageDown {
                    if cl.top + page < n {
                        cl.top += page;
                        cl.sel = (cl.sel + page).min(n - 1);
                    } else {
                        cl.top = 0;
                        cl.sel = 0;
                    }
                } else if cl.top > 0 {
                    cl.top = cl.top.saturating_sub(page);
                    cl.sel = cl.sel.saturating_sub(page);
                } else {
                    cl.top = n.saturating_sub(page);
                    cl.sel = n - 1;
                }
                if let Some(items) = cl.cands.as_deref() {
                    cl.sel = snap_sel(items, cl.sel);
                }
            }
            Key::Left | Key::Right => {
                if key == Key::Left && self.close_folder() {
                    return true;
                }
                if key == Key::Right && self.selected_kind() == Some(CandKind::Folder) {
                    self.open_folder();
                    return true;
                }
                if key == Key::Right && self.conv.as_ref().map(|c| c.clauses[c.focus].folder.is_some()).unwrap_or(false) {
                    return true;
                }
                let resize = if atok { !m.shift } else { m.shift };
                if resize {
                    if self.conv.as_ref().map(|c| c.merge_backup.is_some()).unwrap_or(false) {
                        self.unmerge();
                    } else {
                        self.resize(if key == Key::Left { -1 } else { 1 }, svc);
                    }
                } else {
                    let conv = self.conv.as_mut().unwrap();
                    if conv.predict {
                        return true;
                    }
                    conv.list_open = false;
                    if key == Key::Left {
                        conv.focus = conv.focus.saturating_sub(1);
                    } else if conv.focus + 1 < conv.clauses.len() {
                        conv.focus += 1;
                    }
                }
            }
            Key::Home | Key::End => {
                let conv = self.conv.as_mut().unwrap();
                conv.list_open = false;
                conv.focus = if key == Key::Home { 0 } else { conv.clauses.len() - 1 };
            }
            // 候補の一覧を閉じた後は、フォルダ項目を選んでいてもEnterで確定する (見えていないフォルダは開かない)
            Key::Enter => match self.selected_kind().filter(|_| self.conv.as_ref().map(|c| c.list_open).unwrap_or(false)) {
                Some(CandKind::Folder) => {
                    self.open_folder();
                }
                Some(CandKind::CloseFolder) => {
                    self.close_folder();
                }
                _ => self.finish(svc),
            },
            Key::Escape | Key::Backspace => {
                if key == Key::Escape && self.back_from_dive() {
                    return true;
                }
                if key == Key::Escape && self.close_folder() {
                    return true;
                }
                let conv = self.conv.as_mut().unwrap();
                if conv.list_open && key == Key::Escape && !conv.predict {
                    conv.list_open = false;
                    return true;
                }
                self.back_to_input(svc);
            }
            Key::Delete if m.ctrl => {
                // 学習した語を忘れる
                let conv = self.conv.as_mut().unwrap();
                let cl = &mut conv.clauses[conv.focus];
                let cur = cl.cands.as_ref().and_then(|c| c.get(cl.sel)).map(|c| c.text.clone()).unwrap_or(cl.surface.clone());
                if svc.hist.forget(&cl.reading, &cur) {
                    if let Some(x) = cl.cands.as_mut().and_then(|c| c.get_mut(cl.sel)) {
                        x.learned = false;
                    }
                    self.foot = format!("『{cur}』の学習を削除しました");
                } else {
                    self.foot = "学習語ではありません".into();
                }
            }
            Key::Tab => {
                let conv = self.conv.as_mut().unwrap();
                if conv.predict {
                    let cl = &mut conv.clauses[0];
                    let n = cl.cands.as_ref().map(|c| c.len()).unwrap_or(1);
                    cl.sel = if m.shift { (cl.sel + n - 1) % n } else { (cl.sel + 1) % n };
                }
            }
            Key::F(n) => {
                let conv = self.conv.as_mut().unwrap();
                let whole = conv.clauses.len() == 1;
                let cl = &mut conv.clauses[conv.focus];
                let keys = if whole { self.head.keys.clone() } else { String::new() };
                let forms = fkey_forms(&cl.reading, &keys);
                let idx = fkey_index(n, &mut self.fcycle, &forms);
                cl.surface = forms[idx].text.clone();
                cl.cands = Some(forms);
                cl.sel = idx;
                cl.folder = None;
                conv.list_open = false;
            }
            _ => {}
        }
        // 区切り違いの候補に移っていたら、読み全体をその表記にまとめ直す
        self.take_whole(svc);
        true
    }

    fn ensure_cands(&mut self, svc: &mut Services) {
        svc.typed = self.typed();
        let conv = self.conv.as_mut().unwrap();
        if conv.clauses[conv.focus].cands.is_some() {
            return;
        }
        let i = conv.focus;
        let left = format!("{}{}", svc.left, surfaces(&conv.clauses[..i]));
        let right = format!("{}{}", surfaces(&conv.clauses[i + 1..]), svc.right);
        let whole = conv.clauses.len() == 1;
        let (reading, surface) = {
            let cl = &conv.clauses[i];
            (cl.reading.clone(), cl.surface.clone())
        };
        let mut items = clause_cands(svc, &left, &right, &reading, &surface, whole);
        // この文節から後ろへ2〜3文節をまとめて変換し直し、区切りの違う形を fork として足す。
        // 読み全体の区切り違いは先頭の文節にしか出ないので、文節ごとに変換している時に要る
        // (「ここ/で/は/着物/を」の「は」で「履物を」)。
        if conv.clauses.len() > 1 {
            let mut add = Vec::new();
            if let Some(e) = svc.engine.as_deref_mut() {
                for k in 2..=3usize {
                    let hi = i + k;
                    if hi > conv.clauses.len() {
                        break;
                    }
                    let span: String = conv.clauses[i..hi].iter().map(|c| c.reading.as_str()).collect();
                    if span.chars().count() > 12 {
                        break;
                    }
                    let now = surfaces(&conv.clauses[i..hi]);
                    let after = format!("{}{}", surfaces(&conv.clauses[hi..]), svc.right);
                    if !after.is_empty() {
                        e.set_right_ctx(&after);
                    }
                    // 上位の経路のうち、この文節から始まって区切りの違う所 (読み全体の fork と同じ作り)
                    let top = e.convert(&left, &span, 30).into_iter().next();
                    // 1位がこの文節と違う所で区切っていれば、その1位も区切り違い (今の区切りは1位でない経路)
                    let first = e.last_segments().first().map(|s| s.reading_end);
                    let paths = e.last_paths(40);
                    let mine = conv.clauses[i].reading.encode_utf16().count();
                    if let Some(t) = top {
                        if t != now && first != Some(mine) && !add.iter().any(|g: &Fork| g.text == t) && !conv.forks.iter().any(|g| g.lo == i && g.text == t) {
                            add.push(Fork { lo: i, hi, text: t, prob: 0.0 });
                        }
                    }
                    for f in build_forks_min(&conv.clauses[i..hi], &paths, 0.01, 0.005) {
                        let t = f.text.clone();
                        if f.lo == 0 && t != now && !conv.forks.iter().any(|g| g.lo == i && g.text == t) && !add.iter().any(|g: &Fork| g.text == t) {
                            add.push(Fork { lo: i, hi: i + f.hi, text: t, prob: f.prob });
                        }
                    }
                }
            }
            conv.forks.extend(add);
        }
        // 読み全体の区切り違い (whole) は文節0に、文節境界をまたぐ fork は lo の文節に混ぜる。
        // 選ぶとその範囲を1つにまとめ直す (take_whole → make_whole / merge_range)。
        let has_whole = i == 0 && conv.clauses.len() > 1 && !conv.whole.is_empty();
        let has_forks = conv.clauses.len() > 1 && conv.forks.iter().any(|f| f.lo == i && f.hi - f.lo >= 2);
        if has_whole || has_forks {
            let full = surfaces(&conv.clauses);
            let mut out: Vec<Cand> = Vec::with_capacity(items.len() + conv.whole.len() + conv.forks.len());
            if let Some(first) = items.first() {
                out.push(first.clone());
            }
            if has_whole {
                for w in &conv.whole {
                    if *w != full && !out.iter().any(|c| c.text == *w) {
                        out.push(Cand::with(w.clone(), SEG_NOTE));
                    }
                }
            }
            if has_forks {
                for f in &conv.forks {
                    if f.lo == i && f.hi - f.lo >= 2 && !out.iter().any(|c| c.text == f.text) {
                        out.push(Cand::with(f.text.clone(), SEG_NOTE));
                    }
                }
            }
            for c in items.into_iter() {
                if !out.iter().any(|x| x.text == c.text) {
                    out.push(c);
                }
            }
            items = out;
        }
        let cl = &mut conv.clauses[i];
        let sel = items.iter().position(|c| selectable(c) && c.text == cl.surface).unwrap_or(0);
        cl.sel = snap_sel(&items, sel);
        cl.cands = Some(items);
    }

    /// 区切り違いの候補に移ったか。移ったら、その範囲を1つにまとめ直す。
    fn take_whole(&mut self, svc: &mut Services) {
        let picked = self.conv.as_ref().and_then(|c| {
            let cl = c.clauses.get(c.focus)?;
            let cand = cl.cands.as_ref()?.get(cl.sel)?;
            (cand.note == SEG_NOTE).then(|| cand.text.clone())
        });
        let Some(t) = picked else { return };
        let fork = self.conv.as_ref().and_then(|c| c.forks.iter().find(|f| f.lo == c.focus && f.text == t).cloned());
        let n = self.conv.as_ref().map(|c| c.clauses.len()).unwrap_or(0);
        match fork {
            Some(f) if !(f.lo == 0 && f.hi == n) => self.merge_range(f.lo, f.hi, t, svc),
            _ => self.make_whole(t, svc),
        }
    }

    /// fork を選んだ: [lo, hi) の文節を1つにまとめる。
    fn merge_range(&mut self, lo: usize, hi: usize, text: String, svc: &mut Services) {
        svc.typed = self.typed();
        let Some(conv) = self.conv.as_ref() else { return };
        if lo >= hi || hi > conv.clauses.len() || hi - lo < 2 {
            return;
        }
        let clauses = conv.clauses.clone();
        let reading: String = clauses[lo..hi].iter().map(|c| c.reading.as_str()).collect();
        let left = format!("{}{}", svc.left, surfaces(&clauses[..lo]));
        let right = format!("{}{}", surfaces(&clauses[hi..]), svc.right);
        let items = clause_cands(svc, &left, &right, &reading, &text, clauses.len() == hi - lo);
        let mut cl = Clause { reading: reading.clone(), surface: text.clone(), cands: None, sel: 0, top: 0, folder: None };
        let sel = items.iter().position(|c| selectable(c) && c.text == text).unwrap_or(0);
        cl.sel = snap_sel(&items, sel);
        cl.surface = items.get(cl.sel).map(|c| c.text.clone()).unwrap_or(text);
        cl.cands = Some(items);
        // 元に戻した時に、fork を選んだままの候補が残らないようにする (候補は next ensure_cands で作り直す)
        let mut backup_clauses = clauses.clone();
        for c in backup_clauses.iter_mut() {
            c.cands = None;
            c.sel = 0;
            c.top = 0;
        }
        let backup = MergeBackup { clauses: backup_clauses, whole: conv.whole.clone(), forks: conv.forks.clone(), whole_reading: conv.whole_reading.clone() };
        let mut new_clauses: Vec<Clause> = clauses[..lo].to_vec();
        new_clauses.push(cl);
        new_clauses.extend_from_slice(&clauses[hi..]);
        self.conv = Some(Conv {
            clauses: new_clauses,
            focus: lo,
            list_open: true,
            predict: false,
            whole: Vec::new(),
            whole_reading: String::new(),
            forks: Vec::new(),
            merge_backup: Some(backup),
            dive: Vec::new(),
        });
        let page = svc.cfg.page_size.max(1);
        self.follow(page);
    }

    /// fork でまとめた文節を元に戻す (Shift+←→ を押した時)。
    fn unmerge(&mut self) -> bool {
        let Some(conv) = self.conv.as_mut() else { return false };
        let Some(b) = conv.merge_backup.take() else { return false };
        conv.clauses = b.clauses;
        conv.whole = b.whole;
        conv.forks = b.forks;
        conv.whole_reading = b.whole_reading;
        conv.focus = conv.focus.min(conv.clauses.len().saturating_sub(1));
        conv.list_open = false;
        true
    }

    fn make_whole(&mut self, text: String, svc: &mut Services) {
        svc.typed = self.typed();
        let Some(conv) = self.conv.as_ref() else { return };
        let reading = conv.whole_reading.clone();
        if reading.is_empty() {
            return;
        }
        let mut cl = Clause { reading: reading.clone(), surface: text.clone(), cands: None, sel: 0, top: 0, folder: None };
        let items = clause_cands(svc, svc.left, svc.right, &reading, &text, true);
        let sel = items.iter().position(|c| selectable(c) && c.text == text).unwrap_or(0);
        cl.sel = snap_sel(&items, sel);
        cl.surface = items.get(cl.sel).map(|c| c.text.clone()).unwrap_or(text);
        cl.cands = Some(items);
        self.conv = Some(Conv { clauses: vec![cl], focus: 0, list_open: true, predict: false, whole: Vec::new(), whole_reading: reading, forks: Vec::new(), merge_backup: None, dive: Vec::new() });
        let page = svc.cfg.page_size.max(1);
        self.follow(page);
    }

    /// 文節の長さを1字変える。後ろの文節は変換し直す。
    fn resize(&mut self, d: i32, svc: &mut Services) {
        let conv = self.conv.as_mut().unwrap();
        if conv.predict {
            return;
        }
        let i = conv.focus;
        let all: Vec<char> = conv.clauses[i..].iter().flat_map(|c| c.reading.chars()).collect();
        let cur = conv.clauses[i].reading.chars().count() as i32;
        let new = (cur + d).clamp(1, all.len() as i32) as usize;
        if new as i32 == cur {
            return;
        }
        let head: String = all[..new].iter().collect();
        let rest: String = all[new..].iter().collect();
        let left = format!("{}{}", svc.left, surfaces(&conv.clauses[..i]));
        let surface = match svc.engine.as_deref_mut() {
            Some(e) => {
                if !rest.is_empty() {
                    e.set_right_ctx(&rest);
                }
                e.convert(&left, &head, 1).into_iter().next().unwrap_or(head.clone())
            }
            None => head.clone(),
        };
        let mut clauses: Vec<Clause> = conv.clauses[..i].to_vec();
        clauses.push(Clause { reading: head, surface: surface.clone(), cands: None, sel: 0, top: 0, folder: None });
        if !rest.is_empty() {
            let ctx = format!("{left}{surface}");
            clauses.extend(split_clauses(svc, ctx, &rest, None, false));
        }
        let conv = self.conv.as_mut().unwrap();
        conv.clauses = clauses;
        conv.list_open = false;
        conv.whole.clear();
        conv.whole_reading.clear();
        conv.forks.clear();
        conv.merge_backup = None;
    }

    fn back_to_input(&mut self, svc: &mut Services) {
        let Some(conv) = self.conv.take() else { return };
        let reading: String = conv.clauses.iter().map(|c| c.reading.as_str()).collect();
        let keys = std::mem::take(&mut self.head.keys);
        self.head.clear();
        self.tail.clear();
        let n = keys.chars().count();
        for ch in reading.chars() {
            self.head.units.push(Unit::new(ch, n));
        }
        // 打ったキーが読みと合うなら残す (英字の打ち分けに使う)
        if self.head.units.len() == reading.chars().count() {
            self.head.keys = keys;
        }
        self.update_live(svc);
    }

    /// 変換を確定する。
    fn finish(&mut self, svc: &mut Services) {
        let Some(conv) = self.conv.take() else { return };
        let mut out = String::new();
        for cl in &conv.clauses {
            let picked = cl.cands.as_ref().and_then(|c| c.get(cl.sel));
            let s = selected_text(cl);
            // 計算・住所・日付・Fキーの形などは学習しない
            // 計算・住所・日付・数字の形・打ち間違いの直しは、その時かぎりのものなので学習しない
            const ONCE: [&str; 7] = ["計算", "式と答え", "郵便番号", "日付", "時刻", "数字", "もしかして"];
            let learnable = picked.map(|c| c.kind != CandKind::CloseFolder && !ONCE.contains(&c.note.as_str())).unwrap_or(false);
            if svc.cfg.learn && !conv.predict && learnable && s != cl.reading {
                svc.hist.record(&cl.reading, &s);
            }
            out.push_str(&s);
        }
        self.reset();
        self.commit = Some(out);
        self.commit_reading = conv.clauses.iter().map(|c| c.reading.as_str()).collect();
    }
}

fn surfaces(cl: &[Clause]) -> String {
    cl.iter().map(selected_text).collect()
}

/// いま選んでいる候補の表記。「フォルダを閉じる」行を選んでいる時は元の表記のまま。
fn selected_text(cl: &Clause) -> String {
    match cl.cands.as_ref().and_then(|x| x.get(cl.sel)) {
        // フォルダ項目・見出し行・「フォルダを閉じる」は表記ではないので、前の表記のまま
        Some(c) if c.kind == CandKind::Normal => c.text.clone(),
        _ => cl.surface.clone(),
    }
}

/// 読みを変換して文節に分ける。
/// 区切りの違う候補の札 (文節0の候補に混ぜる)
const SEG_NOTE: &str = "区切り";

/// 経路のコストの差を確率に直す温度 (shunti IMEのbuild_treeと同じ)
const FORK_TEMP: f64 = 2500.0;

/// 変換の上位経路から、1位と区切り方が違う所 (fork) を取り出す。
/// 1位の文節の境目をまたぐ経路だけを残し、その経路の文節を1つにまとめた表記を返す。
fn build_forks(clauses: &[Clause], paths: &[Path16]) -> Vec<Fork> {
    build_forks_min(clauses, paths, 0.08, 0.06)
}

/// build_forks の、捨てる確率の下限を決められる形。文節を選んで候補を開いた時は、低い確率の区切りも出す
fn build_forks_min(clauses: &[Clause], paths: &[Path16], min_mass: f64, min_best: f64) -> Vec<Fork> {
    if clauses.len() < 2 || paths.is_empty() {
        return Vec::new();
    }
    let mut cuts: Vec<usize> = Vec::with_capacity(clauses.len());
    let mut total = 0usize;
    for c in clauses {
        total += c.reading.encode_utf16().count();
        cuts.push(total);
    }
    let mut starts: Vec<usize> = Vec::with_capacity(clauses.len());
    let mut acc = 0usize;
    for c in clauses {
        starts.push(acc);
        acc += c.reading.encode_utf16().count();
    }
    #[derive(Clone)]
    struct Chunk {
        rs: usize,
        re: usize,
        surface: String,
    }
    let mut pc: Vec<(f64, Vec<Chunk>)> = Vec::new();
    for p in paths {
        let mut ch: Vec<Chunk> = Vec::new();
        let mut cur: Option<Chunk> = None;
        let mut prev_end = 0usize;
        for (pe, tx) in &p.words {
            let re = *pe;
            let c = cur.get_or_insert_with(|| Chunk { rs: prev_end, re, surface: String::new() });
            c.surface.push_str(&String::from_utf16_lossy(tx));
            c.re = re;
            prev_end = re;
            if cuts.contains(&re) {
                ch.push(cur.take().unwrap());
            }
        }
        if let Some(c) = cur {
            // 読み全体を覆っていない経路は使わない
            if c.re != total {
                continue;
            }
            ch.push(c);
        } else if ch.last().map(|x| x.re) != Some(total) {
            continue;
        }
        pc.push((p.cost, ch));
    }
    let np = pc.len();
    if np == 0 || pc[0].1.is_empty() {
        return Vec::new();
    }
    let base = pc[0].0;
    let mut w: Vec<f64> = pc.iter().map(|x| (-(x.0 - base) / FORK_TEMP).exp()).collect();
    let sum: f64 = w.iter().sum();
    if sum <= 0.0 || !sum.is_finite() {
        return Vec::new();
    }
    for x in w.iter_mut() {
        *x /= sum;
    }
    let ends = |c: &Vec<Chunk>| -> Vec<usize> { c.iter().map(|x| x.re).collect() };
    let b0 = ends(&pc[0].1);
    let total_end = b0[b0.len() - 1];
    struct RawFork {
        a: usize,
        b: usize,
        p: usize,
        mass: f64,
        best: f64,
    }
    let mut raw: Vec<RawFork> = Vec::new();
    for p in 1..np {
        let bp = ends(&pc[p].1);
        let mut a: Option<usize> = None;
        let mut b = 0usize;
        for &x in &bp {
            if !b0.contains(&x) {
                a = Some(a.map_or(x, |v| v.min(x)));
                b = b.max(x);
            }
        }
        for &x in &b0 {
            if !bp.contains(&x) && x != total_end {
                a = Some(a.map_or(x, |v| v.min(x)));
                b = b.max(x);
            }
        }
        let Some(a) = a else { continue };
        let mut lo = 0usize;
        let mut hi = total_end;
        for &x in &b0 {
            if x < a && bp.contains(&x) {
                lo = lo.max(x);
            }
            if x > b && bp.contains(&x) {
                hi = hi.min(x);
            }
        }
        let mut clash = false;
        for f in raw.iter_mut() {
            if !(hi <= f.a || lo >= f.b) {
                if lo == f.a && hi == f.b {
                    f.mass += w[p];
                }
                clash = true;
                break;
            }
        }
        if !clash {
            raw.push(RawFork { a: lo, b: hi, p, mass: w[p], best: w[p] });
        }
    }
    let mut out: Vec<Fork> = Vec::new();
    for f in raw {
        // 確率の低い迷い所は出さない (shunti IMEの閾値と同じ)
        if f.mass < min_mass || f.best < min_best {
            continue;
        }
        let Some(lo) = starts.iter().position(|&x| x == f.a) else { continue };
        let Some(hi) = cuts.iter().position(|&x| x == f.b).map(|i| i + 1) else { continue };
        if hi <= lo + 1 {
            continue;
        }
        let text: String = pc[f.p]
            .1
            .iter()
            .filter(|x| x.rs >= f.a && x.re <= f.b)
            .map(|x| x.surface.as_str())
            .collect();
        if text.is_empty() || out.iter().any(|x| x.text == text) {
            continue;
        }
        out.push(Fork { lo, hi, text, prob: f.mass as f32 });
    }
    out.sort_by(|a, b| b.prob.partial_cmp(&a.prob).unwrap_or(std::cmp::Ordering::Equal));
    out
}

/// 打ち間違いで直した区間の元の読みが、辞書にある語か。
/// 直した区間 (または読み全体) がシステム辞書・ユーザ辞書・ジャンル辞書の語なら、
/// 打った読み自体が正しい語なので、直さない。
fn typo_spans_are_words(data: &Data, user: &[UserWord], e: &mut Engine, reading: &str, spans: &[(usize, usize)]) -> bool {
    if spans.is_empty() {
        return false;
    }
    let r16: Vec<u16> = reading.encode_utf16().collect();
    let mut words: Vec<String> = Vec::new();
    for &(a, b) in spans {
        if a < b && b <= r16.len() {
            words.push(String::from_utf16_lossy(&r16[a..b]));
        }
    }
    if words.is_empty() {
        return false;
    }
    words.push(reading.to_string());
    words.sort();
    words.dedup();
    for w in words {
        if data.genre.contains_key(w.as_str()) || user.iter().any(|u| u.reading.as_str() == w.as_str()) {
            return true;
        }
        if w.chars().count() <= 12 {
            let cands = e.convert("", &w, 12);
            if cands.iter().any(|s| e.has_word(&w, s)) {
                return true;
            }
        }
    }
    false
}

/// 読みに、漢字になりうるかな (ひらがな・カタカナ) があるか。
fn has_kanji_kana(s: &str) -> bool {
    s.chars().any(|c| matches!(c, '\u{3041}'..='\u{3096}' | '\u{30a1}'..='\u{30fa}'))
}

/// 読み全体が7桁の郵便番号か (ハイフンは除く)。
fn is_postal_reading(reading: &str) -> bool {
    let digits: String = text::half_width(reading).chars().filter(|c| *c != '-').collect();
    digits.len() == 7 && digits.chars().all(|c| c.is_ascii_digit())
}

/// ユーザー辞書の語が、読み・表記に当たるか (文節の一部に現れる登録語も見る)。
fn user_word_hit(user: &[UserWord], reading: &str, surface: &str) -> bool {
    user.iter().any(|w| {
        (w.reading.as_str() == reading && w.surface.as_str() == surface)
            || (w.reading.chars().nth(1).is_some()
                && reading.contains(w.reading.as_str())
                && surface.contains(w.surface.as_str()))
    })
}

/// 英字 (ラテン文字) を含む表記か。
fn has_latin_letter(s: &str) -> bool {
    s.chars().any(|c| c.is_ascii_alphabetic() || ('\u{FF21}'..='\u{FF5A}').contains(&c))
}

/// zenz に候補を選ばせず、エンジンの1位 (または専用の候補) をそのまま残すか。
/// 計算・郵便番号・日付/時刻・ユーザー辞書・学習・ジャンル辞書・記号/絵文字・英字・
/// 打ち間違いの直しが1位に来る時と、読みに漢字になりうるかなが無い時は true。
fn zenz_skip(
    cfg: &Config,
    data: &Data,
    hist: &History,
    user: &[UserWord],
    e: &mut Engine,
    reading: &str,
    top: &str,
    sugg: &[(Suggest, String)],
    typo_fixed: bool,
) -> bool {
    if !has_kanji_kana(reading) {
        return true;
    }
    if typo_fixed {
        return true;
    }
    if cfg.show_calc && calc::evaluate(reading).is_some() {
        return true;
    }
    if cfg.show_postal && is_postal_reading(reading) {
        return true;
    }
    if cfg.show_dates
        && (!crate::dates::relative_candidates(reading).is_empty()
            || !crate::extras::time_candidates(reading).is_empty()
            || !crate::extras::era_first_year(reading).is_empty())
    {
        return true;
    }
    if cfg.show_genre && data.genre.contains_key(reading) {
        return true;
    }
    if cfg.learn && (!hist.get(reading).is_empty() || hist.top_ranked(reading).is_some()) {
        return true;
    }
    if e.is_user_word(reading, top) || user_word_hit(user, reading, top) {
        return true;
    }
    if sugg.iter().any(|(k, s)| s.as_str() == top || *k == Suggest::TypoTop) {
        return true;
    }
    if symbolic(top) || has_latin_letter(top) {
        return true;
    }
    if cfg.show_emoji && data.emoji.get(reading).map(|v| v.iter().any(|s| s == top)).unwrap_or(false) {
        return true;
    }
    if cfg.show_kaomoji && data.kaomoji.get(reading).map(|v| v.iter().any(|s| s == top)).unwrap_or(false) {
        return true;
    }
    false
}

/// 変換の前に、打ったキーから作る材料をエンジンに渡す (どちらも直後の1回の変換にだけ効く)。
/// - 英字の打ち分け: 設定で入れた時だけ。キーの並びを渡すのは、読みに英字が残った時・l や x を打った時・
///   打ったキーに大文字の混ざる英字の語の綴りがある時だけ。かなだけの読みに渡すと neko → neko のように
///   打ったままの英字を選んでしまう (shunti IMEで測った結果)。切ってある時は前と同じに、いつも渡す
///   (読みに英字が残った所の打ち間違いの直しに使う)。
/// - 打ち間違いの直し (typo): 打ったキーを1か所打ち直した読みを渡す。今の表で読みに直すので、AZIK・ACTでも合う。
fn prime(e: &mut Engine, cfg: &Config, table: &Table, typed: Option<&Typed>, reading: &str, typo: bool) {
    e.set_latin(cfg.latin, true);
    let Some(t) = typed else { return };
    let n = reading.chars().count();
    if t.all == reading && t.ends.len() == n && (!cfg.latin || latin_wanted(e, table, t, reading)) {
        e.set_keys(&t.keys, &t.ends);
    }
    if typo && t.all.ends_with(reading) {
        let off = t.all.chars().count() - n;
        if let Some(alts) = typo_alts::alt_readings(table, &t.keys, cfg.dvorak, &t.all, off) {
            e.set_alt_readings(&alts, n);
        }
    }
}

fn prime_svc(svc: &mut Services, reading: &str, typo: bool) {
    let (cfg, table, typed) = (svc.cfg, svc.table, svc.typed.clone());
    if let Some(e) = svc.engine.as_deref_mut() {
        prime(e, cfg, table, typed.as_ref(), reading, typo);
    }
}

fn latin_wanted(e: &mut Engine, table: &Table, t: &Typed, reading: &str) -> bool {
    if reading.chars().any(|c| c.is_ascii_alphabetic()) {
        return true;
    }
    // 拡張ローマ字 (AZIK) は l・x をふつうに使うので、それだけでは英字のつもりとみなさない
    if !table.extended() && t.keys.chars().any(|c| matches!(c, 'l' | 'x' | 'L' | 'X')) {
        return true;
    }
    has_latin_word(e, &t.keys)
}

/// 2字目以降に大文字があり小文字も混ざる英字の語 (OpenAI・YouTube・iPhone)。
fn camel(w: &str) -> bool {
    let mut up = false;
    let mut low = false;
    for (i, c) in w.chars().enumerate() {
        if c.is_ascii_uppercase() {
            up |= i > 0;
        } else if c.is_ascii_lowercase() {
            low = true;
        }
    }
    up && low
}

const LATIN_SYMBOLS: &str = "/*@:;,\\_|!\"#$%&'.-+~";

/// 英字の語を引く綴り: 英数字は小文字に、空白は抜き、記号はそのまま。頭が英数字でなければ空。
fn latin_key(keys: &str) -> String {
    let s: Vec<char> = keys.chars().filter(|c| *c != ' ').collect();
    if !s.first().map(|c| c.is_ascii_alphanumeric()).unwrap_or(false) {
        return String::new();
    }
    let mut k = String::new();
    for c in s {
        if c.is_ascii_alphanumeric() {
            k.push(c.to_ascii_lowercase());
        } else if LATIN_SYMBOLS.contains(c) {
            k.push(c);
        } else if c == '・' || c == '･' {
            k.push('/');
        } else {
            return String::new();
        }
    }
    k
}

/// 打ったキーの中に、大文字の混ざる辞書の英字の語の綴り (4字以上) があるか (openai の → OpenAI の)。
fn has_latin_word(e: &mut Engine, keys: &str) -> bool {
    let low: Vec<char> = keys.chars().map(|c| c.to_ascii_lowercase()).collect();
    for i in 0..low.len() {
        for n in 4..=24 {
            if i + n > low.len() {
                break;
            }
            let k = &low[i..i + n];
            if !k.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()) {
                break;
            }
            if camel(&e.latin_word(&k.iter().collect::<String>())) {
                return true;
            }
        }
    }
    false
}

/// 打ったキーが辞書の英字の語に当たる時の表記 (候補の2番目に出す)。
/// 大文字の混ざる語 (OpenAI)・記号を含む語 (Node.js) は打ったキーのままで、打つ時に大文字を混ぜた語 (GitHub) は
/// 打った大文字小文字を写して出す。全部小文字の語・頭だけ大文字の語は日本語の読みとぶつかるので出さない。
fn latin_hit(e: &mut Engine, typed: Option<&Typed>, reading: &str) -> Option<String> {
    let t = typed?;
    if t.all != reading {
        return None;
    }
    let k = latin_key(&t.keys);
    if k.chars().count() < 2 {
        return None;
    }
    let w = e.latin_word(&k);
    if w.is_empty() {
        return None;
    }
    let mixed = t.keys.chars().any(|c| c.is_ascii_uppercase()) && t.keys.chars().any(|c| c.is_ascii_lowercase());
    if mixed {
        // 辞書の書き方 (中点・空白はそのまま) に、打ったキーの大文字小文字だけを写す (T/M/Revolution → T・M・Revolution)
        let keys: Vec<char> = t.keys.chars().filter(|c| *c != ' ').collect();
        let mut ki = 0;
        let mut out = String::new();
        for c in w.chars() {
            if c == ' ' {
                out.push(c);
                continue;
            }
            let kc = keys.get(ki).copied().unwrap_or(c);
            ki += 1;
            out.push(if c.is_ascii_alphabetic() && kc.is_ascii_alphabetic() { kc } else { c });
        }
        return Some(out);
    }
    if camel(&w) || w.chars().any(|c| LATIN_SYMBOLS.contains(c) || c == '・' || c == '･') {
        return Some(w);
    }
    // 小文字だけの英単語 (openai など) も、読みのカタカナが辞書に語として無ければ出す
    // (neko→ネコ・banana→バナナ は辞書にあるので出さない。shunti IME 12/15)
    if k.chars().count() >= 4 && !reading.is_ascii() && !reading.chars().any(|c| c.is_ascii()) && !e.has_word(reading, &crate::text::to_katakana(reading)) {
        return Some(w);
    }
    None
}

/// 大文字を混ぜて打ち、打ったキーと英字の語が大文字小文字まで同じ (OpenAI と打った) か。英語のつもりの印がいちばん強いので1位にする
fn latin_exact(typed: Option<&Typed>, hit: &str) -> bool {
    let Some(t) = typed else { return false };
    let keys: String = t.keys.chars().filter(|c| *c != ' ').collect();
    let bare: String = hit.chars().filter(|c| *c != ' ').collect();
    keys == bare && keys.chars().any(|c| c.is_ascii_uppercase())
}

/// 確定済みの文を文節に区切ったときの境目 (文字の位置)。先頭の0と末尾の文字数を含む。
/// 読みが分かる時はエンジンで文節に区切り、分からない時は字種の境目で区切る。
pub fn clause_bounds(engine: Option<&mut Engine>, left: &str, text: &str, reading: Option<&str>) -> Vec<usize> {
    if text.is_empty() {
        return vec![0];
    }
    if let (Some(e), Some(r)) = (engine, reading) {
        if let Some(b) = bounds_with_engine(e, left, text, r) {
            return b;
        }
    }
    text::class_bounds(text)
}

fn bounds_with_engine(e: &mut Engine, left: &str, text: &str, reading: &str) -> Option<Vec<usize>> {
    e.set_right_ctx("");
    let top = e.convert(left, reading, 1).into_iter().next()?;
    if top != text {
        return None;
    }
    let segs = e.last_segments();
    let pos = e.last_segment_pos();
    let s16: Vec<u16> = text.encode_utf16().collect();
    let r16: Vec<u16> = reading.encode_utf16().collect();
    let total: usize = segs.iter().map(|s| s.surface_len).sum();
    if segs.is_empty() || total != s16.len() || segs.last().map(|s| s.reading_end) != Some(r16.len()) {
        return None;
    }
    let mut offs = vec![0usize];
    let mut acc = 0usize;
    for c in text.chars() {
        acc += c.len_utf16();
        offs.push(acc);
    }
    let char_at = |u: usize| offs.iter().position(|&x| x >= u).unwrap_or(offs.len().saturating_sub(1));
    let mut starts = vec![0usize];
    let mut ss = 0usize;
    let mut in_tail = false;
    for (i, sg) in segs.iter().enumerate() {
        let s = String::from_utf16_lossy(&s16[ss..(ss + sg.surface_len).min(s16.len())]);
        let (lid, _) = pos.get(i).copied().unwrap_or((0, 0));
        let prev_rid = if i > 0 { pos.get(i - 1).map(|p| p.1).unwrap_or(0) } else { 0 };
        let punct = !s.is_empty() && s.chars().all(|c| "。、．，！？!?・…「」『』（）()".contains(c));
        let attach = i > 0 && (pos::class(lid) == b'1' || punct || (pos::class(lid) == b'4' && pos::class(prev_rid) == b'3'));
        let head = i > 0 && !attach && pos::class(prev_rid) == b'2' && !in_tail;
        if !(i > 0 && (attach || head)) {
            if i > 0 {
                let ci = char_at(ss);
                if ci > 0 && *starts.last().unwrap() != ci {
                    starts.push(ci);
                }
            }
            in_tail = false;
        } else if attach {
            in_tail = true;
        }
        ss += sg.surface_len;
    }
    let n = text.chars().count();
    if starts.last() != Some(&n) {
        starts.push(n);
    }
    Some(starts)
}

fn split_clauses(svc: &mut Services, left: String, reading: &str, keys: Option<(String, Vec<i32>)>, learned: bool) -> Vec<Clause> {
    let one = |s: String| vec![Clause { reading: reading.to_string(), surface: s, cands: None, sel: 0, top: 0, folder: None }];
    if let Some((k, ends)) = keys {
        if let Some(kata) = english_katakana(svc.data, &k, reading) {
            return one(kata);
        }
        svc.typed = Some(Typed { keys: k, ends, all: reading.to_string() });
    }
    // 「置換」の時は、変換の結果も直した形にする。文節の読みは打った読みから切り出すので、
    // 直しても打った読みとずれない (ずれる時は下で文節を1つにする)
    let fix = svc.cfg.typo_fix == 2;
    prime_svc(svc, reading, fix);
    let Some(e) = svc.engine.as_deref_mut() else {
        return one(reading.to_string());
    };
    if !svc.right.is_empty() {
        e.set_right_ctx(svc.right);
    }
    if fix {
        e.set_typo(true, 0.0);
    }
    let top = e.convert(&left, reading, 1).into_iter().next();
    let sugg = e.last_suggest();
    let spans = if fix { e.typo_spans() } else { Vec::new() };
    let mut segs = e.last_segments();
    let mut pos = e.last_segment_pos();
    if fix {
        e.set_typo(false, 0.0);
    }
    let Some(mut top) = top else {
        return one(reading.to_string());
    };
    if fix && typo_spans_are_words(svc.data, svc.user, e, reading, &spans) {
        // 打った読みの区間が辞書の語なら、直さずに打った読みの変換にする
        if !svc.right.is_empty() {
            e.set_right_ctx(svc.right);
        }
        top = e.convert(&left, reading, 1).into_iter().next().unwrap_or(top);
        segs = e.last_segments();
        pos = e.last_segment_pos();
    }
    // AI変換 (zenz): 打ち間違いの直しを当てた後の、直していない変換の候補から選び直す。
    // 計算・郵便番号・日付・ユーザー辞書・学習・ジャンル辞書・記号・英字・打ち間違いの直しは
    // zenz に任せず、エンジンの1位を残す
    let typo_fixed = fix && !spans.is_empty();
    let zenz_skip = zenz_skip(svc.cfg, svc.data, svc.hist, svc.user, e, reading, &top, &sugg, typo_fixed)
        || (svc.cfg.latin
            && latin_hit(e, svc.typed.as_ref(), reading)
                .map(|h| h.as_str() == top.as_str() || latin_exact(svc.typed.as_ref(), &h))
                .unwrap_or(false));
    if svc.cfg.zenz && svc.zenz.is_some() && !zenz_skip {
        e.set_typo(false, 0.0);
        prime(e, svc.cfg, svc.table, svc.typed.as_ref(), reading, false);
        if !svc.right.is_empty() {
            e.set_right_ctx(svc.right);
        }
        let nbest = e.convert(&left, reading, svc.cfg.zenz_limit.max(8));
        if !nbest.is_empty() {
            let sel = {
                let z = svc.zenz.as_deref_mut().unwrap();
                z.select(&left, svc.right, reading, &nbest, svc.cfg.zenz_limit)
            };
            // モデルが N-best の外の文を書いた時は使わず、エンジンの1位を残す
            if let Some(i) = sel.from_nbest {
                top = sel.text;
                if i == 0 {
                    segs = e.last_segments();
                    pos = e.last_segment_pos();
                } else {
                    let paths = e.last_paths(i + 1);
                    match paths.get(i) {
                        Some(p) => {
                            segs = path_segments(p);
                            pos = Vec::new();
                        }
                        None => {
                            segs = Vec::new();
                            pos = Vec::new();
                        }
                    }
                }
            }
        }
    }
    let mut out: Vec<Clause> = Vec::new();
    let r16: Vec<u16> = reading.encode_utf16().collect();
    let s16: Vec<u16> = top.encode_utf16().collect();
    let total: usize = segs.iter().map(|s| s.surface_len).sum();
    if segs.is_empty() || total != s16.len() || segs.last().map(|s| s.reading_end) != Some(r16.len()) {
        return one(top);
    }
    // 語を文節にまとめる (自立語 + 付属語)。規則はshunti IMEのgroup_phrasesと同じ
    let (mut rs, mut ss) = (0usize, 0usize);
    let mut in_tail = false;
    for (i, sg) in segs.iter().enumerate() {
        let r = String::from_utf16_lossy(&r16[rs..sg.reading_end]);
        let s = String::from_utf16_lossy(&s16[ss..ss + sg.surface_len]);
        rs = sg.reading_end;
        ss += sg.surface_len;
        let (lid, _) = pos.get(i).copied().unwrap_or((0, 0));
        let prev_rid = if i > 0 { pos.get(i - 1).map(|p| p.1).unwrap_or(0) } else { 0 };
        let punct = s.chars().all(|c| "。、．，！？!?・…「」『』（）()".contains(c));
        let attach = i > 0 && (pos::class(lid) == b'1' || punct || (pos::class(lid) == b'4' && pos::class(prev_rid) == b'3'));
        let head = i > 0 && !attach && pos::class(prev_rid) == b'2' && !in_tail;
        if (attach || head) && !out.is_empty() {
            let last = out.last_mut().unwrap();
            last.reading.push_str(&r);
            last.surface.push_str(&s);
            if attach {
                in_tail = true;
            }
        } else {
            out.push(Clause { reading: r, surface: s, cands: None, sel: 0, top: 0, folder: None });
            in_tail = false;
        }
    }
    // 学習: 読みが同じ文節は、前に選んだ表記にする
    if learned && svc.cfg.learn {
        svc.hist.refresh();
        for c in out.iter_mut() {
            if let Some(s) = svc.hist.get(&c.reading).first() {
                c.surface = s.clone();
            }
        }
    }
    // 順位を上げた語は、変換の最初の候補にする (学習の入切によらない: 利用者が決めたこと)
    if learned {
        for c in out.iter_mut() {
            if let Some(s) = svc.hist.top_ranked(&c.reading) {
                if svc.hist.rank(&c.reading, &c.surface) < svc.hist.rank(&c.reading, &s) {
                    c.surface = s;
                }
            }
        }
    }
    out
}

/// 順位の段の印 (▲▲・▲・▼・▼▼)。0なら空。
pub fn rank_mark(level: i32) -> String {
    if level > 0 {
        "▲".repeat(level as usize)
    } else {
        "▼".repeat((-level) as usize)
    }
}

/// 絵文字・顔文字・記号だけの候補か (かな・漢字・英数字を含まない)。
fn symbolic(s: &str) -> bool {
    !s.is_empty() && !s.chars().any(|c| c.is_alphanumeric() || text::is_kana(c) || ('\u{4e00}'..='\u{9fff}').contains(&c))
}

/// 順位の段で並べ直す (段1つにつき3つ前へ・後ろへ)。並びが同じなら元の順。
fn apply_ranks(hist: &History, reading: &str, v: Vec<Cand>) -> Vec<Cand> {
    let mut keyed: Vec<(f32, usize, Cand)> = v
        .into_iter()
        .enumerate()
        .map(|(i, c)| {
            let lv = hist.rank(reading, &c.text);
            // Mac版と同じく、上げた語は先頭へ (▲▲ が ▲ より前)、下げた語は最後へ
            (i as f32 - lv as f32 * 100000.0, i, c)
        })
        .collect();
    keyed.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal).then(a.1.cmp(&b.1)));
    keyed.into_iter().map(|(_, _, c)| c).collect()
}

/// 文節の候補の一覧。いまの表記を先頭に置く。
fn clause_cands(svc: &mut Services, left: &str, right: &str, reading: &str, current: &str, whole: bool) -> Vec<Cand> {
    let v = clause_cands_raw(svc, left, right, reading, current, whole);
    let mut v = apply_ranks(svc.hist, reading, v);
    let learned = svc.hist.get(reading);
    for c in v.iter_mut() {
        c.learned = learned.iter().any(|s| *s == c.text);
    }
    // 先頭が絵文字・顔文字なら、最初の文字の候補の後ろへ下げる
    if svc.cfg.demote_emoji && v.len() > 1 && symbolic(&v[0].text) && !symbolic(reading) {
        if let Some(i) = v.iter().position(|c| !symbolic(&c.text)) {
            let c = v.remove(i);
            v.insert(0, c);
        }
    }
    if svc.cfg.group_cands {
        v = group_candidates(v);
    }
    v
}

/// 候補の注釈がジャンル辞書の名前で始まるなら、その辞書名。
fn genre_of_note(note: &str) -> Option<&'static str> {
    crate::data::GENRES.iter().map(|(_, g)| *g).find(|g| note.starts_with(g))
}

fn symbol_note(note: &str) -> bool {
    matches!(note, "絵文字" | "顔文字")
}

/// 設定group_candsの並べ替え:
/// ジャンル辞書の候補を辞書ごとにまとめ、最初に出た位置に辞書名の見出し行を置く。
/// 連続した絵文字・顔文字の候補は1つのフォルダ項目にまとめる。
fn group_candidates(v: Vec<Cand>) -> Vec<Cand> {
    let mut grouped: Vec<Cand> = Vec::with_capacity(v.len());
    let mut done: Vec<&'static str> = Vec::new();
    for c in &v {
        let Some(g) = genre_of_note(&c.note) else {
            grouped.push(c.clone());
            continue;
        };
        if done.contains(&g) {
            continue;
        }
        done.push(g);
        grouped.push(Cand::special(g, CandKind::Header));
        for x in &v {
            if genre_of_note(&x.note) == Some(g) {
                grouped.push(x.clone());
            }
        }
    }
    let mut out: Vec<Cand> = Vec::with_capacity(grouped.len());
    let mut i = 0;
    while i < grouped.len() {
        if symbol_note(&grouped[i].note) {
            let mut j = i + 1;
            while j < grouped.len() && symbol_note(&grouped[j].note) {
                j += 1;
            }
            if j - i >= 2 {
                let children: Vec<Cand> = grouped[i..j].to_vec();
                let ty = if children.iter().all(|c| c.note == "絵文字") {
                    "絵文字"
                } else if children.iter().all(|c| c.note == "顔文字") {
                    "顔文字"
                } else {
                    "絵文字・顔文字"
                };
                let label = format!("{}（{}）", ty, children.len());
                out.push(Cand { text: label, note: String::new(), learned: false, rank: 0, kind: CandKind::Folder, children });
            } else {
                out.push(grouped[i].clone());
            }
            i = j;
        } else {
            out.push(grouped[i].clone());
            i += 1;
        }
    }
    out
}

fn clause_cands_raw(svc: &mut Services, left: &str, right: &str, reading: &str, current: &str, whole: bool) -> Vec<Cand> {
    let cfg = svc.cfg;
    let data = svc.data;
    let mut zenz_block = false;
    let mut v: Vec<Cand> = vec![Cand::plain(current)];
    // 計算と郵便番号は、読み全体が式・番号の時だけ前に出す
    if cfg.show_calc {
        if let Some(r) = calc::evaluate(reading) {
            v.insert(0, Cand::with(r.clone(), "計算"));
            push_unique(&mut v, Cand::with(format!("{}={}", text::half_width(reading), r), "式と答え"));
        }
    }
    if cfg.show_postal {
        let digits: String = text::half_width(reading).chars().filter(|c| *c != '-').collect();
        if digits.len() == 7 && digits.chars().all(|c| c.is_ascii_digit()) {
            for (i, a) in data.postal(&digits).into_iter().enumerate() {
                let c = Cand::with(a, "郵便番号");
                if i == 0 {
                    v.insert(0, c);
                } else {
                    push_unique(&mut v, c);
                }
            }
        }
    }
    let learned = if cfg.hide_learned { Vec::new() } else { svc.hist.get(reading).to_vec() };
    for s in learned {
        push_unique(&mut v, Cand::plain(s));
    }
    if let Some(e) = svc.engine.as_deref_mut() {
        if !right.is_empty() {
            e.set_right_ctx(right);
        }
        // エンジンの打ち間違いの直しは、この候補の一覧を作る時だけ入れる。
        // ライブ変換・最初の変換・文節の区切りには入れない。直した読みで区切ると、
        // 文節の読みと打った読みがずれて表示が崩れるため。直した語は「もしかして」として
        // いまの表記 (v の先頭) より後ろに出し、勝手に1位にはしない。
        // エンジンは直した語を印なしで普通の結果に混ぜて返す。そこで直しを切った結果と
        // 入れた結果を比べ、入れた時にだけ出た語を直しとみなす。
        prime(e, cfg, svc.table, svc.typed.as_ref(), reading, false);
        #[allow(unused_mut)]
        let mut res = e.convert(left, reading, 40);
        #[cfg(test)]
        if let Some(x) = EXT_CANDS.with(|m| m.borrow().get(reading).cloned()) {
            res = x;
            if let (Some(c), Some(t)) = (v.iter_mut().find(|c| c.text == current), res.first()) {
                c.text = t.clone();
            }
        }
        let latin_hit = if cfg.latin && whole { latin_hit(e, svc.typed.as_ref(), reading) } else { None };
        let sugg = e.last_suggest();
        // zenz で選んだ表記を先頭に置く処理は、特殊な候補が1位の時は行わない
        let latin_top = latin_hit.as_ref().map(|h| latin_exact(svc.typed.as_ref(), h)).unwrap_or(false);
        zenz_block = cfg.zenz
            && svc.zenz.is_some()
            && !latin_top
            && !zenz_skip(cfg, data, svc.hist, svc.user, e, reading, current, &sugg, false);
        // 3字までの短い読みは隣のキーの打ち直しが別の普通の語になりやすく (ふね→増え・かっこ→過去)、
        // 的外れな直しばかりになったので出さない。出すのも2個まで
        let fixes: Vec<String> = if cfg.typo && cfg.typo_fix >= 1 && reading.chars().count() > 3 {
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
        for (i, s) in res.into_iter().enumerate() {
            // 1位にした打ち間違いの直しには印を付ける (打ったままの形は2位に残る)
            if i == 0 && top_fixed {
                if let Some(c) = v.iter_mut().find(|c| c.text == s) {
                    c.note = "もしかして".into();
                    continue;
                }
                push_unique(&mut v, Cand::with(s, "もしかして"));
            } else {
                push_unique(&mut v, Cand::plain(s));
            }
        }
        drop_mixed_junk(&mut v);
        // 提案の口に出たものを候補に戻す (日付・住所は自前で出すので入れない)
        for (k, s) in sugg {
            match k {
                Suggest::Typo => {
                    let at = v.len().min(2);
                    if !v.iter().any(|c| c.text == s) {
                        v.insert(at, Cand::with(s, "もしかして"));
                    }
                }
                Suggest::English => push_unique(&mut v, Cand::with(s, "英語")),
                Suggest::Symbol if cfg.show_emoji || cfg.show_kaomoji => push_unique(&mut v, Cand::plain(s)),
                _ => {}
            }
        }
        // 英字の打ち分け: 打ったキーが辞書の英字の語に当たる時は2番目に (shunti IMEと同じ)
        if let Some(h) = latin_hit {
            // 下の方にあっても引き上げる (OpenAI がエンジンの英字の候補として5番目に出ていた)
            let at = if latin_exact(svc.typed.as_ref(), &h) { 0 } else { 1 };
            v.retain(|c| c.text != h);
            v.insert(v.len().min(at), Cand::plain(h));
        }
        // 直した語は3番目あたりに入れる (先頭は打ったままの形のまま)
        let mut at = v.len().min(3);
        for s in fixes {
            if !v.iter().any(|c| c.text == s) {
                v.insert(at, Cand::with(s, "もしかして"));
                at += 1;
            }
        }
    }
    // 打ち間違いの直し (Mac版の「もしかして」): ユーザ辞書と学習した語から、
    // 読みが1字違いの物を候補にする (エンジンの直しは上で候補の一覧にだけ入れる)。
    if cfg.typo {
        let mut typo: Vec<String> = Vec::new();
        for w in svc.user {
            if w.reading != reading
                && !w.reading.starts_with(reading)
                && crate::extras::within_one(&w.reading, reading)
                && !typo.contains(&w.surface)
            {
                typo.push(w.surface.clone());
            }
        }
        for s in svc.hist.near(reading) {
            if !typo.contains(&s) {
                typo.push(s);
            }
        }
        for s in typo {
            if !v.iter().any(|c| c.text == s) {
                v.push(Cand::with(s, "もしかして"));
            }
        }
    }
    if cfg.show_genre {
        if let Some(ws) = data.genre.get(reading) {
            // 本家2.797と同じく、読み全体がジャンル辞書の語と一致したら、その語を注釈つきで1番目から並べる
            // (ほうそうし→方相氏、あみ→Amy。普通の変換で1番目に出た語でも注釈を付けて上に置く)。ライブ変換には混ぜない
            let mut at = 0;
            for w in ws {
                let note = if w.hint.is_empty() { w.genre.to_string() } else { format!("{}・{}", w.genre, w.hint) };
                if let Some(i) = v.iter().position(|c| c.text == w.surface) {
                    if i < at {
                        continue;
                    }
                    v.remove(i);
                }
                v.insert(at, Cand::with(w.surface.clone(), note));
                at += 1;
            }
        }
    }
    if cfg.show_dates {
        for s in crate::dates::relative_candidates(reading) {
            push_unique(&mut v, Cand::with(s, "日付"));
        }
        for s in crate::extras::time_candidates(reading) {
            push_unique(&mut v, Cand::with(s, "時刻"));
        }
        for s in crate::extras::era_first_year(reading) {
            push_unique(&mut v, Cand::with(s, "日付"));
        }
    }
    if cfg.show_letters {
        if let Some(ls) = data.letters.get(reading) {
            for s in ls {
                push_unique(&mut v, Cand::with(s.clone(), letter_note(s)));
            }
        }
    }
    if cfg.show_numbers {
        for s in crate::extras::unit_candidates(reading) {
            push_unique(&mut v, Cand::with(s, "単位"));
        }
        for s in calc::number_forms(reading) {
            push_unique(&mut v, Cand::with(s, "数字"));
        }
    }
    if cfg.show_variants {
        // Mac版と同じく、元の候補のすぐ後ろに入れる (上から9個の候補について)
        let mut i = 0;
        let mut seen = 0;
        while i < v.len() && seen < 9 {
            seen += 1;
            let forms: Vec<String> = data.variant_forms(&v[i].text).into_iter().filter(|s| !v.iter().any(|c| &c.text == s)).collect();
            let at = i + 1;
            for (k, s) in forms.into_iter().enumerate() {
                v.insert(at + k, Cand::with(s, VARIANT_NOTE));
                i += 1;
            }
            i += 1;
        }
    }
    // 英語・シソーラスの候補 (設定でオンの時。Mac版と同じく末尾の側に)
    if cfg.show_english {
        for w in data.english(current).into_iter().chain(data.english(reading)).take(4) {
            push_unique(&mut v, Cand::with(w, ENGLISH_NOTE));
        }
    }
    if cfg.show_synonyms {
        for w in data.synonyms(current).into_iter().take(6) {
            push_unique(&mut v, Cand::with(w, THESAURUS_NOTE));
        }
    }
    push_unique(&mut v, Cand::with(reading, "ひらがな"));
    push_unique(&mut v, Cand::with(text::to_katakana(reading), "カタカナ"));
    if whole || reading.chars().count() > 1 {
        if cfg.show_emoji {
            if let Some(es) = data.emoji.get(reading) {
                for s in es {
                    push_unique(&mut v, Cand::with(s.clone(), "絵文字"));
                }
            }
        }
        if cfg.show_kaomoji {
            if let Some(ks) = data.kaomoji.get(reading) {
                for s in ks {
                    push_unique(&mut v, Cand::with(s.clone(), "顔文字"));
                }
            }
        }
    }
    if zenz_block && !current.is_empty() {
        // zenz で選んだ表記は候補の先頭に置き、同じ表記を重ねない
        if let Some(i) = v.iter().position(|c| c.kind == CandKind::Normal && c.text == current) {
            if i != 0 {
                let c = v.remove(i);
                v.insert(0, c);
            }
        } else {
            v.insert(0, Cand::plain(current));
        }
        let mut seen = std::collections::HashSet::new();
        v.retain(|c| c.kind != CandKind::Normal || seen.insert(c.text.clone()));
    }
    v
}

/// F6〜F10の形: ひらがな・カタカナ・半角カタカナ・全角英数・半角英数 (英数は小文字・大文字・先頭だけ大文字)。
fn fkey_forms(reading: &str, keys: &str) -> Vec<Cand> {
    let latin = if keys.is_empty() { text::half_width(reading) } else { keys.to_string() };
    let lower = latin.to_lowercase();
    let upper = latin.to_uppercase();
    let mut cap = lower.clone();
    if let Some(f) = cap.get(..1) {
        cap = format!("{}{}", f.to_uppercase(), &cap[1..]);
    }
    vec![
        Cand::with(text::to_hiragana(reading), "ひらがな"),
        Cand::with(text::to_katakana(reading), "カタカナ"),
        Cand::with(text::to_half_katakana(reading), "半角カタカナ"),
        Cand::with(text::full_width(&lower), "全角英数"),
        Cand::with(text::full_width(&upper), "全角英数"),
        Cand::with(text::full_width(&cap), "全角英数"),
        Cand::with(lower, "半角英数"),
        Cand::with(upper, "半角英数"),
        Cand::with(cap, "半角英数"),
    ]
}

fn fkey_index(n: u8, cycle: &mut (u8, usize), forms: &[Cand]) -> usize {
    let base = match n {
        6 => 0,
        7 => 1,
        8 => 2,
        9 => 3,
        _ => 6,
    };
    if n >= 9 {
        // 続けて押すと 小文字 → 大文字 → 先頭だけ大文字
        if cycle.0 == n {
            cycle.1 = (cycle.1 + 1) % 3;
        } else {
            *cycle = (n, 0);
        }
        let mut i = base + cycle.1;
        // 同じ形が続くなら飛ばす
        while i > base && forms[i].text == forms[base].text {
            i -= 1;
        }
        return i;
    }
    *cycle = (n, 0);
    base
}

/// 英字・ギリシャ文字の候補の注記 (Mac版と同じ)。
fn letter_note(s: &str) -> &'static str {
    let mut it = s.chars();
    match (it.next(), it.next()) {
        (Some('ς'), None) => "全角ギリシャ文字（小文字・語末形）",
        (Some(c), None) if ('Α'..='Ω').contains(&c) => "全角ギリシャ文字（大文字）",
        (Some(c), None) if ('α'..='ω').contains(&c) => "全角ギリシャ文字（小文字）",
        _ => "文字",
    }
}

#[cfg(test)]
mod latin_helper_tests {
    use super::*;

    #[test]
    fn camel_cases() {
        assert!(camel("OpenAI"));
        assert!(camel("iPhone"));
        assert!(camel("YouTube"));
        assert!(!camel("same"));
        assert!(!camel("Radon"));
        assert!(!camel("ZETTON"));
        assert!(!camel(""));
    }

    #[test]
    fn latin_key_cases() {
        assert_eq!(latin_key("GitHub"), "github");
        assert_eq!(latin_key("Node.js"), "node.js");
        assert_eq!(latin_key("T M"), "tm");
        assert_eq!(latin_key("a・b"), "a/b");
        assert_eq!(latin_key(".js"), "");
        assert_eq!(latin_key("かな"), "");
    }
}


/// ライブ変換で、変換し直す末尾の字数の最小 (遅いPC)。shunti IMEと同じ
/// 打ち間違いを直した時に、どのキーを直したかを探す時間の上限 (ミリ秒)
const FIX_BUDGET_MS: u128 = 30;
const KEEP: usize = 8;
/// 速いPCで変換し直す末尾の字数の上限 (モデルが学んだ読みの長さ)
const KEEP_MAX: usize = 32;
static LIVE_KEEP: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// 試験用: 前の語を使い回さない (直す前と比べる)
pub(crate) static NO_REUSE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// ライブ変換で変換し直す末尾の字数 (まだ測っていなければ0)。
fn live_keep() -> usize {
    LIVE_KEEP.load(std::sync::atomic::Ordering::Relaxed)
}

/// 変換の速さを測って、変換し直す末尾の字数を決める (最初の1回だけ)。1回の変換が40msに収まる長さを
/// KEEP〜KEEP_MAXで (時間は読みの長さにほぼ比例する)。shunti IMEと同じ決め方
fn calibrate(svc: &mut Services) {
    let Some(e) = svc.engine.as_deref_mut() else { return };
    const R: &str = "きょうはとてもいいてんきなのでこうえんまでさんぽにいってみようとおもいます";
    const BUDGET_MS: f64 = 40.0;
    let mut best = f64::MAX;
    for i in 0..3 {
        let t = std::time::Instant::now();
        e.convert("", R, 1);
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        if i > 0 {
            best = best.min(ms); // 1回目は温まりを含むので数えない
        }
    }
    let n = if best > 0.0 { (R.chars().count() as f64 * BUDGET_MS / best) as usize } else { KEEP_MAX };
    LIVE_KEEP.store(n.clamp(KEEP, KEEP_MAX), std::sync::atomic::Ordering::Relaxed);
}

/// エンジンの語の区切り (UTF-16の位置) を (読み, 表記) の並びに。表記をつないで top にならなければ全体を1語に
fn split_segments(kana: &str, top: &str, segs: &[tzk_kkc::Segment]) -> Vec<(String, String)> {
    let k: Vec<u16> = kana.encode_utf16().collect();
    let t: Vec<u16> = top.encode_utf16().collect();
    let (mut r, mut s, mut out) = (0usize, 0usize, Vec::new());
    for g in segs {
        if g.reading_end < r || g.reading_end > k.len() || s + g.surface_len > t.len() {
            return vec![(kana.to_string(), top.to_string())];
        }
        out.push((String::from_utf16_lossy(&k[r..g.reading_end]), String::from_utf16_lossy(&t[s..s + g.surface_len])));
        r = g.reading_end;
        s += g.surface_len;
    }
    if r != k.len() || s != t.len() {
        return vec![(kana.to_string(), top.to_string())];
    }
    out
}

/// zenz が選んだ経路の語の区切り (kkc の last_paths)。
fn path_segments(path: &Path16) -> Vec<tzk_kkc::Segment> {
    path.words
        .iter()
        .map(|(end, surface)| tzk_kkc::Segment { reading_end: *end, surface_len: surface.len() })
        .collect()
}

/// zenz が選んだ候補の、ライブ変換用の語の区切り (読み, 表記)。
fn zenz_tail_segs(e: &mut Engine, kana: &str, sel: &Selected, idx: usize) -> Vec<(String, String)> {
    if idx == 0 {
        let segs = e.last_segments();
        split_segments(kana, &sel.text, &segs)
    } else {
        let paths = e.last_paths(idx + 1);
        match paths.get(idx) {
            Some(p) => split_segments(kana, &sel.text, &path_segments(p)),
            None => vec![(kana.to_string(), sel.text.clone())],
        }
    }
}

#[cfg(test)]
thread_local! {
    /// 試験用: 読み → エンジンの候補の差し替え (zenzの候補にTuinazooKeyの候補の機能を重ねて、擬似的なMac版にする)
    pub(crate) static EXT_CANDS: std::cell::RefCell<std::collections::HashMap<String, Vec<String>>> = Default::default();
}

fn is_hira(c: char) -> bool {
    ('ぁ'..='ゖ').contains(&c)
}
fn is_kata(c: char) -> bool {
    ('ァ'..='ヶ').contains(&c)
}
fn is_kanji(c: char) -> bool {
    ('一'..='鿿').contains(&c) || ('々'..='〇').contains(&c)
}

/// エンジンが候補の一覧を埋めるために出す、混ぜ書きの崩れた形を落とす。上に正しい形がある時だけ。
/// - 末尾の仮名を当て字の漢字にした形 (はじめ手・以降野・の奴派・アレだよ菜)
/// - 平仮名に直すと上の候補と同じになる、末尾が半端なカタカナの形 (はジメテ・アレだよナ・たイプ)
/// 擬似Mac版 (azooKey + zenz) との比べで、上位9個にこの形が多く入っていた (2026-12-17)
fn drop_mixed_junk(v: &mut Vec<Cand>) {
    let mut keep: Vec<Cand> = Vec::with_capacity(v.len());
    for c in v.drain(..) {
        // 上位3個は落とさない (日本ハムのような、短いカタカナで終わる語もある)
        let junk = keep.len() >= 3 && c.note.is_empty() && is_mixed_junk(&c.text, &keep);
        if !junk {
            keep.push(c);
        }
    }
    *v = keep;
}

fn is_mixed_junk(s: &str, above: &[Cand]) -> bool {
    let ch: Vec<char> = s.chars().collect();
    let n = ch.len();
    if n < 2 {
        return false;
    }
    // 末尾の1〜2字の漢字が、上の候補の末尾の仮名を1字ずつ置き換えただけの当て字 (右はじ→右は自)。
    // 仮名2字を漢字1字にした形 (右はじ→右端) は本当の語のことが多いので落とさない (2026-12-18、右端が消えていた)
    for k in 1..=2usize.min(n - 1) {
        if !ch[n - k..].iter().all(|c| is_kanji(*c)) {
            break;
        }
        let head: String = ch[..n - k].iter().collect();
        if above.iter().any(|a| {
            a.text.strip_prefix(head.as_str()).map(|t| {
                let m = t.chars().count();
                m == k && t.chars().all(is_hira)
            }) == Some(true)
        }) {
            return true;
        }
    }
    // 末尾のカタカナが平仮名の後に半端に付いた形
    let tail_kata = ch.iter().rev().take_while(|c| is_kata(**c) || **c == 'ー').count();
    // 漢字や平仮名の後に、1〜3字のカタカナが末尾に付いた形 (以降ノ・の奴ハ・派ジメテ)
    if (1..=3).contains(&tail_kata) && tail_kata < n && !is_kata(ch[n - tail_kata - 1]) && ch[n - tail_kata - 1] != 'ー' {
        return true;
    }
    let mixed_tail = tail_kata >= 1 && tail_kata < n && is_hira(ch[n - tail_kata - 1]);
    let lone_kata = ch.windows(3).any(|w| is_hira(w[0]) && is_kata(w[1]) && is_hira(w[2]))
        || (n >= 2 && is_kata(ch[0]) && is_hira(ch[1]) && ch.iter().filter(|c| is_kata(**c)).count() == 1);
    if mixed_tail || lone_kata {
        let norm = text::to_hiragana(s);
        if above.iter().any(|a| text::to_hiragana(&a.text) == norm) {
            return true;
        }
    }
    false
}

/// 英単語のつもりで打ってローマ字として読み切れなかった時 (top → とp)、その英単語のカタカナ語 (トップ)。
/// 打ったのが英小文字だけの3字以上で、読みの末尾に読み切れない英字が残っている時だけ (本家2.797の「top→トップ変換」)
fn english_katakana(data: &Data, keys: &str, reading: &str) -> Option<String> {
    if keys.chars().count() < 3 || !keys.chars().all(|c| c.is_ascii_lowercase()) {
        return None;
    }
    if !reading.chars().last().map(|c| c.is_ascii_alphabetic()).unwrap_or(false) {
        return None;
    }
    data.katakana_of_english(keys)
}
