//! 音声入力。Windowsの音声認識 (Windows.Media.SpeechRecognition) で日本語を聞き取り、
//! 止めた時に聞き取った文を未確定文字列として入れる。

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::core::{HSTRING, Interface};
use windows::Foundation::TypedEventHandler;
use windows::Globalization::Language;
use windows::Media::SpeechRecognition::*;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Idle,
    Starting,
    Listening,
    Stopping,
}

enum Event {
    Started,
    Hypothesis(String),
    Result(String),
    Error(&'static str),
    Completed(i32),
    Stopped,
    Canceled,
}

enum Cmd {
    Stop,
    Cancel,
}

struct Shared {
    gen: u64,
    phase: Phase,
    accepted: String,
    interim: String,
    events: VecDeque<(u64, Event)>,
    ctrl: Option<Sender<Cmd>>,
    abort: Option<Arc<AtomicBool>>,
    stopping_since: Option<Instant>,
}

impl Default for Shared {
    fn default() -> Shared {
        Shared { gen: 0, phase: Phase::Idle, accepted: String::new(), interim: String::new(), events: VecDeque::new(), ctrl: None, abort: None, stopping_since: None }
    }
}

fn state() -> std::sync::MutexGuard<'static, Shared> {
    static S: OnceLock<Mutex<Shared>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(Shared::default())).lock().unwrap_or_else(|p| p.into_inner())
}

static TIMER_ID: AtomicUsize = AtomicUsize::new(0);

unsafe extern "system" fn timer_cb(_: HWND, _: u32, _: usize, _: u32) {
    crate::service::voice_tick();
}

fn ensure_timer() {
    if TIMER_ID.load(Ordering::SeqCst) != 0 {
        return;
    }
    let id = unsafe { SetTimer(None, 0, 50, Some(timer_cb)) };
    if id != 0 {
        TIMER_ID.store(id, Ordering::SeqCst);
    }
}

pub fn stop_timer() {
    let id = TIMER_ID.swap(0, Ordering::SeqCst);
    if id != 0 {
        unsafe {
            let _ = KillTimer(None, id);
        }
    }
}

pub fn is_active() -> bool {
    state().phase != Phase::Idle
}

/// 画面に出す内容。「聞き取り中」と、ここまでの聞き取り結果を並べる。
fn display_text(accepted: &str, interim: &str) -> String {
    let body = format!("{}{}", accepted, interim);
    let body = body.trim();
    if body.is_empty() {
        "聞き取り中".into()
    } else {
        format!("聞き取り中　{body}")
    }
}

pub fn start() {
    if std::env::var_os("TZK_SNAP_DIR").is_some() {
        return;
    }
    let mut s = state();
    if s.phase != Phase::Idle {
        return;
    }
    s.gen += 1;
    let gen = s.gen;
    s.phase = Phase::Starting;
    s.accepted.clear();
    s.interim.clear();
    s.events.clear();
    s.stopping_since = None;
    let (tx, rx) = mpsc::channel();
    s.ctrl = Some(tx);
    let abort = Arc::new(AtomicBool::new(false));
    s.abort = Some(abort.clone());
    drop(s);
    ensure_timer();
    std::thread::spawn(move || run_worker(gen, rx, abort));
}

pub fn request_stop() {
    let mut s = state();
    if matches!(s.phase, Phase::Starting | Phase::Listening) {
        s.phase = Phase::Stopping;
        s.stopping_since = Some(Instant::now());
        if let Some(tx) = &s.ctrl {
            let _ = tx.send(Cmd::Stop);
        }
    }
}

pub fn request_cancel() {
    let mut s = state();
    if s.phase == Phase::Idle {
        return;
    }
    s.phase = Phase::Idle;
    s.gen += 1;
    s.stopping_since = None;
    if let Some(a) = s.abort.take() {
        a.store(true, Ordering::SeqCst);
    }
    if let Some(tx) = s.ctrl.take() {
        let _ = tx.send(Cmd::Cancel);
    }
    s.accepted.clear();
    s.interim.clear();
    s.events.clear();
    drop(s);
    stop_timer();
}

pub fn shutdown() {
    request_cancel();
}

