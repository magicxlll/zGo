use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicIsize, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering},
    mpsc::SyncSender,
};

use tao::event_loop::EventLoopProxy;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        System::Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
        },
        UI::WindowsAndMessaging::{PostMessageW, PostThreadMessageW, WM_APP, WM_USER},
    },
    core::PCWSTR,
};
use zgo_core::{
    AppConfig, AppProfile, FieldHints, FieldKind, GhostSuggestion, GrammarEngineMode, HabitStore,
    InputMethod, InputPolicy, ThemeMode, ToggleHotkey, TypingSession, UiStyle,
};
use zgo_search::SearchEngine;
use zgo_translate::{TranslateConfig, TranslateEngine};
use zgo_ui::{
    HostStatus, MacroEntry as UiMacroEntry, OtaSnapshot, ThemeMode as UiThemeMode,
    TranslateErrorFixEntry, TranslateGlossaryEntry, TranslateHistoryEntry,
    TranslateProviderSnapshot, TranslateSnapshot, UiSnapshot, UiStyle as UiSurfaceStyle,
};

use crate::secrets::SecretVault;

/// Unique marker attached to `dwExtraInfo` of every synthetic `SendInput` event emitted by zGo
/// so the low-level keyboard listener immediately passes its own output through.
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
pub const WM_APP_OPEN_ADVANCED: u32 = WM_APP + 6;
pub const WM_APP_CHECK_UPDATE: u32 = WM_APP + 7;
pub const WM_APP_PING: u32 = WM_APP + 8;
pub const WM_APP_TRANSLATE_SELECTION: u32 = WM_APP + 9;
pub const WM_APP_OCR_TRANSLATE: u32 = WM_APP + 10;
pub const WM_APP_SYNC_CLIPBOARD_LISTENER: u32 = WM_APP + 11;
pub const WM_APP_OPEN_TRANSLATE: u32 = WM_APP + 12;
pub const WM_APP_OPEN_SEARCH: u32 = WM_APP + 13;
pub const WM_APP_ELEVATED_NOTICE: u32 = WM_APP + 14;
pub const WM_APP_CYCLE_SMART_CASE: u32 = WM_APP + 15;
pub const WM_APP_CAPTURE_REGION: u32 = WM_APP + 16;
pub const WM_APP_CAPTURE_FULLSCREEN: u32 = WM_APP + 17;
pub const WM_APP_CAPTURE_RECORD_TOGGLE: u32 = WM_APP + 18;
pub const WM_APP_OPEN_CAPTURE: u32 = WM_APP + 19;
pub const WM_APP_OPEN_CLIPBOARD: u32 = WM_APP + 20;
pub const WM_APP_PASTE_STACK_NEXT: u32 = WM_APP + 21;
pub const WM_APP_OPEN_SCANNER: u32 = WM_APP + 22;

/// Distinct non-zero reply returned by `WM_APP_PING` so newer builds can identify
/// and take over from older or wedged instances that return `0` via `DefWindowProcW`.
pub const ZGO_PING_ACK: isize = 0x5A47_4F02;

pub const WM_THREAD_REINSTALL_HOOK: u32 = WM_USER + 1;
pub const WM_THREAD_QUIT: u32 = WM_USER + 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum WindowMode {
    Compact = 0,
    Advanced = 1,
    Translate = 2,
    Search = 3,
    Capture = 4,
    Clipboard = 5,
    Scanner = 6,
}

#[derive(Debug, Clone)]
pub enum SendJob {
    Replace {
        backspaces: usize,
        /// The characters those Backspaces remove, where known.
        removed: String,
        text: String,
        use_shift_left: bool,
        pace_ms: u32,
        use_clipboard: bool,
        /// Browser address bar, whose inline completion would swallow the first Backspace.
        address_bar: bool,
    },
    ReplaceCursor {
        backspaces: usize,
        text: String,
        move_left: usize,
        move_right: usize,
        forward_deletes: usize,
        pace_ms: u32,
    },
    PassVk {
        vk: u16,
        extended: bool,
        shift: bool,
        ctrl: bool,
    },
    DeleteWord,
    /// Ends the sender thread.
    Quit,
}

#[derive(Debug, Clone)]
pub enum HabitMsg {
    LearnLine(String),
    LearnWordPair {
        prev: Option<String>,
        word: String,
    },
    /// A suggestion the user saw was accepted or typed over.
    GhostOutcome {
        suggestion: GhostSuggestion,
        accepted: bool,
    },
    Save,
    /// Writes pending changes and ends the saver thread.
    Quit,
}

#[derive(Debug, Clone, Default)]
pub struct ActiveApp {
    pub name: String,
    pub excluded: bool,
    pub use_shift_left: bool,
    pub profile: u8,
}

pub struct EngineState {
    pub config: AppConfig,
    pub active_app: ActiveApp,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone)]
