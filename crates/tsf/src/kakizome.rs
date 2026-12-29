//! 書き初め (本家2.877): 言葉を半紙の縦書きの絵にして、保存・コピー・投稿・共有する。
//!
//! 字は同梱の筆のフォント3つから輪郭を取り、墨の真ん中をマスの真ん中に合わせて描く。
//! 置き場所の計算はtzk_core::kakizome。ウィンドウは付箋と同じく、打っているアプリの中で開く。

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use tzk_core::dates::Date;
use tzk_core::kakizome::{self as kaki, Glyph, Seal, Words};
use windows::core::{w, Interface, HSTRING, PCWSTR};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{CreateSolidBrush, DeleteObject, InvalidateRect, HBRUSH, HFONT};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, SetFocus, VK_CONTROL, VK_ESCAPE, VK_RETURN, VK_TAB};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::ui::{self, inside, rect, rgba, Hits, Keep, Pen, Surface};

const CLASS: PCWSTR = w!("TzkKakizomeWindow");
// 本家のウィンドウを測った値
const W: f32 = 440.0;
const H: f32 = 664.0;
const BACK: u32 = 0xececec;
const INK: u32 = 0x242424;
const SUB: u32 = 0x7f7f7f;
const BLUE: u32 = 0x007aff;
/// 半紙を出す所
const VIEW: (f32, f32, f32, f32) = (94.0, 50.0, 252.0, 348.0);
const WORDS_BOX: (f32, f32, f32, f32) = (16.0, 428.0, 408.0, 52.0);
const NAME_BOX: (f32, f32, f32, f32) = (96.0, 526.0, 328.0, 24.0);
const ID_WORDS: usize = 10;
const ID_NAME: usize = 11;
const EN_CHANGE: u32 = 0x0300;
const EM_SETSEL: u32 = 0x00B1;
/// 編集セッションの外で開くための知らせ
const WM_OPEN: u32 = WM_APP + 1;

/// 筆: (名前, フォントのファイル)
const BRUSHES: [(&str, &str); 3] = [("勇獅子の筆", "YuJishi-Regular.ttf"), ("凛とした筆", "YujiSyuku-Regular.ttf"), ("衡山の筆", "kouzan-mouhitsu.ttf")];
const FOLDER: &str = "TuinazooKey書き初め";
const TAGS: &str = "#書き初め #TuinazooKey";

const EMPTY: &str = "言葉を入れてください。選択した文や変換中の文からも開けます。";
const READY: &str = "「Xに投稿」で画像をコピーして投稿画面を開けます。保存先はピクチャの「TuinazooKey書き初め」フォルダです。";
const PLACEHOLDER: &str = "入れると落款の上に添えます（空でも大丈夫です）";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hit {
    Brush(usize),
    Save,
    Copy,
    Post,
    Share,
    Close,
}

const BUTTONS: [(Hit, &str); 5] = [(Hit::Save, "保存"), (Hit::Copy, "コピー"), (Hit::Post, "Xに投稿"), (Hit::Share, "共有…"), (Hit::Close, "閉じる")];

// ------------------------------------------------------------------ 半紙を描く

/// 半紙に書く物。
#[derive(Clone, PartialEq)]
struct Sheet {
    words: Words,
    name: String,
    date: String,
    brush: usize,
}

struct Painter {
    d2d: Keep<ID2D1Factory>,
    dw: IDWriteFactory,
    faces: [Option<IDWriteFontFace>; 3],
    /// 落款の字 (游明朝)。無いPCでは筆の字を使う
    seal: Option<IDWriteFontFace>,
}

/// 描いた絵と、筆に字が無くて普通のフォントで描いた字。
struct Picture {
    bmp: IWICBitmap,
    size: (u32, u32),
    missing: Vec<String>,
}

fn moved(x: f32, y: f32) -> Matrix3x2 {
    Matrix3x2 { M11: 1.0, M22: 1.0, M31: x, M32: y, ..Default::default() }
}

fn wic() -> Option<IWICImagingFactory> {
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok() }
}

fn load_face(dw: &IDWriteFactory, path: &Path) -> Option<IDWriteFontFace> {
    unsafe {
        let file = dw.CreateFontFileReference(&HSTRING::from(path.as_os_str()), None).ok()?;
        let (mut ok, mut ft, mut n) = (Default::default(), DWRITE_FONT_FILE_TYPE::default(), 0);
        let mut kind = DWRITE_FONT_FACE_TYPE::default();
        file.Analyze(&mut ok, &mut ft, Some(&mut kind), &mut n).ok()?;
        dw.CreateFontFace(kind, &[Some(file)], 0, DWRITE_FONT_SIMULATIONS_NONE).ok()
    }
}

fn system_face(dw: &IDWriteFactory, family: &str, weight: DWRITE_FONT_WEIGHT) -> Option<IDWriteFontFace> {
    unsafe {
        let mut fonts = None;
        dw.GetSystemFontCollection(&mut fonts, false).ok()?;
        let fonts = fonts?;
        let (mut at, mut ok) = (0, Default::default());
        fonts.FindFamilyName(&HSTRING::from(family), &mut at, &mut ok).ok()?;
        if !ok.as_bool() {
            return None;
        }
        fonts.GetFontFamily(at).ok()?.GetFirstMatchingFont(weight, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL).ok()?.CreateFontFace().ok()
    }
}

