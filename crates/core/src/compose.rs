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
use crate::voicing;
use list::{DATE_NOTE, RULED_NOTE};
use select::{Conv, Cut, Fixed, Op};
use std::time::{Duration, Instant};
use tzk_kkc::{Engine, Path16, Suggest};
use tzk_zenz::{Selected, Zenz};

mod list;
mod misheard;
mod select;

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
    /// 予測の行をクリックした (上から0番)。打鍵ではない
    Row(u8),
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
    /// 新字体を優先する: 旧字体・異体字を含む候補を後ろへ回す (本家2.877)
    pub new_kanji: bool,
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
    /// キーボード配列の読み替え (打ち間違いの隣のキーを物理キーで見る)
    pub layout: crate::keymap::Layout,
    /// 変換中の候補で、ジャンル辞書を見出し行つきにまとめ、絵文字・顔文字をフォルダにまとめる
    pub group_cands: bool,
    /// かなの直後の「"」で、濁点・半濁点を付け外しする (濁点サイクル)
    pub voicing: bool,
    /// 濁点サイクルで、普通に打てる字 (が など) も出す
    pub voicing_all: bool,
    /// AI変換 (zenz) で候補を検証する
    pub zenz: bool,
    /// zenz が候補を評価する回数の上限
    pub zenz_limit: usize,
    /// 再変換した時、候補の最後に「書き換えする」を出す
    pub paraphrase: bool,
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
            new_kanji: true,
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
            layout: crate::keymap::Layout::Qwerty,
            group_cands: false,
            voicing: true,
            voicing_all: true,
            zenz: true,
            zenz_limit: 5,
            paraphrase: false,
        }
    }
}

/// 最後のキーから、zenz に選び直させるまで待つ時間 (ミリ秒)。
pub const ZENZ_DEFER_MS: u32 = 200;

/// キーの返事の中で zenz を待つ長さ。PCが重くて間に合わない時は、エンジンの変換で進む (試験では待つ)。
const ZENZ_KEY_WAIT: Option<std::time::Duration> = if cfg!(test) { None } else { Some(std::time::Duration::from_millis(500)) };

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
    /// ライブ変換の zenz を打鍵の間に待たない (止まった時に別で選び直す)
    pub zenz_defer: bool,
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
/// 打ち間違いを直した候補の印
pub const MAYBE_NOTE: &str = "もしかして";
/// Ctrl+Shift+Eで足した英語の候補の印 (候補ウィンドウが「半角」を足して「英語 ・ 半角」と出す)
pub const ENGLISH_NOTE: &str = "英語";
/// Ctrl+Shift+Aで足したシソーラスの候補の印 (Mac版は朱の字で出す)
pub const THESAURUS_NOTE: &str = "シソーラス ▶";
/// 開いた絵文字・顔文字フォルダの中で、元の候補に戻る行の文言
pub const CLOSE_FOLDER: &str = "フォルダを閉じる";
/// 再変換した時の、言い換え案のパネルを開く行の文言
pub const REWRITE: &str = "書き換えする";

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
    /// 再変換した時の、一覧の最後の「書き換えする」行 (決めると言い換え案のパネルを開く)
    Rewrite,
}

#[derive(Clone, Debug, Default, PartialEq)]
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
    /// 読みの先頭から何字ぶんの候補か (入力の芯の中だけで使う)
    pub used: usize,
    /// もしかしての候補の、直した読み (分からなければ空)。声の1段目の候補と予測では、その語の読み
    pub fixed: String,
}

impl Cand {
    fn plain(t: impl Into<String>) -> Cand {
        Cand::with(t, "")
    }
    fn with(t: impl Into<String>, note: impl Into<String>) -> Cand {
        Cand { text: t.into(), note: note.into(), ..Cand::default() }
    }
    fn special(t: impl Into<String>, kind: CandKind) -> Cand {
        Cand { kind, ..Cand::with(t, "") }
    }
    fn used(mut self, n: usize) -> Cand {
        self.used = n;
        self
    }
    /// 打ち間違いを直した候補
    fn maybe(t: impl Into<String>, fixed: impl Into<String>) -> Cand {
        Cand { fixed: fixed.into(), ..Cand::with(t, MAYBE_NOTE) }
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

/// 候補ウィンドウに出している物。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ListKind {
    /// 変換の候補
    #[default]
    Convert,
    /// 予測 (番号・注釈・下の帯は無し)
    Predict,
    /// 選んだ文に使う道具の一覧
    Tools,
    /// 声で入れた文の1段目 (どの語として聞き取ったか)。どの行にも、開くと2段目がある
    Heard,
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
    pub kind: ListKind,
}

impl CandView {
    /// 予測の一覧。sel が行数以上なら、どの行も選んでいない。
    pub fn predict(items: Vec<Cand>, sel: usize) -> CandView {
        CandView { items, sel, top: 0, page_size: 9, title: "予測".into(), foot: String::new(), grouped: false, kind: ListKind::Predict }
    }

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
    /// 打っている間に出す予測 (何も選んでいない時だけ。Tabで選び始めると cands に移る)
    pub pred: Vec<String>,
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

/// 聞き取った1語 (音声入力)。品詞の左右の番号は、文節に分けるのに使う。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Heard {
    pub text: String,
    pub reading: String,
    pub lid: i32,
    pub rid: i32,
    /// この語から始まる所の、別の聞き方 (聞き違いの候補)
    pub others: Vec<Misheard>,
}

/// 別の聞き方。was (その語からつないだ表記) を text に置き換える。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Misheard {
    pub was: String,
    pub text: String,
    pub reading: String,
    /// 聞き取った文との差 (小さいほど近い)
    pub cost: i32,
}

impl Heard {
    /// 読み。無ければ表記のまま
    fn said(&self) -> &str {
        if self.reading.is_empty() {
            &self.text
        } else {
            &self.reading
        }
    }
}

/// 変換した文節。
#[derive(Clone, Debug)]
struct Clause {
    reading: String,
    surface: String,
}

/// 読みの1字と、それを打ったキー (カーソルより後ろの読み・選び終えた文節の読み)。
#[derive(Clone, Debug)]
struct Uc {
    ch: char,
    keys: String,
    /// 見えている表記のまま持っている語の番号 (Composer::keptの、1から数えた位置)。読みの字なら0
    word: u32,
}

impl Uc {
    fn new(ch: char) -> Uc {
        Uc { ch, keys: String::new(), word: 0 }
    }
}

