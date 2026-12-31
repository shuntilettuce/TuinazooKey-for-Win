//! テキストサービス本体。キーを受けて `tzk_core::Composer` に渡し、TSFのコンポジションとして文書に出す。

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;
use windows::core::{implement, ComObject, IUnknownImpl, Interface, Result, BSTR, GUID, VARIANT};
use windows::Win32::Foundation::{BOOL, E_FAIL, E_INVALIDARG, FALSE, LPARAM, POINT, RECT, TRUE, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::TextServices::*;
use windows::Win32::UI::WindowsAndMessaging::HICON;

use tzk_core::{Key, Mods, SpanKind, View};

use crate::shared::{self, log};
use crate::{attrs, candwin};

// 予約キー (IMEの入切)
const PK_TOGGLE_ALT: GUID = GUID::from_u128(0x8f3d1a01_6a4b_4b6e_9d2c_7e5f0a1b2c01);
const PK_TOGGLE_KANJI: GUID = GUID::from_u128(0x8f3d1a01_6a4b_4b6e_9d2c_7e5f0a1b2c02);
const PK_TOGGLE_AUTO: GUID = GUID::from_u128(0x8f3d1a01_6a4b_4b6e_9d2c_7e5f0a1b2c03);
const PK_TOGGLE_ENLW: GUID = GUID::from_u128(0x8f3d1a01_6a4b_4b6e_9d2c_7e5f0a1b2c04);
const PK_TOGGLE_ALT_KANA: GUID = GUID::from_u128(0x8f3d1a01_6a4b_4b6e_9d2c_7e5f0a1b2c05);
const PK_TOGGLE_KANA: GUID = GUID::from_u128(0x8f3d1a01_6a4b_4b6e_9d2c_7e5f0a1b2c06);
/// 英語配列のキーで決めたショートカット (Alt+`) を、今の配列で同じ文字を打つキーでも効かせる (日本語配列ではAlt+Shift+@)
const PK_TOGGLE_ALT_CHAR: GUID = GUID::from_u128(0x8f3d1a01_6a4b_4b6e_9d2c_7e5f0a1b2c07);
/// 日本語101キーボードのAlt+`と日本語配列のAlt+半角/全角は、Windowsの配列 (kbd101・kbd106) が「Altを押したままの漢字キー」にして渡す
const PK_TOGGLE_ALT_KANJI: GUID = GUID::from_u128(0x8f3d1a01_6a4b_4b6e_9d2c_7e5f0a1b2c08);

const CONVERSION_ON: i32 = (TF_CONVERSIONMODE_NATIVE | TF_CONVERSIONMODE_FULLSHAPE | TF_CONVERSIONMODE_ROMAN) as i32;

#[derive(Default)]
struct State {
    tm: Option<ITfThreadMgr>,
    tid: u32,
    tm_cookie: u32,
    open_cookie: u32,
    composer: crate::session::Session,
    composition: Option<ITfComposition>,
    ctx: Option<ITfContext>,
    atoms: [u32; 3],
    left: String,
    right: String,
    /// これまでに確定した文 (文脈を読めない入力欄で、文脈の代わりにする。入力欄が変わったら忘れる)
    history: String,
    /// 最近確定した (表記, 読み)。再変換と確定の取り消しで読みを引く
    recent: Vec<(String, String)>,
    /// 確定の取り消しで戻してある文の (表記, 読み)
    undone: Vec<(String, String)>,
    /// いま押しているキーの入力先
    key_ctx: Option<ITfContext>,
    /// 再変換で消した元の文。Escで取り消したら戻す
    reconvert_backup: Option<String>,
    /// 再変換している間の、元の文 (「書き換えする」で戻して使う)
    reconvert_original: Option<String>,
    /// 元の文に戻した時、その文を選ぶ
    select_restored: bool,
    langbar: Option<ITfLangBarItemButton>,
    /// Ctrlを単独で押して離した時刻 (2回続けて押すと巻物)
    ctrl_tap: Option<Instant>,
    /// 選択した文の道具の一覧 (候補ウィンドウに出している時)
    tools: Option<crate::tools::ToolList>,
    /// 最後に分かった未確定文字列の位置 (画面の座標)。確定した後の知らせをここに出す
    last_anchor: Option<RECT>,
    /// 最後に書いた入力欄と、そこへまだ書けていない分
    unsent: Option<(ITfContext, Rc<RefCell<Unsent>>)>,
}

/// 入力欄へ書く頼みのうち、まだ届いていない分。
/// 同期の編集を断られると、頼みは入力欄が空くまで待たされ、後から頼んだ物が先に通ることもある。
/// 古い文で上書きしないように、書くのは最新の頼みだけにし、確定した文はまとめて渡す。
#[derive(Default)]
struct Unsent {
    /// 最新の頼みの番号
    seq: u64,
    /// まだ書けていない、確定した文
    commit: Option<String>,
    waiting: bool,
}

impl Unsent {
    fn push(&mut self, commit: Option<&str>) -> u64 {
        if let Some(t) = commit {
            self.commit.get_or_insert_with(String::new).push_str(t);
        }
        self.waiting = true;
        self.seq += 1;
        self.seq
    }

    /// 番号seqの頼みの番が来た。最新なら、いま書く確定した文を返す。Noneなら書かない。
    fn take(&mut self, seq: u64) -> Option<Option<String>> {
        (self.seq == seq).then(|| {
            self.waiting = false;
            self.commit.take()
        })
    }
}

#[implement(
    ITfTextInputProcessorEx,
    ITfThreadMgrEventSink,
    ITfKeyEventSink,
    ITfCompositionSink,
    ITfDisplayAttributeProvider,
    ITfCompartmentEventSink
)]
pub struct TextService {
    st: RefCell<State>,
}

impl TextService {
    pub fn new() -> TextService {
        TextService { st: RefCell::new(State::default()) }
    }
}

// ------------------------------------------------------------------ 編集のセッション

#[implement(ITfEditSession)]
struct Edit {
    f: RefCell<Option<Box<dyn FnOnce(u32) -> Result<()>>>>,
}

impl ITfEditSession_Impl for Edit_Impl {
    fn DoEditSession(&self, ec: u32) -> Result<()> {
        match self.f.borrow_mut().take() {
            Some(f) => f(ec),
            None => Ok(()),
        }
    }
}

fn edit(ctx: &ITfContext, tid: u32, write: bool, f: impl FnOnce(u32) -> Result<()> + 'static) -> Result<()> {
    let s: ITfEditSession = Edit { f: RefCell::new(Some(Box::new(f))) }.into();
    let rw = if write { TF_ES_READWRITE } else { TF_ES_READ };
    let name = if write { "write" } else { "read" };
    let failed = |e: windows::core::Error| {
        crate::diag(&format!("edit: {name} failed {:?}", e.code()));
        e
    };
    let hr = unsafe { ctx.RequestEditSession(tid, &s, TF_ES_SYNC | rw) }.map_err(failed)?;
    // キーの処理の外 (候補のクリックなど) では、同期の編集を断るアプリがある。その時は非同期で頼み直す
    if hr == TF_E_SYNCHRONOUS {
        let hr = unsafe { ctx.RequestEditSession(tid, &s, TF_ES_ASYNCDONTCARE | rw) }.map_err(failed)?;
        crate::diag(&format!("edit: {name} sync refused (TF_E_SYNCHRONOUS), async retry {hr:?}"));
        return hr.ok();
    }
    hr.ok().map_err(failed)
}

/// キーの処理の外から、非同期の編集セッションだけを頼む。
fn edit_async(ctx: &ITfContext, tid: u32, write: bool, f: impl FnOnce(u32) -> Result<()> + 'static) -> Result<()> {
    let s: ITfEditSession = Edit { f: RefCell::new(Some(Box::new(f))) }.into();
    let rw = if write { TF_ES_READWRITE } else { TF_ES_READ };
    let hr = unsafe { ctx.RequestEditSession(tid, &s, TF_ES_ASYNCDONTCARE | rw)? };
    hr.ok()
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

unsafe fn selection_with_style(ctx: &ITfContext, ec: u32) -> Option<(ITfRange, TfActiveSelEnd)> {
    let mut sel = [TF_SELECTION::default()];
    let mut n = 0u32;
    ctx.GetSelection(ec, TF_DEFAULT_SELECTION, &mut sel, &mut n).ok()?;
    if n == 0 {
        return None;
    }
    let r = std::mem::ManuallyDrop::into_inner(sel[0].range.clone())?;
    Some((r, sel[0].style.ase))
}

unsafe fn selection(ctx: &ITfContext, ec: u32) -> Option<ITfRange> {
    selection_with_style(ctx, ec).map(|(r, _)| r)
}

/// 縦書きか。アプリが縦書きの属性 (TSATTRID_Text_VerticalWriting) を返せばそれ、返さなければ文字の矩形が縦長か。
unsafe fn vertical_at(ctx: &ITfContext, ec: u32, r: &ITfRange) -> bool {
    if let Ok(p) = ctx.GetAppProperty(&TSATTRID_Text_VerticalWriting) {
        if let Ok(v) = p.GetValue(ec, r) {
            if let Ok(b) = bool::try_from(&v) {
                return b;
            }
        }
    }
    let (Ok(view), Ok(full)) = (ctx.GetActiveView(), r.Clone()) else { return false };
    let mut rc = RECT::default();
    let mut clipped = BOOL(0);
    if view.GetTextExt(ec, &full, &mut rc, &mut clipped).is_err() {
        return false;
    }
    let (w, h) = (rc.right - rc.left, rc.bottom - rc.top);
    // 2字以上で、縦が横の2倍を超えていれば縦書き
    range_text(ec, r, 8).chars().count() >= 2 && w > 0 && h > w * 2
}

unsafe fn set_caret(ctx: &ITfContext, ec: u32, r: &ITfRange) {
    let sel = [TF_SELECTION {
        range: std::mem::ManuallyDrop::new(Some(r.clone())),
        style: TF_SELECTIONSTYLE { ase: TF_AE_NONE, fInterimChar: FALSE },
    }];
    let _ = ctx.SetSelection(ec, &sel);
}

unsafe fn range_text(ec: u32, r: &ITfRange, cap: usize) -> String {
    let mut buf = vec![0u16; cap];
    let mut got = 0u32;
    if r.GetText(ec, 0, &mut buf, &mut got).is_ok() {
        String::from_utf16_lossy(&buf[..got as usize])
    } else {
        String::new()
    }
}

/// 変換に渡す左の文脈の字数。shunti IMEで測り、40字より長くしても点数が変わらなかった
const LEFT_MAX: usize = 40;
/// 右の文脈 (カーソルの後ろ) の字数
const RIGHT_MAX: usize = 80;

/// 末尾の n 字。
fn tail(s: &str, n: usize) -> String {
    let c = s.chars().count();
    s.chars().skip(c.saturating_sub(n)).collect()
}

/// 確定した文を記録に足す (文脈の代わり。末尾の LEFT_MAX 字だけ残す)。
fn push_history(h: &mut String, t: &str) {
    h.push_str(t);
    *h = tail(h, LEFT_MAX);
}

/// カーソルの前後の文 (変換の文脈) と、左の文を読めたか (読めて空なら文頭)。
unsafe fn around(ctx: &ITfContext, ec: u32) -> (String, String, bool) {
    let mut left = String::new();
    let mut readable = false;
    let mut right = String::new();
    if let Some(r) = selection(ctx, ec) {
        if let Ok(a) = r.Clone() {
            let _ = a.Collapse(ec, TF_ANCHOR_START);
            let mut moved = 0;
            let ok = a.ShiftStart(ec, -(LEFT_MAX as i32), &mut moved, std::ptr::null()).is_ok();
            readable = ok;
            if ok && moved != 0 {
                left = range_text(ec, &a, 64);
            }
        }
        if let Ok(b) = r.Clone() {
            let _ = b.Collapse(ec, TF_ANCHOR_END);
            let mut moved = 0;
            if b.ShiftEnd(ec, RIGHT_MAX as i32, &mut moved, std::ptr::null()).is_ok() && moved != 0 {
                right = range_text(ec, &b, RIGHT_MAX + 8);
            }
        }
    }
    // 改行より前は文脈にしない
    if let Some(i) = left.rfind(['\n', '\r']) {
        left = left[i + 1..].to_string();
    }
    if let Some(i) = right.find(['\n', '\r']) {
        right.truncate(i);
    }
    (left, right, readable)
}

// -------------------------------------------------------------------------- キー

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Pass,
    Compose(Key, Mods),
    /// IMEを入れる・切る (None = 反転)
    Open(Option<bool>),
    Reconvert,
    /// 確定の取り消し (Ctrl+Backspace)
    Undo,
    /// Mac版のメニューの項目 (Ctrl+Shiftのショートカット)
    Cmd(&'static str),
    /// 変換中のCtrl+Shift+E (英語) / Ctrl+Shift+A (シソーラス)
    Extra(bool),
    /// 候補ウィンドウに出している道具の一覧への操作
    ToolKey(Key),
    /// 言い換え案・続きのパネルへの数字キー・Esc
    Panel(u32),
    /// クリップボードの履歴の一覧への操作
    Clip(u32),
    /// 打っている時のいい感じ変換 (外部API)。初めはCtrl+S
    AiConvert,
    /// 再変換した文の「書き換えする」: 元の文に戻して、言い換え案のパネルを開く
    Rewrite,
    /// 意味パネルへ移る・戻る・送る・続きを読む
    Meaning(MeaningKey),
    /// 候補ウィンドウをデバッグの記録に替える・戻す
    Debug(bool),
    /// 何も打っていない時のCtrl+K (true: 行末まで、false: 行頭まで) の切り取り
    Kill(bool),
    /// 何も打っていない時のCtrl+Y: 切り取った文の貼り付け
    Yank,
    /// 聞き取っている間のEsc
    VoiceEsc,
    /// 聞き取った文を未確定の文にしてから、このキーを使う
    VoiceTake,
    /// 押しっぱなしの繰り返し。何もせずに受け取る (ウィンドウの開け閉めが往復しないように)
    Eat,
}

/// 意味パネルへの操作 (本家2.797と同じキー)。
#[derive(Clone, Copy, PartialEq)]
enum MeaningKey {
    Focus,
    Back,
    Open,
    Scroll(i32),
}

fn down(vk: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(vk.0 as i32) < 0 }
}