impl Painter {
    fn new(fonts: &Path) -> Option<Painter> {
        unsafe {
            let d2d = D2D1CreateFactory::<ID2D1Factory>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
            let dw = DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED).ok()?;
            let faces = BRUSHES.map(|(_, f)| load_face(&dw, &fonts.join(f)));
            let seal = system_face(&dw, "Yu Mincho", DWRITE_FONT_WEIGHT_DEMI_BOLD);
            Some(Painter { d2d: Keep::new(d2d), dw, faces, seal })
        }
    }

    /// 字の輪郭と、墨の範囲。字が無ければNone。
    fn outline(&self, face: &IDWriteFontFace, s: &str, size: f32) -> Option<(ID2D1PathGeometry, D2D_RECT_F)> {
        // 異体字の印は、付いていても元の字の形で描く
        let mut it = s.chars().filter(|c| !matches!(*c as u32, 0xFE00..=0xFE0E | 0xE0100..=0xE01EF));
        let c = it.next()?;
        if it.next().is_some() {
            return None;
        }
        unsafe {
            let mut glyph = 0u16;
            face.GetGlyphIndices(&(c as u32), 1, &mut glyph).ok()?;
            if glyph == 0 {
                return None;
            }
            let geo = self.d2d.CreatePathGeometry().ok()?;
            let sink = geo.Open().ok()?;
            face.GetGlyphRunOutline(size, &glyph, None, None, 1, false, false, &sink).ok()?;
            sink.Close().ok()?;
            let b = geo.GetBounds(None).ok()?;
            (b.right > b.left && b.bottom > b.top).then_some((geo, b))
        }
    }

    /// 1字を描く。筆に字が無ければfalse (普通のフォントで描く)。fat = 輪郭を太らせる幅 (字の大きさに対する比)。
    fn glyph<'a>(&self, rt: &ID2D1RenderTarget, base: &Matrix3x2, faces: impl Iterator<Item = &'a IDWriteFontFace>, g: &Glyph, c: u32, fat: f32) -> bool {
        let turn = if g.turn { Matrix3x2 { M12: 1.0, M21: -1.0, ..Default::default() } } else { moved(0.0, 0.0) };
        let place = |cx: f32, cy: f32| moved(-cx, -cy) * turn * moved(g.x, g.y) * *base;
        unsafe {
            let Ok(ink) = rt.CreateSolidColorBrush(&rgba(c, 1.0), None) else { return true };
            let found = faces.into_iter().find_map(|f| self.outline(f, &g.text, g.size));
            if let Some((geo, b)) = &found {
                rt.SetTransform(&place((b.left + b.right) / 2.0, (b.top + b.bottom) / 2.0));
                rt.FillGeometry(geo, &ink, None);
                if fat > 0.0 {
                    rt.DrawGeometry(geo, &ink, fat * g.size, None);
                }
            } else if let Some(f) = ui::text_format(&self.dw, g.size, false) {
                const BOX: f32 = 4000.0;
                let t: Vec<u16> = g.text.encode_utf16().collect();
                if let Some((l, o)) = self.dw.CreateTextLayout(&t, &f, BOX, BOX).ok().and_then(|l| l.GetOverhangMetrics().ok().map(|o| (l, o))) {
                    rt.SetTransform(&place((BOX + o.right - o.left) / 2.0, (BOX + o.bottom - o.top) / 2.0));
                    rt.DrawTextLayout(D2D_POINT_2F::default(), &l, &ink, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
                }
            }
            rt.SetTransform(base);
            found.is_some()
        }
    }

    /// 落款の枠。四隅を丸め、上下左右の線の真ん中を少しへこませる。
    fn frame(&self, s: &Seal, inset: f32) -> Option<ID2D1PathGeometry> {
        let (l, t, r, b) = (s.x + inset, s.y + inset, s.x + s.w - inset, s.y + s.h - inset);
        let (mx, my) = ((l + r) / 2.0, (t + b) / 2.0);
        let (a, d, c) = (0.07 * s.w, 0.01 * s.w, 0.02 * s.w);
        let p = |x: f32, y: f32| D2D_POINT_2F { x, y };
        unsafe {
            let geo = self.d2d.CreatePathGeometry().ok()?;
            let k = geo.Open().ok()?;
            let line = |x, y| k.AddLine(p(x, y));
            let curve = |c1, c2, to| k.AddBezier(&D2D1_BEZIER_SEGMENT { point1: c1, point2: c2, point3: to });
            k.BeginFigure(p(l + a, t), D2D1_FIGURE_BEGIN_FILLED);
            line(mx, t + d);
            line(r - a, t);
            curve(p(r - c, t), p(r, t + c), p(r, t + a));
            line(r - d, my);
            line(r, b - a);
            curve(p(r, b - c), p(r - c, b), p(r - a, b));
            line(mx, b - d);
            line(l + a, b);
            curve(p(l + c, b), p(l, b - c), p(l, b - a));
            line(l + d, my);
            line(l, t + a);
            curve(p(l, t + c), p(l + c, t), p(l + a, t));
            k.EndFigure(D2D1_FIGURE_END_CLOSED);
            k.Close().ok()?;
            Some(geo)
        }
    }

    /// 論理の大きさ (w, h) の半紙を、size画素の絵に描く。
    fn picture(&self, sheet: &Sheet, w: f32, h: f32, size: (u32, u32)) -> Option<Picture> {
        unsafe {
            let bmp = wic()?.CreateBitmap(size.0, size.1, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad).ok()?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            };
            let rt = self.d2d.CreateWicBitmapRenderTarget(&bmp, &props).ok()?;
            let base = Matrix3x2 { M11: size.0 as f32 / w, M22: size.1 as f32 / h, ..Default::default() };
            rt.BeginDraw();
            rt.SetTransform(&base);
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            rt.Clear(Some(&rgba(kaki::PAPER, 1.0)));
            let dot = |x: f32, y: f32, r: f32, c: D2D1_COLOR_F| {
                if let Ok(b) = rt.CreateSolidColorBrush(&c, None) {
                    rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x, y }, radiusX: r, radiusY: r }, &b);
                }
            };
            for s in kaki::specks(w, h) {
                let r = s.size / 2.0;
                dot(s.x + r, s.y + r, r, rgba(kaki::SPECK, s.alpha));
            }

            // 選んだ筆に無い字は、ほかの筆で補う
            let faces = || std::iter::once(sheet.brush).chain((0..3).filter(|i| *i != sheet.brush)).filter_map(|i| self.faces[i].as_ref());
            let mut missing: Vec<String> = Vec::new();
            for g in kaki::main_text(&sheet.words, w, h).into_iter().chain(kaki::side_text(&sheet.date, &sheet.name, w, h)) {
                if !self.glyph(&rt, &base, faces(), &g, kaki::INK, 0.0) && !missing.contains(&g.text) {
                    missing.push(g.text);
                }
            }

            let seal = Seal::new(w, h);
            if let (Some(g), Ok(b)) = (self.frame(&seal, 0.0), rt.CreateSolidColorBrush(&rgba(kaki::SEAL_PAPER, 1.0), None)) {
                rt.FillGeometry(&g, &b, None);
            }
            if let Some(g) = self.frame(&seal, kaki::SEAL_INSET * seal.w) {
                for (thick, least, c, a) in kaki::SEAL_LINES {
                    if let Ok(b) = rt.CreateSolidColorBrush(&rgba(c, a), None) {
                        rt.DrawGeometry(&g, &b, (thick * seal.w).max(least), None);
                    }
                }
            }
            for g in seal.text() {
                // 本家のヒラギノ明朝W6の太さに寄せる
                self.glyph(&rt, &base, self.seal.iter().chain(faces()), &g, kaki::SEAL_INK, 0.03);
            }
            for (fx, fy, r) in kaki::SEAL_WORN {
                dot(seal.x + fx * seal.w, seal.y + seal.h - fy * seal.h, r * seal.w, rgba(kaki::PAPER, kaki::SEAL_WORN_ALPHA));
            }
            rt.EndDraw(None, None).ok()?;
            Some(Picture { bmp, size, missing })
        }
    }

    /// 書き出す大きさの絵。
    fn full(&self, sheet: &Sheet) -> Option<Picture> {
        let (w, h) = kaki::IMAGE;
        self.picture(sheet, w as f32, h as f32, (w, h))
    }
}

