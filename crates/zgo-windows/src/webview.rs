use std::{
    env, fs,
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
    sync::{Arc, atomic::Ordering},
    thread,
    time::Duration,
};

use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    platform::{
        run_return::EventLoopExtRunReturn,
        windows::{
            EventLoopBuilderExtWindows, IconExtWindows, WindowBuilderExtWindows, WindowExtWindows,
        },
    },
    window::{Icon, Window, WindowBuilder},
};
use windows::{
    Win32::{
        Foundation::{BOOL, HWND, POINT, RECT},
        Graphics::{
            Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute},
            Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint},
        },
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
        UI::{
            Shell::ShellExecuteW,
            WindowsAndMessaging::{
                BringWindowToTop, GetWindowRect, MB_ICONWARNING, MB_OK, MessageBoxW, SW_RESTORE,
                SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetForegroundWindow,
                SetWindowPos, ShowWindow,
            },
        },
    },
    core::{PCWSTR, w},
};
use wry::{Theme as WryTheme, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows};
use zgo_core::{AppConfig, AppProfile, CaseMode, ThemeMode, TypingSession};

use crate::{
    autostart, clipboard, diag,
    state::{
        IDI_APP, SharedApp, WM_APP_QUIT, WM_APP_SYNC_CLIPBOARD_LISTENER, WM_THREAD_REINSTALL_HOOK,
        WebviewEvent, WindowMode, app_profile_to_u8, resolve_is_dark, to_wide_null,
    },
    translate_service::{self, TranslateJob},
    tts, updater,
};

fn resolve_wry_theme(theme: ThemeMode) -> WryTheme {
    match theme {
        ThemeMode::Dark => WryTheme::Dark,
        ThemeMode::Light => WryTheme::Light,
        ThemeMode::System => WryTheme::Auto,
    }
}

fn apply_dwm_titlebar_theme(hwnd: HWND, theme: ThemeMode) {
    let is_dark = BOOL::from(resolve_is_dark(theme));
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw const is_dark).cast(),
            size_of::<BOOL>() as u32,
        );
    }
}

fn webview_data_dir() -> Option<PathBuf> {
    let base = env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| env::var_os("TEMP").map(PathBuf::from))?;
    let dir = base.join("zGo").join("UiCache");
    let _ = fs::create_dir_all(&dir);
    Some(dir)
}

fn webview_fallback_data_dir() -> Option<PathBuf> {
    let base = env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| env::var_os("TEMP").map(PathBuf::from))?;
    let dir = base
        .join("zGo")
        .join(format!("UiCache-{}", std::process::id()));
    let _ = fs::create_dir_all(&dir);
    Some(dir)
}

fn show_ui_runtime_missing_dialog(err: &str) {
    let title = to_wide_null("zGo — Thiếu thành phần hiển thị giao diện");
    let body = to_wide_null(&format!(
        "Không thể mở cửa sổ Cài đặt vì máy chưa có thành phần hiển thị giao diện hệ thống hoặc dữ liệu giao diện tạm thời bị khóa.\n\n\
         Bạn vẫn có thể dùng đầy đủ zGo từ biểu tượng ở khay hệ thống (chuột phải để đổi kiểu gõ, bật/tắt Tiếng Việt, chuyển mã Clipboard).\n\n\
         Chi tiết: {err}\nNhật ký: {}",
        diag::log_path().display()
    ));
    unsafe {
        let _ = MessageBoxW(
            None,
            PCWSTR(body.as_ptr()),
            PCWSTR(title.as_ptr()),
            MB_OK | MB_ICONWARNING,
        );
    }
}

struct SettingsGuard {
    shared: Arc<SharedApp>,
}

impl Drop for SettingsGuard {
    fn drop(&mut self) {
        if let Ok(mut slot) = self.shared.webview_proxy.lock() {
            *slot = None;
        }
        self.shared.settings_hwnd.store(0, Ordering::Release);
        self.shared.settings_open.store(false, Ordering::Release);
    }
}

struct ComGuard(bool);

impl ComGuard {
    fn init_sta() -> Self {
        let ok = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
        Self(ok)
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe {
                CoUninitialize();
            }
        }
    }
}

