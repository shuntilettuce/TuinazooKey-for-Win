//! 外部API (OpenAI互換のchat/completions) で、言い換え・続き・いい感じ変換の案を作る (Mac版の「OpenAI API」と同じ)。
//!
//! 設定: ai_backend (off / openai)、ai_key、ai_model (空ならgpt-4o-mini)、ai_effort (空ならモデルの既定値)、
//! ai_endpoint (空ならhttps://api.openai.com/v1/chat/completions)。
//! 通信はWinHTTPで、裏のスレッドで待つ。結果はIMEのウィンドウのスレッドに戻してから呼ぶ。

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Mutex;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const DEFAULT_ENDPOINT: &str = "https://api.openai.com/v1/chat/completions";
pub const DEFAULT_MODEL: &str = "gpt-4o-mini";
/// 推論の強さ (Mac版の選択肢そのまま)。"" = モデルの既定値
pub const EFFORTS: &[(&str, &str)] = &[("モデルの既定値", ""), ("none", "none"), ("minimal", "minimal"), ("low", "low"), ("medium", "medium"), ("high", "high"), ("xhigh", "xhigh"), ("max", "max")];

pub fn enabled() -> bool {
    matches!(crate::settings::get("ai_backend").as_deref(), Some("openai" | "opencode_go"))
}

/// OpenCode Go (定額の外部API)。OpenAI互換のchat/completions
pub const GO_ENDPOINT: &str = "https://opencode.ai/zen/go/v1/chat/completions";
pub const GO_MODEL: &str = "deepseek-v4.1-flash";

fn go() -> bool {
    crate::settings::get("ai_backend").as_deref() == Some("opencode_go")
}

/// 欄が空の時に使う値 (選んだ外部APIによる)。
pub fn default_of(key: &str) -> &'static str {
    match (key, go()) {
        ("ai_endpoint", true) => GO_ENDPOINT,
        ("ai_endpoint", false) => DEFAULT_ENDPOINT,
        ("ai_model", true) => GO_MODEL,
        ("ai_model", false) => DEFAULT_MODEL,
        _ => "",
    }
}

pub fn has_key() -> bool {
    !crate::settings::get("ai_key").unwrap_or_default().trim().is_empty()
}

struct Conf {
    key: String,
    model: String,
    effort: String,
    endpoint: String,
}

fn conf() -> Conf {
    let s = |k: &str| crate::settings::get(k).unwrap_or_default().trim().to_string();
    let model = s("ai_model");
    let endpoint = s("ai_endpoint");
    Conf {
        key: s("ai_key"),
        model: if model.is_empty() { default_of("ai_model").into() } else { model },
        effort: s("ai_effort"),
        endpoint: if endpoint.is_empty() { default_of("ai_endpoint").into() } else { endpoint },
    }
}

// ------------------------------------------------------------------ JSON (要る分だけ)