/// 押したキーの字 (いまのキー配列で)。
fn char_of(vk: u32, lp: LPARAM) -> Option<char> {
    unsafe {
        let mut ks = [0u8; 256];
        GetKeyboardState(&mut ks).ok()?;
        ks[VK_CONTROL.0 as usize] = 0;
        ks[VK_LCONTROL.0 as usize] = 0;
        ks[VK_RCONTROL.0 as usize] = 0;
        ks[VK_MENU.0 as usize] = 0;
        let scan = ((lp.0 >> 16) & 0xff) as u32;
        let mut buf = [0u16; 8];
        // 4 = キーボードの状態を変えない (デッドキーを壊さない)
        let n = ToUnicode(vk, scan, Some(&ks), &mut buf, 4);
        if n == 1 {
            char::from_u32(buf[0] as u32)
        } else {
            None
        }
    }
}

/// 打っている間のCtrl+字。操作への読み替えは入力の芯 (tzk-core) がするので、ここでは字を渡すだけ。
/// ; と : はキー配列で位置が違うので、Ctrlを外した字で見る。
fn ctrl_letter_key(vk: u32, lp: LPARAM) -> Option<(Key, Mods)> {
    let c = ctrl_char(vk, lp)?;
    // 設定「Ctrl+U・I・O・P・TをMS-IMEの割り当てにする」: F6〜F10
    if crate::settings::bool_of("ctrl_msime", false) {
        let f = match c {
            'u' => Some(6),
            'i' => Some(7),
            'o' => Some(8),
            'p' => Some(9),
            't' => Some(10),
            _ => None,
        };
        if let Some(n) = f {
            return Some((Key::F(n), Mods::default()));
        }
    }
    Some((Key::Char(c), Mods { shift: false, ctrl: true }))
}

/// Ctrlと一緒に押したキーの字 (設定の「キーボード配列」で読み替える)。
fn ctrl_char(vk: u32, lp: LPARAM) -> Option<char> {
    let c = match vk {
        0x41..=0x5A => (vk as u8 as char).to_ascii_lowercase(),
        _ => char_of(vk, lp).filter(|c| !c.is_control())?,
    };
    Some(shared::keyboard_layout().ctrl_char(c))
}

/// 入力に使う字: かな入力ならキーの位置の仮名、それ以外は設定の「キーボード配列」で読み替えた字。
fn input_char(vk: u32, lp: LPARAM, shift: bool) -> Option<char> {
    if let Some(layout) = shared::kana_layout() {
        if let Some(c) = tzk_core::keymap::kana_of(layout, vk as u8, shift) {
            return Some(c);
        }
    }
    let c = char_of(vk, lp)?;
    // JISキーボードの ¥ キー: Mac版と同じく「￥」。設定の「円記号の代わりにバックスラッシュを入力」なら「＼」
    if vk == 0xdc && c == '\\' && unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetKeyboardType(0) } == 7 {
        return Some(if crate::settings::bool_of("yen_backslash", false) { '＼' } else { '￥' });
    }
    if c.is_ascii_graphic() {
        return Some(shared::keyboard_layout().map(c));
    }
    Some(c)
}

impl TextService {
    fn is_open(&self) -> bool {
        let tm = self.st.borrow().tm.clone();
        let Some(tm) = tm else { return false };
        compartment_get(&tm, &GUID_COMPARTMENT_KEYBOARD_OPENCLOSE) != 0
    }

    fn set_open(&self, on: bool) {
        let (tm, tid) = {
            let st = self.st.borrow();
            (st.tm.clone(), st.tid)
        };
        if let Some(tm) = tm {
            compartment_set(&tm, tid, &GUID_COMPARTMENT_KEYBOARD_OPENCLOSE, on as i32);
            if on {
                compartment_set(&tm, tid, &GUID_COMPARTMENT_KEYBOARD_INPUTMODE_CONVERSION, CONVERSION_ON);
            }
        }
    }

    /// 入力先を添えて、押したキーの使い道を決める。
    fn decide_in(&self, ctx: Option<&ITfContext>, vk: u32, lp: LPARAM) -> Action {
        self.st.borrow_mut().key_ctx = ctx.cloned();
        let act = self.decide(vk, lp);
        let mut st = self.st.borrow_mut();
        st.key_ctx = None;
        // アプリに渡るキーを押したら、文節の削除はもう取り消せない (文節を消すキーだけは別。本家と同じ)
        let cut = down(VK_SHIFT) && (vk == VK_BACK.0 as u32 || vk == VK_DELETE.0 as u32);
        if act == Action::Pass && !cut && !crate::keyspec::is_modifier(vk) && st.composer.can_uncut() {
            st.composer.reset();
        }
        act
    }

    fn decide(&self, vk: u32, lp: LPARAM) -> Action {
        let shift = down(VK_SHIFT);
        let ctrl = down(VK_CONTROL);
        let alt = down(VK_MENU);
        // 押しっぱなしの繰り返し (lParamの30bit目)。ウィンドウを開け閉めする動作は繰り返さない
        let repeat = (lp.0 as u32) & (1 << 30) != 0;
        // SendInputで送られた字 (VK_PACKET) はそのままアプリに渡す
        if vk == VK_PACKET.0 as u32 {
            return Action::Pass;
        }
        if let Some(a) = voice::key(vk, ctrl, alt, shift) {
            return a;
        }
        let vkk = VIRTUAL_KEY(vk as u16);
        // US配列 (kbd101) のAlt+`は、Alt付きの漢字キーとして届く。PreserveKeyでは拾えないので、ここで入切する
        if vkk == VK_KANJI {
            return if repeat { Action::Pass } else { Action::Open(None) };
        }
        // 文字コードの付箋が出ている間だけ、Escでそれを消す
        if !alt && vkk == VK_ESCAPE && crate::panel::is_char_visible() {
            crate::panel::hide_char();
            return Action::Eat;
        }
        // Ctrlと一緒の英字は、設定の「キーボード配列」の字で見る
        let cvk = if ctrl { shared::keyboard_layout().map_ctrl(vk) } else { vk };
        // クリップボードの履歴 (設定で残している間だけ)。英数の時も効く
        if crate::clips::key_hit(cvk, ctrl, alt, shift) {
            return if repeat { Action::Eat } else { Action::Cmd(crate::clipwin::NAME) };
        }
        if crate::clipwin::is_open() && !crate::keyspec::is_modifier(vk) {
            if !ctrl && !alt && !shift && crate::clipwin::uses(vk) {
                return Action::Clip(vk);
            }
            // ほかのキーを打ったら閉じて、そのキーはいつもどおり使う
            crate::clipwin::hide();
        }
        // いい感じ変換 (打っている時)
        if crate::ai::enabled() && !self.st.borrow().composer.is_empty() && crate::keyspec::shortcut_matches(&crate::ai::shortcut(), cvk, ctrl, alt, shift) {
            return if repeat { Action::Eat } else { Action::AiConvert };
        }
        if alt {
            // 入力メニューに書いたCtrl+Alt+Shift+5 (続きを書く)
            if ctrl && shift && vk == b'5' as u32 && self.is_open() {
                return if repeat { Action::Eat } else { Action::Cmd("続きを書く") };
            }
            // 打っている途中のCtrl+Alt+Shift+Space: 文の途中に半角の空白を入れる (Altが無ければ全角)
            if ctrl && shift && vkk == VK_SPACE && self.is_open() && !self.st.borrow().composer.is_empty() {
                return if repeat { Action::Eat } else { Action::Compose(Key::Char(' '), Mods { shift, ctrl }) };
            }
            // Mac版の「Optionキーで直接全角英数を入力」に当たる: Alt+キーで全角英数を確定
            if !ctrl && self.is_open() && crate::settings::bool_of("alt_fullwidth", false) {
                if let Some(c) = char_of(vk, lp).filter(|c| c.is_ascii_graphic()) {
                    return Action::Compose(Key::Char(tzk_core::text::full_width(&c.to_string()).chars().next().unwrap_or(c)), Mods { shift: false, ctrl: false });
                }
            }
            return Action::Pass;
        }
        // かなキーを2回: 再変換 (Mac版の設定。オフの時は何もしない)
        if (vk == 0x15 || vk == 0xf2) && crate::settings::bool_of("kana_double", false) && self.st.borrow().composer.is_empty() {
            let now = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() };
            let prev = KANA_AT.with(|k| k.replace(now));
            if now.saturating_sub(prev) < 500 {
                KANA_AT.with(|k| k.set(0));
                return Action::Cmd("再変換");
            }
        }
        let open = self.is_open();
        let (empty, tools) = {
            let st = self.st.borrow();
            (st.composer.is_empty(), st.tools.is_some())
        };
        if empty && !ctrl && !shift && crate::aipanel::wants(vk) {
            return Action::Panel(vk);
        }
        if !empty {
            if let Some(k) = self.meaning_key(vkk, cvk, ctrl, shift) {
                return Action::Meaning(k);
            }
        }
        // 入切のキー
        if repeat {
            match vkk {
                VK_IME_ON | VK_IME_OFF => return Action::Eat,
                VK_DBE_ALPHANUMERIC | VK_NONCONVERT | VK_CONVERT if empty => return Action::Eat,
                _ => {}
            }
        }
        match vkk {
            VK_IME_ON => return Action::Open(Some(true)),
            VK_IME_OFF => return Action::Open(Some(false)),
            VK_DBE_ALPHANUMERIC if empty => return Action::Open(Some(false)),
            VK_NONCONVERT if empty && open => return Action::Open(Some(false)),
            VK_CONVERT if empty => return if open { Action::Reconvert } else { Action::Open(Some(true)) },
            _ => {}
        }
        // Mac版のショートカット (Ctrl+Shift+キー)。日本語入力の時だけ効かせる (打っている途中でも)。
        // 英数の時はアプリに渡す。WindowsではCtrl+Shift+T・W・S・C・Vなどをアプリが使うため。
        // ただし変換中などのE (英語)・A (類語) は、候補の追加に使うのでここでは取らない。
        if ctrl && shift && open {
            let add_to_clause = !empty && matches!(vkk, VK_E | VK_A);
            if !add_to_clause {
                if let Some(name) = crate::commands::shortcut(cvk as u16) {
                    // 再変換している間は、元の文に戻してから言い換え案を出す
                    if name == "言い換え" && !repeat && self.can_rewrite() {
                        return Action::Rewrite;
                    }
                    // 押しっぱなしでウィンドウが開いたり閉じたりしないように、繰り返しでは動かさない
                    return if repeat { Action::Eat } else { Action::Cmd(name) };
                }
            }
        }
        if !open {
            return Action::Pass;
        }
        // 打っている間のCtrl+字は本家と同じ割り当て。割り当ての無い字も、アプリには渡さない
        if ctrl && !shift && !alt && !empty {
            if let Some((k, m)) = ctrl_letter_key(vk, lp) {
                if k == Key::Char('m') && self.on_rewrite_row(None) {
                    return Action::Rewrite;
                }
                return Action::Compose(k, m);
            }
        }
        // 本家のEmacs式のキー (設定でオンにした時だけ)。何も打っていない時のCtrl+Kで切り取り、Ctrl+Yで貼り付け
        if ctrl && empty && !tools && matches!(cvk, 0x4B | 0x59) && crate::settings::bool_of("emacs_kill", false) {
            if cvk == 0x4B {
                return Action::Kill(!shift);
            }
            if !shift && KILL.with(|k| !k.borrow().text.is_empty()) {
                return Action::Yank;
            }
        }
        if tools {
            return match vkk {
                VK_UP | VK_DOWN | VK_RETURN | VK_ESCAPE | VK_SPACE | VK_PRIOR | VK_NEXT | VK_TAB => Action::ToolKey(match vkk {
                    VK_UP => Key::Up,
                    VK_DOWN | VK_TAB | VK_SPACE => Key::Down,
                    VK_RETURN => Key::Enter,
                    VK_PRIOR => Key::PageUp,
                    VK_NEXT => Key::PageDown,
                    _ => Key::Escape,
                }),
                _ => match char_of(vk, lp) {
                    Some(c @ '1'..='9') if !ctrl => Action::ToolKey(Key::Char(c)),
                    _ => Action::ToolKey(Key::Escape),
                },
            };
        }
        // 変換中のCtrl+Shift+E (英語) / Ctrl+Shift+A (シソーラス)
        if ctrl && shift && !empty {
            if repeat {
                return Action::Eat;
            }
            match vkk {
                VK_E => return Action::Extra(true),
                VK_A => return Action::Extra(false),
                _ => {}
            }
        }
        // 確定の取り消し (本家2.874)。戻したまま続けて押すと、前に確定した文まで広げる。
        // 直前に確定した文の後ろでなければ、アプリのCtrl+Backspaceのまま
        if vkk == VK_BACK && ctrl && !shift {
            let undone = self.st.borrow().composer.is_undone();
            if undone && repeat {
                return Action::Eat;
            }
            if (undone || empty && !repeat) && self.can_undo() {
                return Action::Undo;
            }
        }
        // 文節の削除で未確定の文が空になった直後のCtrl+Zは、消した文を戻す
        if empty && ctrl && !shift && cvk == b'Z' as u32 && self.st.borrow().composer.can_uncut() {
            return Action::Compose(Key::Char('z'), Mods { shift, ctrl });
        }
        let m = Mods { shift, ctrl };
        let key = match vkk {
            VK_BACK => Some(Key::Backspace),
            VK_RETURN => Some(Key::Enter),
            VK_ESCAPE => Some(Key::Escape),
            VK_SPACE => Some(Key::Space),
            VK_TAB => Some(Key::Tab),
            VK_LEFT => Some(Key::Left),
            VK_RIGHT => Some(Key::Right),
            VK_UP => Some(Key::Up),
            VK_DOWN => Some(Key::Down),
            VK_HOME => Some(Key::Home),
            VK_END => Some(Key::End),
            VK_PRIOR => Some(Key::PageUp),
            VK_NEXT => Some(Key::PageDown),
            VK_DELETE => Some(Key::Delete),
            VK_F6 | VK_F7 | VK_F8 | VK_F9 | VK_F10 => Some(Key::F((vk - VK_F1.0 as u32 + 1) as u8)),
            VK_CONVERT if !empty && !(ctrl && shift) => Some(Key::Space),
            _ => None,
        };
        if empty {
            // 日本語入力の時のスペースは全角 (Shiftで半角)。「常に半角」なら逆
            if vkk == VK_SPACE && !ctrl {
                return if crate::settings::bool_of("half_space", false) == shift { Action::Compose(Key::Space, m) } else { Action::Pass };
            }
            // 何も打っていない時は、字のキーだけを受ける
            if ctrl || key.is_some() {
                return Action::Pass;
            }
            if (VK_NUMPAD0.0..=VK_DIVIDE.0).contains(&vkk.0) {
                return Action::Pass; // テンキーはそのまま (半角)
            }
            return match input_char(vk, lp, shift) {
                Some(c) if ('!'..='~').contains(&c) || tzk_core::text::is_kana(c) || "、。・「」ー゛゜£".contains(c) => Action::Compose(Key::Char(c), m),
                _ => Action::Pass,
            };
        }
        if let Some(k) = key {
            if k == Key::Enter && self.on_rewrite_row(None) {
                return Action::Rewrite;
            }
            return Action::Compose(k, m);
        }
        // ここから先は文字の入力。Ctrl+字は上で処理済み
        if ctrl {
            return Action::Pass;
        }
        let typed = input_char(vk, lp, shift);
        match typed {
            // 設定「デバッグウィンドウを有効化」: 候補を選んでいる時のdで記録を出し、Dで戻す
            Some(c @ ('d' | 'D')) if crate::debugwin::on() && self.st.borrow().composer.is_converting() => Action::Debug(c == 'd'),
            Some(c @ '1'..='9') if self.on_rewrite_row(Some(c as usize - '1' as usize)) => Action::Rewrite,
            Some(c) if !c.is_control() => Action::Compose(Key::Char(c), m),
            _ => Action::Pass,
        }
    }

    /// 意味パネルが出ている時のキー。パネルに移っていない時は、設定の→キーとCtrl+Fだけを受ける。
    /// 移っている時にほかのキーを押したら、パネルから戻り、そのキーはいつもの動きをする。
    fn meaning_key(&self, vkk: VIRTUAL_KEY, cvk: u32, ctrl: bool, shift: bool) -> Option<MeaningKey> {
        use crate::settings::bool_of;
        if !crate::panel::is_meaning_visible() || !self.st.borrow().composer.is_converting() {
            return None;
        }
        let plain = !ctrl && !shift;
        let c = |ch: u8| ctrl && !shift && cvk == ch as u32;
        if !crate::panel::meaning_focused() {
            let arrow = plain && vkk == VK_RIGHT && bool_of("dict_arrow", true);
            return (arrow || c(b'F') && bool_of("dict_ctrlf", true)).then_some(MeaningKey::Focus);
        }
        let k = match vkk {
            VK_RETURN if plain => Some(MeaningKey::Open),
            VK_LEFT | VK_ESCAPE if plain => Some(MeaningKey::Back),
            VK_DOWN if plain => Some(MeaningKey::Scroll(1)),
            VK_UP if plain => Some(MeaningKey::Scroll(-1)),
            _ if c(b'M') => Some(MeaningKey::Open),
            _ if c(b'B') => Some(MeaningKey::Back),
            _ if c(b'N') => Some(MeaningKey::Scroll(1)),
            _ if c(b'P') => Some(MeaningKey::Scroll(-1)),
            _ => None,
        };
        if k.is_none() && !matches!(vkk, VK_SHIFT | VK_CONTROL | VK_LSHIFT | VK_RSHIFT | VK_LCONTROL | VK_RCONTROL) {
            crate::panel::focus_meaning(false);
        }
        k
    }

    /// 再変換した文で、言い換え案を出せるか。
    fn can_rewrite(&self) -> bool {
        let st = self.st.borrow();
        st.reconvert_original.is_some() && !st.composer.is_empty() && shared::config().paraphrase
    }

    /// 「書き換えする」の行を選んでいるか (digitなら、その番号の行がそれか)。
    fn on_rewrite_row(&self, digit: Option<usize>) -> bool {
        let st = self.st.borrow();
        if st.reconvert_original.is_none() || !st.composer.is_converting() {
            return false;
        }
        let Some(v) = st.composer.view(&shared::config()).cands else { return false };
        let i = match digit {
            Some(k) => v.digit_item(k),
            None => Some(v.sel),
        };
        i.and_then(|i| v.items.get(i)).map(|c| c.kind == tzk_core::CandKind::Rewrite).unwrap_or(false)
    }
}

