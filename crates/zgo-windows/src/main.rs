#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

/// Records a diagnostic typing event. Compiles to nothing unless built with the `trace` feature.
#[cfg(all(windows, feature = "trace"))]
macro_rules! trace_event {
    ($($body:tt)*) => {
        if crate::trace::is_on() {
            crate::trace::emit(serde_json::json!({ $($body)* }));
        }
    };
}
#[cfg(all(windows, not(feature = "trace")))]
macro_rules! trace_event {
    ($($body:tt)*) => {};
}

#[cfg(windows)]
mod autostart;
#[cfg(windows)]
mod cad_bridge;
#[cfg(windows)]
mod capture;
#[cfg(windows)]
mod clipboard;
#[cfg(windows)]
mod diag;
#[cfg(windows)]
mod field_probe;
#[cfg(windows)]
mod focus;
#[cfg(windows)]
mod ghost_overlay;
#[cfg(windows)]
mod hook;
#[cfg(windows)]
mod ocr;
#[cfg(windows)]
mod scanner_service;
#[cfg(windows)]
mod secrets;
#[cfg(windows)]
mod selection_icon;
#[cfg(windows)]
mod sender;
#[cfg(windows)]
mod smart_case;
#[cfg(windows)]
mod state;
#[cfg(all(windows, feature = "trace"))]
mod trace;
#[cfg(windows)]
mod translate_overlay;
#[cfg(windows)]
mod translate_service;
#[cfg(windows)]
mod tray;
#[cfg(windows)]
mod tts;
#[cfg(windows)]
mod updater;
#[cfg(windows)]
mod webview;

#[cfg(windows)]
struct HandleGuard(windows::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl Drop for HandleGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

#[cfg(windows)]
fn is_same_executable(pid: u32) -> bool {
    use crate::state::wide_slice_to_string;
    use std::{fs, path::Path};
    use windows::{
        Win32::System::Threading::{
            OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
            QueryFullProcessImageNameW,
        },
        core::PWSTR,
    };

    if pid == 0 {
        return false;
    }
    let Ok(cur_exe) = std::env::current_exe() else {
        return false;
    };
    let Ok(proc_handle) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
    else {
        return false;
    };
    let _guard = HandleGuard(proc_handle);

    let mut buf = vec![0u16; 1024];
    let mut len = buf.len() as u32;
    if unsafe {
        QueryFullProcessImageNameW(
            proc_handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
    }
    .is_err()
        || len == 0
    {
        return false;
    }
    let other_path_str = wide_slice_to_string(&buf[..len as usize]);
    let other_path = Path::new(&other_path_str);
    let cur_str = cur_exe.display().to_string();
    if !other_path_str.eq_ignore_ascii_case(&cur_str) {
        return false;
    }
    match (fs::metadata(&cur_exe), fs::metadata(other_path)) {
        (Ok(a), Ok(b)) => a.len() == b.len() && a.modified().ok() == b.modified().ok(),
        _ => false,
    }
}

#[cfg(windows)]
fn stop_process(pid: u32, graceful_wait_ms: u32, force_wait_ms: u32) {
    use windows::Win32::{
        Foundation::WAIT_OBJECT_0,
        System::Threading::{
            OpenProcess, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess,
            WaitForSingleObject,
        },
    };

    if pid == 0 || pid == std::process::id() {
        return;
    }
    let Ok(proc_handle) =
        (unsafe { OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, false, pid) })
    else {
        diag::log(&format!(
            "cannot open old process pid={pid} for takeover (may be elevated)"
        ));
        return;
    };
    let _guard = HandleGuard(proc_handle);

    if graceful_wait_ms > 0 {
        let wait = unsafe { WaitForSingleObject(proc_handle, graceful_wait_ms) };
        if wait == WAIT_OBJECT_0 {
            diag::log(&format!("old process pid={pid} exited gracefully"));
            return;
        }
    }

    diag::log(&format!("force-terminating old process pid={pid}"));
    unsafe {
        let _ = TerminateProcess(proc_handle, 0);
        let _ = WaitForSingleObject(proc_handle, force_wait_ms);
    }
}

#[cfg(windows)]
fn is_zgo_exe_name(lower_name: &str) -> bool {
    matches!(
        lower_name,
        "zgo.exe" | "zgo-x64.exe" | "zgo-arm64.exe" | "zgo-host.exe"
    ) || (lower_name.ends_with(".exe")
        && (lower_name.starts_with("zgo-x64")
            || lower_name.starts_with("zgo-arm64")
            || lower_name.starts_with("zgo (")))
}

#[cfg(windows)]
fn terminate_zombie_zgo_processes() {
    use crate::state::wide_slice_to_string;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };

    let Ok(snap) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        diag::log("CreateToolhelp32Snapshot failed while scanning zombies");
        return;
    };
    let _snap_guard = HandleGuard(snap);

    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let my_pid = std::process::id();

    if unsafe { Process32FirstW(snap, &mut entry) }.is_err() {
        return;
    }
    loop {
        let pid = entry.th32ProcessID;
        if pid != my_pid {
            let lower_name = wide_slice_to_string(&entry.szExeFile).to_ascii_lowercase();
            if is_zgo_exe_name(&lower_name) {
                diag::log(&format!(
                    "terminating zombie process pid={pid} name={lower_name}"
                ));
                stop_process(pid, 0, 1500);
            }
        }
        if unsafe { Process32NextW(snap, &mut entry) }.is_err() {
            break;
        }
    }
}

