//! Self-contained offline dual-UI bundle and Host <-> UI IPC contracts for zGo.
//!
//! Aesthetic specification: `docs/design/PHILOSOPHY.md` & `docs/design/DESIGN.md`.
//! Movement: *Warm Paper & Matte Ink*.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Compact tray popup interface HTML (`380x444`, zero scroll, inline CSS + JS + SVG).
pub const COMPACT_HTML: &str = include_str!("../assets/compact.html");

/// Full offline advanced settings interface HTML (`860x600`, inline CSS + JS + SVG).
pub const SETTINGS_HTML: &str = include_str!("../assets/index.html");

/// Standalone Google-Translate-style dual-pane translation interface HTML (`820x520`).
pub const TRANSLATE_HTML: &str = include_str!("../assets/translate.html");

/// Standalone instant file & content search interface HTML (`780x540`).
pub const SEARCH_HTML: &str = include_str!("../assets/search.html");

/// First-launch macOS permissions onboarding sheet HTML (`560x500`).
pub const PERMISSIONS_HTML: &str = include_str!("../assets/permissions.html");

/// Standalone Capture & Screen Recording Studio HTML (`960x640`).
pub const CAPTURE_HTML: &str = include_str!("../assets/capture.html");

/// Standalone Super Clipboard manager HTML (`820x560`).
pub const CLIPBOARD_HTML: &str = include_str!("../assets/clipboard.html");

/// Standalone Document Scanner, OCR & AI Extraction Studio HTML (`1080x700`).
pub const SCANNER_HTML: &str = include_str!("../assets/scanner.html");

/// Official vector brand glyph (`#1B6B5A` lacquer jade + `#F7F6F3` geometric folded-ribbon mark).
pub const APP_ICON_SVG: &str = include_str!("../../../assets/icons/zgo-logo.svg");

fn default_engine() -> String {
    "zGo Core".to_string()
}

fn default_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

fn default_app_profile() -> String {
    "normal".to_string()
}

fn default_ota_state() -> String {
    "idle".to_string()
}

fn default_true() -> bool {
    true
}

fn default_terminal_pace_ms() -> u32 {
    4
}

fn default_accel_backspace_speed() -> u8 {
    3
}

fn default_ghost_opacity() -> u8 {
    65
}

fn default_code_terminal_apps() -> Vec<String> {
    vec![
        "code".to_string(),
        "cursor".to_string(),
        "windowsterminal".to_string(),
        "wt".to_string(),
        "powershell".to_string(),
        "pwsh".to_string(),
        "cmd".to_string(),
        "iterm2".to_string(),
        "terminal".to_string(),
        "wezterm".to_string(),
        "alacritty".to_string(),
        "kitty".to_string(),
        "warp".to_string(),
        "nvim".to_string(),
    ]
}

/// Theme selection supported by both compact and advanced UIs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

/// Visual surface material style (`paper` or `liquid`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiStyle {
    #[default]
    Paper,
    Liquid,
}