#[derive(Default)]
pub struct Composer {
    /// 選び終えた文節 (候補を選んで→などで決めた分)
    fixed: Vec<Fixed>,
    /// その後ろの読みの、カーソルより前
    head: Romaji,
    /// カーソルより後ろの読み (入力中にカーソルを戻した時)
    tail: Vec<Uc>,
    live: Option<String>,
    /// tail のライブ変換 (カーソルの前とは別に変換する)
    tail_live: Option<String>,
    /// カーソルの前後を別々に変換した時の、前と後ろの語の区切り (読み, 表記)
    split_segs: (Vec<(String, String)>, Vec<(String, String)>),
    /// ライブ変換がオフの時の、変換した形だけを見せている段 (再変換の直後も)
    preview: Option<Vec<Clause>>,
    /// 選ぶのをEscでやめた直後。選び終えた文節があれば、次の字で全部を確定する
    after_esc: bool,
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
    /// 打っている読みの続きの予測 (読み, 表記) と、引いた時の読み
    pred: Vec<(String, String)>,
    pred_of: String,
    commit: Option<String>,
    /// 確定した文の読み (再変換に使う)
    commit_reading: String,
    /// この入力で打った英字 (巻物にローマ字として出す)
    typed: String,
    /// この入力で押したキーの数 (巻物の「打鍵」)
    strokes: usize,
    /// 再変換した文を編集している時の状態 (本家2.797の再変換の動き)
    reconv: Option<ReconvEdit>,
    /// 確定の取り消しで戻した文から始まった入力か
    undone: bool,
    /// 声で入れた文 (聞き違いの候補を出すのに使う)
    spoken: Option<misheard::Spoken>,
    /// 声の入った文で、表記のまま持っている語。変換する時に、ここから読みに戻す
    kept: Vec<Heard>,
    /// 文節の削除の控え (古い順)。全部消して空になった後も、次の入力までは持つ
    cuts: Vec<Cut>,
    /// ライブ変換の zenz の結果 (読み, 左の文脈, 右の文脈, 表記, 語の区切り)
    zenz_live: Option<(String, String, String, String, Vec<(String, String)>)>,
    /// 直近に zenz が選び直した語の区切りと、その時の左の文脈 (次の字でも表記を保つ)
    zenz_refined: Option<(String, Vec<(String, String)>)>,
    /// 遅らせた zenz の評価に渡す材料 (zenz_job が取り出す)
    zenz_pending: Option<ZenzPending>,
    /// 打鍵の返事で、止まったら zenz に選び直させるか
    refine_wanted: bool,
    /// いまのライブ変換を、zenzがまだ選び直していない
    zenz_due: bool,
    /// キー・リセットごとに進む番号 (古い zenz の結果を捨てる)
    gen: u64,
}

/// 遅らせた zenz の評価に渡す材料。
#[derive(Clone)]
struct ZenzPending {
    generation: u64,
    left: String,
    left_ctx: String,
    right: String,
    reading: String,
    full: String,
    pre_s: String,
    pre_segs: Vec<(String, String)>,
    typed: Option<Typed>,
    limit: usize,
}

/// 背景で選ばせる zenz の材料。作った時の状態をすべて持ち、古くなっていたら適用しない。
#[derive(Clone, Debug)]
pub struct ZenzJob {
    pub left: String,
    pub right: String,
    pub reading: String,
    pub nbest: Vec<String>,
    pub limit: usize,
    pub generation: u64,
    full: String,
    left_ctx: String,
    pre_s: String,
    pre_segs: Vec<(String, String)>,
    /// nbest の各候補の語の区切り (読み, 表記)
    tails: Vec<Vec<(String, String)>>,
}

/// 再変換した文の上での直前の操作。
#[derive(Clone, Copy, Debug, PartialEq)]
enum ReconvEdit {
    /// 変換し直した直後。待ち時間の内に打った字は後ろに足す
    Fresh(Instant),
    /// 矢印・修飾キーで動いた後。打った字は文中に挿入する
    Moved,
    /// 削除だけした後。待ち時間を過ぎて文の終わりで打ったら、全文を確定して次の文へ
    Deleted(Instant),
    /// 文中に打ち足している間。最後に打ってからの時間を見る
    Typing(Instant),
    /// 確定の取り消しで戻した直後 (変えずに一覧を開いている間も)。待ち時間の内に打った字は後ろに足す
    Undone(Instant),
}

/// 文中に打ち足している間の待ち時間。設定の2倍で、3秒まで (設定が3秒より長ければ設定の時間。本家2.873と同じ)
pub(crate) fn typing_wait(wait: Duration) -> Duration {
    (wait * 2).min(wait.max(Duration::from_secs(3)))
}

/// 未確定の文の中で改行を表す印 (改行と同じく、UTF-16で1字)
pub const NEW_LINE: &str = "⏎";

impl Composer {
    pub fn new() -> Composer {
        Composer::default()
    }

    pub fn is_empty(&self) -> bool {
        self.fixed.is_empty() && self.nothing_left()
    }

    /// 選び終えた文節の後ろに読みが無いか。
    fn nothing_left(&self) -> bool {
        self.head.is_empty() && self.tail.is_empty() && self.conv.is_none()
    }

    /// 変換の候補を選んでいるか。予測を選んでいる間は、本家と同じくまだ打っている途中。
    pub fn is_converting(&self) -> bool {
        self.conv.as_ref().map(|c| !c.predict).unwrap_or(false)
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
        self.start_preview(svc);
        if self.preview.is_some() {
            self.reconv = Some(ReconvEdit::Fresh(Instant::now()));
        }
    }

    /// 確定した文を、未確定の文に戻す (確定の取り消し)。words は (表記, 読み) の並びで、読みが空の所は推定する。
    /// 何か変えるまでは、戻した形のまま見せる。
    pub fn restore(&mut self, words: &[(String, String)], svc: &mut Services) {
        let mut text = String::new();
        let mut reading = String::new();
        for (s, r) in words {
            text.push_str(s);
            reading.push_str(&if r.is_empty() { read_back(s, svc) } else { r.clone() });
        }
        if text.is_empty() || reading.is_empty() {
            return;
        }
        self.set_reading(&reading);
        self.preview = Some(vec![Clause { reading, surface: text }]);
        self.reconv = Some(ReconvEdit::Undone(Instant::now()));
        self.undone = true;
    }

    /// 確定の取り消しで戻したまま、まだ何も変えていないか (続けて取り消すと、前の確定分まで戻せる)。
    pub fn is_undone(&self) -> bool {
        matches!(self.reconv, Some(ReconvEdit::Undone(_))) && self.preview.is_some() && self.conv.is_none() && self.fixed.is_empty()
    }

