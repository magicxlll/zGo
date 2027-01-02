use std::{
    collections::HashSet,
    path::Path,
    sync::{Arc, Mutex, OnceLock, atomic::Ordering},
};

use windows::{
    Win32::{
        Foundation::{CloseHandle, E_ACCESSDENIED, HANDLE, HWND},
        Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
            Threading::{
                GetCurrentProcess, GetCurrentThreadId, OpenProcess, OpenProcessToken,
                PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
            },
        },
        UI::{
            Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
            WindowsAndMessaging::{
                DispatchMessageW, EVENT_OBJECT_FOCUS, EVENT_SYSTEM_FOREGROUND, GA_ROOT,
                GetAncestor, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, MSG,
                PM_NOREMOVE, PeekMessageW, TranslateMessage, WINEVENT_OUTOFCONTEXT,
            },
        },
    },
    core::PWSTR,
};
use zgo_core::{AppProfile, FieldHints};

use crate::{
    field_probe::{self, ProbeRequest},
    ghost_overlay, selection_icon,
    state::{
        ActiveApp, SharedApp, WM_APP_ELEVATED_NOTICE, WM_THREAD_QUIT, app_profile_to_u8,
        wide_slice_to_string,
    },
};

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

/// Returns whether `process` runs with administrator rights.
fn is_elevated(process: HANDLE) -> bool {
    let mut token = HANDLE::default();
    if let Err(err) = unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) } {
        // The token of a higher-privileged process cannot even be opened.
        return err.code() == E_ACCESSDENIED;
    }
    let token = ProcessHandleGuard(token);
    let mut elevation = TOKEN_ELEVATION::default();
    let mut len = 0u32;
    unsafe {
        GetTokenInformation(
            token.0,
            TokenElevation,
            Some((&raw mut elevation).cast()),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        )
    }
    .is_ok()
        && elevation.TokenIsElevated != 0
}

/// Tells the user once per application that Windows keeps elevated windows out of zGo's reach.
fn notify_if_out_of_reach(shared: &SharedApp, pid: u32, exe_name: &str) {
    static NOTIFIED: Mutex<Option<HashSet<String>>> = Mutex::new(None);
    if is_elevated(unsafe { GetCurrentProcess() }) {
        return;
    }
    let Ok(process) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
    else {
        return;
    };
    let process = ProcessHandleGuard(process);
    if is_elevated(process.0)
        && let Ok(mut seen) = NOTIFIED.lock()
        && seen
            .get_or_insert_with(HashSet::new)
            .insert(exe_name.to_string())
    {
        shared.post_tray(WM_APP_ELEVATED_NOTICE);
    }
}

/// Restricts typing help and asks `field_probe` what the newly focused field is.
fn probe_focused_field(shared: &SharedApp, hwnd: HWND, app_id: &str) {
    let generation = shared.focus_generation.fetch_add(1, Ordering::AcqRel) + 1;
    if field_probe::is_native_password(hwnd) {
        if let Ok(mut hints) = shared.field_hints.lock() {
            *hints = FieldHints {
                app_id: app_id.to_string(),
                is_password: true,
                ..FieldHints::default()
            };
        }
        shared.refresh_input_policy(Some(generation));
        return;
    }
    if let Ok(mut session) = shared.session.lock() {
        let policy = session.policy().while_probing();
        session.set_policy(policy);
    }
    let Ok((excluded, profile)) = shared.engine.lock().map(|st| {
        (
            st.config.is_excluded_app(app_id),
            st.config.app_profile(app_id),
        )
    }) else {
        return;
    };
    // zGo stays out of excluded programs (games, remote desktops) altogether.
    if excluded {
        return;
    }
    field_probe::request(ProbeRequest {
        generation,
        app_id: app_id.to_string(),
        is_browser: profile == AppProfile::BrowserOmnibox,
    });
}

/// Handles keyboard focus moving between fields of the foreground window.
fn handle_field_focus(hwnd: HWND) {
    let Some(shared) = SHARED.get() else {
        return;
    };
    // Popups such as completion lists report focus without taking the keyboard.
    if unsafe { GetAncestor(hwnd, GA_ROOT) } != unsafe { GetForegroundWindow() } {
        return;
    }
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    let app_id = if pid == std::process::id() {
        OWN_APP_ID.to_string()
    } else {
        shared
            .engine
            .lock()
            .map(|st| st.active_app.name.clone())
            .unwrap_or_default()
    };
    probe_focused_field(shared, hwnd, &app_id);
}

