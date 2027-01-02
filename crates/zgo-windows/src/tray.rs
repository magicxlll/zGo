use std::{
    cell::RefCell,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, POINT, WPARAM},
        System::{
            DataExchange::{AddClipboardFormatListener, RemoveClipboardFormatListener},
            LibraryLoader::GetModuleHandleW,
        },
        UI::{
            Input::{
                GetRawInputData, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RID_INPUT,
                RIDEV_INPUTSINK, RIM_TYPEMOUSE, RegisterRawInputDevices,
            },
            Shell::{
                NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE,
                NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW,
            },
            WindowsAndMessaging::{
                AppendMenuW, ChangeWindowMessageFilterEx, CreatePopupMenu, CreateWindowExW,
                DefWindowProcW, DestroyMenu, DestroyWindow, GetCursorPos, GetForegroundWindow,
                GetSystemMetrics, GetWindowRect, HICON, IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW,
                MENU_ITEM_FLAGS, MF_CHECKED, MF_DEFAULT, MF_SEPARATOR, MF_STRING, MF_UNCHECKED,
                MSGFLT_ALLOW, PostMessageW, RI_MOUSE_LEFT_BUTTON_DOWN, RI_MOUSE_LEFT_BUTTON_UP,
                RI_MOUSE_MIDDLE_BUTTON_DOWN, RI_MOUSE_RIGHT_BUTTON_DOWN, RegisterClassW,
                RegisterWindowMessageW, SM_CXSMICON, SM_CYSMICON, SetForegroundWindow,
                SetMenuDefaultItem, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TrackPopupMenu,
                WM_CLIPBOARDUPDATE, WM_COMMAND, WM_CONTEXTMENU, WM_DESTROY, WM_INPUT,
                WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WNDCLASSW, WS_POPUP,
                WindowFromPoint,
            },
        },
    },
    core::PCWSTR,
};
use zgo_core::{CaseMode, InputMethod};

use crate::{
    autostart, clipboard, diag, ghost_overlay, hook, selection_icon, smart_case,
    state::{
        IDI_TRAY_E, IDI_TRAY_V, SharedApp, TRAY_CLASS_NAME, WM_APP_CHECK_UPDATE,
        WM_APP_CONVERT_CLIPBOARD, WM_APP_CYCLE_SMART_CASE, WM_APP_ELEVATED_NOTICE,
        WM_APP_OCR_TRANSLATE, WM_APP_OPEN_ADVANCED, WM_APP_OPEN_SEARCH, WM_APP_OPEN_SETTINGS,
        WM_APP_OPEN_TRANSLATE, WM_APP_PING, WM_APP_QUIT, WM_APP_REFRESH_TRAY,
        WM_APP_SYNC_CLIPBOARD_LISTENER, WM_APP_TRANSLATE_SELECTION, WM_APP_TRAY_CALLBACK,
        WM_THREAD_QUIT, WM_THREAD_REINSTALL_HOOK, WebviewEvent, WindowMode, ZGO_PING_ACK,
        input_method_label, to_wide_null,
    },
    translate_overlay,
    translate_service::{self, TranslateJob},
    updater,
};

const TRAY_ICON_ID: u32 = 1;

const IDM_TOGGLE_ENABLED: usize = 1001;
const IDM_METHOD_TELEX: usize = 1010;
const IDM_METHOD_VNI: usize = 1011;
const IDM_METHOD_SIMPLE_TELEX: usize = 1012;
const IDM_METHOD_TELEX_W: usize = 1013;
const IDM_METHOD_VIQR: usize = 1014;
const IDM_CONVERT_CLIPBOARD: usize = 1020;
const IDM_TRANSLATE_SELECTION: usize = 1026;
const IDM_TRANSLATE_OCR: usize = 1027;
const IDM_TOGGLE_AUTO_CLIPBOARD: usize = 1028;
const IDM_OPEN_TRANSLATE: usize = 1029;
const IDM_OPEN_SEARCH: usize = 1030;
const IDM_OPEN_CAPTURE: usize = 1031;
const IDM_OPEN_CLIPBOARD: usize = 1032;
const IDM_OPEN_SCANNER: usize = 1033;
const IDM_OPEN_COMPACT: usize = 1021;
const IDM_OPEN_ADVANCED: usize = 1022;
const IDM_REINSTALL_HOOK: usize = 1023;
const IDM_CHECK_UPDATE: usize = 1024;
const IDM_TOGGLE_AUTOSTART: usize = 1025;
#[cfg(feature = "trace")]
const IDM_TOGGLE_TRACE: usize = 1040;
const IDM_QUIT: usize = 1099;

static SHARED: OnceLock<Arc<SharedApp>> = OnceLock::new();
static TASKBAR_CREATED_MSG: OnceLock<u32> = OnceLock::new();

thread_local! {
    static TRAY_ICONS: RefCell<(HICON, HICON)> = const { RefCell::new((HICON(std::ptr::null_mut()), HICON(std::ptr::null_mut()))) };
}

