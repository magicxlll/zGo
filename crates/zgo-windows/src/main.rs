#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod autostart;
#[cfg(windows)]
mod clipboard;
#[cfg(windows)]
mod focus;
#[cfg(windows)]
mod hook;
#[cfg(windows)]
mod sender;
#[cfg(windows)]
mod state;
#[cfg(windows)]
mod tray;
#[cfg(windows)]
mod webview;

#[cfg(windows)]
fn run_windows() {
    use std::{
        sync::{Arc, mpsc},
        thread,
    };

    use windows::{
        Win32::{
            Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, LPARAM, WPARAM},
            System::Threading::CreateMutexW,
            UI::{
                HiDpi::{
                    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
                },
                WindowsAndMessaging::{FindWindowW, PostMessageW},
            },
        },
        core::PCWSTR,
    };
    use zgo_core::AppConfig;

    use crate::state::{
        SINGLE_INSTANCE_MUTEX, SendJob, SharedApp, TRAY_CLASS_NAME, WM_APP_OPEN_SETTINGS,
        WM_THREAD_QUIT, to_wide_null,
    };

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let mutex_name = to_wide_null(SINGLE_INSTANCE_MUTEX);
    let mutex_handle = unsafe { CreateMutexW(None, false, PCWSTR(mutex_name.as_ptr())) };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        let class_name = to_wide_null(TRAY_CLASS_NAME);
        if let Ok(hwnd) = unsafe { FindWindowW(PCWSTR(class_name.as_ptr()), None) } {
            unsafe {
                let _ = PostMessageW(hwnd, WM_APP_OPEN_SETTINGS, WPARAM(0), LPARAM(0));
            }
        }
        if let Ok(h) = mutex_handle {
            unsafe {
                let _ = CloseHandle(h);
            }
        }
        return;
    }

    let config = AppConfig::load();
    let (sender_tx, sender_rx) = mpsc::sync_channel::<SendJob>(256);
    let (save_tx, save_rx) = mpsc::sync_channel::<AppConfig>(32);

    let shared = Arc::new(SharedApp::new(config, sender_tx, save_tx));
    hook::set_shared(Arc::clone(&shared));
    focus::set_shared(Arc::clone(&shared));

    let sender_thread = thread::Builder::new()
        .name("zgo-sender".to_string())
        .spawn(move || sender::run_sender_loop(sender_rx))
        .ok();

    let saver_thread = thread::Builder::new()
        .name("zgo-config-saver".to_string())
        .spawn(move || {
            while let Ok(mut cfg) = save_rx.recv() {
                // Coalesce burst updates so rapid toggles only hit disk once.
                while let Ok(newer) = save_rx.try_recv() {
                    cfg = newer;
                }
                let _ = cfg.save();
            }
        })
        .ok();

    let hook_shared = Arc::clone(&shared);
    let hook_thread = thread::Builder::new()
        .name("zgo-hook".to_string())
        .spawn(move || hook::run_hook_loop(hook_shared))
        .ok();

    let focus_shared = Arc::clone(&shared);
    let focus_thread = thread::Builder::new()
        .name("zgo-focus".to_string())
        .spawn(move || focus::run_focus_loop(focus_shared))
        .ok();

    tray::run(Arc::clone(&shared));

    shared.post_hook_thread(WM_THREAD_QUIT);
    shared.post_focus_thread(WM_THREAD_QUIT);
    drop(shared);

    if let Some(t) = hook_thread {
        let _ = t.join();
    }
    if let Some(t) = focus_thread {
        let _ = t.join();
    }
    if let Some(t) = sender_thread {
        let _ = t.join();
    }
    if let Some(t) = saver_thread {
        let _ = t.join();
    }

    if let Ok(h) = mutex_handle {
        unsafe {
            let _ = CloseHandle(h);
        }
    }
}

fn main() {
    #[cfg(windows)]
    run_windows();
}