    /// 音声入力で聞き取った文を、未確定の文にする。文節ごとに選び直せて、Enterでそのまま確定できる。
    /// 打っている途中の文があれば、そのカーソルの所に入れる。
    pub fn hear(&mut self, words: &[Heard], svc: &mut Services) {
        let words: Vec<Heard> = words.iter().filter(|w| !w.text.is_empty()).cloned().collect();
        if words.is_empty() {
            return;
        }
        self.gen = self.gen.wrapping_add(1);
        self.zenz_pending = None;
        self.refine_wanted = false;
        if self.is_empty() {
            let mut reading = String::new();
            let mut ends = Vec::with_capacity(words.len());
            for w in &words {
                reading.push_str(w.said());
                ends.push((u16len(&reading), w.text.clone()));
            }
            let pos: Vec<(i32, i32)> = words.iter().map(|w| (w.lid, w.rid)).collect();
            self.set_reading(&reading);
            self.preview = Some(phrases(&reading, &ends, &pos));
            self.spoken = Some(misheard::Spoken::new(&words));
            self.reconv = Some(ReconvEdit::Fresh(Instant::now()));
            return;
        }
        if self.conv.is_none() && self.preview.is_none() && !self.head.shown_pending().is_empty() {
            self.head.flush(svc.table);
            self.update_live(svc);
        }
        // 候補を選んでいなければ、カーソルより後ろの字の前に入れる
        let back = if self.conv.is_none() { self.shown().1.chars().count() } else { 0 };
        // 打ってあった文も、これからは語ごとに読みを控えて持つ
        self.spoken.get_or_insert_with(|| misheard::Spoken::new(&[]));
        self.edit_shown(false);
        let mut units = self.units();
        let at = if back > 0 { units.len() - back } else { self.head.units.len() };
        let new: Vec<Uc> = words.into_iter().flat_map(|w| self.keep(w)).collect();
        let to = at + new.len();
        units.splice(at..at, new);
        self.put_units(units, Some(to));
        self.pred.clear();
        self.pred_of.clear();
        self.reconv = Some(ReconvEdit::Typing(Instant::now()));
    }

    pub fn reset(&mut self) {
        let r = std::mem::take(&mut self.commit_reading);
        let g = self.gen.wrapping_add(1);
        *self = Composer::default();
        self.gen = g;
        self.commit_reading = r;
    }

    /// いま打っている読みの字数 (計測用)。
    pub fn last_reading_len(&self) -> usize {
        self.reading().chars().count()
    }

    /// 選び終えた文節の後ろの読み。
    fn reading(&self) -> String {
        let mut s = self.head.kana();
        s.extend(self.tail.iter().map(|u| u.ch));
        s
    }

    /// ライブ変換の結果を捨てる。
    fn clear_live(&mut self) {
        self.live = None;
        self.live_kana.clear();
        self.live_segs.clear();
        self.live_fix = None;
        self.live_whole = false;
        self.tail_live = None;
        self.zenz_due = false;
    }

    /// 選び終えた文節の後ろの、いま見えている形 (カーソルの前, 後ろ)。
    fn shown(&self) -> (String, String) {
        if let Some(p) = &self.preview {
            return (surfaces(p), String::new());
        }
        let head = match &self.live {
            Some(l) if self.live_whole => l.clone(),
            Some(l) => format!("{l}{}", self.head.shown_pending()),
            None => self.head.display(),
        };
        let tail = self.tail_live.clone().unwrap_or_else(|| self.tail.iter().map(|u| u.ch).collect());
        (head, tail)
    }

    fn body_text(&self) -> String {
        let (head, tail) = self.shown();
        head + &tail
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
        // 未確定の文に改行を入れると止まるアプリがあるので、確定するまでは印で見せる
        for s in [&mut v.text, &mut v.reading].into_iter().chain(v.cands.iter_mut().flat_map(|c| c.items.iter_mut().map(|i| &mut i.text))) {
            if s.contains('\n') {
                *s = s.replace('\n', NEW_LINE);
            }
        }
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
        let mut v = View::default();
        let put = |v: &mut View, s: &str, kind: SpanKind| {
            if !s.is_empty() {
                let start = u16len(&v.text);
                v.spans.push(Span { start, len: u16len(s), kind });
                v.text.push_str(s);
            }
        };
        for f in &self.fixed {
            put(&mut v, &f.text, SpanKind::Converted);
        }
        v.reading = self.fixed_reading();
        let (predict, conv) = match &self.conv {
            Some(c) if c.predict => (Some(c), None),
            c => (None, c.as_ref()),
        };
        if let Some(c) = conv {
            v.anchor = u16len(&v.text);
            put(&mut v, &c.text, SpanKind::Focus);
            put(&mut v, &c.rest_text(), SpanKind::Converted);
            v.caret = u16len(&v.text);
            v.reading.push_str(&self.reading());
            v.cands = Some(CandView {
                items: c.list.items.clone(),
                sel: c.list.sel,
                top: c.list.top,
                page_size: cfg.page_size.max(1),
                title: self.selected_reading(),
                foot: match c.hearing() && self.foot.is_empty() {
                    true => format!("『{}』　Enter：この語の変換候補を開く", self.selected_reading()),
                    false => self.foot.clone(),
                },
                grouped: cfg.group_cands,
                kind: if c.hearing() { ListKind::Heard } else { ListKind::Convert },
            });
            return v;
        }
        // 予測のウィンドウは、打っている読みの先頭に合わせる
        if let Some(c) = predict {
            v.anchor = u16len(&v.text);
            v.cands = Some(CandView::predict(c.list.items.clone(), c.list.sel));
        } else if self.preview.is_none() && !self.pred.is_empty() {
            v.anchor = u16len(&v.text);
            v.pred = self.pred.iter().map(|p| p.1.clone()).collect();
        }
        let (head, tail) = self.shown();
        let kind = if self.preview.is_some() { SpanKind::Converted } else { SpanKind::Input };
        put(&mut v, &format!("{head}{tail}"), kind);
        v.caret = u16len(&v.text) - u16len(&tail);
        v.reading.push_str(&self.said_reading());
        v
    }

    // ---------------------------------------------------------------- キー

    /// キーを処理する。使わないキーならfalse (アプリに渡す)。
    pub fn key(&mut self, key: Key, m: Mods, svc: &mut Services) -> bool {
        let used = self.key_one(key, m, svc);
        self.update_pred(svc);
        used
    }