fn load_small_icon(resource_id: u16) -> HICON {
    let hmod = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
    let cx = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16);
    let cy = unsafe { GetSystemMetrics(SM_CYSMICON) }.max(16);
    let handle = unsafe {
        LoadImageW(
            hmod,
            PCWSTR(resource_id as usize as *const u16),
            IMAGE_ICON,
            cx,
            cy,
            LR_DEFAULTCOLOR,
        )
    };
    match handle {
        Ok(h) => HICON(h.0),
        Err(_) => HICON(std::ptr::null_mut()),
    }
}

fn copy_wide_fixed(dst: &mut [u16], text: &str) {
    dst.fill(0);
    for (i, unit) in text.encode_utf16().enumerate() {
        if i + 1 >= dst.len() {
            break;
        }
        dst[i] = unit;
    }
}

fn build_nid(hwnd: HWND, shared: &SharedApp) -> NOTIFYICONDATAW {
    let enabled = shared.vn_enabled.load(Ordering::Acquire);
    let method = match shared.engine.lock() {
        Ok(state) => state.config.input_method,
        Err(_) => InputMethod::Telex,
    };
    let hicon = TRAY_ICONS.with(|cell| {
        let (v, e) = *cell.borrow();
        if enabled { v } else { e }
    });

    let tip = if enabled {
        format!("zGo — Tiếng Việt ({})", input_method_label(method))
    } else {
        "zGo — Tiếng Anh".to_string()
    };

    #[cfg(feature = "trace")]
    let (hicon, tip) = if crate::trace::is_on() {
        use windows::Win32::UI::WindowsAndMessaging::{IDI_ERROR, LoadIconW};
        let red = unsafe { LoadIconW(None, IDI_ERROR) }.unwrap_or(hicon);
        (red, format!("{tip} — ĐANG GHI CHẨN ĐOÁN"))
    } else {
        (hicon, tip)
    };

    let mut nid = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ICON_ID,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_APP_TRAY_CALLBACK,
        hIcon: hicon,
        ..Default::default()
    };
    copy_wide_fixed(&mut nid.szTip, &tip);
    nid
}

fn add_tray_icon(hwnd: HWND, shared: &SharedApp) {
    let nid = build_nid(hwnd, shared);
    let ok = unsafe { Shell_NotifyIconW(NIM_ADD, &nid) }.as_bool();
    if ok {
        diag::log("tray icon added");
        return;
    }
    diag::log("Shell_NotifyIconW(NIM_ADD) returned FALSE; retrying once in 200ms");
    std::thread::sleep(std::time::Duration::from_millis(200));
    let retry_ok = unsafe { Shell_NotifyIconW(NIM_ADD, &nid) }.as_bool();
    diag::log(&format!("tray icon retry result={retry_ok}"));
}

fn update_tray_icon(hwnd: HWND, shared: &SharedApp) {
    let nid = build_nid(hwnd, shared);
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
    }
}

fn remove_tray_icon(hwnd: HWND) {
    let nid = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ICON_ID,
        ..Default::default()
    };
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

fn show_balloon(hwnd: HWND, shared: &SharedApp, title: &str, body: &str) {
    let mut nid = build_nid(hwnd, shared);
    nid.uFlags |= NIF_INFO;
    nid.dwInfoFlags = NIIF_INFO;
    copy_wide_fixed(&mut nid.szInfoTitle, title);
    copy_wide_fixed(&mut nid.szInfo, body);
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
    }
}

