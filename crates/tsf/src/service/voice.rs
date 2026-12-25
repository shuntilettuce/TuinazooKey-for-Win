//! 音声入力のキーと表示 (本家2.873「声をちょい足し」と同じ動き)。
//!
//! Ctrlを押している間だけ聞き取り、離すと未確定の文にする。Ctrl+Shift+8・Caps Lockの二度押し・入力メニューでは、
//! もう一度するまで聞き取る。聞き取るのは常駐の本体が起こすプログラムで、ここはキーと表示だけを受け持つ。

use super::*;
use std::cell::Cell;
use std::time::Duration;
use tzk_core::wire::voice::{note, op, phase};
use tzk_core::Span;
use windows::Win32::Foundation::{HWND, LRESULT};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Ctrlをこれだけ押し続けたら始める
const HOLD: Duration = Duration::from_millis(350);
/// 続けて切り替えない間
const TOGGLE_GAP: Duration = Duration::from_millis(350);
/// Caps Lockの二度押しとみなす間
const TWICE: Duration = Duration::from_millis(500);
/// 始まり・仕上げがこれより長く続いていたら、切り替えの操作で終わらせる
const STUCK: Duration = Duration::from_secs(3);
const TICK_MS: u32 = 30;
/// 聞き取った文が入力欄に届いていない時の知らせ
pub const LOST: &str = "音声入力：文が入力欄に届いていません。入力欄を選び直し、入力メニューの「音声入力の履歴（直前）を未確定文へ戻す」で戻せます";

#[derive(Default)]
struct Voice {
    phase: u8,
    /// いまの段階に入った時
    since: Option<Instant>,
    /// Ctrlを離したら終える
    ptt: bool,
    /// Ctrlを押してから、始めるのを待っている
    hold: Option<Instant>,
    toggled: Option<Instant>,
    caps: Option<Instant>,
    /// 聞き取っている文
    text: String,
    ctx: Option<ITfContext>,
    /// 初めて使う時の用意を知らせた
    told: bool,
    hook: HHOOK,
}

thread_local! {
    static V: RefCell<Voice> = RefCell::default();
    static TIMER: Cell<usize> = const { Cell::new(0) };
    /// 聞き取った文を未確定の文にした時
    static PUT_AT: Cell<Option<Instant>> = const { Cell::new(None) };
    /// Ctrlを押している間に、マウスのボタンかホイールを使った
    static MOUSE: Cell<bool> = const { Cell::new(false) };
}

fn with<R>(f: impl FnOnce(&mut Voice) -> R) -> R {
    V.with(|v| f(&mut v.borrow_mut()))
}

/// 聞き取っているか (始まりと仕上げの間も)。
pub fn on() -> bool {
    with(|v| v.phase != phase::IDLE)
}

/// 文書に印を出すか。Ctrlの長押しでは、聞き取った文が出るまで文書に触らない
/// (WindowsではCtrlを押したままマウスで選ぶ操作が多く、Excelのセルなどが編集に入ってしまうため)。
fn inline(me: &ComObject<TextService>) -> bool {
    let quiet = with(|v| v.ptt && v.text.is_empty());
    !quiet || !me.st.borrow().composer.is_empty()
}

/// 聞き取った文を未確定の文にしたばかりか。
pub fn just_put() -> bool {
    PUT_AT.get().is_some_and(|t| t.elapsed() < Duration::from_secs(3))
}

fn mark() -> &'static str {
    with(|v| match v.phase {
        phase::LISTENING => "🎤",
        phase::FINISHING => "⏳",
        _ => "",
    })
}

/// 未確定の文のカーソルの所に、聞き取っている文を印つきで入れて見せる。
pub fn overlay(view: &mut View) {
    if !on() {
        return;
    }
    if let Some(me) = current() {
        if inline(&me) {
            let text = with(|v| v.text.clone());
            insert(view, &format!("{}{text}", mark()));
        }
    }
}

