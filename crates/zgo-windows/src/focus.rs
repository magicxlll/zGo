use std::{
    path::Path,
    sync::{Arc, OnceLock, atomic::Ordering},
};

use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, HWND},
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
            Threading::{
                GetCurrentThreadId, OpenProcess, PROCESS_NAME_WIN32,
                PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
            },
        },
        UI::{
            Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
            WindowsAndMessaging::{
                DispatchMessageW, EVENT_SYSTEM_FOREGROUND, GetForegroundWindow, GetMessageW,
                GetWindowThreadProcessId, MSG, PM_NOREMOVE, PeekMessageW, TranslateMessage,
                WINEVENT_OUTOFCONTEXT,
            },
        },
    },
    core::PWSTR,
};

use crate::state::{ActiveApp, SharedApp, WM_THREAD_QUIT, wide_slice_to_string};

static SHARED: OnceLock<Arc<SharedApp>> = OnceLock::new();

pub fn set_shared(shared: Arc<SharedApp>) {
    let _ = SHARED.set(shared);
}

struct ProcessHandleGuard(HANDLE);

impl Drop for ProcessHandleGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn query_exe_info(hwnd: HWND) -> Option<(u32, String)> {
    if hwnd.0.is_null() {
        return None;
    }
    let mut pid: u32 = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    if pid == 0 {
        return None;
    }
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let guard = ProcessHandleGuard(handle);

    let mut buf = vec![0u16; 1024];
    let mut len = buf.len() as u32;
    let ok = unsafe {
        QueryFullProcessImageNameW(
            guard.0,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
    };
    if ok.is_err() || len == 0 {
        return None;
    }
    let full = wide_slice_to_string(&buf[..len as usize]);
    let name = Path::new(&full)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(&full)
        .to_ascii_lowercase();
    Some((pid, name))
}

fn handle_foreground_change(hwnd: HWND) {
    let Some(shared) = SHARED.get() else {
        return;
    };
    let Some((pid, exe_name)) = query_exe_info(hwnd) else {
        return;
    };
    // Keep previous app context when focusing zGo's own Settings window.
    if pid == std::process::id() {
        return;
    }

    let mut config_to_save = None;
    let mut changed = false;

    if let Ok(mut state) = shared.engine.lock() {
        let prev_name = state.active_app.name.clone();
        let prev_excluded = state.active_app.excluded;
        let prev_enabled = state.session.is_enabled();

        if prev_name != exe_name {
            changed = true;
            state.session.reset();

            if state.config.smart_switch {
                if !prev_name.is_empty() && !prev_excluded {
                    let old_entry = state.config.app_lang_memory.insert(prev_name, prev_enabled);
                    if old_entry != Some(prev_enabled) {
                        config_to_save = Some(state.config.clone());
                    }
                }
                if let Some(&remembered) = state.config.app_lang_memory.get(&exe_name) {
                    state.session.set_enabled(remembered);
                    state.config.enabled = remembered;
                }
            }

            let excluded = state.config.is_excluded_app(&exe_name);
            let use_shift_left = state.config.uses_shift_left(&exe_name);
            state.active_app = ActiveApp {
                name: exe_name,
                excluded,
                use_shift_left,
            };
        }
    }

    if let Some(cfg) = config_to_save {
        shared.save_config_async(cfg);
    }
    if changed {
        shared.notify_state_changed();
    }
}

extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _id_event_thread: u32,
    _event_time: u32,
) {
    let _ = std::panic::catch_unwind(|| {
        if event == EVENT_SYSTEM_FOREGROUND {
            handle_foreground_change(hwnd);
        }
    });
}

pub fn run_focus_loop(shared: Arc<SharedApp>) {
    let tid = unsafe { GetCurrentThreadId() };
    shared.focus_thread_id.store(tid, Ordering::Release);

    let com_ok = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();

    let mut init_msg = MSG::default();
    unsafe {
        let _ = PeekMessageW(&mut init_msg, None, 0, 0, PM_NOREMOVE);
    }

    let hook = unsafe {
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

    // Seed initial foreground app right away.
    let initial_hwnd = unsafe { GetForegroundWindow() };
    handle_foreground_change(initial_hwnd);

    let mut msg = MSG::default();
    loop {
        let ret = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if ret.0 <= 0 || msg.message == WM_THREAD_QUIT {
            break;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    if !hook.is_invalid() {
        unsafe {
            let _ = UnhookWinEvent(hook);
        }
    }
    if com_ok {
        unsafe {
            CoUninitialize();
        }
    }
    shared.focus_thread_id.store(0, Ordering::Release);
}