fn show_context_menu(hwnd: HWND, shared: &Arc<SharedApp>) {
    let Ok(hmenu) = (unsafe { CreatePopupMenu() }) else {
        return;
    };

    let enabled = shared.vn_enabled.load(Ordering::Acquire);
    let method = match shared.engine.lock() {
        Ok(state) => state.config.input_method,
        Err(_) => InputMethod::Telex,
    };
    let auto_enabled = autostart::is_enabled();

    let toggle_label = if enabled {
        "Tiếng Việt (V) — Chuyển sang Tiếng Anh"
    } else {
        "Tiếng Anh (E) — Chuyển sang Tiếng Việt"
    };
    let append = |id: usize, text: &str, flags: MENU_ITEM_FLAGS| {
        let wide = to_wide_null(text);
        unsafe {
            let _ = AppendMenuW(hmenu, flags, id, PCWSTR(wide.as_ptr()));
        }
    };
    let sep = || unsafe {
        let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null());
    };
    let check_flag = |cond: bool| {
        if cond {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING | MF_UNCHECKED
        }
    };

    append(IDM_TOGGLE_ENABLED, toggle_label, MF_STRING);
    sep();
    append(
        IDM_METHOD_TELEX,
        "Telex",
        check_flag(method == InputMethod::Telex),
    );
    append(
        IDM_METHOD_VNI,
        "VNI",
        check_flag(method == InputMethod::Vni),
    );
    append(
        IDM_METHOD_SIMPLE_TELEX,
        "Simple Telex",
        check_flag(method == InputMethod::SimpleTelex),
    );
    append(
        IDM_METHOD_TELEX_W,
        "Telex W",
        check_flag(method == InputMethod::TelexW),
    );
    append(
        IDM_METHOD_VIQR,
        "VIQR",
        check_flag(method == InputMethod::Viqr),
    );
    sep();
    let auto_clip = shared
        .translate_config
        .lock()
        .map(|c| c.auto_clipboard)
        .unwrap_or(false);
    append(
        IDM_TRANSLATE_SELECTION,
        "Dịch vùng chọn (Ctrl+Shift+D)",
        MF_STRING,
    );
    append(
        IDM_TRANSLATE_OCR,
        "Dịch vùng màn hình OCR (Ctrl+Shift+O)",
        MF_STRING,
    );
    append(
        IDM_TOGGLE_AUTO_CLIPBOARD,
        "Tự động dịch Clipboard",
        check_flag(auto_clip),
    );
    append(IDM_OPEN_TRANSLATE, "Bảng dịch văn bản...", MF_STRING);
    append(
        IDM_OPEN_SEARCH,
        "Tìm kiếm tệp & nội dung (Alt+Shift+Space)...",
        MF_STRING,
    );
    append(
        IDM_OPEN_CAPTURE,
        "Chụp & Quay màn hình (Alt+Shift+C)...",
        MF_STRING,
    );
    append(
        IDM_OPEN_CLIPBOARD,
        "Siêu Clipboard (Ctrl+Shift+V)...",
        MF_STRING,
    );
    append(
        IDM_OPEN_SCANNER,
        "Tài liệu & OCR (Alt+Shift+S)...",
        MF_STRING,
    );
    sep();
    append(
        IDM_CONVERT_CLIPBOARD,
        "Chuyển mã Clipboard sang Unicode",
        MF_STRING,
    );
    append(
        IDM_OPEN_COMPACT,
        "Thiết lập nhanh...",
        MF_STRING | MF_DEFAULT,
    );
    append(IDM_OPEN_ADVANCED, "Thiết lập chuyên sâu...", MF_STRING);
    append(IDM_REINSTALL_HOOK, "Làm mới bộ bắt phím", MF_STRING);
    append(IDM_CHECK_UPDATE, "Kiểm tra cập nhật", MF_STRING);
    append(
        IDM_TOGGLE_AUTOSTART,
        "Khởi động cùng Windows",
        check_flag(auto_enabled),
    );
    #[cfg(feature = "trace")]
    append(
        IDM_TOGGLE_TRACE,
        "Ghi chẩn đoán gõ phím (tự tắt sau 30 phút)",
        check_flag(crate::trace::is_on()),
    );
    sep();
    append(IDM_QUIT, "Thoát", MF_STRING);

    unsafe {
        let _ = SetMenuDefaultItem(hmenu, IDM_OPEN_COMPACT as u32, 0);
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            hmenu,
            TPM_LEFTALIGN | TPM_BOTTOMALIGN,
            pt.x,
            pt.y,
            0,
            hwnd,
            None,
        );
        let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(hmenu);
        let _ = cmd;
    }
}

fn toggle_vietnamese_state(shared: &Arc<SharedApp>) {
    let next = !shared.vn_enabled.load(Ordering::Acquire);
    shared.vn_enabled.store(next, Ordering::Release);
    shared.clear_active_ghost();
    ghost_overlay::hide();
    if let Ok(mut session) = shared.session.lock() {
        session.set_enabled(next);
        session.reset();
    }
    let mut cfg_to_save = None;
    if let Ok(mut state) = shared.engine.lock() {
        state.config.enabled = next;
        let app_name = state.active_app.name.clone();
        if state.config.smart_switch && !app_name.is_empty() && !state.active_app.excluded {
            state.config.app_lang_memory.insert(app_name, next);
            cfg_to_save = Some(state.config.clone());
        }
    }
    if let Some(cfg) = cfg_to_save {
        shared.save_config_async(cfg);
    }
    shared.notify_state_changed();
}

fn spawn_clipboard_history_capture(shared: Arc<SharedApp>) {
    let _ = std::thread::Builder::new()
        .name("zgo-cb-cap".to_string())
        .spawn(move || {
            let now_ms = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            if now_ms < shared.clipboard_ignore_until_ms.load(Ordering::Acquire) {
                return;
            }
            if shared.active_excluded.load(Ordering::Acquire)
                || shared.is_field_protected.load(Ordering::Acquire)
            {
                return;
            }
            let private_mode = shared
                .engine
                .lock()
                .map(|st| st.config.private_mode)
                .unwrap_or(false);
            if private_mode || clipboard::is_marked_private() {
                return;
            }
            let source_app = shared
                .engine
                .lock()
                .map(|st| st.active_app.name.clone())
                .unwrap_or_default();

            let mut recorded = false;
            if let Ok(text) = clipboard::read_unicode() {
                if !text.trim().is_empty()
                    && let Ok(mut store) = shared.clipboard_store.lock()
                    && store.record_text(&text, &source_app, now_ms).is_some()
                {
                    let _ = store.save();
                    recorded = true;
                }
            } else if let Ok(Some((png, w, h))) = clipboard::read_image_png()
                && let Ok(mut store) = shared.clipboard_store.lock()
                && store
                    .record_image_png(&png, w, h, &source_app, now_ms)
                    .is_some()
            {
                let _ = store.save();
                recorded = true;
            }

            if recorded
                && shared.settings_open.load(Ordering::Acquire)
                && shared.window_mode.load(Ordering::Acquire) == WindowMode::Clipboard as u8
                && let Ok(store) = shared.clipboard_store.lock()
            {
                let resp = store.query(&zgo_clipboard::ClipboardQuery::default());
                let payload = serde_json::json!({
                    "type": "clipboard_results",
                    "data": resp,
                })
                .to_string();
                shared.send_webview_event(WebviewEvent::PushJson(payload));
            }
        });
}

