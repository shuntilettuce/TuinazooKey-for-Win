//! Tuinazookey for Windows: TSFのテキストサービス (日本語入力) のDLL。
//!
//! 変換エンジン (shuntelligence Open v2) をこのDLLの中で動かす。ほかのIMEやサーバーには頼らない。

#![allow(clippy::missing_safety_doc)]

mod attrs;
mod candwin;
mod caretpos;
mod langbar;
mod panel;
mod emojipick;
mod prefs;
mod ui;
mod modeind;
mod sound;
mod appopen;
mod dictpack;
mod service;
mod shared;
mod toast;
mod tools;

// TuinazooKeyの道具 (別のウィンドウ)
mod canvas;
mod ai;
mod aipanel;
mod charinfo;
mod updatedlg;
mod commands;
mod dictui;
mod rankui;
mod textdef;
mod debugwin;
mod tableui;
mod maki;
mod makiremote;
mod smoke;
mod notes;
mod kakizome;
mod clips;
mod clipwin;
mod pomodoro;
mod postal;
mod textproc;
mod recognize;
mod settings;
mod tips;
mod toranomaki;
mod hearing;
mod host;
mod ipc;
mod keyspec;
mod session;
mod update;

/// 常駐の本体 (tuinazookey-host.exe) の入口。
pub fn host_main() -> ! {
    if std::env::args().any(|a| a == "--prefs") {
        host::run_prefs()
    }
    host::run()
}

use std::ffi::c_void;
use std::sync::atomic::{AtomicIsize, Ordering};
use windows::core::{implement, Interface, GUID, HRESULT, PCWSTR, Result};
use windows::Win32::Foundation::{BOOL, CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, HMODULE, S_OK, TRUE};
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Input::KeyboardAndMouse::HKL;
use windows::Win32::UI::TextServices::*;

pub const CLSID_TZK: GUID = GUID::from_u128(0xB3B0E2B4_6C2A_4B2E_9C6E_2B0F2E4D7A11);
pub const GUID_PROFILE: GUID = GUID::from_u128(0x9E3A2F11_7C4B_4D2A_8E61_5D0B3C7A9F22);
pub(crate) const CLSID_STR: &str = "{B3B0E2B4-6C2A-4B2E-9C6E-2B0F2E4D7A11}";
const LANGID_JA: u16 = 0x0411;
const NAME: &str = "Tuinazookey";

static DLL: AtomicIsize = AtomicIsize::new(0);

#[no_mangle]
pub extern "system" fn DllMain(inst: HMODULE, reason: u32, _reserved: *mut c_void) -> BOOL {
    if reason == 1 {
        DLL.store(inst.0 as isize, Ordering::Relaxed);
    }
    TRUE
}

/// このDLL。本体 (exe) の中で動いている時は exe 自身 (アイコンなどのリソースを同じに引ける)。
pub fn dll_module() -> HMODULE {
    let h = DLL.load(Ordering::Relaxed);
    if h != 0 {
        return HMODULE(h as *mut c_void);
    }
    unsafe { windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap_or_default() }
}

pub fn dll_path() -> String {
    let mut buf = [0u16; 1024];
    unsafe {
        let n = windows::Win32::System::LibraryLoader::GetModuleFileNameW(HMODULE(DLL.load(Ordering::Relaxed) as *mut c_void), &mut buf);
        String::from_utf16_lossy(&buf[..n as usize])
    }
}

/// 手書きの字形データ (recognize.rs) がDLLの場所を知るのに使う。
pub(crate) fn dll_path_public() -> String {
    dll_path()
}

/// 古いモジュールのための記録 (TZK_DEBUGがある時だけ書く)。
pub(crate) fn diag(msg: &str) {
    shared::log(msg);
}