/// PNGの中身。
fn png(p: &Picture) -> Option<Vec<u8>> {
    use windows::Win32::System::Com::StructuredStorage::{CreateStreamOnHGlobal, GetHGlobalFromStream};
    use windows::Win32::System::Com::{STATFLAG_NONAME, STATSTG};
    use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    unsafe {
        let wic = wic()?;
        let stream = CreateStreamOnHGlobal(None, true).ok()?;
        let enc = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null()).ok()?;
        enc.Initialize(&stream, WICBitmapEncoderNoCache).ok()?;
        let mut frame = None;
        enc.CreateNewFrame(&mut frame, std::ptr::null_mut()).ok()?;
        let frame = frame?;
        frame.Initialize(None).ok()?;
        frame.SetSize(p.size.0, p.size.1).ok()?;
        let mut format = GUID_WICPixelFormat24bppBGR;
        frame.SetPixelFormat(&mut format).ok()?;
        let src = WICConvertBitmapSource(&GUID_WICPixelFormat24bppBGR, &p.bmp).ok()?;
        frame.WriteSource(&src, std::ptr::null()).ok()?;
        frame.Commit().ok()?;
        enc.Commit().ok()?;
        let mut st = STATSTG::default();
        stream.Stat(&mut st, STATFLAG_NONAME).ok()?;
        let mem = GetHGlobalFromStream(&stream).ok()?;
        let at = GlobalLock(mem) as *const u8;
        if at.is_null() {
            return None;
        }
        let v = std::slice::from_raw_parts(at, st.cbSize as usize).to_vec();
        let _ = GlobalUnlock(mem);
        Some(v)
    }
}

/// 昔からのビットマップ (CF_DIB) の中身。
fn dib(p: &Picture) -> Option<Vec<u8>> {
    use windows::Win32::Graphics::Gdi::BITMAPINFOHEADER;
    let (w, h) = p.size;
    let stride = w as usize * 4;
    let mut px = vec![0u8; stride * h as usize];
    let head = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w as i32, biHeight: h as i32, biPlanes: 1, biBitCount: 32, ..Default::default() };
    unsafe {
        p.bmp.CopyPixels(std::ptr::null(), stride as u32, &mut px).ok()?;
        let mut v = std::slice::from_raw_parts(&head as *const _ as *const u8, head.biSize as usize).to_vec();
        // 下の行から並べる
        px.chunks(stride).rev().for_each(|r| v.extend_from_slice(r));
        Some(v)
    }
}