fn handle_menu_command(hwnd: HWND, shared: &Arc<SharedApp>, id: usize) {
    match id {
        IDM_TOGGLE_ENABLED => {
            toggle_vietnamese_state(shared);
        }
        IDM_METHOD_TELEX
        | IDM_METHOD_VNI
        | IDM_METHOD_SIMPLE_TELEX
        | IDM_METHOD_TELEX_W
        | IDM_METHOD_VIQR => {
            let method = match id {
                IDM_METHOD_TELEX => InputMethod::Telex,
                IDM_METHOD_VNI => InputMethod::Vni,
                IDM_METHOD_SIMPLE_TELEX => InputMethod::SimpleTelex,
                IDM_METHOD_TELEX_W => InputMethod::TelexW,
                _ => InputMethod::Viqr,
            };
            let cfg_to_save = if let Ok(mut state) = shared.engine.lock() {
                state.config.input_method = method;
                let mut cfg = state.config.clone();
                cfg.enabled = shared.vn_enabled.load(Ordering::Acquire);
                Some(cfg)
            } else {
                None
            };
            if let Some(cfg) = cfg_to_save {
                if let Ok(mut session) = shared.session.lock() {
                    session.apply_config(&cfg);
                }
                shared.save_config_async(cfg);
            }
            shared.notify_state_changed();
        }
        IDM_CONVERT_CLIPBOARD => {
            run_quick_clipboard_convert(hwnd, shared);
        }
        IDM_TRANSLATE_SELECTION => {
            translate_service::enqueue(TranslateJob::Selection);
        }
        IDM_TRANSLATE_OCR => {
            translate_service::enqueue(TranslateJob::OcrRegion);
        }
        IDM_TOGGLE_AUTO_CLIPBOARD => {
            let auto_tr = if let Ok(mut cfg) = shared.translate_config.lock() {
                cfg.auto_clipboard = !cfg.auto_clipboard;
                let _ = cfg.save();
                cfg.auto_clipboard
            } else {
                false
            };
            let need_listener = auto_tr || shared.clipboard_history_enabled.load(Ordering::Acquire);
            sync_clipboard_listener(hwnd, need_listener);
            shared.notify_state_changed();
        }
        IDM_OPEN_COMPACT => {
            shared.send_webview_event(WebviewEvent::Open(WindowMode::Compact));
        }
        IDM_OPEN_ADVANCED => {
            shared.send_webview_event(WebviewEvent::Open(WindowMode::Advanced));
        }
        IDM_OPEN_TRANSLATE => {
            shared.send_webview_event(WebviewEvent::OpenTranslate);
        }
        IDM_OPEN_SEARCH => {
            shared.send_webview_event(WebviewEvent::OpenSearch);
        }
        IDM_OPEN_CAPTURE => {
            shared.send_webview_event(WebviewEvent::OpenCapture);
        }
        IDM_OPEN_CLIPBOARD => {
            shared.send_webview_event(WebviewEvent::OpenClipboard);
        }
        IDM_OPEN_SCANNER => {
            shared.send_webview_event(WebviewEvent::OpenScanner);
        }
        IDM_REINSTALL_HOOK => {
            shared.post_hook_thread(WM_THREAD_REINSTALL_HOOK);
            show_balloon(hwnd, shared, "zGo", "Đã gửi yêu cầu làm mới bộ bắt phím.");
        }
        IDM_CHECK_UPDATE => {
            updater::spawn_check_update(Arc::clone(shared));
            shared.send_webview_event(WebviewEvent::Open(WindowMode::Advanced));
        }
        IDM_TOGGLE_AUTOSTART => {
            let next = !autostart::is_enabled();
            if let Err(err) = autostart::set_enabled(next) {
                shared.set_last_error(Some(err.clone()));
                show_balloon(hwnd, shared, "zGo", &err);
                return;
            }
            let cfg_to_save = if let Ok(mut state) = shared.engine.lock() {
                state.config.launch_at_login = next;
                Some(state.config.clone())
            } else {
                None
            };
            if let Some(cfg) = cfg_to_save {
                shared.save_config_async(cfg);
            }
            shared.notify_state_changed();
        }
        #[cfg(feature = "trace")]
        IDM_TOGGLE_TRACE => {
            crate::trace::set_on(!crate::trace::is_on());
            shared.notify_state_changed();
        }
        IDM_QUIT => unsafe {
            let _ = PostMessageW(hwnd, WM_APP_QUIT, WPARAM(0), LPARAM(0));
        },
        _ => {}
    }
}