/// 道具のウィンドウから、いまフォーカスのある文書に字を入れる。TSFの編集で入れ、できない時だけキー入力として送る。
pub(crate) fn insert_text(text: &str) {
    if service::insert_at_selection(text) {
        return;
    }
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    let mut inputs = Vec::new();
    for u in text.encode_utf16() {
        for up in [false, true] {
            inputs.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(0),
                        wScan: u,
                        dwFlags: if up { KEYEVENTF_UNICODE | KEYEVENTF_KEYUP } else { KEYEVENTF_UNICODE },
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            });
        }
    }
    unsafe {
        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

// ------------------------------------------------------------------ COM

#[implement(IClassFactory)]
struct Factory;

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(&self, outer: Option<&windows::core::IUnknown>, riid: *const GUID, ppv: *mut *mut c_void) -> Result<()> {
        if outer.is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let svc: windows::core::IUnknown = service::TextService::new().into();
        unsafe { svc.query(riid, ppv).ok() }
    }
    fn LockServer(&self, _lock: BOOL) -> Result<()> {
        Ok(())
    }
}

#[no_mangle]
pub unsafe extern "system" fn DllGetClassObject(rclsid: *const GUID, riid: *const GUID, ppv: *mut *mut c_void) -> HRESULT {
    if ppv.is_null() || rclsid.is_null() || *rclsid != CLSID_TZK {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    let f: IClassFactory = Factory.into();
    f.query(riid, ppv)
}

#[no_mangle]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    // ウィンドウやスレッドを持つので、プロセスが終わるまで外さない
    windows::Win32::Foundation::S_FALSE
}

// ------------------------------------------------------------------ 登録