#[cfg(windows)]
fn acquire_single_instance(
    initial_window: Option<crate::state::WindowMode>,
    force_replace: bool,
) -> Option<windows::Win32::Foundation::HANDLE> {
    use crate::state::{
        SINGLE_INSTANCE_MUTEX, TRAY_CLASS_NAME, WM_APP_OPEN_ADVANCED, WM_APP_OPEN_SETTINGS,
        WM_APP_PING, WM_APP_QUIT, WindowMode, ZGO_PING_ACK, to_wide_null,
    };
    use std::{thread, time::Duration};
    use windows::{
        Win32::{
            Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, LPARAM, WPARAM},
            System::Threading::CreateMutexW,
            UI::WindowsAndMessaging::{
                ASFW_ANY, AllowSetForegroundWindow, FindWindowW, GetWindowThreadProcessId,
                PostMessageW, SMTO_ABORTIFHUNG, SMTO_BLOCK, SendMessageTimeoutW,
            },
        },
        core::PCWSTR,
    };

    let mutex_name = to_wide_null(SINGLE_INSTANCE_MUTEX);
    let handle = match unsafe { CreateMutexW(None, false, PCWSTR(mutex_name.as_ptr())) } {
        Ok(h) => h,
        Err(err) => {
            diag::log(&format!("CreateMutexW failed: {err}"));
            diag::show_error_dialog(
                "zGo — Lỗi khởi chạy",
                &format!(
                    "Không thể khởi tạo khóa phiên chạy.\n\nChi tiết: {err}\nNhật ký: {}",
                    diag::log_path().display()
                ),
            );
            return None;
        }
    };

    if unsafe { GetLastError() } != ERROR_ALREADY_EXISTS {
        return Some(handle);
    }

    // CRITICAL: close our duplicate handle immediately before stopping/waiting on the old
    // process, otherwise our own open handle keeps the named mutex alive.
    unsafe {
        let _ = CloseHandle(handle);
    }

    let class_name = to_wide_null(TRAY_CLASS_NAME);
    if let Ok(hwnd) = unsafe { FindWindowW(PCWSTR(class_name.as_ptr()), None) }
        && !hwnd.0.is_null()
    {
        let mut old_pid: u32 = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut old_pid));
        }

        let mut ping_res: usize = 0;
        let ping_ok = unsafe {
            SendMessageTimeoutW(
                hwnd,
                WM_APP_PING,
                WPARAM(0),
                LPARAM(0),
                SMTO_ABORTIFHUNG | SMTO_BLOCK,
                1500,
                Some(&mut ping_res),
            )
            .0 != 0
        };
        let same_exe = is_same_executable(old_pid);

        if ping_ok && ping_res == ZGO_PING_ACK as usize && !force_replace && same_exe {
            if initial_window.is_none() {
                diag::log(&format!(
                    "same instance pid={old_pid} already running; --background exiting"
                ));
                return None;
            }
            unsafe {
                if AllowSetForegroundWindow(old_pid).is_err() {
                    let _ = AllowSetForegroundWindow(ASFW_ANY);
                }
            }
            let target_msg = match initial_window {
                Some(WindowMode::Advanced) => WM_APP_OPEN_ADVANCED,
                _ => WM_APP_OPEN_SETTINGS,
            };
            let mut handoff_res: usize = 0;
            let handoff_ok = unsafe {
                SendMessageTimeoutW(
                    hwnd,
                    target_msg,
                    WPARAM(0),
                    LPARAM(0),
                    SMTO_ABORTIFHUNG,
                    2000,
                    Some(&mut handoff_res),
                )
                .0 != 0
            };
            if handoff_ok {
                diag::log(&format!(
                    "handed off window request ({target_msg}) to healthy instance pid={old_pid}"
                ));
                return None;
            }
            diag::log(&format!(
                "handoff to pid={old_pid} failed; proceeding with takeover"
            ));
        }

        diag::log(&format!(
            "taking over old/other instance pid={old_pid} ping_ok={ping_ok} ping_res=0x{ping_res:x} same_exe={same_exe} force_replace={force_replace}"
        ));
        unsafe {
            let _ = PostMessageW(hwnd, WM_APP_QUIT, WPARAM(0), LPARAM(0));
        }
        stop_process(old_pid, 2500, 1000);
    } else {
        diag::log("mutex exists but tray window not found; scanning zombie zGo processes");
        terminate_zombie_zgo_processes();
    }

    for attempt in 1..=20 {
        if let Ok(h) = unsafe { CreateMutexW(None, false, PCWSTR(mutex_name.as_ptr())) } {
            if unsafe { GetLastError() } != ERROR_ALREADY_EXISTS {
                diag::log(&format!(
                    "single-instance takeover succeeded on attempt {attempt}"
                ));
                return Some(h);
            }
            unsafe {
                let _ = CloseHandle(h);
            }
        }
        thread::sleep(Duration::from_millis(100));
    }

    let log_file = diag::log_path();
    diag::log("failed to acquire single-instance mutex after 20 retries");
    diag::show_error_dialog(
        "zGo — Phiên bản cũ đang chặn khởi chạy",
        &format!(
            "Phát hiện một phiên bản zGo cũ đang chạy nền (có thể ở quyền Quản trị viên) và chưa thể tự thay thế.\n\n\
             Vui lòng mở Task Manager, kết thúc tiến trình `zgo.exe` / `zgo-x64.exe` đang chạy, rồi mở lại zGo.\n\n\
             Nhật ký chẩn đoán: {}",
            log_file.display()
        ),
    );
    None
}

