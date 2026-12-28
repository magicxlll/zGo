//! Warm Paper & Matte Ink floating translation overlay window (`WS_EX_TOPMOST | WS_EX_TOOLWINDOW`).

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
            BeginPaint, CLIP_DEFAULT_PRECIS, CreateFontW, CreatePen, CreateRoundRectRgn,
            CreateSolidBrush, DEFAULT_CHARSET, DEFAULT_PITCH, DEFAULT_QUALITY, DRAW_TEXT_FORMAT,
            DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK, DeleteObject, DrawTextW,
            EndPaint, FW_NORMAL, FW_SEMIBOLD, FillRect, GetMonitorInfoW, HDC, InvalidateRect,
            MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, OUT_DEFAULT_PRECIS,
            PAINTSTRUCT, PS_SOLID, RoundRect, ScreenToClient, SelectObject, SetBkMode,
            SetTextColor, SetWindowRgn, TRANSPARENT,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::GetDpiForWindow,
            Input::KeyboardAndMouse::VK_ESCAPE,
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos,
                GetMessageW, HWND_TOPMOST, IDC_ARROW, IDC_HAND, KillTimer, LoadCursorW, MSG,
                PM_NOREMOVE, PeekMessageW, PostMessageW, RegisterClassW, SW_HIDE,
                SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetCursor, SetTimer,
                SetWindowPos, ShowWindow, TranslateMessage, WM_APP, WM_DESTROY, WM_ERASEBKGND,
                WM_KEYDOWN, WM_LBUTTONUP, WM_PAINT, WM_SETCURSOR, WM_TIMER, WNDCLASSW,
                WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
            },
        },
    },
    core::PCWSTR,
};

use crate::{clipboard, state::to_wide_null, tts};

const OVERLAY_CLASS: &str = "zGo_TranslateOverlay";
const WM_OVERLAY_WAKE: u32 = WM_APP + 50;
const WM_OVERLAY_QUIT: u32 = WM_APP + 51;
const TIMER_AUTOHIDE: usize = 1;

#[derive(Debug, Clone)]
pub struct OverlayContent {
    pub header: String,
    pub original: Option<String>,
    pub translated: String,
    pub dark: bool,
    pub auto_hide_sec: u32,
}

#[derive(Debug, Clone)]
pub enum OverlayMsg {
    Show(OverlayContent),
}

struct OverlayState {
    content: OverlayContent,
    pinned: bool,
    visible: bool,
    btn_copy: RECT,
    btn_speak: RECT,
    btn_pin: RECT,
    btn_close: RECT,
    rx: Option<Receiver<OverlayMsg>>,
}

static OVERLAY_TX: OnceLock<SyncSender<OverlayMsg>> = OnceLock::new();
static OVERLAY_HWND: AtomicIsize = AtomicIsize::new(0);

thread_local! {
    static STATE: RefCell<OverlayState> = const {
        RefCell::new(OverlayState {
            content: OverlayContent {
                header: String::new(),
                original: None,
                translated: String::new(),
                dark: false,
                auto_hide_sec: 8,
            },
            pinned: false,
            visible: false,
            btn_copy: RECT { left: 0, top: 0, right: 0, bottom: 0 },
            btn_speak: RECT { left: 0, top: 0, right: 0, bottom: 0 },
            btn_pin: RECT { left: 0, top: 0, right: 0, bottom: 0 },
            btn_close: RECT { left: 0, top: 0, right: 0, bottom: 0 },
            rx: None,
        })
    };
}

#[inline]
const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
}

#[inline]
fn s(px: i32, dpi: u32) -> i32 {
    (((px as i64 * dpi.max(96) as i64) + 48) / 96) as i32
}

#[inline]
fn pt_in(rc: &RECT, x: i32, y: i32) -> bool {
    x >= rc.left && x <= rc.right && y >= rc.top && y <= rc.bottom
}

pub fn init_channel() -> Receiver<OverlayMsg> {
    let (tx, rx) = mpsc::sync_channel::<OverlayMsg>(16);
    let _ = OVERLAY_TX.set(tx);
    rx
}