// ------------------------------------------------------------------ 未確定文字列を文書に出す

impl TextService {
    /// 入力中の状態に、まわりの文 (前後) を添えて頼む。変換は本体 (無ければこのプロセス) がする。
    fn services_run<R>(&self, f: impl FnOnce(&mut crate::session::Session, &str, &str) -> R) -> R {
        let (left, right) = {
            let st = self.st.borrow();
            (tail(&st.left, LEFT_MAX), st.right.clone())
        };
        let mut composer = std::mem::take(&mut self.st.borrow_mut().composer);
        let r = f(&mut composer, &left, &right);
        self.st.borrow_mut().composer = composer;
        r
    }

    /// キーを処理して、結果を文書に出す。
    fn compose(this: &ComObject<TextService>, ctx: &ITfContext, key: Key, m: Mods) -> Result<()> {
        refine::cancel();
        let tid = this.st.borrow().tid;
        // 打ち始めに文脈を読む
        if this.st.borrow().composer.is_empty() {
            let me = this.clone();
            let c2 = ctx.clone();
            let _ = edit(ctx, tid, false, move |ec| {
                let (l, r, readable) = unsafe { around(&c2, ec) };
                let mut st = me.st.borrow_mut();
                // 文脈を読めない入力欄では、これまでに確定した文を使う (shunti IMEと同じ)。
                // 読めて空の時 (文頭・消した後) は使わない
                st.left = if !readable && l.is_empty() { st.history.clone() } else { l };
                st.right = r;
                Ok(())
            });
        }
        if key == Key::Char('\0') {
            return Ok(());
        }
        let t0 = Instant::now();
        let (_, want_refine) = this.services_run(|c, l, r| {
            let ret = c.key(key, m, l, r);
            (ret, c.take_refine_wanted())
        });
        crate::debugwin::add(|| {
            let st = this.st.borrow();
            let v = st.composer.view(&shared::config());
            format!("{key:?} {:.1}ms 読み『{}』 表示『{}』 左『{}』 右『{}』", t0.elapsed().as_secs_f64() * 1000.0, v.reading, v.text, tail(&st.left, 10), st.right.chars().take(10).collect::<String>())
        });
        Self::flush(this, ctx)?;
        if want_refine {
            refine::schedule();
        }
        Ok(())
    }

    /// Composerの状態 (確定した文と未確定文字列) を文書に書く。
    fn flush(this: &ComObject<TextService>, ctx: &ITfContext) -> Result<()> {
        Self::flush_mode(this, ctx, None, false)
    }

    fn flush_mode(this: &ComObject<TextService>, ctx: &ITfContext, gate: Option<u64>, async_only: bool) -> Result<()> {
        if let Some(g) = gate {
            if refine::current_gen() != g {
                return Ok(());
            }
        }
        let tid = this.st.borrow().tid;
        let cfg = shared::config();
        let slot = this.unsent(ctx);
        // 前の頼みがまだ届いていない。選び直しは、届いてから次に打った時にする
        if gate.is_some() && slot.borrow().waiting {
            return Ok(());
        }
        let (commit, view, frozen) = {
            let mut st = this.st.borrow_mut();
            let c = st.composer.take_commit();
            let fz = st.composer.was_frozen();
            (c, st.composer.view(&cfg), fz)
        };
        let mut view = view;
        voice::overlay(&mut view);
        if commit.is_some() && gate.is_none() {
            refine::cancel();
        }
        let before = this.st.borrow().left.clone();
        if view.text.is_empty() || commit.is_some() {
            this.st.borrow_mut().reconvert_original = None;
        }
        if let Some(t) = &commit {
            crate::debugwin::add(|| format!("確定『{t}』"));
            let mut st = this.st.borrow_mut();
            st.left.push_str(t);
            push_history(&mut st.history, t);
            // 本体を失って確定扱いにした文は、読みが分からない。recent には入れない。空白だけの確定も入れない
            if !frozen && !t.trim().is_empty() {
                let reading = st.composer.last_reading();
                st.recent.push((t.clone(), reading));
                if st.recent.len() > 32 {
                    st.recent.remove(0);
                }
            }
        }
        let me = this.clone();
        let c2 = ctx.clone();
        let anchor = std::rc::Rc::new(std::cell::Cell::new(None::<RECT>));
        let a2 = anchor.clone();
        let view2 = view.clone();
        let commit_text = commit.clone();
        let sink: ITfCompositionSink = this.to_interface();
        // 選び直し (gate) は番号を取らない。届くまでに次のキーが来たら、gateの方で捨てる
        let seq = if gate.is_none() || commit.is_some() { slot.borrow_mut().push(commit.as_deref()) } else { slot.borrow().seq };
        let s2 = slot.clone();
        let write = move |ec: u32| -> Result<()> {
            if let Some(g) = gate {
                if refine::current_gen() != g {
                    return Ok(());
                }
            }
            let Some(commit) = s2.borrow_mut().take(seq) else { return Ok(()) };
            stuck::arrived();
            let r = unsafe { me.write(ec, &c2, &sink, commit.as_deref(), &view2)? };
            a2.set(r);
            if gate.is_some() {
                crate::maki::monitor(&view2);
            }
            Ok(())
        };
        let asked = if async_only { edit_async(ctx, tid, true, write) } else { edit(ctx, tid, true, write) };
        if let Err(e) = asked {
            let _ = slot.borrow_mut().take(seq);
            return Err(e);
        }
        if gate.is_none() && slot.borrow().waiting {
            stuck::watch(slot);
        }
        if let Some(r) = anchor.get() {
            this.st.borrow_mut().last_anchor = Some(r);
        }
        if gate.is_none() {
            crate::maki::monitor(&view);
            crate::emojipick::query(&view.reading);
            if let Some(t) = &commit_text {
                if !frozen {
                    Self::proofread(this, t, &before);
                }
            }
            match &view.cands {
                Some(cv) => {
                    let me = this.clone();
                    let c3 = ctx.clone();
                    let debug = crate::debugwin::view(cv);
                    let cv = debug.as_ref().unwrap_or(cv);
                    candwin::show(cv, anchor.get().unwrap_or_else(|| crate::caretpos::fallback(Default::default()).unwrap_or_default()), Box::new(move |i| Self::pick(&me, &c3, i)));
                    // 予測は1頁に収まるので、ホイールで送る物が無い
                    if cv.kind == tzk_core::ListKind::Predict {
                        return Ok(());
                    }
                    let me = this.clone();
                    let c4 = ctx.clone();
                    candwin::set_on_page(Box::new(move |down| {
                        let _ = Self::compose(&me, &c4, if down { Key::PageDown } else { Key::PageUp }, Mods::default());
                    }));
                }
                None if !view.pred.is_empty() => {
                    // 打っている間の予測。まだ何も選んでいない
                    let items = view.pred.iter().map(|t| tzk_core::Cand { text: t.clone(), ..Default::default() }).collect();
                    let me = this.clone();
                    let c3 = ctx.clone();
                    let at = anchor.get().unwrap_or_else(|| crate::caretpos::fallback(Default::default()).unwrap_or_default());
                    candwin::show(&tzk_core::CandView::predict(items, usize::MAX), at, Box::new(move |i| Self::pick(&me, &c3, i)));
                }
                None if !view.text.is_empty() => candwin::linger(),
                None => candwin::hide(),
            }
        }
        Ok(())
    }

    /// この入力欄へまだ書けていない分。入力欄が変わったら新しく始める。
    fn unsent(&self, ctx: &ITfContext) -> Rc<RefCell<Unsent>> {
        let mut st = self.st.borrow_mut();
        match &st.unsent {
            Some((c, u)) if c == ctx => u.clone(),
            _ => {
                let u = Rc::<RefCell<Unsent>>::default();
                st.unsent = Some((ctx.clone(), u.clone()));
                u
            }
        }
    }

    fn refine_apply(this: &ComObject<TextService>, gen: u64) {
        if refine::current_gen() != gen {
            return;
        }
        let ctx = this.st.borrow().ctx.clone();
        let Some(ctx) = ctx else { return };
        if this.st.borrow().composition.is_none() {
            return;
        }
        if let Err(e) = Self::flush_mode(this, &ctx, Some(gen), true) {
            log(&format!("refine apply error {e:?}"));
        }
    }

    /// 候補ウィンドウの行をクリックした。
    /// 確定した文の校正。誤りらしい所があれば、巻物を開いていれば巻物に、そうでなければ文字の下に知らせる。
    fn proofread(_this: &ComObject<TextService>, committed: &str, before: &str) {
        use crate::settings::bool_of;
        if !bool_of("proofread", true) {
            return;
        }
        let notes = tzk_core::proofread::check(shared::data(), committed, before, bool_of("proofread_style", true), bool_of("proofread_repeat", true));
        if notes.is_empty() {
            return;
        }
        // Mac版と同じ: 黄色い知らせを出し、付箋に「校正：…」の行を溜める
        let all: Vec<String> = notes.iter().map(|n| format!("校正：{}", n.text)).collect();
        crate::toast::show(&all.join("\n"));
        crate::notes::add_proofread(&all);
    }

    fn pick(this: &ComObject<TextService>, ctx: &ITfContext, i: usize) {
        if crate::debugwin::shown() {
            return;
        }
        let (n, rewrite) = {
            let st = this.st.borrow();
            let v = st.composer.view(&shared::config());
            if i < v.pred.len() || v.cands.as_ref().map(|c| c.kind == tzk_core::ListKind::Predict).unwrap_or(false) {
                drop(st);
                let _ = Self::compose(this, ctx, Key::Row(i as u8), Mods::default());
                return;
            }
            let rewrite = v.cands.as_ref().and_then(|c| c.items.get(i)).map(|c| c.kind == tzk_core::CandKind::Rewrite).unwrap_or(false);
            (v.cands.and_then(|c| c.row_number(i)), rewrite)
        };
        if rewrite {
            Self::rewrite(this, ctx);
            return;
        }
        let Some(k) = n else { return };
        if k < 9 {
            let _ = Self::compose(this, ctx, Key::Char((b'1' + k as u8) as char), Mods::default());
        }
    }

