use std::{
    env, fs,
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    sync::{Arc, OnceLock, atomic::Ordering, mpsc},
    thread,
    time::Duration,
};

use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoop, EventLoopProxy, EventLoopWindowTarget},
    platform::{
        run_return::EventLoopExtRunReturn,
        windows::{IconExtWindows, WindowBuilderExtWindows, WindowExtWindows},
    },
    window::{Icon, Window, WindowBuilder},
};
use windows::{
    Win32::{
        Foundation::{BOOL, HWND, LPARAM, POINT, RECT, WPARAM},
        Graphics::{
            Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute},
            Gdi::{
                GetMonitorInfoW, InvalidateRect, MONITOR_DEFAULTTOPRIMARY, MONITORINFO,
                MonitorFromPoint, UpdateWindow,
            },
        },
        UI::{
            Shell::ShellExecuteW,
            WindowsAndMessaging::{
                BringWindowToTop, GetClientRect, GetWindowRect, MB_ICONWARNING, MB_OK, MessageBoxW,
                SIZE_RESTORED, SW_RESTORE, SW_SHOWNORMAL, SWP_FRAMECHANGED, SWP_NOACTIVATE,
                SWP_NOSIZE, SWP_NOZORDER, SendMessageW, SetForegroundWindow, SetWindowPos,
                ShowWindow, WM_SIZE, WS_CAPTION, WS_CLIPSIBLINGS, WS_MAXIMIZEBOX, WS_MINIMIZEBOX,
                WS_SYSMENU, WS_THICKFRAME,
            },
        },
    },
    core::{PCWSTR, w},
};
use wry::{
    PageLoadEvent, Theme as WryTheme, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows,
};
use zgo_core::{AppConfig, AppProfile, CaseMode, ThemeMode, TypingSession};

use crate::{
    autostart, cad_bridge, clipboard, diag,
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

struct SettingsHost {
    window: Window,
    hwnd: HWND,
    _web_context: WebContext,
    webview: WebView,
    mode: WindowMode,
    target_logical_size: (f64, f64),
    needs_size_verify: bool,
    shown: bool,
    page_loaded: bool,
    ipc_ready: bool,
    reload_attempted: bool,
    fallback_dir: Option<PathBuf>,
}

fn mode_spec(mode: WindowMode) -> (&'static str, f64, f64, f64, f64, bool, &'static str) {
    match mode {
        WindowMode::Compact => (
            "zGo",
            380.0,
            444.0,
            380.0,
            444.0,
            false,
            zgo_ui::COMPACT_HTML,
        ),
        WindowMode::Advanced => (
            "zGo — Thiết lập chuyên sâu",
            860.0,
            600.0,
            520.0,
            480.0,
            true,
            zgo_ui::SETTINGS_HTML,
        ),
        WindowMode::Translate => (
            "zGo — Dịch văn bản",
            820.0,
            520.0,
            560.0,
            400.0,
            true,
            zgo_ui::TRANSLATE_HTML,
        ),
        WindowMode::Search => (
            "zGo — Tìm kiếm tức thì",
            780.0,
            540.0,
            580.0,
            400.0,
            true,
            zgo_ui::SEARCH_HTML,
        ),
        WindowMode::Capture => (
            "zGo — Chụp & Quay màn hình",
            960.0,
            640.0,
            720.0,
            480.0,
            true,
            zgo_ui::CAPTURE_HTML,
        ),
        WindowMode::Clipboard => (
            "zGo — Siêu Clipboard",
            820.0,
            560.0,
            620.0,
            440.0,
            true,
            zgo_ui::CLIPBOARD_HTML,
        ),
        WindowMode::Scanner => (
            "zGo — Tài liệu & OCR",
            1080.0,
            700.0,
            840.0,
            540.0,
            true,
            zgo_ui::SCANNER_HTML,
        ),
    }
}

fn html_for_mode(mode: WindowMode) -> &'static str {
    mode_spec(mode).6
}

/// Forces `wry`'s parent subclass `WM_SIZE` handler to sync the WebView2 controller bounds to
/// the exact physical client rect of the host window (prevents blank/offset white surfaces).
fn sync_webview_bounds(hwnd: HWND) {
    let mut rect = RECT::default();
    if unsafe { GetClientRect(hwnd, &mut rect) }.is_err() {
        return;
    }
    let width = (rect.right - rect.left).max(0) as usize;
    let height = (rect.bottom - rect.top).max(0) as usize;
    if width == 0 || height == 0 {
        return;
    }
    let packed = ((height & 0xFFFF) << 16) | (width & 0xFFFF);
    unsafe {
        let _ = SendMessageW(
            hwnd,
            WM_SIZE,
            WPARAM(SIZE_RESTORED as usize),
            LPARAM(packed as isize),
        );
        let _ = InvalidateRect(hwnd, None, false);
        let _ = UpdateWindow(hwnd);
    }
}

impl Drop for SettingsHost {
    fn drop(&mut self) {
        if let Some(dir) = self.fallback_dir.take() {
            let _ = fs::remove_dir_all(dir);
        }
    }
}

fn reveal_host(host: &mut SettingsHost, shared: &Arc<SharedApp>, force_focus: bool) {
    let was_shown = host.shown;
    host.shown = true;
    shared.settings_open.store(true, Ordering::Release);
    host.window.set_visible(true);
    unsafe {
        let _ = ShowWindow(
            host.hwnd,
            if was_shown { SW_RESTORE } else { SW_SHOWNORMAL },
        );
    }
    sync_webview_bounds(host.hwnd);
    let _ = host.webview.set_visible(true);
    unsafe {
        if force_focus || !was_shown {
            let _ = BringWindowToTop(host.hwnd);
            let _ = SetForegroundWindow(host.hwnd);
        }
        let _ = InvalidateRect(host.hwnd, None, false);
        let _ = UpdateWindow(host.hwnd);
    }
    if force_focus || !was_shown {
        host.window.set_focus();
    }
    push_json(&host.webview, &shared.build_snapshot_json());
    if !was_shown {
        diag::log(&format!(
            "settings window shown mode={:?} hwnd=0x{:x} page_loaded={} ipc_ready={}",
            host.mode, host.hwnd.0 as usize, host.page_loaded, host.ipc_ready
        ));
    }
}

fn hide_host(host: &mut SettingsHost, shared: &Arc<SharedApp>) {
    host.shown = false;
    shared.settings_open.store(false, Ordering::Release);
    let _ = host.webview.set_visible(false);
    host.window.set_visible(false);
    diag::log("settings window hidden");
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
    shared: &Arc<SharedApp>,
) -> Result<(WebContext, WebView), String> {
    let mut web_context = WebContext::new(data_dir);
    let bg_color = if resolve_is_dark(theme) {
        (0x12, 0x12, 0x10, 0xFF)
    } else {
        (0xF7, 0xF6, 0xF3, 0xFF)
    };
    let ipc_proxy = proxy.clone();
    let page_proxy = proxy.clone();
    let drop_proxy = proxy.clone();
    let proto_scanner = Arc::clone(&shared.scanner_service);
    // Keep the child WebView2 marked visible while the parent HWND is hidden so Chromium starts
    // compositing immediately instead of stalling on a white frame after reveal.
    let webview = WebViewBuilder::new_with_web_context(&mut web_context)
        .with_html(initial_html)
        .with_theme(resolve_wry_theme(theme))
        .with_background_color(bg_color)
        .with_visible(true)
        .with_browser_accelerator_keys(cfg!(debug_assertions))
        .with_devtools(cfg!(debug_assertions))
        .with_custom_protocol("zgo-local".into(), move |_id, request| {
            let path = request.uri().path();
            let token = path
                .trim_start_matches('/')
                .strip_prefix("preview/")
                .unwrap_or("");
            if let Some((bytes, mime)) = proto_scanner.resolve_preview_token(token) {
                wry::http::Response::builder()
                    .status(200)
                    .header("Content-Type", mime)
                    .header("Cache-Control", "no-store")
                    .body(std::borrow::Cow::Owned(bytes))
                    .unwrap_or_else(|_| {
                        wry::http::Response::builder()
                            .status(500)
                            .body(std::borrow::Cow::Borrowed(b"" as &[u8]))
                            .expect("static response")
                    })
            } else {
                wry::http::Response::builder()
                    .status(404)
                    .body(std::borrow::Cow::Borrowed(b"not found" as &[u8]))
                    .expect("static response")
            }
        })
        .with_drag_drop_handler(move |ev| {
            if let wry::DragDropEvent::Drop { paths, .. } = ev
                && !paths.is_empty()
            {
                let _ = drop_proxy.send_event(WebviewEvent::FilesDropped(paths));
            }
            false
        })
        .with_on_page_load_handler(move |ev, _url| {
            if matches!(ev, PageLoadEvent::Finished) {
                let _ = page_proxy.send_event(WebviewEvent::PageLoaded);
            }
        })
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
            "status" | "learned_words" | "ota" => {}
            other => {
                out.insert(other.to_string(), v.clone());
            }
        }
    }
    serde_json::Value::Object(out)
}