fn insert(view: &mut View, text: &str) {
    if text.is_empty() {
        return;
    }
    let text = text.replace('\n', tzk_core::compose::NEW_LINE);
    let mut u: Vec<u16> = view.text.encode_utf16().collect();
    let new: Vec<u16> = text.encode_utf16().collect();
    let (at, n) = (view.caret.min(u.len()), new.len());
    u.splice(at..at, new);
    view.text = String::from_utf16_lossy(&u);
    let mut spans = Vec::new();
    for s in &view.spans {
        let end = s.start + s.len;
        let head = at.clamp(s.start, end) - s.start;
        if head > 0 {
            spans.push(Span { start: s.start, len: head, kind: s.kind });
        }
        if s.len > head {
            spans.push(Span { start: s.start + head + n, len: s.len - head, kind: s.kind });
        }
    }
    spans.push(Span { start: at, len: n, kind: SpanKind::Input });
    spans.sort_by_key(|s| s.start);
    view.spans = spans;
    view.caret = at + n;
    view.cands = None;
    view.pred.clear();
}

fn current() -> Option<ComObject<TextService>> {
    CURRENT.with(|c| c.borrow().clone())
}

fn focused(me: &ComObject<TextService>) -> Option<ITfContext> {
    let tm = me.st.borrow().tm.clone()?;
    unsafe { tm.GetFocus().ok().and_then(|d| d.GetTop().ok()) }
}

/// パスワードを打つ欄か。
fn secret(ctx: &ITfContext, tid: u32) -> bool {
    if crate::ui::focus_is_password() {
        return true;
    }
    let got = std::rc::Rc::new(Cell::new(false));
    let (g, c) = (got.clone(), ctx.clone());
    let _ = edit(ctx, tid, false, move |ec| {
        g.set(unsafe { scope_is_password(&c, ec) }.unwrap_or(false));
        Ok(())
    });
    got.get()
}

unsafe fn scope_is_password(ctx: &ITfContext, ec: u32) -> Option<bool> {
    let v = ctx.GetAppProperty(&GUID_PROP_INPUTSCOPE).ok()?.GetValue(ec, &selection(ctx, ec)?).ok()?;
    let scope: ITfInputScope = windows::core::IUnknown::try_from(&v).ok()?.cast().ok()?;
    let (mut p, mut n) = (std::ptr::null_mut(), 0);
    scope.GetInputScopes(&mut p, &mut n).ok()?;
    if p.is_null() {
        return None;
    }
    let hit = std::slice::from_raw_parts(p, n as usize).iter().any(|s| matches!(*s, IS_PASSWORD | IS_NUMERIC_PASSWORD | IS_NUMERIC_PIN | IS_ALPHANUMERIC_PIN));
    windows::Win32::System::Com::CoTaskMemFree(Some(p as *const _));
    Some(hit)
}

/// カーソルの前後の文を読む。文を選んでいればtrue。
fn read_around(me: &ComObject<TextService>, ctx: &ITfContext) -> bool {
    let picked = std::rc::Rc::new(Cell::new(false));
    let (p, me2, c, tid) = (picked.clone(), me.clone(), ctx.clone(), me.st.borrow().tid);
    let _ = edit(ctx, tid, false, move |ec| {
        let (l, r, readable) = unsafe { around(&c, ec) };
        p.set(unsafe { selection(&c, ec).and_then(|r| r.IsEmpty(ec).ok()) }.is_some_and(|e| !e.as_bool()));
        let mut st = me2.st.borrow_mut();
        st.left = if !readable && l.is_empty() { st.history.clone() } else { l };
        st.right = r;
        Ok(())
    });
    picked.get()
}