fn sync_clipboard_listener(hwnd: HWND, enable: bool) {
    unsafe {
        if enable {
            let _ = AddClipboardFormatListener(hwnd);
        } else {
            let _ = RemoveClipboardFormatListener(hwnd);
        }
    }
}

fn run_quick_clipboard_convert(hwnd: HWND, shared: &SharedApp) {
    match clipboard::convert_clipboard_now("TCVN3 (ABC)", "Unicode", CaseMode::Keep, false) {
        Ok(msg) => show_balloon(hwnd, shared, "zGo — Chuyển mã Clipboard", &msg),
        Err(err) => show_balloon(hwnd, shared, "zGo — Chuyển mã Clipboard", &err),
    }
}

extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    let handled = std::panic::catch_unwind(|| {
        let shared = SHARED.get()?;

        if let Some(&tb_msg) = TASKBAR_CREATED_MSG.get()
            && tb_msg != 0
            && msg == tb_msg
        {
            add_tray_icon(hwnd, shared);
            return Some(windows::Win32::Foundation::LRESULT(0));
        }

        match msg {
            WM_INPUT => {
                let mut raw: RAWINPUT = unsafe { std::mem::zeroed() };
                let mut size = size_of::<RAWINPUT>() as u32;
                let header_size = size_of::<RAWINPUTHEADER>() as u32;
                let copied = unsafe {
                    GetRawInputData(
                        HRAWINPUT(l_param.0 as *mut core::ffi::c_void),
                        RID_INPUT,
                        Some((&raw mut raw).cast()),
                        &mut size,
                        header_size,
                    )
                };
                if copied != u32::MAX && copied > 0 && raw.header.dwType == RIM_TYPEMOUSE.0 {
                    static LMB_DOWN: AtomicBool = AtomicBool::new(false);
                    static DRAG_DX: AtomicI32 = AtomicI32::new(0);
                    static DRAG_DY: AtomicI32 = AtomicI32::new(0);
                    static LAST_LMB_MS: AtomicU64 = AtomicU64::new(0);
                    static DOWN_X: AtomicI32 = AtomicI32::new(0);
                    static DOWN_Y: AtomicI32 = AtomicI32::new(0);
                    static DOWN_FG_HWND: AtomicIsize = AtomicIsize::new(0);
                    static DOWN_FG_L: AtomicI32 = AtomicI32::new(0);
                    static DOWN_FG_T: AtomicI32 = AtomicI32::new(0);
                    static DOWN_FG_R: AtomicI32 = AtomicI32::new(0);
                    static DOWN_FG_B: AtomicI32 = AtomicI32::new(0);
                    static WAS_DBLCLK: AtomicBool = AtomicBool::new(false);
                    const RI_MOUSE_WHEEL_FLAG: u16 = 0x0400;

                    let flags = unsafe { raw.data.mouse.Anonymous.Anonymous.usButtonFlags };
                    let now = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map(|d| d.as_millis() as u64)
                        .unwrap_or(0);

                    let mut cur_pt = windows::Win32::Foundation::POINT::default();
                    let _ = unsafe { GetCursorPos(&mut cur_pt) };
                    let over_sel_icon =
                        selection_icon::is_icon_hwnd(unsafe { WindowFromPoint(cur_pt) });

                    if (flags & RI_MOUSE_WHEEL_FLAG) != 0 {
                        selection_icon::hide();
                    }

                    if (flags & (RI_MOUSE_LEFT_BUTTON_DOWN as u16)) != 0 {
                        if !over_sel_icon {
                            selection_icon::hide();
                            LMB_DOWN.store(true, Ordering::Relaxed);
                            DRAG_DX.store(0, Ordering::Relaxed);
                            DRAG_DY.store(0, Ordering::Relaxed);
                            DOWN_X.store(cur_pt.x, Ordering::Relaxed);
                            DOWN_Y.store(cur_pt.y, Ordering::Relaxed);
                            let fg = unsafe { GetForegroundWindow() };
                            DOWN_FG_HWND.store(fg.0 as isize, Ordering::Relaxed);
                            let mut rc = windows::Win32::Foundation::RECT::default();
                            if !fg.0.is_null() && unsafe { GetWindowRect(fg, &mut rc) }.is_ok() {
                                DOWN_FG_L.store(rc.left, Ordering::Relaxed);
                                DOWN_FG_T.store(rc.top, Ordering::Relaxed);
                                DOWN_FG_R.store(rc.right, Ordering::Relaxed);
                                DOWN_FG_B.store(rc.bottom, Ordering::Relaxed);
                            }
                            let prev = LAST_LMB_MS.swap(now, Ordering::Relaxed);
                            if prev > 0 && now.saturating_sub(prev) < 500 {
                                shared.maybe_has_selection.store(true, Ordering::Relaxed);
                                WAS_DBLCLK.store(true, Ordering::Relaxed);
                            } else {
                                shared.maybe_has_selection.store(false, Ordering::Relaxed);
                                WAS_DBLCLK.store(false, Ordering::Relaxed);
                                smart_case::reset_cycle_state();
                            }
                        }
                    } else if (flags & (RI_MOUSE_LEFT_BUTTON_UP as u16)) != 0 {
                        let was_down = LMB_DOWN.swap(false, Ordering::Relaxed);
                        let was_dbl = WAS_DBLCLK.swap(false, Ordering::Relaxed);
                        if was_down && !over_sel_icon {
                            let down_pt = windows::Win32::Foundation::POINT {
                                x: DOWN_X.load(Ordering::Relaxed),
                                y: DOWN_Y.load(Ordering::Relaxed),
                            };
                            let dist_x = (cur_pt.x - down_pt.x).abs();
                            let dist_y = (cur_pt.y - down_pt.y).abs();
                            let raw_dx = DRAG_DX.load(Ordering::Relaxed).abs();
                            let raw_dy = DRAG_DY.load(Ordering::Relaxed).abs();
                            let dragged =
                                dist_x >= 12 || dist_y >= 12 || raw_dx >= 12 || raw_dy >= 12;
                            if (dragged || was_dbl)
                                && shared.tr_selection_icon.load(Ordering::Relaxed)
                                && !shared.is_field_protected.load(Ordering::Relaxed)
                            {
                                let fg = unsafe { GetForegroundWindow() };
                                let fg_raw = fg.0 as isize;
                                let down_fg = DOWN_FG_HWND.load(Ordering::Relaxed);
                                let mut rc = windows::Win32::Foundation::RECT::default();
                                let win_unchanged = fg_raw != 0
                                    && fg_raw == down_fg
                                    && unsafe { GetWindowRect(fg, &mut rc) }.is_ok()
                                    && rc.left == DOWN_FG_L.load(Ordering::Relaxed)
                                    && rc.top == DOWN_FG_T.load(Ordering::Relaxed)
                                    && rc.right == DOWN_FG_R.load(Ordering::Relaxed)
                                    && rc.bottom == DOWN_FG_B.load(Ordering::Relaxed);
                                if win_unchanged {
                                    selection_icon::notify_selection_candidate(
                                        fg_raw,
                                        down_pt,
                                        cur_pt,
                                        shared.dark_mode_active.load(Ordering::Relaxed),
                                    );
                                }
                            }
                        }
                    } else if LMB_DOWN.load(Ordering::Relaxed) {
                        // SAFETY: `raw.header.dwType == RIM_TYPEMOUSE.0` verified above.
                        let (last_x, last_y) =
                            unsafe { (raw.data.mouse.lLastX, raw.data.mouse.lLastY) };
                        let dx = DRAG_DX.fetch_add(last_x, Ordering::Relaxed) + last_x;
                        let dy = DRAG_DY.fetch_add(last_y, Ordering::Relaxed) + last_y;
                        if dx.abs() >= 5 || dy.abs() >= 5 {
                            shared.maybe_has_selection.store(true, Ordering::Relaxed);
                        }
                    }

                    let btn_down_mask = (RI_MOUSE_LEFT_BUTTON_DOWN
                        | RI_MOUSE_RIGHT_BUTTON_DOWN
                        | RI_MOUSE_MIDDLE_BUTTON_DOWN)
                        as u16;
                    if (flags & (RI_MOUSE_RIGHT_BUTTON_DOWN | RI_MOUSE_MIDDLE_BUTTON_DOWN) as u16)
                        != 0
                    {
                        selection_icon::hide();
                        shared.maybe_has_selection.store(false, Ordering::Relaxed);
                        smart_case::reset_cycle_state();
                    }
                    if (flags & btn_down_mask) != 0 && !over_sel_icon {
                        hook::on_global_mouse_click(shared);
                    }
                }
                // Fall through to DefWindowProcW so Windows performs required WM_INPUT cleanup.
                None
            }
            WM_APP_TRAY_CALLBACK => {
                static SUPPRESS_NEXT_LBUTTONUP: AtomicBool = AtomicBool::new(false);
                static LAST_CLICK_TOGGLED_MS: AtomicU64 = AtomicU64::new(0);
                let event = (l_param.0 & 0xFFFF) as u32;
                let click_toggle = shared.tray_click_toggle.load(Ordering::Acquire);
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0);
                match event {
                    WM_LBUTTONUP => {
                        if click_toggle {
                            if SUPPRESS_NEXT_LBUTTONUP.swap(false, Ordering::AcqRel) {
                                // Ignore trailing button-up belonging to a double-click gesture.
                            } else {
                                toggle_vietnamese_state(shared);
                                LAST_CLICK_TOGGLED_MS.store(now, Ordering::Release);
                            }
                        } else {
                            shared.send_webview_event(WebviewEvent::Open(WindowMode::Compact));
                        }
                    }
                    WM_LBUTTONDBLCLK => {
                        if click_toggle {
                            let prev = LAST_CLICK_TOGGLED_MS.swap(0, Ordering::AcqRel);
                            if prev > 0 && now.saturating_sub(prev) <= 600 {
                                // Revert the single-click toggle so double-clicking preserves mode.
                                toggle_vietnamese_state(shared);
                            }
                            SUPPRESS_NEXT_LBUTTONUP.store(true, Ordering::Release);
                        }
                        shared.send_webview_event(WebviewEvent::Open(WindowMode::Compact));
                    }
                    WM_RBUTTONUP | WM_CONTEXTMENU => {
                        show_context_menu(hwnd, shared);
                    }
                    _ => {}
                }
                Some(windows::Win32::Foundation::LRESULT(0))
            }
            WM_APP_PING => Some(windows::Win32::Foundation::LRESULT(ZGO_PING_ACK)),
            WM_APP_OPEN_SETTINGS => {
                shared.send_webview_event(WebviewEvent::Open(WindowMode::Compact));
                Some(windows::Win32::Foundation::LRESULT(0))
            }
            WM_APP_OPEN_ADVANCED => {
                shared.send_webview_event(WebviewEvent::Open(WindowMode::Advanced));
                Some(windows::Win32::Foundation::LRESULT(0))
            }
            WM_APP_CHECK_UPDATE => {
                updater::spawn_check_update(Arc::clone(shared));
                Some(windows::Win32::Foundation::LRESULT(0))
            }
            WM_APP_REFRESH_TRAY => {
                update_tray_icon(hwnd, shared);
                if shared.settings_open.load(Ordering::Acquire) {
                    shared.send_webview_event(WebviewEvent::PushSnapshot);
                }
                Some(windows::Win32::Foundation::LRESULT(0))
            }
            WM_APP_ELEVATED_NOTICE => {
                show_balloon(
                    hwnd,
                    shared,
                    "zGo",
                    "Cửa sổ này chạy quyền quản trị nên Windows không cho zGo nhận phím. \
                     Hãy chạy zGo bằng quyền quản trị nếu cần gõ tiếng Việt ở đây.",
                );
                Some(windows::Win32::Foundation::LRESULT(0))
            }
            WM_APP_CONVERT_CLIPBOARD => {
                run_quick_clipboard_convert(hwnd, shared);
                Some(windows::Win32::Foundation::LRESULT(0))
            }
            WM_APP_CYCLE_SMART_CASE => {
                smart_case::spawn_cycle_smart_case(Arc::clone(shared));
                Some(windows::Win32::Foundation::LRESULT(0))
            }
            WM_APP_TRANSLATE_SELECTION => {
                translate_service::enqueue(TranslateJob::Selection);
                Some(windows::Win32::Foundation::LRESULT(0))
            }
            WM_APP_OCR_TRANSLATE => {
                translate_service::enqueue(TranslateJob::OcrRegion);
                Some(windows::Win32::Foundation::LRESULT(0))
            }
            WM_APP_OPEN_TRANSLATE => {
                shared.send_webview_event(WebviewEvent::OpenTranslate);
                Some(windows::Win32::Foundation::LRESULT(0))
            }
            WM_APP_OPEN_SEARCH => {
                shared.send_webview_event(WebviewEvent::OpenSearch);
                Some(windows::Win32::Foundation::LRESULT(0))
            }
            crate::state::WM_APP_OPEN_CAPTURE => {
                shared.send_webview_event(WebviewEvent::OpenCapture);
                Some(windows::Win32::Foundation::LRESULT(0))
            }
            crate::state::WM_APP_OPEN_CLIPBOARD => {
                shared.send_webview_event(WebviewEvent::OpenClipboard);
                Some(windows::Win32::Foundation::LRESULT(0))
            }
            crate::state::WM_APP_OPEN_SCANNER => {
                shared.send_webview_event(WebviewEvent::OpenScanner);
                Some(windows::Win32::Foundation::LRESULT(0))
            }
            crate::state::WM_APP_CAPTURE_REGION => {
                crate::capture::spawn_capture_region(Arc::clone(shared));
                Some(windows::Win32::Foundation::LRESULT(0))
            }
            crate::state::WM_APP_CAPTURE_FULLSCREEN => {
                crate::capture::spawn_capture_fullscreen(Arc::clone(shared));
                Some(windows::Win32::Foundation::LRESULT(0))
            }
            crate::state::WM_APP_CAPTURE_RECORD_TOGGLE => {
                if crate::capture::is_recording() {
                    crate::capture::stop_recording(Arc::clone(shared));
                } else {
                    shared.send_webview_event(WebviewEvent::OpenCapture);
                    crate::capture::start_recording(Arc::clone(shared), false, false);
                }
                Some(windows::Win32::Foundation::LRESULT(0))
            }
            crate::state::WM_APP_PASTE_STACK_NEXT => {
                crate::webview::spawn_pop_stack_and_paste(Arc::clone(shared));
                Some(windows::Win32::Foundation::LRESULT(0))
            }
            WM_APP_SYNC_CLIPBOARD_LISTENER => {
                let auto_tr = shared
                    .translate_config
                    .lock()
                    .map(|c| c.auto_clipboard)
                    .unwrap_or(false);
                let enable = auto_tr || shared.clipboard_history_enabled.load(Ordering::Acquire);
                sync_clipboard_listener(hwnd, enable);
                Some(windows::Win32::Foundation::LRESULT(0))
            }
            WM_CLIPBOARDUPDATE => {
                if shared.clipboard_history_enabled.load(Ordering::Acquire) {
                    spawn_clipboard_history_capture(Arc::clone(shared));
                }
                let auto_tr = shared
                    .translate_config
                    .lock()
                    .map(|c| c.auto_clipboard)
                    .unwrap_or(false);
                if auto_tr {
                    translate_service::enqueue(TranslateJob::Clipboard { auto_monitor: true });
                }
                Some(windows::Win32::Foundation::LRESULT(0))
            }
            WM_COMMAND => {
                let id = w_param.0 & 0xFFFF;
                handle_menu_command(hwnd, shared, id);
                Some(windows::Win32::Foundation::LRESULT(0))
            }
            WM_APP_QUIT => {
                shared.app_quitting.store(true, Ordering::Release);
                sync_clipboard_listener(hwnd, false);
                ghost_overlay::quit();
                translate_overlay::quit();
                remove_tray_icon(hwnd);
                shared.post_hook_thread(WM_THREAD_QUIT);
                shared.post_focus_thread(WM_THREAD_QUIT);
                shared.send_webview_event(WebviewEvent::QuitApp);
                Some(windows::Win32::Foundation::LRESULT(0))
            }
            WM_DESTROY => {
                remove_tray_icon(hwnd);
                Some(windows::Win32::Foundation::LRESULT(0))
            }
            _ => None,
        }
    });

    if let Ok(Some(res)) = handled {
        return res;
    }
    unsafe { DefWindowProcW(hwnd, msg, w_param, l_param) }
}