/// 絵をクリップボードに入れる (PNGと、昔からのビットマップの両方)。
fn copy_image(hwnd: HWND, p: &Picture) -> bool {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData};
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    use windows::Win32::System::Ole::CF_DIB;
    let (Some(png), Some(dib)) = (png(p), dib(p)) else { return false };
    // 試験では、使っている人のクリップボードを書き換えない (TZK_TEST_CLIPを付けた時だけ本当に入れる)
    if ui::test_mode() && std::env::var_os("TZK_TEST_CLIP").is_none() {
        return true;
    }
    unsafe {
        if OpenClipboard(hwnd).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        let put = |format: u32, body: &[u8]| {
            let Ok(m) = GlobalAlloc(GMEM_MOVEABLE, body.len()) else { return false };
            let at = GlobalLock(m) as *mut u8;
            if at.is_null() {
                return false;
            }
            std::ptr::copy_nonoverlapping(body.as_ptr(), at, body.len());
            let _ = GlobalUnlock(m);
            SetClipboardData(format, HANDLE(m.0)).is_ok()
        };
        let a = put(RegisterClipboardFormatW(w!("PNG")), &png);
        let b = put(CF_DIB.0 as u32, &dib);
        let _ = CloseClipboard();
        a || b
    }
}

/// 保存先: ピクチャの「TuinazooKey書き初め」。試験の時はユーザーフォルダの中。
fn folder() -> Option<PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_Pictures, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
    if ui::test_mode() {
        return Some(crate::shared::user_dir().join(FOLDER));
    }
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Pictures, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        Some(PathBuf::from(s?).join(FOLDER))
    }
}

fn now() -> (Date, (u32, u32, u32)) {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    (Date { y: t.wYear as i32, m: t.wMonth as u32, d: t.wDay as u32 }, (t.wHour as u32, t.wMinute as u32, t.wSecond as u32))
}

fn write(dir: &Path, text: &str, body: &[u8]) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let (d, hms) = now();
    let path = dir.join(kaki::file_name(text, d, hms));
    std::fs::write(&path, body)?;
    Ok(path)
}

/// 共有の知らせは、頼んだのと同じスレッドで届く。
struct Here<T>(T);
unsafe impl<T> Send for Here<T> {}

impl<T> Here<T> {
    fn get(&self) -> &T {
        &self.0
    }
}

/// Windowsの共有の画面を出す。
fn share(hwnd: HWND, path: &Path) -> windows::core::Result<()> {
    use windows::ApplicationModel::DataTransfer::{DataRequestedEventArgs, DataTransferManager};
    use windows::Foundation::Collections::IIterable;
    use windows::Foundation::TypedEventHandler;
    use windows::Storage::Streams::RandomAccessStreamReference;
    use windows::Storage::{IStorageItem, StorageFile};
    use windows::Win32::UI::Shell::IDataTransferManagerInterop;
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.get()?;
    let interop = windows::core::factory::<DataTransferManager, IDataTransferManagerInterop>()?;
    unsafe {
        let dtm: DataTransferManager = interop.GetForWindow(hwnd)?;
        let token = std::rc::Rc::new(std::cell::Cell::new(None));
        let mine = Here((token.clone(), file));
        token.set(Some(dtm.DataRequested(&TypedEventHandler::new(move |m: &Option<DataTransferManager>, a: &Option<DataRequestedEventArgs>| {
            let (token, file) = mine.get();
            // 1回渡したら、次の共有のために外す
            if let (Some(m), Some(t)) = (m, token.take()) {
                let _ = m.RemoveDataRequested(t);
            }
            let Some(a) = a else { return Ok(()) };
            let data = a.Request()?.Data()?;
            data.Properties()?.SetTitle(&HSTRING::from("書き初め"))?;
            data.SetText(&HSTRING::from(TAGS))?;
            data.SetBitmap(&RandomAccessStreamReference::CreateFromFile(file)?)?;
            let items: IIterable<IStorageItem> = vec![Some(file.cast::<IStorageItem>()?)].try_into()?;
            data.SetStorageItemsReadOnly(&items)
        }))?));
        interop.ShowShareUIForWindow(hwnd)
    }
}