pub enum Ui {
    Update(String),
    Accept(String),
    Cancel,
    Error(&'static str),
}

fn take_text(s: &mut Shared) -> String {
    let out = format!("{}{}", s.accepted, s.interim);
    out.trim().to_string()
}

fn finalize_idle(s: &mut Shared) {
    s.phase = Phase::Idle;
    s.gen += 1;
    s.stopping_since = None;
    if let Some(a) = s.abort.take() {
        a.store(true, Ordering::SeqCst);
    }
    if let Some(tx) = s.ctrl.take() {
        let _ = tx.send(Cmd::Cancel);
    }
    s.accepted.clear();
    s.interim.clear();
    s.events.clear();
}

fn push_event(gen: u64, ev: Event) {
    let mut s = state();
    if s.gen == gen && s.phase != Phase::Idle {
        s.events.push_back((gen, ev));
    }
}

/// UIのタイマーから呼ぶ。聞き取りの知らせを返す。
pub fn poll() -> Vec<Ui> {
    enum Fin {
        Accept,
        Cancel,
        Error(&'static str),
    }
    let mut out = Vec::new();
    let mut s = state();
    if s.phase == Phase::Idle {
        return out;
    }
    let cur = s.gen;
    let evs: Vec<Event> = s.events.drain(..).filter(|(g, _)| *g == cur).map(|(_, e)| e).collect();
    let mut update: Option<String> = None;
    let mut fin: Option<Fin> = None;
    for ev in evs {
        if s.gen != cur || s.phase == Phase::Idle {
            break;
        }
        match ev {
            Event::Started => {
                if s.phase == Phase::Starting {
                    s.phase = Phase::Listening;
                }
            }
            Event::Hypothesis(t) => {
                if matches!(s.phase, Phase::Starting | Phase::Listening | Phase::Stopping) {
                    s.interim = t;
                    update = Some(display_text(&s.accepted, &s.interim));
                }
            }
            Event::Result(t) => {
                if matches!(s.phase, Phase::Starting | Phase::Listening | Phase::Stopping) && !t.is_empty() {
                    s.accepted.push_str(&t);
                    s.interim.clear();
                    update = Some(display_text(&s.accepted, &s.interim));
                }
            }
            Event::Error(msg) => {
                fin = Some(Fin::Error(msg));
            }
            Event::Completed(status) => {
                if s.phase == Phase::Stopping {
                    fin = Some(if status == 0 || status == 5 { Fin::Accept } else { Fin::Error(status_text(status)) });
                } else if matches!(s.phase, Phase::Starting | Phase::Listening) {
                    fin = Some(match status {
                        0 => Fin::Accept,
                        5 => Fin::Cancel,
                        other => Fin::Error(status_text(other)),
                    });
                }
            }
            Event::Stopped => {
                if s.phase == Phase::Stopping {
                    fin = Some(Fin::Accept);
                }
            }
            Event::Canceled => {}
        }
    }
    if fin.is_none() && s.phase == Phase::Stopping && s.stopping_since.map(|t| t.elapsed().as_millis() > 3000).unwrap_or(false) {
        fin = Some(Fin::Accept);
    }
    if let Some(f) = fin {
        let ui = match f {
            Fin::Accept => Ui::Accept(take_text(&mut s)),
            Fin::Cancel => Ui::Cancel,
            Fin::Error(m) => Ui::Error(m),
        };
        finalize_idle(&mut s);
        drop(s);
        stop_timer();
        out.push(ui);
        return out;
    }
    if let Some(t) = update {
        out.push(Ui::Update(t));
    }
    out
}

fn error_text(e: &windows::core::Error) -> &'static str {
    let hr = e.code().0 as u32;
    crate::shared::log(&format!("voice: error hr={hr:#x} msg={}", e.message()));
    match hr {
        0x80045509 => "音声認識の許可がありません",
        0x800455A6 | 0x80070005 => "マイクの許可がありません",
        _ => "マイクを開始できません",
    }
}

fn status_text(_status: i32) -> &'static str {
    "マイクを開始できません"
}

fn fail(gen: u64, msg: &'static str) {
    crate::shared::log(&format!("voice: stop with [{msg}]"));
    push_event(gen, Event::Error(msg));
}