/// Commands sent from the UI (`window.__zgoPost`) to the native host.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum UiCommand {
    /// Signals that the UI finished initializing and requests the initial `UiSnapshot`.
    Ready,
    /// Requests the host to switch back to the compact quick menu.
    OpenCompact,
    /// Requests the host to open the full advanced settings window.
    OpenAdvanced,
    /// Applies a partial configuration patch onto the host's live config.
    UpdateConfig { patch: Value },
    /// Requests a live typing engine preview for a raw keystroke sequence.
    PreviewTyping { raw: String },
    /// Converts clipboard text between Vietnamese character encodings.
    ConvertClipboard {
        from: String,
        to: String,
        case_mode: String,
        strip_diacritics: bool,
    },
    /// Triggers an OTA update check against the configured release feed.
    CheckUpdate,
    /// Downloads and stages/installs an available OTA update.
    InstallUpdate,
    /// Adds a custom word to the local auto-learning dictionary.
    AddLearnedWord { word: String },
    /// Removes a word from the local auto-learning dictionary.
    RemoveLearnedWord { word: String },
    /// Clears all learned words from the local dictionary.
    ClearLearnedWords,
    /// Checks English text offline for spelling, repetition, capitalization, and grammar issues.
    CheckEnglishGrammar { text: String },
    /// Removes a learned Vietnamese override entry (e.g. `"her"` -> `"hẻ"`).
    RemoveVnOverride { raw: String },
    /// Clears all learned Vietnamese override entries.
    ClearVnOverrides,
    /// Exports the companion AutoCAD LISP script (`AutoZGo.lsp`) to `%APPDATA%\zGo\`.
    ExportAutocadLisp,
    /// Opens the standalone dual-pane translation window.
    OpenTranslate,
    /// Opens the standalone translation window pre-filled with `text`.
    OpenTranslateWithText { text: String },
    /// Opens the standalone instant file & content search window.
    OpenSearch,
    /// Opens the standalone Capture & Screen Recording Studio window.
    OpenCapture,
    /// Starts an interactive screen-region screenshot capture.
    CaptureRegion,
    /// Captures the full screen immediately.
    CaptureFullscreen,
    /// Starts native screen video recording.
    CaptureStartRecording { region: bool, mic: bool },
    /// Stops active native screen video recording.
    CaptureStopRecording,
    /// Writes a base64-encoded PNG image onto the OS clipboard.
    CopyImagePng { data_base64: String },
    /// Saves a base64-encoded capture image into the user's captures directory.
    SaveCaptureFile {
        data_base64: String,
        filename: String,
        format: String,
    },
    /// Runs native offline OCR on a base64-encoded PNG image and sends text to translator.
    OcrImagePng { data_base64: String },
    /// Opens the user's captures folder in Explorer/Finder.
    OpenCaptureFolder,
    /// Opens the standalone Super Clipboard window.
    OpenClipboard,
    /// Opens the standalone Document Scanner & OCR Studio window.
    OpenScanner,
    /// Sends the current capture image into the scanner studio.
    SendCaptureToScanner { data_base64: String },
    /// Sends a scanned image path back into capture studio for annotation.
    SendScannerToCapture { path: String },
    /// Queries scanner studio backend readiness & privacy mode.
    ScannerStatus,
    /// Sets fail-closed per-session privacy mode (`local_only` | `cloud_allowed`).
    ScannerSetPrivacyMode { mode: String },
    /// Opens native multi-file dialog for PDF/image ingestion.
    ScannerPickFiles,
    /// Ingests explicit native paths into scanner studio.
    ScannerAddPaths { paths: Vec<String> },
    /// Queries local Super Clipboard history.
    ClipboardQuery {
        query: String,
        use_regex: bool,
        kind: String,
        source_app: String,
        tag: String,
    },
    /// Pastes a single clipboard item into the previously focused application.
    ClipboardPaste { id: String, plain_text: bool },
    /// Merges multiple clipboard items and pastes them into the previously focused app.
    ClipboardPasteMerged { ids: Vec<String>, separator: String },
    /// Pops the next item from the paste stack/queue and pastes it.
    ClipboardPopStack,
    /// Applies a JSON mutation op on the Super Clipboard store.
    ClipboardMutate { op: Value },
    /// Loads a stored clipboard image item into Capture Studio for annotation.
    ClipboardOpenInCapture { id: String },
    /// Runs native offline OCR on a stored clipboard image item.
    ClipboardOcrImage { id: String },
    /// Copies arbitrary UTF-8 text to the OS clipboard without triggering auto-translate.
    CopyText { text: String },
    /// Reads current clipboard text into the translation source editor.
    PasteIntoTranslate,
    /// Runs an instant search query against the local file/content index.
    SearchQuery {
        query: String,
        mode: String,
        category: String,
    },
    /// Opens a file (or reveals its containing folder) from search results.
    SearchOpenFile { path: String, reveal_folder: bool },
    /// Triggers a background rebuild of the local search index.
    SearchReindex,
    /// Updates search index configuration (roots, content indexing, hotkey).
    SearchUpdateConfig { patch: Value },
    /// Applies a partial patch onto the translation engine configuration.
    UpdateTranslateConfig { patch: Value },
    /// Saves an API key for a translation provider in OS secure storage (write-only).
    SetTranslateApiKey { provider: String, api_key: String },
    /// Removes a stored API key for a translation provider.
    ClearTranslateApiKey { provider: String },
    /// Translates explicit text (optionally displaying the floating overlay).
    TranslateText {
        text: String,
        source_lang: String,
        target_lang: String,
        show_overlay: bool,
    },
    /// Reads current clipboard text and translates it into the floating overlay.
    TranslateClipboard,
    /// Starts interactive screen-region capture, runs native OCR, and translates the text.
    CaptureOcrTranslate,
    /// Speaks `text` using the native OS text-to-speech engine.
    SpeakText { text: String, lang: String },
    /// Stops active native text-to-speech playback.
    StopSpeaking,
    /// Clears recent translation history.
    ClearTranslateHistory,
    /// Restores all user settings to factory defaults.
    ResetDefaults,
    /// Opens the OS configuration directory in the file manager.
    OpenConfigFolder,
    /// Refreshes or restarts the OS key listener.
    ReinstallHook,
    /// Exits the zGo host application cleanly.
    QuitApp,
}

/// A single text expansion macro entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MacroEntry {
    pub id: String,
    pub trigger: String,
    pub replacement: String,
    pub enabled: bool,
}

fn default_translate_source() -> String {
    "auto".to_string()
}

fn default_translate_target() -> String {
    "vi".to_string()
}

fn default_translate_tone() -> String {
    "natural".to_string()
}

fn default_overlay_auto_hide_sec() -> u32 {
    8
}

fn default_hotkey_selection() -> String {
    "ctrl_shift_d".to_string()
}

fn default_hotkey_ocr() -> String {
    "ctrl_shift_o".to_string()
}

fn default_hotkey_quick_panel() -> String {
    "ctrl_shift_q".to_string()
}

fn default_browser_apps() -> Vec<String> {
    vec![
        "chrome.exe".to_string(),
        "msedge.exe".to_string(),
        "brave.exe".to_string(),
        "firefox.exe".to_string(),
        "coccoc.exe".to_string(),
        "browser.exe".to_string(),
        "arc.exe".to_string(),
        "opera.exe".to_string(),
        "vivaldi.exe".to_string(),
        "chromium.exe".to_string(),
    ]
}

fn default_cad_apps() -> Vec<String> {
    vec![
        "acad.exe".to_string(),
        "acadlt.exe".to_string(),
        "bricscad.exe".to_string(),
        "zwcad.exe".to_string(),
        "gstarcad.exe".to_string(),
    ]
}