fn encoded(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

// ------------------------------------------------------------------ ウィンドウ

struct Kakizome {
    hwnd: HWND,
    words: HWND,
    name: HWND,
    surf: Option<Surface>,
    painter: Painter,
    fonts: [HFONT; 2],
    white: HBRUSH,
    sheet: Sheet,
    view: Option<Picture>,
    /// 保存やコピーの結果。字を直したら消える
    told: Option<String>,
    hover: Option<Hit>,
    hits: Hits<Hit>,
}

thread_local! {
    static K: RefCell<Option<Kakizome>> = const { RefCell::new(None) };
    /// 開いた時に入れる言葉
    static NEXT: RefCell<Option<(String, bool)>> = const { RefCell::new(None) };
}

impl Kakizome {
    fn usable(&self) -> bool {
        !self.sheet.words.is_empty() && !self.sheet.words.over()
    }

    fn note(&self) -> String {
        if let Some(t) = &self.told {
            return t.clone();
        }
        let w = &self.sheet.words;
        if w.is_empty() {
            return EMPTY.into();
        }
        if w.over() {
            return format!("8文字×4行（32文字）までです。少し短くしてください（いま {} 文字）。", w.count);
        }
        let have = self.painter.faces.iter().flatten().count();
        if have == 0 {
            return "筆フォントが同梱されていないため、通常のフォントで描いています。".into();
        }
        if self.painter.faces[self.sheet.brush].is_none() {
            return "選んだ筆のフォントが無いため、他の筆で補って描いています。".into();
        }
        match self.view.as_ref().map(|v| v.missing.as_slice()) {
            Some(m) if !m.is_empty() => format!("「{}」は筆フォントに字が無いため、通常のフォントで描いています。", m.iter().take(6).map(String::as_str).collect::<String>()),
            _ => READY.into(),
        }
    }
}

fn with<T>(f: impl FnOnce(&mut Kakizome) -> T) -> Option<T> {
    K.with(|k| k.borrow_mut().as_mut().map(f))
}

fn boxed(r: (f32, f32, f32, f32)) -> D2D_RECT_F {
    rect(r.0, r.1, r.0 + r.2, r.1 + r.3)
}

fn create() -> bool {
    ui::register(CLASS, Some(proc_), true);
    let hwnd = unsafe {
        let wa = ui::work_area(ui::cursor());
        let d = windows::Win32::UI::HiDpi::GetDpiForSystem().max(96) as f32 / 96.0;
        let (ww, wh) = ((W * d).round() as i32, (H * d).round() as i32);
        let (mut x, mut y) = ui::load_pos("kakizome_pos").unwrap_or(((wa.left + wa.right - ww) / 2, (wa.top + wa.bottom - wh) / 2));
        if ui::test_mode() {
            (x, y) = (-32000, -32000);
        }
        let inst = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap_or_default();
        CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST, CLASS, w!("書き初め"), WS_POPUP | WS_CLIPCHILDREN, x, y, ww, wh, None, None, inst, None)
    };
    let (Ok(hwnd), Some(painter)) = (hwnd, Painter::new(&crate::shared::bundle_dir("data").join("fonts"))) else { return false };
    let Some(surf) = Surface::new(hwnd) else { return false };
    let (words, name) = (ui::create_edit(hwnd, ID_WORDS, true), ui::create_edit(hwnd, ID_NAME, false));
    let brush = crate::settings::int_of("kakizome_brush", 0).clamp(0, 2) as usize;
    let sheet = Sheet { words: Words::default(), name: crate::settings::get("kakizome_name").unwrap_or_default(), date: String::new(), brush };
    ui::set_text(name, &sheet.name);
    unsafe {
        // 3行だけの欄なので、縦の帯は出さない (カーソルに付いて動く)
        SetWindowLongW(words, GWL_STYLE, GetWindowLongW(words, GWL_STYLE) & !(WS_VSCROLL.0 as i32));
        for e in [words, name] {
            let _ = SetWindowSubclass(e, Some(field_proc), 1, 0);
        }
        let white = CreateSolidBrush(ui::colorref(0xffffff));
        let k = Kakizome { hwnd, words, name, surf: Some(surf), painter, fonts: Default::default(), white, sheet, view: None, told: None, hover: None, hits: Hits::default() };
        K.with(|s| *s.borrow_mut() = Some(k));
    }
    layout();
    true
}

/// 欄を置く。字の大きさも画面の倍率に合わせる。
fn layout() {
    let Some((hwnd, words, name, old)) = with(|k| (k.hwnd, k.words, k.name, std::mem::take(&mut k.fonts))) else { return };
    let fonts = [ui::edit_font(hwnd, 14.0), ui::edit_font(hwnd, 13.0)];
    ui::set_font(words, fonts[0]);
    ui::set_font(name, fonts[1]);
    let (a, b) = (WORDS_BOX, NAME_BOX);
    ui::place_child(words, rect(a.0 + 6.0, a.1 + 5.0, a.0 + a.2 - 2.0, a.1 + a.3 - 2.0));
    ui::place_child(name, rect(b.0 + 5.0, b.1 + 3.0, b.0 + b.2 - 5.0, b.1 + b.3 - 3.0));
    with(|k| {
        k.fonts = fonts;
        k.view = None;
    });
    for f in old {
        if !f.is_invalid() {
            unsafe {
                let _ = DeleteObject(f);
            }
        }
    }
}

fn invalidate() {
    if let Some(h) = with(|k| k.hwnd) {
        unsafe {
            let _ = InvalidateRect(h, None, false);
        }
    }
    if ui::test_mode() {
        render();
    }
}

fn render() {
    let Some(Some(mut surf)) = with(|k| k.surf.take()) else { return };
    let mut hits = Hits::default();
    with(|k| {
        if k.view.is_none() {
            let d = ui::dpi_of(k.hwnd);
            let (w, h) = kaki::PREVIEW;
            k.view = k.painter.picture(&k.sheet, w, h, ((VIEW.2 * d).round() as u32, (VIEW.3 * d).round() as u32));
        }
        surf.draw("TzkKakizomeWindow", |pen, vw, vh| paint(k, pen, vw, vh, &mut hits));
    });
    with(|k| {
        k.surf = Some(surf);
        k.hits = hits;
    });
}