fn center_on_primary_monitor(hwnd: HWND) {
    let mut win_rect = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut win_rect) }.is_err() {
        return;
    }
    let width = win_rect.right - win_rect.left;
    let height = win_rect.bottom - win_rect.top;
    if width <= 0 || height <= 0 {
        return;
    }
    let hmon = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !unsafe { GetMonitorInfoW(hmon, &mut mi) }.as_bool() {
        return;
    }
    let wa = mi.rcWork;
    let x = wa.left + ((wa.right - wa.left) - width) / 2;
    let y = wa.top + ((wa.bottom - wa.top) - height) / 2;
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            x.max(wa.left),
            y.max(wa.top),
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

fn build_webview_with_dir(
    data_dir: Option<PathBuf>,
    window: &Window,
    initial_html: &str,
    theme: ThemeMode,
    proxy: &EventLoopProxy<WebviewEvent>,
) -> Result<(WebContext, WebView), String> {
    let mut web_context = WebContext::new(data_dir);
    let bg_color = if resolve_is_dark(theme) {
        (0x12, 0x12, 0x10, 0xFF)
    } else {
        (0xF7, 0xF6, 0xF3, 0xFF)
    };
    let ipc_proxy = proxy.clone();
    let webview = WebViewBuilder::new_with_web_context(&mut web_context)
        .with_html(initial_html)
        .with_theme(resolve_wry_theme(theme))
        .with_background_color(bg_color)
        .with_browser_accelerator_keys(cfg!(debug_assertions))
        .with_devtools(cfg!(debug_assertions))
        .with_ipc_handler(move |req| {
            let _ = ipc_proxy.send_event(WebviewEvent::Ipc(req.body().clone()));
        })
        .build(window)
        .map_err(|err| err.to_string())?;
    Ok((web_context, webview))
}

fn parse_case_mode(s: &str) -> CaseMode {
    match s.to_ascii_lowercase().as_str() {
        "upper" | "uppercase" => CaseMode::Upper,
        "lower" | "lowercase" => CaseMode::Lower,
        "sentence" => CaseMode::Sentence,
        "title" => CaseMode::Title,
        _ => CaseMode::Keep,
    }
}

fn push_json(webview: &WebView, json: &str) {
    let script = format!("window.__zgoReceive && window.__zgoReceive({json});");
    let _ = webview.evaluate_script(&script);
}

fn open_config_folder() {
    let path = AppConfig::config_path();
    let folder = path
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let _ = fs::create_dir_all(&folder);
    let wide = to_wide_null(&folder.display().to_string());
    unsafe {
        let _ = ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(wide.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        );
    }
}

fn normalize_ui_patch(patch: &serde_json::Value) -> serde_json::Value {
    let Some(obj) = patch.as_object() else {
        return patch.clone();
    };
    let mut out = serde_json::Map::with_capacity(obj.len());
    for (k, v) in obj {
        match k.as_str() {
            "vietnamese" => {
                out.insert("enabled".to_string(), v.clone());
            }
            "modern_tone_placement" => {
                out.insert("modern_tone".to_string(), v.clone());
            }
            "auto_restore_english" => {
                out.insert("restore_non_vn".to_string(), v.clone());
            }
            "w_to_u_horn" => {
                out.insert("w2u".to_string(), v.clone());
            }
            "bracket_keys" => {
                out.insert("brackets".to_string(), v.clone());
            }
            // Host-managed/read-only fields not patched directly into AppConfig.
            "rescue_hotkey" | "status" | "learned_words" | "ota" => {}
            other => {
                out.insert(other.to_string(), v.clone());
            }
        }
    }
    serde_json::Value::Object(out)
}

fn apply_window_mode(
    shared: &Arc<SharedApp>,
    window: &Window,
    webview: &WebView,
    hwnd: HWND,
    mode: WindowMode,
) {
    shared.window_mode.store(mode as u8, Ordering::Release);
    match mode {
        WindowMode::Compact => {
            window.set_title("zGo");
            window.set_resizable(false);
            window.set_min_inner_size(Some(LogicalSize::new(380.0, 500.0)));
            window.set_inner_size(LogicalSize::new(380.0, 500.0));
            let _ = webview.load_html(zgo_ui::COMPACT_HTML);
        }
        WindowMode::Advanced => {
            window.set_title("zGo — Thiết lập chuyên sâu");
            window.set_resizable(true);
            window.set_min_inner_size(Some(LogicalSize::new(520.0, 480.0)));
            window.set_inner_size(LogicalSize::new(860.0, 600.0));
            let _ = webview.load_html(zgo_ui::SETTINGS_HTML);
        }
    }
    let theme = shared
        .engine
        .lock()
        .map(|s| s.config.theme)
        .unwrap_or(ThemeMode::System);
    apply_dwm_titlebar_theme(hwnd, theme);
    window.set_focus();
}

