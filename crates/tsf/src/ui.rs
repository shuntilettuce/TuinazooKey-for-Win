//! 道具のウィンドウで共通に使う描き方: Direct2Dの筆 (Pen)、字の形、普通のウィンドウの描き先 (Surface)、
//! 浮きウィンドウのカード (float)、当たり判定 (Hits)、試験用の絵の書き出し。
//!
//! 色は候補ウィンドウと同じ (candwin::theme)。単位はすべてDIP (96 dpiの画素)。

use std::mem::ManuallyDrop;
use std::ops::Deref;
use windows::core::{w, Interface, PCWSTR};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, ValidateRect, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;

pub use crate::candwin::{rgba, theme, Theme};

/// 左の帯や欄の地の色 (紙より少し濃い)

pub fn rect(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: l, top: t, right: r, bottom: b }
}

pub fn inside(r: &D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

/// 試験の時 (TZK_SNAP_DIRがある時) は、ウィンドウを画面の外に出し、前にも出さない。
pub fn test_mode() -> bool {
    std::env::var_os("TZK_SNAP_DIR").is_some()
}

pub fn dpi_of(hwnd: HWND) -> f32 {
    unsafe { GetDpiForWindow(hwnd).max(96) as f32 / 96.0 }
}

/// マウスの位置 (lParam) をDIPに。
pub fn mouse_dip(hwnd: HWND, lp: LPARAM) -> (f32, f32) {
    let d = dpi_of(hwnd);
    ((lp.0 & 0xffff) as i16 as f32 / d, ((lp.0 >> 16) & 0xffff) as i16 as f32 / d)
}

/// 点のある画面の作業領域 (タスクバーを除く)。
pub fn work_area(pt: POINT) -> RECT {
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST), &mut mi);
    }
    mi.rcWork
}

pub fn cursor() -> POINT {
    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    pt
}

/// ウィンドウの種類を1回だけ登録する。icon = このDLLの1番のアイコンを付ける。
pub fn register(name: PCWSTR, proc_: WNDPROC, icon: bool) {
    unsafe {
        let mut wc = WNDCLASSW {
            lpfnWndProc: proc_,
            hInstance: GetModuleHandleW(None).unwrap_or_default().into(),
            lpszClassName: name,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        };
        if icon {
            wc.hIcon = LoadIconW(crate::dll_module(), PCWSTR(1 as *const u16)).unwrap_or_default();
        }
        // 2回目は失敗するが害は無い
        RegisterClassW(&wc);
    }
}

// ------------------------------------------------------------------ 字の形

pub struct Fonts {
    /// 説明12 (折り返す)
    pub desc: IDWriteTextFormat,
}

pub fn fonts(dw: &IDWriteFactory) -> Option<Fonts> {
    let f = |size: f32, weight: DWRITE_FONT_WEIGHT, wrap: bool| -> Option<IDWriteTextFormat> {
        unsafe {
            let f = dw
                .CreateTextFormat(w!("Yu Gothic UI"), None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("ja-jp"))
                .ok()?;
            let _ = f.SetWordWrapping(if wrap { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP });
            Some(f)
        }
    };
    Some(Fonts {
        desc: f(12.0, DWRITE_FONT_WEIGHT_NORMAL, true)?,
    })
}

// ------------------------------------------------------------------ 筆

pub struct Pen<'a> {
    pub rt: &'a ID2D1RenderTarget,
    pub dw: &'a IDWriteFactory,
    pub f: &'a Fonts,
    pub th: Theme,
}

