#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod autostart;
#[cfg(windows)]
mod clipboard;
#[cfg(windows)]
mod focus;
#[cfg(windows)]
mod ghost_overlay;
#[cfg(windows)]
mod hook;
#[cfg(windows)]
mod sender;
#[cfg(windows)]
mod state;
#[cfg(windows)]
mod tray;
#[cfg(windows)]
mod updater;
#[cfg(windows)]
mod webview;

#[cfg(windows)]
fn run_windows() {
    use std::{
        sync::{Arc, atomic::AtomicUsize, mpsc},
        thread,
        time::{SystemTime, UNIX_EPOCH},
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
    use zgo_core::{AppConfig, HabitStore};

    use crate::state::{
        HabitMsg, SINGLE_INSTANCE_MUTEX, SendJob, SharedApp, TRAY_CLASS_NAME, WM_APP_OPEN_SETTINGS,
        WM_THREAD_QUIT, to_wide_null,
    };

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    // Remove any leftover .bak binary from a previous OTA self-update.
    updater::cleanup_old_bak();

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
    let ota_auto_check = config.ota_auto_check;
    let habits = HabitStore::load();

    let (sender_tx, sender_rx) = mpsc::sync_channel::<SendJob>(256);
    let (save_tx, save_rx) = mpsc::sync_channel::<AppConfig>(32);
    let (habits_tx, habits_rx) = mpsc::sync_channel::<HabitMsg>(128);
    let pending_jobs = Arc::new(AtomicUsize::new(0));

    let shared = Arc::new(SharedApp::new(
        config,
        habits,
        sender_tx,
        save_tx,
        habits_tx,
        Arc::clone(&pending_jobs),
    ));
    hook::set_shared(Arc::clone(&shared));
    focus::set_shared(Arc::clone(&shared));

    let ghost_rx = ghost_overlay::init_channel();
    let ghost_thread = thread::Builder::new()
        .name("zgo-ghost".to_string())
        .spawn(move || ghost_overlay::run_ghost_loop(ghost_rx))
        .ok();

    let sender_pending = Arc::clone(&pending_jobs);
    let sender_thread = thread::Builder::new()
        .name("zgo-sender".to_string())
        .spawn(move || sender::run_sender_loop(sender_rx, sender_pending))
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

    let habits_shared = Arc::clone(&shared);
    let habits_saver_thread = thread::Builder::new()
        .name("zgo-habits-saver".to_string())
        .spawn(move || {
            while let Ok(first) = habits_rx.recv() {
                let mut dirty = false;
                let mut lines = Vec::new();
                match first {
                    HabitMsg::LearnLine(line) => lines.push(line),
                    HabitMsg::Save => dirty = true,
                }
                while let Ok(next) = habits_rx.try_recv() {
                    match next {
                        HabitMsg::LearnLine(line) => lines.push(line),
                        HabitMsg::Save => dirty = true,
                    }
                }
                let now_ms = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0);
                if let Ok(mut store) = habits_shared.habits.lock() {
                    for line in &lines {
                        store.learn_text(line, now_ms);
                        dirty = true;
                    }
                    if dirty {
                        let _ = store.save();
                    }
                }
                if dirty
                    && habits_shared
                        .settings_open
                        .load(std::sync::atomic::Ordering::Acquire)
                {
                    habits_shared.notify_state_changed();
                }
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

    if ota_auto_check {
        updater::spawn_check_update(Arc::clone(&shared));
    }

    tray::run(Arc::clone(&shared));

    ghost_overlay::quit();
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
    if let Some(t) = ghost_thread {
        let _ = t.join();
    }
    if let Some(t) = saver_thread {
        let _ = t.join();
    }
    if let Some(t) = habits_saver_thread {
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