fn paint(k: &Kakizome, pen: &Pen, vw: f32, vh: f32, hits: &mut Hits<Hit>) {
    let f = |size: f32, bold: bool| ui::text_format(pen.dw, size, bold);
    pen.fill(rect(0.0, 0.0, vw, vh), 0.0, rgba(0xb8b8b8, 1.0));
    pen.fill(rect(1.0, 1.0, vw - 1.0, vh - 1.0), 0.0, rgba(BACK, 1.0));
    if let Some(f) = f(14.0, true) {
        pen.text("書き初め", &f, 18.0, 18.0, 160.0, rgba(INK, 1.0));
    }
    let Some(small) = f(11.0, false) else { return };
    let hint = "半紙に書いて、保存・投稿できます";
    let (tw, _) = pen.measure(hint, &small, 240.0);
    pen.text(hint, &small, 422.0 - tw, 22.0, 240.0, rgba(SUB, 1.0));

    let v = boxed(VIEW);
    for i in 0..6 {
        let g = 6.0 - i as f32;
        pen.fill(rect(v.left - g, v.top - g + 2.0, v.right + g, v.bottom + g + 2.0), g, rgba(0x000000, 0.035));
    }
    if let Some(p) = &k.view {
        unsafe {
            if let Ok(b) = pen.rt.CreateBitmapFromWicBitmap(&p.bmp, None) {
                pen.rt.DrawBitmap(&b, Some(&v), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
            }
        }
    }

    pen.text("言葉（8文字×4行まで。改行で次の行へ）", &small, 18.0, 406.0, 404.0, rgba(INK, 1.0));
    pen.text("名前（任意）", &small, 18.0, 530.0, 76.0, rgba(INK, 1.0));
    for r in [WORDS_BOX, NAME_BOX] {
        let r = boxed(r);
        pen.fill(rect(r.left - 1.0, r.top - 1.0, r.right + 1.0, r.bottom + 1.0), 0.0, rgba(0xc6c6c6, 1.0));
        pen.fill(r, 0.0, rgba(0xffffff, 1.0));
    }

    let (plain, bold) = (f(12.0, false), f(12.0, true));
    for (i, (label, _)) in BRUSHES.iter().enumerate() {
        let x = 16.0 + 138.667 * i as f32;
        let r = rect(x, 490.0, x + 130.667, 516.0);
        let (on, have) = (k.sheet.brush == i, k.painter.faces[i].is_some());
        if on {
            pen.stroke_w(rect(r.left + 1.0, r.top + 1.0, r.right - 1.0, r.bottom - 1.0), 6.0, rgba(BLUE, 1.0), 2.0);
        }
        if let Some(f) = if on { &bold } else { &plain } {
            ui::mac_button(pen, f, label, rect(r.left + 6.0, r.top + 3.0, r.right - 6.0, r.bottom - 3.0), k.hover == Some(Hit::Brush(i)), have);
        }
        if have {
            hits.add(r, Hit::Brush(i));
        }
    }
    let Some(f) = f(12.5, false) else { return };
    for (i, (h, label)) in BUTTONS.iter().enumerate() {
        let x = 16.0 + 83.2 * i as f32;
        let r = rect(x, 562.0, x + 75.2, 590.0);
        let on = *h == Hit::Close || k.usable();
        ui::mac_button(pen, &f, label, rect(r.left + 3.0, r.top + 3.0, r.right - 3.0, r.bottom - 3.0), k.hover == Some(*h), on);
        if on {
            hits.add(r, *h);
        }
    }
    unsafe {
        let _ = small.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
    }
    pen.text(&k.note(), &small, 18.0, 598.0, 404.0, rgba(SUB, 1.0));
}

/// 欄の字を読み直して描く。
fn changed() {
    let Some((words, name)) = with(|k| (k.words, k.name)) else { return };
    let (t, n) = (Words::new(&ui::get_text(words)), ui::get_text(name).trim().to_string());
    let renamed = with(|k| {
        let renamed = k.sheet.name != n;
        k.sheet.words = t;
        k.sheet.name = n.clone();
        k.sheet.date = kaki::date_text(now().0);
        k.view = None;
        k.told = None;
        renamed
    });
    if renamed == Some(true) {
        crate::settings::set("kakizome_name", &n);
    }
    invalidate();
}

fn tell(s: String) {
    crate::diag(&format!("KAKIZOME {s}"));
    with(|k| k.told = Some(s));
    invalidate();
}

fn beep() {
    if !ui::test_mode() {
        unsafe {
            let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONWARNING);
        }
    }
}

fn press(h: Hit) {
    if let Hit::Brush(i) = h {
        with(|k| {
            k.sheet.brush = i;
            k.view = None;
            k.told = None;
        });
        crate::settings::set("kakizome_brush", &i.to_string());
        invalidate();
        return;
    }
    if h == Hit::Close {
        hide();
        return;
    }
    let Some((hwnd, words, true)) = with(|k| (k.hwnd, k.words, k.usable())) else {
        beep();
        return;
    };
    let pic = with(|k| k.painter.full(&k.sheet)).flatten();
    let text = ui::get_text(words);
    match h {
        Hit::Save => match folder().ok_or("ピクチャのフォルダがありません".to_string()).and_then(|d| {
            let body = pic.as_ref().and_then(png).ok_or("画像を作れませんでした")?;
            write(&d, &text, &body).map_err(|e| e.to_string())
        }) {
            Ok(path) => {
                tell(format!("保存しました：{}", path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()));
                crate::maki::say("書き初めを保存しました");
                reveal(&path);
            }
            Err(e) => {
                beep();
                tell(format!("保存できませんでした：{e}"));
            }
        },
        Hit::Copy | Hit::Post => {
            if !pic.is_some_and(|p| copy_image(hwnd, &p)) {
                beep();
                tell("コピーできませんでした。「保存」からファイルで使ってください。".into());
                return;
            }
            if h == Hit::Copy {
                tell("画像をコピーしました。貼り付けて使えます。".into());
                crate::maki::say("書き初めをコピーしました");
                return;
            }
            let url = format!("https://x.com/intent/post?text={}", encoded(TAGS));
            crate::diag(&format!("KAKIZOME open {url}"));
            if ui::test_mode() || ui::open_url(&url) {
                tell("画像をコピーしてXの投稿画面を開きました。投稿欄で貼り付け（Ctrl+V）して投稿してください。".into());
            } else {
                beep();
                tell("画像はコピーしました。Xの投稿画面を開けなかったので、手で開いて貼り付けてください。".into());
            }
        }
        Hit::Share => {
            let path = pic.as_ref().and_then(png).and_then(|b| write(&crate::shared::cache_dir().join(FOLDER), &text, &b).ok());
            let Some(path) = path else {
                beep();
                tell("共有の準備ができませんでした。「保存」か「コピー」を使ってください。".into());
                return;
            };
            if ui::test_mode() {
                return;
            }
            match share(hwnd, &path) {
                Ok(()) => tell("共有先を選んでください。出ない場合は「保存」か「コピー」を使ってください。".into()),
                Err(e) => {
                    crate::diag(&format!("KAKIZOME share {e}"));
                    beep();
                    tell("共有の画面を出せませんでした。「保存」か「コピー」を使ってください。".into());
                }
            }
        }
        _ => {}
    }
}