fn ask(me: &ComObject<TextService>, what: u8) {
    let got = me.services_run(|c, l, r| c.voice(what, l, r));
    let (ph, nt, text) = got.unwrap_or((phase::IDLE, note::NO_ENGINE, String::new()));
    let was_inline = on() && inline(me);
    let (before, changed) = with(|v| {
        let before = v.phase;
        let changed = v.phase != ph || v.text != text;
        if v.phase != ph {
            v.phase = ph;
            v.since = Some(Instant::now());
        }
        v.text = text;
        (before, changed)
    });
    let shown = !(changed || nt == note::PUT) || show(me, was_inline || nt == note::PUT);
    if ph == phase::IDLE {
        with(|v| v.ptt = false);
    }
    if nt == note::PUT {
        PUT_AT.set(Some(Instant::now()));
    }
    let say = crate::maki::say;
    match nt {
        note::PUT if !shown || stuck::told() => say(LOST),
        note::PUT => say("音声入力：未確定文にしました（直して確定できます）"),
        note::NOTHING => say("音声入力：取り消しました"),
        note::PREPARING if !with(|v| std::mem::replace(&mut v.told, true)) => say("音声入力：初めて使う準備をしています（10秒ほど）。声は録音しています"),
        note::NO_MIC => say("音声入力：マイクを開始できません"),
        note::DENIED => say("音声入力：マイクの許可がありません。Windowsの設定の「プライバシーとセキュリティ」→「マイク」でオンにしてください"),
        note::NO_ENGINE => say("音声入力：認識エンジンが使えません"),
        _ if ph != before && ph == phase::LISTENING => say("音声入力：聞き取り中（Ctrl長押しは離すと終了、Caps Lock二度押し／Ctrl+Shift+8でも終了、キーを打っても未確定文になります）"),
        _ if ph != before && ph == phase::FINISHING => say("音声入力：仕上げ中…"),
        _ => {}
    }
}

/// いまの様子を出す。cleanは、文書に出した印を消す必要がある時。入力欄に断られたらfalse。
fn show(me: &ComObject<TextService>, clean: bool) -> bool {
    let ctx = with(|v| v.ctx.clone());
    if clean || (on() && inline(me)) {
        if let Some(ctx) = ctx {
            if let Err(e) = TextService::flush(me, &ctx) {
                log(&format!("voice show error {e:?}"));
                return false;
            }
        }
        return true;
    }
    let mut v = View::default();
    insert(&mut v, mark());
    crate::maki::monitor(&v);
    true
}

/// 書けない所か。ブラウザーは、ページの中の入力欄を選んでいない間こう答える。
fn read_only(ctx: &ITfContext) -> bool {
    unsafe { ctx.GetStatus() }.is_ok_and(|s| s.dwDynamicFlags & TF_SD_READONLY != 0)
}

fn start(ptt: bool) {
    // Ctrlの長押しは音声入力のつもりでないことも多いので、始められない時も黙っている
    let refuse = |m: &str| {
        if !ptt {
            crate::maki::say(m);
        }
    };
    let Some((me, ctx)) = current().and_then(|me| focused(&me).map(|c| (me, c))) else {
        return refuse("音声入力：入力欄が見つかりません");
    };
    let tid = me.st.borrow().tid;
    if read_only(&ctx) {
        return refuse("音声入力：入力欄が見つかりません");
    }
    if secret(&ctx, tid) {
        return refuse("音声入力：パスワード入力中は開始しません");
    }
    if me.st.borrow().composer.is_empty() && read_around(&me, &ctx) {
        return refuse("音声入力：選択範囲があるため開始しません。選択を外してからどうぞ");
    }
    if !me.is_open() {
        me.set_open(true);
    }
    refine::cancel();
    with(|v| {
        v.ptt = ptt;
        v.ctx = Some(ctx);
        v.text.clear();
    });
    me.st.borrow_mut().ctrl_tap = None;
    log(&format!("voice start ptt={ptt}"));
    ask(&me, op::START);
    if on() {
        run_timer();
    }
}

/// 入力メニュー・Ctrl+Shift+8・Caps Lockの二度押し。
pub fn toggle() {
    let now = Instant::now();
    if with(|v| v.toggled.replace(now)).is_some_and(|t| now - t < TOGGLE_GAP) {
        return;
    }
    let (ph, since) = with(|v| {
        v.hold = None;
        (v.phase, v.since)
    });
    let Some(me) = current() else { return };
    let stuck = since.is_some_and(|t| t.elapsed() > STUCK);
    match ph {
        phase::IDLE => start(false),
        phase::LISTENING => ask(&me, op::STOP),
        _ if stuck => ask(&me, op::TAKE),
        phase::STARTING => cancel_start(&me),
        _ => {}
    }
}

fn cancel_start(me: &ComObject<TextService>) {
    ask(me, op::CANCEL);
    crate::maki::say("音声入力：開始を取り消しました");
}