fn default_grammar_engine() -> String {
    "basic".to_string()
}

fn default_search_hotkey() -> String {
    "alt_shift_space".to_string()
}

fn default_compact_hotkey() -> String {
    "ctrl_shift_z".to_string()
}

fn default_convert_hotkey() -> String {
    "ctrl_shift_f6".to_string()
}

fn default_smart_case_hotkey() -> String {
    "ctrl_shift_a".to_string()
}

fn default_capture_region_hotkey() -> String {
    "alt_shift_c".to_string()
}

fn default_capture_fullscreen_hotkey() -> String {
    "alt_shift_f".to_string()
}

fn default_capture_record_hotkey() -> String {
    "alt_shift_r".to_string()
}

fn default_clipboard_hotkey() -> String {
    "ctrl_shift_v".to_string()
}

fn default_clipboard_stack_hotkey() -> String {
    "ctrl_shift_b".to_string()
}

fn default_scanner_hotkey() -> String {
    "alt_shift_s".to_string()
}

/// Non-secret metadata for a single translation provider shown in UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslateProviderSnapshot {
    pub id: String,
    pub label: String,
    pub enabled: bool,
    pub priority: u32,
    pub is_ai: bool,
    pub supports_api_key: bool,
    pub has_api_key: bool,
    #[serde(default)]
    pub endpoint: String,
    #[serde(default)]
    pub model: String,
}

/// Fixed terminology rule entry exposed to the UI glossary table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslateGlossaryEntry {
    pub src: String,
    pub dst: String,
    #[serde(default)]
    pub info: String,
    #[serde(default)]
    pub case_sensitive: bool,
    #[serde(default)]
    pub whole_word: bool,
}

/// Post-translation correction rule exposed to the UI error-fix table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslateErrorFixEntry {
    pub find: String,
    pub replace: String,
    #[serde(default)]
    pub case_sensitive: bool,
}

/// Recent translation item displayed in the history list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslateHistoryEntry {
    pub original_text: String,
    pub translated_text: String,
    pub source_lang: String,
    pub target_lang: String,
    pub provider_label: String,
    pub origin: String,
    pub timestamp_ms: u64,
}

/// Translation subsystem state pushed to both compact and advanced UIs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslateSnapshot {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_translate_source")]
    pub source_lang: String,
    #[serde(default = "default_translate_target")]
    pub target_lang: String,
    #[serde(default = "default_translate_tone")]
    pub tone: String,
    #[serde(default = "default_true")]
    pub selection_translate_icon: bool,
    #[serde(default)]
    pub auto_clipboard: bool,
    #[serde(default = "default_true")]
    pub show_original_in_overlay: bool,
    #[serde(default = "default_overlay_auto_hide_sec")]
    pub overlay_auto_hide_sec: u32,
    #[serde(default = "default_true")]
    pub tts_enabled: bool,
    #[serde(default)]
    pub tts_auto_speak: bool,
    #[serde(default = "default_true")]
    pub skip_only_punctuation: bool,
    #[serde(default = "default_true")]
    pub strip_markup_tags: bool,
    #[serde(default)]
    pub dedup_repeated_chars: bool,
    #[serde(default)]
    pub dedup_repeated_phrases: bool,
    #[serde(default = "default_hotkey_selection")]
    pub hotkey_selection: String,
    #[serde(default = "default_hotkey_ocr")]
    pub hotkey_ocr: String,
    #[serde(default = "default_hotkey_quick_panel")]
    pub hotkey_quick_panel: String,
    #[serde(default)]
    pub providers: Vec<TranslateProviderSnapshot>,
    #[serde(default)]
    pub glossary: Vec<TranslateGlossaryEntry>,
    #[serde(default)]
    pub error_fixes: Vec<TranslateErrorFixEntry>,
    #[serde(default)]
    pub history: Vec<TranslateHistoryEntry>,
}

impl Default for TranslateSnapshot {
    fn default() -> Self {
        Self {
            enabled: true,
            source_lang: default_translate_source(),
            target_lang: default_translate_target(),
            tone: default_translate_tone(),
            selection_translate_icon: true,
            auto_clipboard: false,
            show_original_in_overlay: true,
            overlay_auto_hide_sec: default_overlay_auto_hide_sec(),
            tts_enabled: true,
            tts_auto_speak: false,
            skip_only_punctuation: true,
            strip_markup_tags: true,
            dedup_repeated_chars: false,
            dedup_repeated_phrases: false,
            hotkey_selection: default_hotkey_selection(),
            hotkey_ocr: default_hotkey_ocr(),
            hotkey_quick_panel: default_hotkey_quick_panel(),
            providers: Vec::new(),
            glossary: Vec::new(),
            error_fixes: Vec::new(),
            history: Vec::new(),
        }
    }
}

/// Real-time OTA update state reported by the host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OtaSnapshot {
    #[serde(default = "default_ota_state")]
    pub state: String,
    #[serde(default = "default_version")]
    pub current_version: String,
    #[serde(default)]
    pub latest_version: String,
    #[serde(default)]
    pub update_available: bool,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub progress_percent: u8,
}

impl Default for OtaSnapshot {
    fn default() -> Self {
        Self {
            state: default_ota_state(),
            current_version: default_version(),
            latest_version: String::new(),
            update_available: false,
            message: String::new(),
            progress_percent: 0,
        }
    }
}

