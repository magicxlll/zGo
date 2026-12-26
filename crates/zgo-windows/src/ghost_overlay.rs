use std::{
    cell::RefCell,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicIsize, AtomicU64, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::{
            BeginPaint, CLIP_DEFAULT_PRECIS, ClientToScreen, CreateFontW, CreatePen,
            CreateRoundRectRgn, CreateSolidBrush, DEFAULT_CHARSET, DEFAULT_PITCH, DRAW_TEXT_FORMAT,
            DT_CENTER, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteObject, DrawTextW,
            EndPaint, FW_NORMAL, FillRect, GetMonitorInfoW, GetTextExtentPoint32W, HDC,
            InvalidateRect, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
            OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, RoundRect, SelectObject, SetBkMode,
            SetTextColor, SetWindowRgn, TRANSPARENT,
        },
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
            LibraryLoader::GetModuleHandleW,
        },
        UI::{
            Accessibility::{AccessibleObjectFromWindow, IAccessible},
            HiDpi::GetDpiForWindow,
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GUITHREADINFO,
                GetGUIThreadInfo, GetMessageW, HWND_TOPMOST, LWA_ALPHA, MSG, OBJID_CARET,
                PM_NOREMOVE, PeekMessageW, PostMessageW, RegisterClassW, SW_HIDE,
                SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetLayeredWindowAttributes,
                SetWindowPos, ShowWindow, TranslateMessage, WM_APP, WM_DESTROY, WM_ERASEBKGND,
                WM_PAINT, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
                WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
            },
        },
    },
    core::{Interface, PCWSTR, VARIANT},
};
use zgo_core::GhostSuggestion;

use crate::state::{SharedApp, to_wide_null};

const GHOST_CLASS_NAME: &str = "zGo_GhostOverlay";
const WM_APP_GHOST_WAKE: u32 = WM_APP + 40;
const WM_APP_GHOST_QUIT: u32 = WM_APP + 41;
const TIMER_GHOST_DEBOUNCE: usize = 1;
const TIMER_GHOST_FADE: usize = 2;
const GHOST_PAUSE_MS: u32 = 65;
const GHOST_FADE_TICK_MS: u32 = 16;
const GHOST_FADE_STEPS: [u8; 4] = [36, 78, 118, 154];

#[derive(Debug, Clone)]
pub enum GhostMsg {
    /// Look for a completion of `line` once typing pauses.
    Predict {
        generation: u64,
        line: String,
        dark: bool,
    },
    /// Replace the visible text after the user typed part of it.
    Update {
        text: String,
        dark: bool,
    },
    Hide,
}

struct Pending {
    generation: u64,
    line: String,
    dark: bool,
}

struct GhostRenderState {
    text: String,
    dark: bool,
    dpi: u32,
    visible: bool,
    fade_step: u8,
    pending: Option<Pending>,
    rx: Option<Receiver<GhostMsg>>,
}

static GHOST_TX: OnceLock<SyncSender<GhostMsg>> = OnceLock::new();
static GHOST_HWND: AtomicIsize = AtomicIsize::new(0);
static SHARED: OnceLock<Arc<SharedApp>> = OnceLock::new();