/// 保存した絵をエクスプローラーで選んで見せる。
fn reveal(path: &Path) {
    if ui::test_mode() {
        return;
    }
    let arg = HSTRING::from(format!("/select,\"{}\"", path.display()));
    unsafe {
        windows::Win32::UI::Shell::ShellExecuteW(None, w!("open"), w!("explorer.exe"), &arg, None, SW_SHOWNORMAL);
    }
}

/// 言葉を入れて開く。composing = 文を打っている途中なので、フォーカスは取らない (取ると未確定の文が確定する)。
pub fn open(text: &str, composing: bool) {
    if K.with(|k| k.borrow().is_none()) && !create() {
        return;
    }
    let Some((hwnd, words)) = with(|k| (k.hwnd, k.words)) else { return };
    let shown = is_visible();
    let text = text.trim().replace("\r\n", "\n").replace('\r', "\n");
    if !text.is_empty() || !shown {
        ui::set_text(words, &text.replace('\n', "\r\n"));
    }
    changed();
    unsafe {
        if composing {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        } else {
            ui::show_frame(hwnd);
            if !ui::test_mode() {
                let _ = SetFocus(words);
            }
        }
        let n = ui::get_text(words).encode_utf16().count();
        SendMessageW(words, EM_SETSEL, WPARAM(n), LPARAM(n as isize));
    }
}

/// 編集セッションの中から開く。セッションが終わってから出す。
pub fn open_later(text: String) {
    if K.with(|k| k.borrow().is_none()) && !create() {
        return;
    }
    NEXT.with(|n| *n.borrow_mut() = Some((text, false)));
    if let Some(h) = with(|k| k.hwnd) {
        unsafe {
            let _ = PostMessageW(h, WM_OPEN, WPARAM(0), LPARAM(0));
        }
    }
}

fn hide() {
    if let Some(h) = with(|k| {
        k.told = None;
        k.hwnd
    }) {
        unsafe {
            let _ = ShowWindow(h, SW_HIDE);
        }
    }
}

pub fn is_visible() -> bool {
    with(|k| k.hwnd).is_some_and(|h| unsafe { IsWindowVisible(h).as_bool() })
}

pub fn destroy() {
    if let Some(h) = with(|k| k.hwnd) {
        unsafe {
            let _ = DestroyWindow(h);
        }
    }
}

/// 試験用: 言葉・名前を入れる、ボタンを押す。
pub fn test(what: &str, arg: &str) {
    let Some((words, name)) = with(|k| (k.words, k.name)) else { return };
    match what {
        "words" => {
            // 複数行の欄は、外から字を替えた時は知らせ (EN_CHANGE) が来ない
            ui::set_text(words, &arg.replace("\\n", "\r\n"));
            changed();
        }
        "name" => ui::set_text(name, arg),
        "brush" => press(Hit::Brush(arg.parse().unwrap_or(0).min(2))),
        "press" => press(BUTTONS[arg.parse::<usize>().unwrap_or(0).min(4)].0),
        // いまの言葉と知らせを文書に入れる
        "type" => {
            let (s, note) = with(|k| (k.sheet.words.rows.concat().concat(), k.note())).unwrap_or_default();
            crate::service::insert_at_selection(&if s.is_empty() { note } else { format!("{s}／{note}") });
        }
        _ => {}
    }
    crate::diag(&format!("KAKIZOME note {} visible={}", with(|k| k.note()).unwrap_or_default(), is_visible()));
}

unsafe extern "system" fn field_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    let ctrl = || GetKeyState(VK_CONTROL.0 as i32) < 0;
    let Some((words, name)) = with(|k| (k.words, k.name)) else { return DefSubclassProc(hwnd, msg, wp, lp) };
    match msg {
        WM_KEYDOWN if wp.0 as u16 == VK_ESCAPE.0 => {
            hide();
            return LRESULT(0);
        }
        WM_KEYDOWN if wp.0 as u16 == VK_RETURN.0 && ctrl() => {
            press(Hit::Save);
            return LRESULT(0);
        }
        WM_KEYDOWN if wp.0 as u16 == VK_TAB.0 => {
            let _ = SetFocus(if hwnd == words { name } else { words });
            return LRESULT(0);
        }
        // Esc・Tab・Ctrl+Enterの字は入れない。名前の欄ではEnterも
        WM_CHAR if matches!(wp.0, 9 | 10 | 27) || (wp.0 == 13 && hwnd == name) => return LRESULT(0),
        WM_PAINT => {
            let r = DefSubclassProc(hwnd, msg, wp, lp);
            if hwnd == name {
                placeholder(hwnd);
            }
            return r;
        }
        WM_SETFOCUS | WM_KILLFOCUS if hwnd == name => {
            let _ = InvalidateRect(hwnd, None, true);
        }
        _ => {}
    }
    DefSubclassProc(hwnd, msg, wp, lp)
}