fn json_str(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// sのi番目 (`"` の次) からJSONの文字列を読む。
fn read_json_string(s: &str, i: usize) -> Option<String> {
    let b: Vec<char> = s[i..].chars().collect();
    let mut o = String::new();
    let mut k = 0;
    while k < b.len() {
        match b[k] {
            '"' => return Some(o),
            '\\' => {
                k += 1;
                match *b.get(k)? {
                    'n' => o.push('\n'),
                    'r' => o.push('\r'),
                    't' => o.push('\t'),
                    'b' | 'f' => {}
                    'u' => {
                        let hex: String = b.get(k + 1..k + 5)?.iter().collect();
                        let mut cp = u32::from_str_radix(&hex, 16).ok()?;
                        k += 4;
                        if (0xd800..0xdc00).contains(&cp) && b.get(k + 1) == Some(&'\\') && b.get(k + 2) == Some(&'u') {
                            let hex2: String = b.get(k + 3..k + 7)?.iter().collect();
                            let lo = u32::from_str_radix(&hex2, 16).ok()?;
                            cp = 0x10000 + ((cp - 0xd800) << 10) + (lo - 0xdc00);
                            k += 6;
                        }
                        o.push(char::from_u32(cp).unwrap_or('\u{fffd}'));
                    }
                    c => o.push(c),
                }
            }
            c => o.push(c),
        }
        k += 1;
    }
    None
}

/// 返事からchoices[0].message.contentを取り出す。
fn content_of(body: &str) -> Option<String> {
    let m = body.find("\"message\"")?;
    let rest = &body[m..];
    let c = rest.find("\"content\"")?;
    let after = &rest[c + 9..];
    let q = after.find('"')?;
    // "content": nullなどは失敗
    if after[..q].contains("null") {
        return None;
    }
    read_json_string(&rest[c + 9..], q + 1)
}

// ------------------------------------------------------------------ 通信

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// POSTして (状態コード, 本文) を返す。通信できなければErr (知らせの文)。
fn post(endpoint: &str, key: &str, body: &str, extra: &str) -> Result<(u32, String), String> {
    unsafe {
        // URLを分ける
        let url = wide(endpoint);
        let mut host = vec![0u16; 256];
        let mut path = vec![0u16; 2048];
        let mut uc = URL_COMPONENTS {
            dwStructSize: std::mem::size_of::<URL_COMPONENTS>() as u32,
            lpszHostName: windows::core::PWSTR(host.as_mut_ptr()),
            dwHostNameLength: host.len() as u32,
            lpszUrlPath: windows::core::PWSTR(path.as_mut_ptr()),
            dwUrlPathLength: path.len() as u32,
            ..Default::default()
        };
        if WinHttpCrackUrl(&url[..url.len() - 1], 0, &mut uc).is_err() {
            return Err("エラー: 無効なURL形式です".into());
        }
        let secure = uc.nScheme == WINHTTP_INTERNET_SCHEME_HTTPS;
        let ses = WinHttpOpen(w!("TuinazooKey"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0);
        if ses.is_null() {
            return Err("エラー: サーバーから応答がありません".into());
        }
        let _ = WinHttpSetTimeouts(ses, 10_000, 10_000, 30_000, 60_000);
        let close = |h: *mut core::ffi::c_void| {
            if !h.is_null() {
                let _ = WinHttpCloseHandle(h);
            }
        };
        let con = WinHttpConnect(ses, PCWSTR(host.as_ptr()), uc.nPort, 0);
        if con.is_null() {
            close(ses);
            return Err("エラー: サーバーから応答がありません".into());
        }
        let req = WinHttpOpenRequest(con, w!("POST"), PCWSTR(path.as_ptr()), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), if secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) });
        if req.is_null() {
            close(con);
            close(ses);
            return Err("エラー: サーバーから応答がありません".into());
        }
        let headers: Vec<u16> = format!("Content-Type: application/json\r\nAuthorization: Bearer {key}\r\n{extra}").encode_utf16().collect();
        let data = body.as_bytes();
        let ok = WinHttpSendRequest(req, Some(&headers), Some(data.as_ptr() as *const _), data.len() as u32, data.len() as u32, 0).is_ok() && WinHttpReceiveResponse(req, std::ptr::null_mut()).is_ok();
        if !ok {
            close(req);
            close(con);
            close(ses);
            return Err("エラー: サーバーから応答がありません".into());
        }
        let mut status = 0u32;
        let mut len = 4u32;
        let _ = WinHttpQueryHeaders(req, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut status as *mut u32 as *mut _), &mut len, std::ptr::null_mut());
        let mut out = Vec::new();
        loop {
            let mut avail = 0u32;
            if WinHttpQueryDataAvailable(req, &mut avail).is_err() || avail == 0 {
                break;
            }
            let mut buf = vec![0u8; avail as usize];
            let mut got = 0u32;
            if WinHttpReadData(req, buf.as_mut_ptr() as *mut _, avail, &mut got).is_err() || got == 0 {
                break;
            }
            out.extend_from_slice(&buf[..got as usize]);
        }
        close(req);
        close(con);
        close(ses);
        Ok((status, String::from_utf8_lossy(&out).into_owned()))
    }
}