pub fn show(content: OverlayContent) {
    if let Some(tx) = OVERLAY_TX.get() {
        let _ = tx.try_send(OverlayMsg::Show(content));
    }
    let raw = OVERLAY_HWND.load(Ordering::Acquire);
    if raw != 0 {
        unsafe {
            let _ = PostMessageW(
                HWND(raw as *mut core::ffi::c_void),
                WM_OVERLAY_WAKE,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

pub fn quit() {
    let raw = OVERLAY_HWND.load(Ordering::Acquire);
    if raw != 0 {
        unsafe {
            let _ = PostMessageW(
                HWND(raw as *mut core::ffi::c_void),
                WM_OVERLAY_QUIT,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

fn make_font(height_px: i32, weight: i32) -> windows::Win32::Graphics::Gdi::HFONT {
    let face = to_wide_null("Segoe UI");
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
            DEFAULT_QUALITY.0 as u32,
            DEFAULT_PITCH.0 as u32,
            PCWSTR(face.as_ptr()),
        )
    }
}

fn show_overlay_window(hwnd: HWND, content: OverlayContent) {
    let mut pt = POINT::default();
    let _ = unsafe { GetCursorPos(&mut pt) };
    let hmon = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let dpi = {
        let d = unsafe { GetDpiForWindow(hwnd) };
        if d == 0 { 96 } else { d }
    };

    let width = s(400, dpi);
    let est_lines = (content.translated.chars().count() / 46 + 1) as i32;
    let orig_extra = if content
        .original
        .as_ref()
        .is_some_and(|o| !o.trim().is_empty())
    {
        s(34, dpi)
    } else {
        0
    };
    let height =
        (s(78, dpi) + orig_extra + est_lines.min(10) * s(20, dpi)).clamp(s(108, dpi), s(360, dpi));

    let (mut x, mut y) = (pt.x + s(12, dpi), pt.y + s(18, dpi));
    if unsafe { GetMonitorInfoW(hmon, &mut mi) }.as_bool() {
        let wa = mi.rcWork;
        x = x.min(wa.right - width - s(8, dpi)).max(wa.left + s(8, dpi));
        y = y
            .min(wa.bottom - height - s(8, dpi))
            .max(wa.top + s(8, dpi));
    }

    let pinned = STATE.with(|cell| {
        let mut st = cell.borrow_mut();
        st.content = content.clone();
        st.visible = true;
        st.pinned
    });

    unsafe {
        let rgn = CreateRoundRectRgn(0, 0, width + 1, height + 1, s(10, dpi), s(10, dpi));
        let _ = SetWindowRgn(hwnd, rgn, true);
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            x,
            y,
            width,
            height,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let _ = InvalidateRect(hwnd, None, true);
        let _ = KillTimer(hwnd, TIMER_AUTOHIDE);
        if !pinned && content.auto_hide_sec > 0 {
            let _ = SetTimer(hwnd, TIMER_AUTOHIDE, content.auto_hide_sec * 1000, None);
        }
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

fn draw_overlay(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
    if hdc.0.is_null() {
        return;
    }
    let mut rc = RECT::default();
    let _ = unsafe { windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut rc) };
    let dpi = {
        let d = unsafe { GetDpiForWindow(hwnd) };
        if d == 0 { 96 } else { d }
    };

    let (content, pinned, visible) = STATE.with(|c| {
        let st = c.borrow();
        (st.content.clone(), st.pinned, st.visible)
    });

    if !visible {
        unsafe {
            let _ = EndPaint(hwnd, &ps);
        }
        return;
    }

    // Warm Paper & Matte Ink tokens
    let (bg, border, ink, muted, accent, chip_bg) = if content.dark {
        (
            rgb(0x1A, 0x1A, 0x17),
            rgb(0x42, 0x42, 0x3B),
            rgb(0xF2, 0xF1, 0xEC),
            rgb(0xA3, 0xA1, 0x98),
            rgb(0x45, 0xB5, 0x9B),
            rgb(0x23, 0x23, 0x1F),
        )
    } else {
        (
            rgb(0xFF, 0xFF, 0xFF),
            rgb(0xCE, 0xCB, 0xC0),
            rgb(0x16, 0x16, 0x14),
            rgb(0x5F, 0x5E, 0x58),
            rgb(0x1B, 0x6B, 0x5A),
            rgb(0xEF, 0xED, 0xE8),
        )
    };

    unsafe {
        let bg_brush = CreateSolidBrush(bg);
        let pen = CreatePen(PS_SOLID, 1, border);
        let old_b = SelectObject(hdc, bg_brush);
        let old_p = SelectObject(hdc, pen);
        let _ = RoundRect(hdc, 0, 0, rc.right, rc.bottom, s(10, dpi), s(10, dpi));
        SelectObject(hdc, old_b);
        SelectObject(hdc, old_p);
        let _ = DeleteObject(bg_brush);
        let _ = DeleteObject(pen);
        let _ = SetBkMode(hdc, TRANSPARENT);
    }

    let pad = s(12, dpi);
    let header_h = s(24, dpi);
    let btn_h = s(22, dpi);
    let close_r = RECT {
        left: rc.right - pad - s(24, dpi),
        top: s(9, dpi),
        right: rc.right - pad,
        bottom: s(9, dpi) + btn_h,
    };
    let pin_r = RECT {
        left: close_r.left - s(46, dpi),
        top: s(9, dpi),
        right: close_r.left - s(4, dpi),
        bottom: s(9, dpi) + btn_h,
    };
    let spk_r = RECT {
        left: pin_r.left - s(44, dpi),
        top: s(9, dpi),
        right: pin_r.left - s(4, dpi),
        bottom: s(9, dpi) + btn_h,
    };
    let copy_r = RECT {
        left: spk_r.left - s(48, dpi),
        top: s(9, dpi),
        right: spk_r.left - s(4, dpi),
        bottom: s(9, dpi) + btn_h,
    };

    STATE.with(|c| {
        let mut st = c.borrow_mut();
        st.btn_copy = copy_r;
        st.btn_speak = spk_r;
        st.btn_pin = pin_r;
        st.btn_close = close_r;
    });

    let font_sm = make_font(s(11, dpi), FW_NORMAL.0 as i32);
    let font_body = make_font(s(14, dpi), FW_SEMIBOLD.0 as i32);

    unsafe {
        let old_f = SelectObject(hdc, font_sm);
        let _ = SetTextColor(hdc, accent);
        let mut hdr_rc = RECT {
            left: pad,
            top: s(9, dpi),
            right: copy_r.left - s(6, dpi),
            bottom: s(9, dpi) + btn_h,
        };
        draw_text_safe(
            hdc,
            &content.header,
            &mut hdr_rc,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );

        let chip_brush = CreateSolidBrush(chip_bg);
        for (btn_rc, label, active) in [
            (copy_r, "Chép", false),
            (spk_r, "Đọc", false),
            (pin_r, if pinned { "Ghim*" } else { "Ghim" }, pinned),
            (close_r, "×", false),
        ] {
            let mut b = btn_rc;
            let _ = FillRect(hdc, &b, chip_brush);
            let _ = SetTextColor(hdc, if active { accent } else { muted });
            draw_text_safe(
                hdc,
                label,
                &mut b,
                windows::Win32::Graphics::Gdi::DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
        }
        let _ = DeleteObject(chip_brush);

        let mut top_y = s(12, dpi) + header_h + s(4, dpi);
        if let Some(orig) = content.original.as_deref()
            && !orig.trim().is_empty()
        {
            let _ = SetTextColor(hdc, muted);
            let mut orig_rc = RECT {
                left: pad,
                top: top_y,
                right: rc.right - pad,
                bottom: top_y + s(30, dpi),
            };
            draw_text_safe(
                hdc,
                orig.trim(),
                &mut orig_rc,
                DT_LEFT | DT_WORDBREAK | DT_NOPREFIX,
            );
            top_y += s(32, dpi);
        }

        SelectObject(hdc, font_body);
        let _ = SetTextColor(hdc, ink);
        let mut body_rc = RECT {
            left: pad,
            top: top_y,
            right: rc.right - pad,
            bottom: rc.bottom - pad,
        };
        draw_text_safe(
            hdc,
            &content.translated,
            &mut body_rc,
            DT_LEFT | DT_WORDBREAK | DT_NOPREFIX,
        );

        SelectObject(hdc, old_f);
        let _ = DeleteObject(font_sm);
        let _ = DeleteObject(font_body);
        let _ = EndPaint(hwnd, &ps);
    }
}

extern "system" fn overlay_wnd_proc(
    hwnd: HWND,
    msg: u32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    match msg {
        WM_OVERLAY_WAKE => {
            let mut pending = Vec::new();
            STATE.with(|c| {
                if let Some(rx) = c.borrow_mut().rx.as_mut() {
                    while let Ok(m) = rx.try_recv() {
                        pending.push(m);
                    }
                }
            });
            for item in pending {
                match item {
                    OverlayMsg::Show(content) => show_overlay_window(hwnd, content),
                }
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if w_param.0 == TIMER_AUTOHIDE {
                let pinned = STATE.with(|c| c.borrow().pinned);
                if !pinned {
                    STATE.with(|c| c.borrow_mut().visible = false);
                    unsafe {
                        let _ = KillTimer(hwnd, TIMER_AUTOHIDE);
                        let _ = ShowWindow(hwnd, SW_HIDE);
                    }
                }
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if w_param.0 as u16 == VK_ESCAPE.0 {
                STATE.with(|c| c.borrow_mut().visible = false);
                unsafe {
                    let _ = KillTimer(hwnd, TIMER_AUTOHIDE);
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
                return LRESULT(0);
            }
            unsafe { DefWindowProcW(hwnd, msg, w_param, l_param) }
        }
        WM_LBUTTONUP => {
            let x = (l_param.0 as i16) as i32;
            let y = ((l_param.0 >> 16) as i16) as i32;
            let action = STATE.with(|c| {
                let mut st = c.borrow_mut();
                if pt_in(&st.btn_close, x, y) {
                    st.visible = false;
                    return 4;
                }
                if pt_in(&st.btn_pin, x, y) {
                    st.pinned = !st.pinned;
                    return 3;
                }
                if pt_in(&st.btn_speak, x, y) {
                    return 2;
                }
                if pt_in(&st.btn_copy, x, y) {
                    return 1;
                }
                0
            });
            match action {
                1 => {
                    let txt = STATE.with(|c| c.borrow().content.translated.clone());
                    let _ = clipboard::write_unicode(&txt);
                }
                2 => {
                    let txt = STATE.with(|c| c.borrow().content.translated.clone());
                    tts::speak(txt);
                }
                3 => unsafe {
                    let _ = KillTimer(hwnd, TIMER_AUTOHIDE);
                    let _ = InvalidateRect(hwnd, None, true);
                },
                4 => unsafe {
                    let _ = KillTimer(hwnd, TIMER_AUTOHIDE);
                    let _ = ShowWindow(hwnd, SW_HIDE);
                },
                _ => {}
            }
            LRESULT(0)
        }
        WM_SETCURSOR => {
            // Explicitly set the cursor so Windows never leaves a busy/wait spinner while hovering.
            let mut pt = POINT::default();
            let over_btn = unsafe { GetCursorPos(&mut pt) }.is_ok()
                && unsafe { ScreenToClient(hwnd, &mut pt) }.as_bool()
                && STATE.with(|c| {
                    let st = c.borrow();
                    pt_in(&st.btn_copy, pt.x, pt.y)
                        || pt_in(&st.btn_speak, pt.x, pt.y)
                        || pt_in(&st.btn_pin, pt.x, pt.y)
                        || pt_in(&st.btn_close, pt.x, pt.y)
                });
            let id = if over_btn { IDC_HAND } else { IDC_ARROW };
            if let Ok(cur) = unsafe { LoadCursorW(None, id) } {
                unsafe {
                    let _ = SetCursor(cur);
                }
            }
            LRESULT(1)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            draw_overlay(hwnd);
            LRESULT(0)
        }
        WM_OVERLAY_QUIT => {
            unsafe {
                let _ = KillTimer(hwnd, TIMER_AUTOHIDE);
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe {
                windows::Win32::UI::WindowsAndMessaging::PostQuitMessage(0);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, w_param, l_param) },
    }
}

pub fn run_overlay_loop(rx: Receiver<OverlayMsg>) {
    let mut init_msg = MSG::default();
    unsafe {
        let _ = PeekMessageW(&mut init_msg, None, 0, 0, PM_NOREMOVE);
    }

    STATE.with(|c| c.borrow_mut().rx = Some(rx));

    let hmod = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
    let class_name = to_wide_null(OVERLAY_CLASS);
    let arrow = unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default();
    let wc = WNDCLASSW {
        lpfnWndProc: Some(overlay_wnd_proc),
        hInstance: hmod.into(),
        hCursor: arrow,
        lpszClassName: PCWSTR(class_name.as_ptr()),
        ..Default::default()
    };
    unsafe {
        let _ = RegisterClassW(&wc);
    }

    let Ok(hwnd) = (unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            PCWSTR(class_name.as_ptr()),
            PCWSTR(class_name.as_ptr()),
            WS_POPUP,
            0,
            0,
            100,
            60,
            None,
            None,
            hmod,
            None,
        )
    }) else {
        return;
    };

    OVERLAY_HWND.store(hwnd.0 as isize, Ordering::Release);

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

    OVERLAY_HWND.store(0, Ordering::Release);
}
