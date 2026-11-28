//! Win32 System Tray notification icon & context menu for `zgo-host.exe`.

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos, LoadIconW, PostMessageW,
    SetForegroundWindow, TrackPopupMenu, HICON, IDI_APPLICATION, MF_SEPARATOR, MF_STRING,
    TPM_BOTTOMALIGN, TPM_LEFTALIGN, WM_COMMAND, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_RBUTTONUP,
};

use super::icon::create_zgo_badge_icon;

pub const WM_TRAY_CALLBACK: u32 = 0x8000 + 42;
pub const CMD_TOGGLE_VN: usize = 1001;
pub const CMD_SWITCH_METHOD: usize = 1002;
pub const CMD_TRANSLATE_NOW: usize = 1003;
pub const CMD_TOGGLE_SMARTSWITCH: usize = 1004;
pub const CMD_OPEN_SETTINGS: usize = 1005;
pub const CMD_ACTIVATE_TSF: usize = 1006;
pub const CMD_EXIT: usize = 1099;

pub struct TrayIcon {
    hwnd: HWND,
    id: u32,
    owned_icon: Option<HICON>,
}

impl TrayIcon {
    pub fn attach(hwnd: HWND) -> Result<Self, String> {
        let custom_icon = create_zgo_badge_icon();
        let icon = match custom_icon {
            Some(ic) => ic,
            None => unsafe { LoadIconW(None, IDI_APPLICATION) }.map_err(|e| e.to_string())?,
        };
        let mut tip = [0u16; 128];
        for (i, ch) in "zGo — Bộ gõ Tiếng Việt TSF & Dịch thuật"
            .encode_utf16()
            .take(127)
            .enumerate()
        {
            tip[i] = ch;
        }

        let nid = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAY_CALLBACK,
            hIcon: icon,
            szTip: tip,
            ..Default::default()
        };

        let ok = unsafe { Shell_NotifyIconW(NIM_ADD, &nid) }.as_bool();
        if !ok {
            if let Some(ic) = custom_icon {
                unsafe {
                    let _ = DestroyIcon(ic);
                }
            }
            return Err("Shell_NotifyIconW(NIM_ADD) failed".to_string());
        }
        Ok(Self {
            hwnd,
            id: 1,
            owned_icon: custom_icon,
        })
    }

    pub fn handle_callback(
        hwnd: HWND,
        lparam: LPARAM,
        vn_enabled: bool,
        is_telex: bool,
        smart_switch_enabled: bool,
    ) {
        let event = lparam.0 as u32 & 0xFFFF;
        if event == WM_LBUTTONUP || event == WM_LBUTTONDBLCLK {
            unsafe {
                let _ = PostMessageW(hwnd, WM_COMMAND, WPARAM(CMD_OPEN_SETTINGS), LPARAM(0));
            }
            return;
        }
        if event != WM_RBUTTONUP {
            return;
        }
        let Ok(menu) = (unsafe { CreatePopupMenu() }) else {
            return;
        };

        let toggle_label = if vn_enabled {
            "Tắt Tiếng Việt [VN -> EN]"
        } else {
            "Bật Tiếng Việt [EN -> VN]"
        };
        let method_label = if is_telex {
            "Đổi Kiểu Gõ (Hiện tại: Telex -> VNI)"
        } else {
            "Đổi Kiểu Gõ (Hiện tại: VNI -> Telex)"
        };
        let smart_label = if smart_switch_enabled {
            "SmartSwitch theo App: BẬT"
        } else {
            "SmartSwitch theo App: TẮT"
        };

        let append = |id: usize, label: &str| {
            let wide: Vec<u16> = label.encode_utf16().chain(std::iter::once(0)).collect();
            unsafe {
                let _ = AppendMenuW(menu, MF_STRING, id, PCWSTR(wide.as_ptr()));
            }
        };

        append(CMD_OPEN_SETTINGS, "Mở Cài đặt zGo...");
        append(CMD_ACTIVATE_TSF, "Kích hoạt bàn phím zGo TSF ngay");
        unsafe {
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        }
        append(CMD_TOGGLE_VN, toggle_label);
        append(CMD_SWITCH_METHOD, method_label);
        append(CMD_TOGGLE_SMARTSWITCH, smart_label);
        append(CMD_TRANSLATE_NOW, "Dịch đoạn đang chọn (Ctrl+Alt+T)");
        unsafe {
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        }
        append(CMD_EXIT, "Thoát zGo");

        let mut pt = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(hwnd);
            let _ = TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN,
                pt.x,
                pt.y,
                0,
                hwnd,
                None,
            );
            let _ = DestroyMenu(menu);
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        let nid = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: self.id,
            ..Default::default()
        };
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            if let Some(ic) = self.owned_icon.take() {
                let _ = DestroyIcon(ic);
            }
        }
    }
}