/// 1回頼む (裏のスレッドで呼ぶ)。成功なら返事の文。
fn ask_blocking(c: &Conf, system: &str, user: &str) -> Result<String, String> {
    if c.key.is_empty() {
        return Err("APIが未設定のため、外部APIは使えません".into());
    }
    let mut body = format!("{{\"model\":{},\"messages\":[{{\"role\":\"system\",\"content\":{}}},{{\"role\":\"user\",\"content\":{}}}]", json_str(&c.model), json_str(system), json_str(user));
    if !c.effort.is_empty() {
        body.push_str(&format!(",\"reasoning_effort\":{}", json_str(&c.effort)));
    }
    body.push('}');
    // OpenCode Goは会話ごとのID (x-opencode-session) が要る
    let extra = if c.endpoint.contains("opencode.ai") { format!("x-opencode-session: {}\r\n", session_id()) } else { String::new() };
    let (status, text) = post(&c.endpoint, &c.key, &body, &extra)?;
    match status {
        200 => content_of(&text).map(|s| s.trim().to_string()).ok_or_else(|| if text.trim_start().starts_with('{') { "エラー: 予期しないレスポンス形式".to_string() } else { format!("エラー: レスポンス解析失敗 - {}", text.chars().take(60).collect::<String>()) }),
        401 => Err("エラー: APIキーが無効です".into()),
        403 => Err("エラー: アクセスが拒否されました".into()),
        404 => Err("エラー: エンドポイントが見つかりません".into()),
        429 => Err("エラー: レート制限に達しました".into()),
        0 => Err("エラー: サーバーから応答がありません".into()),
        s => Err(format!("エラー: HTTPステータス {s}")),
    }
}

// ------------------------------------------------------------------ 結果をウィンドウのスレッドへ戻す

const WM_AI_DONE: u32 = WM_APP + 21;

type Done = Box<dyn FnOnce(Result<String, String>)>;

thread_local! {
    static SINK: RefCell<HWND> = RefCell::new(HWND::default());
    static WAITING: RefCell<HashMap<usize, Done>> = RefCell::new(HashMap::new());
}

static RESULTS: Mutex<Vec<(usize, Result<String, String>)>> = Mutex::new(Vec::new());
static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);

fn sink() -> HWND {
    SINK.with(|s| {
        let mut h = s.borrow_mut();
        if h.0.is_null() {
            unsafe {
                let inst = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap_or_default();
                let wc = WNDCLASSW { lpfnWndProc: Some(sink_proc), hInstance: inst.into(), lpszClassName: w!("TuinazooKeyAiSink"), ..Default::default() };
                RegisterClassW(&wc);
                *h = CreateWindowExW(WINDOW_EX_STYLE(0), w!("TuinazooKeyAiSink"), w!(""), WINDOW_STYLE(0), 0, 0, 0, 0, HWND_MESSAGE, None, inst, None).unwrap_or_default();
            }
        }
        *h
    })
}

unsafe extern "system" fn sink_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_AI_DONE {
        let got: Vec<_> = std::mem::take(&mut *RESULTS.lock().unwrap());
        for (id, r) in got {
            if let Some(f) = WAITING.with(|w| w.borrow_mut().remove(&id)) {
                f(r);
            }
        }
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

/// 外部APIに頼む。doneは返事が来たら (このウィンドウのスレッドで) 呼ばれる。
pub fn ask(system: String, user: String, done: impl FnOnce(Result<String, String>) + 'static) {
    let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let h = sink().0 as isize;
    WAITING.with(|w| w.borrow_mut().insert(id, Box::new(done)));
    let c = conf();
    crate::diag(&format!("AI ask id={id} model={} len={}", c.model, user.chars().count()));
    std::thread::spawn(move || {
        let r = ask_blocking(&c, &system, &user);
        RESULTS.lock().unwrap().push((id, r));
        unsafe {
            let _ = PostMessageW(HWND(h as *mut _), WM_AI_DONE, WPARAM(0), LPARAM(0));
        }
    });
}

/// 設定の「接続テスト」。
pub fn test_connection(done: impl FnOnce(Result<String, String>) + 'static) {
    ask("短く返事をしてください。".into(), "テスト".into(), done);
}

// ------------------------------------------------------------------ 頼み方 (Mac版の文言から)

/// 文体: です・ます / だ・である / 混ざっている・分からない
fn style_rule(text: &str) -> &'static str {
    let polite = ["です", "ます", "でした", "ました", "ください"].iter().any(|w| text.contains(w));
    let plain = ["だ。", "である", "だった", "だろう"].iter().any(|w| text.contains(w));
    match (polite, plain) {
        (true, false) => "文体は「です・ます」調で統一してください。「だ・である」調は使わないでください。",
        (false, true) => "文体は「だ・である」調で統一してください。「です・ます」調は使わないでください。",
        _ => "文体の統一を最優先してください。文の途中で調を変えないでください。",
    }
}