    /// アプリが終わらせた未確定の文に改行の印が残っていれば、本物の改行にする。
    fn put_new_lines(me: &ComObject<TextService>, ec: u32, comp: &ITfComposition) {
        let mark = tzk_core::compose::NEW_LINE;
        if !me.st.borrow().composer.view(&shared::config()).text.contains(mark) {
            return;
        }
        me.services_run(|c, l, r| c.key(Key::Enter, Mods::default(), l, r));
        crate::diag("terminated with a new line");
        let Some(text) = me.st.borrow_mut().composer.take_commit().filter(|t| t.contains('\n')) else { return };
        unsafe {
            if let Ok(r) = comp.GetRange() {
                if range_text(ec, &r, 65536) == text.replace('\n', mark) {
                    let _ = r.SetText(ec, 0, &wide(&text));
                }
            }
        }
    }

    /// 編集のセッションの中で、確定した文と未確定文字列を書く。返り値は候補ウィンドウを出す位置。
    unsafe fn write(&self, ec: u32, ctx: &ITfContext, sink: &ITfCompositionSink, commit: Option<&str>, view: &View) -> Result<Option<RECT>> {
        let atoms = self.st.borrow().atoms;
        let prop = ctx.GetProperty(&GUID_PROP_ATTRIBUTE).ok();
        let mut comp = self.st.borrow().composition.clone();
        crate::diag(&format!("write commit={:?} view={:?}", commit, view.text));
        if let Some(text) = commit {
            match comp.take() {
                Some(c) => {
                    let r = c.GetRange()?;
                    r.SetText(ec, 0, &wide(text))?;
                    if let Some(p) = &prop {
                        let _ = p.Clear(ec, &r);
                    }
                    let _ = r.Collapse(ec, TF_ANCHOR_END);
                    set_caret(ctx, ec, &r);
                    let _ = c.EndComposition(ec);
                }
                None => {
                    if let Ok(ins) = ctx.cast::<ITfInsertAtSelection>() {
                        if let Ok(r) = ins.InsertTextAtSelection(ec, INSERT_TEXT_AT_SELECTION_FLAGS(0), &wide(text)) {
                            let _ = r.Collapse(ec, TF_ANCHOR_END);
                            set_caret(ctx, ec, &r);
                        }
                    }
                }
            }
            self.st.borrow_mut().composition = None;
            self.st.borrow_mut().reconvert_backup = None;
        }
        if view.text.is_empty() {
            // 再変換を Esc で取り消した時は、消した元の文を戻す
            let restore = if commit.is_none() { self.st.borrow().reconvert_backup.clone() } else { None };
            let mut restored = false;
            let select = std::mem::take(&mut self.st.borrow_mut().select_restored);
            if let Some(c) = comp.take() {
                let mut whole = None;
                if let Ok(r) = c.GetRange() {
                    match &restore {
                        Some(text) => {
                            if r.SetText(ec, 0, &wide(text)).is_ok() {
                                restored = true;
                                if let Some(p) = &prop {
                                    let _ = p.Clear(ec, &r);
                                }
                                whole = Some(r);
                            }
                        }
                        None => {
                            let _ = r.SetText(ec, 0, &[]);
                        }
                    }
                }
                let _ = c.EndComposition(ec);
                if let Some(r) = whole.filter(|_| select) {
                    set_caret(ctx, ec, &r);
                }
            } else if let Some(text) = &restore {
                if let Ok(ins) = ctx.cast::<ITfInsertAtSelection>() {
                    if let Ok(r) = ins.InsertTextAtSelection(ec, INSERT_TEXT_AT_SELECTION_FLAGS(0), &wide(text)) {
                        let _ = r.Collapse(ec, TF_ANCHOR_END);
                        set_caret(ctx, ec, &r);
                        restored = true;
                    }
                }
            }
            if restored {
                self.st.borrow_mut().reconvert_backup = None;
            }
            self.st.borrow_mut().composition = None;
            return Ok(None);
        }
        let c = match comp {
            Some(c) => c,
            None => {
                let ins = ctx.cast::<ITfInsertAtSelection>()?;
                let r = ins.InsertTextAtSelection(ec, TF_IAS_QUERYONLY, &[])?;
                let cc = ctx.cast::<ITfContextComposition>()?;
                let c = cc.StartComposition(ec, &r, sink)?;
                self.st.borrow_mut().composition = Some(c.clone());
                self.st.borrow_mut().ctx = Some(ctx.clone());
                c
            }
        };
        let r = c.GetRange()?;
        r.SetText(ec, TF_ST_CORRECTION, &wide(&view.text))?;
        if let Some(p) = &prop {
            let _ = p.Clear(ec, &r);
            for sp in &view.spans {
                let atom = match sp.kind {
                    SpanKind::Input => atoms[0],
                    SpanKind::Converted => atoms[1],
                    SpanKind::Focus => atoms[2],
                };
                if let Some(sub) = sub_range(ec, &r, sp.start, sp.len) {
                    let _ = p.SetValue(ec, &sub, &VARIANT::from(atom as i32));
                }
            }
        }
        if let Some(caret) = sub_range(ec, &r, view.caret, 0) {
            set_caret(ctx, ec, &caret);
        }
        // 候補ウィンドウの位置。取れなければ代わりの位置にし、少し後に取り直す (配置待ちのアプリ)
        let (rect, _) = anchor_rect(ctx, ec, &r, view.anchor, true);
        candwin::set_vertical(vertical_at(ctx, ec, &r));
        Ok(Some(rect))
    }

    fn end_composition(this: &ComObject<TextService>, commit: bool) {
        refine::cancel();
        voice::settle();
        let ctx = this.st.borrow().ctx.clone();
        let has = this.st.borrow().composition.is_some();
        if commit && has {
            if let Some(ctx) = ctx {
                this.services_run(|c, l, r| c.key(Key::Enter, Mods::default(), l, r));
                let _ = Self::flush(this, &ctx);
            }
        }
        let mut st = this.st.borrow_mut();
        st.composer.reset();
        st.composition = None;
        st.reconvert_backup = None;
        st.reconvert_original = None;
        candwin::hide();
    }
}

/// 文節の頭 1 字の画面の矩形。GetTextExt で取れない時は caretpos の代わりの位置。
/// retry なら、取れなかった時に 30ms ごとに最大 20 回取り直す (TS_E_NOLAYOUT を返すアプリ)。
unsafe fn anchor_rect(ctx: &ITfContext, ec: u32, r: &ITfRange, at: usize, retry: bool) -> (RECT, bool) {
    use crate::caretpos;
    let Ok(v) = ctx.GetActiveView() else { return (caretpos::fallback(Default::default()).unwrap_or_default(), false) };
    let hwnd = v.GetWnd().unwrap_or_default();
    let mut rect = RECT::default();
    let mut ok = false;
    if let Some(a) = sub_range(ec, r, at, 1).or_else(|| sub_range(ec, r, at, 0)) {
        let mut clipped = BOOL(0);
        ok = v.GetTextExt(ec, &a, &mut rect, &mut clipped).is_ok() && caretpos::usable(&rect);
    }
    if ok {
        caretpos::remember(hwnd, rect);
        candwin::hold(false);
        pos_retry::stop();
        return (rect, true);
    }
    if retry {
        // この窓でまだ一度も位置が取れていなければ、取れるまで候補ウィンドウを出さない
        candwin::hold(!caretpos::known(hwnd));
        pos_retry::start(at);
    }
    (caretpos::fallback(hwnd).unwrap_or_default(), false)
}

mod undo;
pub mod voice;

/// 頼んだ文が入力欄へ届かないままなら、利用者に知らせる。
/// 非同期で頼み直した文はふつうすぐに届くので、1秒待っても届かない時だけ知らせる。
mod stuck {
    use super::*;
    use std::cell::Cell;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};

    const WAIT_MS: u32 = 1000;

    thread_local! {
        static SLOT: RefCell<Option<Rc<RefCell<Unsent>>>> = const { RefCell::new(None) };
        static TIMER: Cell<usize> = const { Cell::new(0) };
        static TOLD: Cell<bool> = const { Cell::new(false) };
    }

    pub fn watch(slot: Rc<RefCell<Unsent>>) {
        SLOT.set(Some(slot));
        if TIMER.get() == 0 && !TOLD.get() {
            TIMER.set(unsafe { SetTimer(None, 0, WAIT_MS, Some(tick)) });
        }
    }

    /// 届いた。
    pub fn arrived() {
        stop();
        if TOLD.take() {
            crate::diag("edit: arrived after all");
        }
    }

    /// 届いていない事を知らせてあるか。
    pub fn told() -> bool {
        TOLD.get()
    }

    pub fn stop() {
        let t = TIMER.replace(0);
        if t != 0 {
            unsafe {
                let _ = KillTimer(None, t);
            }
        }
    }

    unsafe extern "system" fn tick(_: HWND, _: u32, _: usize, _: u32) {
        stop();
        if SLOT.take().is_some_and(|s| s.borrow().waiting) {
            crate::diag("edit: still waiting");
            TOLD.set(true);
            crate::maki::say(if voice::just_put() { voice::LOST } else { "文字が入力欄に届いていません。ほかの入力欄を選ぶか、Win+Spaceで入力方式を選び直してください" });
        }
    }
}

/// 位置をすぐ教えないアプリ (Discord phoenix・Firefox) で、少し待って取り直す。
mod pos_retry {
    use super::*;
    use std::cell::Cell;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};
    thread_local! {
        static LEFT: Cell<u32> = const { Cell::new(0) };
        static AT: Cell<usize> = const { Cell::new(0) };
        static TIMER: Cell<usize> = const { Cell::new(0) };
    }

    /// 取り直しを予約する。1 打につき 20 回まで
    pub fn start(at: usize) {
        AT.set(at);
        if TIMER.get() != 0 {
            return;
        }
        LEFT.set(20);
        TIMER.set(unsafe { SetTimer(None, 0, 30, Some(tick)) });
    }

    pub fn stop() {
        LEFT.set(0);
        let t = TIMER.replace(0);
        if t != 0 {
            unsafe {
                let _ = KillTimer(None, t);
            }
        }
    }

    unsafe extern "system" fn tick(_: HWND, _: u32, _: usize, _: u32) {
        let n = LEFT.get();
        if n == 0 {
            return stop();
        }
        LEFT.set(n - 1);
        let Some(me) = CURRENT.with(|c| c.borrow().clone()) else {
            stop();
            return candwin::reveal();
        };
        let (ctx, comp, tid) = {
            let st = me.st.borrow();
            (st.ctx.clone(), st.composition.clone(), st.tid)
        };
        let (Some(ctx), Some(comp)) = (ctx, comp) else { return stop() };
        let at = AT.get();
        let c2 = ctx.clone();
        let _ = edit(&ctx, tid, false, move |ec| {
            let r = comp.GetRange()?;
            let (rect, got) = anchor_rect(&c2, ec, &r, at, false);
            if got {
                me.st.borrow_mut().last_anchor = Some(rect);
                candwin::move_to(rect);
            }
            Ok(())
        });
        if LEFT.get() == 0 {
            // 最後まで取れなかった。代わりの位置で出す
            stop();
            candwin::reveal();
        }
    }
}

/// 打鍵が止まったら本体に zenz の選び直しを頼み、結果を非同期の編集で文書に当てる。
mod refine {
    use super::*;
    use std::cell::Cell;
    use std::time::{Duration, Instant};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};

    const POLL_MS: u32 = 30;
    const MAX_WAIT_MS: u64 = 2000;

    thread_local! {
        static TIMER: Cell<usize> = const { Cell::new(0) };
        static GEN: Cell<u64> = const { Cell::new(1) };
        static PENDING: Cell<u64> = const { Cell::new(0) };
        static DEADLINE: Cell<Option<Instant>> = const { Cell::new(None) };
    }

    pub fn current_gen() -> u64 {
        GEN.get()
    }

    fn stop_timer() {
        let t = TIMER.replace(0);
        if t != 0 {
            unsafe {
                let _ = KillTimer(None, t);
            }
        }
    }

    /// タイマーを止めて、予約済みの更新を古くする (キー・フォーカス移動・確定・無効化)。
    pub fn cancel() {
        GEN.set(GEN.get().wrapping_add(1).max(1));
        PENDING.set(0);
        DEADLINE.set(None);
        stop_timer();
    }

    /// 打鍵の返事が選び直しを求めたら、止まるまで待つタイマーを (再) 始める。
    pub fn schedule() {
        stop_timer();
        let g = GEN.get();
        PENDING.set(g);
        DEADLINE.set(None);
        start_timer(tzk_core::compose::ZENZ_DEFER_MS);
    }

    fn start_timer(ms: u32) {
        let id = unsafe { SetTimer(None, 0, ms, Some(tick)) };
        TIMER.set(id);
    }

    unsafe extern "system" fn tick(_: HWND, _: u32, _: usize, _: u32) {
        let g = GEN.get();
        stop_timer();
        if PENDING.get() != g {
            return;
        }
        let Some(me) = CURRENT.with(|c| c.borrow().clone()) else {
            PENDING.set(0);
            DEADLINE.set(None);
            return;
        };
        let (left, right) = {
            let st = me.st.borrow();
            (tail(&st.left, LEFT_MAX), st.right.clone())
        };
        let ans = {
            let mut st = me.st.borrow_mut();
            st.composer.refine(&left, &right)
        };
        if PENDING.get() != g || GEN.get() != g {
            return;
        }
        match ans {
            Some(1) => {
                let now = Instant::now();
                let deadline = match DEADLINE.get() {
                    Some(d) => d,
                    None => {
                        let d = now + Duration::from_millis(MAX_WAIT_MS);
                        DEADLINE.set(Some(d));
                        d
                    }
                };
                if now >= deadline {
                    PENDING.set(0);
                    DEADLINE.set(None);
                    return;
                }
                start_timer(POLL_MS);
            }
            Some(2) => {
                PENDING.set(0);
                DEADLINE.set(None);
                TextService::refine_apply(&me, g);
            }
            _ => {
                PENDING.set(0);
                DEADLINE.set(None);
            }
        }
    }
}

unsafe fn sub_range(ec: u32, r: &ITfRange, start: usize, len: usize) -> Option<ITfRange> {
    let s = r.Clone().ok()?;
    s.Collapse(ec, TF_ANCHOR_START).ok()?;
    let mut moved = 0;
    if len + start > 0 {
        s.ShiftEnd(ec, (start + len) as i32, &mut moved, std::ptr::null()).ok()?;
    }
    if start > 0 {
        s.ShiftStart(ec, start as i32, &mut moved, std::ptr::null()).ok()?;
    }
    Some(s)
}