pub enum WebviewEvent {
    Open(WindowMode),
    OpenTranslate,
    OpenTranslateWithText(String),
    OpenSearch,
    OpenCapture,
    OpenClipboard,
    OpenScanner,
    OpenScannerWithPaths(Vec<std::path::PathBuf>),
    FilesDropped(Vec<std::path::PathBuf>),
    CaptureImageReady {
        data_url: String,
        width: u32,
        height: u32,
        auto_copied: bool,
    },
    PageLoaded,
    RevealFallback,
    PushJson(String),
    /// Builds and pushes a fresh state snapshot on the UI thread.
    PushSnapshot,
    QuitApp,
    Ipc(String),
}

pub struct SharedApp {
    /// Dedicated typing session lock (isolated from config/UI/tray locks for low latency).
    pub session: Mutex<TypingSession>,
    /// Configuration, active app metadata, and last diagnostic message.
    pub engine: Mutex<EngineState>,
    /// Local auto-learned word habits store.
    pub habits: Mutex<HabitStore>,
    /// Active ghost inline suggestion shown next to caret.
    pub active_ghost: Mutex<Option<GhostSuggestion>>,
    /// Live OTA update snapshot pushed to UI.
    pub ota: Mutex<OtaSnapshot>,
    /// Translation settings (persisted in `translate.json`, no API keys).
    pub translate_config: Mutex<TranslateConfig>,
    /// Stateful translation engine (LRU cache, rolling context, history).
    pub translate_engine: Mutex<TranslateEngine>,
    /// DPAPI-encrypted local API key vault.
    pub secrets: Mutex<SecretVault>,
    /// Local instant file & document-content search engine.
    pub search_engine: Arc<Mutex<SearchEngine>>,
    /// Persistent Super Clipboard history store.
    pub clipboard_store: Mutex<zgo_clipboard::ClipboardStore>,
    /// Document Scanner, OCR & AI Extraction -> Excel service.
    pub scanner_service: Arc<crate::scanner_service::ScannerService>,
    /// Last non-zGo foreground HWND (used to restore focus before Super Clipboard paste).
    pub last_external_hwnd: AtomicIsize,
    /// Suppresses auto-clipboard triggers while zGo itself writes clipboard.
    pub clipboard_ignore_until_ms: Arc<AtomicU64>,

    pub sender_tx: SyncSender<SendJob>,
    /// `None` ends the saver thread.
    pub config_save_tx: SyncSender<Option<AppConfig>>,
    pub habits_save_tx: SyncSender<HabitMsg>,
    pub pending_jobs: Arc<AtomicUsize>,

    /// Facts about the focused field, as last reported by `field_probe`.
    pub field_hints: Mutex<FieldHints>,
    /// Incremented on every focus change so late probe results can be dropped.
    pub focus_generation: AtomicU64,

    // Lock-free hot-path mirrors read directly inside WH_KEYBOARD_LL.
    pub active_excluded: AtomicBool,
    pub active_use_shift_left: AtomicBool,
    pub active_profile: AtomicU8,
    /// The focused field is a browser address bar. Keeps its last value while a new field is being
    /// identified: treating another field as one is harmless, the reverse doubles letters.
    pub in_address_bar: AtomicBool,
    pub terminal_pace_ms: AtomicU32,
    pub accel_backspace_enabled: AtomicBool,
    pub accel_backspace_speed: AtomicU8,
    pub toggle_hotkey_kind: AtomicU8,
    pub toggle_hotkey_custom_packed: AtomicU32,
    pub smart_switch_enabled: AtomicBool,
    pub dark_mode_active: AtomicBool,
    pub has_active_ghost: AtomicBool,
    pub ghost_show_background: AtomicBool,
    pub ghost_opacity: AtomicU8,
    pub vn_enabled: AtomicBool,
    pub cad_auto_clipboard: AtomicBool,
    pub cad_smart_mode: AtomicBool,
    pub english_autocorrect: AtomicBool,
    /// Encoded hotkey IDs (`0x00MM_VVVV` where `MM` is ctrl=1|shift=2|alt=4 and `VVVV` is VK).
    pub tr_hotkey_selection: AtomicU32,
    pub tr_hotkey_ocr: AtomicU32,
    pub tr_hotkey_panel: AtomicU32,
    pub tr_selection_icon: AtomicBool,
    pub search_hotkey_packed: AtomicU32,
    pub compact_hotkey_packed: AtomicU32,
    pub rescue_hotkey_packed: AtomicU32,
    pub convert_hotkey_packed: AtomicU32,
    pub smart_case_hotkey_packed: AtomicU32,
    pub process_remote_keys: AtomicBool,
    pub tray_click_toggle: AtomicBool,
    pub capture_auto_copy: AtomicBool,
    pub clipboard_history_enabled: AtomicBool,
    pub capture_region_hotkey_packed: AtomicU32,
    pub capture_fullscreen_hotkey_packed: AtomicU32,
    pub capture_record_hotkey_packed: AtomicU32,
    pub clipboard_hotkey_packed: AtomicU32,
    pub clipboard_stack_hotkey_packed: AtomicU32,
    pub scanner_hotkey_packed: AtomicU32,
    pub maybe_has_selection: AtomicBool,
    pub is_field_protected: AtomicBool,
    pub search_indexing: AtomicBool,