/// 名前の欄が空で、打っていない時の薄い字。
unsafe fn placeholder(edit: HWND) {
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::UI::Input::KeyboardAndMouse::GetFocus;
    if GetWindowTextLengthW(edit) > 0 || GetFocus() == edit {
        return;
    }
    let Some(font) = with(|k| k.fonts[1]) else { return };
    let dc = GetDC(edit);
    let old = SelectObject(dc, font);
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, ui::colorref(0xb0b0b0));
    let t: Vec<u16> = PLACEHOLDER.encode_utf16().collect();
    let _ = TextOutW(dc, (2.0 * ui::dpi_of(edit)) as i32, 0, &t);
    SelectObject(dc, old);
    ReleaseDC(edit, dc);
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let hit = |x: f32, y: f32| with(|k| k.hits.at(x, y)).flatten();
    match msg {
        WM_OPEN => {
            if let Some((text, composing)) = NEXT.with(|n| n.borrow_mut().take()) {
                open(&text, composing);
            }
            LRESULT(0)
        }
        WM_PAINT => {
            render();
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_NCHITTEST => {
            // ボタンの無い所はどこでもつかんで動かせる
            let mut p = POINT { x: (lp.0 as i16) as i32, y: ((lp.0 >> 16) as i16) as i32 };
            let _ = windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut p);
            let d = ui::dpi_of(hwnd);
            let (x, y) = (p.x as f32 / d, p.y as f32 / d);
            let grab = hit(x, y).is_none() && y < 560.0 && ![WORDS_BOX, NAME_BOX].iter().any(|r| inside(&boxed(*r), x, y));
            LRESULT(if grab { HTCAPTION } else { HTCLIENT } as isize)
        }
        WM_MOUSEACTIVATE => {
            // ボタンを押しただけでは、打っているアプリからフォーカスを取らない
            let mut p = ui::cursor();
            let _ = windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut p);
            let d = ui::dpi_of(hwnd);
            let on = [WORDS_BOX, NAME_BOX].iter().any(|r| inside(&boxed(*r), p.x as f32 / d, p.y as f32 / d));
            LRESULT(if on { MA_ACTIVATE } else { MA_NOACTIVATE } as isize)
        }
        WM_EXITSIZEMOVE => {
            let mut r = RECT::default();
            let _ = GetWindowRect(hwnd, &mut r);
            ui::save_pos("kakizome_pos", r.left, r.top);
            LRESULT(0)
        }
        WM_SETFOCUS => {
            if let Some(e) = with(|k| k.words) {
                let _ = SetFocus(e);
            }
            LRESULT(0)
        }
        WM_CTLCOLOREDIT => ui::edit_colors(wp, 0xffffff, with(|k| k.white).unwrap_or_default()),
        WM_COMMAND => {
            if ((wp.0 >> 16) & 0xffff) as u32 == EN_CHANGE {
                changed();
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            ui::track_leave(hwnd);
            let (x, y) = ui::mouse_dip(hwnd, lp);
            let h = hit(x, y);
            if with(|k| std::mem::replace(&mut k.hover, h) != h) == Some(true) {
                invalidate();
            }
            LRESULT(0)
        }
        ui::WM_MOUSELEAVE => {
            if with(|k| k.hover.take()).flatten().is_some() {
                invalidate();
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = ui::mouse_dip(hwnd, lp);
            if let Some(h) = hit(x, y) {
                press(h);
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let r = &*(lp.0 as *const RECT);
            let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            layout();
            invalidate();
            LRESULT(0)
        }
        WM_CLOSE => {
            hide();
            LRESULT(0)
        }
        WM_DESTROY => {
            if let Some(mut k) = K.with(|k| k.borrow_mut().take()) {
                if let Some(mut s) = k.surf.take() {
                    s.release();
                }
                for f in k.fonts {
                    let _ = DeleteObject(f);
                }
                let _ = DeleteObject(k.white);
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 3つの筆で描ける。筆に無い字 (絵文字) は数えて知らせる。TZK_KAKI_OUTがあれば、本家の絵と比べる絵を書き出す。
    #[test]
    fn pictures() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let p = Painter::new(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/fonts")).unwrap();
        assert!(p.faces.iter().all(Option::is_some));
        let date = kaki::date_text(Date { y: 2026, m: 12, d: 29 });
        let sheet = |text: &str, name: &str, brush| Sheet { words: Words::new(text), name: name.into(), date: date.clone(), brush };
        for brush in 0..3 {
            let pic = p.full(&sheet("謹賀新年\n一陽来復", "鬼瓦ついな", brush)).unwrap();
            assert!(pic.missing.is_empty(), "{:?}", pic.missing);
            assert_eq!(png(&pic).unwrap()[..4], *b"\x89PNG");
            let d = dib(&pic).unwrap();
            assert_eq!(d.len(), 40 + 1024 * 1413 * 4);
            // 左上の画素は紙の色 (青・緑・赤の順)
            assert_eq!(d[40 + 1024 * 1412 * 4..][..3], [0xeb, 0xf7, 0xfb]);
        }
        assert_eq!(p.full(&sheet("春😀夏", "", 0)).unwrap().missing, ["😀"]);
        assert_eq!(encoded("#書 T"), "%23%E6%9B%B8%20T");
        let Some(out) = std::env::var_os("TZK_KAKI_OUT").map(PathBuf::from) else { return };
        for l in std::fs::read_to_string(out.join("list.txt")).unwrap().lines() {
            let f: Vec<&str> = l.split('\t').collect();
            let pic = p.full(&sheet(&f[3].replace("\\n", "\n"), f[2], f[1].parse().unwrap())).unwrap();
            std::fs::write(out.join(format!("{}.png", f[0])), png(&pic).unwrap()).unwrap();
        }
    }
}
