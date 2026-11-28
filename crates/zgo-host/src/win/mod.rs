//! Windows runtime orchestrator for `zgo-host.exe`.

mod dpapi;
mod focus_watcher;
mod icon;
mod ipc_server;
mod overlay;
mod settings_ui;
mod tray;
mod tsf_setup;
mod uia_capture;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, FindWindowW, GetMessageW, PostMessageW,
    PostQuitMessage, RegisterClassW, TranslateMessage, HWND_MESSAGE, MSG, WM_COMMAND, WM_DESTROY,
    WNDCLASSW,
};
use zgo_core::InputMethod;
use zgo_tsf::ipc::IpcCommand;

use crate::config::HostConfig;
use crate::daemon::{DaemonEvent, HostDaemon, ShmPublisher};
use crate::overlay_model::OverlayState;
use crate::vault::KeyVault;

use dpapi::DpapiCrypto;
use focus_watcher::ForegroundFocusWatcher;
use ipc_server::{run_pipe_server_loop, WinShmPublisher};
use overlay::{primary_work_area, FloatingOverlay};
use settings_ui::{close_settings_window, show_settings_window};
use tray::{
    TrayIcon, CMD_ACTIVATE_TSF, CMD_EXIT, CMD_OPEN_SETTINGS, CMD_SWITCH_METHOD,
    CMD_TOGGLE_SMARTSWITCH, CMD_TOGGLE_VN, CMD_TRANSLATE_NOW, WM_TRAY_CALLBACK,
};
use tsf_setup::{activate_zgo_profile_now, install_user_tips};
use uia_capture::WinCaptureBackend;

const WM_SHOW_OVERLAY: u32 = 0x8000 + 101;
const WM_TRIGGER_TRANSLATE: u32 = 0x8000 + 102;
const WM_SHOW_SETTINGS: u32 = 0x8000 + 103;
const HOST_MSG_CLASS: &str = "zGoMessageWindow";

struct WinRuntimeState {
    daemon: Arc<HostDaemon>,
    vault: Arc<KeyVault<DpapiCrypto>>,
    overlay: FloatingOverlay,
    pending_overlay: Arc<std::sync::Mutex<Option<OverlayState>>>,
    rt: tokio::runtime::Runtime,
}

thread_local! {
    static WIN_STATE: RefCell<Option<Rc<WinRuntimeState>>> = const { RefCell::new(None) };
}

fn config_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("zGo")
}