// ------------------------------------------------------------------ コンパートメント

fn compartment(tm: &ITfThreadMgr, g: &GUID) -> Option<ITfCompartment> {
    unsafe { tm.cast::<ITfCompartmentMgr>().ok()?.GetCompartment(g).ok() }
}

pub fn compartment_get(tm: &ITfThreadMgr, g: &GUID) -> i32 {
    compartment(tm, g)
        .and_then(|c| unsafe { c.GetValue().ok() })
        .and_then(|v| i32::try_from(&v).ok())
        .unwrap_or(0)
}

pub fn compartment_set(tm: &ITfThreadMgr, tid: u32, g: &GUID, v: i32) {
    if let Some(c) = compartment(tm, g) {
        unsafe {
            let _ = c.SetValue(tid, &VARIANT::from(v));
        }
    }
}

// ------------------------------------------------------------------ TSFの入口

impl ITfTextInputProcessor_Impl for TextService_Impl {
    fn Activate(&self, ptim: Option<&ITfThreadMgr>, tid: u32) -> Result<()> {
        self.ActivateEx(ptim, tid, 0)
    }

    fn Deactivate(&self) -> Result<()> {
        log("deactivate start");
        refine::cancel();
        crate::maki::monitor(&View::default());
        let me = self.to_object();
        TextService::end_composition(&me, true);
        voice::stop_timer();
        stuck::stop();
        let (tm, tid, tmc, oc, lb) = {
            let st = self.st.borrow();
            (st.tm.clone(), st.tid, st.tm_cookie, st.open_cookie, st.langbar.clone())
        };
        if let Some(tm) = tm {
            unsafe {
                if let Ok(src) = tm.cast::<ITfSource>() {
                    let _ = src.UnadviseSink(tmc);
                }
                if let Some(c) = compartment(&tm, &GUID_COMPARTMENT_KEYBOARD_OPENCLOSE) {
                    if let Ok(src) = c.cast::<ITfSource>() {
                        let _ = src.UnadviseSink(oc);
                    }
                }
                if let Ok(km) = tm.cast::<ITfKeystrokeMgr>() {
                    let _ = km.UnadviseKeyEventSink(tid);
                    for g in [PK_TOGGLE_ALT, PK_TOGGLE_KANJI, PK_TOGGLE_AUTO, PK_TOGGLE_ENLW, PK_TOGGLE_ALT_KANA, PK_TOGGLE_KANA, PK_TOGGLE_ALT_CHAR, PK_TOGGLE_ALT_KANJI] {
                        let _ = km.UnpreserveKey(&g, std::ptr::null());
                    }
                }
                if let (Some(lb), Ok(lbm)) = (lb, tm.cast::<ITfLangBarItemMgr>()) {
                    let _ = lbm.RemoveItem(&lb);
                }
            }
        }
        candwin::destroy();
        crate::panel::destroy();
        crate::emojipick::destroy();
        log("deactivate: windows");
        crate::prefs::destroy();
        crate::pomodoro::destroy();
        crate::toranomaki::destroy();
        crate::textproc::destroy();
        crate::aipanel::destroy();
        crate::toast::destroy();
        crate::canvas::destroy();
        crate::notes::destroy();
        crate::kakizome::destroy();
        crate::clipwin::destroy();
        crate::dictui::destroy();
        crate::tableui::destroy();
        crate::rankui::destroy();
        crate::textdef::destroy();
        // 巻物は Mac版と同じく、入力欄から離れても残す (自分で閉じるまで消さない)
        crate::smoke::destroy();
        crate::modeind::destroy();
        log("deactivate: prefs gone");
        crate::maki::monitor_clear();
        CURRENT.with(|c| *c.borrow_mut() = None);
        *self.st.borrow_mut() = State::default();
        Ok(())
    }
}

impl ITfTextInputProcessorEx_Impl for TextService_Impl {
    fn ActivateEx(&self, ptim: Option<&ITfThreadMgr>, tid: u32, _flags: u32) -> Result<()> {
        let tm = ptim.ok_or(windows::core::Error::from(E_INVALIDARG))?.clone();
        CURRENT.with(|c| *c.borrow_mut() = Some(self.to_object()));
        log(&format!("activate tid={tid}"));
        crate::install_panic_log();
        // 変換は常駐の本体に頼む (つなげなければ、このプロセスでエンジンを開く)
        self.st.borrow_mut().composer.connect();
        {
            let mut st = self.st.borrow_mut();
            st.tm = Some(tm.clone());
            st.tid = tid;
        }
        unsafe {
            let src = tm.cast::<ITfSource>()?;
            let sink: ITfThreadMgrEventSink = self.to_interface();
            let cookie = src.AdviseSink(&ITfThreadMgrEventSink::IID, &sink)?;
            self.st.borrow_mut().tm_cookie = cookie;

            let km = tm.cast::<ITfKeystrokeMgr>()?;
            let ks: ITfKeyEventSink = self.to_interface();
            km.AdviseKeyEventSink(tid, &ks, TRUE)?;
            for (g, vk, m, d) in [
                (PK_TOGGLE_ALT, VK_OEM_3.0 as u32, TF_MOD_ALT, "入切（Alt+`）"),
                (PK_TOGGLE_ALT_KANA, VK_OEM_AUTO.0 as u32, TF_MOD_ALT, "入切（Alt+半角/全角）"),
                (PK_TOGGLE_KANJI, VK_KANJI.0 as u32, 0, "入切（漢字）"),
                (PK_TOGGLE_ALT_KANJI, VK_KANJI.0 as u32, TF_MOD_ALT, "入切（Alt+漢字）"),
                (PK_TOGGLE_KANA, VK_KANA.0 as u32, 0, "入切（かな）"),
                (PK_TOGGLE_AUTO, VK_OEM_AUTO.0 as u32, 0, "入切（半角/全角）"),
                (PK_TOGGLE_ENLW, VK_OEM_ENLW.0 as u32, 0, "入切（英数）"),
            ] {
                let pk = TF_PRESERVEDKEY { uVKey: vk, uModifiers: m };
                let r = km.PreserveKey(tid, &g, &pk, &wide(d));
                log(&format!("PreserveKey {d} vk={vk:#x} mods={m} -> {:?}", r.as_ref().map(|_| ()).map_err(|e| e.code())));
            }
            // 「`」を今の配列で打つキー。英語配列では上のAlt+`と同じなので足さない。
            // 日本語配列ではShift+@なので、Alt+Shift+@でも入切する
            let scan = windows::Win32::UI::Input::KeyboardAndMouse::VkKeyScanW('`' as u16);
            if scan != -1 && (scan & 0xff) as u32 != 0 {
                let vk = (scan & 0xff) as u32;
                let mut m = TF_MOD_ALT;
                if scan & 0x100 != 0 {
                    m |= TF_MOD_SHIFT;
                }
                if (scan & 0x600) == 0 && !(vk == VK_OEM_3.0 as u32 && m == TF_MOD_ALT) {
                    let pk = TF_PRESERVEDKEY { uVKey: vk, uModifiers: m };
                    let r = km.PreserveKey(tid, &PK_TOGGLE_ALT_CHAR, &pk, &wide("入切（Alt+`）"));
                    log(&format!("PreserveKey Alt+` (今の配列) vk={vk:#x} mods={m} -> {:?}", r.as_ref().map(|_| ()).map_err(|e| e.code())));
                }
            }

            if let Some(c) = compartment(&tm, &GUID_COMPARTMENT_KEYBOARD_OPENCLOSE) {
                if let Ok(src) = c.cast::<ITfSource>() {
                    let cs: ITfCompartmentEventSink = self.to_interface();
                    if let Ok(ck) = src.AdviseSink(&ITfCompartmentEventSink::IID, &cs) {
                        self.st.borrow_mut().open_cookie = ck;
                    }
                }
            }

            if let Ok(cm) = windows::Win32::System::Com::CoCreateInstance::<_, ITfCategoryMgr>(
                &CLSID_TF_CategoryMgr,
                None,
                windows::Win32::System::Com::CLSCTX_INPROC_SERVER,
            ) {
                let mut atoms = [0u32; 3];
                for (i, g) in attrs::ALL.iter().enumerate() {
                    atoms[i] = cm.RegisterGUID(g).unwrap_or(0);
                }
                self.st.borrow_mut().atoms = atoms;
            }

            if let Ok(lbm) = tm.cast::<ITfLangBarItemMgr>() {
                let me = self.to_object();
                let lb = crate::langbar::LangBar::create(me);
                if lbm.AddItem(&lb).is_ok() {
                    self.st.borrow_mut().langbar = Some(lb);
                }
            }
        }
        // このソフトで前に使った入切に戻す (覚えていなければ設定の既定)
        ACTIVATING.with(|a| a.set(true));
        self.set_open(crate::appopen::initial());
        ACTIVATING.with(|a| a.set(false));
        Ok(())
    }
}

