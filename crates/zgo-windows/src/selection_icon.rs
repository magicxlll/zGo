//! Floating non-activating zGo icon shown next to newly selected text for one-click translation.
//!
//! Runs on its own STA thread (`zgo-sel-icon`) so neither the keyboard hook nor the Raw Input
//! listener ever waits for UI Automation.

use std::{
    cell::RefCell,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicIsize, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
};

use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::{
            BeginPaint, CreatePen, CreateRoundRectRgn, CreateSolidBrush, DeleteObject, EndPaint,
            FillRect, GetMonitorInfoW, LineTo, MONITOR_DEFAULTTONEAREST, MONITORINFO,
            MonitorFromPoint, MoveToEx, PS_SOLID, RoundRect, SelectObject, SetWindowRgn,
        },
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoUninitialize,
            },
            LibraryLoader::GetModuleHandleW,
            Ole::{
                SafeArrayAccessData, SafeArrayDestroy, SafeArrayGetLBound, SafeArrayGetUBound,
                SafeArrayUnaccessData,
            },
        },
        UI::{
            Accessibility::{
                CUIAutomation8, IUIAutomation, IUIAutomation2, IUIAutomationTextPattern,
                UIA_ButtonControlTypeId, UIA_MenuItemControlTypeId, UIA_ScrollBarControlTypeId,
                UIA_SliderControlTypeId, UIA_TabItemControlTypeId, UIA_TextPatternId,
                UIA_ThumbControlTypeId, UIA_TitleBarControlTypeId,
            },
            HiDpi::GetDpiForWindow,
            Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent},
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
                GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, HWND_TOPMOST, IDC_HAND,
                KillTimer, LoadCursorW, MSG, PM_NOREMOVE, PeekMessageW, PostMessageW,
                RegisterClassW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_SHOWWINDOW,
                SetCursor, SetTimer, SetWindowPos, ShowWindow, TranslateMessage, WM_APP,
                WM_DESTROY, WM_ERASEBKGND, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_PAINT,
                WM_SETCURSOR, WM_TIMER, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
                WS_EX_TOPMOST, WS_POPUP,
            },
        },
    },
    core::{Interface, PCWSTR},
};

use crate::{
    state::{SharedApp, to_wide_null},
    translate_service::{self, TranslateJob},
};

const CLASS_NAME: &str = "zGo_SelectionIcon";
const WM_APP_WAKE: u32 = WM_APP + 60;
const WM_APP_QUIT: u32 = WM_APP + 61;
const WM_MOUSELEAVE_MSG: u32 = 0x02A3;
const MA_NOACTIVATE_VAL: isize = 3;

const TIMER_DEBOUNCE: usize = 1;
const TIMER_AUTOHIDE: usize = 2;
const DEBOUNCE_MS: u32 = 120;
const AUTOHIDE_MS: u32 = 5_000;
const ICON_LOGICAL_SIZE: i32 = 28;
const MAX_CACHED_TEXT_CHARS: usize = 2_048;

/// Official zGo geometric folded-ribbon mark coordinates normalized to the 64×64 logo grid.
const LOGO_PATH: &[(f32, f32)] = &[
    (42.4, 17.6),
    (32.0, 10.6),
    (16.8, 20.8),
    (11.8, 34.8),
    (32.0, 49.4),
    (52.2, 34.8),
    (46.6, 22.2),
    (32.0, 32.4),
    (32.0, 16.8),
    (20.2, 24.8),
    (28.4, 30.2),
];

#[derive(Debug, Clone)]
pub enum IconMsg {
    Candidate {
        fg_hwnd: isize,
        down: POINT,
        up: POINT,
        dark: bool,
    },
    Hide,
}

struct PendingCandidate {
    fg_hwnd: isize,
    down: POINT,
    up: POINT,
    dark: bool,
}

struct IconState {
    visible: bool,
    hovered: bool,
    dark: bool,
    dpi: u32,
    cached_text: Option<String>,
    pending: Option<PendingCandidate>,
    rx: Option<Receiver<IconMsg>>,
    uia: Option<IUIAutomation>,
}