/// Applies learning messages at once and writes them to disk in batches, without holding the store
/// while the disk is busy.
#[cfg(windows)]
fn run_habits_loop(
    shared: std::sync::Arc<state::SharedApp>,
    rx: std::sync::mpsc::Receiver<state::HabitMsg>,
) {
    use state::HabitMsg;
    use std::{
        sync::{atomic::Ordering, mpsc::RecvTimeoutError},
        time::{Duration, Instant, SystemTime, UNIX_EPOCH},
    };

    const QUIET: Duration = Duration::from_secs(5);
    const LONGEST: Duration = Duration::from_secs(10);

    let mut dirty_since: Option<Instant> = None;
    loop {
        let first = match dirty_since {
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(since) => rx.recv_timeout(QUIET.min(LONGEST.saturating_sub(since.elapsed()))),
        };
        let mut save_now = matches!(first, Err(RecvTimeoutError::Timeout));
        let mut quitting = matches!(first, Err(RecvTimeoutError::Disconnected));
        let mut refresh_ui = false;

        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        if let Ok(mut store) = shared.habits.lock() {
            for msg in first.into_iter().chain(rx.try_iter()) {
                match msg {
                    HabitMsg::LearnLine(line) => store.learn_text(&line, now_ms),
                    HabitMsg::LearnWordPair { prev, word } => {
                        store.learn_word_pair(prev.as_deref(), &word, now_ms);
                    }
                    HabitMsg::GhostOutcome {
                        suggestion,
                        accepted,
                    } => {
                        // Kept in memory only, so there is nothing to save.
                        store.note_ghost_outcome(&suggestion, accepted);
                        continue;
                    }
                    HabitMsg::Save => save_now = true,
                    HabitMsg::Quit => {
                        quitting = true;
                        continue;
                    }
                }
                refresh_ui = true;
                dirty_since.get_or_insert_with(Instant::now);
            }
        }
        if refresh_ui && shared.settings_open.load(Ordering::Acquire) {
            shared.notify_state_changed();
        }
        if dirty_since.is_some_and(|since| save_now || quitting || since.elapsed() >= LONGEST) {
            let snapshot = shared.habits.lock().map(|store| store.clone());
            if let Ok(snapshot) = snapshot
                && let Err(err) = snapshot.save()
            {
                diag::log(&format!("habits not saved: {err}"));
            }
            dirty_since = None;
        }
        if quitting {
            break;
        }
    }
}