enum IpcOutcome {
    Continue,
    SwitchMode(WindowMode),
    CloseWindow,
}

fn handle_ipc_command(
    shared: &Arc<SharedApp>,
    webview: &WebView,
    hwnd: HWND,
    raw_msg: &str,
) -> IpcOutcome {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(raw_msg) else {
        return IpcOutcome::Continue;
    };
    let cmd = value.get("cmd").and_then(|v| v.as_str()).unwrap_or("");

    match cmd {
        "ready" => {
            push_json(webview, &shared.build_snapshot_json());
        }
        "open_advanced" => {
            return IpcOutcome::SwitchMode(WindowMode::Advanced);
        }
        "update_config" => {
            let Some(raw_patch) = value.get("patch") else {
                return IpcOutcome::Continue;
            };
            let patch = normalize_ui_patch(raw_patch);
            let mut autostart_to_set = None;
            let mut theme_to_apply = None;
            let mut cfg_to_save = None;
            let mut app_name_snap = String::new();
            let mut new_profile = None;

            if let Ok(mut state) = shared.engine.lock() {
                let prev_launch = state.config.launch_at_login;
                let prev_theme = state.config.theme;
                if let Err(err) = state.config.apply_patch(&patch) {
                    state.last_error = Some(format!("Cấu hình không hợp lệ: {err}"));
                } else {
                    state.last_error = None;
                    let cfg_clone = state.config.clone();
                    app_name_snap = state.active_app.name.clone();
                    if !app_name_snap.is_empty() {
                        let profile = cfg_clone.app_profile(&app_name_snap);
                        state.active_app.excluded = cfg_clone.is_excluded_app(&app_name_snap);
                        state.active_app.profile = app_profile_to_u8(profile);
                        state.active_app.use_shift_left = profile != AppProfile::CodeTerminal
                            && cfg_clone.uses_shift_left(&app_name_snap);
                        new_profile = Some(profile);
                    }
                    if cfg_clone.launch_at_login != prev_launch {
                        autostart_to_set = Some(cfg_clone.launch_at_login);
                    }
                    if cfg_clone.theme != prev_theme {
                        theme_to_apply = Some(cfg_clone.theme);
                    }
                    cfg_to_save = Some(cfg_clone);
                }
            }

            if let Some(cfg) = cfg_to_save {
                shared.sync_hot_atomics(&cfg, &app_name_snap);
                if let Ok(mut session) = shared.session.lock() {
                    session.apply_config(&cfg);
                    if let Some(prof) = new_profile {
                        session.set_profile(prof);
                    }
                }
                shared.save_config_async(cfg);
            }
            if let Some(enable) = autostart_to_set
                && let Err(err) = autostart::set_enabled(enable)
            {
                shared.set_last_error(Some(err));
            }
            if let Some(theme) = theme_to_apply {
                apply_dwm_titlebar_theme(hwnd, theme);
            }
            shared.notify_state_changed();
        }
        "preview_typing" => {
            let raw = value.get("raw").and_then(|v| v.as_str()).unwrap_or("");
            let cfg = shared
                .engine
                .lock()
                .map(|s| s.config.clone())
                .unwrap_or_default();
            let output = TypingSession::preview_sequence(&cfg, raw);
            let json = serde_json::json!({
                "type": "preview",
                "data": {
                    "raw": raw,
                    "result": output,
                }
            })
            .to_string();
            push_json(webview, &json);
        }
        "convert_clipboard" => {
            let from = value
                .get("from")
                .and_then(|v| v.as_str())
                .unwrap_or("tcvn3");
            let to = value
                .get("to")
                .and_then(|v| v.as_str())
                .unwrap_or("unicode");
            let case_mode = value
                .get("case_mode")
                .and_then(|v| v.as_str())
                .map(parse_case_mode)
                .unwrap_or(CaseMode::Keep);
            let strip_diacritics = value
                .get("strip_diacritics")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);

            let (ok, message) =
                match clipboard::convert_clipboard_now(from, to, case_mode, strip_diacritics) {
                    Ok(msg) => (true, msg),
                    Err(err) => (false, err),
                };
            let json = serde_json::json!({
                "type": "convert_result",
                "data": {
                    "ok": ok,
                    "message": message,
                }
            })
            .to_string();
            push_json(webview, &json);
        }
        "check_update" => {
            updater::spawn_check_update(Arc::clone(shared));
        }
        "install_update" => {
            updater::spawn_install_update(Arc::clone(shared));
        }
        "add_learned_word" => {
            let word = value.get("word").and_then(|v| v.as_str()).unwrap_or("");
            if !word.trim().is_empty() {
                if let Ok(mut habits) = shared.habits.lock() {
                    habits.add_word(word);
                }
                shared.queue_habits_save();
                shared.notify_state_changed();
            }
        }
        "remove_learned_word" => {
            let word = value.get("word").and_then(|v| v.as_str()).unwrap_or("");
            if !word.trim().is_empty() {
                if let Ok(mut habits) = shared.habits.lock() {
                    habits.remove_word(word);
                }
                shared.queue_habits_save();
                shared.notify_state_changed();
            }
        }
        "clear_learned_words" => {
            if let Ok(mut habits) = shared.habits.lock() {
                habits.clear();
            }
            shared.queue_habits_save();
            shared.notify_state_changed();
        }
        "update_translate_config" => {
            let Some(patch) = value.get("patch") else {
                return IpcOutcome::Continue;
            };
            let mut sync_clip = false;
            if let Ok(mut cfg) = shared.translate_config.lock() {
                let prev_clip = cfg.auto_clipboard;
                let prev_glossary = cfg.glossary.clone();
                let prev_fixes = cfg.error_fixes.clone();
                let prev_tone = cfg.tone;
                if let Err(err) = cfg.apply_patch(patch) {
                    diag::log(&format!("translate config patch failed: {err}"));
                } else {
                    if cfg.auto_clipboard != prev_clip {
                        sync_clip = true;
                    }
                    if (cfg.glossary != prev_glossary
                        || cfg.error_fixes != prev_fixes
                        || cfg.tone != prev_tone)
                        && let Ok(mut eng) = shared.translate_engine.lock()
                    {
                        eng.clear_cache();
                    }
                    let _ = cfg.save();
                }
            }
            if sync_clip {
                shared.post_tray(WM_APP_SYNC_CLIPBOARD_LISTENER);
            }
            shared.notify_state_changed();
        }
        "set_translate_api_key" => {
            let provider = value.get("provider").and_then(|v| v.as_str()).unwrap_or("");
            let api_key = value.get("api_key").and_then(|v| v.as_str()).unwrap_or("");
            if !provider.trim().is_empty() {
                if let Ok(mut vault) = shared.secrets.lock()
                    && let Err(err) = vault.set_key(provider, api_key)
                {
                    diag::log(&format!("failed to persist API key: {err}"));
                    shared.set_last_error(Some(err));
                }
                shared.notify_state_changed();
            }
        }
        "clear_translate_api_key" => {
            let provider = value.get("provider").and_then(|v| v.as_str()).unwrap_or("");
            if !provider.trim().is_empty() {
                if let Ok(mut vault) = shared.secrets.lock() {
                    let _ = vault.clear_key(provider);
                }
                shared.notify_state_changed();
            }
        }
        "translate_text" => {
            let text = value
                .get("text")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let source_lang = value
                .get("source_lang")
                .and_then(|v| v.as_str())
                .map(ToString::to_string);
            let target_lang = value
                .get("target_lang")
                .and_then(|v| v.as_str())
                .map(ToString::to_string);
            let show_overlay = value
                .get("show_overlay")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            translate_service::enqueue(TranslateJob::Text {
                text,
                source_lang,
                target_lang,
                origin: "manual".to_string(),
                show_overlay,
                notify_ui: true,
            });
        }
        "translate_clipboard" => {
            translate_service::enqueue(TranslateJob::Clipboard {
                auto_monitor: false,
            });
        }
        "capture_ocr_translate" => {
            translate_service::enqueue(TranslateJob::OcrRegion);
        }
        "speak_text" => {
            let text = value
                .get("text")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            tts::speak(text);
        }
        "stop_speaking" => {
            tts::stop();
        }
        "clear_translate_history" => {
            if let Ok(mut eng) = shared.translate_engine.lock() {
                eng.clear_history();
            }
            shared.notify_state_changed();
        }
        "reset_defaults" => {
            let cfg = AppConfig::default();
            let mut app_name_snap = String::new();
            let mut new_profile = None;
            if let Ok(mut state) = shared.engine.lock() {
                state.config = cfg.clone();
                state.last_error = None;
                app_name_snap = state.active_app.name.clone();
                if !app_name_snap.is_empty() {
                    let profile = cfg.app_profile(&app_name_snap);
                    state.active_app.excluded = cfg.is_excluded_app(&app_name_snap);
                    state.active_app.profile = app_profile_to_u8(profile);
                    state.active_app.use_shift_left =
                        profile != AppProfile::CodeTerminal && cfg.uses_shift_left(&app_name_snap);
                    new_profile = Some(profile);
                }
            }
            shared.sync_hot_atomics(&cfg, &app_name_snap);
            if let Ok(mut session) = shared.session.lock() {
                session.apply_config(&cfg);
                if let Some(prof) = new_profile {
                    session.set_profile(prof);
                }
            }
            let _ = autostart::set_enabled(cfg.launch_at_login);
            shared.save_config_async(cfg.clone());
            apply_dwm_titlebar_theme(hwnd, cfg.theme);
            shared.notify_state_changed();
        }
        "open_config_folder" => {
            open_config_folder();
        }
        "reinstall_hook" => {
            shared.post_hook_thread(WM_THREAD_REINSTALL_HOOK);
        }
        "quit_app" => {
            shared.post_tray(WM_APP_QUIT);
            return IpcOutcome::CloseWindow;
        }
        _ => {}
    }

    IpcOutcome::Continue
}

