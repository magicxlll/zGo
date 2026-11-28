//! Win32 non-activating (`WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW`) floating overlay.

use std::cell::RefCell;
use std::ffi::c_void;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_SYSTEMBACKDROP_TYPE};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint, FillRect, InvalidateRect,
    SetBkMode, SetTextColor, DT_LEFT, DT_WORDBREAK, PAINTSTRUCT, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, RegisterClassW, SetWindowPos, ShowWindow,
    SystemParametersInfoW, HWND_TOPMOST, SPI_GETWORKAREA, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE,
    SW_SHOWNOACTIVATE, WM_KEYDOWN, WM_PAINT, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

use crate::overlay_model::{OverlayState, Rect};

thread_local! {
    static OVERLAY_TEXT: RefCell<String> = const { RefCell::new(String::new()) };
}

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn primary_work_area() -> Rect {
    let mut r = RECT::default();
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut r as *mut RECT as *mut c_void),
            Default::default(),
        )
    }
    .is_ok();
    if ok {
        Rect {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
    } else {
        Rect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        }
    }
}

pub struct FloatingOverlay {
    hwnd: HWND,
}

impl FloatingOverlay {
    pub fn create() -> Result<Self, String> {
        let hinst = unsafe { GetModuleHandleW(None) }.map_err(|e| e.to_string())?;
        let class_name = to_wide_null("zGoFloatingOverlayClass");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(overlay_wnd_proc),
            hInstance: hinst.into(),
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..Default::default()
        };
        unsafe {
            RegisterClassW(&wc);
        }

        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                PCWSTR(class_name.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                380,
                140,
                HWND::default(),
                None,
                hinst,
                None,
            )
        }
        .map_err(|e| format!("CreateWindowExW overlay: {e}"))?;

        // Apply Windows 11 Mica/Acrylic backdrop best-effort; silently ignored on older builds.
        let backdrop: i32 = 3; // DWMSBT_TRANSIENTWINDOW (Acrylic)
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                &backdrop as *const i32 as *const c_void,
                size_of::<i32>() as u32,
            );
        }

        Ok(Self { hwnd })
    }

    pub fn show(&self, state: &OverlayState) {
        if !state.visible {
            self.hide();
            return;
        }
        let body = if let Some(ref err) = state.error_message {
            format!("zGo Translate Error\n{err}")
        } else {
            format!("[{}]\n{}", state.provider_id, state.translated_text)
        };
        OVERLAY_TEXT.with(|cell| {
            *cell.borrow_mut() = body;
        });

        let r = state.window_rect;
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                r.left,
                r.top,
                r.width(),
                r.height(),
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            let _ = InvalidateRect(self.hwnd, None, true);
        }
    }

    pub fn hide(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }
}

unsafe extern "system" fn overlay_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_KEYDOWN => {
            if wparam.0 == 0x1B {
                // ESC dismisses overlay
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let bg = CreateSolidBrush(COLORREF(0x0024_201E));
            let _ = FillRect(hdc, &ps.rcPaint, bg);
            let _ = DeleteObject(bg);

            SetBkMode(hdc, TRANSPARENT);
            SetTextColor(hdc, COLORREF(0x00F5_F5F5));

            let mut text_w = OVERLAY_TEXT.with(|cell| to_wide_null(&cell.borrow()));
            let mut pad = RECT {
                left: ps.rcPaint.left + 12,
                top: ps.rcPaint.top + 10,
                right: ps.rcPaint.right - 12,
                bottom: ps.rcPaint.bottom - 10,
            };
            let len = text_w.len().saturating_sub(1);
            if len > 0 {
                DrawTextW(hdc, &mut text_w[..len], &mut pad, DT_LEFT | DT_WORDBREAK);
            }
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
