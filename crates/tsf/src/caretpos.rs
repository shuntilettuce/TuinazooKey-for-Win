//! 候補ウィンドウを出す位置を、TSF (GetTextExt) で取れなかった時の代わり。
//! shunti IMEの docs/WINDOWS_CANDIDATE_POSITION.md と同じ順に試す。
//!
//! 1. Win32のキャレット (GetGUIThreadInfo)
//! 2. IMM32の候補ウィンドウ・入力ウィンドウの位置 (古いIMM32のアプリ)
//! 3. MSAAのキャレット (Chromium・Electron)
//! 4. 同じトップレベル窓で最後に取れた位置 (Firefoxなど、配置が決まるまで何も教えないアプリ)
//! 5. 窓の下の方の左寄り (入力欄の窓が無ければ、前にある窓の)
//! 6. マウスの少し下 (最後の手段。画面の左上の隅には出さない)

use std::cell::RefCell;
use windows::core::Interface;
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{ClientToScreen, MapWindowPoints};
use windows::Win32::UI::Accessibility::{AccessibleObjectFromWindow, IAccessible};
use windows::Win32::UI::Input::Ime::{ImmGetCandidateWindow, ImmGetCompositionWindow, ImmGetContext, ImmReleaseContext, CANDIDATEFORM, CFS_CANDIDATEPOS, CFS_EXCLUDE, CFS_POINT, CFS_RECT, COMPOSITIONFORM};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetAncestor, GetGUIThreadInfo, GetWindowRect, GA_ROOT, GUITHREADINFO, OBJID_CARET};

thread_local! {
    /// トップレベル窓ごとに、最後に取れた位置 (新しい順に少しだけ)
    static LAST: RefCell<Vec<(isize, RECT)>> = const { RefCell::new(Vec::new()) };
}

/// 使える四角か。空と、(0,0) に張り付いたもの (取れなかったのに S_OK を返すアプリ) は使わない。
pub fn usable(r: &RECT) -> bool {
    let empty = r.right <= r.left && r.bottom <= r.top;
    let origin = r.left == 0 && r.top == 0 && r.right <= 1 && r.bottom <= 1;
    !empty && !origin
}

pub fn root_of(hwnd: HWND) -> HWND {
    if hwnd.0.is_null() {
        return hwnd;
    }
    let r = unsafe { GetAncestor(hwnd, GA_ROOT) };
    if r.0.is_null() {
        hwnd
    } else {
        r
    }
}

/// 取れた位置をトップレベル窓と一緒に覚える。
pub fn remember(hwnd: HWND, r: RECT) {
    let root = root_of(hwnd).0 as isize;
    if root == 0 || !usable(&r) {
        return;
    }
    LAST.with(|l| {
        let mut l = l.borrow_mut();
        l.retain(|(h, _)| *h != root);
        l.insert(0, (root, r));
        l.truncate(16);
    });
}

/// その窓で一度でも位置が取れたか。
pub fn known(hwnd: HWND) -> bool {
    let root = root_of(hwnd).0 as isize;
    LAST.with(|l| l.borrow().iter().any(|(h, _)| *h == root))
}

/// GetTextExt で取れなかった時の代わりの位置。
pub fn fallback(hwnd: HWND) -> Option<RECT> {
    unsafe { gui_caret().or_else(|| imm(hwnd)).or_else(|| msaa_caret(hwnd)).or_else(|| last(hwnd)).or_else(|| window_corner(hwnd)).or_else(|| window_corner(GetForegroundWindow())).or_else(|| Some(near_cursor())) }
}

/// 入力欄も窓も分からない時: マウスの少し下に出す (画面の左上の隅には出さない)。
fn near_cursor() -> RECT {
    let mut p = POINT::default();
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut p);
    }
    RECT { left: p.x, top: p.y, right: p.x + 1, bottom: p.y + 24 }
}