    fn key_one(&mut self, key: Key, m: Mods, svc: &mut Services) -> bool {
        self.gen = self.gen.wrapping_add(1);
        self.zenz_pending = None;
        self.refine_wanted = false;
        self.foot.clear();
        if self.is_empty() {
            self.reconv = None;
            self.undone = false;
            self.spoken = None;
        }
        // 巻物に出すローマ字と打鍵の数 (新しい入力の始まりで数え直す)
        if self.is_empty() {
            self.typed.clear();
            self.strokes = 0;
        }
        if !matches!(key, Key::Row(_)) {
            self.strokes += 1;
        }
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
        let o = select::op(key, m, svc.cfg);
        // かなの直後の「"」は、濁点 → 半濁点 → 外す、と回す (本家2.873)。打ちかけの文が無い時は、ふつうの「"」
        if key == Key::Char('"') && m.shift && !m.ctrl && svc.cfg.voicing && self.turn_voicing(svc) {
            return true;
        }
        if let (Op::Insert(c), false) = (o, self.is_empty()) {
            self.insert_space(c, svc);
            return true;
        }
        if self.is_converting() {
            if key == Key::Backspace && m.ctrl && self.undone {
                return true;
            }
            return self.key_conv(o, key == Key::Down && !m.ctrl, svc);
        }
        if self.is_empty() {
            return match key {
                _ if o == Op::Uncut => self.uncut(svc),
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
        // 確定を取り消した文は、もう一度押しても消さない (前の確定分に広げるのは、文書を読むTSF側)
        if key == Key::Backspace && m.ctrl && self.undone {
            return true;
        }
        // 打ちかけの読みを全部消す (Windows版だけのキー)
        if key == Key::Backspace && m.ctrl {
            self.reset();
            return true;
        }
        if self.conv.is_some() {
            self.key_predict(o, svc);
        } else {
            self.key_input(o, svc);
        }
        true
    }

    /// 句読点での確定 (本家2.797と同じく、句読点を打った時ではなく、その次の字を打った時に確定する)。
    /// 「今日は雨。」まではまだ直せて、次の字で「今日は雨。」が確定し、その字から新しい入力が始まる。
    fn commit_at_punct(&mut self, svc: &mut Services) {
        if !self.tail.is_empty() || !self.head.shown_pending().is_empty() || !self.punct_ends(svc.cfg) {
            return;
        }
        // そこまでを変換して確定する (ライブ変換の時はいま見えている形)
        self.unglue(svc);
        let reading = self.reading();
        let left = self.ctx_left(svc.left);
        let out = match (self.live.take(), self.preview.take()) {
            (Some(l), _) => l,
            (None, Some(p)) => surfaces(&p),
            (None, None) => {
                let keys = self.keys();
                let right = svc.right;
                surfaces(&with_ctx(svc, &left, right, |s| split_clauses(s, s.left.to_string(), &reading, keys, None, true)))
            }
        };
        self.learn_fixed(svc);
        let out = self.fixed_text() + &out;
        let reading = self.fixed_reading() + &reading;
        let typed = self.typed.chars().last();
        self.reset();
        self.typed.extend(typed);
        self.strokes = 1;
        self.commit = Some(out);
        self.commit_reading = reading;
    }

    fn type_char(&mut self, c: char, shift: bool, svc: &mut Services) {
        self.commit_at_punct(svc);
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

    /// ライブ変換をし直す。カーソルが途中にある時は、前と後ろを別々に変換する (本家と同じ)。
    fn update_live(&mut self, svc: &mut Services) {
        self.tail_live = None;
        self.zenz_due = false;
        let left = self.ctx_left(svc.left);
        let right = svc.right;
        let editing = self.reconv_editing();
        if !self.tail.is_empty() && svc.cfg.live && !editing {
            let (head, tail) = (self.head.kana(), self.tail.iter().map(|u| u.ch).collect::<String>());
            self.clear_live();
            self.zenz_pending = None;
            self.refine_wanted = false;
            if let Some(e) = svc.engine.as_deref_mut() {
                if !head.is_empty() {
                    self.live = e.convert(&left, &head, 1).into_iter().next();
                    let segs = e.last_segments();
                    self.split_segs.0 = self.live.as_ref().map(|t| split_segments(&head, t, &segs)).unwrap_or_default();
                }
                if !right.is_empty() {
                    e.set_right_ctx(right);
                }
                let left = left + self.live.as_deref().unwrap_or("");
                self.tail_live = e.convert(&left, &tail, 1).into_iter().next();
                let segs = e.last_segments();
                self.split_segs.1 = self.tail_live.as_ref().map(|t| split_segments(&tail, t, &segs)).unwrap_or_default();
            }
            return;
        }
        with_ctx(svc, &left, right, |s| self.update_live_whole(s));
    }

    fn update_live_whole(&mut self, svc: &mut Services) {
        if self.live_left != svc.left {
            self.zenz_live = None;
            self.zenz_refined = None;
        }
        self.zenz_pending = None;
        self.refine_wanted = false;
        let prev = self.live.take().map(|t| (t, std::mem::take(&mut self.live_kana)));
        // 再変換した文を表記のまま直している間は、ライブ変換で書き換えない
        if self.reconv_editing() {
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
                    let all = crate::typo_alts::key_fixes(svc.table, &ty.keys, svc.cfg.layout, a, b);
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
        let zenz_ready = svc.cfg.zenz
            && (svc.zenz_defer || svc.zenz.is_some())
            && self.live_fix.is_none()
            && top.is_some()
            && !zenz_skip
            && kana_full.chars().count() <= 40;
        let mut zenz_cached = false;
        if zenz_ready {
            let right = svc.right;
            let cached = self.zenz_live.as_ref().and_then(|(rd, lf, rt, text, zsegs)| {
                (*rd == kana && *lf == left && *rt == right).then(|| (text.clone(), zsegs.clone()))
            });
            if let Some((text, zsegs)) = cached {
                top = Some(text);
                segs = pre_segs.clone();
                segs.extend(zsegs);
                zenz_cached = true;
            }
        }
        // 直前に zenz が選んだ表記を、読みが頭から同じ分だけ残す (次の字でちらつかせない)。
        // 遅らせた時だけ。同期の時は今までどおり zenz の結果をそのまま使う。
        let mut from_segs = false;
        if svc.zenz_defer && zenz_ready && !zenz_cached {
            if let Some((l, refined)) = &self.zenz_refined {
                if l == svc.left {
                    for (i, (rd, sf)) in segs.iter_mut().enumerate() {
                        let Some((rr, rs)) = refined.get(i) else { break };
                        if rd != rr {
                            break;
                        }
                        *sf = rs.clone();
                        from_segs = true;
                    }
                }
            }
        }
        if let Some(t) = &top {
            self.live = Some(if from_segs {
                segs.iter().map(|(_, s)| s.as_str()).collect()
            } else {
                format!("{pre_s}{t}")
            });
            self.live_kana = kana_full.clone();
            self.live_segs = segs;
            self.live_left = svc.left.to_string();
        }
        if zenz_ready && !zenz_cached {
            let pending = ZenzPending {
                generation: self.gen,
                left: left.to_string(),
                left_ctx: svc.left.to_string(),
                right: svc.right.to_string(),
                reading: kana.clone(),
                full: kana_full.clone(),
                pre_s: pre_s.clone(),
                pre_segs: pre_segs.clone(),
                typed: svc.typed.clone(),
                limit: svc.cfg.zenz_limit,
            };
            if svc.zenz_defer {
                self.zenz_pending = Some(pending);
                self.refine_wanted = true;
                self.zenz_due = true;
            } else if svc.zenz.is_some() {
                self.zenz_pending = Some(pending);
                if let Some(job) = self.zenz_job(svc) {
                    if let Some(z) = svc.zenz.as_deref_mut() {
                        if let Some(sel) = z.select_within(&job.left, &job.right, &job.reading, &job.nbest, job.limit, ZENZ_KEY_WAIT, None) {
                            self.apply_zenz(&job, &sel, svc);
                        }
                    }
                }
            }
        }
    }

    /// 残しておいた材料から、zenz に選ばせる候補を作る。古くなっていれば None。
    pub fn zenz_job(&mut self, svc: &mut Services) -> Option<ZenzJob> {
        let p = self.zenz_pending.take()?;
        if p.generation != self.gen || self.conv.is_some() || self.live_fix.is_some() || !self.tail.is_empty() {
            return None;
        }
        if self.ctx_left(svc.left) != p.left_ctx || self.live_kana != p.full || self.live_left != p.left_ctx {
            return None;
        }
        let e = svc.engine.as_deref_mut()?;
        e.set_typo(false, 0.0);
        prime(e, svc.cfg, svc.table, p.typed.as_ref(), &p.reading, false);
        if !p.right.is_empty() {
            e.set_right_ctx(&p.right);
        }
        let nbest = e.convert(&p.left, &p.reading, p.limit.max(8));
        if nbest.is_empty() {
            return None;
        }
        let first_segs = e.last_segments();
        let mut tails = Vec::with_capacity(nbest.len());
        for i in 0..nbest.len() {
            let tail = if i == 0 {
                split_segments(&p.reading, &nbest[0], &first_segs)
            } else {
                let paths = e.last_paths(i + 1);
                match paths.get(i) {
                    Some(path) => split_segments(&p.reading, &nbest[i], &path_segments(path)),
                    None => vec![(p.reading.clone(), nbest[i].clone())],
                }
            };
            tails.push(tail);
        }
        Some(ZenzJob {
            left: p.left,
            right: p.right,
            reading: p.reading,
            nbest,
            limit: p.limit,
            generation: p.generation,
            full: p.full,
            left_ctx: p.left_ctx,
            pre_s: p.pre_s,
            pre_segs: p.pre_segs,
            tails,
        })
    }

    /// zenz が選んだ結果を表示に当てる。古い・変換中なら何もせず false。
    pub fn apply_zenz(&mut self, job: &ZenzJob, selected: &Selected, svc: &mut Services) -> bool {
        if job.generation != self.gen || self.conv.is_some() || self.live_fix.is_some() || !self.tail.is_empty() {
            return false;
        }
        if self.ctx_left(svc.left) != job.left_ctx || self.live_kana != job.full || self.live_left != job.left_ctx {
            return false;
        }
        // 候補の外の文を書いた時は、いまの形のまま。同じ読みをスペースで選び直させない
        self.zenz_due = false;
        let Some(i) = selected.from_nbest else { return false };
        let Some(tail_segs) = job.tails.get(i) else { return false };
        let mut segs = job.pre_segs.clone();
        segs.extend(tail_segs.iter().cloned());
        let text = format!("{}{}", job.pre_s, selected.text);
        let changed = self.live.as_deref() != Some(text.as_str());
        self.live = Some(text);
        self.live_kana = job.full.clone();
        self.live_segs = segs.clone();
        self.live_left = job.left_ctx.clone();
        self.zenz_live = Some((job.reading.clone(), job.left.clone(), job.right.clone(), selected.text.clone(), tail_segs.clone()));
        self.zenz_refined = Some((job.left_ctx.clone(), segs));
        self.zenz_pending = None;
        self.refine_wanted = false;
        changed
    }

    /// 打鍵の返事で、止まったら zenz に選び直させるか (取り出して消す)。
    pub fn take_refine_wanted(&mut self) -> bool {
        std::mem::take(&mut self.refine_wanted)
    }

    /// 今の世代 (古い zenz の結果を捨てるのに使う)。
    pub fn generation(&self) -> u64 {
        self.gen
    }

    #[cfg(test)]
    pub(crate) fn live_segs(&self) -> &[(String, String)] {
        &self.live_segs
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

    fn keys_for_live(&self) -> Option<(String, Vec<i32>)> {
        if !self.tail.is_empty() || self.head.keys.is_empty() || !self.head.keys.is_ascii() {
            return None;
        }
        // 打ちかけのキーは読みに入っていないので、そこまでのキーを渡す
        let n = self.head.units.last().map(|u| u.keys_end).unwrap_or(0);
        Some((self.head.keys.chars().take(n).collect(), self.head.span_ends()))
    }


    /// 試験用: 再変換した文を直してから ms だけ手を止めたことにする。
    #[cfg(test)]
    pub fn reconv_rest(&mut self, ms: u64) {
        if let Some(ReconvEdit::Fresh(t) | ReconvEdit::Undone(t) | ReconvEdit::Deleted(t) | ReconvEdit::Typing(t)) = &mut self.reconv {
            *t = t.checked_sub(Duration::from_millis(ms)).unwrap();
        }
    }

    /// 再変換した文を、表記のまま直しているか。
    fn reconv_editing(&self) -> bool {
        matches!(self.reconv, Some(ReconvEdit::Moved | ReconvEdit::Deleted(_) | ReconvEdit::Typing(_)))
    }

    /// 再変換した文の上のキー (本家2.873)。候補を選んだ後の普通のキーは全文を確定して次の文へ進む (いつもの動き)。
    /// 矢印・修飾キーで動いたり削除したりした後と、変換し直してすぐに打った時は、変換し直した表記のまま文中に入る。
    /// 手を止めて待ち時間を過ぎてから打つと、全文を確定して次の文を始める。Noneならいつもの処理に任せる
    fn reconv_key(&mut self, key: Key, m: Mods, svc: &mut Services) -> Option<bool> {
        let state = self.reconv?;
        let selecting = self.conv.is_some();
        let shown = selecting || self.preview.is_some();
        let now = Instant::now();
        // 声の入った文では、Ctrl+字で消したり動いたりする時も、表記のまま直す
        let (key, m) = match select::op(key, m, svc.cfg) {
            _ if self.spoken.is_none() || !m.ctrl => (key, m),
            Op::Backspace => (Key::Backspace, Mods::default()),
            Op::Delete => (Key::Delete, Mods::default()),
            Op::Back if !selecting => (Key::Left, Mods::default()),
            Op::Forward if !selecting => (Key::Right, Mods::default()),
            Op::Head if !selecting => (Key::Home, Mods::default()),
            Op::Tail if !selecting => (Key::End, Mods::default()),
            _ => (key, m),
        };
        // 確定を取り消した文でも、打った字の扱いは、変換し直した直後と同じ
        if matches!(state, ReconvEdit::Undone(_)) && (m.ctrl || !matches!(key, Key::Char(_))) {
            return self.undone_key(key, m, svc);
        }
        // 声で入れた文では、文節を移った後も、数字キーは見えている候補を選ぶ
        if self.is_converting() && self.spoken.is_some() && !m.ctrl && matches!(key, Key::Char('1'..='9')) {
            return None;
        }
        if let (Key::Char(c), false) = (key, m.ctrl) {
            let wait = Duration::from_millis(svc.cfg.reconvert_wait_ms.into());
            let insert = match state {
                ReconvEdit::Moved => true,
                // 候補を選んでいる間は数えない
                ReconvEdit::Typing(t) => shown || t.elapsed() < typing_wait(wait),
                ReconvEdit::Deleted(t) => t.elapsed() < wait || !self.at_sentence_end(),
                ReconvEdit::Fresh(t) | ReconvEdit::Undone(t) => !selecting && t.elapsed() < wait,
            };
            if insert {
                if shown {
                    self.edit_shown(state == ReconvEdit::Moved);
                }
                self.reconv = Some(ReconvEdit::Typing(now));
                return None;
            }
            self.reconv = None;
            if shown {
                return None;
            }
            // 直した文を確定し、打った字から次の文を始める
            self.head.flush(svc.table);
            self.learn_fixed(svc);
            let text = self.fixed_text() + &self.reading();
            // 読みの分からない漢字が残っていれば、読みは無しにする
            let reading = Some(self.fixed_reading() + &self.said_reading()).filter(|_| self.spoken.is_some() && !self.has_unread());
            self.reset();
            self.commit = Some(text);
            self.commit_reading = reading.unwrap_or_default();
            self.type_char(c, m.shift, svc);
            return Some(true);
        }
        let delete = matches!(key, Key::Backspace | Key::Delete);
        if shown {
            // 一覧を開いた後の←→は文節を選び直すキー。開く前の←→と、BackspaceとDeleteで、表記のまま直す状態に入る
            let ends = self.spoken.is_some() && matches!(key, Key::Home | Key::End);
            let into_edit = !m.ctrl && !m.shift && (delete || (!selecting && (ends || matches!(key, Key::Left | Key::Right))));
            if into_edit {
                self.edit_shown(false);
                match key {
                    Key::Backspace => drop(self.head.units.pop()),
                    Key::Left => {
                        let at = self.head.units.len();
                        self.move_cursor(at.saturating_sub(1), svc);
                    }
                    Key::Home => self.move_cursor(0, svc),
                    _ => {}
                }
                self.reconv = Some(if delete { ReconvEdit::Deleted(now) } else { ReconvEdit::Moved });
                return Some(true);
            }
            if key == Key::Escape {
                // 直している途中の文に戻る時は、待ち時間を数え直す
                let editing = self.has_surface() || (selecting && self.spoken.is_some() && self.reconv_editing());
                self.reconv = editing.then_some(ReconvEdit::Typing(now));
            } else if selecting {
                match select::op(key, m, svc.cfg) {
                    // 文節を選び直した後と区切りを動かした後は、区切りの所に打ち足せる
                    Op::Left | Op::Right | Op::Back | Op::Forward | Op::Shrink | Op::Extend => self.reconv = Some(ReconvEdit::Moved),
                    _ if state == ReconvEdit::Moved => self.reconv = Some(ReconvEdit::Fresh(now)),
                    _ => {}
                }
            }
            return None;
        }
        match key {
            Key::Backspace | Key::Delete if !m.ctrl => {
                self.reconv = Some(match state {
                    ReconvEdit::Moved => ReconvEdit::Moved,
                    ReconvEdit::Typing(_) => ReconvEdit::Typing(now),
                    _ => ReconvEdit::Deleted(now),
                });
                None
            }
            Key::Left | Key::Right | Key::Home | Key::End => {
                self.reconv = Some(ReconvEdit::Moved);
                let (at, n) = (self.head.units.len(), self.head.units.len() + self.head.shown_pending().chars().count() + self.tail.len());
                let to = match key {
                    Key::Left => at.saturating_sub(1),
                    Key::Right => (at + 1).min(n),
                    Key::Home => 0,
                    _ => n,
                };
                self.move_cursor(to, svc);
                Some(true)
            }
            _ => {
                if m.ctrl || m.shift {
                    self.reconv = Some(ReconvEdit::Moved);
                }
                None
            }
        }
    }

    /// 確定の取り消しで戻した文の上のキー (字のキーのほか)。Noneならいつもの処理に任せる。
    fn undone_key(&mut self, key: Key, m: Mods, svc: &mut Services) -> Option<bool> {
        let o = select::op(key, m, svc.cfg);
        if self.conv.is_some() {
            // 候補を見ているだけなら、Escで戻した形に戻れる。文節を選んだり区切りを動かしたりした後は、いつもの入力と同じ
            let looking = matches!(
                o,
                Op::Space(_) | Op::Next | Op::Prev | Op::PageDown | Op::PageUp | Op::Head | Op::Tail | Op::Escape | Op::Rank(_) | Op::Forget | Op::Uncut | Op::Tab(_) | Op::Row(_) | Op::Home | Op::End | Op::Other
            );
            if !looking {
                self.reconv = None;
            }
            return None;
        }
        match o {
            // 戻した形のまま確定する (Escでも消さない)
            Op::Enter | Op::Escape => self.finish_input(svc),
            Op::Space(_) | Op::Next | Op::Left | Op::Right => self.open_select(0, svc),
            // カーソルは文の終わりにあるので、消す物が無い
            Op::Delete | Op::CutClause | Op::Uncut | Op::Forget | Op::Forward | Op::Tail | Op::Home | Op::End | Op::Other => {}
            _ => {
                self.reconv = None;
                return None;
            }
        }
        Some(true)
    }

    /// 打っている途中のキー (本家2.797と同じ動き)。
    fn key_input(&mut self, o: Op, svc: &mut Services) {
        let after_esc = std::mem::take(&mut self.after_esc);
        let preview = self.preview.is_some();
        let left_over = !self.nothing_left();
        match o {
            Op::Char(c, shift) => {
                if preview || (after_esc && !self.fixed.is_empty()) {
                    self.commit_then_type(c, shift, svc);
                } else {
                    self.type_char(c, shift, svc);
                }
            }
            // ライブ変換がオフの時は、1回目のスペースで変換した形だけを見せ、2回目で一覧を開く
            Op::Space(_) if !svc.cfg.live && !preview && left_over && self.tail.is_empty() => self.start_preview(svc),
            Op::Space(_) | Op::Next => self.open_select(0, svc),
            Op::Shrink => self.open_select(-1, svc),
            Op::Extend => self.open_select(1, svc),
            // 変換した形だけを見せている間、矢印は効かない
            Op::Left | Op::Right | Op::Forward | Op::Tail if preview => {}
            Op::Left | Op::Right if left_over && self.fixed.is_empty() => self.open_select(0, svc),
            Op::Left => {
                self.pop_fixed();
                self.settle(svc);
            }
            Op::Back if !left_over => {
                self.pop_fixed();
                self.settle(svc);
            }
            Op::Right if left_over => self.open_select(0, svc),
            Op::Back | Op::Forward | Op::Head | Op::Tail if left_over => {
                // 打ちかけの字も1字として数える
                self.head.freeze_pending(svc.table);
                let (at, n) = (self.head.units.len(), self.head.units.len() + self.tail.len());
                let to = match o {
                    Op::Back => at.saturating_sub(1),
                    Op::Forward => (at + 1).min(n),
                    Op::Head => 0,
                    _ => n,
                };
                let to = self.off_mark(to, o == Op::Back);
                self.move_cursor(to, svc);
            }
            Op::Form(f) => self.input_form(f, svc),
            Op::Backspace => self.erase_back(svc),
            Op::Delete => {
                if self.preview.take().is_none() && !self.tail.is_empty() {
                    self.tail.remove(0);
                    while self.tail.first().is_some_and(|u| voicing::is_mark(u.ch)) {
                        self.tail.remove(0);
                    }
                }
                self.update_live(svc);
            }
            Op::CutClause => self.cut_clause(svc),
            Op::Uncut => drop(self.uncut(svc)),
            Op::Enter => self.finish_input(svc),
            Op::Escape => {
                if self.preview.take().is_some() {
                    self.update_live(svc);
                } else {
                    self.reset();
                }
            }
            // 変換した形だけを見せている間のTabは、スペースと同じ (本家2.877)
            Op::Tab(false) if preview => self.open_select(0, svc),
            Op::Tab(back) => self.start_predict(if back { self.pred.len().saturating_sub(1) } else { 0 }, svc),
            Op::Row(i) => {
                self.start_predict(i, svc);
                if self.conv.is_some() {
                    self.finish(svc);
                }
            }
            _ => {}
        }
    }

    /// カーソルの前の1字を消す。選び終えた文節だけになったら、最後の文節を選ぶ前の読みに戻す。
    fn erase_back(&mut self, svc: &mut Services) {
        self.preview = None;
        if self.nothing_left() {
            self.unfix_last();
        } else {
            // 結合文字の濁点は、付いている字と一緒に消す
            if self.head.shown_pending().is_empty() && self.head.units.last().is_some_and(|u| voicing::is_mark(u.ch)) {
                self.head.backspace();
            }
            self.head.backspace();
            if self.nothing_left() {
                self.unfix_last();
            }
        }
        self.update_live(svc);
    }

    /// いま見えている形で確定する。打ちかけの字もそのまま入る。
    fn finish_input(&mut self, svc: &mut Services) {
        let (mut head, tail) = self.shown();
        // 打ちかけのnで終わる時は「ん」にする (本家と同じ動きの表では、見えているnのまま)
        if !svc.table.mac_exact() && self.preview.is_none() && self.head.shown_pending() == "n" && head.pop().is_some() {
            head.push('ん');
        }
        let out = self.fixed_text() + &head + &tail;
        self.learn_fixed(svc);
        self.head.flush(svc.table);
        let reading = self.fixed_reading() + &self.said_reading();
        self.reset();
        self.commit = Some(out);
        self.commit_reading = reading;
    }
}

/// 表記の文に読みを付ける。かなはそのまま、ユーザー辞書にある語はその読み、残りは辞書から推定する。
fn read_back(s: &str, svc: &mut Services) -> String {
    let plain = |s: &str| s.chars().all(|c| text::is_kana(c) || c.is_ascii() || !c.is_alphanumeric());
    if plain(s) {
        return text::to_hiragana(s);
    }
    let mut out = String::new();
    // まだ読みの付いていない所の始まり
    let mut from = 0;
    let mut i = 0;
    let guess = |part: &str, svc: &mut Services| match svc.engine.as_deref_mut() {
        _ if plain(part) => text::to_hiragana(part),
        Some(e) => e.read_back(part),
        None => part.to_string(),
    };
    while i < s.len() {
        let hit = svc
            .user
            .iter()
            .filter(|w| !w.reading.is_empty() && w.surface.chars().nth(1).is_some() && s[i..].starts_with(w.surface.as_str()))
            .max_by_key(|w| w.surface.len());
        match hit {
            Some(w) => {
                let (n, r) = (w.surface.len(), w.reading.clone());
                out.push_str(&guess(&s[from..i], svc));
                out.push_str(&r);
                i += n;
                from = i;
            }
            None => i += s[i..].chars().next().map_or(1, char::len_utf8),
        }
    }
    out + &guess(&s[from..], svc)
}

/// 左右の文を差し替えて、f に渡す。
fn with_ctx<R>(svc: &mut Services, left: &str, right: &str, f: impl FnOnce(&mut Services) -> R) -> R {
    let mut s = Services {
        engine: svc.engine.as_deref_mut(),
        data: svc.data,
        hist: &mut *svc.hist,
        table: svc.table,
        cfg: svc.cfg,
        user: svc.user,
        left,
        right,
        typed: svc.typed.take(),
        zenz: svc.zenz.as_deref_mut(),
        zenz_defer: svc.zenz_defer,
    };
    let r = f(&mut s);
    let typed = s.typed.take();
    svc.typed = typed;
    r
}

fn surfaces(cl: &[Clause]) -> String {
    cl.iter().map(|c| c.surface.as_str()).collect()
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
        if let Some(alts) = typo_alts::alt_readings(table, &t.keys, cfg.layout, &t.all, off) {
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

/// 語 (読みの終わりの位置と表記) を文節にまとめる (自立語 + 付属語)。規則はshunti IMEのgroup_phrasesと同じ。
/// 読みの終わりはUTF-16の位置。
fn phrases(reading: &str, words: &[(usize, String)], pos: &[(i32, i32)]) -> Vec<Clause> {
    let r16: Vec<u16> = reading.encode_utf16().collect();
    let mut out: Vec<Clause> = Vec::new();
    let mut rs = 0usize;
    let mut in_tail = false;
    for (i, (end, s)) in words.iter().enumerate() {
        let r = String::from_utf16_lossy(&r16[rs.min(r16.len())..(*end).clamp(rs, r16.len().max(rs)).min(r16.len())]);
        rs = *end;
        let (lid, _) = pos.get(i).copied().unwrap_or((0, 0));
        let prev_rid = if i > 0 { pos.get(i - 1).map(|p| p.1).unwrap_or(0) } else { 0 };
        let punct = s.chars().all(|c| "。、．，！？!?・…「」『』（）()".contains(c));
        let attach = i > 0 && (pos::class(lid) == b'1' || punct || (pos::class(lid) == b'4' && pos::class(prev_rid) == b'3'));
        let head = i > 0 && !attach && pos::class(prev_rid) == b'2' && !in_tail;
        match out.last_mut() {
            Some(last) if attach || head => {
                last.reading.push_str(&r);
                last.surface.push_str(s);
                if attach {
                    in_tail = true;
                }
            }
            _ => {
                out.push(Clause { reading: r, surface: s.clone() });
                in_tail = false;
            }
        }
    }
    out
}

/// エンジンの経路を文節にまとめる。
fn path_phrases(reading: &str, p: &Path16) -> Vec<Clause> {
    phrases(reading, &path_words(p), &p.pos)
}

/// エンジンの経路の語 (読みの終わり, 表記)。
fn path_words(p: &Path16) -> Vec<(usize, String)> {
    p.words.iter().map(|(e, s)| (*e, String::from_utf16_lossy(s))).collect()
}

/// 1位の変換の語 (読みの終わり, 表記)。表記の長さが合わなければNone
fn top_words(reading: &str, top: &str, segs: &[tzk_kkc::Segment]) -> Option<Vec<(usize, String)>> {
    let s16: Vec<u16> = top.encode_utf16().collect();
    let total: usize = segs.iter().map(|s| s.surface_len).sum();
    if segs.is_empty() || total != s16.len() || segs.last().map(|s| s.reading_end) != Some(reading.encode_utf16().count()) {
        return None;
    }
    let mut at = 0;
    Some(
        segs.iter()
            .map(|g| {
                let s = String::from_utf16_lossy(&s16[at..at + g.surface_len]);
                at += g.surface_len;
                (g.reading_end, s)
            })
            .collect(),
    )
}

/// 読みを変換して文節に分ける。live はいま見えているライブ変換 (表記, 語の区切り) で、あれば同じ表記のまま区切る。
fn split_clauses(
    svc: &mut Services,
    left: String,
    reading: &str,
    keys: Option<(String, Vec<i32>)>,
    live: Option<(String, Vec<(String, String)>)>,
    learned: bool,
) -> Vec<Clause> {
    let one = |s: String| vec![Clause { reading: reading.to_string(), surface: s }];
    if let Some((k, ends)) = keys {
        if let Some(kata) = english_katakana(svc.data, &k, reading) {
            return one(kata);
        }
        svc.typed = Some(Typed { keys: k, ends, all: reading.to_string() });
    }
    let words = match live {
        Some((text, segs)) => live_words(svc, &left, reading, &text, &segs),
        None => convert_words(svc, &left, reading),
    };
    let mut out = phrases(reading, &words.0, &words.1);
    if learned {
        if svc.cfg.learn {
            svc.hist.refresh();
        }
        for c in out.iter_mut() {
            favorite(svc, c);
        }
    }
    out
}

/// 文節を、前に選んだ表記・順位を上げた表記にする。
fn favorite(svc: &mut Services, c: &mut Clause) {
    // 学習: 読みが同じ文節は、前に選んだ表記にする
    if svc.cfg.learn {
        // 旧字体・異体字の語は、何度か選ぶまで1番目の変換にしない (新字体を優先する)
        if let Some(s) = svc.hist.get(&c.reading).iter().find(|s| !list::old_form(svc, &c.reading, s)) {
            c.surface = s.clone();
        }
    }
    // 順位を上げた語は、変換の最初の候補にする (学習の入切によらない: 利用者が決めたこと)
    if let Some(s) = svc.hist.top_ranked(&c.reading) {
        if svc.hist.rank(&c.reading, &c.surface) < svc.hist.rank(&c.reading, &s) {
            c.surface = s;
        }
    }
}

/// 変換した語 (読みの終わり, 表記) と、その品詞の左右の番号。
type Words = (Vec<(usize, String)>, Vec<(i32, i32)>);

/// いま見えているライブ変換を、表記を変えずに語に分ける。
fn live_words(svc: &mut Services, left: &str, reading: &str, text: &str, segs: &[(String, String)]) -> Words {
    prime_svc(svc, reading, false);
    if let Some(e) = svc.engine.as_deref_mut() {
        if !svc.right.is_empty() {
            e.set_right_ctx(svc.right);
        }
        let all = e.convert(left, reading, 8);
        if let Some(i) = all.iter().position(|s| s == text) {
            if i == 0 {
                let (segs, pos) = (e.last_segments(), e.last_segment_pos());
                if let Some(w) = top_words(reading, text, &segs) {
                    return (w, pos);
                }
            } else if let Some(p) = e.last_paths(i + 1).get(i) {
                return (path_words(p), p.pos.clone());
            }
        }
    }
    // 長い文では前の方を使い回しているので、全体の変換と合わないことがある。語の区切りから、ひらがなだけの語を前に付ける
    let r: String = segs.iter().map(|(r, _)| r.as_str()).collect();
    let s: String = segs.iter().map(|(_, s)| s.as_str()).collect();
    if r != reading || s != text {
        return (vec![(u16len(reading), text.to_string())], Vec::new());
    }
    let mut out: Vec<(usize, String)> = Vec::new();
    let mut end = 0;
    for (r, s) in segs {
        end += u16len(r);
        let attach = s.chars().all(|c| is_hira(c) || "。、．，！？!?・…「」『』（）()".contains(c));
        match out.last_mut() {
            Some(last) if attach => {
                last.0 = end;
                last.1.push_str(s);
            }
            _ => out.push((end, s.clone())),
        }
    }
    (out, Vec::new())
}

/// 読みを変換して語に分ける (zenzがあれば選び直す)。
fn convert_words(svc: &mut Services, left: &str, reading: &str) -> Words {
    let one = |s: String| (vec![(u16len(reading), s)], Vec::new());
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
    let top = e.convert(left, reading, 1).into_iter().next();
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
        top = e.convert(left, reading, 1).into_iter().next().unwrap_or(top);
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
        let nbest = e.convert(left, reading, svc.cfg.zenz_limit.max(8));
        if !nbest.is_empty() {
            let sel = {
                let z = svc.zenz.as_deref_mut().unwrap();
                z.select_within(left, svc.right, reading, &nbest, svc.cfg.zenz_limit, ZENZ_KEY_WAIT, None)
            };
            // モデルが N-best の外の文を書いた時は使わず、エンジンの1位を残す
            if let Some((i, text)) = sel.and_then(|s| Some((s.from_nbest?, s.text))) {
                top = text;
                if i == 0 {
                    segs = e.last_segments();
                    pos = e.last_segment_pos();
                } else {
                    let paths = e.last_paths(i + 1);
                    match paths.get(i) {
                        Some(p) => {
                            segs = path_segments(p);
                            pos = p.pos.clone();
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
    match top_words(reading, &top, &segs) {
        Some(w) => (w, pos),
        None => one(top),
    }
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

/// 候補の注釈がジャンル辞書の名前で始まるなら、その辞書名。
fn genre_of_note(note: &str) -> Option<&'static str> {
    crate::data::GENRES.iter().map(|(_, g)| *g).find(|g| note.starts_with(g))
}

fn symbol_note(note: &str, dates: bool) -> bool {
    matches!(note, "絵文字" | "顔文字" | RULED_NOTE) || (dates && note == DATE_NOTE)
}

/// 設定group_candsの並べ替え:
/// ジャンル辞書の候補を辞書ごとにまとめ、最初に出た位置に辞書名の見出し行を置く。
/// 絵文字・顔文字・罫線と「きのう」などの日付は、種類ごとに1つのフォルダ項目にまとめる
/// (本家2.873と同じく1件でも。続いていない2つ目からは、そのまま並べる)。dates は、読みが「きのう」などの時。
fn group_candidates(v: Vec<Cand>, dates: bool) -> Vec<Cand> {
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
    let mut folders: Vec<String> = Vec::new();
    let mut i = 0;
    while i < grouped.len() {
        let note = grouped[i].note.clone();
        if symbol_note(&note, dates) && !folders.contains(&note) {
            let mut j = i + 1;
            while j < grouped.len() && grouped[j].note == note {
                j += 1;
            }
            let children: Vec<Cand> = grouped[i..j].to_vec();
            let label = format!("{}（{}件）", note, children.len());
            out.push(Cand { children, ..Cand::special(label, CandKind::Folder) });
            folders.push(note);
            i = j;
        } else {
            out.push(grouped[i].clone());
            i += 1;
        }
    }
    out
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