fn window_center(hwnd: HWND) -> Option<(i32, i32)> {
    let mut rc = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rc) }.is_err() {
        return None;
    }
    Some(((rc.left + rc.right) / 2, (rc.top + rc.bottom) / 2))
}

/// Resizes and repositions the window in one atomic `SetWindowPos` call, keeping its center
/// aligned on `anchor_center` (clamped inside the monitor work area) to eliminate double-jumps.
fn reposition_and_resize_centered(
    window: &Window,
    hwnd: HWND,
    logical_w: f64,
    logical_h: f64,
    resizable: bool,
    anchor_center: Option<(i32, i32)>,
) {
    let scale = window.scale_factor();
    let target_cw = (logical_w * scale).round() as i32;
    let target_ch = (logical_h * scale).round() as i32;

    // Compute exact outer frame size for the *target* window style at the monitor DPI so
    // switching between resizable (WS_THICKFRAME) and fixed (Compact) never keeps stale bounds.
    let dpi = unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(hwnd) };
    let effective_dpi = if dpi > 0 {
        dpi
    } else {
        (scale * 96.0).round().max(96.0) as u32
    };
    let mut style = WS_CAPTION | WS_CLIPSIBLINGS | WS_SYSMENU;
    if resizable {
        style |= WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX;
    }
    let mut adj = RECT {
        left: 0,
        top: 0,
        right: target_cw,
        bottom: target_ch,
    };
    let (width, height) = if unsafe {
        windows::Win32::UI::HiDpi::AdjustWindowRectExForDpi(
            &mut adj,
            style,
            false,
            windows::Win32::UI::WindowsAndMessaging::WS_EX_WINDOWEDGE,
            effective_dpi,
        )
    }
    .is_ok()
    {
        (adj.right - adj.left, adj.bottom - adj.top)
    } else {
        (target_cw + 16, target_ch + 39)
    };

    let ref_pt = anchor_center
        .map(|(x, y)| POINT { x, y })
        .unwrap_or(POINT { x: 0, y: 0 });
    let hmon = unsafe { MonitorFromPoint(ref_pt, MONITOR_DEFAULTTOPRIMARY) };
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !unsafe { GetMonitorInfoW(hmon, &mut mi) }.as_bool() {
        window.set_inner_size(LogicalSize::new(logical_w, logical_h));
        return;
    }
    let wa = mi.rcWork;
    let (cx, cy) = anchor_center.unwrap_or(((wa.left + wa.right) / 2, (wa.top + wa.bottom) / 2));
    let x = (cx - width / 2).clamp(wa.left, (wa.right - width).max(wa.left));
    let y = (cy - height / 2).clamp(wa.top, (wa.bottom - height).max(wa.top));
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            x,
            y,
            width,
            height,
            SWP_NOZORDER | SWP_FRAMECHANGED,
        );
    }
}

fn verify_host_client_size(host: &mut SettingsHost) {
    if !host.needs_size_verify {
        return;
    }
    host.needs_size_verify = false;
    let (tw, th) = host.target_logical_size;
    let scale = host.window.scale_factor();
    let expected_w = (tw * scale).round() as i32;
    let expected_h = (th * scale).round() as i32;
    let mut cr = RECT::default();
    if unsafe { GetClientRect(host.hwnd, &mut cr) }.is_ok() {
        let cw = cr.right - cr.left;
        let ch = cr.bottom - cr.top;
        if (cw - expected_w).abs() > 2 || (ch - expected_h).abs() > 2 {
            let resizable = mode_spec(host.mode).5;
            let anchor = window_center(host.hwnd);
            reposition_and_resize_centered(&host.window, host.hwnd, tw, th, resizable, anchor);
            sync_webview_bounds(host.hwnd);
        }
    }
}