pub fn run_windows_host(show_settings_on_start: bool) -> Result<(), String> {
    let class_w: Vec<u16> = format!("{HOST_MSG_CLASS}\0").encode_utf16().collect();
    if let Ok(existing) = unsafe { FindWindowW(PCWSTR(class_w.as_ptr()), PCWSTR::null()) } {
        if !existing.0.is_null() {
            if show_settings_on_start {
                unsafe {
                    let _ = PostMessageW(existing, WM_SHOW_SETTINGS, WPARAM(0), LPARAM(0));
                }
            }
            return Ok(());
        }
    }

    let dir = config_dir();
    let cfg_path = dir.join("config.json");
    let vault_path = dir.join("keys.vault.json");

    let config = HostConfig::load_or_default(&cfg_path).map_err(|e| e.to_string())?;
    let auto_activate = config.ime.settings.vietnamese_enabled;
    let vault = Arc::new(KeyVault::new(DpapiCrypto, Some(vault_path)).map_err(|e| e.to_string())?);
    let shm: Arc<dyn ShmPublisher> = Arc::new(WinShmPublisher::create()?);
    let daemon = Arc::new(HostDaemon::with_config_path(
        config,
        vault.clone(),
        shm,
        Some(cfg_path),
    ));
    let _ = daemon.publish_current_config();

    // Ensure user-session HKCU TIP layout entries are registered and activated automatically.
    let _ = install_user_tips();
    if auto_activate {
        let _ = activate_zgo_profile_now();
    }

    let hinst = unsafe { GetModuleHandleW(None) }.map_err(|e| e.to_string())?;
    let wc = WNDCLASSW {
        lpfnWndProc: Some(host_wnd_proc),
        hInstance: hinst.into(),
        lpszClassName: PCWSTR(class_w.as_ptr()),
        ..Default::default()
    };
    unsafe {
        RegisterClassW(&wc);
    }

    let hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            PCWSTR(class_w.as_ptr()),
            PCWSTR::null(),
            Default::default(),
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            None,
            hinst,
            None,
        )
    }
    .map_err(|e| format!("CreateWindowExW message window: {e}"))?;

    let _tray = TrayIcon::attach(hwnd)?;
    let overlay = FloatingOverlay::create()?;
    let focus_daemon = Arc::clone(&daemon);
    let _focus_watcher = ForegroundFocusWatcher::install(Arc::new(move |ctx| {
        let _ = focus_daemon.on_active_context_changed(ctx);
    }))?;
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;

    let state = Rc::new(WinRuntimeState {
        daemon: Arc::clone(&daemon),
        vault: Arc::clone(&vault),
        overlay,
        pending_overlay: Arc::new(std::sync::Mutex::new(None)),
        rt,
    });
    WIN_STATE.with(|cell| {
        *cell.borrow_mut() = Some(Rc::clone(&state));
    });

    let pipe_daemon = Arc::clone(&daemon);
    let hwnd_raw = hwnd.0 as isize;
    std::thread::spawn(move || {
        run_pipe_server_loop(Arc::new(move |cmd: IpcCommand| {
            if let Ok(DaemonEvent::TranslateRequested) = pipe_daemon.handle_ipc_command(cmd) {
                unsafe {
                    let _ = PostMessageW(
                        HWND(hwnd_raw as *mut _),
                        WM_TRIGGER_TRANSLATE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
        }));
    });

    if show_settings_on_start {
        let _ = show_settings_window(Arc::clone(&daemon), Arc::clone(&vault));
    }

    let mut msg = MSG::default();
    while unsafe { GetMessageW(&mut msg, HWND::default(), 0, 0) }.as_bool() {
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    WIN_STATE.with(|cell| {
        *cell.borrow_mut() = None;
    });
    Ok(())
}

fn spawn_translate_job(state: &Rc<WinRuntimeState>, hwnd_raw: isize) {
    let daemon = Arc::clone(&state.daemon);
    let pending = Arc::clone(&state.pending_overlay);
    state.rt.spawn(async move {
        let backend = WinCaptureBackend;
        let work_area = primary_work_area();
        let overlay_state = daemon.capture_and_translate(&backend, work_area).await;
        if let Ok(mut slot) = pending.lock() {
            *slot = Some(overlay_state);
        }
        unsafe {
            let _ = PostMessageW(
                HWND(hwnd_raw as *mut _),
                WM_SHOW_OVERLAY,
                WPARAM(0),
                LPARAM(0),
            );
        }
    });
}

unsafe extern "system" fn host_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let state = WIN_STATE.with(|cell| cell.borrow().clone());
    let Some(st) = state else {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    };

    match msg {
        WM_TRAY_CALLBACK => {
            let cfg = st.daemon.config_snapshot();
            TrayIcon::handle_callback(
                hwnd,
                lparam,
                cfg.ime.settings.vietnamese_enabled,
                cfg.ime.settings.input_method == InputMethod::Telex,
                cfg.smart_switch.enabled,
            );
            LRESULT(0)
        }
        WM_SHOW_SETTINGS => {
            let _ = show_settings_window(Arc::clone(&st.daemon), Arc::clone(&st.vault));
            LRESULT(0)
        }
        WM_TRIGGER_TRANSLATE => {
            spawn_translate_job(&st, hwnd.0 as isize);
            LRESULT(0)
        }
        WM_SHOW_OVERLAY => {
            if let Ok(mut guard) = st.pending_overlay.lock() {
                if let Some(ov) = guard.take() {
                    st.overlay.show(&ov);
                }
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let cmd_id = wparam.0 & 0xFFFF;
            match cmd_id {
                CMD_TOGGLE_VN => {
                    let cur = st.daemon.config_snapshot().ime.settings.vietnamese_enabled;
                    let _ = st.daemon.set_vietnamese_and_remember(!cur);
                }
                CMD_SWITCH_METHOD => {
                    let cur = st.daemon.config_snapshot().ime.settings.input_method;
                    let next = match cur {
                        InputMethod::Telex => InputMethod::Vni,
                        _ => InputMethod::Telex,
                    };
                    let _ = st.daemon.set_input_method_and_remember(next);
                }
                CMD_TOGGLE_SMARTSWITCH => {
                    let _ = st.daemon.update_config(|cfg| {
                        cfg.smart_switch.enabled = !cfg.smart_switch.enabled;
                    });
                }
                CMD_TRANSLATE_NOW => {
                    spawn_translate_job(&st, hwnd.0 as isize);
                }
                CMD_OPEN_SETTINGS => {
                    let _ = show_settings_window(Arc::clone(&st.daemon), Arc::clone(&st.vault));
                }
                CMD_ACTIVATE_TSF => {
                    let _ = activate_zgo_profile_now();
                }
                CMD_EXIT => {
                    close_settings_window();
                    PostQuitMessage(0);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