pub fn open_or_focus(shared: Arc<SharedApp>, mode: WindowMode) {
    if shared.settings_open.swap(true, Ordering::AcqRel) {
        let current_mode = shared.window_mode.load(Ordering::Acquire);
        if current_mode != mode as u8 {
            shared.send_webview_event(WebviewEvent::SwitchMode(mode));
        }
        let raw_hwnd = shared.settings_hwnd.load(Ordering::Acquire);
        if raw_hwnd != 0 {
            let hwnd = HWND(raw_hwnd as *mut core::ffi::c_void);
            unsafe {
                let _ = ShowWindow(hwnd, SW_RESTORE);
                let _ = BringWindowToTop(hwnd);
                let _ = SetForegroundWindow(hwnd);
            }
        }
        shared.send_webview_event(WebviewEvent::Focus);
        return;
    }

    shared.window_mode.store(mode as u8, Ordering::Release);
    if let Err(err) = thread::Builder::new()
        .name("zgo-settings".to_string())
        .spawn(move || {
            run_settings_window(shared, mode);
        })
    {
        diag::log(&format!("failed to spawn zgo-settings thread: {err}"));
    }
}

fn run_settings_window(shared: Arc<SharedApp>, initial_mode: WindowMode) {
    let _guard = SettingsGuard {
        shared: Arc::clone(&shared),
    };
    let _com = ComGuard::init_sta();

    let res = catch_unwind(AssertUnwindSafe(|| {
        run_settings_window_inner(&shared, initial_mode);
    }));
    if let Err(payload) = res {
        let msg = if let Some(s) = payload.downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = payload.downcast_ref::<String>() {
            s.clone()
        } else {
            "Lỗi không xác định khi mở cửa sổ giao diện.".to_string()
        };
        diag::log(&format!("settings window panicked: {msg}"));
        diag::show_error_dialog(
            "zGo — Lỗi mở giao diện",
            &format!(
                "Cửa sổ giao diện gặp sự cố đột ngột.\n\nChi tiết: {msg}\nNhật ký: {}",
                diag::log_path().display()
            ),
        );
    }
}