    pub ota_busy: AtomicBool,
    pub app_quitting: AtomicBool,
    pub hook_active: AtomicBool,
    pub hook_heartbeat_ms: AtomicU64,
    pub hook_thread_id: AtomicU32,
    pub focus_thread_id: AtomicU32,
    pub tray_hwnd: AtomicIsize,
    pub settings_open: AtomicBool,
    pub settings_hwnd: AtomicIsize,
    pub window_mode: AtomicU8,
    pub webview_proxy: Mutex<Option<EventLoopProxy<WebviewEvent>>>,
}

impl SharedApp {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        config: AppConfig,
        habits: HabitStore,
        translate_config: TranslateConfig,
        secrets: SecretVault,
        search_engine: Arc<Mutex<SearchEngine>>,
        sender_tx: SyncSender<SendJob>,
        config_save_tx: SyncSender<Option<AppConfig>>,
        habits_save_tx: SyncSender<HabitMsg>,
        pending_jobs: Arc<AtomicUsize>,
        clipboard_ignore_until_ms: Arc<AtomicU64>,
    ) -> Self {
        let session = TypingSession::new(&config);
        let dark_active = resolve_is_dark(config.theme);
        let tr_hk_sel = encode_translate_hotkey(&translate_config.hotkey_selection);
        let tr_hk_ocr = encode_translate_hotkey(&translate_config.hotkey_ocr);
        let tr_hk_panel = encode_translate_hotkey(&translate_config.hotkey_quick_panel);
        let tr_sel_icon = translate_config.selection_translate_icon;
        let search_hk = encode_search_hotkey(&config.search_hotkey);
        let compact_hk = encode_hotkey_preset(&config.compact_hotkey);
        let rescue_hk = encode_hotkey_preset(&config.rescue_hotkey);
        let convert_hk = encode_hotkey_preset(&config.convert_hotkey);
        let smart_case_hk = encode_hotkey_preset(&config.smart_case_hotkey);
        let toggle_custom_hk = encode_hotkey_preset(&config.toggle_hotkey_custom);
        let cap_reg_hk = encode_hotkey_preset(&config.capture_region_hotkey);
        let cap_full_hk = encode_hotkey_preset(&config.capture_fullscreen_hotkey);
        let cap_rec_hk = encode_hotkey_preset(&config.capture_record_hotkey);
        let cb_hk = encode_hotkey_preset(&config.clipboard_hotkey);
        let cb_stack_hk = encode_hotkey_preset(&config.clipboard_stack_hotkey);
        let scanner_hk = encode_hotkey_preset(&config.scanner_hotkey);
        let clipboard_store = zgo_clipboard::ClipboardStore::load_from_dir(
            zgo_clipboard::ClipboardStore::default_dir(),
        );
        let ota_initial = OtaSnapshot {
            current_version: env!("CARGO_PKG_VERSION").to_string(),
            ..OtaSnapshot::default()
        };

        Self {
            session: Mutex::new(session),
            engine: Mutex::new(EngineState {
                config: config.clone(),
                active_app: ActiveApp::default(),
                last_error: None,
            }),
            habits: Mutex::new(habits),
            active_ghost: Mutex::new(None),
            ota: Mutex::new(ota_initial),
            translate_config: Mutex::new(translate_config),
            translate_engine: Mutex::new(TranslateEngine::new()),
            secrets: Mutex::new(secrets),
            search_engine,
            clipboard_store: Mutex::new(clipboard_store),
            scanner_service: Arc::new(crate::scanner_service::ScannerService::new()),
            last_external_hwnd: AtomicIsize::new(0),
            clipboard_ignore_until_ms,
            sender_tx,
            config_save_tx,
            habits_save_tx,
            pending_jobs,
            field_hints: Mutex::new(FieldHints::default()),
            focus_generation: AtomicU64::new(0),
            active_excluded: AtomicBool::new(false),
            active_use_shift_left: AtomicBool::new(false),
            active_profile: AtomicU8::new(app_profile_to_u8(AppProfile::Normal)),
            in_address_bar: AtomicBool::new(false),
            terminal_pace_ms: AtomicU32::new(config.terminal_pace_ms),
            accel_backspace_enabled: AtomicBool::new(config.accel_backspace_enabled),
            accel_backspace_speed: AtomicU8::new(config.accel_backspace_speed),
            toggle_hotkey_kind: AtomicU8::new(toggle_hotkey_to_u8(config.toggle_hotkey)),
            toggle_hotkey_custom_packed: AtomicU32::new(toggle_custom_hk),
            smart_switch_enabled: AtomicBool::new(config.smart_switch),
            dark_mode_active: AtomicBool::new(dark_active),
            has_active_ghost: AtomicBool::new(false),
            ghost_show_background: AtomicBool::new(config.ghost_show_background),
            ghost_opacity: AtomicU8::new(config.ghost_opacity),
            vn_enabled: AtomicBool::new(config.enabled),
            cad_auto_clipboard: AtomicBool::new(config.cad_auto_clipboard),
            cad_smart_mode: AtomicBool::new(config.cad_smart_mode),
            english_autocorrect: AtomicBool::new(config.english_autocorrect),
            tr_hotkey_selection: AtomicU32::new(tr_hk_sel),
            tr_hotkey_ocr: AtomicU32::new(tr_hk_ocr),
            tr_hotkey_panel: AtomicU32::new(tr_hk_panel),
            tr_selection_icon: AtomicBool::new(tr_sel_icon),
            search_hotkey_packed: AtomicU32::new(search_hk),
            compact_hotkey_packed: AtomicU32::new(compact_hk),
            rescue_hotkey_packed: AtomicU32::new(rescue_hk),
            convert_hotkey_packed: AtomicU32::new(convert_hk),
            smart_case_hotkey_packed: AtomicU32::new(smart_case_hk),
            process_remote_keys: AtomicBool::new(config.process_remote_keys),
            tray_click_toggle: AtomicBool::new(config.tray_click_toggle),
            capture_auto_copy: AtomicBool::new(config.capture_auto_copy),
            clipboard_history_enabled: AtomicBool::new(config.clipboard_history_enabled),
            capture_region_hotkey_packed: AtomicU32::new(cap_reg_hk),
            capture_fullscreen_hotkey_packed: AtomicU32::new(cap_full_hk),
            capture_record_hotkey_packed: AtomicU32::new(cap_rec_hk),
            clipboard_hotkey_packed: AtomicU32::new(cb_hk),
            clipboard_stack_hotkey_packed: AtomicU32::new(cb_stack_hk),
            scanner_hotkey_packed: AtomicU32::new(scanner_hk),
            maybe_has_selection: AtomicBool::new(false),
            is_field_protected: AtomicBool::new(false),
            search_indexing: AtomicBool::new(false),
            ota_busy: AtomicBool::new(false),
            app_quitting: AtomicBool::new(false),
            hook_active: AtomicBool::new(false),
            hook_heartbeat_ms: AtomicU64::new(0),
            hook_thread_id: AtomicU32::new(0),
            focus_thread_id: AtomicU32::new(0),
            tray_hwnd: AtomicIsize::new(0),
            settings_open: AtomicBool::new(false),
            settings_hwnd: AtomicIsize::new(0),
            window_mode: AtomicU8::new(WindowMode::Compact as u8),
            webview_proxy: Mutex::new(None),
        }
    }

    pub fn sync_translate_hotkeys(&self, tcfg: &TranslateConfig) {
        self.tr_hotkey_selection.store(
            encode_translate_hotkey(&tcfg.hotkey_selection),
            Ordering::Release,
        );
        self.tr_hotkey_ocr
            .store(encode_translate_hotkey(&tcfg.hotkey_ocr), Ordering::Release);
        self.tr_hotkey_panel.store(
            encode_translate_hotkey(&tcfg.hotkey_quick_panel),
            Ordering::Release,
        );
        self.tr_selection_icon
            .store(tcfg.selection_translate_icon, Ordering::Release);
    }

    pub fn sync_hot_atomics(&self, config: &AppConfig, active_name: &str) {
        self.vn_enabled.store(config.enabled, Ordering::Release);
        self.cad_auto_clipboard
            .store(config.cad_auto_clipboard, Ordering::Release);
        self.cad_smart_mode
            .store(config.cad_smart_mode, Ordering::Release);
        self.english_autocorrect
            .store(config.english_autocorrect, Ordering::Release);
        self.search_hotkey_packed.store(
            encode_search_hotkey(&config.search_hotkey),
            Ordering::Release,
        );
        self.compact_hotkey_packed.store(
            encode_hotkey_preset(&config.compact_hotkey),
            Ordering::Release,
        );
        self.rescue_hotkey_packed.store(
            encode_hotkey_preset(&config.rescue_hotkey),
            Ordering::Release,
        );
        self.convert_hotkey_packed.store(
            encode_hotkey_preset(&config.convert_hotkey),
            Ordering::Release,
        );
        self.smart_case_hotkey_packed.store(
            encode_hotkey_preset(&config.smart_case_hotkey),
            Ordering::Release,
        );
        self.process_remote_keys
            .store(config.process_remote_keys, Ordering::Release);
        self.tray_click_toggle
            .store(config.tray_click_toggle, Ordering::Release);
        self.capture_auto_copy
            .store(config.capture_auto_copy, Ordering::Release);
        self.clipboard_history_enabled
            .store(config.clipboard_history_enabled, Ordering::Release);
        self.capture_region_hotkey_packed.store(
            encode_hotkey_preset(&config.capture_region_hotkey),
            Ordering::Release,
        );
        self.capture_fullscreen_hotkey_packed.store(
            encode_hotkey_preset(&config.capture_fullscreen_hotkey),
            Ordering::Release,
        );
        self.capture_record_hotkey_packed.store(
            encode_hotkey_preset(&config.capture_record_hotkey),
            Ordering::Release,
        );
        self.clipboard_hotkey_packed.store(
            encode_hotkey_preset(&config.clipboard_hotkey),
            Ordering::Release,
        );
        self.clipboard_stack_hotkey_packed.store(
            encode_hotkey_preset(&config.clipboard_stack_hotkey),
            Ordering::Release,
        );
        self.scanner_hotkey_packed.store(
            encode_hotkey_preset(&config.scanner_hotkey),
            Ordering::Release,
        );
        self.terminal_pace_ms
            .store(config.terminal_pace_ms, Ordering::Release);
        self.accel_backspace_enabled
            .store(config.accel_backspace_enabled, Ordering::Release);
        self.accel_backspace_speed
            .store(config.accel_backspace_speed, Ordering::Release);
        self.toggle_hotkey_kind
            .store(toggle_hotkey_to_u8(config.toggle_hotkey), Ordering::Release);
        self.toggle_hotkey_custom_packed.store(
            encode_hotkey_preset(&config.toggle_hotkey_custom),
            Ordering::Release,
        );
        self.smart_switch_enabled
            .store(config.smart_switch, Ordering::Release);
        self.dark_mode_active
            .store(resolve_is_dark(config.theme), Ordering::Release);
        self.ghost_show_background
            .store(config.ghost_show_background, Ordering::Release);
        self.ghost_opacity
            .store(config.ghost_opacity.clamp(15, 100), Ordering::Release);

        if !active_name.is_empty() {
            let excluded = config.is_excluded_app(active_name);
            let profile = config.app_profile(active_name);
            let use_shift_left =
                !matches!(profile, AppProfile::CodeTerminal | AppProfile::CadClipboard)
                    && config.uses_shift_left(active_name);
            self.active_excluded.store(excluded, Ordering::Release);
            self.active_profile
                .store(app_profile_to_u8(profile), Ordering::Release);
            self.active_use_shift_left
                .store(use_shift_left, Ordering::Release);
        }
    }

    /// Enqueues a synthetic input job onto the FIFO sender channel while keeping `pending_jobs`
    /// accurately balanced even when the channel is full.
    pub fn enqueue_send(&self, job: SendJob) -> bool {
        trace_event!("ev": "enqueue", "job": format!("{job:?}"),
            "pending": self.pending_jobs.load(Ordering::Relaxed));
        self.pending_jobs.fetch_add(1, Ordering::AcqRel);
        if self.sender_tx.try_send(job).is_ok() {
            true
        } else {
            saturating_dec(&self.pending_jobs);
            false
        }
    }

    /// Stores the suggestion without blocking, returning whether it was stored.
    pub fn try_set_active_ghost(&self, ghost: GhostSuggestion) -> bool {
        let Ok(mut guard) = self.active_ghost.try_lock() else {
            return false;
        };
        *guard = Some(ghost);
        self.has_active_ghost.store(true, Ordering::Release);
        true
    }

    /// Returns a copy of the current suggestion without consuming it.
    pub fn peek_active_ghost(&self) -> Option<GhostSuggestion> {
        self.active_ghost.try_lock().ok().and_then(|g| g.clone())
    }

    pub fn take_active_ghost(&self) -> Option<GhostSuggestion> {
        if !self.has_active_ghost.swap(false, Ordering::AcqRel) {
            return None;
        }
        self.active_ghost.try_lock().ok().and_then(|mut g| g.take())
    }

    pub fn clear_active_ghost(&self) {
        self.has_active_ghost.store(false, Ordering::Release);
        if let Ok(mut guard) = self.active_ghost.try_lock() {
            *guard = None;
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
                let _ = PostThreadMessageW(tid, msg, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub fn post_focus_thread(&self, msg: u32) {
        let tid = self.focus_thread_id.load(Ordering::Acquire);
        if tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(tid, msg, WPARAM(0), LPARAM(0));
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
        let _ = self.config_save_tx.try_send(Some(cfg));
    }

    pub fn queue_learn_line(&self, line: String) {
        if !line.trim().is_empty() {
            let _ = self.habits_save_tx.try_send(HabitMsg::LearnLine(line));
        }
    }

    pub fn queue_learn_word_pair(&self, prev: Option<String>, word: String) {
        if !word.trim().is_empty() {
            let _ = self
                .habits_save_tx
                .try_send(HabitMsg::LearnWordPair { prev, word });
        }
    }

    pub fn queue_ghost_outcome(&self, suggestion: GhostSuggestion, accepted: bool) {
        let _ = self.habits_save_tx.try_send(HabitMsg::GhostOutcome {
            suggestion,
            accepted,
        });
    }

    /// Re-derives the input policy of the focused field from the current settings and hints.
    ///
    /// With `generation`, does nothing if focus moved on in the meantime. Blocks on locks, so it
    /// must never be called from the keyboard hook.
    pub fn refresh_input_policy(&self, generation: Option<u64>) {
        let Ok(config) = self.engine.lock().map(|st| st.config.clone()) else {
            return;
        };
        let hints = self
            .field_hints
            .lock()
            .map(|h| h.clone())
            .unwrap_or_default();
        let profile = u8_to_app_profile(self.active_profile.load(Ordering::Acquire));
        let policy = InputPolicy::resolve(&config, profile, &hints);
        if generation.is_none_or(|g| g == self.focus_generation.load(Ordering::Acquire)) {
            self.is_field_protected
                .store(!policy.compose || hints.is_password, Ordering::Release);
            self.in_address_bar
                .store(policy.field == FieldKind::AddressBar, Ordering::Release);
            trace_event!("ev": "field", "role": hints.role, "label": hints.label,
                "multiline": hints.multiline, "policy": policy);
            if let Ok(mut session) = self.session.lock() {
                session.set_policy(policy);
            }
        }
    }

    pub fn queue_habits_save(&self) {
        let _ = self.habits_save_tx.try_send(HabitMsg::Save);
    }

    pub fn set_ota_snapshot(&self, snap: OtaSnapshot) {
        if let Ok(mut guard) = self.ota.lock() {
            *guard = snap;
        }
        self.notify_state_changed();
    }

    pub fn set_last_error(&self, err: Option<String>) {
        if let Ok(mut state) = self.engine.lock() {
            state.last_error = err;
        }
        self.notify_state_changed();
    }

    /// Refreshes the tray icon and any open window. Lock-free: only posts a message, so the
    /// keyboard hook may call it.
    pub fn notify_state_changed(&self) {
        self.post_tray(WM_APP_REFRESH_TRAY);
    }

    pub fn build_snapshot_json(&self) -> String {
        let (active_app, active_profile_u8, mut config) = match self.engine.lock() {
            Ok(state) => (
                state.active_app.name.clone(),
                state.active_app.profile,
                state.config.clone(),
            ),
            Err(_) => (String::new(), 0, AppConfig::default()),
        };

        config.enabled = self.vn_enabled.load(Ordering::Acquire);

        let learned_words = self
            .habits
            .lock()
            .map(|h| h.top_words(100))
            .unwrap_or_default();

        let ota = self.ota.lock().map(|o| o.clone()).unwrap_or_default();

        let translate = {
            let tcfg = self
                .translate_config
                .lock()
                .map(|c| c.clone())
                .unwrap_or_default();
            let has_key = |id: &str| self.secrets.lock().map(|v| v.has_key(id)).unwrap_or(false);
            let history = self
                .translate_engine
                .lock()
                .map(|e| {
                    e.history()
                        .into_iter()
                        .map(|h| TranslateHistoryEntry {
                            original_text: h.original_text,
                            translated_text: h.translated_text,
                            source_lang: h.source_lang,
                            target_lang: h.target_lang,
                            provider_label: h.provider_label,
                            origin: h.origin,
                            timestamp_ms: h.timestamp_ms,
                        })
                        .collect()
                })
                .unwrap_or_default();

            TranslateSnapshot {
                enabled: tcfg.enabled,
                source_lang: tcfg.source_lang,
                target_lang: tcfg.target_lang,
                tone: match tcfg.tone {
                    zgo_translate::TonePreset::Natural => "natural",
                    zgo_translate::TonePreset::Technical => "technical",
                    zgo_translate::TonePreset::Formal => "formal",
                    zgo_translate::TonePreset::Concise => "concise",
                }
                .to_string(),
                selection_translate_icon: tcfg.selection_translate_icon,
                auto_clipboard: tcfg.auto_clipboard,
                show_original_in_overlay: tcfg.show_original_in_overlay,
                overlay_auto_hide_sec: tcfg.overlay_auto_hide_sec,
                tts_enabled: tcfg.tts_enabled,
                tts_auto_speak: tcfg.tts_auto_speak,
                skip_only_punctuation: tcfg.preprocess.skip_only_punctuation,
                strip_markup_tags: tcfg.preprocess.strip_markup_tags,
                dedup_repeated_chars: tcfg.preprocess.dedup_repeated_chars,
                dedup_repeated_phrases: tcfg.preprocess.dedup_repeated_phrases,
                hotkey_selection: tcfg.hotkey_selection,
                hotkey_ocr: tcfg.hotkey_ocr,
                hotkey_quick_panel: tcfg.hotkey_quick_panel,
                providers: tcfg
                    .providers
                    .into_iter()
                    .map(|p| TranslateProviderSnapshot {
                        id: p.kind.id().to_string(),
                        label: p.kind.label().to_string(),
                        enabled: p.enabled,
                        priority: p.priority,
                        is_ai: p.kind.is_ai(),
                        supports_api_key: p.kind.supports_api_key(),
                        has_api_key: has_key(p.kind.id()),
                        endpoint: p.endpoint,
                        model: p.model,
                    })
                    .collect(),
                glossary: tcfg
                    .glossary
                    .into_iter()
                    .map(|g| TranslateGlossaryEntry {
                        src: g.src,
                        dst: g.dst,
                        info: g.info,
                        case_sensitive: g.case_sensitive,
                        whole_word: g.whole_word,
                    })
                    .collect(),
                error_fixes: tcfg
                    .error_fixes
                    .into_iter()
                    .map(|f| TranslateErrorFixEntry {
                        find: f.find,
                        replace: f.replace,
                        case_sensitive: f.case_sensitive,
                    })
                    .collect(),
                history,
            }
        };

        let snapshot = UiSnapshot {
            vietnamese: config.enabled,
            theme: match config.theme {
                ThemeMode::System => UiThemeMode::System,
                ThemeMode::Light => UiThemeMode::Light,
                ThemeMode::Dark => UiThemeMode::Dark,
            },
            ui_style: match config.ui_style {
                UiStyle::Paper => UiSurfaceStyle::Paper,
                UiStyle::Liquid => UiSurfaceStyle::Liquid,
            },
            input_method: input_method_slug(config.input_method).to_string(),
            modern_tone_placement: config.modern_tone,
            free_tone: config.free_tone,
            auto_restore_english: config.restore_non_vn,
            fix_swapped_keys: config.fix_swapped_keys,
            w_to_u_horn: config.w2u,
            bracket_keys: config.brackets,
            toggle_hotkey: toggle_hotkey_slug(config.toggle_hotkey).to_string(),
            toggle_hotkey_custom: config.toggle_hotkey_custom,
            compact_hotkey: config.compact_hotkey,
            rescue_hotkey: config.rescue_hotkey,
            convert_hotkey: config.convert_hotkey,
            smart_case_hotkey: config.smart_case_hotkey,
            short_finals: config.short_finals,
            short_onsets: config.short_onsets,
            teencode: config.teencode,
            smart_switch: config.smart_switch,
            launch_at_login: config.launch_at_login,
            code_mode: config.code_mode,
            code_terminal_apps: config.code_terminal_apps,
            terminal_pace_ms: config.terminal_pace_ms,
            ghost_enabled: config.ghost_enabled,
            ghost_in_terminal: config.ghost_in_terminal,
            ghost_show_background: config.ghost_show_background,
            ghost_opacity: config.ghost_opacity,
            private_mode: config.private_mode,
            banking_strip_accents: config.banking_strip_accents,
            process_remote_keys: config.process_remote_keys,
            tray_click_toggle: config.tray_click_toggle,
            smart_brackets_enabled: config.smart_brackets_enabled,
            auto_space_punctuation: config.auto_space_punctuation,
            capture_auto_copy: config.capture_auto_copy,
            capture_region_hotkey: config.capture_region_hotkey,
            capture_fullscreen_hotkey: config.capture_fullscreen_hotkey,
            capture_record_hotkey: config.capture_record_hotkey,
            clipboard_history_enabled: config.clipboard_history_enabled,
            clipboard_hotkey: config.clipboard_hotkey,
            clipboard_stack_hotkey: config.clipboard_stack_hotkey,
            scanner_hotkey: config.scanner_hotkey,
            auto_learn_enabled: config.auto_learn_enabled,
            smart_enter_enabled: config.smart_enter_enabled,
            accel_backspace_enabled: config.accel_backspace_enabled,
            accel_backspace_speed: config.accel_backspace_speed,
            ota_auto_check: config.ota_auto_check,
            learned_words,
            vn_word_overrides: config.vn_word_overrides,
            english_autocorrect: config.english_autocorrect,
            grammar_engine: match config.grammar_engine {
                GrammarEngineMode::Basic => "basic",
                GrammarEngineMode::Harper => "harper",
            }
            .to_string(),
            search_hotkey: config.search_hotkey,
            browser_apps: config.browser_apps,
            cad_auto_clipboard: config.cad_auto_clipboard,
            cad_smart_mode: config.cad_smart_mode,
            cad_apps: config.cad_apps,
            ota,
            translate,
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
                engine: "zGo Core".to_string(),
                version: env!("CARGO_PKG_VERSION").to_string(),
                hook_active: self.hook_active.load(Ordering::Acquire),
                focused_app: active_app,
                app_profile: app_profile_slug(u8_to_app_profile(active_profile_u8)).to_string(),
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

pub fn is_system_dark_mode() -> bool {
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

pub fn resolve_is_dark(theme: ThemeMode) -> bool {
    match theme {
        ThemeMode::Dark => true,
        ThemeMode::Light => false,
        ThemeMode::System => is_system_dark_mode(),
    }
}

pub const fn app_profile_to_u8(profile: AppProfile) -> u8 {
    match profile {
        AppProfile::Normal => 0,
        AppProfile::BrowserOmnibox => 1,
        AppProfile::CodeTerminal => 2,
        AppProfile::CadClipboard => 3,
    }
}

pub const fn u8_to_app_profile(val: u8) -> AppProfile {
    match val {
        1 => AppProfile::BrowserOmnibox,
        2 => AppProfile::CodeTerminal,
        3 => AppProfile::CadClipboard,
        _ => AppProfile::Normal,
    }
}

pub const fn app_profile_slug(profile: AppProfile) -> &'static str {
    match profile {
        AppProfile::Normal => "normal",
        AppProfile::BrowserOmnibox => "browser_omnibox",
        AppProfile::CodeTerminal => "code_terminal",
        AppProfile::CadClipboard => "cad_clipboard",
    }
}

/// Encodes a translate hotkey slug into a packed `u32` (`(mods << 16) | vk`).
/// `mods`: bit0 = Ctrl, bit1 = Shift, bit2 = Alt. Returns `0` for `"none"` or unknown.
pub fn encode_translate_hotkey(slug: &str) -> u32 {
    encode_hotkey_preset(slug)
}

/// Encodes a search hotkey slug into a packed `u32` (`(mods << 16) | vk`).
pub fn encode_search_hotkey(slug: &str) -> u32 {
    encode_hotkey_preset(slug)
}

fn key_token_to_vk(token: &str) -> Option<u32> {
    if token.len() == 1 {
        let b = token.as_bytes()[0];
        if b.is_ascii_lowercase() {
            return Some(b.to_ascii_uppercase() as u32);
        }
        if b.is_ascii_digit() {
            return Some(b as u32);
        }
    }
    if let Some(rest) = token.strip_prefix('f')
        && let Ok(n) = rest.parse::<u32>()
        && (1..=12).contains(&n)
    {
        return Some(0x70 + (n - 1)); // VK_F1..VK_F12
    }
    match token {
        "space" => Some(0x20),
        "esc" | "escape" => Some(0x1B),
        "tab" => Some(0x09),
        "enter" | "return" => Some(0x0D),
        "backspace" => Some(0x08),
        "delete" => Some(0x2E),
        "insert" => Some(0x2D),
        "home" => Some(0x24),
        "end" => Some(0x23),
        "pageup" => Some(0x21),
        "pagedown" => Some(0x22),
        "left" => Some(0x25),
        "up" => Some(0x26),
        "right" => Some(0x27),
        "down" => Some(0x28),
        "backtick" | "grave" => Some(0xC0), // VK_OEM_3
        "minus" => Some(0xBD),              // VK_OEM_MINUS
        "equal" => Some(0xBB),              // VK_OEM_PLUS
        "lbracket" => Some(0xDB),           // VK_OEM_4
        "rbracket" => Some(0xDD),           // VK_OEM_6
        "backslash" => Some(0xDC),          // VK_OEM_5
        "semicolon" => Some(0xBA),          // VK_OEM_1
        "quote" => Some(0xDE),              // VK_OEM_7
        "comma" => Some(0xBC),              // VK_OEM_COMMA
        "period" => Some(0xBE),             // VK_OEM_PERIOD
        "slash" => Some(0xBF),              // VK_OEM_2
        _ => None,
    }
}

/// Encodes any valid global hotkey slug (preset or user-recorded) into a packed `u32`
/// (`(mods << 16) | vk`). `mods`: bit0 = Ctrl, bit1 = Shift, bit2 = Alt.
/// Returns `0` for `"none"`, modifier-only chords, or invalid strings.
pub fn encode_hotkey_preset(slug: &str) -> u32 {
    let lower = slug.trim().to_ascii_lowercase();
    if lower.is_empty() || lower == "none" || lower == "ctrl_shift" || lower == "alt_shift" {
        return 0;
    }
    let mut mods: u32 = 0;
    let mut vk: Option<u32> = None;
    for part in lower.split('_') {
        match part {
            "ctrl" | "control" => mods |= 0b001,
            "shift" => mods |= 0b010,
            "alt" | "option" | "opt" => mods |= 0b100,
            other => {
                if vk.is_some() {
                    return 0;
                }
                vk = key_token_to_vk(other);
                if vk.is_none() {
                    return 0;
                }
            }
        }
    }
    match (mods, vk) {
        (m, Some(v)) if m != 0 => (m << 16) | v,
        _ => 0,
    }
}

/// Returns `true` if the live modifier state and `vk` match a packed translate hotkey.
#[inline]
pub fn matches_translate_hotkey(
    packed: u32,
    ctrl: bool,
    shift: bool,
    alt: bool,
    win: bool,
    vk: u16,
) -> bool {
    if packed == 0 || win {
        return false;
    }
    let mods = (packed >> 16) & 0xFF;
    let target_vk = (packed & 0xFFFF) as u16;
    let cur_mods = (u32::from(ctrl)) | (u32::from(shift) << 1) | (u32::from(alt) << 2);
    vk == target_vk && cur_mods == mods
}

pub const fn toggle_hotkey_to_u8(hotkey: ToggleHotkey) -> u8 {
    match hotkey {
        ToggleHotkey::CtrlShift => 0,
        ToggleHotkey::AltZ => 1,
        ToggleHotkey::AltShift => 2,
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

#[inline]
pub fn saturating_dec(counter: &AtomicUsize) {
    let mut cur = counter.load(Ordering::Acquire);
    while cur > 0 {
        match counter.compare_exchange_weak(cur, cur - 1, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => break,
            Err(next) => cur = next,
        }
    }
}
