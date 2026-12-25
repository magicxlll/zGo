use std::{
    env, fs,
    path::PathBuf,
    sync::{Arc, atomic::Ordering},
    thread,
};

use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    platform::{
        run_return::EventLoopExtRunReturn,
        windows::{EventLoopBuilderExtWindows, IconExtWindows, WindowExtWindows},
    },
    window::{Icon, WindowBuilder},
};
use windows::{
    Win32::{
        Foundation::{BOOL, HWND},
        Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute},
        System::Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
        },
        UI::{
            Shell::ShellExecuteW,
            WindowsAndMessaging::{
                MB_ICONWARNING, MB_OK, MessageBoxW, SW_RESTORE, SW_SHOWNORMAL, SetForegroundWindow,
                ShowWindow,
            },
        },
    },
    core::{PCWSTR, w},
};
use wry::{Theme as WryTheme, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows};
use zgo_core::{AppConfig, CaseMode, ThemeMode, TypingSession};

use crate::{
    autostart, clipboard,
    state::{
        IDI_APP, SharedApp, WM_APP_QUIT, WM_THREAD_REINSTALL_HOOK, WebviewEvent, to_wide_null,
    },
};

fn is_system_dark_mode() -> bool {
    let subkey = to_wide_null("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let value_name = to_wide_null("AppsUseLightTheme");
    let mut hkey = HKEY::default();
    let opened = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        )
    };
    if opened.is_err() {
        return false;
    }
    let mut val: u32 = 1;
    let mut size: u32 = size_of::<u32>() as u32;
    let status = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(value_name.as_ptr()),
            None,
            None,
            Some((&raw mut val).cast::<u8>()),
            Some(&mut size),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    status.is_ok() && val == 0
}

fn resolve_is_dark(theme: ThemeMode) -> bool {
    match theme {
        ThemeMode::Dark => true,
        ThemeMode::Light => false,
        ThemeMode::System => is_system_dark_mode(),
    }
}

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
    let dir = base.join("zGo").join("WebView2");
    let _ = fs::create_dir_all(&dir);
    Some(dir)
}

fn show_webview2_missing_dialog(err: &str) {
    let title = to_wide_null("zGo — Thiếu WebView2 Runtime");
    let body = to_wide_null(&format!(
        "Không thể mở cửa sổ Cài đặt vì máy chưa có Microsoft Edge WebView2 Runtime.\n\n\
         Bạn vẫn có thể dùng đầy đủ zGo từ biểu tượng ở khay hệ thống (chuột phải để đổi kiểu gõ, bật/tắt Tiếng Việt, chuyển mã Clipboard).\n\n\
         Chi tiết: {err}"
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
            // Fixed in zGo v2 (Ctrl+Shift+R) and not part of AppConfig.
            "rescue_hotkey" | "status" => {}
            other => {
                out.insert(other.to_string(), v.clone());
            }
        }
    }
    serde_json::Value::Object(out)
}