impl Pen<'_> {
    pub fn fill(&self, r: D2D_RECT_F, rad: f32, c: D2D1_COLOR_F) {
        unsafe {
            if let Ok(b) = self.rt.CreateSolidColorBrush(&c, None) {
                if rad > 0.0 {
                    self.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: rad, radiusY: rad }, &b);
                } else {
                    self.rt.FillRectangle(&r, &b);
                }
            }
        }
    }

    /// 太さを決めて縁を描く。
    pub fn stroke_w(&self, r: D2D_RECT_F, rad: f32, c: D2D1_COLOR_F, width: f32) {
        unsafe {
            if let Ok(b) = self.rt.CreateSolidColorBrush(&c, None) {
                self.rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: rad, radiusY: rad }, &b, width, None);
            }
        }
    }

    pub fn line(&self, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, c: D2D1_COLOR_F) {
        unsafe {
            if let Ok(b) = self.rt.CreateSolidColorBrush(&c, None) {
                self.rt.DrawLine(D2D_POINT_2F { x: x0, y: y0 }, D2D_POINT_2F { x: x1, y: y1 }, &b, width, None);
            }
        }
    }

    pub fn circle(&self, x: f32, y: f32, r: f32, c: D2D1_COLOR_F) {
        unsafe {
            if let Ok(b) = self.rt.CreateSolidColorBrush(&c, None) {
                self.rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x, y }, radiusX: r, radiusY: r }, &b);
            }
        }
    }

    /// 折れ線 (手書きの線・印)。丸い端で描く。
    pub fn polyline(&self, pts: &[(f32, f32)], width: f32, c: D2D1_COLOR_F, d2d: &ID2D1Factory) {
        if pts.len() == 1 {
            self.circle(pts[0].0, pts[0].1, width / 2.0, c);
            return;
        }
        unsafe {
            let props = D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                ..Default::default()
            };
            let style = d2d.CreateStrokeStyle(&props, None).ok();
            let Ok(b) = self.rt.CreateSolidColorBrush(&c, None) else { return };
            for w in pts.windows(2) {
                self.rt.DrawLine(D2D_POINT_2F { x: w[0].0, y: w[0].1 }, D2D_POINT_2F { x: w[1].0, y: w[1].1 }, &b, width, style.as_ref());
            }
        }
    }

    pub fn layout(&self, s: &str, f: &IDWriteTextFormat, max_w: f32) -> Option<(IDWriteTextLayout, f32, f32)> {
        let w: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            let l = self.dw.CreateTextLayout(&w, f, max_w.max(1.0), 4000.0).ok()?;
            let mut m = DWRITE_TEXT_METRICS::default();
            l.GetMetrics(&mut m).ok()?;
            Some((l, m.widthIncludingTrailingWhitespace.min(max_w), m.height))
        }
    }

    /// 字を書いて (幅, 高さ) を返す。
    pub fn text(&self, s: &str, f: &IDWriteTextFormat, x: f32, y: f32, max_w: f32, c: D2D1_COLOR_F) -> (f32, f32) {
        let Some((l, w, h)) = self.layout(s, f, max_w) else { return (0.0, 0.0) };
        self.draw(&l, x, y, c);
        (w, h)
    }

    /// 1行に収まらない分を「…」にして書く。
    pub fn text_clip(&self, s: &str, f: &IDWriteTextFormat, x: f32, y: f32, max_w: f32, c: D2D1_COLOR_F) -> (f32, f32) {
        let Some((l, w, h)) = self.layout(s, f, max_w) else { return (0.0, 0.0) };
        unsafe {
            let sign = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
            if let Ok(e) = self.dw.CreateEllipsisTrimmingSign(f) {
                let _ = l.SetTrimming(&sign, &e);
            }
            let _ = l.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        }
        self.draw(&l, x, y, c);
        (w, h)
    }

    /// 矩形の真ん中に書く。
    pub fn text_center(&self, s: &str, f: &IDWriteTextFormat, r: D2D_RECT_F, c: D2D1_COLOR_F) {
        let Some((l, w, h)) = self.layout(s, f, 4000.0) else { return };
        self.draw(&l, (r.left + r.right - w) / 2.0, (r.top + r.bottom - h) / 2.0, c);
    }

    pub fn draw(&self, l: &IDWriteTextLayout, x: f32, y: f32, c: D2D1_COLOR_F) {
        unsafe {
            if let Ok(b) = self.rt.CreateSolidColorBrush(&c, None) {
                self.rt.DrawTextLayout(D2D_POINT_2F { x, y }, l, &b, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
            }
        }
    }

    pub fn measure(&self, s: &str, f: &IDWriteTextFormat, max_w: f32) -> (f32, f32) {
        self.layout(s, f, max_w).map(|(_, w, h)| (w, h)).unwrap_or((0.0, 0.0))
    }

    /// 絵を矩形に描く (縦横の比は呼ぶ側が合わせる)。
    pub fn image(&self, i: Img, tint: u32, r: D2D_RECT_F, opacity: f32) {
        let rt = self.rt.as_raw() as usize;
        let key = (rt, i, tint);
        let mut b = D2D_IMAGES.with(|m| m.borrow().get(&key).map(|k| (**k).clone()));
        if b.is_none() {
            let Some(src) = image(i, tint) else { return };
            let Ok(made) = (unsafe { self.rt.CreateBitmapFromWicBitmap(&src, None) }) else { return };
            D2D_IMAGES.with(|m| m.borrow_mut().insert(key, Keep::new(made.clone())));
            b = Some(made);
        }
        unsafe {
            self.rt.DrawBitmap(b.as_ref(), Some(&r), opacity, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
        }
    }

    // ---- よく使う部品

    /// 縦の送りの印 (右端の細い棒)。
    pub fn scrollbar(&self, x: f32, top: f32, h: f32, scroll: f32, content: f32) {
        if content <= h {
            return;
        }
        let frac = h / content;
        let y = top + scroll / content * h;
        self.fill(rect(x, y + 3.0, x + 3.0, y + frac * h - 3.0), 1.5, rgba(self.th.sub, 0.45));
    }
}

// ------------------------------------------------------------------ 絵 (DLLに埋め込んだPNG)

/// 埋め込んだ絵。素材はMac版からxtask mac-assetsで取り出したもの (crates/tsf/res/mac)。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Img {
    /// 日本語入力の印 (塗りつぶし)
    ModeJa,
    /// 英字の印 (塗りつぶし)
    ModeEn,
    /// 打っているついなちゃん (言い換え案のパネル)
    Tuina,
    /// 巻物が消える時の煙 (Mac版の20fpsのコマを背景差分で抜いたもの)
    Smoke(u8),
}