fn run_settings_window_inner(shared: &Arc<SharedApp>, initial_mode: WindowMode) {
    diag::log(&format!("opening settings window mode={initial_mode:?}"));

    let mut event_loop = EventLoopBuilder::<WebviewEvent>::with_user_event()
        .with_any_thread(true)
        .build();
    let proxy = event_loop.create_proxy();

    let current_theme = shared
        .engine
        .lock()
        .map(|s| s.config.theme)
        .unwrap_or(ThemeMode::System);

    let icon = Icon::from_resource(IDI_APP, None).ok();
    let (title, size, min_size, resizable, initial_html) = match initial_mode {
        WindowMode::Compact => (
            "zGo",
            LogicalSize::new(380.0, 500.0),
            LogicalSize::new(380.0, 500.0),
            false,
            zgo_ui::COMPACT_HTML,
        ),
        WindowMode::Advanced => (
            "zGo — Thiết lập chuyên sâu",
            LogicalSize::new(860.0, 600.0),
            LogicalSize::new(520.0, 480.0),
            true,
            zgo_ui::SETTINGS_HTML,
        ),
    };

    let window = match WindowBuilder::new()
        .with_title(title)
        .with_inner_size(size)
        .with_min_inner_size(min_size)
        .with_resizable(resizable)
        .with_visible(true)
        .with_drag_and_drop(false)
        .with_window_icon(icon)
        .build(&event_loop)
    {
        Ok(w) => w,
        Err(err) => {
            let msg = format!("Không tạo được cửa sổ giao diện: {err}");
            diag::log(&msg);
            shared.set_last_error(Some(msg.clone()));
            diag::show_error_dialog(
                "zGo — Không thể mở cửa sổ",
                &format!("{msg}\n\nNhật ký: {}", diag::log_path().display()),
            );
            return;
        }
    };

    let raw_hwnd = window.hwnd();
    let hwnd = HWND(raw_hwnd as *mut core::ffi::c_void);
    shared.settings_hwnd.store(raw_hwnd, Ordering::Release);
    apply_dwm_titlebar_theme(hwnd, current_theme);
    center_on_primary_monitor(hwnd);
    diag::log(&format!(
        "settings window created hwnd=0x{:x}",
        raw_hwnd as usize
    ));

    let mut fallback_dir_to_cleanup: Option<PathBuf> = None;
    let (_web_context, webview) = match build_webview_with_dir(
        webview_data_dir(),
        &window,
        initial_html,
        current_theme,
        &proxy,
    ) {
        Ok(pair) => {
            diag::log("webview initialized with primary data dir");
            pair
        }
        Err(first_err) => {
            diag::log(&format!(
                "primary webview init failed ({first_err}); retrying with fallback dir in 150ms"
            ));
            thread::sleep(Duration::from_millis(150));
            let fallback_dir = webview_fallback_data_dir();
            match build_webview_with_dir(
                fallback_dir.clone(),
                &window,
                initial_html,
                current_theme,
                &proxy,
            ) {
                Ok(pair) => {
                    diag::log("webview initialized with fallback data dir");
                    fallback_dir_to_cleanup = fallback_dir;
                    pair
                }
                Err(second_err) => {
                    if let Some(dir) = fallback_dir {
                        let _ = fs::remove_dir_all(dir);
                    }
                    let detail = format!("{second_err} (lần đầu: {first_err})");
                    diag::log(&format!("webview init failed completely: {detail}"));
                    drop(window);
                    show_ui_runtime_missing_dialog(&detail);
                    return;
                }
            }
        }
    };

    if let Ok(mut slot) = shared.webview_proxy.lock() {
        *slot = Some(proxy);
    }

    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
    }
    window.set_focus();

    let shared_loop = Arc::clone(shared);
    event_loop.run_return(move |event, _target, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(user_event) => match user_event {
                WebviewEvent::Focus => {
                    unsafe {
                        let _ = ShowWindow(hwnd, SW_RESTORE);
                        let _ = BringWindowToTop(hwnd);
                        let _ = SetForegroundWindow(hwnd);
                    }
                    window.set_focus();
                }
                WebviewEvent::PushJson(json) => {
                    push_json(&webview, &json);
                }
                WebviewEvent::SwitchMode(mode) => {
                    apply_window_mode(&shared_loop, &window, &webview, hwnd, mode);
                }
                WebviewEvent::Ipc(raw) => {
                    match handle_ipc_command(&shared_loop, &webview, hwnd, &raw) {
                        IpcOutcome::Continue => {}
                        IpcOutcome::SwitchMode(mode) => {
                            apply_window_mode(&shared_loop, &window, &webview, hwnd, mode);
                        }
                        IpcOutcome::CloseWindow => {
                            *control_flow = ControlFlow::Exit;
                        }
                    }
                }
                WebviewEvent::Close => {
                    *control_flow = ControlFlow::Exit;
                }
            },
            _ => {}
        }
    });

    if let Some(dir) = fallback_dir_to_cleanup {
        let _ = fs::remove_dir_all(dir);
    }
    diag::log("settings window closed");
}