/// 直前に聞き取った文を、もう一度未確定の文にする。
pub fn recall() {
    let Some((me, ctx)) = current().and_then(|me| focused(&me).map(|c| (me, c))) else {
        return crate::maki::say("音声入力：入力欄が見つかりません");
    };
    let tid = me.st.borrow().tid;
    if read_only(&ctx) {
        return crate::maki::say("音声入力：入力欄が見つかりません");
    }
    if secret(&ctx, tid) {
        return crate::maki::say("音声入力の履歴：パスワード入力中は戻しません");
    }
    if me.st.borrow().composer.is_empty() {
        read_around(&me, &ctx);
    }
    settle();
    if !me.is_open() {
        me.set_open(true);
    }
    match me.services_run(|c, l, r| c.voice(op::RECALL, l, r)) {
        Some((_, note::PUT, _)) => {
            let _ = TextService::flush(&me, &ctx);
            crate::maki::say("音声入力の履歴：直前の文を未確定文へ戻しました");
        }
        _ => crate::maki::say("音声入力の履歴：まだありません"),
    }
}

/// 押されたキーを見る。Ctrlの長押しとCaps Lockの二度押しはここで分かる。
pub fn seen(me: &TextService, vk: u32, repeat: bool) {
    if repeat {
        return;
    }
    // 日本語配列のCaps Lockキー (英数) は0xF0で届く
    if vk == VK_CAPITAL.0 as u32 || vk == VK_DBE_ALPHANUMERIC.0 as u32 {
        if on() && with(|v| std::mem::take(&mut v.ptt)) {
            return crate::maki::say("音声入力：Ctrlを離しても聞き続けます（Caps Lock二度押し／Ctrl+Shift+8／Escapeで終了）");
        }
        let now = Instant::now();
        let twice = with(|v| v.caps.replace(now)).is_some_and(|t| now - t < TWICE);
        if twice {
            with(|v| v.caps = None);
            toggle();
        }
        return;
    }
    let ctrl = matches!(VIRTUAL_KEY(vk as u16), VK_CONTROL | VK_LCONTROL | VK_RCONTROL);
    let wait = ctrl && !on() && me.is_open() && !other_mods() && crate::settings::bool_of("voice_ptt", true);
    with(|v| {
        v.caps = None;
        v.hold = wait.then(Instant::now);
    });
    if wait {
        run_timer();
    }
}

fn other_mods() -> bool {
    [VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN].into_iter().any(down)
}

/// Ctrlを押し続けているか。フォーカスが移ってから離した時はこのスレッドに届かないので、実際のキーも見る。
fn ctrl_held() -> bool {
    down(VK_CONTROL) && (crate::ui::test_mode() || unsafe { GetAsyncKeyState(VK_CONTROL.0 as i32) } < 0)
}

/// 聞き取っている間のキー。Noneならいつもの処理をする。
pub(super) fn key(vk: u32, ctrl: bool, alt: bool, shift: bool) -> Option<Action> {
    if !on() || alt || crate::keyspec::is_modifier(vk) {
        return None;
    }
    // 二度押しの途中で英数に切り替えない
    if vk == VK_CAPITAL.0 as u32 || vk == VK_DBE_ALPHANUMERIC.0 as u32 {
        return Some(Action::Eat);
    }
    // もう一度のCtrl+Shift+8は、いつものショートカットとして届く
    if ctrl && shift && vk == b'8' as u32 {
        return None;
    }
    if vk == VK_ESCAPE.0 as u32 && !ctrl && !shift {
        return Some(Action::VoiceEsc);
    }
    if with(|v| !v.text.is_empty()) {
        return Some(Action::VoiceTake);
    }
    // まだ何も聞き取っていない。印を消して、キーはいつもの通りに使う (Ctrl+Cなど)
    ask(&current()?, op::CANCEL);
    None
}

/// 聞き取っている間のEsc。
pub fn escape() {
    let Some(me) = current() else { return };
    match with(|v| v.phase) {
        phase::LISTENING => ask(&me, op::TAKE),
        phase::STARTING => cancel_start(&me),
        phase::FINISHING => {
            ask(&me, op::CANCEL);
            crate::maki::say("音声入力：取り消しました");
        }
        _ => {}
    }
}