/// 言い換えの5つの案の指示。stage 2以上は原文から遠くする。
pub fn paraphrase_prompts(text: &str, stage: u32) -> Vec<(String, String)> {
    let near = [
        "さっきとは違う言い回しと方向で書いてください。",
        "指示：半分以下の長さにする。大事な情報と印は残し、飾りを削る。",
        "指示：文の組み立てを変える。結論を先に出す、主語を入れ替える、文を分ける・まとめるのどれかをする。語順を少し入れ替えるだけは不可。",
        "もっと丁寧で、かしこまった言い方にしてください。",
        "もっとくだけた、口語的な言い方にしてください。",
    ];
    let far = [
        "指示：比喩か、目に浮かぶ具体的な場面に置き換えて言う。元の意味が伝わる範囲で。新しい事実は足さない。",
        "指示：語り手を変える。書き手の側からではなく、読む人・相手の側から見て書く。誰が何をするか（担当）は変えない。",
        "主語や視点を変えて言い換えてください。",
        "たとえ話や比喩を使って言い換えてください。",
        "指示：文の組み立てを変える。結論を先に出す、主語を入れ替える、文を分ける・まとめるのどれかをする。語順を少し入れ替えるだけは不可。",
    ];
    let list = if stage <= 1 { near } else { far };
    let system = format!(
        "次の文を言い換える。意味と事実は変えない。\n文の役割と文体は変えない。説明文をお願い文や事務連絡の文にしない。\n「」の台詞は口調と一人称を変えない。\n数字・固有名詞・記号は、一つも変更せずに残してください。\n{}\n言い換えた文だけを返してください。説明や前置きは書かないでください。",
        style_rule(text)
    );
    list.iter().map(|i| (format!("{system}\n{i}"), text.to_string())).collect()
}

/// 続きの案の指示。kind: 0ふつう、1締めに向かう、2展開を広げる
pub fn continue_prompts(before: &str, kind: u32) -> Vec<(String, String)> {
    let how = match kind {
        1 => "話を締めに向かわせる続きにしてください。",
        2 => "話の展開を広げる続きにしてください。",
        _ => "自然な続きにしてください。",
    };
    let system = format!(
        "続きの文を書く。ここまでの文の後に続く1〜2文だけを書いてください。ここまでの文は繰り返さないでください。\n{}\n{how}\n続きの文だけを返してください。説明や前置きは書かないでください。",
        style_rule(before)
    );
    (0..3).map(|k| (format!("{system}\n{}", if k == 0 { "" } else { "さっきとは違う言い回しと方向で書いてください。" }), before.to_string())).collect()
}

/// いい感じ変換: 読み (かな) を、前の文に合わせて漢字かな交じりにする。
pub fn convert_prompt(left: &str, reading: &str) -> (String, String) {
    (
        "日本語入力の変換をする。与えられた読み（ひらがな）を、前の文の流れに合う自然な漢字かな交じり文にしてください。読みにない語を足したり削ったりしないでください。変換した文だけを返してください。".into(),
        format!("前の文: {left}\n読み: {reading}"),
    )
}


#[allow(dead_code)]
fn _h(_: HSTRING) {}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore]
    fn live_go_endpoint() {
        let c = Conf { key: "sk-invalid-test".into(), model: GO_MODEL.into(), effort: String::new(), endpoint: GO_ENDPOINT.into() };
        let r = ask_blocking(&c, "短く返事", "テスト");
        println!("GO RESULT {r:?}");
        let body = format!("{{\"model\":\"{GO_MODEL}\",\"messages\":[{{\"role\":\"user\",\"content\":\"hi\"}}]}}");
        println!("GO RAW {:?}", post(GO_ENDPOINT, "sk-invalid-test", &body, &format!("x-opencode-session: {}\r\n", session_id())));
    }

    #[test]
    fn parses_content() {
        let b = r#"{"id":"x","choices":[{"index":0,"message":{"role":"assistant","content":"今日は\n晴れ \"です\" 😀"}}]}"#;
        assert_eq!(content_of(b).unwrap(), "今日は\n晴れ \"です\" 😀");
        assert_eq!(json_str("a\"b\n"), "\"a\\\"b\\n\"");
    }
}

/// このIMEを読み込んでいる間1つのID (OpenCode Goのx-opencode-session)。
fn session_id() -> &'static str {
    static ID: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    ID.get_or_init(|| {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        format!("tuinazookey-{:x}-{:x}", std::process::id(), t)
    })
}