fn apply_window_mode(shared: &Arc<SharedApp>, host: &mut SettingsHost, mode: WindowMode) {
    let anchor = window_center(host.hwnd);
    if host.window.is_maximized() {
        host.window.set_maximized(false);
        unsafe {
            let _ = ShowWindow(host.hwnd, SW_RESTORE);
        }
    }
    let (title, w, h, min_w, min_h, resizable, html) = mode_spec(mode);
    shared.window_mode.store(mode as u8, Ordering::Release);
    host.mode = mode;
    host.target_logical_size = (w, h);
    host.needs_size_verify = true;
    host.window.set_title(title);

    // CRITICAL ordering for tao 0.35 on Windows: update min/max constraints in non-clobbering
    // order before issuing SetWindowPos(..., SWP_FRAMECHANGED), because `set_resizable` runs
    // asynchronously and `set_min_inner_size` re-clamps to the current size.
    if resizable {
        host.window.set_max_inner_size(None::<LogicalSize<f64>>);
        host.window.set_resizable(true);
        host.window
            .set_min_inner_size(Some(LogicalSize::new(min_w, min_h)));
        host.window.set_inner_size(LogicalSize::new(w, h));
    } else {
        host.window.set_min_inner_size(Some(LogicalSize::new(w, h)));
        host.window.set_max_inner_size(Some(LogicalSize::new(w, h)));
        host.window.set_inner_size(LogicalSize::new(w, h));
        host.window.set_resizable(false);
    }
    reposition_and_resize_centered(&host.window, host.hwnd, w, h, resizable, anchor);
    let _ = host.webview.load_html(html);

    let theme = shared
        .engine
        .lock()
        .map(|s| s.config.theme)
        .unwrap_or(ThemeMode::System);
    apply_dwm_titlebar_theme(host.hwnd, theme);
    sync_webview_bounds(host.hwnd);
    host.window.set_focus();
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
            let mode = shared.window_mode.load(Ordering::Acquire);
            if mode == WindowMode::Search as u8 {
                let indexing = shared.search_indexing.load(Ordering::Acquire);
                if let Ok(se) = shared.search_engine.lock() {
                    let st = serde_json::json!({
                        "type": "search_status",
                        "data": se.status(indexing),
                    })
                    .to_string();
                    push_json(webview, &st);
                }
            }
        }
        "ui_error" => {
            let raw_err = value
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown");
            let truncated: String = raw_err.chars().take(400).collect();
            diag::log(&format!("ui js error: {truncated}"));
        }
        "open_compact" => {
            return IpcOutcome::SwitchMode(WindowMode::Compact);
        }
        "open_advanced" => {
            return IpcOutcome::SwitchMode(WindowMode::Advanced);
        }
        "open_translate" => {
            return IpcOutcome::SwitchMode(WindowMode::Translate);
        }
        "open_translate_with_text" => {
            let text = value
                .get("text")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            shared.send_webview_event(WebviewEvent::OpenTranslateWithText(text));
        }
        "open_search" => {
            return IpcOutcome::SwitchMode(WindowMode::Search);
        }
        "open_capture" => {
            return IpcOutcome::SwitchMode(WindowMode::Capture);
        }
        "open_clipboard" => {
            return IpcOutcome::SwitchMode(WindowMode::Clipboard);
        }
        "open_scanner" => {
            return IpcOutcome::SwitchMode(WindowMode::Scanner);
        }
        "send_capture_to_scanner" => {
            let b64 = value
                .get("data_base64")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if let Ok(path) = crate::scanner_service::write_capture_b64_to_temp(b64) {
                shared.send_webview_event(WebviewEvent::OpenScannerWithPaths(vec![path]));
            }
        }
        "send_scanner_to_capture" => {
            let path_s = value.get("path").and_then(|v| v.as_str()).unwrap_or("");
            if !path_s.is_empty()
                && let Ok(bytes) = fs::read(path_s)
            {
                use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
                let data_url = format!("data:image/png;base64,{}", BASE64.encode(&bytes));
                shared.send_webview_event(WebviewEvent::CaptureImageReady {
                    data_url,
                    width: 0,
                    height: 0,
                    auto_copied: false,
                });
            }
        }
        "scanner_status" => {
            let payload = serde_json::json!({
                "type": "scanner_status",
                "data": shared.scanner_service.status_payload(),
            });
            push_json(webview, &payload.to_string());
        }
        "scanner_set_privacy_mode" => {
            let mode = value
                .get("mode")
                .and_then(|v| v.as_str())
                .unwrap_or("local_only");
            let applied = shared.scanner_service.set_privacy_mode(mode);
            let payload = serde_json::json!({
                "type": "scanner_privacy",
                "data": { "privacy_mode": applied },
            });
            push_json(webview, &payload.to_string());
        }
        "scanner_pick_files" => {
            let hwnd = HWND(shared.settings_hwnd.load(Ordering::Acquire) as *mut _);
            let paths = crate::scanner_service::pick_open_files_dialog(hwnd);
            if !paths.is_empty() {
                let s = Arc::clone(shared);
                let _ = thread::Builder::new()
                    .name("zgo-scan-ingest".to_string())
                    .spawn(move || {
                        let docs = s.scanner_service.ingest_paths(&paths);
                        let payload = serde_json::json!({
                            "type": "scanner_docs_added",
                            "data": { "docs": docs },
                        });
                        s.send_webview_event(WebviewEvent::PushJson(payload.to_string()));
                    });
            }
        }
        "scanner_add_paths" => {
            let paths: Vec<PathBuf> = value
                .get("paths")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|p| p.as_str().map(PathBuf::from))
                        .collect()
                })
                .unwrap_or_default();
            if !paths.is_empty() {
                let s = Arc::clone(shared);
                let _ = thread::Builder::new()
                    .name("zgo-scan-ingest".to_string())
                    .spawn(move || {
                        let docs = s.scanner_service.ingest_paths(&paths);
                        let payload = serde_json::json!({
                            "type": "scanner_docs_added",
                            "data": { "docs": docs },
                        });
                        s.send_webview_event(WebviewEvent::PushJson(payload.to_string()));
                    });
            }
        }
        "scanner_page_preview" => {
            let path = PathBuf::from(value.get("path").and_then(|v| v.as_str()).unwrap_or(""));
            let page_index = value
                .get("page_index")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as u32;
            let s = Arc::clone(shared);
            let _ = thread::Builder::new()
                .name("zgo-scan-prev".to_string())
                .spawn(move || {
                    let msg = match s.scanner_service.get_page_preview_url(&path, page_index, 1400) {
                        Ok(url) => serde_json::json!({
                            "type": "scanner_page_preview",
                            "data": { "ok": true, "path": path.to_string_lossy(), "page_index": page_index, "preview_url": url }
                        }),
                        Err(e) => serde_json::json!({
                            "type": "scanner_page_preview",
                            "data": { "ok": false, "error": e }
                        }),
                    };
                    s.send_webview_event(WebviewEvent::PushJson(msg.to_string()));
                });
        }
        "scanner_apply_recipe" => {
            let path = PathBuf::from(value.get("path").and_then(|v| v.as_str()).unwrap_or(""));
            let page_index = value
                .get("page_index")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as u32;
            let recipe: zgo_ocr::PageEditRecipe = value
                .get("recipe")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            let s = Arc::clone(shared);
            let _ = thread::Builder::new()
                .name("zgo-scan-recipe".to_string())
                .spawn(move || {
                    let msg = match s.scanner_service.apply_recipe_preview(&path, page_index, &recipe) {
                        Ok(data) => serde_json::json!({ "type": "scanner_recipe_result", "data": data }),
                        Err(e) => serde_json::json!({ "type": "scanner_recipe_result", "data": { "ok": false, "error": e } }),
                    };
                    s.send_webview_event(WebviewEvent::PushJson(msg.to_string()));
                });
        }
        "scanner_auto_quad" => {
            let path = PathBuf::from(value.get("path").and_then(|v| v.as_str()).unwrap_or(""));
            let page_index = value
                .get("page_index")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as u32;
            let s = Arc::clone(shared);
            let _ = thread::Builder::new()
                .name("zgo-scan-quad".to_string())
                .spawn(move || {
                    let data = s
                        .scanner_service
                        .auto_quad(&path, page_index)
                        .unwrap_or_else(|e| serde_json::json!({ "ok": false, "error": e }));
                    let msg = serde_json::json!({ "type": "scanner_auto_quad", "data": data });
                    s.send_webview_event(WebviewEvent::PushJson(msg.to_string()));
                });
        }
        "scanner_auto_deskew" => {
            let path = PathBuf::from(value.get("path").and_then(|v| v.as_str()).unwrap_or(""));
            let page_index = value
                .get("page_index")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as u32;
            let s = Arc::clone(shared);
            let _ = thread::Builder::new()
                .name("zgo-scan-skew".to_string())
                .spawn(move || {
                    let data = s
                        .scanner_service
                        .auto_deskew(&path, page_index)
                        .unwrap_or_else(|e| serde_json::json!({ "ok": false, "error": e }));
                    let msg = serde_json::json!({ "type": "scanner_auto_deskew", "data": data });
                    s.send_webview_event(WebviewEvent::PushJson(msg.to_string()));
                });
        }
        "scanner_run_ocr" => {
            let path = PathBuf::from(value.get("path").and_then(|v| v.as_str()).unwrap_or(""));
            let pages: Vec<u32> = value
                .get("pages")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_u64().map(|n| n as u32))
                        .collect()
                })
                .unwrap_or_default();
            let mode_s = value
                .get("mode")
                .and_then(|v| v.as_str())
                .unwrap_or("natural")
                .to_string();
            let ignore: Vec<zgo_ocr::BBox> = value
                .get("ignore_regions")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            let recipe: Option<zgo_ocr::PageEditRecipe> = value
                .get("recipe")
                .and_then(|v| serde_json::from_value(v.clone()).ok());
            let s = Arc::clone(shared);
            let _ = thread::Builder::new()
                .name("zgo-scan-ocr".to_string())
                .spawn(move || {
                    let msg = match s.scanner_service.run_ocr_document(
                        &path,
                        &pages,
                        &mode_s,
                        &ignore,
                        recipe.as_ref(),
                    ) {
                        Ok(ir) => serde_json::json!({
                            "type": "scanner_ocr_result",
                            "data": { "ok": true, "doc_ir": ir, "plain_text": ir.plain_text() }
                        }),
                        Err(e) => serde_json::json!({
                            "type": "scanner_ocr_result",
                            "data": { "ok": false, "error": e }
                        }),
                    };
                    s.send_webview_event(WebviewEvent::PushJson(msg.to_string()));
                });
        }
        "scanner_export_document" => {
            let format = value
                .get("format")
                .and_then(|v| v.as_str())
                .unwrap_or("pdf")
                .to_string();
            let default_name = value
                .get("default_name")
                .and_then(|v| v.as_str())
                .unwrap_or("zgo-document");
            let hwnd = HWND(shared.settings_hwnd.load(Ordering::Acquire) as *mut _);
            let ext = match format.as_str() {
                "docx" => "docx",
                "md" | "markdown" => "md",
                "xlsx" => "xlsx",
                _ => "pdf",
            };
            let Some(out_path) = crate::scanner_service::pick_save_file_dialog(
                hwnd,
                &format!("{default_name}.{ext}"),
                ext,
            ) else {
                return IpcOutcome::Continue;
            };
            let doc_ir_opt: Option<zgo_ocr::DocumentIr> = value
                .get("doc_ir")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .or_else(|| shared.scanner_service.last_ir());
            let Some(doc_ir) = doc_ir_opt else {
                let msg = serde_json::json!({ "type": "scanner_export_result", "data": { "ok": false, "error": "Hãy chạy nhận diện chữ trước khi xuất." } });
                push_json(webview, &msg.to_string());
                return IpcOutcome::Continue;
            };
            let s = Arc::clone(shared);
            let _ = thread::Builder::new()
                .name("zgo-scan-export".to_string())
                .spawn(move || {
                    let mut imgs = Vec::new();
                    if matches!(format.as_str(), "pdf" | "searchable_pdf") {
                        let sp = Path::new(&doc_ir.source_path);
                        for p in &doc_ir.pages {
                            let img_path = if sp.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("pdf")) {
                                crate::scanner_service::render_pdf_page_to_file(sp, p.page_index, 1600).ok()
                            } else {
                                Some(sp.to_path_buf())
                            };
                            if let Some(ip) = img_path
                                && let Ok(img) = zgo_ocr::image::open(&ip)
                            {
                                imgs.push(img);
                            }
                        }
                    }
                    let msg = match s.scanner_service.export_document(&doc_ir, &format, &out_path, &imgs) {
                        Ok(()) => serde_json::json!({ "type": "scanner_export_result", "data": { "ok": true, "path": out_path.to_string_lossy() } }),
                        Err(e) => serde_json::json!({ "type": "scanner_export_result", "data": { "ok": false, "error": e } }),
                    };
                    s.send_webview_event(WebviewEvent::PushJson(msg.to_string()));
                });
        }
        "scanner_compile_schema" => {
            let prompt = value
                .get("prompt")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let provider = value
                .get("provider")
                .and_then(|v| v.as_str())
                .unwrap_or("os_native")
                .to_string();
            let s = Arc::clone(shared);
            let _ = thread::Builder::new()
                .name("zgo-scan-schema".to_string())
                .spawn(move || {
                    let schema = s.scanner_service.compile_schema(&s, &prompt, &provider);
                    let msg = serde_json::json!({ "type": "scanner_schema_ready", "data": { "ok": true, "schema": schema } });
                    s.send_webview_event(WebviewEvent::PushJson(msg.to_string()));
                });
        }
        "scanner_run_extraction" => {
            let job_id = value
                .get("job_id")
                .and_then(|v| v.as_str())
                .unwrap_or("job_default")
                .to_string();
            let paths: Vec<PathBuf> = value
                .get("paths")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(PathBuf::from))
                        .collect()
                })
                .unwrap_or_default();
            let prompt = value
                .get("prompt")
                .and_then(|v| v.as_str())
                .unwrap_or("Trích xuất dữ liệu")
                .to_string();
            let provider = value
                .get("provider")
                .and_then(|v| v.as_str())
                .unwrap_or("cloud_fast")
                .to_string();
            let schema_opt: Option<zgo_ocr::schema::ExtractionSchema> = value
                .get("schema")
                .and_then(|v| serde_json::from_value(v.clone()).ok());
            if let Some(schema) = schema_opt {
                let s = Arc::clone(shared);
                let _ = thread::Builder::new()
                    .name("zgo-scan-extract".to_string())
                    .spawn(move || {
                        let msg = match s.scanner_service.run_extraction_batch(&s, &job_id, &paths, &prompt, &schema, &provider) {
                            Ok(res) => serde_json::json!({ "type": "scanner_extract_result", "data": { "ok": true, "result": res } }),
                            Err(e) => serde_json::json!({ "type": "scanner_extract_result", "data": { "ok": false, "error": e } }),
                        };
                        s.send_webview_event(WebviewEvent::PushJson(msg.to_string()));
                    });
            }
        }
        "scanner_export_extract_xlsx" => {
            let job_id = value
                .get("job_id")
                .and_then(|v| v.as_str())
                .unwrap_or("job_default")
                .to_string();
            let schema_opt: Option<zgo_ocr::schema::ExtractionSchema> = value
                .get("schema")
                .and_then(|v| serde_json::from_value(v.clone()).ok());
            let hwnd = HWND(shared.settings_hwnd.load(Ordering::Acquire) as *mut _);
            if let (Some(schema), Some(out_path)) = (
                schema_opt,
                crate::scanner_service::pick_save_file_dialog(hwnd, "zgo-tong-hop.xlsx", "xlsx"),
            ) {
                let msg = match shared
                    .scanner_service
                    .export_job_xlsx(&job_id, &schema, &out_path)
                {
                    Ok(()) => {
                        serde_json::json!({ "type": "scanner_export_result", "data": { "ok": true, "path": out_path.to_string_lossy() } })
                    }
                    Err(e) => {
                        serde_json::json!({ "type": "scanner_export_result", "data": { "ok": false, "error": e } })
                    }
                };
                push_json(webview, &msg.to_string());
            }
        }
        "capture_region" => {
            crate::capture::spawn_capture_region(Arc::clone(shared));
            return IpcOutcome::CloseWindow;
        }
        "capture_fullscreen" => {
            crate::capture::spawn_capture_fullscreen(Arc::clone(shared));
            return IpcOutcome::CloseWindow;
        }
        "capture_start_recording" => {
            let region = value
                .get("region")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let mic = value.get("mic").and_then(|v| v.as_bool()).unwrap_or(false);
            crate::capture::start_recording(Arc::clone(shared), region, mic);
        }
        "capture_stop_recording" => {
            crate::capture::stop_recording(Arc::clone(shared));
        }
        "copy_image_png" => {
            let b64 = value
                .get("data_base64")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if !b64.is_empty() {
                let s = Arc::clone(shared);
                let owned = b64.to_string();
                let _ = thread::Builder::new()
                    .name("zgo-copy-png".to_string())
                    .spawn(move || {
                        if let Err(err) = crate::capture::copy_png_base64_to_clipboard(&s, &owned) {
                            diag::log(&format!("copy_image_png failed: {err}"));
                        }
                    });
            }
        }
        "save_capture_file" => {
            let b64 = value
                .get("data_base64")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let filename = value
                .get("filename")
                .and_then(|v| v.as_str())
                .unwrap_or("zgo-capture");
            let format = value
                .get("format")
                .and_then(|v| v.as_str())
                .unwrap_or("png");
            let payload = match crate::capture::save_capture_file(b64, filename, format) {
                Ok(path) => serde_json::json!({
                    "type": "capture_saved",
                    "data": { "ok": true, "path": path },
                }),
                Err(err) => serde_json::json!({
                    "type": "capture_saved",
                    "data": { "ok": false, "message": err },
                }),
            };
            push_json(webview, &payload.to_string());
        }
        "ocr_image_png" => {
            let b64 = value
                .get("data_base64")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if !b64.is_empty() {
                let s = Arc::clone(shared);
                let _ = thread::Builder::new()
                    .name("zgo-ocr-png".to_string())
                    .spawn(move || {
                        use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
                        if let Ok(bytes) = BASE64.decode(b64.trim()) {
                            let src_lang = s
                                .translate_config
                                .lock()
                                .map(|c| c.source_lang.clone())
                                .unwrap_or_else(|_| "auto".to_string());
                            if let Ok(text) = crate::capture::ocr_image_bytes(&bytes, &src_lang) {
                                let msg = serde_json::json!({
                                    "type": "capture_ocr_result",
                                    "data": { "ok": true, "text": text },
                                });
                                s.send_webview_event(WebviewEvent::PushJson(msg.to_string()));
                            }
                        }
                    });
            }
        }
        "open_capture_folder" => {
            let dir = crate::capture::captures_dir();
            let wide = to_wide_null(&dir.to_string_lossy());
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
        "clipboard_query" => {
            let req = zgo_clipboard::ClipboardQuery {
                query: value
                    .get("query")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                use_regex: value
                    .get("use_regex")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                kind: value
                    .get("kind")
                    .and_then(|v| v.as_str())
                    .unwrap_or("all")
                    .to_string(),
                source_app: value
                    .get("source_app")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                tag: value
                    .get("tag")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                limit: 150,
            };
            if let Ok(store) = shared.clipboard_store.lock() {
                let resp = store.query(&req);
                let json = serde_json::json!({
                    "type": "clipboard_results",
                    "data": resp,
                })
                .to_string();
                push_json(webview, &json);
            }
        }
        "clipboard_paste" => {
            let id = value.get("id").and_then(|v| v.as_str()).unwrap_or("");
            let text_opt = shared
                .clipboard_store
                .lock()
                .ok()
                .and_then(|s| s.get(id).map(|e| e.text.clone()));
            if let Some(text) = text_opt
                && !text.is_empty()
            {
                paste_text_to_last_window(Arc::clone(shared), text);
                return IpcOutcome::CloseWindow;
            }
        }
        "clipboard_paste_merged" => {
            let ids: Vec<String> = value
                .get("ids")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            let sep = value
                .get("separator")
                .and_then(|v| v.as_str())
                .unwrap_or("\n");
            let merged = shared
                .clipboard_store
                .lock()
                .ok()
                .map(|s| s.merge_clips(&ids, sep))
                .unwrap_or_default();
            if !merged.is_empty() {
                paste_text_to_last_window(Arc::clone(shared), merged);
                return IpcOutcome::CloseWindow;
            }
        }
        "clipboard_pop_stack" => {
            spawn_pop_stack_and_paste(Arc::clone(shared));
            return IpcOutcome::CloseWindow;
        }
        "clipboard_mutate" => {
            if let Some(op_val) = value.get("op")
                && let Ok(mut store) = shared.clipboard_store.lock()
            {
                let op = op_val.get("op").and_then(|v| v.as_str()).unwrap_or("");
                let id = op_val.get("id").and_then(|v| v.as_str()).unwrap_or("");
                match op {
                    "toggle_pin" => {
                        let _ = store.toggle_pin(id);
                    }
                    "set_note" => {
                        let note = op_val.get("note").and_then(|v| v.as_str()).unwrap_or("");
                        let _ = store.set_note(id, note);
                    }
                    "set_tags" => {
                        let tags: Vec<String> = op_val
                            .get("tags")
                            .and_then(|v| serde_json::from_value(v.clone()).ok())
                            .unwrap_or_default();
                        let _ = store.set_tags(id, tags);
                    }
                    "delete" => {
                        let _ = store.delete_item(id);
                    }
                    "clear_unpinned" => {
                        let _ = store.clear_unpinned();
                    }
                    "transform" => {
                        if let Some(kv) = op_val.get("kind")
                            && let Ok(tf) = serde_json::from_value::<
                                zgo_clipboard::ClipboardTransform,
                            >(kv.clone())
                        {
                            let _ = store.apply_transform_to_item(id, tf);
                        }
                    }
                    "stack_mode" => {
                        if let Some(b) = op_val.get("enabled").and_then(|v| v.as_bool()) {
                            store.config.paste_stack_mode = b;
                        }
                        if let Some(b) = op_val.get("fifo").and_then(|v| v.as_bool()) {
                            store.config.stack_fifo = b;
                        }
                    }
                    "stack_clear" => store.clear_paste_stack(),
                    _ => {}
                }
                let _ = store.save();
            }
        }
        "clipboard_open_in_capture" => {
            let id = value.get("id").and_then(|v| v.as_str()).unwrap_or("");
            let path_opt = shared
                .clipboard_store
                .lock()
                .ok()
                .and_then(|s| s.get(id).and_then(|e| e.image_path.clone()));
            if let Some(p) = path_opt
                && let Ok(bytes) = fs::read(&p)
            {
                use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
                let data_url = format!("data:image/png;base64,{}", BASE64.encode(&bytes));
                shared.send_webview_event(WebviewEvent::CaptureImageReady {
                    data_url,
                    width: 0,
                    height: 0,
                    auto_copied: false,
                });
            }
        }
        "clipboard_ocr_image" => {
            let id = value.get("id").and_then(|v| v.as_str()).unwrap_or("");
            let path_opt = shared
                .clipboard_store
                .lock()
                .ok()
                .and_then(|s| s.get(id).and_then(|e| e.image_path.clone()));
            if let Some(p) = path_opt {
                let s = Arc::clone(shared);
                let _ = thread::Builder::new()
                    .name("zgo-cb-ocr".to_string())
                    .spawn(move || {
                        if let Ok(bytes) = fs::read(&p) {
                            let src_lang = s
                                .translate_config
                                .lock()
                                .map(|c| c.source_lang.clone())
                                .unwrap_or_else(|_| "auto".to_string());
                            if let Ok(text) = crate::capture::ocr_image_bytes(&bytes, &src_lang) {
                                let msg = serde_json::json!({
                                    "type": "capture_ocr_result",
                                    "data": { "ok": true, "text": text },
                                });
                                s.send_webview_event(WebviewEvent::PushJson(msg.to_string()));
                            }
                        }
                    });
            }
        }
        "copy_text" => {
            let text = value.get("text").and_then(|v| v.as_str()).unwrap_or("");
            if !text.is_empty() {
                let now_ms = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0);
                shared
                    .clipboard_ignore_until_ms
                    .store(now_ms + 900, Ordering::Release);
                let _ = clipboard::write_unicode(text);
            }
        }
        "paste_into_translate" => {
            let text = clipboard::read_unicode().unwrap_or_default();
            let json = serde_json::json!({
                "type": "clipboard_text",
                "data": { "text": text },
            })
            .to_string();
            push_json(webview, &json);
        }
        "search_query" => {
            let query = value
                .get("query")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let mode_str = value.get("mode").and_then(|v| v.as_str()).unwrap_or("all");
            let mode = match mode_str {
                "names" => zgo_search::SearchMode::Names,
                "contents" => zgo_search::SearchMode::Contents,
                _ => zgo_search::SearchMode::All,
            };
            let category = value
                .get("category")
                .and_then(|v| v.as_str())
                .unwrap_or("all")
                .to_string();
            let req = zgo_search::SearchRequest {
                query,
                mode,
                category,
                limit: 80,
            };
            queue_search(shared, req);
        }
        "search_open_file" => {
            let path = value.get("path").and_then(|v| v.as_str()).unwrap_or("");
            let reveal = value
                .get("reveal_folder")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if !path.is_empty() {
                if let Ok(mut se) = shared.search_engine.lock() {
                    se.record_open(path);
                }
                if reveal {
                    let arg = to_wide_null(&format!("/select,\"{path}\""));
                    unsafe {
                        let _ = ShellExecuteW(
                            None,
                            w!("open"),
                            w!("explorer.exe"),
                            PCWSTR(arg.as_ptr()),
                            None,
                            SW_SHOWNORMAL,
                        );
                    }
                } else {
                    let target = to_wide_null(path);
                    unsafe {
                        let _ = ShellExecuteW(
                            None,
                            w!("open"),
                            PCWSTR(target.as_ptr()),
                            None,
                            None,
                            SW_SHOWNORMAL,
                        );
                    }
                }
            }
        }
        "search_reindex" => {
            spawn_search_reindex(Arc::clone(shared));
        }
        "search_update_config" => {
            if let Some(patch) = value.get("patch") {
                let mut need_reindex = false;
                let mut new_hk: Option<String> = None;
                let status_json = if let Ok(mut se) = shared.search_engine.lock() {
                    let prev_roots = se.config.roots.clone();
                    let prev_ic = se.config.index_contents;
                    let _ = se.config.apply_patch(patch);
                    let _ = se.config.save();
                    need_reindex =
                        se.config.roots != prev_roots || se.config.index_contents != prev_ic;
                    new_hk = Some(se.config.hotkey.clone());
                    serde_json::json!({
                        "type": "search_status",
                        "data": se.status(shared.search_indexing.load(Ordering::Acquire)),
                    })
                    .to_string()
                } else {
                    String::new()
                };
                if let Some(hk) = new_hk {
                    shared
                        .search_hotkey_packed
                        .store(crate::state::encode_search_hotkey(&hk), Ordering::Release);
                    if let Ok(mut st) = shared.engine.lock() {
                        st.config.search_hotkey = hk;
                        shared.save_config_async(st.config.clone());
                    }
                }
                if !status_json.is_empty() {
                    push_json(webview, &status_json);
                }
                if need_reindex {
                    spawn_search_reindex(Arc::clone(shared));
                }
            }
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
                        state.active_app.use_shift_left =
                            !matches!(profile, AppProfile::CodeTerminal | AppProfile::CadClipboard)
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
                shared.refresh_input_policy(None);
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
        "check_english_grammar" => {
            let text = value.get("text").and_then(|v| v.as_str()).unwrap_or("");
            let mode = match value.get("engine").and_then(|v| v.as_str()) {
                Some("harper") => zgo_core::GrammarEngineMode::Harper,
                Some("basic") => zgo_core::GrammarEngineMode::Basic,
                _ => shared
                    .engine
                    .lock()
                    .map(|s| s.config.grammar_engine)
                    .unwrap_or(zgo_core::GrammarEngineMode::Basic),
            };
            let report = zgo_core::check_english_text_with_mode(text, mode);
            let json = serde_json::json!({
                "type": "grammar_result",
                "data": report,
            })
            .to_string();
            push_json(webview, &json);
        }
        "remove_vn_override" => {
            let raw = value
                .get("raw")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase();
            if !raw.is_empty() {
                let cfg_to_save = if let Ok(mut state) = shared.engine.lock() {
                    state.config.vn_word_overrides.remove(&raw);
                    Some(state.config.clone())
                } else {
                    None
                };
                if let Some(cfg) = cfg_to_save {
                    if let Ok(mut session) = shared.session.lock() {
                        session.apply_config(&cfg);
                    }
                    shared.save_config_async(cfg);
                    shared.notify_state_changed();
                }
            }
        }
        "clear_vn_overrides" => {
            let cfg_to_save = if let Ok(mut state) = shared.engine.lock() {
                state.config.vn_word_overrides.clear();
                Some(state.config.clone())
            } else {
                None
            };
            if let Some(cfg) = cfg_to_save {
                if let Ok(mut session) = shared.session.lock() {
                    session.apply_config(&cfg);
                }
                shared.save_config_async(cfg);
                shared.notify_state_changed();
            }
        }
        "export_autocad_lisp" => {
            let (ok, message, path_str) = match cad_bridge::export_autocad_lisp() {
                Ok(path) => {
                    let p = path.display().to_string();
                    (
                        true,
                        format!(
                            "Đã xuất tệp AutoZGo.lsp tại: {p} (nạp bằng lệnh APPLOAD trong AutoCAD)."
                        ),
                        p,
                    )
                }
                Err(err) => (false, err, String::new()),
            };
            let json = serde_json::json!({
                "type": "autocad_lisp_result",
                "data": {
                    "ok": ok,
                    "message": message,
                    "path": path_str,
                }
            })
            .to_string();
            push_json(webview, &json);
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
                    shared.sync_translate_hotkeys(&cfg);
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
                        !matches!(profile, AppProfile::CodeTerminal | AppProfile::CadClipboard)
                            && cfg.uses_shift_left(&app_name_snap);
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
            shared.refresh_input_policy(None);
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

fn create_settings_host(
    shared: &Arc<SharedApp>,
    target: &EventLoopWindowTarget<WebviewEvent>,
    proxy: &EventLoopProxy<WebviewEvent>,
    initial_mode: WindowMode,
) -> Option<SettingsHost> {
    diag::log(&format!("creating settings host mode={initial_mode:?}"));
    shared
        .window_mode
        .store(initial_mode as u8, Ordering::Release);

    match wry::webview_version() {
        Ok(ver) => diag::log(&format!("webview2 runtime version={ver}")),
        Err(err) => {
            let detail = format!("Không phát hiện thành phần hiển thị giao diện hệ thống: {err}");
            diag::log(&detail);
            shared.set_last_error(Some(detail.clone()));
            show_ui_runtime_missing_dialog(&detail);
            return None;
        }
    }

    let current_theme = shared
        .engine
        .lock()
        .map(|s| s.config.theme)
        .unwrap_or(ThemeMode::System);
    let bg_color = if resolve_is_dark(current_theme) {
        (0x12, 0x12, 0x10, 0xFF)
    } else {
        (0xF7, 0xF6, 0xF3, 0xFF)
    };

    let icon = Icon::from_resource(IDI_APP, None).ok();
    let (title, w, h, min_w, min_h, resizable, initial_html) = mode_spec(initial_mode);
    let size = LogicalSize::new(w, h);
    let min_size = LogicalSize::new(min_w, min_h);

    let window = match WindowBuilder::new()
        .with_title(title)
        .with_inner_size(size)
        .with_min_inner_size(min_size)
        .with_resizable(resizable)
        .with_visible(false)
        .with_background_color(bg_color)
        .with_drag_and_drop(false)
        .with_window_icon(icon)
        .build(target)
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
            return None;
        }
    };

    let raw_hwnd = window.hwnd();
    let hwnd = HWND(raw_hwnd as *mut core::ffi::c_void);
    shared.settings_hwnd.store(raw_hwnd, Ordering::Release);
    apply_dwm_titlebar_theme(hwnd, current_theme);
    center_on_primary_monitor(hwnd);
    diag::log(&format!(
        "settings window created (hidden) hwnd=0x{:x}",
        raw_hwnd as usize
    ));

    let mut fallback_dir_to_cleanup: Option<PathBuf> = None;
    let (web_context, webview) = match build_webview_with_dir(
        webview_data_dir(),
        &window,
        initial_html,
        current_theme,
        proxy,
        shared,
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
                proxy,
                shared,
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
                    shared.settings_hwnd.store(0, Ordering::Release);
                    drop(window);
                    show_ui_runtime_missing_dialog(&detail);
                    return None;
                }
            }
        }
    };

    let fallback_proxy = proxy.clone();
    let _ = thread::Builder::new()
        .name("zgo-ui-reveal".to_string())
        .spawn(move || {
            thread::sleep(Duration::from_millis(900));
            let _ = fallback_proxy.send_event(WebviewEvent::RevealFallback);
        });

    Some(SettingsHost {
        window,
        hwnd,
        _web_context: web_context,
        webview,
        mode: initial_mode,
        target_logical_size: (w, h),
        needs_size_verify: true,
        shown: false,
        page_loaded: false,
        ipc_ready: false,
        reload_attempted: false,
        fallback_dir: fallback_dir_to_cleanup,
    })
}