static ICON_TX: OnceLock<SyncSender<IconMsg>> = OnceLock::new();
static ICON_HWND: AtomicIsize = AtomicIsize::new(0);
static SHARED: OnceLock<Arc<SharedApp>> = OnceLock::new();

thread_local! {
    static STATE: RefCell<IconState> = const {
        RefCell::new(IconState {
            visible: false,
            hovered: false,
            dark: false,
            dpi: 96,
            cached_text: None,
            pending: None,
            rx: None,
            uia: None,
        })
    };
}

#[inline]
const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
}

#[inline]
fn scale_px(px: i32, dpi: u32) -> i32 {
    (((px as i64 * dpi.max(96) as i64) + 48) / 96) as i32
}

pub fn init_channel() -> Receiver<IconMsg> {
    let (tx, rx) = mpsc::sync_channel::<IconMsg>(16);
    let _ = ICON_TX.set(tx);
    rx
}

pub fn set_shared(shared: Arc<SharedApp>) {
    let _ = SHARED.set(shared);
}

pub fn is_icon_hwnd(hwnd: HWND) -> bool {
    let raw = ICON_HWND.load(Ordering::Acquire);
    raw != 0 && hwnd.0 as isize == raw
}

fn post_msg(msg: IconMsg) {
    if let Some(tx) = ICON_TX.get() {
        let _ = tx.try_send(msg);
    }
    let raw = ICON_HWND.load(Ordering::Acquire);
    if raw != 0 {
        unsafe {
            let _ = PostMessageW(
                HWND(raw as *mut core::ffi::c_void),
                WM_APP_WAKE,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

/// Schedules a debounced selection check off the Raw Input / UI thread.
pub fn notify_selection_candidate(fg_hwnd: isize, down: POINT, up: POINT, dark: bool) {
    post_msg(IconMsg::Candidate {
        fg_hwnd,
        down,
        up,
        dark,
    });
}

/// Hides any visible or pending selection translation icon.
pub fn hide() {
    post_msg(IconMsg::Hide);
}

pub fn quit() {
    let raw = ICON_HWND.load(Ordering::Acquire);
    if raw != 0 {
        unsafe {
            let _ = PostMessageW(
                HWND(raw as *mut core::ffi::c_void),
                WM_APP_QUIT,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

fn ensure_uia() -> Option<IUIAutomation> {
    STATE.with(|cell| {
        let mut st = cell.borrow_mut();
        if let Some(u) = &st.uia {
            return Some(u.clone());
        }
        let uia: IUIAutomation =
            unsafe { CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER) }.ok()?;
        if let Ok(uia2) = uia.cast::<IUIAutomation2>() {
            unsafe {
                let _ = uia2.SetConnectionTimeout(120);
                let _ = uia2.SetTransactionTimeout(120);
            }
        }
        st.uia = Some(uia.clone());
        Some(uia)
    })
}

fn is_chrome_control(ctrl_id: i32) -> bool {
    ctrl_id == UIA_ScrollBarControlTypeId.0
        || ctrl_id == UIA_TitleBarControlTypeId.0
        || ctrl_id == UIA_ThumbControlTypeId.0
        || ctrl_id == UIA_SliderControlTypeId.0
        || ctrl_id == UIA_ButtonControlTypeId.0
        || ctrl_id == UIA_TabItemControlTypeId.0
        || ctrl_id == UIA_MenuItemControlTypeId.0
}

fn rect_from_safearray(psa: *mut windows::Win32::System::Com::SAFEARRAY) -> Option<RECT> {
    if psa.is_null() {
        return None;
    }
    let mut result: Option<RECT> = None;
    unsafe {
        let lbound = SafeArrayGetLBound(psa, 1).unwrap_or(0);
        let ubound = SafeArrayGetUBound(psa, 1).unwrap_or(-1);
        let count = (ubound - lbound + 1).max(0) as usize;
        if count >= 4 {
            let mut ptr: *mut core::ffi::c_void = std::ptr::null_mut();
            if SafeArrayAccessData(psa, &mut ptr).is_ok() && !ptr.is_null() {
                // SAFETY: UIA `GetBoundingRectangles` returns a 1-D SAFEARRAY of `f64` quads
                // `(left, top, width, height)` valid while accessed.
                let vals = std::slice::from_raw_parts(ptr.cast::<f64>(), count);
                let mut left = f64::INFINITY;
                let mut top = f64::INFINITY;
                let mut right = f64::NEG_INFINITY;
                let mut bottom = f64::NEG_INFINITY;
                for chunk in vals.as_chunks::<4>().0 {
                    let (x, y, w, h) = (chunk[0], chunk[1], chunk[2], chunk[3]);
                    if x.is_finite() && y.is_finite() && w.is_finite() && h.is_finite() && h > 0.0 {
                        left = left.min(x);
                        top = top.min(y);
                        right = right.max(x + w.max(1.0));
                        bottom = bottom.max(y + h);
                    }
                }
                if left.is_finite() && right > left && bottom > top {
                    result = Some(RECT {
                        left: left.floor() as i32,
                        top: top.floor() as i32,
                        right: right.ceil() as i32,
                        bottom: bottom.ceil() as i32,
                    });
                }
                let _ = SafeArrayUnaccessData(psa);
            }
        }
        let _ = SafeArrayDestroy(psa);
    }
    result
}

/// Probes UI Automation for active selection text & exact bounding rectangle.
/// Returns `None` to suppress false positives (empty selection in TextPattern or chrome drag).
fn inspect_selection(up: POINT) -> Option<(Option<String>, Option<RECT>)> {
    let Some(uia) = ensure_uia() else {
        return Some((None, None));
    };

    if let Ok(focused) = unsafe { uia.GetFocusedElement() }
        && let Ok(pat_obj) = unsafe { focused.GetCurrentPattern(UIA_TextPatternId) }
        && let Ok(tp) = pat_obj.cast::<IUIAutomationTextPattern>()
        && let Ok(ranges) = unsafe { tp.GetSelection() }
    {
        let len = unsafe { ranges.Length() }.unwrap_or(0);
        if len > 0
            && let Ok(range) = unsafe { ranges.GetElement(0) }
        {
            let text = unsafe { range.GetText(MAX_CACHED_TEXT_CHARS as i32) }
                .ok()
                .map(|b| b.to_string())
                .unwrap_or_default();
            if text.trim().is_empty() {
                return None;
            }
            let rect = unsafe { range.GetBoundingRectangles() }
                .ok()
                .and_then(rect_from_safearray);
            return Some((Some(text), rect));
        }
        // Focused element exposes TextPattern with zero selected ranges -> nothing selected.
        return None;
    }

    // Fallback when TextPattern is unavailable (e.g. canvas/PDF/legacy apps): block UI chrome drags.
    if let Ok(el) = unsafe { uia.ElementFromPoint(up) }
        && let Ok(ct) = unsafe { el.CurrentControlType() }
        && is_chrome_control(ct.0)
    {
        return None;
    }

    Some((None, None))
}

fn monitor_work_area(pt: POINT) -> Option<RECT> {
    let hmon = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetMonitorInfoW(hmon, &mut mi) }.as_bool() {
        Some(mi.rcWork)
    } else {
        None
    }
}

/// Computes an icon position strictly outside the selected text bounds so it never overlaps text.
fn place_icon(down: POINT, up: POINT, sel_rect: Option<RECT>, size: i32, dpi: u32) -> (i32, i32) {
    let band_pad = scale_px(14, dpi);
    let gap = scale_px(8, dpi);
    let side_gap = scale_px(10, dpi);
    let protected = sel_rect.unwrap_or(RECT {
        left: down.x.min(up.x),
        top: down.y.min(up.y) - band_pad,
        right: down.x.max(up.x),
        bottom: down.y.max(up.y) + band_pad,
    });

    let prefer_below = up.y >= down.y;
    let mut x = up.x + scale_px(6, dpi);
    let mut y = if prefer_below {
        protected.bottom + gap
    } else {
        protected.top - size - gap
    };

    if let Some(wa) = monitor_work_area(up) {
        let margin = scale_px(8, dpi);
        let below_y = protected.bottom + gap;
        let above_y = protected.top - size - gap;
        let fits_below = below_y + size <= wa.bottom - margin;
        let fits_above = above_y >= wa.top + margin;

        if prefer_below {
            if fits_below {
                y = below_y;
            } else if fits_above {
                y = above_y;
            } else {
                x = if protected.right + side_gap + size <= wa.right - margin {
                    protected.right + side_gap
                } else {
                    protected.left - size - side_gap
                };
                y = up.y.clamp(
                    wa.top + margin,
                    (wa.bottom - size - margin).max(wa.top + margin),
                );
            }
        } else if fits_above {
            y = above_y;
        } else if fits_below {
            y = below_y;
        } else {
            x = if protected.right + side_gap + size <= wa.right - margin {
                protected.right + side_gap
            } else {
                protected.left - size - side_gap
            };
            y = up.y.clamp(
                wa.top + margin,
                (wa.bottom - size - margin).max(wa.top + margin),
            );
        }

        x = x.clamp(
            wa.left + margin,
            (wa.right - size - margin).max(wa.left + margin),
        );
        y = y.clamp(
            wa.top + margin,
            (wa.bottom - size - margin).max(wa.top + margin),
        );
    }

    (x, y)
}

fn hide_window(hwnd: HWND) {
    STATE.with(|cell| {
        let mut st = cell.borrow_mut();
        st.visible = false;
        st.hovered = false;
        st.cached_text = None;
        st.pending = None;
    });
    unsafe {
        let _ = KillTimer(hwnd, TIMER_AUTOHIDE);
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
}

fn process_pending(hwnd: HWND, cand: PendingCandidate) {
    let Some(shared) = SHARED.get() else {
        return;
    };
    if !shared.tr_selection_icon.load(Ordering::Relaxed)
        || shared.is_field_protected.load(Ordering::Relaxed)
    {
        hide_window(hwnd);
        return;
    }

    let fg_now = unsafe { GetForegroundWindow() };
    if fg_now.0 as isize != cand.fg_hwnd || fg_now.0.is_null() {
        hide_window(hwnd);
        return;
    }
    let mut fg_pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(fg_now, Some(&mut fg_pid));
    }
    if fg_pid == std::process::id() {
        hide_window(hwnd);
        return;
    }

    let Some((cached_text, sel_rect)) = inspect_selection(cand.up) else {
        hide_window(hwnd);
        return;
    };

    let dpi = {
        let d = unsafe { GetDpiForWindow(fg_now) };
        if d == 0 { 96 } else { d }
    };
    let size = scale_px(ICON_LOGICAL_SIZE, dpi);
    let (x, y) = place_icon(cand.down, cand.up, sel_rect, size, dpi);
    let radius = scale_px(8, dpi);

    STATE.with(|cell| {
        let mut st = cell.borrow_mut();
        st.visible = true;
        st.hovered = false;
        st.dark = cand.dark;
        st.dpi = dpi;
        st.cached_text = cached_text;
    });

    unsafe {
        let rgn = CreateRoundRectRgn(0, 0, size + 1, size + 1, radius, radius);
        let _ = SetWindowRgn(hwnd, rgn, false);
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            x,
            y,
            size,
            size,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd, None, true);
        let _ = KillTimer(hwnd, TIMER_AUTOHIDE);
        let _ = SetTimer(hwnd, TIMER_AUTOHIDE, AUTOHIDE_MS, None);
    }
}

fn paint_icon(hwnd: HWND) {
    let mut ps = windows::Win32::Graphics::Gdi::PAINTSTRUCT::default();
    let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
    if hdc.0.is_null() {
        return;
    }
    let (visible, hovered, dark, dpi) = STATE.with(|c| {
        let st = c.borrow();
        (st.visible, st.hovered, st.dark, st.dpi)
    });
    if !visible {
        unsafe {
            let _ = EndPaint(hwnd, &ps);
        }
        return;
    }

    let mut rc = RECT::default();
    let _ = unsafe { windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut rc) };
    let size = (rc.right - rc.left).min(rc.bottom - rc.top).max(1);
    let radius = scale_px(8, dpi);

    let (bg, border, stroke) = if dark {
        (
            if hovered {
                rgb(0x1E, 0x3E, 0x36)
            } else {
                rgb(0x17, 0x30, 0x2A)
            },
            if hovered {
                rgb(0x5E, 0xC7, 0xAE)
            } else {
                rgb(0x45, 0xB5, 0x9B)
            },
            rgb(0x45, 0xB5, 0x9B),
        )
    } else {
        (
            if hovered {
                rgb(0x17, 0x5B, 0x4C)
            } else {
                rgb(0x1B, 0x6B, 0x5A)
            },
            if hovered {
                rgb(0xF7, 0xF6, 0xF3)
            } else {
                rgb(0x2D, 0x82, 0x70)
            },
            rgb(0xF7, 0xF6, 0xF3),
        )
    };

    unsafe {
        let bg_brush = CreateSolidBrush(bg);
        let _ = FillRect(hdc, &rc, bg_brush);
        let border_pen = CreatePen(PS_SOLID, 1, border);
        let old_b = SelectObject(hdc, bg_brush);
        let old_p = SelectObject(hdc, border_pen);
        let _ = RoundRect(hdc, 0, 0, rc.right, rc.bottom, radius, radius);

        let pen_w = ((size as f32) * 3.6 / 64.0 * 0.92).round().max(2.0) as i32;
        let logo_pen = CreatePen(PS_SOLID, pen_w, stroke);
        SelectObject(hdc, logo_pen);

        let scale = (size as f32) * 0.80 / 64.0;
        let ox = (size as f32) * 0.5;
        let oy = (size as f32) * 0.5;
        let map_pt = |lx: f32, ly: f32| -> (i32, i32) {
            (
                (ox + (lx - 32.0) * scale).round() as i32,
                (oy + (ly - 30.0) * scale).round() as i32,
            )
        };

        if let Some((first_x, first_y)) = LOGO_PATH.first().copied() {
            let (sx, sy) = map_pt(first_x, first_y);
            let _ = MoveToEx(hdc, sx, sy, None);
            for &(lx, ly) in &LOGO_PATH[1..] {
                let (px, py) = map_pt(lx, ly);
                let _ = LineTo(hdc, px, py);
            }
        }

        SelectObject(hdc, old_p);
        SelectObject(hdc, old_b);
        let _ = DeleteObject(logo_pen);
        let _ = DeleteObject(border_pen);
        let _ = DeleteObject(bg_brush);
        let _ = EndPaint(hwnd, &ps);
    }
}

extern "system" fn wnd_proc(hwnd: HWND, msg: u32, w_param: WPARAM, l_param: LPARAM) -> LRESULT {
    let handled = std::panic::catch_unwind(|| match msg {
        WM_APP_WAKE => {
            let mut last_msg = None;
            STATE.with(|cell| {
                let mut st = cell.borrow_mut();
                if let Some(rx) = st.rx.take() {
                    while let Ok(m) = rx.try_recv() {
                        last_msg = Some(m);
                    }
                    st.rx = Some(rx);
                }
            });
            match last_msg {
                Some(IconMsg::Candidate {
                    fg_hwnd,
                    down,
                    up,
                    dark,
                }) => {
                    STATE.with(|cell| {
                        cell.borrow_mut().pending = Some(PendingCandidate {
                            fg_hwnd,
                            down,
                            up,
                            dark,
                        });
                    });
                    unsafe {
                        let _ = KillTimer(hwnd, TIMER_DEBOUNCE);
                        let _ = SetTimer(hwnd, TIMER_DEBOUNCE, DEBOUNCE_MS, None);
                    }
                }
                Some(IconMsg::Hide) => {
                    unsafe {
                        let _ = KillTimer(hwnd, TIMER_DEBOUNCE);
                    }
                    hide_window(hwnd);
                }
                None => {}
            }
            Some(LRESULT(0))
        }
        WM_TIMER => {
            if w_param.0 == TIMER_DEBOUNCE {
                unsafe {
                    let _ = KillTimer(hwnd, TIMER_DEBOUNCE);
                }
                let pending = STATE.with(|cell| cell.borrow_mut().pending.take());
                if let Some(cand) = pending {
                    process_pending(hwnd, cand);
                }
            } else if w_param.0 == TIMER_AUTOHIDE {
                let hovered = STATE.with(|cell| cell.borrow().hovered);
                if !hovered {
                    hide_window(hwnd);
                }
            }
            Some(LRESULT(0))
        }
        WM_MOUSEACTIVATE => Some(LRESULT(MA_NOACTIVATE_VAL)),
        WM_SETCURSOR => {
            unsafe {
                if let Ok(hand) = LoadCursorW(None, IDC_HAND) {
                    let _ = SetCursor(hand);
                }
            }
            Some(LRESULT(1))
        }
        WM_MOUSEMOVE => {
            let need_redraw = STATE.with(|cell| {
                let mut st = cell.borrow_mut();
                if !st.hovered {
                    st.hovered = true;
                    true
                } else {
                    false
                }
            });
            if need_redraw {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                unsafe {
                    let _ = TrackMouseEvent(&mut tme);
                    let _ = KillTimer(hwnd, TIMER_AUTOHIDE);
                    let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd, None, false);
                }
            }
            Some(LRESULT(0))
        }
        WM_MOUSELEAVE_MSG => {
            STATE.with(|cell| {
                cell.borrow_mut().hovered = false;
            });
            unsafe {
                let _ = SetTimer(hwnd, TIMER_AUTOHIDE, AUTOHIDE_MS, None);
                let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd, None, false);
            }
            Some(LRESULT(0))
        }
        WM_LBUTTONUP => {
            let cached = STATE.with(|cell| cell.borrow_mut().cached_text.take());
            hide_window(hwnd);
            if let Some(text) = cached.filter(|t| !t.trim().is_empty()) {
                translate_service::enqueue(TranslateJob::Text {
                    text,
                    source_lang: None,
                    target_lang: None,
                    origin: "selection".to_string(),
                    show_overlay: true,
                    notify_ui: true,
                });
            } else {
                translate_service::enqueue(TranslateJob::Selection);
            }
            Some(LRESULT(0))
        }
        WM_APP_QUIT => {
            unsafe {
                let _ = DestroyWindow(hwnd);
                windows::Win32::UI::WindowsAndMessaging::PostQuitMessage(0);
            }
            Some(LRESULT(0))
        }
        WM_ERASEBKGND => Some(LRESULT(1)),
        WM_PAINT => {
            paint_icon(hwnd);
            Some(LRESULT(0))
        }
        WM_DESTROY => {
            unsafe {
                windows::Win32::UI::WindowsAndMessaging::PostQuitMessage(0);
            }
            Some(LRESULT(0))
        }
        _ => None,
    });

    if let Ok(Some(res)) = handled {
        return res;
    }
    unsafe { DefWindowProcW(hwnd, msg, w_param, l_param) }
}

pub fn run_icon_loop(rx: Receiver<IconMsg>) {
    let com_ok = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
    let mut init_msg = MSG::default();
    unsafe {
        let _ = PeekMessageW(&mut init_msg, None, 0, 0, PM_NOREMOVE);
    }

    let hinstance = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
    let class_name = to_wide_null(CLASS_NAME);
    let cursor = unsafe { LoadCursorW(None, IDC_HAND) }.unwrap_or_default();
    let wc = WNDCLASSW {
        lpfnWndProc: Some(wnd_proc),
        hInstance: hinstance.into(),
        hCursor: cursor,
        lpszClassName: PCWSTR(class_name.as_ptr()),
        ..Default::default()
    };
    unsafe {
        let _ = RegisterClassW(&wc);
    }

    let ex_style = WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
    let hwnd = match unsafe {
        CreateWindowExW(
            ex_style,
            PCWSTR(class_name.as_ptr()),
            PCWSTR(class_name.as_ptr()),
            WS_POPUP,
            0,
            0,
            ICON_LOGICAL_SIZE,
            ICON_LOGICAL_SIZE,
            None,
            None,
            hinstance,
            None,
        )
    } {
        Ok(h) => h,
        Err(_) => return,
    };

    STATE.with(|cell| {
        cell.borrow_mut().rx = Some(rx);
    });
    ICON_HWND.store(hwnd.0 as isize, Ordering::Release);

    let mut msg = MSG::default();
    loop {
        let ret = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if ret.0 <= 0 {
            break;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    ICON_HWND.store(0, Ordering::Release);
    STATE.with(|cell| {
        let mut st = cell.borrow_mut();
        st.rx = None;
        st.uia = None;
    });
    if com_ok {
        unsafe { CoUninitialize() };
    }
}