unsafe fn gui_caret() -> Option<RECT> {
    let mut gi = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    GetGUIThreadInfo(0, &mut gi).ok()?;
    if gi.hwndCaret.0.is_null() {
        return None;
    }
    let mut r = gi.rcCaret;
    // クライアントの座標 -> 画面の座標
    let mut pts = [POINT { x: r.left, y: r.top }, POINT { x: r.right, y: r.bottom }];
    MapWindowPoints(gi.hwndCaret, None, &mut pts);
    r = RECT { left: pts[0].x, top: pts[0].y, right: pts[1].x.max(pts[0].x + 1), bottom: pts[1].y };
    usable(&r).then_some(r)
}

unsafe fn imm(hwnd: HWND) -> Option<RECT> {
    if hwnd.0.is_null() {
        return None;
    }
    let himc = ImmGetContext(hwnd);
    if himc.0.is_null() {
        return None;
    }
    let to_screen = |x: i32, y: i32| {
        let mut p = POINT { x, y };
        let _ = ClientToScreen(hwnd, &mut p);
        p
    };
    let mut out = None;
    let mut cf = CANDIDATEFORM::default();
    if ImmGetCandidateWindow(himc, 0, &mut cf).as_bool() {
        if cf.dwStyle & CFS_EXCLUDE != 0 {
            let a = to_screen(cf.rcArea.left, cf.rcArea.top);
            let b = to_screen(cf.rcArea.right, cf.rcArea.bottom);
            out = Some(RECT { left: a.x, top: a.y, right: b.x, bottom: b.y });
        } else if cf.dwStyle & CFS_CANDIDATEPOS != 0 {
            let a = to_screen(cf.ptCurrentPos.x, cf.ptCurrentPos.y);
            out = Some(RECT { left: a.x, top: a.y - 20, right: a.x + 1, bottom: a.y });
        }
    }
    if out.as_ref().map(|r| !usable(r)).unwrap_or(true) {
        let mut co = COMPOSITIONFORM::default();
        if ImmGetCompositionWindow(himc, &mut co).as_bool() && co.dwStyle & (CFS_POINT | CFS_RECT) != 0 {
            let a = to_screen(co.ptCurrentPos.x, co.ptCurrentPos.y);
            out = Some(RECT { left: a.x, top: a.y, right: a.x + 1, bottom: a.y + 20 });
        }
    }
    let _ = ImmReleaseContext(hwnd, himc);
    // 窓の (0,0) を指しているだけのものは使わない
    let origin = to_screen(0, 0);
    out.filter(|r| usable(r) && !(r.left == origin.x && r.top <= origin.y + 1))
}

unsafe fn msaa_caret(hwnd: HWND) -> Option<RECT> {
    if hwnd.0.is_null() {
        return None;
    }
    let mut p: Option<IAccessible> = None;
    AccessibleObjectFromWindow(hwnd, OBJID_CARET.0 as u32, &IAccessible::IID, &mut p as *mut _ as *mut _).ok()?;
    let acc = p?;
    let (mut l, mut t, mut w, mut h) = (0, 0, 0, 0);
    let me = windows::core::VARIANT::from(0i32);
    acc.accLocation(&mut l, &mut t, &mut w, &mut h, &me).ok()?;
    let r = RECT { left: l, top: t, right: l + w.max(1), bottom: t + h };
    (usable(&r) && h > 0).then_some(r)
}

fn last(hwnd: HWND) -> Option<RECT> {
    let root = root_of(hwnd).0 as isize;
    LAST.with(|l| l.borrow().iter().find(|(h, _)| *h == root).map(|(_, r)| *r))
}

unsafe fn window_corner(hwnd: HWND) -> Option<RECT> {
    let root = root_of(hwnd);
    if root.0.is_null() {
        return None;
    }
    let mut w = RECT::default();
    GetWindowRect(root, &mut w).ok()?;
    let x = w.left + ((w.right - w.left) / 8).min(120);
    let y = w.bottom - ((w.bottom - w.top) / 6).min(160);
    Some(RECT { left: x, top: y - 20, right: x + 1, bottom: y })
}