/// Real-time diagnostics reported by the host (no invented values).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostStatus {
    #[serde(default = "default_engine")]
    pub engine: String,
    #[serde(default = "default_version")]
    pub version: String,
    #[serde(default)]
    pub hook_active: bool,
    #[serde(default)]
    pub focused_app: String,
    #[serde(default = "default_app_profile")]
    pub app_profile: String,
    #[serde(default)]
    pub config_path: String,
    #[serde(default)]
    pub platform: String,
}

impl Default for HostStatus {
    fn default() -> Self {
        Self {
            engine: default_engine(),
            version: default_version(),
            hook_active: false,
            focused_app: String::new(),
            app_profile: default_app_profile(),
            config_path: String::new(),
            platform: std::env::consts::OS.to_string(),
        }
    }
}

/// Complete state snapshot sent from the native host to `window.__zgoReceive({ type: "snapshot", data })`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiSnapshot {
    pub vietnamese: bool,
    pub theme: ThemeMode,
    #[serde(default)]
    pub ui_style: UiStyle,
    pub input_method: String,
    pub modern_tone_placement: bool,
    #[serde(default = "default_true")]
    pub free_tone: bool,
    pub auto_restore_english: bool,
    #[serde(default = "default_true")]
    pub fix_swapped_keys: bool,
    pub w_to_u_horn: bool,
    pub bracket_keys: bool,
    pub toggle_hotkey: String,
    #[serde(default)]
    pub toggle_hotkey_custom: String,
    #[serde(default = "default_compact_hotkey")]
    pub compact_hotkey: String,
    pub rescue_hotkey: String,
    #[serde(default = "default_convert_hotkey")]
    pub convert_hotkey: String,
    #[serde(default = "default_smart_case_hotkey")]
    pub smart_case_hotkey: String,
    pub short_finals: bool,
    pub short_onsets: bool,
    pub teencode: bool,
    pub smart_switch: bool,
    pub launch_at_login: bool,
    #[serde(default = "default_true")]
    pub code_mode: bool,
    #[serde(default = "default_code_terminal_apps")]
    pub code_terminal_apps: Vec<String>,
    #[serde(default = "default_terminal_pace_ms")]
    pub terminal_pace_ms: u32,
    #[serde(default = "default_true")]
    pub ghost_enabled: bool,
    #[serde(default)]
    pub ghost_in_terminal: bool,
    #[serde(default)]
    pub ghost_show_background: bool,
    #[serde(default = "default_ghost_opacity")]
    pub ghost_opacity: u8,
    #[serde(default)]
    pub private_mode: bool,
    #[serde(default)]
    pub banking_strip_accents: bool,
    #[serde(default = "default_true")]
    pub process_remote_keys: bool,
    #[serde(default = "default_true")]
    pub tray_click_toggle: bool,
    #[serde(default = "default_true")]
    pub smart_brackets_enabled: bool,
    #[serde(default = "default_true")]
    pub auto_space_punctuation: bool,
    #[serde(default = "default_true")]
    pub capture_auto_copy: bool,
    #[serde(default = "default_capture_region_hotkey")]
    pub capture_region_hotkey: String,
    #[serde(default = "default_capture_fullscreen_hotkey")]
    pub capture_fullscreen_hotkey: String,
    #[serde(default = "default_capture_record_hotkey")]
    pub capture_record_hotkey: String,
    #[serde(default = "default_true")]
    pub clipboard_history_enabled: bool,
    #[serde(default = "default_clipboard_hotkey")]
    pub clipboard_hotkey: String,
    #[serde(default = "default_clipboard_stack_hotkey")]
    pub clipboard_stack_hotkey: String,
    #[serde(default = "default_scanner_hotkey")]
    pub scanner_hotkey: String,
    #[serde(default = "default_true")]
    pub auto_learn_enabled: bool,
    #[serde(default = "default_true")]
    pub smart_enter_enabled: bool,
    #[serde(default = "default_true")]
    pub accel_backspace_enabled: bool,
    #[serde(default = "default_accel_backspace_speed")]
    pub accel_backspace_speed: u8,
    #[serde(default = "default_true")]
    pub ota_auto_check: bool,
    #[serde(default)]
    pub learned_words: Vec<String>,
    #[serde(default)]
    pub vn_word_overrides: std::collections::BTreeMap<String, String>,
    #[serde(default = "default_true")]
    pub english_autocorrect: bool,
    #[serde(default = "default_grammar_engine")]
    pub grammar_engine: String,
    #[serde(default = "default_search_hotkey")]
    pub search_hotkey: String,
    #[serde(default = "default_browser_apps")]
    pub browser_apps: Vec<String>,
    #[serde(default = "default_true")]
    pub cad_auto_clipboard: bool,
    #[serde(default = "default_true")]
    pub cad_smart_mode: bool,
    #[serde(default = "default_cad_apps")]
    pub cad_apps: Vec<String>,
    #[serde(default)]
    pub ota: OtaSnapshot,
    #[serde(default)]
    pub translate: TranslateSnapshot,
    pub macros: Vec<MacroEntry>,
    pub excluded_apps: Vec<String>,
    pub shift_left_apps: Vec<String>,
    pub status: HostStatus,
}