fn wz(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

unsafe fn reg_set(root: HKEY, path: &str, name: Option<&str>, value: &str) -> bool {
    let mut key = HKEY::default();
    let p = wz(path);
    if RegCreateKeyExW(root, PCWSTR(p.as_ptr()), 0, None, REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut key, None).is_err() {
        return false;
    }
    let v = wz(value);
    let n = name.map(wz);
    let bytes = std::slice::from_raw_parts(v.as_ptr() as *const u8, v.len() * 2);
    let ok = RegSetValueExW(key, n.as_ref().map(|n| PCWSTR(n.as_ptr())).unwrap_or(PCWSTR::null()), 0, REG_SZ, Some(bytes)).is_ok();
    let _ = RegCloseKey(key);
    ok
}

const CATEGORIES: [GUID; 6] = [
    GUID_TFCAT_TIP_KEYBOARD,
    GUID_TFCAT_DISPLAYATTRIBUTEPROVIDER,
    GUID_TFCAT_TIPCAP_INPUTMODECOMPARTMENT,
    GUID_TFCAT_TIPCAP_IMMERSIVESUPPORT,
    GUID_TFCAT_TIPCAP_SYSTRAYSUPPORT,
    GUID_TFCAT_TIPCAP_COMLESS,
];

unsafe fn register() -> Result<()> {
    let path = dll_path();
    // ARMのPCではつなぐDLLから呼ばれるが、ここで分かるのはつながった先の自分の場所なので、つなぐDLLの場所を引き直す
    let com = match std::path::Path::new(&path).parent() {
        Some(d) if cfg!(target_pointer_width = "64") => tzk_install::dll64_in(d).display().to_string(),
        _ => path.clone(),
    };
    let base = format!("SOFTWARE\\Classes\\CLSID\\{CLSID_STR}");
    if !reg_set(HKEY_LOCAL_MACHINE, &base, None, NAME)
        || !reg_set(HKEY_LOCAL_MACHINE, &format!("{base}\\InprocServer32"), None, &com)
        || !reg_set(HKEY_LOCAL_MACHINE, &format!("{base}\\InprocServer32"), Some("ThreadingModel"), "Apartment")
    {
        return Err(E_FAIL.into());
    }
    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    let pm: ITfInputProcessorProfileMgr = CoCreateInstance(&CLSID_TF_InputProcessorProfiles, None, CLSCTX_INPROC_SERVER)?;
    let desc: Vec<u16> = NAME.encode_utf16().collect();
    let icon: Vec<u16> = path.encode_utf16().collect();
    pm.RegisterProfile(&CLSID_TZK, LANGID_JA, &GUID_PROFILE, &desc, &icon, 0, HKL::default(), 0, TRUE, 0)?;
    let cm: ITfCategoryMgr = CoCreateInstance(&CLSID_TF_CategoryMgr, None, CLSCTX_INPROC_SERVER)?;
    for c in CATEGORIES {
        let _ = cm.RegisterCategory(&CLSID_TZK, &c, &CLSID_TZK);
    }
    // 古い版が登録した、実装していない分類を消す
    let _ = cm.UnregisterCategory(&CLSID_TZK, &GUID_TFCAT_TIPCAP_UIELEMENTENABLED, &CLSID_TZK);
    Ok(())
}

unsafe fn unregister() -> Result<()> {
    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    if let Ok(pm) = CoCreateInstance::<_, ITfInputProcessorProfileMgr>(&CLSID_TF_InputProcessorProfiles, None, CLSCTX_INPROC_SERVER) {
        let _ = pm.UnregisterProfile(&CLSID_TZK, LANGID_JA, &GUID_PROFILE, 0);
    }
    if let Ok(cm) = CoCreateInstance::<_, ITfCategoryMgr>(&CLSID_TF_CategoryMgr, None, CLSCTX_INPROC_SERVER) {
        for c in CATEGORIES {
            let _ = cm.UnregisterCategory(&CLSID_TZK, &c, &CLSID_TZK);
        }
    }
    let p = wz(&format!("SOFTWARE\\Classes\\CLSID\\{CLSID_STR}"));
    let _ = RegDeleteTreeW(HKEY_LOCAL_MACHINE, PCWSTR(p.as_ptr()));
    Ok(())
}

#[no_mangle]
pub extern "system" fn DllRegisterServer() -> HRESULT {
    match unsafe { register() } {
        Ok(()) => S_OK,
        Err(e) => e.code(),
    }
}

#[no_mangle]
pub extern "system" fn DllUnregisterServer() -> HRESULT {
    match unsafe { unregister() } {
        Ok(()) => S_OK,
        Err(e) => e.code(),
    }
}

/// 試験用: キーを渡す (service::test_key)。
#[no_mangle]
pub extern "system" fn TzkTestKey(vk: u32, lparam: isize) -> i32 {
    service::test_key(vk, lparam)
}

/// 試験用: OnKeyDown だけを渡す (TestKeyDown が来ないキーの再現)。
#[no_mangle]
pub extern "system" fn TzkTestKeyDownOnly(vk: u32, lparam: isize) -> i32 {
    service::test_key_down_only(vk, lparam)
}

/// このDLLの版。更新のときに、新しいDLLが本当に読めるかを確かめるために使う。
#[no_mangle]
pub extern "system" fn TzkVersionString(out: *mut u16, cap: i32) -> i32 {
    if out.is_null() || cap <= 0 {
        return 0;
    }
    let v: Vec<u16> = env!("CARGO_PKG_VERSION").encode_utf16().collect();
    let n = v.len().min(cap as usize);
    unsafe {
        std::ptr::copy_nonoverlapping(v.as_ptr(), out, n);
    }
    n as i32
}

/// 試験用: 道具のウィンドウのクラス名。
fn win_class(name: &str) -> Option<windows::core::PCWSTR> {
    use windows::core::w;
    Some(match name {
        "cand" => w!("TuinazookeyCandidates"),
        "maki" => w!("TzkMakiWindow"),
        "tora" => w!("TuinazookeyToranomaki"),
        "hand" => w!("TuinazookeyHand"),
        "emoji" => w!("TuinazookeyEmojiPicker"),
        "textproc" => w!("TuinazookeyTextProc"),
        "aipanel" => w!("TuinazookeyAiPanel"),
        "notes" => w!("TzkNotesWindow"),
        "dict" => w!("TzkDictWindow"),
        "table" => w!("TzkTableWindow"),
        "rank" => w!("TzkRankWindow"),
        "textdef" => w!("TzkTextDefWindow"),
        "prefs" => w!("TuinazookeyPrefs"),
        "charinfo" => w!("TuinazookeyCharInfo"),
        "kakizome" => w!("TzkKakizomeWindow"),
        "clip" => clipwin::CLASS,
        _ => return None,
    })
}

/// 試験用: 設定を書く (key・valueは0で終わるUTF-16)。プリセットの名前をkey = "preset!" で渡すと、そのプリセットを当てる。
#[no_mangle]
pub unsafe extern "system" fn TzkTestSetting(key: *const u16, value: *const u16) {
    let k = windows::core::PCWSTR(key).to_string().unwrap_or_default();
    let v = windows::core::PCWSTR(value).to_string().unwrap_or_default();
    if k == "preset!" {
        if let Some(p) = tzk_core::preset::find(&v) {
            shared::apply_preset(p);
        }
    } else if k == "tool!" {
        // 道具のウィンドウを試す: 「名前 引数…」
        let mut it = v.split_whitespace();
        let name = it.next().unwrap_or("");
        let rest: Vec<&str> = it.collect();
        let num = |i: usize| rest.get(i).and_then(|s| s.parse::<usize>().ok()).unwrap_or(0);
        match name {
            "pomo" => pomodoro::toggle(),
            "pomo-press" => pomodoro::test_press(num(0)),
            "pomo-alert" => pomodoro::alert(&rest.join(" ")),
            "textproc" => textproc::test_press(num(0), num(1)),
            "tablesave" => tableui::test_add_save(rest.first().copied().unwrap_or("qq"), rest.get(1).copied().unwrap_or("く")),
            "aitest" => ai::test_connection(|r| crate::diag(&format!("AITEST {r:?}"))),
            "voice" => crate::diag(&format!("VOICE {}", service::voice::test_state())),
            "killhost" => service::test_kill_host(),
            "localengine" => crate::diag(&format!("LOCALENGINE {}", service::test_local_engine())),
            "aipick" => {
                aipanel::open(aipanel::Mode::Paraphrase, "テスト");
                aipanel::test_pick(&["言い換えた文", "別の文"], num(0));
            }
            "tora" => toranomaki::toggle(),
            "tora-item" => toranomaki::test_item(num(0)),
            "hand-stroke" => {
                // 「x,y x,y …」の折れ線を1画として描く
                let pts: Vec<(f32, f32)> = rest
                    .iter()
                    .filter_map(|p| p.split_once(',').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))))
                    .collect();
                canvas::test_stroke(&pts);
            }
            "hand-pick" => canvas::test_pick(num(0)),
            "kakizome" => kakizome::test(rest.first().copied().unwrap_or(""), &rest[rest.len().min(1)..].join(" ")),
            "clip" => clipwin::test(rest.first().copied().unwrap_or(""), &rest[rest.len().min(1)..].join(" ")),
            "notes" => notes::test_set(&rest.join(" ").replace("\\\\n", "\\r\\n")),
            "charcode" => charinfo::test_show(rest.join(" ")),
            "update-demo" => updatedlg::demo(),
            "prefs" => settings::toggle(),
            "dict-add" => dictui::test_add(rest.first().copied().unwrap_or(""), rest.get(1).copied().unwrap_or(""), num(2)),
            "dict-filter" => dictui::test_filter(rest.first().copied().unwrap_or("")),
            "dict-manage" => dictui::test_manage(),
            "dict" => dictui::toggle(),
            "rank-add" => rankui::test_add(rest.first().copied().unwrap_or(""), rest.get(1).copied().unwrap_or("")),
            "textdef-add" => textdef::test_add(num(0), rest.get(1).copied().unwrap_or(""), rest.get(2).copied().unwrap_or(""), num(3)),
            "maki" => maki::test_expand(num(0) == 1),
            "maki-fix" => maki::test_fix(),
            "maki-anim" => maki::test_animate(num(0) == 1),
            "maki-toggle" => maki::toggle(),
            "smoke" => smoke::test_puff(num(0) as i32, num(1) as i32),
            "maki-tool" => maki::test_tool(num(0)),
            "click" => {
                // 「ウィンドウの名前x y」: そのウィンドウに実際のマウスの押しを送る
                if let Some(class) = win_class(rest.first().copied().unwrap_or("")) {
                    let fx = rest.get(1).and_then(|s| s.parse::<f32>().ok()).unwrap_or(0.0);
                    let fy = rest.get(2).and_then(|s| s.parse::<f32>().ok()).unwrap_or(0.0);
                    ui::test_click_class(class, fx, fy);
                }
            }
            "close" => {
                // 「ウィンドウの名前」: 題名の ✕ を押したのと同じ (WM_CLOSE)
                if let Some(class) = win_class(rest.first().copied().unwrap_or("")) {
                    ui::test_close_class(class);
                }
            }
            "leave" => {
                if let Some(class) = win_class(rest.first().copied().unwrap_or("")) {
                    ui::test_leave_class(class);
                }
            }
            "vis" => {
                let name = rest.first().copied().unwrap_or("");
                if let Some(class) = win_class(name) {
                    crate::diag(&format!("VIS {name}={}", ui::test_visible_class(class)));
                }
            }
            "maki-click" => {
                let fx = rest.first().and_then(|s| s.parse::<f32>().ok()).unwrap_or(0.0);
                let fy = rest.get(1).and_then(|s| s.parse::<f32>().ok()).unwrap_or(0.0);
                maki::test_click(fx, fy);
            }
            "cmd" => {
                // 入力モードのメニューと同じ命令を動かす (試験用)
                let name = rest.join(" ");
                crate::commands::run(&name);
            }
            "maki-notify" => maki::notify(&rest.join(" ")),
            "mode" => modeind::show(num(0) == 1, None),
            _ => {}
        }
    } else if k == "prefs!" {
        if let Some(v) = v.trim().strip_prefix("scroll ") {
            if let Ok(y) = v.parse::<f32>() {
                prefs::test_scroll(y);
            }
            return;
        }
        // 「分類」なら開いてその分類へ、「分類,行,番号」ならその部品を押す
        let n: Vec<i32> = v.split(',').filter_map(|s| s.trim().parse().ok()).collect();
        match n.as_slice() {
            [s] => prefs::test_act(*s as usize, usize::MAX, 0),
            [s, r, k] => prefs::test_act(*s as usize, *r as usize, *k),
            _ => {}
        }
    } else if k == "cand!" {
        if let Ok(i) = v.trim().parse::<usize>() {
            candwin::test_pick(i);
        }
    } else if k == "picker!" {
        let mut it = v.split(',').filter_map(|s| s.trim().parse::<usize>().ok());
        if let (Some(t), Some(i)) = (it.next(), it.next()) {
            emojipick::test_click(t, i);
        }
    } else if k == "pickitem!" {
        emojipick::test_item(v.trim().parse().unwrap_or(0));
    } else if k == "table!" {
        langbar::choose_table(&v);
    } else {
        settings::set(&k, &v);
    }
}

/// 試験用: このスレッドでTSFを動かし、Tuinazookeyを選ぶ (試験のアプリから呼ぶ)。
#[no_mangle]
pub extern "system" fn TzkActivateOnCurrentThread() -> i32 {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let Ok(pm) = CoCreateInstance::<_, ITfInputProcessorProfileMgr>(&CLSID_TF_InputProcessorProfiles, None, CLSCTX_INPROC_SERVER) else {
            return 1;
        };
        match pm.ActivateProfile(TF_PROFILETYPE_INPUTPROCESSOR, LANGID_JA, &CLSID_TZK, &GUID_PROFILE, HKL::default(), TF_IPPMF_FORPROCESS | TF_IPPMF_DONTCARECURRENTINPUTLANGUAGE) {
            Ok(()) => 0,
            Err(e) => e.code().0,
        }
    }
}


/// panicの場所と中身を記録に書く (FFIの境で止まると、何も残らずにアプリごと落ちるため)。
pub(crate) fn install_panic_log() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            shared::log(&format!("PANIC {info}"));
            prev(info);
        }));
    });
}






