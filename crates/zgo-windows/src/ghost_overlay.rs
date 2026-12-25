use std::{
    cell::RefCell,
    sync::{
        OnceLock,
        atomic::{AtomicIsize, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
};

use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::{
            BeginPaint, CLIP_DEFAULT_PRECIS, ClientToScreen, CreateFontW, CreatePen,
            CreateRoundRectRgn, CreateSolidBrush, DEFAULT_CHARSET, DEFAULT_PITCH, DRAW_TEXT_FORMAT,
            DT_CENTER, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteObject, DrawTextW,
            EndPaint, FW_MEDIUM, FW_NORMAL, FillRect, GetMonitorInfoW, GetTextExtentPoint32W, HDC,
            InvalidateRect, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
            OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, RoundRect, SelectObject, SetBkMode,
            SetTextColor, SetWindowRgn, TRANSPARENT,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::GetDpiForWindow,
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GUITHREADINFO,
                GetGUIThreadInfo, GetMessageW, HWND_TOPMOST, LWA_ALPHA, MSG, PM_NOREMOVE,
                PeekMessageW, PostMessageW, RegisterClassW, SW_HIDE, SW_SHOWNOACTIVATE,
                SWP_NOACTIVATE, SWP_SHOWWINDOW, SetLayeredWindowAttributes, SetWindowPos,
                ShowWindow, TranslateMessage, WM_APP, WM_DESTROY, WM_ERASEBKGND, WM_PAINT,
                WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
                WS_EX_TRANSPARENT, WS_POPUP,
            },
        },
    },
    core::PCWSTR,
};

use crate::state::to_wide_null;

const GHOST_CLASS_NAME: &str = "zGo_GhostOverlay";
const WM_APP_GHOST_WAKE: u32 = WM_APP + 40;
const WM_APP_GHOST_QUIT: u32 = WM_APP + 41;
const TIMER_GHOST_DEBOUNCE: usize = 1;
const TIMER_GHOST_FADE: usize = 2;
const GHOST_PAUSE_MS: u32 = 65;
const GHOST_FADE_TICK_MS: u32 = 16;
const GHOST_FADE_STEPS: [u8; 4] = [58, 120, 174, 212];

#[derive(Debug, Clone)]
pub enum GhostMsg {
    Show { text: String, dark: bool },
    Hide,
}

struct GhostRenderState {
    text: String,
    dark: bool,
    dpi: u32,
    visible: bool,
    fade_step: u8,
    pending: Option<(String, bool)>,
    rx: Option<Receiver<GhostMsg>>,
}

static GHOST_TX: OnceLock<SyncSender<GhostMsg>> = OnceLock::new();
static GHOST_HWND: AtomicIsize = AtomicIsize::new(0);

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

/// Non-blocking call safe to invoke from the low-level keyboard hook.
pub fn show(text: String, dark: bool) {
    if text.is_empty() {
        hide();
        return;
    }
    if let Some(tx) = GHOST_TX.get() {
        let _ = tx.try_send(GhostMsg::Show { text, dark });
    }
    let raw = GHOST_HWND.load(Ordering::Acquire);
    if raw != 0 {
        let hwnd = HWND(raw as *mut core::ffi::c_void);
        unsafe {
            let _ = PostMessageW(hwnd, WM_APP_GHOST_WAKE, WPARAM(0), LPARAM(0));
        }
    }
}