const SMOKE_PNG: [&[u8]; 12] = [
    include_bytes!("../res/smoke/s00.png"),
    include_bytes!("../res/smoke/s01.png"),
    include_bytes!("../res/smoke/s02.png"),
    include_bytes!("../res/smoke/s03.png"),
    include_bytes!("../res/smoke/s04.png"),
    include_bytes!("../res/smoke/s05.png"),
    include_bytes!("../res/smoke/s06.png"),
    include_bytes!("../res/smoke/s07.png"),
    include_bytes!("../res/smoke/s08.png"),
    include_bytes!("../res/smoke/s09.png"),
    include_bytes!("../res/smoke/s10.png"),
    include_bytes!("../res/smoke/s11.png"),
];

fn img_bytes(i: Img) -> &'static [u8] {
    match i {
        Img::ModeJa => include_bytes!("../res/mac/tsu_fill_32.png"),
        Img::ModeEn => include_bytes!("../res/mac/t_fill_32.png"),
        Img::Tuina => include_bytes!("../res/mac/tuina_typing.png"),
        Img::Smoke(n) => SMOKE_PNG[(n as usize).min(SMOKE_PNG.len() - 1)],
    }
}

thread_local! {
    static IMAGES: std::cell::RefCell<std::collections::HashMap<(Img, u32), windows::Win32::Graphics::Imaging::IWICBitmap>> = std::cell::RefCell::new(Default::default());
    /// 描き先ごとに一度作った D2D の絵。20fps で同じコマを何度も貼るので作り直さない。
    static D2D_IMAGES: std::cell::RefCell<std::collections::HashMap<(usize, Img, u32), Keep<ID2D1Bitmap>>> = std::cell::RefCell::new(Default::default());
}

/// 絵を乗算済みBGRAで読む (一度読んだものは覚える)。tint = 形はそのままに色を塗り替える (0 = そのまま)。
pub fn image(i: Img, tint: u32) -> Option<windows::Win32::Graphics::Imaging::IWICBitmap> {
    use windows::Win32::Graphics::Imaging::*;
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    if let Some(b) = IMAGES.with(|m| m.borrow().get(&(i, tint)).cloned()) {
        return Some(b);
    }
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let stream = wic.CreateStream().ok()?;
        stream.InitializeFromMemory(img_bytes(i)).ok()?;
        let dec = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad).ok()?;
        let fr = dec.GetFrame(0).ok()?;
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(&fr, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let mut bmp = wic.CreateBitmapFromSource(&conv, WICBitmapCacheOnLoad).ok()?;
        if tint != 0 {
            let (mut w, mut h) = (0u32, 0u32);
            bmp.GetSize(&mut w, &mut h).ok()?;
            let mut px = vec![0u8; (w * h * 4) as usize];
            bmp.CopyPixels(std::ptr::null(), w * 4, &mut px).ok()?;
            let (r, g, b) = ((tint >> 16) & 0xff, (tint >> 8) & 0xff, tint & 0xff);
            for c in px.chunks_exact_mut(4) {
                // 白い所 (字) は白のまま、色の所だけ塗り替える
                let a = c[3] as u32;
                if a == 0 {
                    continue;
                }
                let white = (c[0] as u32 + c[1] as u32 + c[2] as u32) * 255 / (3 * a) > 200;
                if !white {
                    c[0] = (b * a / 255) as u8;
                    c[1] = (g * a / 255) as u8;
                    c[2] = (r * a / 255) as u8;
                }
            }
            bmp = wic.CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat32bppPBGRA, w * 4, &px).ok()?;
        }
        IMAGES.with(|m| m.borrow_mut().insert((i, tint), bmp.clone()));
        Some(bmp)
    }
}

// ------------------------------------------------------------------ 当たり判定

/// 描いた時に「どこを押すと何か」を覚えておく。
pub struct Hits<T: Copy + PartialEq> {
    list: Vec<(D2D_RECT_F, T)>,
}

impl<T: Copy + PartialEq> Default for Hits<T> {
    fn default() -> Self {
        Hits { list: Vec::new() }
    }
}

impl<T: Copy + PartialEq> Hits<T> {
    pub fn clear(&mut self) {
        self.list.clear();
    }
    pub fn add(&mut self, r: D2D_RECT_F, t: T) {
        self.list.push((r, t));
    }
    /// その印の矩形 (後から足したもの)。
    pub fn rect_of(&self, t: T) -> Option<D2D_RECT_F> {
        self.list.iter().rev().find(|(_, x)| *x == t).map(|(r, _)| *r)
    }
    /// 後から足したものが上。
    pub fn at(&self, x: f32, y: f32) -> Option<T> {
        self.list.iter().rev().find(|(r, _)| inside(r, x, y)).map(|(_, t)| *t)
    }
}

/// Direct2Dの部品を持つ入れ物。使い終われば普通に解放するが、アプリが終わる途中では解放しない。
/// アプリの終わりには、ほかのスレッドとD3Dが先に止まってからスレッドの変数が片付けられる。そこで解放すると、
/// GPUの無いPC (CPUで描く) ではアプリごと0xC000000Dで落ちる。メモリはWindowsが片付ける。
pub struct Keep<T>(ManuallyDrop<T>);

impl<T> Keep<T> {
    pub fn new(v: T) -> Keep<T> {
        Keep(ManuallyDrop::new(v))
    }
}