pub fn run_main_loop(
    shared: Arc<SharedApp>,
    event_loop: &mut EventLoop<WebviewEvent>,
    proxy: EventLoopProxy<WebviewEvent>,
    initial_window: Option<WindowMode>,
) {
    if let Some(mode) = initial_window {
        diag::log(&format!("queueing initial window open mode={mode:?}"));
        let _ = proxy.send_event(WebviewEvent::Open(mode));
    }

    let mut host: Option<SettingsHost> = None;
    let shared_loop = Arc::clone(&shared);
    let proxy_loop = proxy.clone();

    event_loop.run_return(move |event, target, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                if let Some(ref mut h) = host {
                    hide_host(h, &shared_loop);
                }
            }
            Event::UserEvent(user_event) => match user_event {
                WebviewEvent::Open(mode) => {
                    if let Some(ref mut h) = host {
                        if h.mode != mode {
                            h.page_loaded = false;
                            h.ipc_ready = false;
                            h.reload_attempted = false;
                            apply_window_mode(&shared_loop, h, mode);
                        }
                        reveal_host(h, &shared_loop, true);
                    } else {
                        let created = catch_unwind(AssertUnwindSafe(|| {
                            create_settings_host(&shared_loop, target, &proxy_loop, mode)
                        }));
                        match created {
                            Ok(Some(h)) => host = Some(h),
                            Ok(None) => {}
                            Err(payload) => {
                                let msg = if let Some(s) = payload.downcast_ref::<&str>() {
                                    (*s).to_string()
                                } else if let Some(s) = payload.downcast_ref::<String>() {
                                    s.clone()
                                } else {
                                    "Lỗi không xác định khi mở cửa sổ giao diện.".to_string()
                                };
                                diag::log(&format!("settings host creation panicked: {msg}"));
                                diag::show_error_dialog(
                                    "zGo — Lỗi mở giao diện",
                                    &format!(
                                        "Cửa sổ giao diện gặp sự cố đột ngột.\n\nChi tiết: {msg}\nNhật ký: {}",
                                        diag::log_path().display()
                                    ),
                                );
                            }
                        }
                    }
                }
                WebviewEvent::OpenTranslate => {
                    if let Some(ref mut h) = host {
                        if h.mode != WindowMode::Translate {
                            apply_window_mode(&shared_loop, h, WindowMode::Translate);
                        }
                        reveal_host(h, &shared_loop, true);
                    } else {
                        let created = catch_unwind(AssertUnwindSafe(|| {
                            create_settings_host(
                                &shared_loop,
                                target,
                                &proxy_loop,
                                WindowMode::Translate,
                            )
                        }));
                        if let Ok(Some(h)) = created {
                            host = Some(h);
                        }
                    }
                }
                WebviewEvent::OpenTranslateWithText(text) => {
                    let payload = serde_json::json!({
                        "type": "prefill_translate",
                        "data": { "text": text },
                    })
                    .to_string();
                    if let Some(ref mut h) = host {
                        if h.mode != WindowMode::Translate {
                            apply_window_mode(&shared_loop, h, WindowMode::Translate);
                        }
                        reveal_host(h, &shared_loop, true);
                        let script = format!(
                            "setTimeout(function(){{ window.__zgoReceive && window.__zgoReceive({payload}); }}, 180);"
                        );
                        let _ = h.webview.evaluate_script(&script);
                    } else {
                        let created = catch_unwind(AssertUnwindSafe(|| {
                            create_settings_host(
                                &shared_loop,
                                target,
                                &proxy_loop,
                                WindowMode::Translate,
                            )
                        }));
                        if let Ok(Some(h)) = created {
                            let script = format!(
                                "setTimeout(function(){{ window.__zgoReceive && window.__zgoReceive({payload}); }}, 320);"
                            );
                            let _ = h.webview.evaluate_script(&script);
                            host = Some(h);
                        }
                    }
                }
                WebviewEvent::OpenSearch => {
                    if let Some(ref mut h) = host {
                        if h.mode != WindowMode::Search {
                            apply_window_mode(&shared_loop, h, WindowMode::Search);
                        }
                        reveal_host(h, &shared_loop, true);
                    } else {
                        let created = catch_unwind(AssertUnwindSafe(|| {
                            create_settings_host(
                                &shared_loop,
                                target,
                                &proxy_loop,
                                WindowMode::Search,
                            )
                        }));
                        if let Ok(Some(h)) = created {
                            host = Some(h);
                        }
                    }
                }
                WebviewEvent::OpenCapture => {
                    if let Some(ref mut h) = host {
                        if h.mode != WindowMode::Capture {
                            apply_window_mode(&shared_loop, h, WindowMode::Capture);
                        }
                        reveal_host(h, &shared_loop, true);
                    } else if let Ok(Some(h)) = catch_unwind(AssertUnwindSafe(|| {
                        create_settings_host(&shared_loop, target, &proxy_loop, WindowMode::Capture)
                    })) {
                        host = Some(h);
                    }
                }
                WebviewEvent::OpenClipboard => {
                    if let Some(ref mut h) = host {
                        if h.mode != WindowMode::Clipboard {
                            apply_window_mode(&shared_loop, h, WindowMode::Clipboard);
                        }
                        reveal_host(h, &shared_loop, true);
                    } else if let Ok(Some(h)) = catch_unwind(AssertUnwindSafe(|| {
                        create_settings_host(
                            &shared_loop,
                            target,
                            &proxy_loop,
                            WindowMode::Clipboard,
                        )
                    })) {
                        host = Some(h);
                    }
                }
                WebviewEvent::OpenScanner => {
                    if let Some(ref mut h) = host {
                        if h.mode != WindowMode::Scanner {
                            apply_window_mode(&shared_loop, h, WindowMode::Scanner);
                        }
                        reveal_host(h, &shared_loop, true);
                        let st = serde_json::json!({
                            "type": "scanner_status",
                            "data": shared_loop.scanner_service.status_payload(),
                        });
                        push_json(&h.webview, &st.to_string());
                    } else if let Ok(Some(h)) = catch_unwind(AssertUnwindSafe(|| {
                        create_settings_host(&shared_loop, target, &proxy_loop, WindowMode::Scanner)
                    })) {
                        host = Some(h);
                    }
                }
                WebviewEvent::OpenScannerWithPaths(paths) => {
                    if let Some(ref mut h) = host {
                        if h.mode != WindowMode::Scanner {
                            apply_window_mode(&shared_loop, h, WindowMode::Scanner);
                        }
                        reveal_host(h, &shared_loop, true);
                    } else if let Ok(Some(h)) = catch_unwind(AssertUnwindSafe(|| {
                        create_settings_host(&shared_loop, target, &proxy_loop, WindowMode::Scanner)
                    })) {
                        host = Some(h);
                    }
                    let s = Arc::clone(&shared_loop);
                    let _ = thread::Builder::new()
                        .name("zgo-scan-open".to_string())
                        .spawn(move || {
                            let docs = s.scanner_service.ingest_paths(&paths);
                            let msg = serde_json::json!({
                                "type": "scanner_docs_added",
                                "data": { "docs": docs },
                            });
                            s.send_webview_event(WebviewEvent::PushJson(msg.to_string()));
                        });
                }
                WebviewEvent::FilesDropped(paths) => {
                    if let Some(ref h) = host
                        && h.mode == WindowMode::Scanner
                    {
                        let s = Arc::clone(&shared_loop);
                        let _ = thread::Builder::new()
                            .name("zgo-scan-drop".to_string())
                            .spawn(move || {
                                let docs = s.scanner_service.ingest_paths(&paths);
                                let msg = serde_json::json!({
                                    "type": "scanner_docs_added",
                                    "data": { "docs": docs },
                                });
                                s.send_webview_event(WebviewEvent::PushJson(msg.to_string()));
                            });
                    }
                }
                WebviewEvent::CaptureImageReady {
                    data_url,
                    width,
                    height,
                    auto_copied,
                } => {
                    let payload = serde_json::json!({
                        "type": "capture_result",
                        "data": {
                            "data_url": data_url,
                            "width": width,
                            "height": height,
                            "auto_copied": auto_copied,
                        },
                    })
                    .to_string();
                    if let Some(ref mut h) = host {
                        if h.mode != WindowMode::Capture {
                            apply_window_mode(&shared_loop, h, WindowMode::Capture);
                        }
                        reveal_host(h, &shared_loop, true);
                        let script = format!(
                            "setTimeout(function(){{ window.__zgoReceive && window.__zgoReceive({payload}); }}, 180);"
                        );
                        let _ = h.webview.evaluate_script(&script);
                    } else if let Ok(Some(h)) = catch_unwind(AssertUnwindSafe(|| {
                        create_settings_host(&shared_loop, target, &proxy_loop, WindowMode::Capture)
                    })) {
                        let script = format!(
                            "setTimeout(function(){{ window.__zgoReceive && window.__zgoReceive({payload}); }}, 320);"
                        );
                        let _ = h.webview.evaluate_script(&script);
                        host = Some(h);
                    }
                }
                WebviewEvent::PageLoaded => {
                    if let Some(ref mut h) = host {
                        h.page_loaded = true;
                        verify_host_client_size(h);
                        if !h.shown {
                            diag::log("webview page load finished; revealing window");
                            reveal_host(h, &shared_loop, false);
                        } else {
                            sync_webview_bounds(h.hwnd);
                            push_json(&h.webview, &shared_loop.build_snapshot_json());
                        }
                    }
                }
                WebviewEvent::RevealFallback => {
                    if let Some(ref mut h) = host
                        && !h.shown
                    {
                        if !h.page_loaded && !h.ipc_ready && !h.reload_attempted {
                            h.reload_attempted = true;
                            diag::log(&format!(
                                "reveal fallback fired before load (mode={:?}); retrying load_html",
                                h.mode
                            ));
                            let _ = h.webview.load_html(html_for_mode(h.mode));
                        } else {
                            diag::log(&format!(
                                "reveal fallback timer fired; revealing window (page_loaded={} ipc_ready={})",
                                h.page_loaded, h.ipc_ready
                            ));
                        }
                        reveal_host(h, &shared_loop, false);
                    }
                }
                WebviewEvent::PushSnapshot => {
                    if let Some(ref h) = host
                        && h.shown
                    {
                        push_json(&h.webview, &shared_loop.build_snapshot_json());
                    }
                }
                WebviewEvent::PushJson(json) => {
                    if let Some(ref h) = host
                        && h.shown
                    {
                        push_json(&h.webview, &json);
                    }
                }
                WebviewEvent::Ipc(raw) => {
                    if let Some(ref mut h) = host {
                        let is_ready = serde_json::from_str::<serde_json::Value>(&raw)
                            .ok()
                            .and_then(|v| v.get("cmd").and_then(|c| c.as_str()).map(|s| s == "ready"))
                            .unwrap_or(false);
                        if is_ready {
                            h.ipc_ready = true;
                        }
                        match handle_ipc_command(&shared_loop, &h.webview, h.hwnd, &raw) {
                            IpcOutcome::Continue => {
                                if is_ready {
                                    verify_host_client_size(h);
                                }
                                if is_ready && !h.shown {
                                    diag::log("webview IPC ready received; revealing window");
                                    reveal_host(h, &shared_loop, false);
                                }
                            }
                            IpcOutcome::SwitchMode(mode) => {
                                h.page_loaded = false;
                                h.ipc_ready = false;
                                h.reload_attempted = false;
                                apply_window_mode(&shared_loop, h, mode);
                                push_json(&h.webview, &shared_loop.build_snapshot_json());
                            }
                            IpcOutcome::CloseWindow => {
                                hide_host(h, &shared_loop);
                            }
                        }
                    }
                }
                WebviewEvent::QuitApp => {
                    diag::log("main loop received QuitApp");
                    shared_loop.settings_hwnd.store(0, Ordering::Release);
                    shared_loop.settings_open.store(false, Ordering::Release);
                    drop(host.take());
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
    drop(proxy);
    diag::log("main loop exited cleanly");
}

/// Pops the next item from the Super Clipboard paste stack and pastes it into the last app.
pub fn spawn_pop_stack_and_paste(shared: Arc<SharedApp>) {
    let popped = shared.clipboard_store.lock().ok().and_then(|mut s| {
        let entry = s.pop_paste_stack();
        let _ = s.save();
        entry
    });
    if let Some(entry) = popped
        && !entry.text.is_empty()
    {
        paste_text_to_last_window(shared, entry.text);
    }
}

/// Writes `text` to clipboard (suppressing monitors), focuses the last external HWND, and sends Ctrl+V.
pub fn paste_text_to_last_window(shared: Arc<SharedApp>, text: String) {
    let _ = thread::Builder::new()
        .name("zgo-cb-paste".to_string())
        .spawn(move || {
            let now_ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            shared
                .clipboard_ignore_until_ms
                .store(now_ms + 900, Ordering::Release);
            if clipboard::write_unicode(&text).is_err() {
                return;
            }
            let target_raw = shared.last_external_hwnd.load(Ordering::Acquire);
            if target_raw != 0 {
                let target = HWND(target_raw as *mut core::ffi::c_void);
                unsafe {
                    let _ = SetForegroundWindow(target);
                }
            }
            thread::sleep(Duration::from_millis(60));
            use windows::Win32::UI::Input::KeyboardAndMouse::{
                INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP,
                SendInput, VIRTUAL_KEY, VK_LCONTROL,
            };
            let mk = |vk: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS| INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: vk,
                        dwFlags: flags,
                        dwExtraInfo: crate::state::ZGO_INJECTED_TAG,
                        ..Default::default()
                    },
                },
            };
            let inputs = [
                mk(VK_LCONTROL, KEYBD_EVENT_FLAGS(0)),
                mk(VIRTUAL_KEY(0x56), KEYBD_EVENT_FLAGS(0)), // 'V'
                mk(VIRTUAL_KEY(0x56), KEYEVENTF_KEYUP),
                mk(VK_LCONTROL, KEYEVENTF_KEYUP),
            ];
            unsafe {
                let _ = SendInput(&inputs, size_of::<INPUT>() as i32);
            }
        });
}