impl Default for UiSnapshot {
    fn default() -> Self {
        Self {
            vietnamese: true,
            theme: ThemeMode::System,
            ui_style: UiStyle::Paper,
            input_method: "telex".to_string(),
            modern_tone_placement: true,
            free_tone: true,
            auto_restore_english: true,
            fix_swapped_keys: true,
            w_to_u_horn: true,
            bracket_keys: false,
            toggle_hotkey: "ctrl_shift".to_string(),
            toggle_hotkey_custom: String::new(),
            compact_hotkey: default_compact_hotkey(),
            rescue_hotkey: "ctrl_shift_r".to_string(),
            convert_hotkey: default_convert_hotkey(),
            smart_case_hotkey: default_smart_case_hotkey(),
            short_finals: false,
            short_onsets: false,
            teencode: false,
            smart_switch: true,
            launch_at_login: false,
            code_mode: true,
            code_terminal_apps: default_code_terminal_apps(),
            terminal_pace_ms: default_terminal_pace_ms(),
            ghost_enabled: true,
            ghost_in_terminal: false,
            ghost_show_background: false,
            ghost_opacity: default_ghost_opacity(),
            private_mode: false,
            banking_strip_accents: false,
            process_remote_keys: true,
            tray_click_toggle: true,
            smart_brackets_enabled: true,
            auto_space_punctuation: true,
            capture_auto_copy: true,
            capture_region_hotkey: default_capture_region_hotkey(),
            capture_fullscreen_hotkey: default_capture_fullscreen_hotkey(),
            capture_record_hotkey: default_capture_record_hotkey(),
            clipboard_history_enabled: true,
            clipboard_hotkey: default_clipboard_hotkey(),
            clipboard_stack_hotkey: default_clipboard_stack_hotkey(),
            scanner_hotkey: default_scanner_hotkey(),
            auto_learn_enabled: true,
            smart_enter_enabled: true,
            accel_backspace_enabled: true,
            accel_backspace_speed: default_accel_backspace_speed(),
            ota_auto_check: true,
            learned_words: Vec::new(),
            vn_word_overrides: std::collections::BTreeMap::new(),
            english_autocorrect: true,
            grammar_engine: default_grammar_engine(),
            search_hotkey: default_search_hotkey(),
            browser_apps: default_browser_apps(),
            cad_auto_clipboard: true,
            cad_smart_mode: true,
            cad_apps: default_cad_apps(),
            ota: OtaSnapshot::default(),
            translate: TranslateSnapshot::default(),
            macros: Vec::new(),
            excluded_apps: Vec::new(),
            shift_left_apps: vec![
                "chrome".to_string(),
                "msedge".to_string(),
                "brave".to_string(),
                "firefox".to_string(),
                "coccoc".to_string(),
            ],
            status: HostStatus::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn assert_common_design_invariants(name: &str, html: &str) {
        let required_tokens = [
            // Light tokens
            "#F7F6F3",
            "#FFFFFF",
            "#EFEDE8",
            "#161614",
            "#5F5E58",
            "#E4E2DA",
            "#CECBC0",
            "#1B6B5A",
            "#155648",
            "#E5F2EE",
            "#B8322E",
            "#FBECEB",
            "#8F5B00",
            "#FBF3DC",
            // Dark tokens
            "#121210",
            "#1A1A17",
            "#23231F",
            "#F2F1EC",
            "#A3A198",
            "#2E2E29",
            "#42423B",
            "#45B59B",
            "#58C6AC",
            "#17302A",
            "#0D1412",
            "#E86A66",
            "#351B1A",
            "#E5B454",
            "#332711",
            // Theme, motion & IPC
            "data-theme",
            "prefers-color-scheme: dark",
            "prefers-reduced-motion: reduce",
            "overflow-x: clip",
            "window.__zgoPost",
            "window.__zgoReceive",
            "window.ipc.postMessage",
            "window.webkit.messageHandlers.zgo.postMessage",
        ];

        for needle in required_tokens {
            assert!(
                html.contains(needle),
                "{name} is missing required token/bridge: {needle}"
            );
        }

        let lower = html
            .to_ascii_lowercase()
            // Allow the W3C SVG XML namespace inside offline data:image/svg+xml URIs.
            .replace("xmlns='http://www.w3.org/2000/svg'", "")
            .replace("xmlns=\"http://www.w3.org/2000/svg\"", "");

        let banned_patterns = [
            "http://",
            "https://",
            "@import",
            "fonts.googleapis",
            "unpkg.com",
            "jsdelivr",
            "cdnjs",
            "font-family: inter",
            "'inter'",
            "\"inter\"",
            "'roboto'",
            "\"roboto\"",
            "'open sans'",
            "\"open sans\"",
            "shadow-md",
            "shadow-lg",
            "window.confirm(",
            "window.alert(",
        ];

        for item in banned_patterns {
            assert!(
                !lower.contains(item),
                "{name} contains banned pattern: {item}"
            );
        }

        // Absolutely no third-party product/engine/game references (case-insensitive).
        let banned_terms = [
            "ngosen",
            "bamboo",
            "xkey",
            "evkey",
            "unikey",
            "webview2",
            "gonhanh",
            "lunatranslator",
            "valorant",
            "cs2",
            "dota2",
            "lucian",
            "seokwoooo",
            "wezterm",
            "alacritty",
            "apple",
            ">harper<",
            "harper (",
            "trong autocad",
            "hỗ trợ autocad",
            "appload",
        ];

        for term in banned_terms {
            assert!(
                !lower.contains(term),
                "{name} contains forbidden third-party reference: {term}"
            );
        }

        // Guard against accidental emoji characters anywhere in the HTML bundle.
        for ch in html.chars() {
            let cp = ch as u32;
            let is_emoji = matches!(
                cp,
                0x1F300..=0x1FAFF | 0x2600..=0x26FF | 0x2700..=0x27BF | 0xFE0F
            );
            assert!(!is_emoji, "{name} contains emoji character U+{cp:04X}");
        }
    }

    #[test]
    fn ui_command_roundtrip_all_variants() {
        let cases = vec![
            (UiCommand::Ready, json!({ "cmd": "ready" })),
            (UiCommand::OpenCompact, json!({ "cmd": "open_compact" })),
            (UiCommand::OpenAdvanced, json!({ "cmd": "open_advanced" })),
            (
                UiCommand::UpdateConfig {
                    patch: json!({ "vietnamese": false, "input_method": "vni" }),
                },
                json!({
                    "cmd": "update_config",
                    "patch": { "vietnamese": false, "input_method": "vni" }
                }),
            ),
            (
                UiCommand::PreviewTyping {
                    raw: "tieengs Vieejt".to_string(),
                },
                json!({ "cmd": "preview_typing", "raw": "tieengs Vieejt" }),
            ),
            (
                UiCommand::ConvertClipboard {
                    from: "tcvn3".to_string(),
                    to: "unicode".to_string(),
                    case_mode: "keep".to_string(),
                    strip_diacritics: false,
                },
                json!({
                    "cmd": "convert_clipboard",
                    "from": "tcvn3",
                    "to": "unicode",
                    "case_mode": "keep",
                    "strip_diacritics": false
                }),
            ),
            (UiCommand::CheckUpdate, json!({ "cmd": "check_update" })),
            (UiCommand::InstallUpdate, json!({ "cmd": "install_update" })),
            (
                UiCommand::AddLearnedWord {
                    word: "zgo".to_string(),
                },
                json!({ "cmd": "add_learned_word", "word": "zgo" }),
            ),
            (
                UiCommand::RemoveLearnedWord {
                    word: "zgo".to_string(),
                },
                json!({ "cmd": "remove_learned_word", "word": "zgo" }),
            ),
            (
                UiCommand::ClearLearnedWords,
                json!({ "cmd": "clear_learned_words" }),
            ),
            (
                UiCommand::CheckEnglishGrammar {
                    text: "teh test".to_string(),
                },
                json!({ "cmd": "check_english_grammar", "text": "teh test" }),
            ),
            (
                UiCommand::RemoveVnOverride {
                    raw: "her".to_string(),
                },
                json!({ "cmd": "remove_vn_override", "raw": "her" }),
            ),
            (
                UiCommand::ClearVnOverrides,
                json!({ "cmd": "clear_vn_overrides" }),
            ),
            (
                UiCommand::ExportAutocadLisp,
                json!({ "cmd": "export_autocad_lisp" }),
            ),
            (UiCommand::OpenTranslate, json!({ "cmd": "open_translate" })),
            (
                UiCommand::OpenTranslateWithText {
                    text: "Hello".to_string(),
                },
                json!({ "cmd": "open_translate_with_text", "text": "Hello" }),
            ),
            (UiCommand::OpenSearch, json!({ "cmd": "open_search" })),
            (
                UiCommand::CopyText {
                    text: "Xin chào".to_string(),
                },
                json!({ "cmd": "copy_text", "text": "Xin chào" }),
            ),
            (
                UiCommand::PasteIntoTranslate,
                json!({ "cmd": "paste_into_translate" }),
            ),
            (
                UiCommand::SearchQuery {
                    query: "report".to_string(),
                    mode: "all".to_string(),
                    category: "pdf".to_string(),
                },
                json!({ "cmd": "search_query", "query": "report", "mode": "all", "category": "pdf" }),
            ),
            (
                UiCommand::SearchOpenFile {
                    path: "a.pdf".to_string(),
                    reveal_folder: true,
                },
                json!({ "cmd": "search_open_file", "path": "a.pdf", "reveal_folder": true }),
            ),
            (UiCommand::SearchReindex, json!({ "cmd": "search_reindex" })),
            (
                UiCommand::SearchUpdateConfig {
                    patch: json!({ "index_contents": false }),
                },
                json!({ "cmd": "search_update_config", "patch": { "index_contents": false } }),
            ),
            (
                UiCommand::UpdateTranslateConfig {
                    patch: json!({ "auto_clipboard": true }),
                },
                json!({ "cmd": "update_translate_config", "patch": { "auto_clipboard": true } }),
            ),
            (
                UiCommand::SetTranslateApiKey {
                    provider: "ai_openai_compat".to_string(),
                    api_key: "sk-demo".to_string(),
                },
                json!({ "cmd": "set_translate_api_key", "provider": "ai_openai_compat", "api_key": "sk-demo" }),
            ),
            (
                UiCommand::ClearTranslateApiKey {
                    provider: "ai_openai_compat".to_string(),
                },
                json!({ "cmd": "clear_translate_api_key", "provider": "ai_openai_compat" }),
            ),
            (
                UiCommand::TranslateText {
                    text: "Hello".to_string(),
                    source_lang: "auto".to_string(),
                    target_lang: "vi".to_string(),
                    show_overlay: false,
                },
                json!({
                    "cmd": "translate_text",
                    "text": "Hello",
                    "source_lang": "auto",
                    "target_lang": "vi",
                    "show_overlay": false
                }),
            ),
            (
                UiCommand::TranslateClipboard,
                json!({ "cmd": "translate_clipboard" }),
            ),
            (
                UiCommand::CaptureOcrTranslate,
                json!({ "cmd": "capture_ocr_translate" }),
            ),
            (
                UiCommand::SpeakText {
                    text: "Xin chào".to_string(),
                    lang: "vi".to_string(),
                },
                json!({ "cmd": "speak_text", "text": "Xin chào", "lang": "vi" }),
            ),
            (UiCommand::StopSpeaking, json!({ "cmd": "stop_speaking" })),
            (
                UiCommand::ClearTranslateHistory,
                json!({ "cmd": "clear_translate_history" }),
            ),
            (UiCommand::ResetDefaults, json!({ "cmd": "reset_defaults" })),
            (
                UiCommand::OpenConfigFolder,
                json!({ "cmd": "open_config_folder" }),
            ),
            (UiCommand::ReinstallHook, json!({ "cmd": "reinstall_hook" })),
            (UiCommand::QuitApp, json!({ "cmd": "quit_app" })),
        ];

        for (cmd, expected_json) in cases {
            let serialized = serde_json::to_value(&cmd).expect("serialize command");
            assert_eq!(serialized, expected_json);
            let decoded: UiCommand =
                serde_json::from_value(serialized).expect("deserialize command");
            assert_eq!(decoded, cmd);
        }
    }

    #[test]
    fn ui_snapshot_roundtrip_default() {
        let mut snapshot = UiSnapshot::default();
        snapshot.macros.push(MacroEntry {
            id: "m1".to_string(),
            trigger: "gv".to_string(),
            replacement: "giảng viên".to_string(),
            enabled: true,
        });
        snapshot.excluded_apps.push("game.exe".to_string());
        snapshot.learned_words.push("tiếng Việt".to_string());

        let json_str = serde_json::to_string(&snapshot).expect("serialize snapshot");
        let parsed: UiSnapshot = serde_json::from_str(&json_str).expect("deserialize snapshot");
        assert_eq!(parsed, snapshot);
        assert_eq!(parsed.theme, ThemeMode::System);
        assert_eq!(parsed.ui_style, UiStyle::Paper);
        assert_eq!(parsed.compact_hotkey, "ctrl_shift_z");
        assert_eq!(parsed.convert_hotkey, "ctrl_shift_f6");
        assert_eq!(parsed.smart_case_hotkey, "ctrl_shift_a");
        assert_eq!(parsed.status.engine, "zGo Core");
        assert_eq!(parsed.status.app_profile, "normal");
        assert_eq!(parsed.ota.state, "idle");
        assert_eq!(parsed.ota.current_version, env!("CARGO_PKG_VERSION"));
        assert_eq!(parsed.accel_backspace_speed, 3);
        assert_eq!(parsed.terminal_pace_ms, 4);
    }

    #[test]
    fn compact_html_satisfies_invariants_and_ipc() {
        assert_common_design_invariants("COMPACT_HTML", COMPACT_HTML);
        for needle in [
            env!("CARGO_PKG_VERSION"),
            "open_advanced",
            "convert_clipboard",
            "check_update",
            "install_update",
            "capture_ocr_translate",
            "open_translate",
            "open_search",
            "open_capture",
            "open_clipboard",
            "btn-top-translate",
            "max-width: 380px",
            "english_autocorrect",
            "ghost_enabled",
            "btn-theme-cycle",
            "btn-style-toggle",
            "data-style",
            "prefers-reduced-transparency: reduce",
            "is-native-liquid",
            "botbar",
            "ota-dot",
            "tip-bar",
        ] {
            assert!(
                COMPACT_HTML.contains(needle),
                "COMPACT_HTML is missing required feature: {needle}"
            );
        }
    }

    #[test]
    fn settings_html_satisfies_invariants_and_features() {
        assert_common_design_invariants("SETTINGS_HTML", SETTINGS_HTML);
        for needle in [
            "Hallmark · pre-emit critique:",
            env!("CARGO_PKG_VERSION"),
            "zGo Core",
            "bindAutoHideScrollbar",
            "is-scrolling",
            "::-webkit-scrollbar",
            "scrollbar-color",
            "preview_typing",
            "convert_clipboard",
            "check_update",
            "install_update",
            "ota-corner-fab",
            "add_learned_word",
            "remove_learned_word",
            "clear_learned_words",
            "terminal_pace_ms",
            "code_terminal_apps",
            "accel_backspace_speed",
            "smart_enter_enabled",
            "ghost_enabled",
            "ghost_in_terminal",
            "ghost_show_background",
            "ghost_opacity",
            "private_mode",
            "banking_strip_accents",
            "auto_learn_enabled",
            "ota_auto_check",
            "update_translate_config",
            "sw-tr-sel-icon",
            "capture_ocr_translate",
            "set_translate_api_key",
            "clear_translate_history",
            "sw-tray-click-toggle",
            "sw-process-remote-keys",
            "sw-smart-brackets",
            "sw-auto-space-punct",
            "sw-capture-auto-copy",
            "sw-clipboard-history",
            "open_capture",
            "open_clipboard",
            "reset_defaults",
            "open_config_folder",
            "reinstall_hook",
            "quit_app",
            "Làm mới bộ bắt phím",
            "data-style",
            "prefers-reduced-transparency: reduce",
            "tab-keyboard",
            "pane-keyboard",
            "hk-rec-slot",
            "btn-open-compact",
            "open_compact",
            "hk-conflict-banner",
            "Global",
            "Local",
            "mới: hoà, thuý",
        ] {
            assert!(
                SETTINGS_HTML.contains(needle),
                "SETTINGS_HTML is missing required feature: {needle}"
            );
        }
        assert!(
            !SETTINGS_HTML.contains("id=\"tr-input\""),
            "SETTINGS_HTML must not contain the removed inline translate input box"
        );
        assert!(
            !SETTINGS_HTML.contains("id=\"sel-toggle-hotkey\""),
            "SETTINGS_HTML must replace preset hotkey dropdowns with inline recorders"
        );
    }

    #[test]
    fn scanner_html_satisfies_invariants() {
        assert_common_design_invariants("SCANNER_HTML", SCANNER_HTML);
        let lower = SCANNER_HTML.to_ascii_lowercase();
        for forbidden in [
            "camscanner",
            "google lens",
            "mineru",
            "docling",
            "paddleocr",
            "openai",
            "gemini",
            "claude",
            "ollama",
            "openrouter",
            "codex",
            "tesseract",
            "vietocr",
        ] {
            assert!(
                !lower.contains(forbidden),
                "SCANNER_HTML contains forbidden third-party reference: {forbidden}"
            );
        }
        for needle in [
            "scanner_status",
            "scanner_set_privacy_mode",
            "scanner_pick_files",
            "scanner_page_preview",
            "scanner_apply_recipe",
            "scanner_auto_quad",
            "scanner_auto_deskew",
            "scanner_run_ocr",
            "scanner_export_document",
            "scanner_compile_schema",
            "scanner_run_extraction",
            "scanner_export_extract_xlsx",
            "send_scanner_to_capture",
            "files_dropped",
        ] {
            assert!(
                SCANNER_HTML.contains(needle),
                "SCANNER_HTML missing IPC hook: {needle}"
            );
        }
    }

    #[test]
    fn capture_and_clipboard_html_satisfy_invariants() {
        assert_common_design_invariants("CAPTURE_HTML", CAPTURE_HTML);
        for needle in [
            "capture_region",
            "capture_fullscreen",
            "capture_start_recording",
            "capture_stop_recording",
            "copy_image_png",
            "save_capture_file",
            "ocr_image_png",
            "open_capture_folder",
            "data-style",
            "prefers-reduced-transparency: reduce",
        ] {
            assert!(
                CAPTURE_HTML.contains(needle),
                "CAPTURE_HTML missing: {needle}"
            );
        }

        assert_common_design_invariants("CLIPBOARD_HTML", CLIPBOARD_HTML);
        for needle in [
            "clipboard_query",
            "clipboard_paste",
            "clipboard_paste_merged",
            "clipboard_pop_stack",
            "clipboard_mutate",
            "clipboard_open_in_capture",
            "clipboard_ocr_image",
            "data-style",
            "prefers-reduced-transparency: reduce",
        ] {
            assert!(
                CLIPBOARD_HTML.contains(needle),
                "CLIPBOARD_HTML missing: {needle}"
            );
        }
    }

    #[test]
    fn translate_and_search_html_satisfy_invariants() {
        assert_common_design_invariants("TRANSLATE_HTML", TRANSLATE_HTML);
        for needle in [
            "zGo Dịch",
            "translate_text",
            "paste_into_translate",
            "copy_text",
            "check_english_grammar",
            "capture_ocr_translate",
            "open_search",
            "btn-swap",
            "gm-harper",
            "data-style",
            "prefers-reduced-transparency: reduce",
        ] {
            assert!(
                TRANSLATE_HTML.contains(needle),
                "TRANSLATE_HTML missing: {needle}"
            );
        }

        assert_common_design_invariants("SEARCH_HTML", SEARCH_HTML);
        for needle in [
            "search_query",
            "search_open_file",
            "search_reindex",
            "search_update_config",
            "open_translate_with_text",
            "did_you_mean",
            "alt_shift_space",
            "data-style",
            "prefers-reduced-transparency: reduce",
        ] {
            assert!(
                SEARCH_HTML.contains(needle),
                "SEARCH_HTML missing: {needle}"
            );
        }

        assert_common_design_invariants("PERMISSIONS_HTML", PERMISSIONS_HTML);
        for needle in [
            "open_perm_accessibility",
            "open_perm_input",
            "open_perm_screen",
            "reveal_app_in_finder",
            "refresh_permissions",
            "finish_permissions",
            "System &amp; App Protection Override",
            "data-style",
            "prefers-reduced-transparency: reduce",
        ] {
            assert!(
                PERMISSIONS_HTML.contains(needle),
                "PERMISSIONS_HTML missing: {needle}"
            );
        }
    }

    #[test]
    fn app_icon_svg_is_valid_inline_svg() {
        assert!(APP_ICON_SVG.contains("<svg"));
        assert!(APP_ICON_SVG.contains("viewBox=\"0 0 64 64\""));
        assert!(APP_ICON_SVG.contains("#1B6B5A"));
        assert!(APP_ICON_SVG.contains("#F7F6F3"));
        assert!(APP_ICON_SVG.contains("M42.4 17.6"));
    }
}
