use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, Ordering},
    mpsc::SyncSender,
};

use tao::event_loop::EventLoopProxy;
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::WindowsAndMessaging::{PostMessageW, WM_APP, WM_USER},
};
use zgo_core::{AppConfig, InputMethod, ThemeMode, ToggleHotkey, TypingSession};
use zgo_ui::{HostStatus, MacroEntry as UiMacroEntry, ThemeMode as UiThemeMode, UiSnapshot};

/// Unique marker attached to `dwExtraInfo` of every synthetic `SendInput` event emitted by zGo
/// so the low-level keyboard hook immediately passes its own output through.
pub const ZGO_INJECTED_TAG: usize = 0x5A47_4F32;

pub const IDI_APP: u16 = 1;
pub const IDI_TRAY_V: u16 = 2;
pub const IDI_TRAY_E: u16 = 3;

pub const TRAY_CLASS_NAME: &str = "zGo_v2_TrayHost";
pub const SINGLE_INSTANCE_MUTEX: &str = "Local\\zGo_v2_SingleInstance";

pub const WM_APP_OPEN_SETTINGS: u32 = WM_APP + 1;
pub const WM_APP_TRAY_CALLBACK: u32 = WM_APP + 2;
pub const WM_APP_REFRESH_TRAY: u32 = WM_APP + 3;
pub const WM_APP_CONVERT_CLIPBOARD: u32 = WM_APP + 4;
pub const WM_APP_QUIT: u32 = WM_APP + 5;

pub const WM_THREAD_REINSTALL_HOOK: u32 = WM_USER + 1;
pub const WM_THREAD_QUIT: u32 = WM_USER + 2;

#[derive(Debug, Clone)]
pub struct SendJob {
    pub backspaces: usize,
    pub text: String,
    pub use_shift_left: bool,
}

#[derive(Debug, Clone, Default)]
pub struct ActiveApp {
    pub name: String,
    pub excluded: bool,
    pub use_shift_left: bool,
}

pub struct EngineState {
    pub config: AppConfig,
    pub session: TypingSession,
    pub active_app: ActiveApp,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone)]
pub enum WebviewEvent {
    Focus,
    PushJson(String),
    Close,
    Ipc(String),
}

pub struct SharedApp {
    pub engine: Mutex<EngineState>,
    pub sender_tx: SyncSender<SendJob>,
    pub config_save_tx: SyncSender<AppConfig>,
    pub hook_active: AtomicBool,
    pub hook_heartbeat_ms: AtomicU64,
    pub hook_thread_id: AtomicU32,
    pub focus_thread_id: AtomicU32,
    pub tray_hwnd: AtomicIsize,
    pub settings_open: AtomicBool,
    pub settings_hwnd: AtomicIsize,
    pub webview_proxy: Mutex<Option<EventLoopProxy<WebviewEvent>>>,
}

impl SharedApp {
    pub fn new(
        config: AppConfig,
        sender_tx: SyncSender<SendJob>,
        config_save_tx: SyncSender<AppConfig>,
    ) -> Self {
        let session = TypingSession::new(&config);
        Self {
            engine: Mutex::new(EngineState {
                config,
                session,
                active_app: ActiveApp::default(),
                last_error: None,
            }),
            sender_tx,
            config_save_tx,
            hook_active: AtomicBool::new(false),
            hook_heartbeat_ms: AtomicU64::new(0),
            hook_thread_id: AtomicU32::new(0),
            focus_thread_id: AtomicU32::new(0),
            tray_hwnd: AtomicIsize::new(0),
            settings_open: AtomicBool::new(false),
            settings_hwnd: AtomicIsize::new(0),
            webview_proxy: Mutex::new(None),
        }
    }