/// Runs `req` on the search thread. Only the newest queued query is answered.
fn queue_search(shared: &Arc<SharedApp>, req: zgo_search::SearchRequest) {
    static SEARCH_TX: OnceLock<mpsc::Sender<zgo_search::SearchRequest>> = OnceLock::new();
    let tx = SEARCH_TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<zgo_search::SearchRequest>();
        let shared = Arc::clone(shared);
        let _ = thread::Builder::new()
            .name("zgo-search".to_string())
            .spawn(move || {
                while let Ok(mut req) = rx.recv() {
                    while let Ok(newer) = rx.try_recv() {
                        req = newer;
                    }
                    let Ok(resp) = shared.search_engine.lock().map(|mut se| se.search(&req)) else {
                        break;
                    };
                    let json = serde_json::json!({ "type": "search_results", "data": resp });
                    shared.send_webview_event(WebviewEvent::PushJson(json.to_string()));
                }
            });
        tx
    });
    let _ = tx.send(req);
}

/// Restores the previous run's index so searching works before the first rescan finishes.
pub fn load_cached_search_index(shared: &SharedApp) {
    let Ok(config) = shared.search_engine.lock().map(|se| se.config.clone()) else {
        return;
    };
    let mut cached = zgo_search::SearchEngine::with_config(config);
    if cached.load_cached_index()
        && let Ok(mut se) = shared.search_engine.lock()
    {
        se.table = cached.table;
    }
}