impl<T> Deref for Keep<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T> Drop for Keep<T> {
    fn drop(&mut self) {
        #[link(name = "ntdll", kind = "raw-dylib")]
        extern "system" {
            fn RtlDllShutdownInProgress() -> u8;
        }
        unsafe {
            if RtlDllShutdownInProgress() == 0 {
                ManuallyDrop::drop(&mut self.0);
            }
        }
    }
}

/// 描き先の種類。TZK_SOFT_DRAWがある時は、GPUの無いPCと同じくCPUで描く (試験用)。
pub fn target_type() -> D2D1_RENDER_TARGET_TYPE {
    static SOFT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *SOFT.get_or_init(|| std::env::var_os("TZK_SOFT_DRAW").is_some()) {
        D2D1_RENDER_TARGET_TYPE_SOFTWARE
    } else {
        D2D1_RENDER_TARGET_TYPE_DEFAULT
    }
}

// ------------------------------------------------------------------ 普通のウィンドウの描き先

pub struct Surface {
    pub hwnd: HWND,
    pub d2d: Keep<ID2D1Factory>,
    pub dw: IDWriteFactory,
    rt: Option<Keep<ID2D1HwndRenderTarget>>,
    fonts: Option<Fonts>,
}

impl Surface {
    pub fn new(hwnd: HWND) -> Option<Surface> {
        unsafe {
            let d2d = D2D1CreateFactory::<ID2D1Factory>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
            let dw = DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED).ok()?;
            let fonts = fonts(&dw);
            Some(Surface { hwnd, d2d: Keep::new(d2d), dw, rt: None, fonts })
        }
    }

    /// ウィンドウの中の大きさ (DIP)。
    pub fn size(&self) -> (f32, f32) {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut rc);
        }
        let d = dpi_of(self.hwnd);
        (rc.right as f32 / d, rc.bottom as f32 / d)
    }

    /// 描く。fは (筆, 幅, 高さ) を受け取る。試験の時は同じ絵をBMPにも書く (ウィンドウの種類の名前で)。
    pub fn draw(&mut self, name: &str, mut f: impl FnMut(&Pen, f32, f32)) {
        unsafe {
            let mut rc = RECT::default();
            let _ = GetClientRect(self.hwnd, &mut rc);
            let size = D2D_SIZE_U { width: rc.right.max(1) as u32, height: rc.bottom.max(1) as u32 };
            if self.rt.is_none() {
                let props = D2D1_RENDER_TARGET_PROPERTIES { r#type: target_type(), dpiX: 96.0, dpiY: 96.0, ..Default::default() };
                let hp = D2D1_HWND_RENDER_TARGET_PROPERTIES { hwnd: self.hwnd, pixelSize: size, presentOptions: D2D1_PRESENT_OPTIONS_NONE };
                self.rt = self.d2d.CreateHwndRenderTarget(&props, &hp).ok().map(Keep::new);
            }
            let Some(rt) = self.rt.as_ref().map(|r| (**r).clone()) else { return };
            let Some(fonts) = self.fonts.as_ref() else { return };
            let _ = rt.Resize(&size);
            let d = dpi_of(self.hwnd);
            let (vw, vh) = (rc.right as f32 / d, rc.bottom as f32 / d);
            let th = theme();
            rt.BeginDraw();
            rt.SetTransform(&Matrix3x2 { M11: d, M22: d, ..Default::default() });
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            rt.Clear(Some(&rgba(th.paper, 1.0)));
            let pen = Pen { rt: &rt, dw: &self.dw, f: fonts, th };
            f(&pen, vw, vh);
            let lost = rt.EndDraw(None, None).is_err();
            let _ = ValidateRect(self.hwnd, None);
            if test_mode() {
                snapshot(&self.d2d, &self.dw, fonts, name, vw, vh, |pen| f(pen, vw, vh));
            }
            if lost {
                // 描き先が失われた (画面の設定が変わった など): 次に作り直す
                self.release();
            }
        }
    }

    pub fn release(&mut self) {
        self.rt = None;
    }
}

/// 試験用: WICのビットマップに描いて、TZK_SNAP_DIRにBMPで書き出す。
fn snapshot(d2d: &ID2D1Factory, dw: &IDWriteFactory, fonts: &Fonts, name: &str, vw: f32, vh: f32, mut f: impl FnMut(&Pen)) {
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
    use windows::Win32::Graphics::Imaging::*;
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    unsafe {
        let (w, h) = (vw.ceil() as u32, vh.ceil() as u32);
        let Ok(wic) = CoCreateInstance::<_, IWICImagingFactory>(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) else { return };
        let Ok(bmp) = wic.CreateBitmap(w, h, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad) else { return };
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        let Ok(rt) = d2d.CreateWicBitmapRenderTarget(&bmp, &props) else { return };
        let th = theme();
        rt.BeginDraw();
        rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        rt.Clear(Some(&rgba(th.paper, 1.0)));
        f(&Pen { rt: &rt, dw, f: fonts, th });
        let _ = rt.EndDraw(None, None);
        let r = WICRect { X: 0, Y: 0, Width: w as i32, Height: h as i32 };
        let Ok(lock) = bmp.Lock(&r, WICBitmapLockRead.0 as u32) else { return };
        let mut size = 0u32;
        let mut ptr = std::ptr::null_mut();
        if lock.GetDataPointer(&mut size, &mut ptr).is_err() {
            return;
        }
        let stride = lock.GetStride().unwrap_or(w * 4) as usize;
        let mut px = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h as usize {
            px.extend_from_slice(std::slice::from_raw_parts(ptr.add(y * stride), w as usize * 4));
        }
        crate::candwin::write_bmp(name, &px, w as i32, h as i32);
    }
}