/// Incremented by every keystroke that changes or dismisses the suggestion.
static GENERATION: AtomicU64 = AtomicU64::new(1);
/// Generation whose suggestion is on screen; stale whenever it differs from [`GENERATION`].
static VISIBLE_GENERATION: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static RENDER_STATE: RefCell<GhostRenderState> = const {
        RefCell::new(GhostRenderState {
            text: String::new(),
            dark: false,
            dpi: 96,
            visible: false,
            fade_step: 0,
            pending: None,
            rx: None,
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

pub fn init_channel() -> Receiver<GhostMsg> {
    let (tx, rx) = mpsc::sync_channel::<GhostMsg>(64);
    let _ = GHOST_TX.set(tx);
    rx
}

pub fn set_shared(shared: Arc<SharedApp>) {
    let _ = SHARED.set(shared);
}

fn send(msg: GhostMsg) {
    if let Some(tx) = GHOST_TX.get() {
        let _ = tx.try_send(msg);
    }
    let raw = GHOST_HWND.load(Ordering::Acquire);
    if raw != 0 {
        let hwnd = HWND(raw as *mut core::ffi::c_void);
        unsafe {
            let _ = PostMessageW(hwnd, WM_APP_GHOST_WAKE, WPARAM(0), LPARAM(0));
        }
    }
}

/// Returns whether the user can see the suggestion for the text as it is now.
pub fn is_visible() -> bool {
    VISIBLE_GENERATION.load(Ordering::Acquire) == GENERATION.load(Ordering::Acquire)
}

/// Requests a completion of `line`. Non-blocking: prediction runs on the overlay thread.
pub fn predict(line: String, dark: bool) {
    let generation = GENERATION.fetch_add(1, Ordering::AcqRel) + 1;
    send(GhostMsg::Predict {
        generation,
        line,
        dark,
    });
}

/// Shortens the visible suggestion in place. Non-blocking.
pub fn update(text: String, dark: bool) {
    let generation = GENERATION.fetch_add(1, Ordering::AcqRel) + 1;
    VISIBLE_GENERATION.store(generation, Ordering::Release);
    send(GhostMsg::Update { text, dark });
}

/// Dismisses any visible or pending suggestion. Non-blocking.
pub fn hide() {
    GENERATION.fetch_add(1, Ordering::AcqRel);
    send(GhostMsg::Hide);
}

pub fn quit() {
    let raw = GHOST_HWND.load(Ordering::Acquire);
    if raw != 0 {
        let hwnd = HWND(raw as *mut core::ffi::c_void);
        unsafe {
            let _ = PostMessageW(hwnd, WM_APP_GHOST_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

/// Caret position reported through MSAA, which Chromium and Electron support although they never
/// create a Win32 caret.
fn accessible_caret_rect(hwnd: HWND) -> Option<(RECT, u32)> {
    let mut raw = std::ptr::null_mut();
    let caret: IAccessible = unsafe {
        AccessibleObjectFromWindow(hwnd, OBJID_CARET.0 as u32, &IAccessible::IID, &mut raw).ok()?;
        if raw.is_null() {
            return None;
        }
        IAccessible::from_raw(raw)
    };
    let (mut x, mut y, mut w, mut h) = (0, 0, 0, 0);
    unsafe { caret.accLocation(&mut x, &mut y, &mut w, &mut h, &VARIANT::from(0i32)) }.ok()?;
    if h <= 0 || h > 200 || (x == 0 && y == 0) {
        return None;
    }
    let dpi = match unsafe { GetDpiForWindow(hwnd) } {
        0 => 96,
        dpi => dpi,
    };
    Some((
        RECT {
            left: x,
            top: y,
            right: x + w.max(1),
            bottom: y + h,
        },
        dpi,
    ))
}

fn query_caret_rect() -> Option<(RECT, u32)> {
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetGUIThreadInfo(0, &mut info) }.is_err() {
        return None;
    }
    let hwnd_caret = info.hwndCaret;
    if hwnd_caret.0.is_null() {
        return (!info.hwndFocus.0.is_null())
            .then(|| accessible_caret_rect(info.hwndFocus))
            .flatten();
    }
    let rc = info.rcCaret;
    if rc.right <= rc.left && rc.bottom <= rc.top {
        return None;
    }
    // Reject degenerate zero caret at origin which some Electron/browser views report.
    if rc.left == 0 && rc.top == 0 && rc.right == 0 && rc.bottom == 0 {
        return None;
    }
    let mut tl = POINT {
        x: rc.left,
        y: rc.top,
    };
    let mut br = POINT {
        x: rc.right,
        y: rc.bottom,
    };
    unsafe {
        if !ClientToScreen(hwnd_caret, &mut tl).as_bool()
            || !ClientToScreen(hwnd_caret, &mut br).as_bool()
        {
            return None;
        }
    }
    let dpi = unsafe { GetDpiForWindow(hwnd_caret) };
    let dpi = if dpi == 0 { 96 } else { dpi };
    Some((
        RECT {
            left: tl.x,
            top: tl.y,
            right: br.x,
            bottom: br.y,
        },
        dpi,
    ))
}

fn create_ui_font(height_px: i32, weight: i32) -> windows::Win32::Graphics::Gdi::HFONT {
    // Use Segoe UI Variable Text with ClearType quality (5) for crisp translucent text.
    let face = to_wide_null("Segoe UI Variable Text");
    unsafe {
        CreateFontW(
            -height_px,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET.0 as u32,
            OUT_DEFAULT_PRECIS.0 as u32,
            CLIP_DEFAULT_PRECIS.0 as u32,
            5, // CLEARTYPE_QUALITY
            (DEFAULT_PITCH.0) as u32,
            PCWSTR(face.as_ptr()),
        )
    }
}

/// Calls `DrawTextW` only for non-empty text so Rust's empty `Vec<u16>` dangling
/// pointer (`0x2`) is never dereferenced inside `user32.dll`.
fn draw_text_safe(hdc: HDC, text: &str, rc: &mut RECT, format: DRAW_TEXT_FORMAT) {
    if text.is_empty() {
        return;
    }
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    if wide.is_empty() {
        return;
    }
    unsafe {
        let _ = DrawTextW(hdc, &mut wide, rc, format);
    }
}

struct OverlayMetrics {
    pad_x: i32,
    gap: i32,
    pill_w: i32,
    pill_h: i32,
    width: i32,
    height: i32,
}

fn compute_overlay_metrics(hdc: HDC, text: &str, dpi: u32, max_width: i32) -> OverlayMetrics {
    let font_main = create_ui_font(scale_px(13, dpi), FW_NORMAL.0 as i32);
    let font_pill = create_ui_font(scale_px(8, dpi), FW_NORMAL.0 as i32);

    let wide_text = to_wide_null(text);
    let text_len = wide_text.len().saturating_sub(1);
    let wide_pill = to_wide_null("Tab");
    let pill_len = wide_pill.len().saturating_sub(1);

    let mut main_sz = windows::Win32::Foundation::SIZE::default();
    let mut pill_sz = windows::Win32::Foundation::SIZE::default();

    unsafe {
        let old = SelectObject(hdc, font_main);
        if text_len > 0 {
            let _ = GetTextExtentPoint32W(hdc, &wide_text[..text_len], &mut main_sz);
        }
        SelectObject(hdc, font_pill);
        if pill_len > 0 {
            let _ = GetTextExtentPoint32W(hdc, &wide_pill[..pill_len], &mut pill_sz);
        }
        SelectObject(hdc, old);
        let _ = DeleteObject(font_main);
        let _ = DeleteObject(font_pill);
    }

    let pad_x = scale_px(6, dpi);
    let gap = scale_px(5, dpi);
    let pill_pad_x = scale_px(3, dpi);
    let pill_w = pill_sz.cx + pill_pad_x * 2;
    let pill_h = (pill_sz.cy + scale_px(2, dpi)).max(scale_px(12, dpi));
    let slack_x = scale_px(8, dpi);
    let max_w = max_width.clamp(scale_px(52, dpi), scale_px(560, dpi));
    let width = (pad_x * 2 + main_sz.cx + slack_x + gap + pill_w).clamp(scale_px(52, dpi), max_w);
    let height = main_sz.cy.max(scale_px(16, dpi)) + scale_px(8, dpi);

    OverlayMetrics {
        pad_x,
        gap,
        pill_w,
        pill_h,
        width,
        height,
    }
}

fn measure_overlay_size(hwnd: HWND, text: &str, dpi: u32, max_width: i32) -> (i32, i32) {
    let hdc = unsafe { windows::Win32::Graphics::Gdi::GetDC(hwnd) };
    if hdc.0.is_null() {
        return (scale_px(140, dpi), scale_px(26, dpi));
    }
    let m = compute_overlay_metrics(hdc, text, dpi, max_width);
    unsafe {
        let _ = windows::Win32::Graphics::Gdi::ReleaseDC(hwnd, hdc);
    }
    (m.width, m.height)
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

/// Places the overlay strictly after the caret without shifting left onto typed text.
fn place_overlay(caret: RECT, w: i32, h: i32, dpi: u32) -> (i32, i32) {
    let caret_h = (caret.bottom - caret.top).max(scale_px(14, dpi));
    let raw_x = caret.right + scale_px(6, dpi);
    let raw_y = caret.top + (caret_h - h) / 2;
    let margin = scale_px(8, dpi);

    let Some(wa) = monitor_work_area(POINT {
        x: caret.right,
        y: caret.top,
    }) else {
        return (raw_x, raw_y);
    };

    if raw_x + w > wa.right - margin {
        let mut alt_y = caret.bottom + scale_px(4, dpi);
        if alt_y + h > wa.bottom - margin {
            alt_y = caret.top - h - scale_px(4, dpi);
        }
        let ny = alt_y.min(wa.bottom - h - margin).max(wa.top + margin);
        let nx = raw_x.min(wa.right - w - margin).max(wa.left + margin);
        return (nx, ny);
    }

    let nx = raw_x.max(wa.left + margin);
    let ny = raw_y.min(wa.bottom - h - margin).max(wa.top + margin);
    (nx, ny)
}

fn hide_overlay_window(hwnd: HWND) {
    RENDER_STATE.with(|cell| {
        let mut st = cell.borrow_mut();
        st.visible = false;
        st.fade_step = 0;
    });
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::KillTimer(hwnd, TIMER_GHOST_FADE);
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
}

/// Shows `text` next to the caret, returning whether a caret was found.
fn show_overlay_window(hwnd: HWND, text: String, dark: bool) -> bool {
    let Some((caret, dpi)) = query_caret_rect() else {
        hide_overlay_window(hwnd);
        return false;
    };

    let wa_max_w = monitor_work_area(POINT {
        x: caret.right,
        y: caret.top,
    })
    .map(|wa| (wa.right - wa.left - scale_px(16, dpi)).max(scale_px(120, dpi)))
    .unwrap_or_else(|| scale_px(560, dpi));

    let (w, h) = measure_overlay_size(hwnd, &text, dpi, wa_max_w);
    let (x, y) = place_overlay(caret, w, h, dpi);

    let was_visible = RENDER_STATE.with(|cell| {
        let mut st = cell.borrow_mut();
        let prev = st.visible;
        st.text = text;
        st.dark = dark;
        st.dpi = dpi;
        st.visible = true;
        if !prev {
            st.fade_step = 0;
        }
        prev
    });

    let radius = scale_px(6, dpi);
    unsafe {
        if !was_visible {
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), GHOST_FADE_STEPS[0], LWA_ALPHA);
            let _ = windows::Win32::UI::WindowsAndMessaging::SetTimer(
                hwnd,
                TIMER_GHOST_FADE,
                GHOST_FADE_TICK_MS,
                None,
            );
        }
        let rgn = CreateRoundRectRgn(0, 0, w + 1, h + 1, radius, radius);
        let _ = SetWindowRgn(hwnd, rgn, false);
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            x,
            y,
            w,
            h,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let _ = InvalidateRect(hwnd, None, true);
    }
    true
}

fn predict_line(shared: &SharedApp, line: &str) -> Option<GhostSuggestion> {
    let macros = shared.engine.lock().ok()?.config.macros.clone();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let habits = shared.habits.lock().ok()?;
    habits
        .predict_with_macros(line, &macros, now)
        .filter(|s| !s.suffix.is_empty())
}

/// Predicts and shows the completion of `pending`, unless the user typed on in the meantime.
fn show_prediction(hwnd: HWND, pending: Pending) {
    let current = || GENERATION.load(Ordering::Acquire) == pending.generation;
    let shown = SHARED.get().is_some_and(|shared| {
        let Some(suggestion) = predict_line(shared, &pending.line).filter(|_| current()) else {
            return false;
        };
        let text = suggestion.suffix.clone();
        if let Ok(mut slot) = shared.active_ghost.lock() {
            *slot = Some(suggestion);
            shared.has_active_ghost.store(true, Ordering::Release);
        }
        if show_overlay_window(hwnd, text, pending.dark) && current() {
            // From here on Tab accepts the suggestion.
            VISIBLE_GENERATION.store(pending.generation, Ordering::Release);
            return true;
        }
        false
    });
    if !shown {
        hide_overlay_window(hwnd);
    }
}

fn paint_overlay(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
    if hdc.0.is_null() {
        return;
    }

    let (text, dark, dpi, visible) = RENDER_STATE.with(|cell| {
        let st = cell.borrow();
        (st.text.clone(), st.dark, st.dpi, st.visible)
    });

    if !visible || text.is_empty() {
        unsafe {
            let _ = EndPaint(hwnd, &ps);
        }
        return;
    }

    let mut rc = RECT::default();
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut rc);
    }

    let (bg_col, border_col, text_col, pill_bg_col, pill_border_col, pill_text_col) = if dark {
        (
            rgb(0x1A, 0x1A, 0x17),
            rgb(0x2E, 0x2E, 0x29),
            rgb(0xA3, 0xA1, 0x98),
            rgb(0x1F, 0x1F, 0x1B),
            rgb(0x36, 0x36, 0x30),
            rgb(0x76, 0x74, 0x6C),
        )
    } else {
        (
            rgb(0xFC, 0xFB, 0xF8),
            rgb(0xE4, 0xE2, 0xDA),
            rgb(0x7B, 0x79, 0x71),
            rgb(0xF5, 0xF4, 0xEF),
            rgb(0xDD, 0xDB, 0xD2),
            rgb(0x96, 0x94, 0x8C),
        )
    };

    unsafe {
        let bg_brush = CreateSolidBrush(bg_col);
        let _ = FillRect(hdc, &rc, bg_brush);

        let border_pen = CreatePen(PS_SOLID, 1, border_col);
        let old_brush = SelectObject(hdc, bg_brush);
        let old_pen = SelectObject(hdc, border_pen);
        let radius = scale_px(6, dpi);
        let _ = RoundRect(hdc, 0, 0, rc.right, rc.bottom, radius, radius);

        let _ = SetBkMode(hdc, TRANSPARENT);

        let m = compute_overlay_metrics(hdc, &text, dpi, rc.right.max(scale_px(560, dpi)));
        let font_pill = create_ui_font(scale_px(8, dpi), FW_NORMAL.0 as i32);
        let old_font = SelectObject(hdc, font_pill);

        let pill_right = rc.right - m.pad_x;
        let pill_left = (pill_right - m.pill_w).max(m.pad_x);
        let pill_top = (rc.bottom - m.pill_h) / 2;
        let pill_bottom = pill_top + m.pill_h;

        let font_main = create_ui_font(scale_px(13, dpi), FW_NORMAL.0 as i32);
        SelectObject(hdc, font_main);
        let _ = SetTextColor(hdc, text_col);
        let mut text_rc = RECT {
            left: m.pad_x,
            top: 0,
            right: (pill_left - m.gap).max(m.pad_x),
            bottom: rc.bottom,
        };
        draw_text_safe(
            hdc,
            &text,
            &mut text_rc,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );

        let pill_brush = CreateSolidBrush(pill_bg_col);
        let pill_pen = CreatePen(PS_SOLID, 1, pill_border_col);
        SelectObject(hdc, pill_brush);
        SelectObject(hdc, pill_pen);
        let pill_radius = scale_px(4, dpi);
        let _ = RoundRect(
            hdc,
            pill_left,
            pill_top,
            pill_right,
            pill_bottom,
            pill_radius,
            pill_radius,
        );

        SelectObject(hdc, font_pill);
        let _ = SetTextColor(hdc, pill_text_col);
        let mut pill_rc = RECT {
            left: pill_left,
            top: pill_top,
            right: pill_right,
            bottom: pill_bottom,
        };
        draw_text_safe(
            hdc,
            "Tab",
            &mut pill_rc,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );

        SelectObject(hdc, old_font);
        SelectObject(hdc, old_pen);
        SelectObject(hdc, old_brush);
        let _ = DeleteObject(font_main);
        let _ = DeleteObject(font_pill);
        let _ = DeleteObject(pill_pen);
        let _ = DeleteObject(pill_brush);
        let _ = DeleteObject(border_pen);
        let _ = DeleteObject(bg_brush);
        let _ = EndPaint(hwnd, &ps);
    }
}

fn drain_messages_and_apply(hwnd: HWND) {
    let latest = RENDER_STATE.with(|cell| {
        let mut st = cell.borrow_mut();
        let rx = st.rx.take()?;
        let mut last: Option<GhostMsg> = None;
        while let Ok(m) = rx.try_recv() {
            last = Some(m);
        }
        st.rx = Some(rx);
        last
    });

    let stop_debounce = || unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::KillTimer(hwnd, TIMER_GHOST_DEBOUNCE);
    };
    match latest {
        Some(GhostMsg::Update { text, dark }) => {
            stop_debounce();
            show_overlay_window(hwnd, text, dark);
        }
        Some(GhostMsg::Predict {
            generation,
            line,
            dark,
        }) => {
            let pending = Pending {
                generation,
                line,
                dark,
            };
            if RENDER_STATE.with(|cell| cell.borrow().visible) {
                // Refresh in place while the user keeps typing.
                stop_debounce();
                show_prediction(hwnd, pending);
            } else {
                RENDER_STATE.with(|cell| cell.borrow_mut().pending = Some(pending));
                unsafe {
                    let _ = windows::Win32::UI::WindowsAndMessaging::SetTimer(
                        hwnd,
                        TIMER_GHOST_DEBOUNCE,
                        GHOST_PAUSE_MS,
                        None,
                    );
                }
            }
        }
        Some(GhostMsg::Hide) => {
            RENDER_STATE.with(|cell| {
                cell.borrow_mut().pending = None;
            });
            stop_debounce();
            hide_overlay_window(hwnd);
        }
        None => {}
    }
}

extern "system" fn ghost_wnd_proc(
    hwnd: HWND,
    msg: u32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    let handled = std::panic::catch_unwind(|| match msg {
        WM_APP_GHOST_WAKE => {
            drain_messages_and_apply(hwnd);
            Some(LRESULT(0))
        }
        windows::Win32::UI::WindowsAndMessaging::WM_TIMER => {
            if w_param.0 == TIMER_GHOST_DEBOUNCE {
                unsafe {
                    let _ = windows::Win32::UI::WindowsAndMessaging::KillTimer(
                        hwnd,
                        TIMER_GHOST_DEBOUNCE,
                    );
                }
                let pending = RENDER_STATE.with(|cell| cell.borrow_mut().pending.take());
                if let Some(pending) = pending {
                    show_prediction(hwnd, pending);
                }
            } else if w_param.0 == TIMER_GHOST_FADE {
                let next_alpha = RENDER_STATE.with(|cell| {
                    let mut st = cell.borrow_mut();
                    if !st.visible {
                        return None;
                    }
                    let next = (st.fade_step as usize) + 1;
                    if next < GHOST_FADE_STEPS.len() {
                        st.fade_step = next as u8;
                        Some((GHOST_FADE_STEPS[next], next + 1 == GHOST_FADE_STEPS.len()))
                    } else {
                        None
                    }
                });
                if let Some((alpha, done)) = next_alpha {
                    unsafe {
                        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA);
                        if done {
                            let _ = windows::Win32::UI::WindowsAndMessaging::KillTimer(
                                hwnd,
                                TIMER_GHOST_FADE,
                            );
                        }
                    }
                } else {
                    unsafe {
                        let _ = windows::Win32::UI::WindowsAndMessaging::KillTimer(
                            hwnd,
                            TIMER_GHOST_FADE,
                        );
                    }
                }
            }
            Some(LRESULT(0))
        }
        WM_APP_GHOST_QUIT => {
            unsafe {
                let _ = DestroyWindow(hwnd);
                windows::Win32::UI::WindowsAndMessaging::PostQuitMessage(0);
            }
            Some(LRESULT(0))
        }
        WM_ERASEBKGND => Some(LRESULT(1)),
        WM_PAINT => {
            paint_overlay(hwnd);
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

pub fn run_ghost_loop(rx: Receiver<GhostMsg>) {
    let com_ok = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
    let mut init_msg = MSG::default();
    unsafe {
        let _ = PeekMessageW(&mut init_msg, None, 0, 0, PM_NOREMOVE);
    }

    let hinstance = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
    let class_name = to_wide_null(GHOST_CLASS_NAME);
    let wc = WNDCLASSW {
        lpfnWndProc: Some(ghost_wnd_proc),
        hInstance: hinstance.into(),
        lpszClassName: PCWSTR(class_name.as_ptr()),
        ..Default::default()
    };
    unsafe {
        let _ = RegisterClassW(&wc);
    }

    let ex_style =
        WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT;
    let hwnd = match unsafe {
        CreateWindowExW(
            ex_style,
            PCWSTR(class_name.as_ptr()),
            PCWSTR(class_name.as_ptr()),
            WS_POPUP,
            0,
            0,
            100,
            26,
            None,
            None,
            hinstance,
            None,
        )
    } {
        Ok(h) => h,
        Err(_) => return,
    };

    unsafe {
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), GHOST_FADE_STEPS[0], LWA_ALPHA);
    }

    RENDER_STATE.with(|cell| {
        cell.borrow_mut().rx = Some(rx);
    });
    GHOST_HWND.store(hwnd.0 as isize, Ordering::Release);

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

    GHOST_HWND.store(0, Ordering::Release);
    RENDER_STATE.with(|cell| {
        cell.borrow_mut().rx = None;
    });
    if com_ok {
        unsafe { CoUninitialize() };
    }
}
