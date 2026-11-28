//! Win32 foreground window & UIA ControlType observer feeding `HostDaemon::on_active_context_changed`.

use std::sync::Arc;

use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, HWND};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId, EVENT_OBJECT_FOCUS,
    EVENT_SYSTEM_FOREGROUND, WINEVENT_OUTOFCONTEXT,
};
use zgo_tsf::ipc::UiaControlKind;

use crate::rules::ActiveWindowContext;

const UIA_BUTTON_CONTROL_TYPE_ID: i32 = 50000;
const UIA_COMBO_BOX_CONTROL_TYPE_ID: i32 = 50003;
const UIA_EDIT_CONTROL_TYPE_ID: i32 = 50004;
const UIA_MENU_CONTROL_TYPE_ID: i32 = 50009;
const UIA_MENU_ITEM_CONTROL_TYPE_ID: i32 = 50011;
const UIA_DOCUMENT_CONTROL_TYPE_ID: i32 = 50030;
const UIA_CUSTOM_CONTROL_TYPE_ID: i32 = 50025;

pub type ContextCallback = Arc<dyn Fn(ActiveWindowContext) + Send + Sync>;

thread_local! {
    static HOOK_CB: std::cell::RefCell<Option<ContextCallback>> = const { std::cell::RefCell::new(None) };
    static HOOK_UI_THREAD_COM: std::cell::RefCell<bool> = const { std::cell::RefCell::new(false) };
}

pub struct ForegroundFocusWatcher {
    hook_fg: HWINEVENTHOOK,
    hook_focus: HWINEVENTHOOK,
}

impl ForegroundFocusWatcher {
    /// Installs out-of-context WinEvent hooks for foreground window & UI focus transitions.
    pub fn install(on_context: ContextCallback) -> Result<Self, String> {
        HOOK_CB.with(|cell| {
            *cell.borrow_mut() = Some(Arc::clone(&on_context));
        });
        HOOK_UI_THREAD_COM.with(|c| {
            let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            *c.borrow_mut() = hr.is_ok();
        });

        let hook_fg = unsafe {
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(win_event_proc),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        };
        if hook_fg.0.is_null() {
            return Err("SetWinEventHook(EVENT_SYSTEM_FOREGROUND) failed".to_string());
        }

        let hook_focus = unsafe {
            SetWinEventHook(
                EVENT_OBJECT_FOCUS,
                EVENT_OBJECT_FOCUS,
                None,
                Some(win_event_proc),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        };

        // Prime initial foreground context right away
        on_context(inspect_foreground_context());

        Ok(Self {
            hook_fg,
            hook_focus,
        })
    }
}

impl Drop for ForegroundFocusWatcher {
    fn drop(&mut self) {
        unsafe {
            if !self.hook_fg.0.is_null() {
                let _ = UnhookWinEvent(self.hook_fg);
            }
            if !self.hook_focus.0.is_null() {
                let _ = UnhookWinEvent(self.hook_focus);
            }
        }
        HOOK_CB.with(|cell| {
            *cell.borrow_mut() = None;
        });
        HOOK_UI_THREAD_COM.with(|c| {
            if *c.borrow() {
                unsafe { CoUninitialize() };
                *c.borrow_mut() = false;
            }
        });
    }
}

unsafe extern "system" fn win_event_proc(
    _h_win_event_hook: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _id_event_thread: u32,
    _dwms_event_time: u32,
) {
    let target = if hwnd.0.is_null() {
        GetForegroundWindow()
    } else {
        hwnd
    };
    if target.0.is_null() {
        return;
    }
    let fg = GetForegroundWindow();
    let effective = if fg.0.is_null() { target } else { fg };
    let ctx = inspect_hwnd_context(effective);
    // Keep displaying/remembering the actual target application rather than zgo-host itself.
    if ctx.process_name.eq_ignore_ascii_case("zgo-host.exe") {
        return;
    }
    HOOK_CB.with(|cell| {
        if let Some(cb) = cell.borrow().as_ref() {
            cb(ctx);
        }
    });
}

pub fn inspect_foreground_context() -> ActiveWindowContext {
    let fg = unsafe { GetForegroundWindow() };
    if fg.0.is_null() {
        return ActiveWindowContext::default();
    }
    inspect_hwnd_context(fg)
}

fn inspect_hwnd_context(hwnd: HWND) -> ActiveWindowContext {
    let process_name = query_process_basename(hwnd);
    let window_title = query_window_title(hwnd);
    let uia_control = inspect_focused_uia_control(&process_name, &window_title);
    ActiveWindowContext {
        process_name,
        window_title,
        uia_control,
    }
}

fn query_process_basename(hwnd: HWND) -> String {
    let mut pid: u32 = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    if pid == 0 {
        return String::new();
    }
    let Ok(proc_handle) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
    else {
        return String::new();
    };
    let mut buf = vec![0u16; 512];
    let mut len = buf.len() as u32;
    let ok = unsafe {
        QueryFullProcessImageNameW(
            proc_handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
    }
    .is_ok();
    unsafe {
        let _ = CloseHandle(proc_handle);
    }
    if !ok || len == 0 {
        return String::new();
    }
    let full = String::from_utf16_lossy(&buf[..len as usize]);
    full.rsplit(['\\', '/']).next().unwrap_or("").to_string()
}

fn query_window_title(hwnd: HWND) -> String {
    let mut buf = vec![0u16; 512];
    let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
    if len <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize])
}

fn inspect_focused_uia_control(process_name: &str, window_title: &str) -> UiaControlKind {
    let Ok(uia) = (unsafe {
        CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
    }) else {
        return UiaControlKind::Unknown;
    };
    let Ok(el) = (unsafe { uia.GetFocusedElement() }) else {
        return UiaControlKind::Unknown;
    };
    if let Ok(is_pw) = unsafe { el.CurrentIsPassword() } {
        if is_pw.as_bool() {
            return UiaControlKind::Password;
        }
    }
    let lower_proc = process_name.to_ascii_lowercase();
    let lower_title = window_title.to_ascii_lowercase();
    if lower_proc.contains("terminal")
        || lower_proc == "cmd.exe"
        || lower_proc == "powershell.exe"
        || lower_proc == "pwsh.exe"
        || lower_title.contains("terminal")
    {
        return UiaControlKind::Terminal;
    }

    let Ok(ctrl_id) = (unsafe { el.CurrentControlType() }) else {
        return UiaControlKind::Unknown;
    };
    match ctrl_id.0 {
        UIA_EDIT_CONTROL_TYPE_ID => UiaControlKind::Edit,
        UIA_DOCUMENT_CONTROL_TYPE_ID => UiaControlKind::Document,
        UIA_COMBO_BOX_CONTROL_TYPE_ID => UiaControlKind::ComboBox,
        UIA_BUTTON_CONTROL_TYPE_ID | UIA_MENU_CONTROL_TYPE_ID | UIA_MENU_ITEM_CONTROL_TYPE_ID => {
            UiaControlKind::ButtonOrMenu
        }
        UIA_CUSTOM_CONTROL_TYPE_ID => UiaControlKind::Custom,
        _ => UiaControlKind::Unknown,
    }
}
