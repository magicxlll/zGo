//! Win32 UI Automation (`IUIAutomation`), `GetClipboardSequenceNumber()` polling, and `SendInput` capture.

use windows::core::{Interface, BSTR};
use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber, OpenClipboard,
    SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationTextPattern, IUIAutomationValuePattern,
    UIA_TextPatternId, UIA_ValuePatternId,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL,
};
use windows::Win32::UI::WindowsAndMessaging::{GetGUIThreadInfo, GUITHREADINFO};

use crate::capture::CaptureBackend;
use crate::overlay_model::Rect;

const CF_UNICODETEXT: u32 = 13;
const VK_A: u16 = 0x41;
const VK_C: u16 = 0x43;
const VK_V: u16 = 0x56;

#[derive(Debug, Default)]
pub struct WinCaptureBackend;

struct ComStaGuard;
impl ComStaGuard {
    fn enter() -> Option<Self> {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        hr.is_ok().then_some(Self)
    }
}
impl Drop for ComStaGuard {
    fn drop(&mut self) {
        unsafe {
            CoUninitialize();
        }
    }
}

fn rect_from_win(r: RECT) -> Option<Rect> {
    if r.right <= r.left && r.bottom <= r.top {
        None
    } else {
        Some(Rect {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        })
    }
}

fn send_ctrl_combo(vk: u16) -> bool {
    let make_key = |code: u16, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(code),
                wScan: 0,
                dwFlags: if up {
                    KEYEVENTF_KEYUP
                } else {
                    Default::default()
                },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let inputs = [
        make_key(VK_CONTROL.0, false),
        make_key(vk, false),
        make_key(vk, true),
        make_key(VK_CONTROL.0, true),
    ];
    let sent = unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
    sent == inputs.len() as u32
}

impl CaptureBackend for WinCaptureBackend {
    fn try_uia_selected_text(&self) -> Option<(String, Option<Rect>)> {
        let _com = ComStaGuard::enter();
        let uia: IUIAutomation =
            unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()? };
        let focused = unsafe { uia.GetFocusedElement().ok()? };
        let rect = unsafe { focused.CurrentBoundingRectangle().ok() }.and_then(rect_from_win);

        let pat_unk = unsafe { focused.GetCurrentPattern(UIA_TextPatternId).ok()? };
        let text_pat: IUIAutomationTextPattern = pat_unk.cast().ok()?;
        let ranges = unsafe { text_pat.GetSelection().ok()? };
        let count = unsafe { ranges.Length().ok()? };
        if count <= 0 {
            return None;
        }
        let mut combined = String::new();
        for i in 0..count {
            if let Ok(range) = unsafe { ranges.GetElement(i) } {
                if let Ok(bstr) = unsafe { range.GetText(-1) } {
                    combined.push_str(&bstr.to_string());
                }
            }
        }
        (!combined.is_empty()).then_some((combined, rect))
    }

    fn try_uia_value_text(&self) -> Option<(String, Option<Rect>)> {
        let _com = ComStaGuard::enter();
        let uia: IUIAutomation =
            unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()? };
        let focused = unsafe { uia.GetFocusedElement().ok()? };
        let rect = unsafe { focused.CurrentBoundingRectangle().ok() }.and_then(rect_from_win);

        let pat_unk = unsafe { focused.GetCurrentPattern(UIA_ValuePatternId).ok()? };
        let val_pat: IUIAutomationValuePattern = pat_unk.cast().ok()?;
        let val: BSTR = unsafe { val_pat.CurrentValue().ok()? };
        let s = val.to_string();
        (!s.is_empty()).then_some((s, rect))
    }

    fn clipboard_sequence_number(&self) -> u32 {
        unsafe { GetClipboardSequenceNumber() }
    }

    fn read_clipboard_text(&self) -> Option<String> {
        if unsafe { OpenClipboard(HWND::default()) }.is_err() {
            return None;
        }
        let result = (|| {
            let h = unsafe { GetClipboardData(CF_UNICODETEXT).ok()? };
            let ptr = unsafe { GlobalLock(HGLOBAL(h.0)) } as *const u16;
            if ptr.is_null() {
                return None;
            }
            let mut len = 0usize;
            while unsafe { *ptr.add(len) } != 0 {
                len += 1;
                if len > 1_048_576 {
                    break;
                }
            }
            let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
            let text = String::from_utf16_lossy(slice);
            unsafe {
                let _ = GlobalUnlock(HGLOBAL(h.0));
            }
            Some(text)
        })();
        unsafe {
            let _ = CloseClipboard();
        }
        result
    }

    fn write_clipboard_text(&self, text: &str) -> bool {
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let byte_len = wide.len() * 2;
        let Ok(hmem) = (unsafe { GlobalAlloc(GMEM_MOVEABLE, byte_len) }) else {
            return false;
        };
        let ptr = unsafe { GlobalLock(hmem) } as *mut u16;
        if ptr.is_null() {
            return false;
        }
        unsafe {
            std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
            let _ = GlobalUnlock(hmem);
        }

        if unsafe { OpenClipboard(HWND::default()) }.is_err() {
            return false;
        }
        let _ = unsafe { EmptyClipboard() };
        let ok = unsafe { SetClipboardData(CF_UNICODETEXT, HANDLE(hmem.0)) }.is_ok();
        unsafe {
            let _ = CloseClipboard();
        }
        ok
    }

    fn clear_clipboard(&self) -> bool {
        if unsafe { OpenClipboard(HWND::default()) }.is_err() {
            return false;
        }
        let ok = unsafe { EmptyClipboard() }.is_ok();
        unsafe {
            let _ = CloseClipboard();
        }
        ok
    }

    fn send_copy_shortcut(&self) -> bool {
        send_ctrl_combo(VK_C)
    }

    fn send_paste_shortcut(&self, select_all_first: bool) -> bool {
        if select_all_first && !send_ctrl_combo(VK_A) {
            return false;
        }
        if select_all_first {
            self.sleep_ms(10);
        }
        send_ctrl_combo(VK_V)
    }

    fn focused_caret_rect(&self) -> Option<Rect> {
        let mut gui = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        if unsafe { GetGUIThreadInfo(0, &mut gui) }.is_err() {
            return None;
        }
        if gui.hwndCaret.0.is_null() {
            return None;
        }
        let mut tl = POINT {
            x: gui.rcCaret.left,
            y: gui.rcCaret.top,
        };
        let mut br = POINT {
            x: gui.rcCaret.right,
            y: gui.rcCaret.bottom,
        };
        unsafe {
            let _ = ClientToScreen(gui.hwndCaret, &mut tl);
            let _ = ClientToScreen(gui.hwndCaret, &mut br);
        }
        Some(Rect {
            left: tl.x,
            top: tl.y,
            right: br.x,
            bottom: br.y,
        })
    }

    fn sleep_ms(&self, ms: u64) {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
}