/// Non-blocking call safe to invoke from the low-level keyboard hook or focus thread.
pub fn hide() {
    if let Some(tx) = GHOST_TX.get() {
        let _ = tx.try_send(GhostMsg::Hide);
    }
    let raw = GHOST_HWND.load(Ordering::Acquire);
    if raw != 0 {
        let hwnd = HWND(raw as *mut core::ffi::c_void);
        unsafe {
            let _ = PostMessageW(hwnd, WM_APP_GHOST_WAKE, WPARAM(0), LPARAM(0));
        }
    }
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
        return None;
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

fn measure_overlay_size(hwnd: HWND, text: &str, dpi: u32) -> (i32, i32) {
    let hdc = unsafe { windows::Win32::Graphics::Gdi::GetDC(hwnd) };
    if hdc.0.is_null() {
        return (scale_px(120, dpi), scale_px(26, dpi));
    }

    let font_main = create_ui_font(scale_px(13, dpi), FW_NORMAL.0 as i32);
    let font_pill = create_ui_font(scale_px(10, dpi), FW_MEDIUM.0 as i32);

    let wide_text = to_wide_null(text);
    let text_len = wide_text.len().saturating_sub(1) as i32;
    let wide_pill = to_wide_null("Tab");
    let pill_len = wide_pill.len().saturating_sub(1) as i32;

    let mut main_sz = windows::Win32::Foundation::SIZE::default();
    let mut pill_sz = windows::Win32::Foundation::SIZE::default();

    unsafe {
        let old = SelectObject(hdc, font_main);
        if text_len > 0 {
            let _ = GetTextExtentPoint32W(hdc, &wide_text[..text_len as usize], &mut main_sz);
        }
        SelectObject(hdc, font_pill);
        if pill_len > 0 {
            let _ = GetTextExtentPoint32W(hdc, &wide_pill[..pill_len as usize], &mut pill_sz);
        }
        SelectObject(hdc, old);
        let _ = DeleteObject(font_main);
        let _ = DeleteObject(font_pill);
        let _ = windows::Win32::Graphics::Gdi::ReleaseDC(hwnd, hdc);
    }

    let pad_x = scale_px(6, dpi);
    let gap = scale_px(5, dpi);
    let pill_pad_x = scale_px(4, dpi);
    let w = (pad_x * 2 + main_sz.cx + gap + pill_sz.cx + pill_pad_x * 2)
        .clamp(scale_px(52, dpi), scale_px(380, dpi));
    let h = main_sz.cy.max(scale_px(15, dpi)) + scale_px(6, dpi);
    (w, h)
}

fn clamp_to_monitor(x: i32, y: i32, w: i32, h: i32) -> (i32, i32) {
    let pt = POINT { x, y };
    let hmon = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetMonitorInfoW(hmon, &mut mi) }.as_bool() {
        let wa = mi.rcWork;
        let nx = x.min(wa.right - w).max(wa.left);
        let ny = y.min(wa.bottom - h).max(wa.top);
        return (nx, ny);
    }
    (x, y)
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

fn show_overlay_window(hwnd: HWND, text: String, dark: bool) {
    let Some((caret, dpi)) = query_caret_rect() else {
        hide_overlay_window(hwnd);
        return;
    };

    let (w, h) = measure_overlay_size(hwnd, &text, dpi);
    let caret_h = (caret.bottom - caret.top).max(scale_px(14, dpi));
    let raw_x = caret.right + scale_px(2, dpi);
    let raw_y = caret.top + (caret_h - h) / 2;
    let (x, y) = clamp_to_monitor(raw_x, raw_y, w, h);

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

    let radius = scale_px(8, dpi);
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
            rgb(0x18, 0x18, 0x15),
            rgb(0x32, 0x32, 0x2C),
            rgb(0x9C, 0x99, 0x90),
            rgb(0x23, 0x23, 0x1F),
            rgb(0x3E, 0x3E, 0x37),
            rgb(0x8C, 0x8A, 0x81),
        )
    } else {
        (
            rgb(0xFC, 0xFB, 0xF8),
            rgb(0xE0, 0xDE, 0xD5),
            rgb(0x78, 0x76, 0x6F),
            rgb(0xEF, 0xED, 0xE8),
            rgb(0xD6, 0xD3, 0xC8),
            rgb(0x6E, 0x6C, 0x65),
        )
    };

    unsafe {
        let bg_brush = CreateSolidBrush(bg_col);
        let _ = FillRect(hdc, &rc, bg_brush);

        let border_pen = CreatePen(PS_SOLID, 1, border_col);
        let old_brush = SelectObject(hdc, bg_brush);
        let old_pen = SelectObject(hdc, border_pen);
        let radius = scale_px(10, dpi);
        let _ = RoundRect(hdc, 0, 0, rc.right, rc.bottom, radius, radius);

        let _ = SetBkMode(hdc, TRANSPARENT);

        let font_pill = create_ui_font(scale_px(10, dpi), FW_MEDIUM.0 as i32);
        let old_font = SelectObject(hdc, font_pill);
        let pill_label = to_wide_null("Tab");
        let pill_len = pill_label.len() - 1;
        let mut pill_sz = windows::Win32::Foundation::SIZE::default();
        let _ = GetTextExtentPoint32W(hdc, &pill_label[..pill_len], &mut pill_sz);

        let pad_x = scale_px(8, dpi);
        let gap = scale_px(6, dpi);
        let pill_pad_x = scale_px(5, dpi);
        let pill_w = pill_sz.cx + pill_pad_x * 2;
        let pill_h = pill_sz.cy + scale_px(3, dpi);
        let pill_right = rc.right - pad_x;
        let pill_left = (pill_right - pill_w).max(pad_x);
        let pill_top = (rc.bottom - pill_h) / 2;
        let pill_bottom = pill_top + pill_h;

        let font_main = create_ui_font(scale_px(13, dpi), FW_NORMAL.0 as i32);
        SelectObject(hdc, font_main);
        let _ = SetTextColor(hdc, text_col);
        let mut text_rc = RECT {
            left: pad_x,
            top: 0,
            right: (pill_left - gap).max(pad_x),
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
        let pill_radius = scale_px(6, dpi);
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

    match latest {
        Some(GhostMsg::Show { text, dark }) => {
            let currently_visible = RENDER_STATE.with(|cell| cell.borrow().visible);
            if currently_visible {
                // Shrink/update in place without delay when user keeps typing matching letters.
                unsafe {
                    let _ = windows::Win32::UI::WindowsAndMessaging::KillTimer(
                        hwnd,
                        TIMER_GHOST_DEBOUNCE,
                    );
                }
                show_overlay_window(hwnd, text, dark);
            } else {
                // Wait 420ms pause before fading in ghost suggestion (Prompt #456 pacing).
                RENDER_STATE.with(|cell| {
                    cell.borrow_mut().pending = Some((text, dark));
                });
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
            unsafe {
                let _ =
                    windows::Win32::UI::WindowsAndMessaging::KillTimer(hwnd, TIMER_GHOST_DEBOUNCE);
            }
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
                if let Some((text, dark)) = pending {
                    show_overlay_window(hwnd, text, dark);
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
}