pub fn spawn_search_reindex(shared: Arc<SharedApp>) {
    if shared
        .search_indexing
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }
    let notify_status = |s: &SharedApp, indexing: bool| {
        if s.settings_open.load(Ordering::Acquire)
            && s.window_mode.load(Ordering::Acquire) == WindowMode::Search as u8
            && let Ok(se) = s.search_engine.lock()
        {
            let json = serde_json::json!({
                "type": "search_status",
                "data": se.status(indexing),
            })
            .to_string();
            s.send_webview_event(WebviewEvent::PushJson(json));
        }
    };
    notify_status(&shared, true);
    let _ = thread::Builder::new()
        .name("zgo-search-idx".to_string())
        .spawn(move || {
            let cfg = match shared.search_engine.lock() {
                Ok(se) => se.config.clone(),
                Err(_) => {
                    shared.search_indexing.store(false, Ordering::Release);
                    return;
                }
            };
            let mut temp = zgo_search::SearchEngine::with_config(cfg);
            // The snapshot lets the scan skip files that did not change.
            temp.load_cached_index();
            let (total, contents, ms) = temp.rebuild_index();
            if let Err(err) = temp.save_cached_index() {
                diag::log(&format!("search index snapshot not saved: {err}"));
            }
            if let Ok(mut se) = shared.search_engine.lock() {
                se.table = temp.table;
                se.last_scan_ms = ms;
            }
            diag::log(&format!(
                "search index built: entries={total} contents={contents} elapsed_ms={ms}"
            ));
            shared.search_indexing.store(false, Ordering::Release);
            notify_status(&shared, false);
        });
}