/// 普通のウィンドウ (題名・閉じる・大きさを変える) を、画面の真ん中に作る。w, hは中の大きさ (DIP)。
pub fn create_frame(class: PCWSTR, title: &str, w: f32, h: f32, ex: WINDOW_EX_STYLE) -> Option<HWND> {
    unsafe {
        let wa = work_area(cursor());
        let d = windows::Win32::UI::HiDpi::GetDpiForSystem().max(96) as f32 / 96.0;
        let style = WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN;
        let mut rc = RECT { left: 0, top: 0, right: (w * d) as i32, bottom: (h * d) as i32 };
        let _ = AdjustWindowRectEx(&mut rc, style, false, ex);
        let (ww, wh) = (rc.right - rc.left, rc.bottom - rc.top);
        let (mut x, mut y) = ((wa.left + wa.right - ww) / 2, (wa.top + wa.bottom - wh) / 2);
        if test_mode() {
            x = -32000;
            y = -32000;
        }
        let t = windows::core::HSTRING::from(title);
        CreateWindowExW(ex, class, &t, style, x, y, ww, wh, None, None, GetModuleHandleW(None).unwrap_or_default(), None).ok()
    }
}

/// 普通のウィンドウを出す。試験の時は前に出さない (使っている人のフォーカスを取らない)。
pub fn show_frame(hwnd: HWND) {
    unsafe {
        if test_mode() {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        } else {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

// ------------------------------------------------------------------ 浮きウィンドウ

pub const SHADOW: f32 = 10.0;

/// フォーカスを取らない浮きウィンドウ (層のウィンドウ)。
pub fn create_float(class: PCWSTR) -> Option<HWND> {
    unsafe {
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class,
            w!(""),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            GetModuleHandleW(None).unwrap_or_default(),
            None,
        )
        .ok()
    }
}

/// 浮きウィンドウにカードを描いて出す。(x, y) はカードの左上 (画面の物理画素)、w, hはカードの大きさ (DIP)。
/// fはカードの左上を原点にして描く。
pub fn float(hwnd: HWND, gfx: &crate::candwin::Gfx, fonts: &Fonts, x: i32, y: i32, w: f32, h: f32, f: impl FnMut(&Pen)) {
    float_with(hwnd, gfx, fonts, x, y, w, h, true, f)
}

/// floatと同じ。card = falseならカード (地と影) を描かず、fが地から描く (巻物など)。
pub fn float_with(hwnd: HWND, gfx: &crate::candwin::Gfx, fonts: &Fonts, x: i32, y: i32, w: f32, h: f32, card: bool, mut f: impl FnMut(&Pen)) {
    let d = dpi_of(hwnd);
    let sh = (SHADOW * d) as i32;
    let (pw, ph) = (((w + SHADOW * 2.0) * d).ceil() as i32, ((h + SHADOW * 2.0) * d).ceil() as i32);
    let (x, y) = if test_mode() { (-32000, -32000) } else { (x - sh, y - sh) };
    let th = theme();
    crate::candwin::present(hwnd, gfx, x, y, pw, ph, |rt, _| unsafe {
        if card {
            crate::candwin::card(rt, &th, SHADOW, SHADOW, SHADOW + w, SHADOW + h);
        }
        let mut m = Matrix3x2::default();
        rt.GetTransform(&mut m);
        let moved = Matrix3x2 { M31: m.M31 + SHADOW * m.M11, M32: m.M32 + SHADOW * m.M22, ..m };
        rt.SetTransform(&moved);
        let base: &ID2D1RenderTarget = rt;
        f(&Pen { rt: base, dw: &gfx.dw, f: fonts, th });
        rt.SetTransform(&m);
    });
    unsafe {
        if !float_hidden(hwnd) {
            let _ = SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
    }
}

/// 浮きウィンドウのカードの左上 (物理画素)。
pub fn float_origin(hwnd: HWND) -> (i32, i32) {
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(hwnd, &mut r);
    }
    let sh = (SHADOW * dpi_of(hwnd)) as i32;
    (r.left + sh, r.top + sh)
}

/// 浮きウィンドウの中のマウスの位置を、カードの左上からのDIPに。
pub fn float_mouse(hwnd: HWND, lp: LPARAM) -> (f32, f32) {
    let (x, y) = mouse_dip(hwnd, lp);
    (x - SHADOW, y - SHADOW)
}

pub const WM_MOUSELEAVE: u32 = 0x02A3;

/// マウスがウィンドウから出た時にWM_MOUSELEAVEを受け取る (なぞっている印を消すため)。
pub fn track_leave(hwnd: HWND) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
    let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
    unsafe {
        let _ = TrackMouseEvent(&mut t);
    }
}

/// 掴んで動かす: 押した所 (画面の画素) とその時のカードの左上。
#[derive(Clone, Copy, Default)]
pub struct Drag {
    pub from: Option<(POINT, (i32, i32))>,
}

impl Drag {
    pub fn start(&mut self, hwnd: HWND) {
        self.from = Some((cursor(), float_origin(hwnd)));
        unsafe {
            windows::Win32::UI::Input::KeyboardAndMouse::SetCapture(hwnd);
        }
    }
    /// 動かした先のカードの左上。
    pub fn moved(&self) -> Option<(i32, i32)> {
        let (p0, (x0, y0)) = self.from?;
        let p = cursor();
        Some((x0 + p.x - p0.x, y0 + p.y - p0.y))
    }
    pub fn end(&mut self) -> bool {
        let was = self.from.take().is_some();
        if was {
            unsafe {
                let _ = windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();
            }
        }
        was
    }
}

/// ウィンドウの位置を設定に覚える・読む ("x,y")。
pub fn save_pos(key: &str, x: i32, y: i32) {
    crate::settings::set(key, &format!("{x},{y}"));
}

pub fn load_pos(key: &str) -> Option<(i32, i32)> {
    let v = crate::settings::get(key)?;
    let (a, b) = v.split_once(',')?;
    let p = (a.trim().parse().ok()?, b.trim().parse().ok()?);
    // 外した画面に残っていたら使わない
    let wa = work_area(POINT { x: p.0, y: p.1 });
    (p.0 >= wa.left - 40 && p.0 < wa.right - 40 && p.1 >= wa.top - 10 && p.1 < wa.bottom - 40).then_some(p)
}

// ------------------------------------------------------------------ 字を打つ欄 (WindowsのEDIT)

/// 欄の字の形 (Yu Gothic UI、sizeはDIP)。
pub fn edit_font(hwnd: HWND, size: f32) -> windows::Win32::Graphics::Gdi::HFONT {
    use windows::Win32::Graphics::Gdi::*;
    let px = (size * dpi_of(hwnd)).round() as i32;
    unsafe {
        CreateFontW(-px, 0, 0, 0, FW_NORMAL.0 as i32, 0, 0, 0, DEFAULT_CHARSET.0 as u32, OUT_DEFAULT_PRECIS.0 as u32, 0, CLEARTYPE_QUALITY.0 as u32, DEFAULT_PITCH.0 as u32, w!("Yu Gothic UI"))
    }
}

/// 0xRRGGBBをGDIの色に。
pub fn colorref(rgb: u32) -> windows::Win32::Foundation::COLORREF {
    windows::Win32::Foundation::COLORREF(((rgb & 0xff) << 16) | (rgb & 0xff00) | ((rgb >> 16) & 0xff))
}

/// 枠の無いEDITを作る。multi = 複数行。
pub fn create_edit(parent: HWND, id: usize, multi: bool) -> HWND {
    const ES_MULTILINE: u32 = 0x0004;
    const ES_AUTOVSCROLL: u32 = 0x0040;
    const ES_AUTOHSCROLL: u32 = 0x0080;
    const ES_WANTRETURN: u32 = 0x1000;
    let style = WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | if multi { ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN | WS_VSCROLL.0 } else { ES_AUTOHSCROLL };
    unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("EDIT"),
            w!(""),
            WINDOW_STYLE(style),
            0,
            0,
            10,
            10,
            parent,
            HMENU(id as *mut core::ffi::c_void),
            GetModuleHandleW(None).unwrap_or_default(),
            None,
        )
        .unwrap_or_default()
    }
}