/// Application id used while zGo's own windows are focused.
const OWN_APP_ID: &str = "zgo.exe";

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

thread_local! {
    /// Language in use before a terminal got the focus. Only the focus thread switches apps.
    static LANG_BEFORE_TERMINAL: std::cell::RefCell<Option<bool>> =
        const { std::cell::RefCell::new(None) };
}

fn handle_foreground_change(hwnd: HWND) {
    let Some(shared) = SHARED.get() else {
        return;
    };
    let Some((pid, exe_name)) = query_exe_info(hwnd) else {
        return;
    };
    selection_icon::hide();
    // Keep previous app context when focusing zGo's own windows, but not its field policy: the
    // settings page has API key fields.
    if pid == std::process::id() {
        probe_focused_field(shared, hwnd, OWN_APP_ID);
        return;
    }
    shared
        .last_external_hwnd
        .store(hwnd.0 as isize, Ordering::Release);
    let app_id = exe_name.clone();

    let mut config_to_save = None;
    let mut changed = false;
    let mut new_profile: Option<AppProfile> = None;
    let mut new_enabled: Option<bool> = None;

    if let Ok(mut state) = shared.engine.lock() {
        let prev_name = state.active_app.name.clone();
        let prev_excluded = state.active_app.excluded;
        let prev_enabled = shared.vn_enabled.load(Ordering::Acquire);

        if prev_name != exe_name {
            changed = true;

            if state.config.smart_switch {
                if !prev_name.is_empty() && !prev_excluded {
                    let old_entry = state.config.app_lang_memory.insert(prev_name, prev_enabled);
                    if old_entry != Some(prev_enabled) {
                        config_to_save = Some(state.config.clone());
                    }
                }
                let remembered = state.config.app_lang_memory.get(&exe_name).copied();
                let enabled = LANG_BEFORE_TERMINAL.with_borrow_mut(|before| {
                    zgo_core::language_on_app_switch(
                        &state.active_app.name,
                        &exe_name,
                        prev_enabled,
                        remembered,
                        before,
                    )
                });
                if remembered.is_some() || enabled != prev_enabled {
                    state.config.enabled = enabled;
                    new_enabled = Some(enabled);
                }
            }

            let excluded = state.config.is_excluded_app(&exe_name);
            let profile = state.config.app_profile(&exe_name);
            let profile_u8 = app_profile_to_u8(profile);
            let use_shift_left =
                !matches!(profile, AppProfile::CodeTerminal | AppProfile::CadClipboard)
                    && state.config.uses_shift_left(&exe_name);

            state.active_app = ActiveApp {
                name: exe_name,
                excluded,
                use_shift_left,
                profile: profile_u8,
            };
            shared.active_excluded.store(excluded, Ordering::Release);
            shared.active_profile.store(profile_u8, Ordering::Release);
            shared
                .active_use_shift_left
                .store(use_shift_left, Ordering::Release);
            shared
                .terminal_pace_ms
                .store(state.config.terminal_pace_ms, Ordering::Release);
            if profile == AppProfile::CadClipboard
                || state.active_app.name.contains("acad")
                || state.active_app.name.contains("cad")
            {
                crate::diag::log(&format!(
                    "focus changed app={} profile={profile:?} excluded={excluded}",
                    state.active_app.name
                ));
            }
            new_profile = Some(profile);
        }
    }

    if changed {
        shared.clear_active_ghost();
        ghost_overlay::hide();
        if let Ok(mut session) = shared.session.lock() {
            if session.policy().learn {
                let line = session.current_line().trim().to_string();
                if line.chars().count() >= 6 {
                    shared.queue_learn_line(line);
                }
            }
            session.reset();
            if let Some(en) = new_enabled {
                session.set_enabled(en);
                shared.vn_enabled.store(en, Ordering::Release);
            }
            if let Some(prof) = new_profile {
                session.set_profile(prof);
            }
        }
    }

    probe_focused_field(shared, hwnd, &app_id);

    if let Some(cfg) = config_to_save {
        shared.save_config_async(cfg);
    }
    if changed {
        shared.notify_state_changed();
        notify_if_out_of_reach(shared, pid, &app_id);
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
        } else if event == EVENT_OBJECT_FOCUS {
            handle_field_focus(hwnd);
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

    let hooks = [EVENT_SYSTEM_FOREGROUND, EVENT_OBJECT_FOCUS].map(|event| unsafe {
        SetWinEventHook(
            event,
            event,
            None,
            Some(win_event_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        )
    });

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

    for hook in hooks.into_iter().filter(|h| !h.is_invalid()) {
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
