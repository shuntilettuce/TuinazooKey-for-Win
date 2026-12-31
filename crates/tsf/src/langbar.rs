//! タスクバーの入力モードのボタン (「つ」/「T」)。Mac版と同じく、クリックで道具と設定のメニューを出す。

use std::cell::RefCell;
use windows::core::{implement, AsImpl, ComObject, Interface, Result, BSTR, GUID};
use windows::Win32::Foundation::{BOOL, E_INVALIDARG, POINT, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::TextServices::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::service::TextService;

#[implement(ITfLangBarItemButton, ITfSource)]
pub struct LangBar {
    svc: ComObject<TextService>,
    sink: RefCell<Option<ITfLangBarItemSink>>,
}

impl LangBar {
    pub fn create(svc: ComObject<TextService>) -> ITfLangBarItemButton {
        LangBar { svc, sink: RefCell::new(None) }.into()
    }
}

pub fn refresh(lb: &ITfLangBarItemButton) {
    unsafe {
        let me: &LangBar = lb.as_impl();
        if let Some(s) = me.sink.borrow().as_ref() {
            let _ = s.OnUpdate(TF_LBI_ICON | TF_LBI_TEXT | TF_LBI_TOOLTIP | TF_LBI_STATUS);
        }
    }
}

fn copy_desc(dst: &mut [u16; 32], s: &str) {
    for (i, u) in s.encode_utf16().take(31).enumerate() {
        dst[i] = u;
    }
}

impl ITfLangBarItem_Impl for LangBar_Impl {
    fn GetInfo(&self, pinfo: *mut TF_LANGBARITEMINFO) -> Result<()> {
        if pinfo.is_null() {
            return Err(E_INVALIDARG.into());
        }
        let mut info = TF_LANGBARITEMINFO {
            clsidService: crate::CLSID_TZK,
            guidItem: GUID_LBI_INPUTMODE,
            // Mac版と同じく、クリックでメニューを出す (入切はメニューの先頭と、半角/全角などのキー)
            // Windows 11のタスクバーはBTN_MENUのメニューを出さないので、ボタンにして自前でメニューを出す
            dwStyle: TF_LBI_STYLE_BTN_BUTTON | TF_LBI_STYLE_SHOWNINTRAY,
            ulSort: 0,
            szDescription: [0; 32],
        };
        copy_desc(&mut info.szDescription, "TuinazooKey入力モード");
        unsafe { *pinfo = info };
        Ok(())
    }
    fn GetStatus(&self) -> Result<u32> {
        Ok(0)
    }
    fn Show(&self, _f: BOOL) -> Result<()> {
        Ok(())
    }
    fn GetTooltipString(&self) -> Result<BSTR> {
        Ok(BSTR::from(if self.svc.open_state() { "日本語入力（クリックでメニュー）" } else { "英数（クリックでメニュー）" }))
    }
}

const M_OPEN: u32 = 1;
const M_EN: u32 = 2;
const M_LIVE: u32 = 30;
/// commandsの項目 (CMDSの順)
const M_CMD: u32 = 100;

/// メニューから動かす項目の名前 (番号はこの並び)
const CMDS: &[&str] = &[
    "学習", "いい感じ変換", "単語登録", "再変換", "シソーラス", "英語変換", "TEXT加工", "言い換え", "加工を戻す", "文字数", "絵文字", "手書き", "虎の巻", "続きを書く",
    "付箋", "付箋に送る", "付箋へ移動", "巻物", "巻物の位置", "巻物の効果音", "巻物の中央", "巻物を消さない", "ポモドーロ", "ポモドーロ停止", "設定", "GitHub", "道具の一覧", "次の単語へ", "前の単語へ", "次の単語まで選択", "前の単語まで選択", "入門パックの一覧",
    "音声入力", "音声入力の履歴", "書き初め", crate::clipwin::NAME,
];

fn cmd_index(name: &str) -> u32 {
    CMDS.iter().position(|n| *n == name).unwrap_or(0) as u32
}

/// Mac版の入力メニューの並び: (名前, 文字 (空なら状態で変わる), ショートカット)
const MENU: &[&[(&str, &str, &str)]] = &[
    &[
        ("道具の一覧", "道具の一覧", ""),
        ("次の単語へ", "次の単語・文節へ移動", "Ctrl+→"),
        ("前の単語へ", "前の単語・文節へ移動", "Ctrl+←"),
        ("次の単語まで選択", "次の単語・文節まで選択", "Ctrl+Shift+→"),
        ("前の単語まで選択", "前の単語・文節まで選択", "Ctrl+Shift+←"),
        ("音声入力", "音声入力（未確定文）開始／終了", "Ctrl+Shift+8"),
        ("音声入力の履歴", "音声入力の履歴（直前）を未確定文へ戻す", ""),
        ("再変換", "再変換", "Ctrl+Shift+R"),
        ("シソーラス", "シソーラス変換", "Ctrl+Shift+A"),
        ("英語変換", "英語変換", "Ctrl+Shift+E"),
        ("TEXT加工", "テキスト加工", "Ctrl+Shift+J"),
        ("言い換え", "言い換え案を出す", "Ctrl+Shift+5"),
        ("加工を戻す", "テキスト加工を元に戻す", "Ctrl+Shift+U"),
        ("文字数", "文字数を数える", "Ctrl+Shift+L"),
        ("絵文字", "絵文字ピッカー", "Ctrl+Shift+C"),
        ("手書き", "手書き検索", "Ctrl+Shift+W"),
        ("虎の巻", "とらのまき", "Ctrl+Shift+X"),
        ("続きを書く", "続きを書く", "Ctrl+Alt+Shift+5"),
    ],
    &[("付箋", "付箋", "Ctrl+Shift+Q"), ("付箋に送る", "選択テキストを付箋に送る", "Ctrl+Shift+9"), ("付箋へ移動", "選択テキストを付箋へ移動", "Ctrl+Shift+0")],
    &[(crate::clipwin::NAME, crate::clipwin::NAME, "")],
    &[("書き初め", "🌅 書き初めをする 🎍", "")],
    &[
        ("巻物", "巻物：表示を切り替える", "Ctrl+Shift+T"),
        ("巻物の位置", "巻物：位置をデフォルトに戻す", "Ctrl+Shift+1"),
        ("巻物の効果音", "", "Ctrl+Shift+4"),
        ("巻物の中央", "", ""),
        ("巻物を消さない", "", ""),
        ("ポモドーロ", "", "Ctrl+Shift+2"),
        ("ポモドーロ停止", "ポモドーロ：停止", "Ctrl+Shift+3"),
    ],
];

/// メニューに並べる入力の表 (設定の値)。
pub fn table_choices() -> Vec<String> {
    // Mac版のメニューと同じ並び
    let order = ["standard", "tuinazik", "kana_jis", "kana_us", "azik", "custom", "act", "mozc", "msime", "atok", "kawasemi", "egbridge", "vje", "kotoeri", "mac"];
    let have: Vec<String> = crate::shared::bundled_tables().iter().map(|(n, _)| n.clone()).collect();
    let mut v: Vec<String> = order.iter().filter(|n| matches!(**n, "standard" | "kana_jis" | "kana_us" | "custom") || have.iter().any(|h| h == *n)).map(|s| s.to_string()).collect();
    v.extend(have.into_iter().filter(|h| !order.contains(&h.as_str())));
    v
}

/// 入力の表を選ぶ (かな入力もここで)。
pub fn choose_table(name: &str) {
    use crate::settings::set;
    match name {
        "kana_jis" => set("kana_input", "jis"),
        "kana_us" => set("kana_input", "us"),
        n => {
            set("kana_input", "");
            set("input_table", n);
            // ACTはDvorakの表なので、読み替えも合わせる
            set("dvorak", if n == "act" { "1" } else { "0" });
        }
    }
}

fn add(menu: &ITfMenu, id: u32, flags: u32, text: &str) -> Option<ITfMenu> {
    let t: Vec<u16> = text.encode_utf16().collect();
    let mut sub: Option<ITfMenu> = None;
    unsafe {
        let _ = menu.AddMenuItem(id, flags, HBITMAP::default(), HBITMAP::default(), &t, &mut sub);
    }
    sub
}

fn check(on: bool) -> u32 {
    if on {
        TF_LBMENUF_CHECKED
    } else {
        0
    }
}

impl ITfLangBarItemButton_Impl for LangBar_Impl {
    fn OnClick(&self, click: TfLBIClick, _pt: &POINT, _area: *const RECT) -> Result<()> {
        crate::diag(&format!("langbar OnClick {}", click.0));
        // 左クリックは英数とかなの切り替え (WindowsのIMEと同じ)。右クリックで入力メニュー
        if click == TF_LBI_CLK_LEFT {
            self.svc.toggle_open();
            return Ok(());
        }
        let items = items(&self.svc);
        if let Some(id) = popup(&items) {
            let _ = self.OnMenuSelect(id);
        }
        Ok(())
    }

    fn InitMenu(&self, pmenu: Option<&ITfMenu>) -> Result<()> {
        crate::diag("langbar InitMenu");
        let Some(m) = pmenu else { return Ok(()) };
        for (id, flags, text) in items(&self.svc) {
            add(m, id, flags, &text);
        }
        Ok(())
    }

    fn OnMenuSelect(&self, wid: u32) -> Result<()> {
        use crate::settings::{bool_of, set};
        match wid {
            M_OPEN => {
                if !self.svc.open_state() {
                    self.svc.toggle_open();
                }
            }
            M_EN => {
                if self.svc.open_state() {
                    self.svc.toggle_open();
                }
            }
            M_LIVE => set("live", if bool_of("live", true) { "0" } else { "1" }),
            x if (M_CMD..M_CMD + CMDS.len() as u32).contains(&x) => crate::commands::run(CMDS[(x - M_CMD) as usize]),
            _ => {}
        }
        Ok(())
    }

    fn GetIcon(&self) -> Result<HICON> {
        Ok(icon(self.svc.open_state()))
    }

    fn GetText(&self) -> Result<BSTR> {
        Ok(BSTR::from(if self.svc.open_state() { "あ" } else { "A" }))
    }
}

impl ITfSource_Impl for LangBar_Impl {
    fn AdviseSink(&self, riid: *const GUID, punk: Option<&windows::core::IUnknown>) -> Result<u32> {
        if unsafe { *riid } != ITfLangBarItemSink::IID {
            return Err(windows::core::HRESULT(0x80040202u32 as i32).into());
        }
        let s: ITfLangBarItemSink = punk.ok_or(windows::core::Error::from(E_INVALIDARG))?.cast()?;
        *self.sink.borrow_mut() = Some(s);
        Ok(1)
    }
    fn UnadviseSink(&self, _cookie: u32) -> Result<()> {
        *self.sink.borrow_mut() = None;
        Ok(())
    }
}

/// 入力モードのアイコン (DLLのリソース: 5 = 朱の「つ」、3 = 藍、4 = 墨、2 = 英字の「T」。1はアプリの枡)。呼んだ側が破棄する。
pub fn icon(open: bool) -> HICON {
    let id: u16 = if !open {
        2
    } else {
        match crate::settings::int_of("maki_theme", 0) {
            1 => 3,
            2 => 4,
            _ => 5,
        }
    };
    unsafe {
        let size = GetSystemMetrics(SM_CXSMICON).max(16);
        let h = LoadImageW(crate::dll_module(), windows::core::PCWSTR(id as usize as *const u16), IMAGE_ICON, size, size, LR_DEFAULTCOLOR);
        h.map(|h| HICON(h.0)).unwrap_or_default()
    }
}

/// 入力メニューの項目 (id, TF_LBMENUF_*, 字)。
fn items(svc: &TextService) -> Vec<(u32, u32, String)> {
    let mut out: Vec<(u32, u32, String)> = Vec::new();
    {
        let m = &mut out;
        let add = |m: &mut Vec<(u32, u32, String)>, id: u32, flags: u32, text: &str| m.push((id, flags, text.to_string()));
        use crate::settings::bool_of;
        // Mac版の入力メニューと同じ並び。右にMac版と同じショートカットを書く
        add(m, M_EN, check(!svc.open_state()), "英数");
        add(m, M_OPEN, check(svc.open_state()), "TuinazooKey（日本語）");
        add(m, 0, TF_LBMENUF_SEPARATOR, "");
        add(m, 0, TF_LBMENUF_GRAYED, "TuinazooKey");
        add(m, M_LIVE, check(bool_of("live", true)), "ライブ変換");
        add(m, M_CMD + cmd_index("学習"), 0, &crate::commands::label("学習"));
        let key = crate::ai::shortcut();
        if crate::ai::enabled() {
            add(m, M_CMD + cmd_index("いい感じ変換"), 0, &format!("いい感じ変換\t{key}"));
        } else {
            add(m, M_CMD + cmd_index("いい感じ変換"), TF_LBMENUF_GRAYED, &format!("いい感じ変換（無効/バックエンドなし）\t{key}"));
        }
        add(m, M_CMD + cmd_index("単語登録"), 0, "単語登録…\tCtrl+Shift+F5");
        for group in MENU {
            // 書き初めは、設定で出さないようにできる
            if group[0].0 == "書き初め" && !bool_of("kakizome_menu", true) {
                continue;
            }
            add(m, 0, TF_LBMENUF_SEPARATOR, "");
            for (name, text, key) in group.iter() {
                let label = if text.is_empty() { crate::commands::label(name) } else { text.to_string() };
                // 履歴のキーは設定で変わり、履歴を残している間だけ効く
                let key = if *name == crate::clipwin::NAME && crate::clips::on() { crate::clips::key() } else { key.to_string() };
                let s = if key.is_empty() { label } else { format!("{label}\t{key}") };
                add(m, M_CMD + cmd_index(name), 0, &s);
            }
        }
        add(m, 0, TF_LBMENUF_SEPARATOR, "");
        add(m, M_CMD + cmd_index("設定"), 0, "設定…\tCtrl+Shift+S");
        add(m, M_CMD + cmd_index("入門パックの一覧"), 0, "TUINAZIK入門パック 変換リスト一覧…");
        add(m, M_CMD + cmd_index("GitHub"), 0, "View on GitHub…");
    }
    out
}

/// 入力メニューをマウスの所に出し、選んだ項目のidを返す。
fn popup(items: &[(u32, u32, String)]) -> Option<u32> {
    use windows::core::HSTRING;
    unsafe {
        // メニューの持ち主にする見えないウィンドウ (前に出さないと、外を押してもメニューが閉じない)
        let owner = owner_window()?;
        let m = CreatePopupMenu().ok()?;
        for (id, flags, text) in items {
            if flags & TF_LBMENUF_SEPARATOR != 0 {
                let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
                continue;
            }
            let mut f = MF_STRING;
            if flags & TF_LBMENUF_CHECKED != 0 {
                f |= MF_CHECKED;
            }
            if flags & TF_LBMENUF_GRAYED != 0 || *id == 0 {
                f |= MF_GRAYED;
            }
            let _ = AppendMenuW(m, f, *id as usize, &HSTRING::from(text.as_str()));
        }
        let pt = crate::ui::cursor();
        let prev = GetForegroundWindow();
        let _ = SetForegroundWindow(owner);
        let got = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | TPM_RIGHTALIGN | TPM_NONOTIFY, pt.x, pt.y, 0, owner, None);
        crate::diag(&format!("langbar popup got={} owner={:?}", got.0, owner.0));
        let _ = PostMessageW(owner, WM_NULL, windows::Win32::Foundation::WPARAM(0), windows::Win32::Foundation::LPARAM(0));
        let _ = DestroyMenu(m);
        if !prev.is_invalid() {
            let _ = SetForegroundWindow(prev);
        }
        (got.0 > 0).then_some(got.0 as u32)
    }
}

fn owner_window() -> Option<windows::Win32::Foundation::HWND> {
    use windows::core::w;
    thread_local! {
        static OWNER: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
    }
    let h = OWNER.with(|o| o.get());
    if h != 0 {
        return Some(windows::Win32::Foundation::HWND(h as _));
    }
    unsafe extern "system" fn owner_proc(h: windows::Win32::Foundation::HWND, m: u32, w: windows::Win32::Foundation::WPARAM, l: windows::Win32::Foundation::LPARAM) -> windows::Win32::Foundation::LRESULT {
        DefWindowProcW(h, m, w, l)
    }
    crate::ui::register(w!("TuinazookeyMenuOwner"), Some(owner_proc), false);
    let hwnd = unsafe {
        CreateWindowExW(WS_EX_TOOLWINDOW, w!("TuinazookeyMenuOwner"), w!(""), WS_POPUP, 0, 0, 0, 0, None, None, windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap_or_default(), None)
            .map_err(|e| crate::diag(&format!("langbar owner window: {e}")))
            .ok()?
    };
    OWNER.with(|o| o.set(hwnd.0 as isize));
    Some(hwnd)
}