thread_local! {
    /// 有効化の時に戻した入切は、ソフトごとの記憶に書かない
    static ACTIVATING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

impl ITfThreadMgrEventSink_Impl for TextService_Impl {
    fn OnInitDocumentMgr(&self, _p: Option<&ITfDocumentMgr>) -> Result<()> {
        Ok(())
    }
    fn OnUninitDocumentMgr(&self, _p: Option<&ITfDocumentMgr>) -> Result<()> {
        Ok(())
    }
    fn OnSetFocus(&self, _focus: Option<&ITfDocumentMgr>, _prev: Option<&ITfDocumentMgr>) -> Result<()> {
        // フォーカスが移ったら、打ちかけの文は確定する
        refine::cancel();
        let me = self.to_object();
        TextService::end_composition(&me, true);
        me.st.borrow_mut().history.clear();
        Ok(())
    }
    fn OnPushContext(&self, _p: Option<&ITfContext>) -> Result<()> {
        refine::cancel();
        Ok(())
    }
    fn OnPopContext(&self, _p: Option<&ITfContext>) -> Result<()> {
        refine::cancel();
        Ok(())
    }
}

impl ITfCompositionSink_Impl for TextService_Impl {
    fn OnCompositionTerminated(&self, ec: u32, c: Option<&ITfComposition>) -> Result<()> {
        // アプリが未確定文字列を確定させた (クリックなど)
        refine::cancel();
        if let Some(c) = c {
            voice::unmark(ec, c);
        }
        let listening = voice::on();
        voice::settle();
        if let Some(c) = c.filter(|_| !listening) {
            TextService::put_new_lines(&self.to_object(), ec, c);
        }
        let mut st = self.st.borrow_mut();
        st.composer.reset();
        st.composition = None;
        st.reconvert_backup = None;
        st.reconvert_original = None;
        candwin::hide();
        Ok(())
    }
}

impl ITfDisplayAttributeProvider_Impl for TextService_Impl {
    fn EnumDisplayAttributeInfo(&self) -> Result<IEnumTfDisplayAttributeInfo> {
        Ok(attrs::AttrEnum::new())
    }
    fn GetDisplayAttributeInfo(&self, guid: *const GUID) -> Result<ITfDisplayAttributeInfo> {
        unsafe { guid.as_ref() }.and_then(attrs::info).ok_or(E_INVALIDARG.into())
    }
}

impl ITfCompartmentEventSink_Impl for TextService_Impl {
    fn OnChange(&self, rguid: *const GUID) -> Result<()> {
        if unsafe { *rguid } == GUID_COMPARTMENT_KEYBOARD_OPENCLOSE {
            let open = self.is_open();
            if !ACTIVATING.with(|a| a.get()) {
                crate::appopen::changed(open);
            }
            if !open {
                let me = self.to_object();
                TextService::end_composition(&me, true);
                crate::tools::close();
                self.st.borrow_mut().tools = None;
            }
            let lb = self.st.borrow().langbar.clone();
            if let Some(lb) = lb {
                crate::langbar::refresh(&lb);
            }
            // Mac版と同じく、切り替えた印を文字のそばに少し出す
            let anchor = self.st.borrow().last_anchor;
            crate::modeind::show(open, anchor);
        }
        Ok(())
    }
}

impl ITfKeyEventSink_Impl for TextService_Impl {
    fn OnSetFocus(&self, _f: BOOL) -> Result<()> {
        refine::cancel();
        Ok(())
    }

    fn OnTestKeyDown(&self, pic: Option<&ITfContext>, wparam: WPARAM, lparam: LPARAM) -> Result<BOOL> {
        let repeat = (lparam.0 as u32) & (1 << 30) != 0;
        self.track_ctrl_once(wparam.0 as u32, repeat);
        let vk = wparam.0 as u32;
        let act = self.decide_in(pic, vk, lparam);
        let eat = act != Action::Pass;
        // 切り取りをつなぐのは、続けて押した時だけ
        if !matches!(act, Action::Kill(_)) && !crate::keyspec::is_modifier(vk) {
            KILL.with(|k| k.borrow_mut().chain = false);
        }
        // OnKeyDown でもう一度 decide すると、かなキー2回のような「1回だけ効く」判断が消える。
        // 決めた動作をそのまま渡す。
        PENDING_KEY.with(|p| *p.borrow_mut() = if eat { Some((vk, act)) } else { None });
        Ok(BOOL::from(eat))
    }

    fn OnKeyDown(&self, pic: Option<&ITfContext>, wparam: WPARAM, lparam: LPARAM) -> Result<BOOL> {
        let vk = wparam.0 as u32;
        let repeat = (lparam.0 as u32) & (1 << 30) != 0;
        // アプリによっては OnTestKeyDown が来ず、OnKeyDown だけが来る (Ctrl など)。
        self.track_ctrl_once(vk, repeat);
        let mut act = match PENDING_KEY.with(|p| p.borrow_mut().take()) {
            Some((k, a)) if k == vk => a,
            _ => self.decide_in(pic, vk, lparam),
        };
        if act == Action::VoiceTake {
            voice::take();
            act = self.decide_in(pic, vk, lparam);
        }
        // Shiftを押しただけのような、使わないキーでは選び直しを止めない
        if act != Action::Pass {
            refine::cancel();
        }
        // 再変換の取り消しは Esc の時だけ。ほかのキーを打ったら、戻す用の控えは捨てる
        if vk != 0x1B {
            self.st.borrow_mut().reconvert_backup = None;
        }
        log(&format!("keydown vk={:#x} ctx={} open={} act={}", wparam.0, pic.is_some(), self.is_open(), act != Action::Pass));
        let me = self.to_object();
        // 入力先 (ITfContext) が無くても動く物: 入切、ショートカットのウィンドウ、数字キーのパネル
        match act {
            Action::Pass => return Ok(FALSE),
            Action::Open(v) => {
                let on = v.unwrap_or(!self.is_open());
                self.set_open(on);
                return Ok(TRUE);
            }
            Action::Cmd(name) => {
                crate::commands::run(name);
                return Ok(TRUE);
            }
            Action::Panel(vk) => {
                crate::aipanel::key(vk);
                return Ok(TRUE);
            }
            Action::Clip(vk) => {
                crate::clipwin::key(vk);
                return Ok(TRUE);
            }
            Action::Eat => return Ok(TRUE),
            Action::VoiceEsc => {
                voice::escape();
                return Ok(TRUE);
            }
            Action::Meaning(k) => {
                match k {
                    MeaningKey::Focus => crate::panel::focus_meaning(true),
                    MeaningKey::Back => crate::panel::focus_meaning(false),
                    MeaningKey::Open => crate::panel::open_meaning(),
                    MeaningKey::Scroll(d) => crate::panel::scroll_meaning(d),
                }
                return Ok(TRUE);
            }
            Action::Yank => {
                let t = KILL.with(|k| k.borrow().text.clone());
                return Ok(BOOL::from(insert_at_selection(&t)));
            }
            _ => {}
        }
        let Some(ctx) = pic else { return Ok(FALSE) };
        match act {
            Action::Kill(forward) => return Ok(BOOL::from(TextService::kill(&me, ctx, forward))),
            Action::Rewrite => TextService::rewrite(&me, ctx),
            Action::Debug(on) => {
                crate::debugwin::show(on);
                let _ = TextService::flush(&me, ctx);
            }
            Action::Compose(k, m) => {
                if let Err(e) = TextService::compose(&me, ctx, k, m) {
                    log(&format!("compose error {e:?}"));
                }
            }
            Action::Reconvert => TextService::reconvert(&me, ctx),
            Action::Undo => TextService::undo_commit(&me, ctx),
            Action::Extra(english) => {
                let found = me.services_run(|c, l, r| c.extra(english, l, r));
                if !found {
                    crate::maki::say(if english { "英語に変換できる語がありません" } else { "シソーラスに登録がありません" });
                }
                if let Err(e) = TextService::flush(&me, ctx) {
                    log(&format!("extra error {e:?}"));
                }
            }
            Action::ToolKey(k) => TextService::tool_key(&me, ctx, k),
            Action::AiConvert => {
                let cfg = shared::config();
                let (reading, left) = {
                    let st = me.st.borrow();
                    (st.composer.view(&cfg).reading, st.left.clone())
                };
                let (sys, user) = crate::ai::convert_prompt(&left, &reading);
                crate::maki::say("いい感じ変換：変換中…");
                crate::ai::ask(sys, user, |r| match r {
                    Ok(t) if !t.is_empty() => {
                        crate::service::commit_replacing(t.lines().next().unwrap_or(&t).trim());
                    }
                    Ok(_) => fail_box("変換結果が空でした"),
                    Err(e) => fail_box(&e),
                });
            }
            _ => {}
        }
        Ok(TRUE)
    }

    fn OnTestKeyUp(&self, _pic: Option<&ITfContext>, _wparam: WPARAM, _lparam: LPARAM) -> Result<BOOL> {
        Ok(FALSE)
    }

    fn OnKeyUp(&self, _pic: Option<&ITfContext>, _wparam: WPARAM, _lparam: LPARAM) -> Result<BOOL> {
        Ok(FALSE)
    }

    fn OnPreservedKey(&self, _pic: Option<&ITfContext>, rguid: *const GUID) -> Result<BOOL> {
        let g = unsafe { *rguid };
        if [PK_TOGGLE_ALT, PK_TOGGLE_KANJI, PK_TOGGLE_AUTO, PK_TOGGLE_ENLW, PK_TOGGLE_ALT_KANA, PK_TOGGLE_KANA, PK_TOGGLE_ALT_CHAR, PK_TOGGLE_ALT_KANJI].contains(&g) {
            let on = !self.is_open();
            log(&format!("preserved toggle {g:?} on={on}"));
            self.set_open(on);
            return Ok(TRUE);
        }
        Ok(FALSE)
    }
}

impl TextService {
    /// Ctrlだけを2回続けて押したら巻物を開く・閉じる。
    fn track_ctrl_once(&self, vk: u32, repeat: bool) {
        // OnTestKeyDown と OnKeyDown の両方に同じ押下が来るアプリがある。直後の重複は数えない。
        let fresh = CTRL_SEEN.with(|c| {
            let now = Instant::now();
            let dup = match *c.borrow() {
                Some((v, t)) => v == vk && now.duration_since(t).as_millis() < 50,
                None => false,
            };
            *c.borrow_mut() = Some((vk, now));
            !dup
        });
        if fresh {
            voice::seen(self, vk, repeat);
            self.track_ctrl(vk, true, repeat);
        }
    }

    fn track_ctrl(&self, vk: u32, pressed: bool, repeat: bool) {
        if !pressed {
            return;
        }
        let is_ctrl = matches!(VIRTUAL_KEY(vk as u16), VK_CONTROL | VK_LCONTROL | VK_RCONTROL);
        crate::diag(&format!("ctrl key vk={vk:#x} is_ctrl={is_ctrl} repeat={repeat}"));
        let mut st = self.st.borrow_mut();
        if !is_ctrl {
            // 他のキーを押したら、次の Ctrl は1回目から数え直す
            st.ctrl_tap = None;
            return;
        }
        // 押しっぱなしの繰り返しは数えない
        if repeat {
            return;
        }
        let now = Instant::now();
        if let Some(t) = st.ctrl_tap {
            if now.duration_since(t).as_millis() < 450 {
                st.ctrl_tap = None;
                drop(st);
                if crate::settings::bool_of("ctrl_double_maki", true) {
                    crate::maki::toggle();
                }
                return;
            }
        }
        st.ctrl_tap = Some(now);
    }

    /// 選んでいる文 (無ければ直前に確定した文) を変換し直す。
    fn reconvert(this: &ComObject<TextService>, ctx: &ITfContext) {
        refine::cancel();
        let tid = this.st.borrow().tid;
        // 選んでいなければ、直前に確定した語を対象にする (かなキー2回の再変換)
        let last_word = this.st.borrow().recent.last().map(|(s, _)| s.clone()).filter(|s| !s.is_empty());
        let got = std::rc::Rc::new(RefCell::new(String::new()));
        let g2 = got.clone();
        let c2 = ctx.clone();
        let lw = last_word.clone();
        let _ = edit(ctx, tid, false, move |ec| unsafe {
            if let Some(r) = selection(&c2, ec) {
                let mut t = range_text(ec, &r, 256);
                if t.is_empty() {
                    if let Some(w) = &lw {
                        if let Ok(a) = r.Clone() {
                            let _ = a.Collapse(ec, TF_ANCHOR_END);
                            let n = w.encode_utf16().count() as i32;
                            let mut moved = 0;
                            if a.ShiftStart(ec, -n, &mut moved, std::ptr::null()).is_ok() && moved != 0 {
                                let t2 = range_text(ec, &a, 256);
                                if &t2 == w {
                                    t = t2;
                                }
                            }
                        }
                    }
                }
                *g2.borrow_mut() = t;
            }
            Ok(())
        });
        let text = got.borrow().clone();
        if text.is_empty() {
            crate::maki::say("再変換：文を選んでから押してね");
            return;
        }
        // 読みを決める: かなならそのまま、最近確定した文ならその読み
        let reading = if text.chars().all(|c| tzk_core::text::is_kana(c) || c.is_ascii_alphanumeric()) {
            tzk_core::text::to_hiragana(&text)
        } else {
            let st = this.st.borrow();
            match st.recent.iter().rev().find(|(s, r)| s == &text && !r.is_empty()) {
                Some((_, r)) => r.clone(),
                None => {
                    drop(st);
                    // 読みが分からない文は、道具の一覧 (計算・英語など) を出す
                    Self::open_tools(this, ctx);
                    return;
                }
            }
        };
        // 選んだ文を消して、読みを打ったことにする
        // Esc で取り消した時に戻せるよう、消す前の文を控える
        this.st.borrow_mut().reconvert_backup = Some(text.clone());
        this.st.borrow_mut().reconvert_original = Some(text.clone());
        let c3 = ctx.clone();
        let t3 = text.clone();
        let did = std::rc::Rc::new(std::cell::Cell::new(false));
        let d2 = did.clone();
        let _ = edit(ctx, tid, true, move |ec| unsafe {
            if let Some(r) = selection(&c3, ec) {
                // 選んでいなければ、直前に確定した語の分だけ後ろへ広げる
                let mut target = r;
                let cur = range_text(ec, &target, 256);
                if cur != t3 {
                    if let Ok(mut b) = target.Clone() {
                        let _ = b.Collapse(ec, TF_ANCHOR_END);
                        let n = t3.encode_utf16().count() as i32;
                        let mut moved = 0;
                        if b.ShiftStart(ec, -n, &mut moved, std::ptr::null()).is_ok() && moved != 0 {
                            target = b;
                        }
                    }
                }
                // 消す前に、本当に対象の文かをもう一度見る (間の編集で別の所へ移っていると危ない)
                if range_text(ec, &target, 256) == t3 {
                    let _ = target.SetText(ec, 0, &[]);
                    // 選択の反転表示と表示属性を残さない (残すと、次に出る文が白く塗られる)
                    if let Ok(prop) = c3.GetProperty(&GUID_PROP_ATTRIBUTE) {
                        let _ = prop.Clear(ec, &target);
                    }
                    let _ = target.Collapse(ec, TF_ANCHOR_END);
                    set_caret(&c3, ec, &target);
                    d2.set(true);
                }
            }
            Ok(())
        });
        if !did.get() {
            this.st.borrow_mut().reconvert_backup = None;
            this.st.borrow_mut().reconvert_original = None;
            crate::maki::say("再変換：文が変わりました");
            return;
        }
        // 文脈を読み直してから変換する
        let me = this.clone();
        let c4 = ctx.clone();
        let _ = edit(ctx, tid, false, move |ec| {
            let (l, r, _) = unsafe { around(&c4, ec) };
            let mut st = me.st.borrow_mut();
            st.left = l;
            st.right = r;
            Ok(())
        });
        this.services_run(|c, l, r| c.reconvert(&reading, l, r));
        let _ = Self::flush(this, ctx);
    }

    /// 再変換した文を元に戻して選び、言い換え案のパネルを開く。案を決めると、選んでいる元の文が置き換わる。
    fn rewrite(this: &ComObject<TextService>, ctx: &ITfContext) {
        let text = {
            let mut st = this.st.borrow_mut();
            let Some(text) = st.reconvert_original.take() else { return };
            st.reconvert_backup = Some(text.clone());
            st.select_restored = true;
            st.composer.reset();
            text
        };
        if let Err(e) = Self::flush(this, ctx) {
            log(&format!("rewrite error {e:?}"));
        }
        crate::aipanel::open(crate::aipanel::Mode::Paraphrase, text.trim());
    }

    /// カーソルから行の終わり (forwardでなければ行の頭) までを切り取る。文を選んでいれば、その文だけを切り取る。
    /// 切り取った文はこのIMEの中に覚え、クリップボードは変えない。続けて押した分は1つにつなぐ。
    /// 文を読めない入力欄では何もせずfalse (キーはアプリに渡す)。
    fn kill(this: &ComObject<TextService>, ctx: &ITfContext, forward: bool) -> bool {
        const LINE_MAX: i32 = 4096;
        let tid = this.st.borrow().tid;
        let got = std::rc::Rc::new(RefCell::new(None::<String>));
        let g2 = got.clone();
        let c2 = ctx.clone();
        let _ = edit(ctx, tid, true, move |ec| unsafe {
            let Some(sel) = selection(&c2, ec) else { return Ok(()) };
            let chosen = range_text(ec, &sel, 65536);
            let r = sel.Clone()?;
            if !chosen.is_empty() {
                r.SetText(ec, 0, &[])?;
                *g2.borrow_mut() = Some(chosen);
                return Ok(());
            }
            let mut moved = 0;
            if forward {
                r.ShiftEnd(ec, LINE_MAX, &mut moved, std::ptr::null())?;
            } else {
                r.ShiftStart(ec, -LINE_MAX, &mut moved, std::ptr::null())?;
            }
            let text: Vec<u16> = wide(&range_text(ec, &r, LINE_MAX as usize + 8));
            let n = tzk_core::text::line_cut(&text, forward);
            if moved != 0 && text.is_empty() {
                return Ok(());
            }
            let cut = if forward { &text[..n] } else { &text[text.len() - n..] };
            if n > 0 {
                r.Collapse(ec, if forward { TF_ANCHOR_START } else { TF_ANCHOR_END })?;
                if forward {
                    r.ShiftEnd(ec, n as i32, &mut moved, std::ptr::null())?;
                } else {
                    r.ShiftStart(ec, -(n as i32), &mut moved, std::ptr::null())?;
                }
                // 数えた長さとずれる欄 (画像などが混ざった文) では消さない
                if range_text(ec, &r, n + 8) != String::from_utf16_lossy(cut) {
                    return Ok(());
                }
                r.SetText(ec, 0, &[])?;
                set_caret(&c2, ec, &r);
            }
            *g2.borrow_mut() = Some(String::from_utf16_lossy(cut));
            Ok(())
        });
        let Some(cut) = got.borrow_mut().take() else { return false };
        KILL.with(|k| k.borrow_mut().add(&cut, forward));
        true
    }

    fn open_tools(this: &ComObject<TextService>, ctx: &ITfContext) {
        let tid = this.st.borrow().tid;
        let got = std::rc::Rc::new(RefCell::new((String::new(), RECT::default())));
        let g2 = got.clone();
        let c2 = ctx.clone();
        let _ = edit(ctx, tid, false, move |ec| unsafe {
            if let Some(r) = selection(&c2, ec) {
                let text = range_text(ec, &r, 4096);
                let mut rect = RECT::default();
                if let Ok(v) = c2.GetActiveView() {
                    let mut clipped = BOOL(0);
                    let _ = v.GetTextExt(ec, &r, &mut rect, &mut clipped);
                }
                *g2.borrow_mut() = (text, rect);
            }
            Ok(())
        });
        let (text, rect) = got.borrow().clone();
        let mut list = crate::tools::ToolList::for_text(&text);
        if list.items.is_empty() {
            // 文を選んでいなければ、道具のウィンドウの一覧
            list = crate::tools::ToolList::launcher();
        }
        this.st.borrow_mut().tools = Some(list);
        Self::show_tools(this, ctx, rect);
    }

    fn show_tools(this: &ComObject<TextService>, ctx: &ITfContext, rect: RECT) {
        let view = this.st.borrow().tools.as_ref().map(|t| t.view());
        if let Some(v) = view {
            let me = this.clone();
            let c2 = ctx.clone();
            candwin::show(&v, rect, Box::new(move |i| {
                if let Some(t) = me.st.borrow_mut().tools.as_mut() {
                    t.sel = i;
                }
                Self::tool_key(&me, &c2, Key::Enter);
            }));
        }
    }

    fn tool_key(this: &ComObject<TextService>, ctx: &ITfContext, k: Key) {
        let (done, pick, launcher) = {
            let mut st = this.st.borrow_mut();
            let Some(t) = st.tools.as_mut() else { return };
            let launcher = t.launcher;
            match t.key(k) {
                crate::tools::Step::Stay => (false, None, launcher),
                crate::tools::Step::Close => (true, None, launcher),
                crate::tools::Step::Pick(s) => (true, Some(s), launcher),
            }
        };
        if done {
            this.st.borrow_mut().tools = None;
            candwin::hide();
            if launcher {
                if let Some(name) = pick {
                    this.launch(&name);
                }
                return;
            }
            if let Some(out) = pick {
                let tid = this.st.borrow().tid;
                let c2 = ctx.clone();
                let _ = edit(ctx, tid, true, move |ec| unsafe {
                    if let Some(r) = selection(&c2, ec) {
                        let _ = r.SetText(ec, 0, &wide(&out));
                        let _ = r.Collapse(ec, TF_ANCHOR_END);
                        set_caret(&c2, ec, &r);
                    }
                    Ok(())
                });
            }
        } else {
            Self::show_tools(this, ctx, RECT::default());
        }
    }

    // ---- 言語バーから呼ぶ

    /// 道具のウィンドウを開く (tools::LAUNCHの名前)。
    pub fn launch(&self, name: &str) {
        match name {
            "絵文字・顔文字" => crate::emojipick::toggle(self.caret_rect()),
            "巻物" => crate::maki::toggle(),
            "ポモドーロ" => crate::pomodoro::toggle(),
            "付箋" => crate::notes::toggle(),
            "手書きで探す" => crate::canvas::toggle(),
            "とらのまき" => crate::toranomaki::toggle(),
            "単語の登録" => crate::dictui::toggle(),
            "設定" => crate::settings::toggle(),
            crate::clipwin::NAME => crate::clipwin::toggle(),
            _ => {}
        }
    }

    /// 最後に分かった文字の位置 (画面の座標)。
    pub fn caret_rect(&self) -> Option<RECT> {
        self.st.borrow().last_anchor
    }

    pub fn open_state(&self) -> bool {
        self.is_open()
    }

    pub fn toggle_open(&self) {
        let on = !self.is_open();
        self.set_open(on);
    }

    pub fn icon(&self) -> HICON {
        crate::langbar::icon(self.is_open())
    }
}

#[allow(dead_code)]
fn _point() -> POINT {
    POINT::default()
}

#[allow(dead_code)]
fn _bstr() -> BSTR {
    BSTR::new()
}

#[allow(dead_code)]
fn _fail() -> windows::core::Error {
    E_FAIL.into()
}

thread_local! {
    static CURRENT: RefCell<Option<ComObject<TextService>>> = const { RefCell::new(None) };
}

/// 試験用: このスレッドのTuinazookeyに、フォーカスのある文書へのキーとして渡す。返り値: 1 = 使った、0 = 使わない、-1 = 無効。
pub fn test_key(vk: u32, lparam: isize) -> i32 {
    let Some(me) = CURRENT.with(|c| c.borrow().clone()) else {
        crate::diag("test_key: no current");
        return -1;
    };
    let Some(tm) = me.st.borrow().tm.clone() else {
        crate::diag("test_key: no thread manager");
        return -1;
    };
    let ctx = unsafe { tm.GetFocus().ok().and_then(|d| d.GetTop().ok()) };
    let Some(ctx) = ctx else {
        crate::diag("test_key: no focused context");
        return -1;
    };
    let sink: ITfKeyEventSink = me.to_interface();
    unsafe {
        let lp = LPARAM(lparam);
        let wp = WPARAM(vk as usize);
        if !sink.OnTestKeyDown(&ctx, wp, lp).map(|b| b.as_bool()).unwrap_or(false) {
            return 0;
        }
        sink.OnKeyDown(&ctx, wp, lp).map(|b| b.as_bool() as i32).unwrap_or(-1)
    }
}

/// 試験用: OnTestKeyDown を通さず OnKeyDown だけを渡す (アプリが Test を呼ばないキーの再現)。
pub fn test_key_down_only(vk: u32, lparam: isize) -> i32 {
    let Some(me) = CURRENT.with(|c| c.borrow().clone()) else { return -1 };
    let Some(tm) = me.st.borrow().tm.clone() else { return -1 };
    let ctx = unsafe { tm.GetFocus().ok().and_then(|d| d.GetTop().ok()) };
    let Some(ctx) = ctx else { return -1 };
    let sink: ITfKeyEventSink = me.to_interface();
    unsafe {
        sink.OnKeyDown(&ctx, WPARAM(vk as usize), LPARAM(lparam)).map(|b| b.as_bool() as i32).unwrap_or(-1)
    }
}

/// 道具のウィンドウ (絵文字ピッカー・手書き) から、いまフォーカスのある文書のカーソルの所に字を入れる。
/// キー入力を送らずにTSFの編集で入れるので、このIMEが字を入力として拾い直すことがない。入れられなければfalse。
pub fn insert_at_selection(text: &str) -> bool {
    refine::cancel();
    let Some(me) = CURRENT.with(|c| c.borrow().clone()) else { return false };
    let (tm, tid) = {
        let st = me.st.borrow();
        (st.tm.clone(), st.tid)
    };
    let Some(tm) = tm else { return false };
    let ctx = unsafe { tm.GetFocus().ok().and_then(|d| d.GetTop().ok()) };
    let Some(ctx) = ctx else { return false };
    let t = wide(text);
    let c2 = ctx.clone();
    let s: ITfEditSession = Edit {
        f: RefCell::new(Some(Box::new(move |ec: u32| unsafe {
            let ins: ITfInsertAtSelection = c2.cast()?;
            let r = ins.InsertTextAtSelection(ec, INSERT_TEXT_AT_SELECTION_FLAGS(0), &t)?;
            r.Collapse(ec, TF_ANCHOR_END)?;
            set_caret(&c2, ec, &r);
            Ok(())
        }))),
    }
    .into();
    // ウィンドウのメッセージから呼ぶので、同期の編集は許されない。非同期で頼む
    unsafe { ctx.RequestEditSession(tid, &s, TF_ES_ASYNCDONTCARE | TF_ES_READWRITE).map(|hr| hr.is_ok()).unwrap_or(false) }
}

/// 絵文字のウィンドウから: 打ちかけがあれば、それを捨てて字を確定する (読みで探した絵文字に置き換える)。打ちかけが無ければinsert_at_selectionと同じ。
pub fn commit_replacing(text: &str) -> bool {
    refine::cancel();
    let Some(me) = CURRENT.with(|c| c.borrow().clone()) else { return false };
    if me.st.borrow().composer.is_empty() {
        return insert_at_selection(text);
    }
    let (tm, tid) = {
        let st = me.st.borrow();
        (st.tm.clone(), st.tid)
    };
    let ctx = tm.and_then(|tm| unsafe { tm.GetFocus().ok().and_then(|d| d.GetTop().ok()) });
    let Some(ctx) = ctx else { return false };
    let t = text.to_string();
    let me2 = me.clone();
    let c2 = ctx.clone();
    let s: ITfEditSession = Edit {
        f: RefCell::new(Some(Box::new(move |ec: u32| unsafe {
            let view = {
                let mut st = me2.st.borrow_mut();
                st.composer.reset();
                st.composer.view(&shared::config())
            };
            let sink: ITfCompositionSink = me2.to_interface();
            me2.write(ec, &c2, &sink, Some(&t), &view)?;
            {
                let mut st = me2.st.borrow_mut();
                st.left.push_str(&t);
                push_history(&mut st.history, &t);
            }
            crate::candwin::hide();
            crate::maki::monitor(&view);
            crate::emojipick::query("");
            Ok(())
        }))),
    }
    .into();
    unsafe { ctx.RequestEditSession(tid, &s, TF_ES_ASYNCDONTCARE | TF_ES_READWRITE).map(|hr| hr.is_ok()).unwrap_or(false) }
}

/// ショートカットや入力メニューから「道具の一覧」を開く。入力先が無ければ知らせる。
pub fn open_tools_now() -> bool {
    let Some(me) = CURRENT.with(|c| c.borrow().clone()) else {
        crate::maki::notify("入力先の欄が見つかりません。文書の欄をクリックしてから押してください");
        return false;
    };
    let Some(tm) = me.st.borrow().tm.clone() else { return false };
    let Some(ctx) = (unsafe { tm.GetFocus().ok().and_then(|d| d.GetTop().ok()) }) else {
        crate::maki::notify("入力先の欄が見つかりません。文書の欄をクリックしてから押してください");
        return false;
    };
    TextService::open_tools(&me, &ctx);
    true
}

/// いま入力している所の矩形 (巻物を文字の下に出すため)。
pub fn caret_anchor() -> Option<RECT> {
    CURRENT.with(|c| c.borrow().as_ref().and_then(|me| me.st.borrow().last_anchor))
}

/// 変換中か (更新のダイアログを出す前に見る)。
pub fn is_composing_now() -> bool {
    CURRENT.with(|c| {
        let Some(me) = c.borrow().clone() else { return false };
        let st = me.st.borrow();
        !st.composer.is_empty() || st.composer.is_converting()
    })
}

/// 巻物のボタンから、選んでいる文に道具を使う (再変換・文字数・英語変換・シソーラス・意味・TEXT加工・付箋)。
/// ウィンドウのクリックから呼ぶので、非同期の編集を頼み、その中で選んでいる文を読む。
pub fn maki_action(name: &'static str) {
    let Some(me) = CURRENT.with(|c| c.borrow().clone()) else {
        crate::maki::notify("入力先の欄が見つかりません。文書の欄をクリックしてから押してください");
        return;
    };
    if !me.st.borrow().composer.is_empty() {
        // 打っている途中でも、打っている文にそのまま使える物は使う
        if composing_action(&me, name) {
            return;
        }
        crate::maki::say("確定してから押してね");
        return;
    }
    let (tm, tid) = {
        let st = me.st.borrow();
        (st.tm.clone(), st.tid)
    };
    let focus = tm.as_ref().and_then(|tm| unsafe { tm.GetFocus().ok().and_then(|d| d.GetTop().ok()) });
    let Some(ctx) = focus else {
        let got = tm.as_ref().map(|t| unsafe { t.GetFocus().is_ok() }).unwrap_or(false);
        crate::diag(&format!("maki_action {name}: no context tm={} focus={got} tid={tid}", tm.is_some()));
        crate::maki::notify("入力先の欄が見つかりません。文書の欄をクリックしてから押してください");
        return;
    };
    // 再変換は、この中で自分の編集セッションを要求する。ここでさらに編集セッションを
    // 開くと入れ子になって失敗するので、直接呼ぶ (RequestEditSession はどのスレッドからでもよい)。
    if name == "再変換" {
        TextService::reconvert(&me, &ctx);
        return;
    }
    let me2 = me.clone();
    let c2 = ctx.clone();
    let s: ITfEditSession = Edit {
        f: RefCell::new(Some(Box::new(move |ec: u32| {
            TextService::maki_run(&me2, &c2, ec, name);
            Ok(())
        }))),
    }
    .into();
    unsafe {
        let _ = ctx.RequestEditSession(tid, &s, TF_ES_ASYNCDONTCARE | TF_ES_READWRITE);
    }
}

/// 書き初めを開く。打っている途中の文か、選んでいる文を言葉に入れる。入力先が無くても、空で開ける。
pub fn open_kakizome() {
    let Some(me) = CURRENT.with(|c| c.borrow().clone()) else {
        crate::kakizome::open("", false);
        return;
    };
    if !me.st.borrow().composer.is_empty() {
        let view = me.st.borrow().composer.view(&shared::config());
        crate::kakizome::open(if view.text.is_empty() { &view.reading } else { &view.text }, true);
        return;
    }
    let (tm, tid) = {
        let st = me.st.borrow();
        (st.tm.clone(), st.tid)
    };
    let ctx = tm.as_ref().and_then(|tm| unsafe { tm.GetFocus().ok().and_then(|d| d.GetTop().ok()) });
    let asked = ctx.is_some_and(|ctx| {
        let c2 = ctx.clone();
        let s: ITfEditSession = Edit {
            f: RefCell::new(Some(Box::new(move |ec: u32| {
                crate::kakizome::open_later(unsafe { TextService::selected(&c2, ec) }.0);
                Ok(())
            }))),
        }
        .into();
        unsafe { ctx.RequestEditSession(tid, &s, TF_ES_ASYNCDONTCARE | TF_ES_READ).is_ok_and(|r| r.is_ok()) }
    });
    if !asked {
        crate::kakizome::open("", false);
    }
}

/// 打っている途中の巻物のボタン。打っている文にそのまま使えたらtrue。
fn composing_action(me: &ComObject<TextService>, name: &'static str) -> bool {
    let cfg = shared::config();
    let view = {
        let st = me.st.borrow();
        st.composer.view(&cfg)
    };
    let text = if view.text.is_empty() { view.reading.clone() } else { view.text.clone() };
    let n = text.chars().filter(|c| !c.is_whitespace()).count();
    let focused = |me: &ComObject<TextService>| {
        let tm = me.st.borrow().tm.clone();
        tm.and_then(|tm| unsafe { tm.GetFocus().ok().and_then(|d| d.GetTop().ok()) })
    };
    match name {
        "文字数" => {
            crate::diag(&format!("CHARCOUNT count={n}"));
            crate::maki::say(&format!("文字数：{n}字（原稿用紙 約{:.1}枚／400字詰め）", n as f32 / 400.0));
            true
        }
        "付箋" | "付箋へ移動" => {
            if text.trim().is_empty() {
                return false;
            }
            crate::notes::append(&text);
            crate::maki::say("付箋に送りました");
            true
        }
        "英語変換" | "シソーラス" => {
            let english = name == "英語変換";
            let found = me.services_run(|c, l, r| c.extra(english, l, r));
            if let Some(ctx) = focused(me) {
                let _ = TextService::flush(me, &ctx);
            }
            if !found {
                crate::maki::say(if english { "英語に変換できる語がありません" } else { "シソーラスに登録がありません" });
            }
            true
        }
        "再変換" => {
            if text.trim().is_empty() {
                return false;
            }
            let reading = view.reading.clone();
            let found = me.services_run(|c, l, r| {
                c.reconvert(&reading, l, r);
                true
            });
            if let Some(ctx) = focused(me) {
                let _ = TextService::flush(me, &ctx);
            }
            found
        }
        "続きを書く" => {
            let before = {
                let st = me.st.borrow();
                st.left.clone()
            };
            if before.trim().is_empty() {
                crate::maki::say("前に文章があるところで押してね");
                return true;
            }
            let tail: String = {
                let n = before.chars().count();
                if n > 400 { before.chars().skip(n - 400).collect() } else { before }
            };
            crate::aipanel::open(crate::aipanel::Mode::Continue, &tail);
            true
        }
        "意味" => {
            let word = view.cands.as_ref().and_then(|c| c.items.get(c.sel)).map(|c| c.text.clone()).unwrap_or_else(|| text.clone());
            let word = word.trim().to_string();
            if word.is_empty() {
                return false;
            }
            if !crate::settings::bool_of("show_meaning", true) {
                crate::maki::say("辞書の意味表示がオフになっています");
                return true;
            }
            let m = tzk_core::meaning::lookup(shared::data(), &word, "", "", &crate::recognize::stroke_count);
            if m.sections.is_empty() {
                crate::maki::say("辞書に見つかりませんでした");
                return true;
            }
            let card = crate::panel::Card { title: m.word.clone(), sub: m.reading.clone(), rows: m.sections };
            crate::panel::show_meaning(&card, caret_anchor().unwrap_or_default());
            true
        }
        _ => false,
    }
}

impl TextService {
    /// 選んでいる文と、その矩形。
    unsafe fn selected(ctx: &ITfContext, ec: u32) -> (String, RECT) {
        let mut rect = RECT::default();
        let Some(r) = selection(ctx, ec) else { return (String::new(), rect) };
        let text = range_text(ec, &r, 4096);
        if let Ok(v) = ctx.GetActiveView() {
            let mut clipped = BOOL(0);
            let _ = v.GetTextExt(ec, &r, &mut rect, &mut clipped);
        }
        (text, rect)
    }

    fn maki_run(this: &ComObject<TextService>, ctx: &ITfContext, ec: u32, name: &str) {
        let (text, rect) = unsafe { Self::selected(ctx, ec) };
        let has = !text.trim().is_empty();
        match name {
            "再変換" => Self::reconvert(this, ctx),
            "言い換え" => {
                if !has {
                    crate::maki::say("文の上にキャレットを置くか、テキストを選んでね");
                    return;
                }
                crate::aipanel::open(crate::aipanel::Mode::Paraphrase, text.trim());
            }
            "続きを書く" => {
                let before = unsafe { before_caret(ctx, ec, 400) };
                if before.trim().is_empty() {
                    crate::maki::say("前に文章があるところで押してね");
                    return;
                }
                crate::aipanel::open(crate::aipanel::Mode::Continue, &before);
            }
            "文字数" => {
                if !has {
                    crate::maki::say("文字数：テキストを選択してから数えてください");
                    return;
                }
                let n = text.chars().filter(|c| *c != '\r' && *c != '\n').count();
                crate::diag(&format!("CHARCOUNT count={n}"));
                crate::maki::say(&format!("文字数：{n}字（原稿用紙 約{:.1}枚／400字詰め）", n as f32 / 400.0));
            }
            // 選んだ文の字の符号位置・符号化・表示できるフォントを出す (Mac版2.797と同じ)
            "文字コード" => {
                if tzk_core::charcode::selected_chars(&text).is_empty() {
                    crate::maki::say(tzk_core::charcode::NO_SELECTION);
                    return;
                }
                crate::charinfo::show(&text, rect);
            }
            // 打っていない時は、選んだ文から英語・類語を引く (道具の一覧と同じ並び)
            "英語変換" | "シソーラス" => {
                let english = name == "英語変換";
                let note = if english { "英語" } else { "シソーラス" };
                let mut list = crate::tools::ToolList::for_text(&text);
                list.items.retain(|c| c.note == note);
                if list.items.is_empty() {
                    crate::maki::say(if !has {
                        "テキストを選んでから押してね"
                    } else if english {
                        "英語変換：この語の英語がありません"
                    } else {
                        "シソーラス：この語の類語がありません"
                    });
                    return;
                }
                this.st.borrow_mut().tools = Some(list);
                Self::show_tools(this, ctx, rect);
            }
            "TEXT加工" => crate::textproc::toggle(),
            "加工を戻す" => {
                let Some((before, after)) = LAST_TRANSFORM.with(|l| l.borrow().clone()) else {
                    crate::maki::say("元に戻す加工がありません");
                    return;
                };
                let Some(r) = (unsafe { selection(ctx, ec) }) else { return };
                if text.replace("\r\n", "\n").replace('\r', "\n") != after {
                    crate::maki::say("元に戻せませんでした（文章が変わっています）");
                    return;
                }
                let w: Vec<u16> = before.encode_utf16().collect();
                if unsafe { r.SetText(ec, 0, &w) }.is_ok() {
                    LAST_TRANSFORM.with(|l| *l.borrow_mut() = None);
                    crate::maki::say("テキスト加工を元に戻しました");
                } else {
                    crate::maki::say("元に戻せませんでした（アプリが受け付けませんでした）");
                }
            }
            "意味" => {
                if !has {
                    crate::maki::say("意味：テキストを選択してから押してね");
                    return;
                }
                if !crate::settings::bool_of("show_meaning", true) {
                    crate::maki::say("辞書の意味表示がオフになっています");
                    return;
                }
                let word = text.trim().to_string();
                let m = tzk_core::meaning::lookup(shared::data(), &word, "", "", &crate::recognize::stroke_count);
                if m.sections.is_empty() {
                    crate::maki::say("辞書に見つかりませんでした");
                    return;
                }
                let card = crate::panel::Card { title: m.word.clone(), sub: m.reading.clone(), rows: m.sections };
                crate::panel::show_meaning(&card, rect);
            }
            "付箋" | "付箋へ移動" => {
                if !has {
                    crate::maki::say("付箋：テキストを選択してから送ってください");
                    return;
                }
                crate::notes::append(&text);
                if name == "付箋" {
                    crate::maki::say("付箋に送りました");
                    return;
                }
                // 移動: 文書から選んだ文を消す
                let cut = unsafe { selection(ctx, ec).map(|r| r.SetText(ec, 0, &[]).is_ok()).unwrap_or(false) };
                crate::maki::say(if cut { "付箋へ移動しました" } else { "付箋に送りました（移動はできませんでした）" });
            }
            _ => {}
        }
    }
}

thread_local! {
    /// 直前のテキスト加工 (加工前, 加工後)。Ctrl+Shift+Uで戻す
    static LAST_TRANSFORM: RefCell<Option<(String, String)>> = const { RefCell::new(None) };
}

/// テキスト加工のパネルから: 選んでいる文をfで書き換え、書き換えた文を選んだままにする。
pub fn transform_selection(f: Box<dyn Fn(&str) -> String>) {
    let Some(me) = CURRENT.with(|c| c.borrow().clone()) else { return };
    if !me.st.borrow().composer.is_empty() {
        crate::maki::say("確定してから押してね");
        return;
    }
    let (tm, tid) = {
        let st = me.st.borrow();
        (st.tm.clone(), st.tid)
    };
    let Some(ctx) = tm.and_then(|tm| unsafe { tm.GetFocus().ok().and_then(|d| d.GetTop().ok()) }) else { return };
    let c2 = ctx.clone();
    let s: ITfEditSession = Edit {
        f: RefCell::new(Some(Box::new(move |ec: u32| unsafe {
            let Some(r) = selection(&c2, ec) else { return Ok(()) };
            let text = range_text(ec, &r, 65536);
            if text.is_empty() {
                crate::maki::say("テキストを選んでから加工してね");
                return Ok(());
            }
            let out = f(&text.replace("\r\n", "\n").replace('\r', "\n"));
            let w: Vec<u16> = out.encode_utf16().collect();
            r.SetText(ec, 0, &w)?;
            let sel = TF_SELECTION { range: std::mem::ManuallyDrop::new(Some(r.clone())), style: TF_SELECTIONSTYLE { ase: TF_AE_END, fInterimChar: FALSE } };
            let _ = c2.SetSelection(ec, &[sel]);
            crate::diag(&format!("TEXTPROC applied in={} out={}", text.chars().count(), out.chars().count()));
            LAST_TRANSFORM.with(|l| *l.borrow_mut() = Some((text, out)));
            Ok(())
        }))),
    }
    .into();
    unsafe {
        let _ = ctx.RequestEditSession(tid, &s, TF_ES_ASYNCDONTCARE | TF_ES_READWRITE);
    }
}

/// Ctrl+Kで切り取った文。
#[derive(Default)]
struct Killed {
    text: String,
    /// 続けて押している間か
    chain: bool,
}

impl Killed {
    fn add(&mut self, cut: &str, forward: bool) {
        if cut.is_empty() {
            return;
        }
        if !self.chain {
            self.text.clear();
        }
        if forward {
            self.text.push_str(cut);
        } else {
            self.text.insert_str(0, cut);
        }
        self.chain = true;
    }
}

thread_local! {
    static KILL: RefCell<Killed> = RefCell::new(Killed::default());
    /// かなキーを最後に押した時刻 (2回押しの判定)
    static KANA_AT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// OnTestKeyDown で決めた動作。OnKeyDown で同じキーならこれを使う (decide を2回走らせない)
    static PENDING_KEY: std::cell::RefCell<Option<(u32, Action)>> = const { std::cell::RefCell::new(None) };
    /// 直前に Ctrl 判定へ渡したキー (Test と Down の二重を防ぐ)
    static CTRL_SEEN: std::cell::RefCell<Option<(u32, Instant)>> = const { std::cell::RefCell::new(None) };
}

/// キャレット (選んでいる所の始め) より前の文。n字まで。
unsafe fn before_caret(ctx: &ITfContext, ec: u32, n: i32) -> String {
    let Some(r) = selection(ctx, ec) else { return String::new() };
    let Ok(a) = r.Clone() else { return String::new() };
    let _ = a.Collapse(ec, TF_ANCHOR_START);
    let mut moved = 0;
    if a.ShiftStart(ec, -n, &mut moved, std::ptr::null()).is_ok() && moved != 0 {
        return range_text(ec, &a, n as usize + 8).replace("\r\n", "\n").replace('\r', "\n");
    }
    String::new()
}

/// いい感じ変換に失敗した時の警告 (Mac版と同じく「変換に失敗しました」のウィンドウ)。
fn fail_box(msg: &str) {
    crate::diag(&format!("AI convert failed: {msg}"));
    if crate::ui::test_mode() {
        return;
    }
    let text = windows::core::HSTRING::from(msg);
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::MessageBoxW(None, &text, windows::core::w!("変換に失敗しました"), windows::Win32::UI::WindowsAndMessaging::MB_OK | windows::Win32::UI::WindowsAndMessaging::MB_ICONWARNING | windows::Win32::UI::WindowsAndMessaging::MB_TOPMOST);
    }
}