#[cfg(windows)]
fn run_windows() {
    use std::{
        env,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
            mpsc,
        },
        thread,
        time::Duration,
    };

    use tao::event_loop::{DeviceEventFilter, EventLoopBuilder};
    use windows::Win32::{
        Foundation::CloseHandle,
        System::Ole::{OleInitialize, OleUninitialize},
        UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
    };
    use zgo_core::{AppConfig, HabitStore};

    use crate::state::{HabitMsg, SendJob, SharedApp, WM_THREAD_QUIT, WebviewEvent, WindowMode};

    struct OleGuard(bool);

    impl Drop for OleGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe {
                    OleUninitialize();
                }
            }
        }
    }

    diag::install_panic_hook();
    diag::install_unhandled_exception_filter();

    let mut initial_window = Some(WindowMode::Compact);
    let mut force_replace = false;
    for arg in env::args().skip(1) {
        match arg.as_str() {
            "--background" | "--minimized" => initial_window = None,
            "--advanced" => initial_window = Some(WindowMode::Advanced),
            "--replace" => force_replace = true,
            _ => {}
        }
    }

    let exe_display = env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "<unknown>".to_string());
    diag::log(&format!(
        "startup version={} pid={} exe={} initial_window={initial_window:?} force_replace={force_replace}",
        env!("CARGO_PKG_VERSION"),
        std::process::id(),
        exe_display
    ));

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    // Remove any leftover .bak binary from a previous OTA self-update.
    updater::cleanup_old_bak();

    let Some(mutex_handle) = acquire_single_instance(initial_window, force_replace) else {
        return;
    };

    let config = AppConfig::load();
    let ota_auto_check = config.ota_auto_check;
    let habits = HabitStore::load();
    let translate_config = zgo_translate::TranslateConfig::load();
    let secret_vault = secrets::SecretVault::load();
    let search_engine = Arc::new(std::sync::Mutex::new(zgo_search::SearchEngine::load()));

    let (sender_tx, sender_rx) = mpsc::sync_channel::<SendJob>(256);
    let (save_tx, save_rx) = mpsc::sync_channel::<Option<AppConfig>>(32);
    let (habits_tx, habits_rx) = mpsc::sync_channel::<HabitMsg>(128);
    let pending_jobs = Arc::new(AtomicUsize::new(0));
    let clipboard_ignore_until_ms = Arc::new(std::sync::atomic::AtomicU64::new(0));

    let shared = Arc::new(SharedApp::new(
        config,
        habits,
        translate_config,
        secret_vault,
        search_engine,
        sender_tx,
        save_tx,
        habits_tx,
        Arc::clone(&pending_jobs),
        Arc::clone(&clipboard_ignore_until_ms),
    ));
    hook::set_shared(Arc::clone(&shared));
    focus::set_shared(Arc::clone(&shared));
    ghost_overlay::set_shared(Arc::clone(&shared));
    selection_icon::set_shared(Arc::clone(&shared));
    #[cfg(feature = "trace")]
    trace::start(Arc::clone(&shared));

    let ghost_rx = ghost_overlay::init_channel();
    let ghost_thread = thread::Builder::new()
        .name("zgo-ghost".to_string())
        .spawn(move || ghost_overlay::run_ghost_loop(ghost_rx))
        .ok();

    let sel_icon_rx = selection_icon::init_channel();
    let sel_icon_thread = thread::Builder::new()
        .name("zgo-sel-icon".to_string())
        .spawn(move || selection_icon::run_icon_loop(sel_icon_rx))
        .ok();

    let overlay_rx = translate_overlay::init_channel();
    let overlay_thread = thread::Builder::new()
        .name("zgo-tr-overlay".to_string())
        .spawn(move || translate_overlay::run_overlay_loop(overlay_rx))
        .ok();

    let tts_rx = tts::init_channel();
    let tts_thread = thread::Builder::new()
        .name("zgo-tts".to_string())
        .spawn(move || tts::run_tts_loop(tts_rx))
        .ok();

    let translate_rx = translate_service::init_channel();
    let tr_shared = Arc::clone(&shared);
    let translate_thread = thread::Builder::new()
        .name("zgo-translate".to_string())
        .spawn(move || translate_service::run_translate_loop(tr_shared, translate_rx))
        .ok();

    let sender_shared = Arc::clone(&shared);
    let sender_thread = thread::Builder::new()
        .name("zgo-sender".to_string())
        .spawn(move || sender::run_sender_loop(sender_shared, sender_rx))
        .ok();

    let probe_rx = field_probe::init_channel();
    let probe_shared = Arc::clone(&shared);
    let probe_thread = thread::Builder::new()
        .name("zgo-field-probe".to_string())
        .spawn(move || field_probe::run_probe_loop(probe_shared, probe_rx))
        .ok();

    let cad_shared = Arc::clone(&shared);
    let cad_thread = thread::Builder::new()
        .name("zgo-cad-bridge".to_string())
        .spawn(move || cad_bridge::run_cad_bridge_loop(cad_shared))
        .ok();

    let saver_thread = thread::Builder::new()
        .name("zgo-config-saver".to_string())
        .spawn(move || {
            let mut quitting = false;
            while !quitting && let Ok(Some(mut cfg)) = save_rx.recv() {
                // Coalesce burst updates so rapid toggles only hit disk once.
                while let Ok(newer) = save_rx.try_recv() {
                    match newer {
                        Some(newer) => cfg = newer,
                        None => quitting = true,
                    }
                }
                let _ = cfg.save();
            }
        })
        .ok();

    let habits_shared = Arc::clone(&shared);
    let habits_saver_thread = thread::Builder::new()
        .name("zgo-habits-saver".to_string())
        .spawn(move || run_habits_loop(habits_shared, habits_rx))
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

    let _ole_guard = OleGuard(unsafe { OleInitialize(None) }.is_ok());

    let mut event_loop = EventLoopBuilder::<WebviewEvent>::with_user_event().build();
    // Disable tao's own Raw Input registration so it never conflicts with TrayHost's
    // mouse-only non-blocking Raw Input listener.
    event_loop.set_device_event_filter(DeviceEventFilter::Always);
    let proxy = event_loop.create_proxy();
    if let Ok(mut slot) = shared.webview_proxy.lock() {
        *slot = Some(proxy.clone());
    }

    let tray_host = tray::create_tray_host(Arc::clone(&shared));
    if tray_host.is_some() {
        if ota_auto_check {
            let ota_shared = Arc::clone(&shared);
            let _ = thread::Builder::new()
                .name("zgo-ota-delay".to_string())
                .spawn(move || {
                    thread::sleep(Duration::from_secs(6));
                    if !ota_shared.app_quitting.load(Ordering::Acquire) {
                        updater::spawn_check_update(ota_shared);
                    }
                });
        }

        // Delayed background search index refresh so startup stays instant and stutter-free.
        let search_shared = Arc::clone(&shared);
        let _ = thread::Builder::new()
            .name("zgo-search-delay".to_string())
            .spawn(move || {
                webview::load_cached_search_index(&search_shared);
                thread::sleep(Duration::from_secs(3));
                if !search_shared.app_quitting.load(Ordering::Acquire) {
                    webview::spawn_search_reindex(search_shared);
                }
            });

        webview::run_main_loop(Arc::clone(&shared), &mut event_loop, proxy, initial_window);
    }

    shared.app_quitting.store(true, Ordering::Release);
    drop(tray_host);

    ghost_overlay::quit();
    selection_icon::quit();
    translate_overlay::quit();
    translate_service::enqueue(translate_service::TranslateJob::Quit);
    tts::quit();
    shared.post_hook_thread(WM_THREAD_QUIT);
    shared.post_focus_thread(WM_THREAD_QUIT);
    field_probe::quit();
    // The hook and focus modules keep `shared` alive for the whole process, so these channels never
    // close on their own: the workers need an explicit end, or the joins below wait forever.
    let _ = shared.sender_tx.send(SendJob::Quit);
    let _ = shared.config_save_tx.send(None);
    let _ = shared.habits_save_tx.send(HabitMsg::Quit);
    drop(shared);

    if let Some(t) = hook_thread {
        let _ = t.join();
    }
    if let Some(t) = focus_thread {
        let _ = t.join();
    }
    if let Some(t) = probe_thread {
        let _ = t.join();
    }
    if let Some(t) = sender_thread {
        let _ = t.join();
    }
    if let Some(t) = cad_thread {
        let _ = t.join();
    }
    if let Some(t) = ghost_thread {
        let _ = t.join();
    }
    if let Some(t) = sel_icon_thread {
        let _ = t.join();
    }
    if let Some(t) = overlay_thread {
        let _ = t.join();
    }
    if let Some(t) = translate_thread {
        let _ = t.join();
    }
    if let Some(t) = tts_thread {
        let _ = t.join();
    }
    if let Some(t) = saver_thread {
        let _ = t.join();
    }
    if let Some(t) = habits_saver_thread {
        let _ = t.join();
    }

    unsafe {
        let _ = CloseHandle(mutex_handle);
    }
}

fn main() {
    #[cfg(windows)]
    run_windows();
}