fn run_worker(gen: u64, rx: Receiver<Cmd>, abort: Arc<AtomicBool>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    if abort.load(Ordering::SeqCst) {
        return;
    }
    let lang = match Language::CreateLanguage(&HSTRING::from("ja-JP")) {
        Ok(l) => l,
        Err(e) => return fail(gen, error_text(&e)),
    };
    let rec = match SpeechRecognizer::Create(&lang) {
        Ok(r) => r,
        Err(e) => return fail(gen, error_text(&e)),
    };
    let constraint = match SpeechRecognitionTopicConstraint::Create(SpeechRecognitionScenario::Dictation, &HSTRING::from("dictation")) {
        Ok(c) => c,
        Err(e) => return fail(gen, error_text(&e)),
    };
    if let Ok(cs) = rec.Constraints() {
        if let Ok(c) = constraint.cast::<ISpeechRecognitionConstraint>() {
            let _ = cs.Append(&c);
        }
    }
    if abort.load(Ordering::SeqCst) {
        return;
    }
    let comp = match rec.CompileConstraintsAsync().and_then(|a| a.get()) {
        Ok(c) => c,
        Err(e) => return fail(gen, error_text(&e)),
    };
    let cstatus = comp.Status().map(|s| s.0).unwrap_or(6);
    if cstatus != 0 {
        return fail(gen, status_text(cstatus));
    }
    let session = match rec.ContinuousRecognitionSession() {
        Ok(s) => s,
        Err(e) => return fail(gen, error_text(&e)),
    };
    let _ = session.SetAutoStopSilenceTimeout(windows::Foundation::TimeSpan { Duration: 3600 * 10_000_000 });
    let g = gen;
    let _ = session.ResultGenerated(&TypedEventHandler::<SpeechContinuousRecognitionSession, SpeechContinuousRecognitionResultGeneratedEventArgs>::new(move |_, args| {
        if let Some(a) = args.as_ref() {
            if let Ok(r) = a.Result() {
                let status = r.Status().map(|s| s.0).unwrap_or(-1);
                if status == 0 {
                    let confidence = r.Confidence().map(|c| c.0).unwrap_or(0);
                    if confidence != 3 {
                        if let Ok(t) = r.Text() {
                            let t = t.to_string();
                            if !t.is_empty() {
                                push_event(g, Event::Result(t));
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }));
    let g = gen;
    let _ = rec.HypothesisGenerated(&TypedEventHandler::<SpeechRecognizer, SpeechRecognitionHypothesisGeneratedEventArgs>::new(move |_, args| {
        if let Some(a) = args.as_ref() {
            if let Ok(h) = a.Hypothesis() {
                if let Ok(t) = h.Text() {
                    let t = t.to_string();
                    if !t.is_empty() {
                        push_event(g, Event::Hypothesis(t));
                    }
                }
            }
        }
        Ok(())
    }));
    let g = gen;
    let _ = session.Completed(&TypedEventHandler::<SpeechContinuousRecognitionSession, SpeechContinuousRecognitionCompletedEventArgs>::new(move |_, args| {
        if let Some(a) = args.as_ref() {
            let status = a.Status().map(|s| s.0).unwrap_or(6);
            push_event(g, Event::Completed(status));
        }
        Ok(())
    }));
    if abort.load(Ordering::SeqCst) {
        return;
    }
    if let Err(e) = session.StartAsync().and_then(|a| a.get()) {
        return fail(gen, error_text(&e));
    }
    push_event(gen, Event::Started);
    loop {
        if abort.load(Ordering::SeqCst) {
            let _ = session.CancelAsync().and_then(|a| a.get());
            break;
        }
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(Cmd::Stop) => {
                let _ = session.StopAsync().and_then(|a| a.get());
                push_event(gen, Event::Stopped);
                break;
            }
            Ok(Cmd::Cancel) => {
                let _ = session.CancelAsync().and_then(|a| a.get());
                push_event(gen, Event::Canceled);
                break;
            }
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => {
                let _ = session.CancelAsync().and_then(|a| a.get());
                break;
            }
        }
    }
    let _ = rec.Close();
}

// ------------------------------------------------------------------ ショートカット

pub fn shortcut_spec() -> String {
    crate::settings::get("voice_shortcut").unwrap_or_default()
}

pub fn is_modifier(vk: u32) -> bool {
    matches!(vk, 0x10 | 0x11 | 0x12 | 0xA0..=0xA5 | 0x5B | 0x5C)
}

fn key_name(vk: u32) -> String {
    match vk {
        0x41..=0x5A | 0x30..=0x39 => char::from_u32(vk).map(|c| c.to_string()).unwrap_or_default(),
        0x70..=0x87 => format!("F{}", vk - 0x70 + 1),
        0x20 => "Space".into(),
        0x0D => "Enter".into(),
        0x09 => "Tab".into(),
        0x1B => "Esc".into(),
        0x08 => "Backspace".into(),
        0x2E => "Delete".into(),
        0x2D => "Insert".into(),
        0x24 => "Home".into(),
        0x23 => "End".into(),
        0x21 => "PageUp".into(),
        0x22 => "PageDown".into(),
        0x25 => "Left".into(),
        0x26 => "Up".into(),
        0x27 => "Right".into(),
        0x28 => "Down".into(),
        0xBA => "Semicolon".into(),
        0xBB => "Plus".into(),
        0xBC => "Comma".into(),
        0xBD => "Minus".into(),
        0xBE => "Period".into(),
        0xBF => "Slash".into(),
        0xC0 => "Backquote".into(),
        0xDB => "LBracket".into(),
        0xDC => "Backslash".into(),
        0xDD => "RBracket".into(),
        0xDE => "Quote".into(),
        _ => format!("VK{vk:02X}"),
    }
}

fn vk_from_name(name: &str) -> Option<u32> {
    let up = name.trim().to_ascii_uppercase();
    if up.len() == 1 {
        let c = up.as_bytes()[0];
        if c.is_ascii_alphanumeric() {
            return Some(c as u32);
        }
    }
    if let Some(n) = up.strip_prefix('F') {
        if let Ok(v) = n.parse::<u32>() {
            if (1..=24).contains(&v) {
                return Some(0x70 + v - 1);
            }
        }
    }
    if let Some(h) = up.strip_prefix("VK") {
        return u32::from_str_radix(h, 16).ok();
    }
    Some(match up.as_str() {
        "SPACE" => 0x20,
        "ENTER" => 0x0D,
        "TAB" => 0x09,
        "ESC" | "ESCAPE" => 0x1B,
        "BACKSPACE" => 0x08,
        "DELETE" | "DEL" => 0x2E,
        "INSERT" | "INS" => 0x2D,
        "HOME" => 0x24,
        "END" => 0x23,
        "PAGEUP" | "PGUP" => 0x21,
        "PAGEDOWN" | "PGDN" => 0x22,
        "LEFT" => 0x25,
        "UP" => 0x26,
        "RIGHT" => 0x27,
        "DOWN" => 0x28,
        "SEMICOLON" => 0xBA,
        "PLUS" => 0xBB,
        "COMMA" => 0xBC,
        "MINUS" => 0xBD,
        "PERIOD" => 0xBE,
        "SLASH" => 0xBF,
        "BACKQUOTE" | "TILDE" => 0xC0,
        "LBRACKET" => 0xDB,
        "BACKSLASH" => 0xDC,
        "RBRACKET" => 0xDD,
        "QUOTE" => 0xDE,
        _ => return None,
    })
}

/// 押されたキーをショートカットの文字列にする。修飾キー無しの普通のキーは受け付けない。
pub fn format_shortcut(vk: u32, ctrl: bool, alt: bool, shift: bool) -> Option<String> {
    if is_modifier(vk) || vk == 0x1B {
        return None;
    }
    let fkey = (0x70..=0x87).contains(&vk);
    if !ctrl && !alt && !fkey {
        return None;
    }
    let mut parts: Vec<String> = Vec::new();
    if ctrl {
        parts.push("Ctrl".into());
    }
    if alt {
        parts.push("Alt".into());
    }
    if shift {
        parts.push("Shift".into());
    }
    parts.push(key_name(vk));
    Some(parts.join("+"))
}

pub fn parse_shortcut(spec: &str) -> Option<(u32, bool, bool, bool)> {
    let spec = spec.trim();
    if spec.is_empty() {
        return None;
    }
    let mut ctrl = false;
    let mut alt = false;
    let mut shift = false;
    let parts: Vec<&str> = spec.split('+').map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
    let (key, mods) = parts.split_last()?;
    for m in mods {
        match m.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => ctrl = true,
            "alt" => alt = true,
            "shift" => shift = true,
            _ => return None,
        }
    }
    let vk = vk_from_name(key)?;
    Some((vk, ctrl, alt, shift))
}

pub fn shortcut_matches(spec: &str, vk: u32, ctrl: bool, alt: bool, shift: bool) -> bool {
    matches!(parse_shortcut(spec), Some((k, c, a, s)) if k == vk && c == ctrl && a == alt && s == shift)
}