/// 試験用: いまつないでいる本体だけを落とす (インストールした版の本体には触らない)。
pub fn test_kill_host() {
    CURRENT.with(|c| {
        if let Some(me) = c.borrow().clone() {
            me.st.borrow().composer.kill_host_for_test();
        }
    });
}

/// 試験用: このプロセスでエンジンを開いているか。
pub fn test_local_engine() -> bool {
    crate::shared::engine_loaded()
}


/// 本家2.797の「次／前の単語・文節へ移動」「…まで選択」(Mac版はOption+F/B)。キーはWindowsの決まりどおりCtrl+→／←
/// (Shiftで選択) のままアプリに任せ、入力メニューから選んだ時は、そのキーをアプリへ送る (本家がOption+→／←を送るのと同じ)。
pub fn word_move(next: bool, select: bool) {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    log(&format!("word_move next={next} select={select}"));
    // 試験の時はキーを送らない (試験はフォーカスを取らずに流す)
    if std::env::var_os("TZK_SNAP_DIR").is_some() {
        return;
    }
    let key = |vk: VIRTUAL_KEY, up: bool, ext: bool| {
        let mut flags = KEYBD_EVENT_FLAGS(0);
        if up {
            flags |= KEYEVENTF_KEYUP;
        }
        if ext {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 } } }
    };
    let arrow = if next { VK_RIGHT } else { VK_LEFT };
    let mut seq = vec![key(VK_CONTROL, false, false)];
    if select {
        seq.push(key(VK_SHIFT, false, false));
    }
    seq.push(key(arrow, false, true));
    seq.push(key(arrow, true, true));
    if select {
        seq.push(key(VK_SHIFT, true, false));
    }
    seq.push(key(VK_CONTROL, true, false));
    unsafe {
        SendInput(&seq, std::mem::size_of::<INPUT>() as i32);
    }
}

#[cfg(test)]
mod unsent_tests {
    use super::Unsent;

    /// 待たされた古い頼みは書かず、確定した文は最新の頼みがまとめて1度だけ書く
    #[test]
    fn only_the_latest_request_writes() {
        let mut u = Unsent::default();
        let a = u.push(None);
        let b = u.push(Some("今日は"));
        let c = u.push(Some("晴れ"));
        let d = u.push(None);
        assert!(u.waiting);
        assert_eq!(u.take(a), None);
        assert_eq!(u.take(d), Some(Some("今日は晴れ".into())));
        assert!(!u.waiting);
        assert_eq!(u.take(b), None);
        assert_eq!(u.take(c), None);
        let e = u.push(None);
        assert_eq!(u.take(e), Some(None));
    }
}