    pub fn post_tray(&self, msg: u32) {
        let raw = self.tray_hwnd.load(Ordering::Acquire);
        if raw != 0 {
            let hwnd = HWND(raw as *mut core::ffi::c_void);
            unsafe {
                let _ = PostMessageW(hwnd, msg, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub fn post_hook_thread(&self, msg: u32) {
        let tid = self.hook_thread_id.load(Ordering::Acquire);
        if tid != 0 {
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::PostThreadMessageW(
                    tid,
                    msg,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }

    pub fn post_focus_thread(&self, msg: u32) {
        let tid = self.focus_thread_id.load(Ordering::Acquire);
        if tid != 0 {
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::PostThreadMessageW(
                    tid,
                    msg,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }

    pub fn send_webview_event(&self, event: WebviewEvent) {
        if let Ok(guard) = self.webview_proxy.lock()
            && let Some(proxy) = guard.as_ref()
        {
            let _ = proxy.send_event(event);
        }
    }

    pub fn save_config_async(&self, cfg: AppConfig) {
        let _ = self.config_save_tx.try_send(cfg);
    }

    pub fn set_last_error(&self, err: Option<String>) {
        if let Ok(mut state) = self.engine.lock() {
            state.last_error = err;
        }
        self.notify_state_changed();
    }

    pub fn notify_state_changed(&self) {
        self.post_tray(WM_APP_REFRESH_TRAY);
        if self.settings_open.load(Ordering::Acquire) {
            let json = self.build_snapshot_json();
            self.send_webview_event(WebviewEvent::PushJson(json));
        }
    }

    pub fn build_snapshot_json(&self) -> String {
        let (active_app, config) = match self.engine.lock() {
            Ok(state) => {
                let mut cfg = state.config.clone();
                cfg.enabled = state.session.is_enabled();
                (state.active_app.name.clone(), cfg)
            }
            Err(_) => (String::new(), AppConfig::default()),
        };

        let snapshot = UiSnapshot {
            vietnamese: config.enabled,
            theme: match config.theme {
                ThemeMode::System => UiThemeMode::System,
                ThemeMode::Light => UiThemeMode::Light,
                ThemeMode::Dark => UiThemeMode::Dark,
            },
            input_method: input_method_slug(config.input_method).to_string(),
            modern_tone_placement: config.modern_tone,
            auto_restore_english: config.restore_non_vn,
            w_to_u_horn: config.w2u,
            bracket_keys: config.brackets,
            toggle_hotkey: toggle_hotkey_slug(config.toggle_hotkey).to_string(),
            rescue_hotkey: "ctrl_shift_r".to_string(),
            short_finals: config.short_finals,
            short_onsets: config.short_onsets,
            teencode: config.teencode,
            smart_switch: config.smart_switch,
            launch_at_login: config.launch_at_login,
            macros: config
                .macros
                .into_iter()
                .map(|m| UiMacroEntry {
                    id: m.id,
                    trigger: m.trigger,
                    replacement: m.replacement,
                    enabled: m.enabled,
                })
                .collect(),
            excluded_apps: config.excluded_apps,
            shift_left_apps: config.shift_left_apps,
            status: HostStatus {
                engine: "ngosen-bamboo".to_string(),
                version: env!("CARGO_PKG_VERSION").to_string(),
                hook_active: self.hook_active.load(Ordering::Acquire),
                focused_app: active_app,
                config_path: AppConfig::config_path().display().to_string(),
                platform: "windows".to_string(),
            },
        };

        serde_json::json!({
            "type": "snapshot",
            "data": snapshot,
        })
        .to_string()
    }
}

pub fn input_method_slug(method: InputMethod) -> &'static str {
    match method {
        InputMethod::Telex => "telex",
        InputMethod::Vni => "vni",
        InputMethod::SimpleTelex => "simple_telex",
        InputMethod::TelexW => "telex_w",
        InputMethod::Viqr => "viqr",
    }
}

pub fn toggle_hotkey_slug(hotkey: ToggleHotkey) -> &'static str {
    match hotkey {
        ToggleHotkey::CtrlShift => "ctrl_shift",
        ToggleHotkey::AltZ => "alt_z",
        ToggleHotkey::AltShift => "alt_shift",
    }
}

pub fn input_method_label(method: InputMethod) -> &'static str {
    match method {
        InputMethod::Telex => "Telex",
        InputMethod::Vni => "VNI",
        InputMethod::SimpleTelex => "Simple Telex",
        InputMethod::TelexW => "Telex W",
        InputMethod::Viqr => "VIQR",
    }
}

pub fn to_wide_null(s: &str) -> Vec<u16> {
    let mut out: Vec<u16> = s.encode_utf16().collect();
    out.push(0);
    out
}

pub fn wide_slice_to_string(slice: &[u16]) -> String {
    let len = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    String::from_utf16_lossy(&slice[..len])
}