/// ここまでに聞き取った文を、未確定の文にする。
pub fn take() {
    if let Some(me) = current().filter(|_| on()) {
        ask(&me, op::TAKE);
    }
}

/// 入力欄を離れる時など: 聞き取りを終え、ここまでの文を未確定の文に入れる。文書には書かない。
pub fn settle() {
    with(|v| v.hold = None);
    if !on() {
        return;
    }
    with(|v| {
        v.phase = phase::IDLE;
        v.ptt = false;
        v.text.clear();
        v.ctx = None;
    });
    if let Some(me) = current() {
        let _ = me.services_run(|c, l, r| c.voice(op::TAKE, l, r));
    }
}

/// アプリが未確定の文字列を終わらせた。文書に残る文から印を除く。
pub fn unmark(ec: u32, comp: &ITfComposition) {
    let Some(me) = current().filter(|me| on() && inline(me)) else { return };
    let mut v = me.st.borrow().composer.view(&shared::config());
    insert(&mut v, &with(|s| s.text.clone()));
    unsafe {
        if let Ok(r) = comp.GetRange() {
            let _ = r.SetText(ec, 0, &wide(&v.text));
        }
    }
}

fn run_timer() {
    MOUSE.set(false);
    if TIMER.get() == 0 {
        TIMER.set(unsafe { SetTimer(None, 0, TICK_MS, Some(tick)) });
    }
    let hook = with(|v| v.hook);
    if hook.is_invalid() {
        let h = unsafe { SetWindowsHookExW(WH_MOUSE, Some(mouse), None, windows::Win32::System::Threading::GetCurrentThreadId()) };
        with(|v| v.hook = h.unwrap_or_default());
    }
}

pub fn stop_timer() {
    let t = TIMER.replace(0);
    let hook = with(|v| std::mem::take(&mut v.hook));
    unsafe {
        if t != 0 {
            let _ = KillTimer(None, t);
        }
        if !hook.is_invalid() {
            let _ = UnhookWindowsHookEx(hook);
        }
    }
}

unsafe extern "system" fn mouse(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 && matches!(wp.0 as u32, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_NCLBUTTONDOWN | WM_MOUSEWHEEL | WM_MOUSEHWHEEL) {
        MOUSE.set(true);
    }
    CallNextHookEx(None, code, wp, lp)
}

unsafe extern "system" fn tick(_: HWND, _: u32, _: usize, _: u32) {
    let (held, mouse) = (ctrl_held(), MOUSE.replace(false));
    if let Some(t) = with(|v| v.hold) {
        if !held || mouse || other_mods() {
            with(|v| v.hold = None);
        } else if t.elapsed() >= HOLD {
            with(|v| v.hold = None);
            start(true);
        }
    }
    if let Some(me) = current().filter(|_| on()) {
        let (ph, ptt, empty) = with(|v| (v.phase, v.ptt, v.text.is_empty()));
        if ptt && mouse && empty {
            // Ctrlを押しながらのマウスの操作だった
            ask(&me, op::CANCEL);
        } else if ptt && !held && ph == phase::STARTING {
            cancel_start(&me);
        } else if ptt && !held && ph == phase::LISTENING {
            ask(&me, op::STOP);
        } else {
            ask(&me, op::POLL);
        }
    }
    if !on() && with(|v| v.hold.is_none()) {
        stop_timer();
    }
}

/// 試験用: いまの段階と聞き取っている文。
pub fn test_state() -> String {
    with(|v| format!("phase={} ptt={} text={}", v.phase, v.ptt, v.text))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// カーソルの所に入り、前後の下線の区切りがずれない
    #[test]
    fn marked_text_goes_to_the_caret() {
        let mut v = View { text: "今日は雨".into(), caret: 3, spans: vec![Span { start: 0, len: 4, kind: SpanKind::Converted }], ..Default::default() };
        insert(&mut v, "🎤明日");
        assert_eq!(v.text, "今日は🎤明日雨");
        assert_eq!(v.caret, 7);
        let s: Vec<(usize, usize)> = v.spans.iter().map(|s| (s.start, s.len)).collect();
        assert_eq!(s, [(0, 3), (3, 4), (7, 1)]);
    }
}