pub struct TrayHost {
    hwnd: HWND,
    shared: Arc<SharedApp>,
}

impl Drop for TrayHost {
    fn drop(&mut self) {
        sync_clipboard_listener(self.hwnd, false);
        remove_tray_icon(self.hwnd);
        clipboard::set_owner_hwnd(0);
        self.shared.tray_hwnd.store(0, Ordering::Release);
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

pub fn create_tray_host(shared: Arc<SharedApp>) -> Option<TrayHost> {
    let _ = SHARED.set(Arc::clone(&shared));

    let tb_name = to_wide_null("TaskbarCreated");
    let tb_msg = unsafe { RegisterWindowMessageW(PCWSTR(tb_name.as_ptr())) };
    let _ = TASKBAR_CREATED_MSG.set(tb_msg);

    let hinstance = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
    let class_name = to_wide_null(TRAY_CLASS_NAME);
    let wc = WNDCLASSW {
        lpfnWndProc: Some(tray_wnd_proc),
        hInstance: hinstance.into(),
        lpszClassName: PCWSTR(class_name.as_ptr()),
        ..Default::default()
    };
    unsafe {
        let _ = RegisterClassW(&wc);
    }

    let hwnd = match unsafe {
        CreateWindowExW(
            Default::default(),
            PCWSTR(class_name.as_ptr()),
            PCWSTR(class_name.as_ptr()),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            hinstance,
            None,
        )
    } {
        Ok(h) => h,
        Err(err) => {
            diag::log(&format!("tray CreateWindowExW failed: {err}"));
            diag::show_error_dialog(
                "zGo — Lỗi khởi tạo cửa sổ hệ thống",
                &format!(
                    "Không thể tạo cửa sổ quản lý khay hệ thống.\n\nChi tiết: {err}\nNhật ký: {}",
                    diag::log_path().display()
                ),
            );
            return None;
        }
    };

    for msg in [
        WM_APP_PING,
        WM_APP_OPEN_SETTINGS,
        WM_APP_OPEN_ADVANCED,
        WM_APP_QUIT,
    ] {
        unsafe {
            let _ = ChangeWindowMessageFilterEx(hwnd, msg, MSGFLT_ALLOW, None);
        }
    }

    let mouse_rid = [RAWINPUTDEVICE {
        usUsagePage: 0x01,
        usUsage: 0x02,
        dwFlags: RIDEV_INPUTSINK,
        hwndTarget: hwnd,
    }];
    match unsafe { RegisterRawInputDevices(&mouse_rid, size_of::<RAWINPUTDEVICE>() as u32) } {
        Ok(()) => diag::log("raw input mouse listener registered (non-blocking)"),
        Err(err) => diag::log(&format!("RegisterRawInputDevices(mouse) failed: {err}")),
    }

    clipboard::set_owner_hwnd(hwnd.0 as isize);
    shared.tray_hwnd.store(hwnd.0 as isize, Ordering::Release);
    diag::log(&format!("tray window created hwnd=0x{:x}", hwnd.0 as usize));

    let icon_v = load_small_icon(IDI_TRAY_V);
    let icon_e = load_small_icon(IDI_TRAY_E);
    TRAY_ICONS.with(|cell| {
        *cell.borrow_mut() = (icon_v, icon_e);
    });

    add_tray_icon(hwnd, &shared);

    let auto_clip = shared
        .translate_config
        .lock()
        .map(|c| c.auto_clipboard)
        .unwrap_or(false);
    if auto_clip || shared.clipboard_history_enabled.load(Ordering::Acquire) {
        sync_clipboard_listener(hwnd, true);
    }

    Some(TrayHost { hwnd, shared })
}
