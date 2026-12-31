//! クリップボードの履歴: コピーされた文・画像・ファイルを、常駐の本体が利用者フォルダのclipsに残す。
//!
//! shunti IMEの履歴 (clip_app.cpp) と同じ動き。並びと上限はcoreのclips.rs、URLの書き換えの規則はcliprules.rs、
//! 一覧のウィンドウはclipwin.rs。
//! 残すのは設定をオンにした時だけ。コピーした側が「履歴に入れない」印を付けた物 (パスワード管理ソフトなど) は残さない。
//! 試験では、使っている人のクリップボードを読み書きしない (TZK_TEST_CLIPを付けた時だけ触る)。

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tzk_core::cliprules;
use tzk_core::clips::{self, Clip, Kind, Store};
use windows::core::{w, Interface, Result, GUID, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::{CF_DIB, CF_HDROP, CF_UNICODETEXT};
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const KEY_DEFAULT: &str = "Ctrl+Shift+6";
/// 小さな絵の大きさ (縦と横の長い方)
const THUMB: u32 = 192;
/// 見本の絵の大きさ (縦と横の長い方)
const PREVIEW: u32 = 900;

/// 設定「コピーした物の履歴を残す」。
pub fn on() -> bool {
    crate::settings::bool_of("clip_history", false)
}

/// 設定「コピーしたURLを書き換える」。
pub fn rewriting() -> bool {
    crate::settings::bool_of("clip_rewrite", false)
}

/// コピーを見張るか (履歴か書き換えのどちらかがオン)。
pub fn watching() -> bool {
    on() || rewriting()
}

/// 履歴を開くキー (設定の表し方)。
pub fn key() -> String {
    crate::settings::get("clip_key").filter(|s| crate::keyspec::parse_shortcut(s).is_some()).unwrap_or_else(|| KEY_DEFAULT.into())
}

/// 履歴を開くキーを押したか。履歴を残していない間は、キーをアプリに渡す。
pub fn key_hit(vk: u32, ctrl: bool, alt: bool, shift: bool) -> bool {
    (ctrl || alt || vk >= 0x70) && on() && crate::keyspec::shortcut_matches(&key(), vk, ctrl, alt, shift)
}

fn may_touch() -> bool {
    !crate::ui::test_mode() || std::env::var_os("TZK_TEST_CLIP").is_some()
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

// ------------------------------------------------------------------ 保存

fn dir() -> PathBuf {
    crate::shared::user_dir().join("clips")
}

fn list_path() -> PathBuf {
    dir().join("clips.tsv")
}

/// 読んだ時の一覧と、その時のファイルの変わり目
type Loaded = (Store, Option<(std::time::SystemTime, u64)>);
static LOADED: Mutex<Option<Loaded>> = Mutex::new(None);

fn stamp() -> Option<(std::time::SystemTime, u64)> {
    let m = std::fs::metadata(list_path()).ok()?;
    Some((m.modified().ok()?, m.len()))
}

/// 前の版の本体と設定のウィンドウも同じ一覧を書くので、プロセスをまたいで順番に触る。
struct Turn(HANDLE);

impl Turn {
    fn take() -> Option<Turn> {
        let name = clips::sig(dir().to_string_lossy().to_lowercase().as_bytes());
        unsafe {
            let h = CreateMutexW(None, false, &HSTRING::from(format!("Local\\TuinazooKeyClips-{name}"))).ok()?;
            let r = WaitForSingleObject(h, 3000);
            if r == WAIT_OBJECT_0 || r == WAIT_ABANDONED {
                return Some(Turn(h));
            }
            let _ = CloseHandle(h);
            None
        }
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

/// 一覧を使う。変わっていれば保存し、fが返した名前の画像を消す。
fn with<R>(f: impl FnOnce(&mut Store) -> (R, Vec<String>)) -> Option<R> {
    let mut g = LOADED.lock().unwrap_or_else(|e| e.into_inner());
    let _turn = Turn::take()?;
    let at = stamp();
    if g.as_ref().is_none_or(|(_, s)| *s != at) {
        let store = std::fs::read_to_string(list_path()).map(|b| Store::read(&b).0).unwrap_or_default();
        *g = Some((store, at));
    }
    let (store, st) = g.as_mut()?;
    let before = store.clone();
    let (r, gone) = f(store);
    if *store != before {
        let _ = std::fs::create_dir_all(dir());
        let tmp = list_path().with_extension(format!("{}.tmp", std::process::id()));
        if std::fs::write(&tmp, store.write()).and_then(|_| std::fs::rename(&tmp, list_path())).is_err() {
            crate::shared::log("clips: 一覧を書けない");
            let _ = std::fs::remove_file(&tmp);
            *store = before;
            return None;
        }
        *st = stamp();
        for n in gone.iter().filter(|n| clips::own_file(n)) {
            let _ = std::fs::remove_file(dir().join(n));
        }
    }
    Some(r)
}

/// 画面の並びの一覧。
pub fn shown() -> Vec<Clip> {
    with(|s| (s.shown(), Vec::new())).unwrap_or_default()
}

pub fn remove(id: i64) {
    with(|s| ((), s.remove(id)));
}

pub fn toggle_pin(id: i64) {
    with(|s| {
        if let Some(c) = s.get_mut(id) {
            c.pinned = !c.pinned;
        }
        ((), Vec::new())
    });
}

/// 固定した物のほかを消す。pinnedなら固定した物も。
pub fn clear(pinned: bool) {
    with(|s| ((), s.clear(pinned)));
}

fn put(c: Clip) -> i64 {
    with(|s| s.put(c, now())).unwrap_or(0)
}

/// 古い物を落とし、一覧のどれも使っていない画像を片付ける。
fn tidy() {
    let Some(used) = with(|s| (s.used(), s.prune(now()))) else { return };
    // 一覧に読めない行がある時は、使っている画像が分からないので消さない
    if !std::fs::read_to_string(list_path()).is_ok_and(|b| Store::read(&b).1) {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir()) else { return };
    for n in rd.flatten().filter_map(|e| e.file_name().into_string().ok()) {
        if clips::own_file(&n) && !used.contains(&n) {
            let _ = std::fs::remove_file(dir().join(n));
        }
    }
}

// ------------------------------------------------------------------ 絵

fn wic() -> Result<IWICImagingFactory> {
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
}

/// 縦と横の長い方がmaxに収まるように縮めて読む (乗算済みBGRA)。
fn fit(src: &IWICBitmapSource, max: u32) -> Result<IWICBitmap> {
    unsafe {
        let wic = wic()?;
        let (mut w, mut h) = (0, 0);
        src.GetSize(&mut w, &mut h)?;
        let src = WICConvertBitmapSource(&GUID_WICPixelFormat32bppPBGRA, src)?;
        let long = w.max(h);
        if long <= max {
            return wic.CreateBitmapFromSource(&src, WICBitmapCacheOnLoad);
        }
        let part = |v: u32| ((v as u64 * max as u64 / long as u64) as u32).max(1);
        let s = wic.CreateBitmapScaler()?;
        s.Initialize(&src, part(w), part(h), WICBitmapInterpolationModeFant)?;
        wic.CreateBitmapFromSource(&s, WICBitmapCacheOnLoad)
    }
}

fn decode(body: &[u8]) -> Result<IWICBitmap> {
    unsafe {
        let wic = wic()?;
        let stream = wic.CreateStream()?;
        stream.InitializeFromMemory(body)?;
        let frame = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad)?.GetFrame(0)?;
        wic.CreateBitmapFromSource(&frame, WICBitmapCacheOnLoad)
    }
}

/// 縮めて読む。ファイルは開いたままにしない。
fn load(path: &std::path::Path, max: u32) -> Option<IWICBitmap> {
    if std::fs::metadata(path).ok()?.len() > clips::MAX_IMAGE {
        return None;
    }
    let b = decode(&std::fs::read(path).ok()?).ok()?;
    fit(&b.cast().ok()?, max).ok()
}

/// PNGにする。formatは画素の形 (透明を残すなら32bppBGRA、残さないなら24bppBGR)。
pub fn encode_png(src: &IWICBitmapSource, format: &GUID) -> Result<Vec<u8>> {
    unsafe {
        let stream = CreateStreamOnHGlobal(None, true)?;
        let enc = wic()?.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        enc.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        enc.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.ok_or(E_FAIL)?;
        frame.Initialize(None)?;
        let (mut w, mut h) = (0, 0);
        src.GetSize(&mut w, &mut h)?;
        frame.SetSize(w, h)?;
        let mut f = *format;
        frame.SetPixelFormat(&mut f)?;
        frame.WriteSource(&WICConvertBitmapSource(format, src)?, std::ptr::null())?;
        frame.Commit()?;
        enc.Commit()?;
        let mut st = STATSTG::default();
        stream.Stat(&mut st, STATFLAG_NONAME)?;
        let mem = GetHGlobalFromStream(&stream)?;
        let at = GlobalLock(mem) as *const u8;
        if at.is_null() {
            return Err(E_FAIL.into());
        }
        let v = std::slice::from_raw_parts(at, st.cbSize as usize).to_vec();
        let _ = GlobalUnlock(mem);
        Ok(v)
    }
}

/// 昔からのビットマップ (CF_DIB) を、BMPのファイルの形にする。頭を付ければそのまま絵として読める。
fn bmp_of(dib: &[u8]) -> Option<Vec<u8>> {
    let u32_at = |i: usize| dib.get(i..i + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
    let u16_at = |i: usize| dib.get(i..i + 2).map(|b| u16::from_le_bytes(b.try_into().unwrap()));
    let (head, bits, comp, used) = (u32_at(0)?, u16_at(14)?, u32_at(16)?, u32_at(32)?);
    if head < 40 {
        return None;
    }
    const BI_BITFIELDS: u32 = 3;
    let colors = if used == 0 && bits <= 8 { 1u32 << bits } else { used };
    let masks = if comp == BI_BITFIELDS && head == 40 { 12 } else { 0 };
    let at = 14u32.checked_add(head)?.checked_add(masks)?.checked_add(colors.checked_mul(4)?)?;
    let mut v = b"BM".to_vec();
    v.extend((14 + dib.len() as u32).to_le_bytes());
    v.extend(0u32.to_le_bytes());
    v.extend(at.to_le_bytes());
    v.extend(dib);
    Some(v)
}

/// PNGからCF_DIBを作る。透明な所は白にする (透明のままだと黒くするアプリがある)。
fn dib_of(png: &[u8]) -> Result<Vec<u8>> {
    use windows::Win32::Graphics::Gdi::BITMAPINFOHEADER;
    unsafe {
        let src = WICConvertBitmapSource(&GUID_WICPixelFormat32bppPBGRA, &decode(png)?.cast::<IWICBitmapSource>()?)?;
        let (mut w, mut h) = (0u32, 0u32);
        src.GetSize(&mut w, &mut h)?;
        let from = w as usize * 4;
        let mut px = vec![0u8; from * h as usize];
        src.CopyPixels(std::ptr::null(), from as u32, &mut px)?;
        let to = (w as usize * 3).next_multiple_of(4);
        let head = BITMAPINFOHEADER { biSize: 40, biWidth: w as i32, biHeight: h as i32, biPlanes: 1, biBitCount: 24, biSizeImage: (to * h as usize) as u32, ..Default::default() };
        let mut v = std::slice::from_raw_parts(&head as *const _ as *const u8, 40).to_vec();
        v.reserve(to * h as usize);
        // 下の行から並べる
        for row in px.chunks(from).rev() {
            let end = v.len() + to;
            for p in row.chunks(4) {
                v.extend(p[..3].iter().map(|c| c.saturating_add(255 - p[3])));
            }
            v.resize(end, 0);
        }
        Ok(v)
    }
}

/// ファイルの絵 (動画と画像は中身、ほかはアイコン)。エクスプローラーと同じ物。
fn file_thumb(path: &str) -> Result<Vec<u8>> {
    use windows::Win32::Graphics::Gdi::{DeleteObject, HPALETTE};
    unsafe {
        let f: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
        let hb = f.GetImage(SIZE { cx: THUMB as i32, cy: THUMB as i32 }, SIIGBF_RESIZETOFIT | SIIGBF_BIGGERSIZEOK)?;
        let b = wic()?.CreateBitmapFromHBITMAP(hb, HPALETTE::default(), WICBitmapUsePremultipliedAlpha);
        let _ = DeleteObject(hb);
        encode_png(&fit(&b?.cast()?, THUMB)?.cast()?, &GUID_WICPixelFormat32bppBGRA)
    }
}

/// 一覧に出す小さな絵。
pub fn thumb(c: &Clip) -> Option<IWICBitmap> {
    (!c.thumb.is_empty()).then(|| load(&dir().join(&c.thumb), THUMB))?
}

/// 見本に出す大きな絵。画像はそのもの、ほかは小さな絵。
pub fn preview(c: &Clip) -> Option<IWICBitmap> {
    match (c.kind, c.paths.as_slice()) {
        (Kind::Text, _) => None,
        (Kind::Image, _) => load(&dir().join(&c.file), PREVIEW),
        (Kind::Files, [p]) if clips::is_image(p) => load(p.as_ref(), PREVIEW).or_else(|| thumb(c)),
        _ => thumb(c),
    }
}

// ------------------------------------------------------------------ クリップボード

/// 開いている間の印。落とすと閉じる。
struct Opened;

impl Opened {
    /// ほかのアプリが開いている間は少し待つ。
    fn new(hwnd: HWND) -> Option<Opened> {
        (0..10).find_map(|i| unsafe {
            if i > 0 {
                std::thread::sleep(Duration::from_millis(20));
            }
            OpenClipboard(hwnd).is_ok().then_some(Opened)
        })
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

fn format(name: PCWSTR) -> u32 {
    unsafe { RegisterClipboardFormatW(name) }
}

fn has(f: u32) -> bool {
    f != 0 && unsafe { IsClipboardFormatAvailable(f) }.is_ok()
}

/// 中身の写しを取る。大きすぎる物はNone。
fn bytes(f: u32, max: usize) -> Option<Vec<u8>> {
    unsafe {
        let mem = HGLOBAL(GetClipboardData(f).ok()?.0);
        let n = GlobalSize(mem);
        if n == 0 || n > max {
            return None;
        }
        let p = GlobalLock(mem) as *const u8;
        if p.is_null() {
            return None;
        }
        let v = std::slice::from_raw_parts(p, n).to_vec();
        let _ = GlobalUnlock(mem);
        Some(v)
    }
}

/// コピーした側が「履歴に入れない」印を付けたか (Windowsの履歴と同じ印)。
fn excluded() -> bool {
    has(format(w!("ExcludeClipboardContentFromMonitorProcessing")))
        || has(format(w!("Clipboard Viewer Ignore")))
        || {
            let f = format(w!("CanIncludeInClipboardHistory"));
            has(f) && bytes(f, 64).is_some_and(|b| b.len() >= 4 && b[..4] == [0; 4])
        }
}

/// クリップボードから読んだ物
enum Got {
    Clip(Clip),
    /// 画像の中身と、PNGか
    Image(Vec<u8>, bool),
}

fn read(hwnd: HWND) -> Option<Got> {
    let _open = Opened::new(hwnd)?;
    if excluded() {
        return None;
    }
    if has(CF_HDROP.0 as u32) {
        let paths = unsafe {
            let d = HDROP(GetClipboardData(CF_HDROP.0 as u32).ok()?.0);
            (0..DragQueryFileW(d, u32::MAX, None).min(1000))
                .map(|i| {
                    let mut buf = vec![0u16; DragQueryFileW(d, i, None) as usize + 1];
                    let n = DragQueryFileW(d, i, Some(&mut buf)) as usize;
                    String::from_utf16_lossy(&buf[..n])
                })
                .filter(|p| !p.is_empty())
                .collect::<Vec<_>>()
        };
        return (!paths.is_empty()).then(|| Got::Clip(Clip::files(paths)));
    }
    if has(CF_UNICODETEXT.0 as u32) {
        let b = bytes(CF_UNICODETEXT.0 as u32, 256 << 20)?;
        let t: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).take(clips::MAX_TEXT * 2).collect();
        let s = String::from_utf16_lossy(&t);
        return (!s.trim().is_empty()).then(|| Got::Clip(Clip::text(&s)));
    }
    let png = format(w!("PNG"));
    if has(png) {
        if let Some(b) = bytes(png, clips::MAX_IMAGE as usize) {
            return Some(Got::Image(b, true));
        }
    }
    // PNGの無い、昔からのビットマップ。PNGにすると縮むので、読む時の上限は大きめ
    has(CF_DIB.0 as u32).then(|| bytes(CF_DIB.0 as u32, 4 * clips::MAX_IMAGE as usize))?.map(|b| Got::Image(b, false))
}

/// クリップボードに入れる。形式と中身を、使ってほしい順に並べる。
pub fn write(hwnd: HWND, data: &[(u32, Vec<u8>)]) -> bool {
    if !may_touch() {
        return true;
    }
    let Some(_open) = Opened::new(hwnd) else { return false };
    let mut ok = false;
    unsafe {
        if EmptyClipboard().is_err() {
            return false;
        }
        for (f, body) in data {
            let Ok(m) = GlobalAlloc(GMEM_MOVEABLE, body.len()) else { continue };
            let at = GlobalLock(m) as *mut u8;
            if !at.is_null() {
                std::ptr::copy_nonoverlapping(body.as_ptr(), at, body.len());
                let _ = GlobalUnlock(m);
                if SetClipboardData(*f, HANDLE(m.0)).is_ok() {
                    ok = true;
                    continue;
                }
            }
            let _ = GlobalFree(m);
        }
    }
    ok
}

/// 自分で入れた時の番号。記録しない。
static OWN: AtomicU32 = AtomicU32::new(0);

/// クリップボードに入れる形にする。元のファイルがもう無ければNone。
fn data_of(c: &Clip) -> Option<Vec<(u32, Vec<u8>)>> {
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
    Some(match c.kind {
        Kind::Text => vec![(CF_UNICODETEXT.0 as u32, wide(&c.text))],
        Kind::Image => {
            let png = std::fs::read(dir().join(&c.file)).ok()?;
            vec![(CF_DIB.0 as u32, dib_of(&png).ok()?), (format(w!("PNG")), png)]
        }
        Kind::Files | Kind::Video => {
            let mut list: Vec<u8> = c.paths.iter().filter(|p| std::path::Path::new(p).exists()).flat_map(|p| wide(p)).collect();
            if list.is_empty() {
                return None;
            }
            list.extend([0, 0]);
            // DROPFILES: 一覧の始まり (20)・位置・UTF-16の印
            let mut v: Vec<u8> = [20u32, 0, 0, 0, 1].into_iter().flat_map(u32::to_le_bytes).collect();
            v.extend(list);
            const COPY: u32 = 1;
            vec![(CF_HDROP.0 as u32, v), (format(w!("Preferred DropEffect")), COPY.to_le_bytes().to_vec())]
        }
    })
}

/// 履歴の1件をクリップボードに入れ直し、一番上へ動かす。
pub fn restore(hwnd: HWND, id: i64) -> bool {
    let Some(c) = shown().into_iter().find(|c| c.id == id) else { return false };
    let Some(data) = data_of(&c) else { return false };
    if !write(hwnd, &data) {
        return false;
    }
    OWN.store(unsafe { GetClipboardSequenceNumber() }, Ordering::SeqCst);
    with(|s| (s.touch(id, now()), Vec::new()));
    true
}

// ------------------------------------------------------------------ 書き換え

/// 用意した規則のうち、初めからオンの物 (設定の名前は url_ と規則の名前)。
pub const RULES_ON: &[&str] = &["share", "unwrap", "common", "youtube", "x", "instagram", "spotify", "tiktok", "amazon", "aliexpress", "playlist"];

fn rule_on(id: &str) -> bool {
    match id {
        // Xの替え先は1つだけ選ぶ
        "x_vx" | "x_fx" => crate::settings::get("url_x_to").is_some_and(|v| v == id),
        _ => crate::settings::bool_of(&format!("url_{id}"), RULES_ON.contains(&id)),
    }
}

/// 自分の規則のファイル
pub fn rules_path() -> PathBuf {
    crate::shared::user_dir().join("URLの書き換え.txt")
}

fn rewritten(text: &str) -> Option<String> {
    // 途中までしか読んでいない長い文は変えない
    if !rewriting() || text.chars().count() >= clips::MAX_TEXT {
        return None;
    }
    let mine = std::fs::read_to_string(rules_path()).unwrap_or_default();
    cliprules::apply(text, rule_on, &cliprules::read_user(&mine))
}

/// 前のウィンドウで、shunti IMEを使っているか。使っていれば、書き換えはそちらに任せる。
fn shunti_on() -> bool {
    unsafe {
        let h = GetAncestor(GetForegroundWindow(), GA_ROOT);
        !h.is_invalid() && !GetPropW(h, w!("shunti_ime_on")).is_invalid()
    }
}

/// コピーされた文を書き換えて、クリップボードに入れ直す。seqは文を読んだ時の番号。
fn rewrite(hwnd: HWND, text: &str, seq: u32) -> Option<String> {
    // 表計算のセルは、文だけにすると書式と式が無くなる
    if has(format(w!("XML Spreadsheet"))) || shunti_on() {
        return None;
    }
    let new = rewritten(text)?;
    let wide = new.encode_utf16().chain(Some(0)).flat_map(u16::to_le_bytes).collect();
    let mut data = vec![(CF_UNICODETEXT.0 as u32, wide)];
    // クラウドに送らない印は残す
    let cloud = format(w!("CanUploadToCloudClipboard"));
    if has(cloud) {
        let _open = Opened::new(hwnd)?;
        data.push((cloud, bytes(cloud, 64)?));
    }
    if unsafe { GetClipboardSequenceNumber() } != seq || !write(hwnd, &data) {
        return None;
    }
    OWN.store(unsafe { GetClipboardSequenceNumber() }, Ordering::SeqCst);
    notify(&new);
    Some(new)
}

fn notify(new: &str) {
    if !crate::settings::bool_of("clip_rewrite_notice", true) {
        return;
    }
    // ブラウザーは1回のコピーで2度書くことがある。同じ知らせは続けて出さない
    static LAST: Mutex<Option<(String, std::time::Instant)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let again = last.as_ref().is_some_and(|(s, t)| s == new && t.elapsed() < Duration::from_secs(5));
    *last = Some((new.into(), std::time::Instant::now()));
    if again {
        return;
    }
    let mut s: String = new.chars().take(60).map(|c| if c.is_control() { ' ' } else { c }).collect();
    if new.chars().nth(60).is_some() {
        s.push('…');
    }
    crate::toast::show(&format!("書き換えました：{s}"));
}

// ------------------------------------------------------------------ 記録

/// いまクリップボードにある物を、履歴の一番上に足す。
fn record(hwnd: HWND) -> bool {
    let seq = unsafe { GetClipboardSequenceNumber() };
    if seq == OWN.load(Ordering::SeqCst) {
        return false;
    }
    let mut got = read(hwnd);
    if let Some(Got::Clip(c)) = &mut got {
        if c.kind == Kind::Text {
            if let Some(s) = rewrite(hwnd, &c.text, seq) {
                *c = Clip::text(&s);
            }
        }
    }
    if !on() {
        return false;
    }
    match got {
        Some(Got::Clip(c)) => {
            let path = c.paths.first().cloned();
            let id = put(c);
            if let Some(p) = path {
                thumb_later(id, p);
            }
            true
        }
        Some(Got::Image(body, is_png)) => put_image(&body, is_png).is_some(),
        None => false,
    }
}

fn put_image(body: &[u8], is_png: bool) -> Option<i64> {
    let (png, b) = if is_png {
        (body.to_vec(), decode(body).ok()?)
    } else {
        let b = decode(&bmp_of(body)?).ok()?;
        (encode_png(&b.cast().ok()?, &GUID_WICPixelFormat24bppBGR).ok()?, b)
    };
    if png.len() as u64 > clips::MAX_IMAGE {
        return None;
    }
    let n = new_name();
    let mut c = Clip { kind: Kind::Image, file: format!("i{n}.png"), sig: clips::sig(body), size: png.len() as u64, ..Clip::default() };
    std::fs::create_dir_all(dir()).ok()?;
    std::fs::write(dir().join(&c.file), &png).ok()?;
    if let Ok(t) = fit(&b.cast().ok()?, THUMB).and_then(|t| encode_png(&t.cast()?, &GUID_WICPixelFormat32bppBGRA)) {
        c.thumb = format!("t{n}.png");
        let _ = std::fs::write(dir().join(&c.thumb), t);
    }
    Some(put(c))
}

/// 画像の名前に使う番号 (同じ番号を2度出さない)。
fn new_name() -> i64 {
    static LAST: Mutex<i64> = Mutex::new(0);
    let mut l = LAST.lock().unwrap_or_else(|e| e.into_inner());
    *l = now().max(*l + 1);
    *l
}

/// ファイルの絵は時間がかかることがあるので、別のスレッドで作って後から付ける。
fn thumb_later(id: i64, path: String) {
    if shown().iter().any(|c| c.id == id && !c.thumb.is_empty()) {
        return;
    }
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let Ok(body) = file_thumb(&path) else { return };
        let name = format!("t{}.png", new_name());
        if std::fs::write(dir().join(&name), body).is_err() {
            return;
        }
        let used = with(|s| {
            let c = s.get_mut(id).filter(|c| c.thumb.is_empty());
            let used = c.is_some();
            if let Some(c) = c {
                c.thumb = name.clone();
            }
            (used, Vec::new())
        });
        if used != Some(true) {
            let _ = std::fs::remove_file(dir().join(&name));
        }
        crate::clipwin::refresh();
    });
}

/// 本体で、コピーを見張るスレッドを立てる。履歴も書き換えもオフの間は、クリップボードを開かない。
pub fn host_init() {
    if !may_touch() {
        return;
    }
    std::thread::spawn(run);
}

fn run() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        tidy();
        let class = w!("TzkClipListener");
        crate::ui::register(class, Some(listen), false);
        let inst = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap_or_default();
        let Ok(h) = CreateWindowExW(WINDOW_EX_STYLE(0), class, w!(""), WINDOW_STYLE(0), 0, 0, 0, 0, HWND_MESSAGE, None, inst, None) else { return };
        if let Err(e) = AddClipboardFormatListener(h) {
            crate::shared::log(&format!("clips: 見張れない {e}"));
            return;
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            DispatchMessageW(&msg);
        }
    }
}

unsafe extern "system" fn listen(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        // すぐ開くと、続けて書いているアプリの邪魔になる。続けて変わったら、最後の1回だけ読む
        WM_CLIPBOARDUPDATE => {
            if watching() {
                SetTimer(hwnd, 1, 150, None);
            }
            LRESULT(0)
        }
        WM_TIMER => {
            let _ = KillTimer(hwnd, 1);
            if watching() && record(hwnd) {
                crate::clipwin::refresh();
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// 試験用: コピーしたことにして足す。
pub fn test_add(what: &str, arg: &str) {
    match what {
        "text" => {
            put(Clip::text(&arg.replace("\\n", "\n")));
        }
        // 本物のコピーと同じに、書き換えてから足す
        "copy" => {
            let new = rewritten(arg);
            if let Some(s) = &new {
                notify(s);
            }
            put(Clip::text(new.as_deref().unwrap_or(arg)));
        }
        "file" => {
            let id = put(Clip::files(vec![arg.into()]));
            thumb_later(id, arg.into());
        }
        // 横にだんだん色の変わる絵
        "image" => {
            let (w, h) = (320u32, 200u32);
            let px: Vec<u8> = (0..w * h).flat_map(|i| [(i % w * 255 / w) as u8, 120, (i / w * 255 / h) as u8, 255]).collect();
            let png = unsafe { wic().and_then(|f| f.CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat32bppPBGRA, w * 4, &px)) }.and_then(|b| encode_png(&b.cast()?, &GUID_WICPixelFormat32bppBGRA));
            if let Ok(b) = png {
                put_image(&b, true);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::StationsAndDesktops::*;
    use windows::Win32::System::Threading::GetCurrentThreadId;

    const CHILD: &str = "TZK_CLIP_CHILD";

    /// 本物のクリップボードの形で読み書きする。使っている人のクリップボードに触らないよう、
    /// 別のプロセスを起こし、画面に出ない場所 (自分用のウィンドウステーション) で動かす。
    #[test]
    fn real_clipboard() {
        if std::env::var_os(CHILD).is_some() {
            return child();
        }
        let dir = std::env::temp_dir().join(format!("tzk-clips-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "clips::tests::real_clipboard", "--nocapture"])
            .env(CHILD, "1")
            .env("TZK_USER_DIR", &dir)
            .env("TZK_TEST_CLIP", "1")
            .env("TZK_SNAP_DIR", dir.join("snap"))
            .output()
            .unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(out.status.success(), "{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    }

    fn station() -> String {
        unsafe {
            let mut b = [0u16; 64];
            let mut n = 0;
            GetUserObjectInformationW(HANDLE(GetProcessWindowStation().unwrap().0), UOI_NAME, Some(b.as_mut_ptr() as *mut _), 128, Some(&mut n)).unwrap();
            String::from_utf16_lossy(&b[..(n as usize / 2).saturating_sub(1)])
        }
    }

    unsafe extern "system" fn plain(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        DefWindowProcW(hwnd, msg, wp, lp)
    }

    fn child() {
        const ALL: u32 = 0x1000_0000; // GENERIC_ALL
        let hwnd = unsafe {
            let st = CreateWindowStationW(PCWSTR::null(), 0, ALL, None).unwrap();
            SetProcessWindowStation(st).unwrap();
            let d = CreateDesktopW(w!("clips"), PCWSTR::null(), None, DESKTOP_CONTROL_FLAGS(0), ALL, None).unwrap();
            SetThreadDesktop(d).unwrap();
            assert_eq!(GetThreadDesktop(GetCurrentThreadId()).unwrap().0, d.0);
            // 名前を付けずに作ると「Service-0x0-…」になる。使っている人の画面とクリップボードはWinSta0
            let name = station().to_lowercase();
            assert!(name.starts_with("service-0x0-"), "使っている人のクリップボードに触らない: {name}");
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
            crate::ui::register(w!("TzkClipTest"), Some(plain), false);
            let inst = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap();
            CreateWindowExW(WINDOW_EX_STYLE(0), w!("TzkClipTest"), w!(""), WINDOW_STYLE(0), 0, 0, 0, 0, HWND_MESSAGE, None, inst, None).unwrap()
        };
        // この場所はサインインの間残るので、前の試験の物を消してから始め、終わりにも消す
        let empty = || {
            let _o = Opened::new(hwnd).unwrap();
            unsafe { EmptyClipboard().unwrap() };
        };
        empty();
        let wide = |s: &str| s.encode_utf16().chain(Some(0)).flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
        let text = CF_UNICODETEXT.0 as u32;
        let dib = CF_DIB.0 as u32;
        let hdrop = CF_HDROP.0 as u32;

        crate::settings::set("clip_history", "1");
        // 文
        assert!(write(hwnd, &[(text, wide("春はあけぼの😀"))]));
        assert!(record(hwnd));
        assert_eq!(shown()[0].text, "春はあけぼの😀");
        assert!(write(hwnd, &[(text, wide(" \r\n"))]));
        assert!(!record(hwnd), "空白だけの文は残さない");

        // 「履歴に入れない」印
        let mark = |name: PCWSTR, v: u32| vec![(text, wide("秘密")), (format(name), v.to_le_bytes().to_vec())];
        for (name, v) in [(w!("ExcludeClipboardContentFromMonitorProcessing"), 1), (w!("Clipboard Viewer Ignore"), 1), (w!("CanIncludeInClipboardHistory"), 0)] {
            assert!(write(hwnd, &mark(name, v)));
            assert!(!record(hwnd));
        }
        assert!(shown().iter().all(|c| c.text != "秘密"));
        assert!(write(hwnd, &mark(w!("CanIncludeInClipboardHistory"), 1)));
        assert!(record(hwnd), "入れてよい印なら残す");
        remove(shown()[0].id);

        // 書き換え: オフの間は触らない。オンなら、クリップボードと履歴の両方が書き換えた文になる
        let now_text = || {
            let _o = Opened::new(hwnd).unwrap();
            let b = bytes(text, 1 << 20).unwrap();
            String::from_utf16_lossy(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect::<Vec<_>>())
        };
        let (long, short) = ("https://youtu.be/abc?si=XYZ", "https://youtu.be/abc");
        assert!(write(hwnd, &[(text, wide(long))]));
        assert!(record(hwnd));
        assert_eq!((now_text().as_str(), shown()[0].text.as_str()), (long, long));
        crate::settings::set("clip_rewrite", "1");
        let cloud = format(w!("CanUploadToCloudClipboard"));
        assert!(write(hwnd, &[(text, wide(long)), (cloud, vec![0; 4])]));
        assert!(record(hwnd));
        assert_eq!((now_text().as_str(), shown()[0].text.as_str()), (short, short));
        assert!(has(cloud), "クラウドに送らない印は残す");
        assert!(!record(hwnd), "自分で書き換えた物は、もう一度読まない");
        // 履歴に入れない印の付いた物と、表計算のセルは書き換えない
        for f in [w!("ExcludeClipboardContentFromMonitorProcessing"), w!("XML Spreadsheet")] {
            assert!(write(hwnd, &[(text, wide(long)), (format(f), vec![1; 4])]));
            record(hwnd);
            assert_eq!(now_text(), long);
        }
        // 履歴がオフでも書き換える。履歴には残さない
        clear(true);
        crate::settings::set("clip_history", "0");
        assert!(write(hwnd, &[(text, wide(long))]));
        assert!(!record(hwnd));
        assert_eq!(now_text(), short);
        assert!(shown().is_empty());
        crate::settings::set("clip_history", "1");
        crate::settings::set("clip_rewrite", "0");

        // PNG (半透明と透明を含む3×2)
        let px: [u8; 24] = [255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 0, 0, 0, 0, 0, 0, 128, 128, 255, 255, 255, 255];
        let src: IWICBitmapSource = unsafe { wic().unwrap().CreateBitmapFromMemory(3, 2, &GUID_WICPixelFormat32bppPBGRA, 12, &px).unwrap().cast().unwrap() };
        let png = encode_png(&src, &GUID_WICPixelFormat32bppBGRA).unwrap();
        assert!(write(hwnd, &[(format(w!("PNG")), png.clone())]));
        assert!(record(hwnd));
        let c = shown()[0].clone();
        assert_eq!((c.kind, c.size), (Kind::Image, png.len() as u64));
        assert_eq!(std::fs::read(dir().join(&c.file)).unwrap(), png);
        assert!(thumb(&c).is_some() && preview(&c).is_some());

        // 入れ直すとCF_DIBとPNGの両方になる。透明な所は白
        assert!(restore(hwnd, c.id));
        assert!(!record(hwnd), "自分で入れた物は残さない");
        let (d, p) = {
            let _o = Opened::new(hwnd).unwrap();
            (bytes(dib, 1 << 20).unwrap(), bytes(format(w!("PNG")), 1 << 20).unwrap())
        };
        assert_eq!(p[..png.len()], png[..]);
        // 下の行から: 透明・半透明の赤・白
        assert_eq!(d[40..52], [255, 255, 255, 127, 127, 255, 255, 255, 255, 0, 0, 0]);
        assert_eq!(d[52..61], [255, 0, 0, 0, 255, 0, 0, 0, 255]);

        // PNGの無いビットマップ
        for (name, body) in [("24bit", d.clone()), ("32bitとマスク", masked()), ("8bitと色の表", indexed())] {
            assert!(write(hwnd, &[(dib, body)]));
            assert!(record(hwnd), "{name}");
            let c = shown()[0].clone();
            assert_eq!(c.kind, Kind::Image);
            let back = dib_of(&std::fs::read(dir().join(&c.file)).unwrap()).unwrap();
            let size = if name == "24bit" { [3u32, 2] } else { [2, 1] };
            assert_eq!(back[4..12], size.map(u32::to_le_bytes).concat()[..], "{name}の大きさ");
            if name != "24bit" {
                assert_eq!(back[40..46], [255, 0, 0, 0, 0, 255], "{name}の色");
            }
        }

        // ファイル
        let a = dir().join("あ い.txt");
        std::fs::write(&a, "x").unwrap();
        let c = Clip::files(vec![a.to_string_lossy().into_owned()]);
        assert!(write(hwnd, &data_of(&c).unwrap()));
        assert!(record(hwnd));
        let got = shown()[0].clone();
        assert_eq!((got.kind, &got.paths), (Kind::Files, &c.paths));
        // 絵は別のスレッドが後から付ける
        let has_thumb = (0..100).any(|_| {
            std::thread::sleep(Duration::from_millis(50));
            !shown()[0].thumb.is_empty()
        });
        assert!(has_thumb);
        assert!(restore(hwnd, got.id));
        assert!(has(hdrop) && has(format(w!("Preferred DropEffect"))));
        std::fs::remove_file(&a).unwrap();
        assert!(!restore(hwnd, got.id), "元のファイルが無ければ入れない");

        crate::settings::set("clip_history", "0");
        // 見張り: 設定がオフの間は残さず、オンにすると残す。続けて変わった時は最後の1回だけ
        let desk = unsafe { GetThreadDesktop(GetCurrentThreadId()).unwrap().0 as isize };
        std::thread::spawn(move || {
            unsafe { SetThreadDesktop(HDESK(desk as _)).unwrap() };
            run();
        });
        let wait = |ms| std::thread::sleep(Duration::from_millis(ms));
        wait(300);
        assert!(!on());
        assert!(write(hwnd, &[(text, wide("オフの間"))]));
        wait(500);
        assert!(shown().iter().all(|c| c.text != "オフの間"));
        crate::settings::set("clip_history", "1");
        for t in ["一", "二", "三"] {
            assert!(write(hwnd, &[(text, wide(t))]));
        }
        assert!((0..60).any(|_| {
            wait(50);
            shown()[0].text == "三"
        }));
        assert!(shown().iter().all(|c| c.text != "一" && c.text != "二"));
        // 履歴から入れ直した物は、見張りも残さない (1件のまま上へ動くだけ)
        let n = shown().len();
        assert!(restore(hwnd, shown()[n - 1].id));
        wait(500);
        assert_eq!(shown().len(), n);

        // 消すと画像のファイルも消える。片付けは、使っている画像と知らないファイルを残す
        let n = || std::fs::read_dir(dir()).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "png")).count();
        assert!(n() > 0);
        toggle_pin(c_id(Kind::Image));
        clear(false);
        assert_eq!(shown().len(), 1);
        let kept = n();
        std::fs::write(dir().join("i1.png"), "x").unwrap();
        std::fs::write(dir().join("写真.png"), "x").unwrap();
        tidy();
        assert_eq!(n(), kept + 1);
        clear(true);
        assert_eq!(n(), 1);
        empty();
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }

    fn c_id(k: Kind) -> i64 {
        shown().iter().find(|c| c.kind == k).unwrap().id
    }

    fn header(bits: u16, comp: u32, used: u32) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend(40u32.to_le_bytes());
        v.extend(2i32.to_le_bytes());
        v.extend(1i32.to_le_bytes());
        v.extend(1u16.to_le_bytes());
        v.extend(bits.to_le_bytes());
        v.extend(comp.to_le_bytes());
        v.extend([0; 12]);
        v.extend(used.to_le_bytes());
        v.extend([0; 4]);
        v
    }

    /// 青と赤の2画素。32bitで、色の位置をマスクで書いた物
    fn masked() -> Vec<u8> {
        let mut v = header(32, 3, 0);
        for m in [0x00ff_0000u32, 0x0000_ff00, 0x0000_00ff, 0x0000_00ff, 0x00ff_0000] {
            v.extend(m.to_le_bytes());
        }
        v
    }

    /// 青と赤の2画素。色の表を使う物
    fn indexed() -> Vec<u8> {
        let mut v = header(8, 0, 2);
        v.extend([255, 0, 0, 0, 0, 0, 255, 0]);
        v.extend([0, 1, 0, 0]);
        v
    }
}