fn handle_ipc_command(
    shared: &Arc<SharedApp>,
    webview: &WebView,
    hwnd: HWND,
    raw_msg: &str,
) -> bool {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(raw_msg) else {
        return false;
    };
    let cmd = value.get("cmd").and_then(|v| v.as_str()).unwrap_or("");

    match cmd {
        "ready" => {
            push_json(webview, &shared.build_snapshot_json());
        }
        "update_config" => {
            let Some(raw_patch) = value.get("patch") else {
                return false;
            };
            let patch = normalize_ui_patch(raw_patch);
            let mut autostart_to_set = None;
            let mut theme_to_apply = None;
            let mut cfg_to_save = None;

            if let Ok(mut state) = shared.engine.lock() {
                let prev_launch = state.config.launch_at_login;
                let prev_theme = state.config.theme;
                if let Err(err) = state.config.apply_patch(&patch) {
                    state.last_error = Some(format!("Cấu hình không hợp lệ: {err}"));
                } else {
                    state.last_error = None;
                    let cfg_clone = state.config.clone();
                    state.session.apply_config(&cfg_clone);
                    let app_name = state.active_app.name.clone();
                    if !app_name.is_empty() {
                        state.active_app.excluded = cfg_clone.is_excluded_app(&app_name);
                        state.active_app.use_shift_left = cfg_clone.uses_shift_left(&app_name);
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

            if let Some(enable) = autostart_to_set
                && let Err(err) = autostart::set_enabled(enable)
            {
                shared.set_last_error(Some(err));
            }
            if let Some(cfg) = cfg_to_save {
                shared.save_config_async(cfg);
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
        "reset_defaults" => {
            let mut theme_to_apply = ThemeMode::System;
            let cfg = AppConfig::default();
            if let Ok(mut state) = shared.engine.lock() {
                state.config = cfg.clone();
                state.session.apply_config(&cfg);
                state.last_error = None;
                let app_name = state.active_app.name.clone();
                if !app_name.is_empty() {
                    state.active_app.excluded = cfg.is_excluded_app(&app_name);
                    state.active_app.use_shift_left = cfg.uses_shift_left(&app_name);
                }
                theme_to_apply = cfg.theme;
            }
            let _ = autostart::set_enabled(cfg.launch_at_login);
            shared.save_config_async(cfg);
            apply_dwm_titlebar_theme(hwnd, theme_to_apply);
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
            return true;
        }
        _ => {}
    }

    false
}

pub fn open_or_focus(shared: Arc<SharedApp>) {
    if shared.settings_open.swap(true, Ordering::AcqRel) {
        let raw_hwnd = shared.settings_hwnd.load(Ordering::Acquire);
        if raw_hwnd != 0 {
            let hwnd = HWND(raw_hwnd as *mut core::ffi::c_void);
            unsafe {
                let _ = ShowWindow(hwnd, SW_RESTORE);
                let _ = SetForegroundWindow(hwnd);
            }
        }
        shared.send_webview_event(WebviewEvent::Focus);
        return;
    }

    let _ = thread::Builder::new()
        .name("zgo-settings".to_string())
        .spawn(move || {
            run_settings_window(shared);
        });
}

fn run_settings_window(shared: Arc<SharedApp>) {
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
    let window = match WindowBuilder::new()
        .with_title("zGo — Cài đặt")
        .with_inner_size(LogicalSize::new(840.0, 580.0))
        .with_min_inner_size(LogicalSize::new(520.0, 480.0))
        .with_window_icon(icon)
        .build(&event_loop)
    {
        Ok(w) => w,
        Err(err) => {
            shared.settings_open.store(false, Ordering::Release);
            shared.set_last_error(Some(format!("Không tạo được cửa sổ Cài đặt: {err}")));
            return;
        }
    };

    let raw_hwnd = window.hwnd();
    let hwnd = HWND(raw_hwnd as *mut core::ffi::c_void);
    shared.settings_hwnd.store(raw_hwnd, Ordering::Release);
    apply_dwm_titlebar_theme(hwnd, current_theme);

    let mut web_context = WebContext::new(webview_data_dir());
    let ipc_proxy = proxy.clone();
    let webview = match WebViewBuilder::new_with_web_context(&mut web_context)
        .with_html(zgo_ui::SETTINGS_HTML)
        .with_theme(resolve_wry_theme(current_theme))
        .with_browser_accelerator_keys(cfg!(debug_assertions))
        .with_devtools(cfg!(debug_assertions))
        .with_ipc_handler(move |req| {
            let _ = ipc_proxy.send_event(WebviewEvent::Ipc(req.body().clone()));
        })
        .build(&window)
    {
        Ok(wv) => wv,
        Err(err) => {
            let msg = err.to_string();
            drop(window);
            shared.settings_hwnd.store(0, Ordering::Release);
            shared.settings_open.store(false, Ordering::Release);
            show_webview2_missing_dialog(&msg);
            return;
        }
    };

    if let Ok(mut slot) = shared.webview_proxy.lock() {
        *slot = Some(proxy);
    }

    let shared_loop = Arc::clone(&shared);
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
                    window.set_focus();
                }
                WebviewEvent::PushJson(json) => {
                    push_json(&webview, &json);
                }
                WebviewEvent::Ipc(raw) => {
                    if handle_ipc_command(&shared_loop, &webview, hwnd, &raw) {
                        *control_flow = ControlFlow::Exit;
                    }
                }
                WebviewEvent::Close => {
                    *control_flow = ControlFlow::Exit;
                }
            },
            _ => {}
        }
    });

    if let Ok(mut slot) = shared.webview_proxy.lock() {
        *slot = None;
    }
    shared.settings_hwnd.store(0, Ordering::Release);
    shared.settings_open.store(false, Ordering::Release);
}