/// 子のウィンドウをDIPの矩形に置く。
pub fn place_child(child: HWND, r: D2D_RECT_F) {
    let d = dpi_of(child);
    unsafe {
        let _ = SetWindowPos(
            child,
            None,
            (r.left * d).round() as i32,
            (r.top * d).round() as i32,
            ((r.right - r.left) * d).round() as i32,
            ((r.bottom - r.top) * d).round() as i32,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

pub fn get_text(h: HWND) -> String {
    unsafe {
        let n = GetWindowTextLengthW(h).max(0) as usize;
        let mut buf = vec![0u16; n + 1];
        let got = GetWindowTextW(h, &mut buf);
        String::from_utf16_lossy(&buf[..got.max(0) as usize])
    }
}

pub fn set_text(h: HWND, s: &str) {
    let t = windows::core::HSTRING::from(s);
    unsafe {
        let _ = SetWindowTextW(h, &t);
    }
}

/// 浮きウィンドウを出す。描き直しても出し直さない印を消す。
pub fn show_float(hwnd: HWND) {
    HIDDEN.with(|h| h.borrow_mut().remove(&(hwnd.0 as isize)));
}

/// 浮きウィンドウを隠す。以後、描き直しても出さない (WM_MOUSELEAVEなどの描き直しで戻らないように)。
pub fn hide_float(hwnd: HWND) {
    HIDDEN.with(|h| h.borrow_mut().insert(hwnd.0 as isize));
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
}

thread_local! {
    /// 隠した浮きウィンドウ (HWNDの値)。描き直しの時のSWP_SHOWWINDOWを止める。
    static HIDDEN: std::cell::RefCell<std::collections::HashSet<isize>> = std::cell::RefCell::new(Default::default());
}

fn float_hidden(hwnd: HWND) -> bool {
    HIDDEN.with(|h| h.borrow().contains(&(hwnd.0 as isize)))
}

/// 浮きウィンドウを隠しているか (描き直しで出さないため)。
pub fn is_float_hidden(hwnd: HWND) -> bool {
    float_hidden(hwnd)
}

/// 試験用: クラス名のウィンドウが表示されているか。
pub fn test_visible_class(class: PCWSTR) -> bool {
    unsafe {
        match FindWindowW(class, None) {
            Ok(h) => IsWindowVisible(h).as_bool(),
            Err(_) => false,
        }
    }
}

/// 試験用: クラス名のウィンドウに、実際のマウスの押し (左ボタン) をDIPの位置で送る。
pub fn test_click_class(class: PCWSTR, x: f32, y: f32) -> bool {
    let Ok(hwnd) = (unsafe { FindWindowW(class, None) }) else { return false };
    let d = dpi_of(hwnd);
    let cx = ((x + SHADOW) * d) as i32;
    let cy = ((y + SHADOW) * d) as i32;
    let lp = LPARAM(((cx & 0xffff) | (cy << 16)) as isize);
    unsafe {
        PostMessageW(hwnd, WM_LBUTTONDOWN, WPARAM(1), lp);
        PostMessageW(hwnd, WM_LBUTTONUP, WPARAM(0), lp);
    }
    true
}

/// 試験用: クラス名のウィンドウにWM_CLOSEを送る (題名の ✕ を押したのと同じ)。
pub fn test_close_class(class: PCWSTR) -> bool {
    let Ok(hwnd) = (unsafe { FindWindowW(class, None) }) else { return false };
    unsafe {
        PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
    }
    true
}

/// 試験用: クラス名のウィンドウに「マウスが離れた」を送る (描き直しのきっかけ)。
pub fn test_leave_class(class: PCWSTR) -> bool {
    let Ok(hwnd) = (unsafe { FindWindowW(class, None) }) else { return false };
    unsafe {
        PostMessageW(hwnd, WM_MOUSELEAVE, WPARAM(0), LPARAM(0));
    }
    true
}

pub fn set_font(h: HWND, font: windows::Win32::Graphics::Gdi::HFONT) {
    unsafe {
        SendMessageW(h, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
    }
}

/// WM_CTLCOLOREDITの返事: 紙の色の地と墨の字。brushは呼ぶ側が持っておく。
pub fn edit_colors(wp: WPARAM, bg: u32, brush: windows::Win32::Graphics::Gdi::HBRUSH) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::Graphics::Gdi::{SetBkColor, SetTextColor, HDC};
    let hdc = HDC(wp.0 as *mut core::ffi::c_void);
    unsafe {
        SetTextColor(hdc, colorref(theme().ink));
        SetBkColor(hdc, colorref(bg));
    }
    windows::Win32::Foundation::LRESULT(brush.0 as isize)
}

/// その名前の字体が入っているか (Segoe Fluent IconsはWindows 11から)。
pub fn has_font(name: &str) -> bool {
    unsafe {
        let Ok(dw) = DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) else { return false };
        let mut c = None;
        if dw.GetSystemFontCollection(&mut c, false).is_err() {
            return false;
        }
        let Some(c) = c else { return false };
        let mut idx = 0u32;
        let mut exists = windows::Win32::Foundation::BOOL(0);
        let _ = c.FindFamilyName(&windows::core::HSTRING::from(name), &mut idx, &mut exists);
        exists.as_bool()
    }
}

/// macOSのパネルの地: #ececec、角は四角、周りに薄い影 (とらのまき・手書き・絵文字)。
pub fn mac_panel(pen: &Pen, w: f32, h: f32) {
    for i in 0..5 {
        let g = 5.0 - i as f32;
        pen.fill(rect(-g, -g + 2.0, w + g, h + g + 2.0), g, rgba(0x000000, 0.025));
    }
    pen.fill(rect(0.0, 0.0, w, h), 0.0, rgba(0xececec, 1.0));
}

/// macOSの白いボタン (下に薄い影、角の丸み5)。字は真ん中。
pub fn mac_button(pen: &Pen, f: &IDWriteTextFormat, label: &str, r: D2D_RECT_F, hot: bool, enabled: bool) {
    pen.fill(rect(r.left - 0.5, r.top - 0.5, r.right + 0.5, r.bottom + 1.0), 5.5, rgba(0x000000, 0.17));
    pen.fill(r, 5.0, rgba(if hot && enabled { 0xf2f2f2 } else { 0xffffff }, 1.0));
    pen.text_center(label, f, r, rgba(0x242424, if enabled { 1.0 } else { 0.35 }));
}

/// 画面の既定の書体。
pub const UI_FONT: &str = "Yu Gothic UI";

/// Yu Gothic UIの1行の書式 (Mac版に合わせた大きさの字をウィンドウごとに作る)。
pub fn text_format(dw: &IDWriteFactory, size: f32, bold: bool) -> Option<IDWriteTextFormat> {
    text_format_face(dw, UI_FONT, size, bold)
}

/// 太さを細かく決めての1行の書式。
pub fn text_format_weight(dw: &IDWriteFactory, size: f32, weight: DWRITE_FONT_WEIGHT) -> Option<IDWriteTextFormat> {
    unsafe {
        let name = windows::core::HSTRING::from(UI_FONT);
        let f = dw.CreateTextFormat(&name, None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("ja-jp")).ok()?;
        let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        Some(f)
    }
}

/// 書体を選んでの1行の書式。等幅 (Mac版のSF Monoに当たる) もここで作る。
pub fn text_format_face(dw: &IDWriteFactory, family: &str, size: f32, bold: bool) -> Option<IDWriteTextFormat> {
    unsafe {
        let weight = if bold { DWRITE_FONT_WEIGHT_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL };
        let name = windows::core::HSTRING::from(family);
        let f = dw.CreateTextFormat(&name, None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("ja-jp")).ok()?;
        let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        Some(f)
    }
}

/// 既定のブラウザで開く。開けなければfalse。
pub fn open_url(url: &str) -> bool {
    let u = windows::core::HSTRING::from(url);
    // 32以下は失敗
    unsafe { windows::Win32::UI::Shell::ShellExecuteW(None, w!("open"), &u, None, None, SW_SHOWNORMAL).0 as isize > 32 }
}

/// 文字列をクリップボードに入れる。
pub fn copy_text(s: &str) {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
    use windows::Win32::System::Ole::CF_UNICODETEXT;
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    unsafe {
        if OpenClipboard(None).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        let w: Vec<u16> = s.encode_utf16().chain(Some(0)).collect();
        let bytes = w.len() * 2;
        if let Ok(h) = GlobalAlloc(GMEM_MOVEABLE, bytes) {
            let p = GlobalLock(h);
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(w.as_ptr() as *const u8, p as *mut u8, bytes);
                let _ = GlobalUnlock(h);
                let _ = SetClipboardData(CF_UNICODETEXT.0 as u32, HANDLE(h.0));
            }
        }
        let _ = CloseClipboard();
    }
}

/// Windowsの通知 (通知領域の吹き出し) を出す。Mac版の「Macの通知にも出す」に当たる。
pub fn balloon(title: &str, text: &str) {
    use windows::Win32::UI::Shell::*;
    let Some(hwnd) = create_float(w!("TuinazookeyNotify")).or_else(|| {
        register(w!("TuinazookeyNotify"), None, false);
        create_float(w!("TuinazookeyNotify"))
    }) else {
        return;
    };
    unsafe {
        let _ = Shell_NotifyIconW(NIM_ADD, &notice_data(hwnd, title, text));
        // 少し後に消す (通知センターには残る)
        let h = hwnd.0 as isize;
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(8));
            notice_remove(HWND(h as *mut core::ffi::c_void));
        });
    }
}

