//! Win32 System Tray notification icon & context menu for `zgo-host.exe`.

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, LoadIconW, SetForegroundWindow,
    TrackPopupMenu, IDI_APPLICATION, MF_STRING, TPM_BOTTOMALIGN, TPM_LEFTALIGN, WM_RBUTTONUP,
};

pub const WM_TRAY_CALLBACK: u32 = 0x8000 + 42;
pub const CMD_TOGGLE_VN: usize = 1001;
pub const CMD_SWITCH_METHOD: usize = 1002;
pub const CMD_TRANSLATE_NOW: usize = 1003;
pub const CMD_TOGGLE_SMARTSWITCH: usize = 1004;
pub const CMD_OPEN_SETTINGS: usize = 1005;
pub const CMD_EXIT: usize = 1099;

pub struct TrayIcon {
    hwnd: HWND,
    id: u32,
}

impl TrayIcon {
    pub fn attach(hwnd: HWND) -> Result<Self, String> {
        let icon = unsafe { LoadIconW(None, IDI_APPLICATION) }.map_err(|e| e.to_string())?;
        let mut tip = [0u16; 128];
        for (i, ch) in "zGo — Vietnamese IME & Hybrid Translate"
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
            return Err("Shell_NotifyIconW(NIM_ADD) failed".to_string());
        }
        Ok(Self { hwnd, id: 1 })
    }

    pub fn handle_callback(
        hwnd: HWND,
        lparam: LPARAM,
        vn_enabled: bool,
        is_telex: bool,
        smart_switch_enabled: bool,
    ) {
        if (lparam.0 as u32 & 0xFFFF) != WM_RBUTTONUP {
            return;
        }
        let Ok(menu) = (unsafe { CreatePopupMenu() }) else {
            return;
        };

        let toggle_label = if vn_enabled {
            "Disable Vietnamese [VN -> EN]"
        } else {
            "Enable Vietnamese [EN -> VN]"
        };
        let method_label = if is_telex {
            "Switch Input Method (Current: Telex -> VNI)"
        } else {
            "Switch Input Method (Current: VNI -> Telex)"
        };
        let smart_label = if smart_switch_enabled {
            "SmartSwitch per App: ON (Click to disable)"
        } else {
            "SmartSwitch per App: OFF (Click to enable)"
        };

        let append = |id: usize, label: &str| {
            let wide: Vec<u16> = label.encode_utf16().chain(std::iter::once(0)).collect();
            unsafe {
                let _ = AppendMenuW(menu, MF_STRING, id, PCWSTR(wide.as_ptr()));
            }
        };

        append(CMD_TOGGLE_VN, toggle_label);
        append(CMD_SWITCH_METHOD, method_label);
        append(CMD_TOGGLE_SMARTSWITCH, smart_label);
        append(CMD_TRANSLATE_NOW, "Translate Selection Now");
        append(CMD_OPEN_SETTINGS, "Settings...");
        append(CMD_EXIT, "Exit zGo");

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
        let _ = WPARAM::default;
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
        }
    }
}