const NOTICE_ID: u32 = 0x7a6b;

/// Windowsの通知の中身。
pub fn notice_data(hwnd: HWND, title: &str, text: &str) -> windows::Win32::UI::Shell::NOTIFYICONDATAW {
    use windows::Win32::UI::Shell::*;
    let mut nid = NOTIFYICONDATAW { cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32, uID: NOTICE_ID, hWnd: hwnd, uFlags: NIF_INFO | NIF_ICON | NIF_TIP, ..Default::default() };
    nid.hIcon = crate::langbar::icon(true);
    // 32bit版では詰めた構造体なので、いったん手元に写して書く
    fn fill<const N: usize>(src: &str) -> [u16; N] {
        let mut a = [0u16; N];
        for (d, s) in a.iter_mut().take(N - 1).zip(src.encode_utf16()) {
            *d = s;
        }
        a
    }
    nid.szInfoTitle = fill(title);
    nid.szInfo = fill(text);
    nid.szTip = fill("TuinazooKey");
    nid
}

pub fn notice_remove(hwnd: HWND) {
    use windows::Win32::UI::Shell::*;
    let nid = NOTIFYICONDATAW { cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32, uID: NOTICE_ID, hWnd: hwnd, ..Default::default() };
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

/// いま通知を出してよいか。全画面のゲームや発表の最中と、画面を離れている間は出さない。
pub fn can_notify() -> bool {
    use windows::Win32::UI::Shell::*;
    let no = [QUNS_NOT_PRESENT, QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN, QUNS_PRESENTATION_MODE];
    test_mode() || unsafe { SHQueryUserNotificationState() }.map_or(true, |s| !no.contains(&s))
}

/// いまキーを受けている欄がパスワードの欄か (EDITのES_PASSWORD)。
pub fn focus_is_password() -> bool {
    unsafe {
        let mut gi = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        if GetGUIThreadInfo(0, &mut gi).is_err() || gi.hwndFocus.0.is_null() {
            return false;
        }
        let mut cls = [0u16; 64];
        let n = GetClassNameW(gi.hwndFocus, &mut cls) as usize;
        let name = String::from_utf16_lossy(&cls[..n]).to_ascii_lowercase();
        name.contains("edit") && (GetWindowLongW(gi.hwndFocus, GWL_STYLE) as u32 & 0x20) != 0
    }
}

