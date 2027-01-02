use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use ngosen_bamboo::typing::LetterCase;
use serde::{Deserialize, Serialize};

use crate::error::CoreError;
use crate::syllable::is_valid_vn_syllable;

/// Default excluded process names / bundle IDs (lowercase) where Vietnamese typing is bypassed.
///
/// Entries ending with `*` perform prefix matching (e.g. `"ultraviewer*"`).
pub const DEFAULT_EXCLUDED_APPS: &[&str] = &[
    "mstsc.exe",
    "rustdesk.exe",
    "anydesk.exe",
    "teamviewer.exe",
    "parsec.exe",
    "ultraviewer*",
    "skypc*",
    "todesk*",
    "sunloginclient.exe",
    "deskin*",
    "vncviewer.exe",
    "nomachine.exe",
    "nxplayer.exe",
    "moonlight.exe",
    "splashtop*",
    "screenconnect*",
    "com.carriez.rustdesk",
    "com.teamviewer.teamviewer",
    "com.philandro.anydesk",
    "com.microsoft.rdc.macos",
    "com.apple.remotedesktop",
    "com.parsecgaming.parsec",
    "com.realvnc.vncviewer",
    "com.youqu.todesk",
    "com.zuler.deskin",
    "com.oray.sunloginc",
    "com.nomachine.nxplayer",
    "com.p5sys.jump.mac.viewer",
    "com.splashtop.personal",
    "com.edovia.screens5",
    "com.skypc*",
    "vn.skypc*",
    "com.ultraviewer*",
    "valorant-win64-shipping.exe",
    "cs2.exe",
    "dota2.exe",
];

/// Default browser process names (lowercase) using [`AppProfile::BrowserOmnibox`] (paced `VK_BACK`).
pub const DEFAULT_BROWSER_APPS: &[&str] = &[
    "chrome.exe",
    "msedge.exe",
    "brave.exe",
    "firefox.exe",
    "coccoc.exe",
    "browser.exe",
    "arc.exe",
    "opera.exe",
    "vivaldi.exe",
    "chromium.exe",
    "com.apple.safari",
    "com.google.chrome",
    "com.microsoft.edgemac",
    "com.brave.browser",
    "org.mozilla.firefox",
    "com.coccoc.coccoc",
    "company.thebrowser.browser",
    "com.operasoftware.opera",
    "com.vivaldi.vivaldi",
    "org.chromium.chromium",
];

/// Default legacy apps (lowercase) using `Shift+Left` selection replacement.
///
/// Empty by default because modern browser chat/contenteditable editors drop or lag on `Shift+Left`.
pub const DEFAULT_SHIFT_LEFT_APPS: &[&str] = &[];

/// Default CAD process names (lowercase) using [`AppProfile::CadClipboard`].
pub const DEFAULT_CAD_APPS: &[&str] = &[
    "acad.exe",
    "acadlt.exe",
    "bricscad.exe",
    "zwcad.exe",
    "gstarcad.exe",
];

/// Default terminal and IDE process names / bundle IDs (lowercase) using [`AppProfile::CodeTerminal`].
pub const DEFAULT_CODE_TERMINAL_APPS: &[&str] = &[
    "windowsterminal.exe",
    "wt.exe",
    "powershell.exe",
    "pwsh.exe",
    "cmd.exe",
    "alacritty.exe",
    "wezterm-gui.exe",
    "mintty.exe",
    "code.exe",
    "cursor.exe",
    "windsurf.exe",
    "idea64.exe",
    "rustrover64.exe",
    "clion64.exe",
    "pycharm64.exe",
    "webstorm64.exe",
    "zed.exe",
    "zdr.exe",
    "com.apple.terminal",
    "com.googlecode.iterm2",
    "dev.warp.warp-stable",
    "com.microsoft.vscode",
    "com.todesktop.230313mzl4w4u92",
    "dev.zed.zed",
    "conhost.exe",
    "openconsole.exe",
    "kitty.exe",
    "tabby.exe",
    "hyper.exe",
    "com.mitchellh.ghostty",
    "net.kovidgoyal.kitty",
    "org.alacritty",
    "com.github.wez.wezterm",
    "co.zeit.hyper",
    "org.tabby",
    "com.exafunction.windsurf",
    "com.jetbrains.intellij",
    "com.jetbrains.intellij.ce",
    "com.jetbrains.pycharm",
    "com.jetbrains.webstorm",
    "com.jetbrains.rustrover",
    "com.jetbrains.clion",
    "com.jetbrains.goland",
    "com.google.android.studio",
    "com.apple.dt.xcode",
];

/// Current [`AppConfig::schema_version`]. Bump when built-in app lists gain entries that existing
/// installs should receive once.
pub const CONFIG_SCHEMA_VERSION: u32 = 3;

/// Default GitHub repository used for OTA release checks.
pub const DEFAULT_OTA_REPO: &str = "magicxlll/zGo";

/// Supported global hotkey presets for the instant file & content search window.
pub const SEARCH_HOTKEY_PRESETS: &[&str] = &[
    "alt_shift_space",
    "ctrl_shift_f",
    "ctrl_alt_space",
    "alt_space",
    "none",
];

/// Supported global hotkey presets for opening the compact quick menu.
pub const COMPACT_HOTKEY_PRESETS: &[&str] = &["ctrl_shift_z", "alt_shift_z", "ctrl_alt_m", "none"];

/// Supported global hotkey presets for rescuing the last composed word.
pub const RESCUE_HOTKEY_PRESETS: &[&str] = &["ctrl_shift_r", "ctrl_alt_z", "shift_esc", "none"];

/// Supported global hotkey presets for converting clipboard encoding.
pub const CONVERT_HOTKEY_PRESETS: &[&str] = &["ctrl_shift_f6", "ctrl_alt_c", "none"];

/// Supported global hotkey presets for cycling smart letter case of the active selection.
pub const SMART_CASE_HOTKEY_PRESETS: &[&str] = &["ctrl_shift_a", "shift_a", "alt_shift_a", "none"];

/// Supported global hotkey presets for region screenshot capture.
pub const CAPTURE_REGION_HOTKEY_PRESETS: &[&str] =
    &["alt_shift_c", "ctrl_shift_s", "ctrl_alt_c", "none"];

/// Supported global hotkey presets for fullscreen screenshot capture.
pub const CAPTURE_FULLSCREEN_HOTKEY_PRESETS: &[&str] = &["alt_shift_f", "ctrl_alt_f", "none"];

/// Supported global hotkey presets for screen video recording toggle.
pub const CAPTURE_RECORD_HOTKEY_PRESETS: &[&str] = &["alt_shift_r", "ctrl_alt_r", "none"];

/// Supported global hotkey presets for opening the Super Clipboard window.
pub const CLIPBOARD_HOTKEY_PRESETS: &[&str] = &[
    "ctrl_shift_v",
    "alt_shift_v",
    "ctrl_backtick",
    "alt_v",
    "none",
];

/// Supported global hotkey presets for popping the next item in the Clipboard paste stack.
pub const CLIPBOARD_STACK_HOTKEY_PRESETS: &[&str] = &["ctrl_shift_b", "alt_shift_b", "none"];

/// UI surface material style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum UiStyle {
    #[default]
    Paper,
    Liquid,
}

/// English grammar checking backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GrammarEngineMode {
    #[default]
    Basic,
    Harper,
}

/// Active application profile controlling composition guards and injection pacing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AppProfile {
    #[default]
    Normal,
    BrowserOmnibox,
    CodeTerminal,
    CadClipboard,
}

/// UI theme preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

/// Supported Vietnamese input methods.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum InputMethod {
    #[default]
    Telex,
    Vni,
    SimpleTelex,
    TelexW,
    Viqr,
}

impl InputMethod {
    /// Returns the exact preset name accepted by `ngosen_bamboo::typing::INPUT_METHODS`.
    ///
    /// Note: `ngosen-bamboo` does not expose separate `"Simple Telex"` or `"Telex W"` names in
    /// `INPUT_METHODS`, so both map to `"Telex"` and are differentiated via `w2u` and `brackets`
    /// settings when constructing `ngosen_bamboo::typing::Settings`.
    pub const fn as_bamboo_name(&self) -> &'static str {
        match self {
            Self::Telex | Self::SimpleTelex | Self::TelexW => "Telex",
            Self::Vni => "VNI",
            Self::Viqr => "VIQR",
        }
    }
}

/// Global hotkey preset for toggling Vietnamese / English mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ToggleHotkey {
    #[default]
    CtrlShift,
    AltZ,
    AltShift,
}

/// Letter-casing mode applied during clipboard text conversion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CaseMode {
    #[default]
    Keep,
    Upper,
    Lower,
    Sentence,
    Title,
}

impl CaseMode {
    /// Converts this casing mode into `ngosen_bamboo::typing::LetterCase`.
    pub const fn as_bamboo_case(&self) -> LetterCase {
        match self {
            Self::Keep => LetterCase::Keep,
            Self::Upper => LetterCase::Upper,
            Self::Lower => LetterCase::Lower,
            Self::Sentence => LetterCase::Sentence,
            Self::Title => LetterCase::Title,
        }
    }
}

/// User-defined text expansion macro.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MacroEntry {
    pub id: String,
    pub trigger: String,
    pub replacement: String,
    pub enabled: bool,
}

impl Default for MacroEntry {
    fn default() -> Self {
        Self {
            id: String::new(),
            trigger: String::new(),
            replacement: String::new(),
            enabled: true,
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_excluded_apps() -> Vec<String> {
    DEFAULT_EXCLUDED_APPS
        .iter()
        .map(|s| (*s).to_string())
        .collect()
}

fn default_browser_apps() -> Vec<String> {
    DEFAULT_BROWSER_APPS
        .iter()
        .map(|s| (*s).to_string())
        .collect()
}

fn default_shift_left_apps() -> Vec<String> {
    DEFAULT_SHIFT_LEFT_APPS
        .iter()
        .map(|s| (*s).to_string())
        .collect()
}

fn default_cad_apps() -> Vec<String> {
    DEFAULT_CAD_APPS.iter().map(|s| (*s).to_string()).collect()
}

fn default_code_terminal_apps() -> Vec<String> {
    DEFAULT_CODE_TERMINAL_APPS
        .iter()
        .map(|s| (*s).to_string())
        .collect()
}

fn default_terminal_pace_ms() -> u32 {
    2
}

fn default_accel_backspace_speed() -> u8 {
    3
}

fn default_ghost_opacity() -> u8 {
    65
}

fn default_ota_repo() -> String {
    DEFAULT_OTA_REPO.to_string()
}

fn schema_unversioned() -> u32 {
    0
}

/// Appends built-in entries missing from a user list, keeping user order and additions.
fn merge_missing(list: &mut Vec<String>, builtin: &[&str]) {
    for entry in builtin {
        if !list.iter().any(|e| normalize_app_id(e) == *entry) {
            list.push((*entry).to_string());
        }
    }
}

fn default_search_hotkey() -> String {
    "alt_shift_space".to_string()
}

fn default_compact_hotkey() -> String {
    "ctrl_shift_z".to_string()
}

fn default_rescue_hotkey() -> String {
    "ctrl_shift_r".to_string()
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

/// Persistent application configuration for zGo v2.
///
/// Every field carries a serde default so older or partial JSON files load safely.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub input_method: InputMethod,
    #[serde(default = "default_true")]
    pub modern_tone: bool,
    #[serde(default = "default_true")]
    pub free_tone: bool,
    #[serde(default = "default_true")]
    pub restore_non_vn: bool,
    /// Fixes two neighbouring keys typed in the wrong order (`nawgn` for `năng`).
    #[serde(default = "default_true")]
    pub fix_swapped_keys: bool,
    #[serde(default = "default_true")]
    pub w2u: bool,
    pub brackets: bool,
    pub short_finals: bool,
    pub short_onsets: bool,
    pub teencode: bool,
    #[serde(default = "default_true")]
    pub smart_switch: bool,
    pub launch_at_login: bool,
    pub toggle_hotkey: ToggleHotkey,
    /// Optional custom recorded global hotkey slug for toggling Vietnamese / English.
    /// When empty, `toggle_hotkey` preset is used.
    #[serde(default)]
    pub toggle_hotkey_custom: String,
    pub theme: ThemeMode,
    #[serde(default)]
    pub ui_style: UiStyle,
    #[serde(default = "default_compact_hotkey")]
    pub compact_hotkey: String,
    #[serde(default = "default_rescue_hotkey")]
    pub rescue_hotkey: String,
    #[serde(default = "default_convert_hotkey")]
    pub convert_hotkey: String,
    #[serde(default = "default_smart_case_hotkey")]
    pub smart_case_hotkey: String,
    pub macros: Vec<MacroEntry>,
    #[serde(default = "default_excluded_apps")]
    pub excluded_apps: Vec<String>,
    #[serde(default = "default_browser_apps")]
    pub browser_apps: Vec<String>,
    #[serde(default = "default_shift_left_apps")]
    pub shift_left_apps: Vec<String>,
    #[serde(default = "default_true")]
    pub cad_auto_clipboard: bool,
    #[serde(default = "default_true")]
    pub cad_smart_mode: bool,
    #[serde(default = "default_cad_apps")]
    pub cad_apps: Vec<String>,
    #[serde(default)]
    pub vn_word_overrides: BTreeMap<String, String>,
    #[serde(default = "default_true")]
    pub english_autocorrect: bool,
    #[serde(default)]
    pub grammar_engine: GrammarEngineMode,
    #[serde(default = "default_search_hotkey")]
    pub search_hotkey: String,
    pub app_lang_memory: BTreeMap<String, bool>,
    #[serde(default = "default_true")]
    pub code_mode: bool,
    #[serde(default = "default_code_terminal_apps")]
    pub code_terminal_apps: Vec<String>,
    #[serde(default = "default_terminal_pace_ms")]
    pub terminal_pace_ms: u32,
    #[serde(default = "default_true")]
    pub ghost_enabled: bool,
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
    #[serde(default = "default_ota_repo")]
    pub ota_repo: String,
    /// Show ghost suggestions inside terminal emulators (off so `Tab` always reaches the shell).
    pub ghost_in_terminal: bool,
    /// Draw a subtle rounded card background behind inline ghost suggestions (off = floating text only).
    #[serde(default)]
    pub ghost_show_background: bool,
    /// Opacity percentage (`15..=100`) for inline ghost suggestions.
    #[serde(default = "default_ghost_opacity")]
    pub ghost_opacity: u8,
    /// Suspends suggestions and learning everywhere until switched off.
    pub private_mode: bool,
    /// Extra banking host suffixes on top of the built-in list.
    pub banking_hosts: Vec<String>,
    /// Emit unaccented text on banking pages (transfer memos reject diacritics).
    pub banking_strip_accents: bool,
    /// Allow processing non-`VK_PACKET` injected keystrokes from remote desktop servers on host.
    #[serde(default = "default_true")]
    pub process_remote_keys: bool,
    /// Single-click tray icon toggles EN/VI quickly; double-click opens compact menu.
    #[serde(default = "default_true")]
    pub tray_click_toggle: bool,
    /// Auto-pair brackets/quotes (`()`, `""`, `{}`, `[]`, `''`, `` `` ``) with Tab jump-out.
    #[serde(default = "default_true")]
    pub smart_brackets_enabled: bool,
    /// Auto-insert a trailing space after punctuation (`.`, `,`, `;`, `:`, `!`, `?`).
    #[serde(default = "default_true")]
    pub auto_space_punctuation: bool,
    /// Automatically copy captured screenshots into the system clipboard.
    #[serde(default = "default_true")]
    pub capture_auto_copy: bool,
    #[serde(default = "default_capture_region_hotkey")]
    pub capture_region_hotkey: String,
    #[serde(default = "default_capture_fullscreen_hotkey")]
    pub capture_fullscreen_hotkey: String,
    #[serde(default = "default_capture_record_hotkey")]
    pub capture_record_hotkey: String,
    /// Persist local clipboard history across restarts (Super Clipboard).
    #[serde(default = "default_true")]
    pub clipboard_history_enabled: bool,
    #[serde(default = "default_clipboard_hotkey")]
    pub clipboard_hotkey: String,
    #[serde(default = "default_clipboard_stack_hotkey")]
    pub clipboard_stack_hotkey: String,
    #[serde(default = "default_scanner_hotkey")]
    pub scanner_hotkey: String,
    /// Built-in list migration marker; absent (`0`) in files written before v0.0.7.
    #[serde(default = "schema_unversioned")]
    pub schema_version: u32,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            input_method: InputMethod::Telex,
            modern_tone: true,
            free_tone: true,
            restore_non_vn: true,
            fix_swapped_keys: true,
            w2u: true,
            brackets: false,
            short_finals: false,
            short_onsets: false,
            teencode: false,
            smart_switch: true,
            launch_at_login: false,
            toggle_hotkey: ToggleHotkey::CtrlShift,
            toggle_hotkey_custom: String::new(),
            theme: ThemeMode::System,
            ui_style: UiStyle::Paper,
            compact_hotkey: default_compact_hotkey(),
            rescue_hotkey: default_rescue_hotkey(),
            convert_hotkey: default_convert_hotkey(),
            smart_case_hotkey: default_smart_case_hotkey(),
            macros: Vec::new(),
            excluded_apps: default_excluded_apps(),
            browser_apps: default_browser_apps(),
            shift_left_apps: default_shift_left_apps(),
            cad_auto_clipboard: true,
            cad_smart_mode: true,
            cad_apps: default_cad_apps(),
            vn_word_overrides: BTreeMap::new(),
            english_autocorrect: true,
            grammar_engine: GrammarEngineMode::Basic,
            search_hotkey: default_search_hotkey(),
            app_lang_memory: BTreeMap::new(),
            code_mode: true,
            code_terminal_apps: default_code_terminal_apps(),
            terminal_pace_ms: default_terminal_pace_ms(),
            ghost_enabled: true,
            auto_learn_enabled: true,
            smart_enter_enabled: true,
            accel_backspace_enabled: true,
            accel_backspace_speed: default_accel_backspace_speed(),
            ota_auto_check: true,
            ota_repo: default_ota_repo(),
            ghost_in_terminal: false,
            ghost_show_background: false,
            ghost_opacity: default_ghost_opacity(),
            private_mode: false,
            banking_hosts: Vec::new(),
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
            schema_version: CONFIG_SCHEMA_VERSION,
        }
    }
}

/// Terminals proper, without the IDEs of [`DEFAULT_CODE_TERMINAL_APPS`]: these take commands.
const TERMINAL_APPS: &[&str] = &[
    "windowsterminal.exe",
    "wt.exe",
    "powershell.exe",
    "pwsh.exe",
    "cmd.exe",
    "alacritty.exe",
    "wezterm-gui.exe",
    "mintty.exe",
];

/// Whether Vietnamese is on after switching between two applications.
///
/// A terminal always starts in English. `before_terminal` carries the language used before it, so
/// that an application without a remembered language does not inherit English from the terminal.
pub fn language_on_app_switch(
    from: &str,
    to: &str,
    current: bool,
    remembered: Option<bool>,
    before_terminal: &mut Option<bool>,
) -> bool {
    let is_terminal = |app: &str| TERMINAL_APPS.contains(&normalize_app_id(app).as_str());
    if is_terminal(to) {
        if !is_terminal(from) {
            *before_terminal = Some(current);
        }
        return false;
    }
    let before = before_terminal.take();
    remembered.or(before).unwrap_or(current)
}

/// Normalizes an application identifier or path to a lowercase basename.
fn normalize_app_id(app_id: &str) -> String {
    let trimmed = app_id.trim();
    let basename = trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed);
    basename.to_ascii_lowercase()
}

/// Matches a normalized app ID against an exact entry or trailing-wildcard pattern (`prefix*`).
pub fn matches_app_pattern(entry: &str, normalized_app: &str) -> bool {
    let pat = normalize_app_id(entry);
    if pat.is_empty() || normalized_app.is_empty() {
        return false;
    }
    if let Some(prefix) = pat.strip_suffix('*') {
        !prefix.is_empty() && normalized_app.starts_with(prefix)
    } else {
        pat == normalized_app
    }
}

/// Canonical list of supported non-modifier key tokens for recorded hotkeys.
pub fn is_valid_hotkey_key_token(token: &str) -> bool {
    if token.len() == 1 {
        let b = token.as_bytes()[0];
        return b.is_ascii_lowercase() || b.is_ascii_digit();
    }
    if let Some(rest) = token.strip_prefix('f')
        && let Ok(n) = rest.parse::<u8>()
    {
        return (1..=12).contains(&n) && rest == n.to_string();
    }
    matches!(
        token,
        "space"
            | "esc"
            | "tab"
            | "enter"
            | "backspace"
            | "delete"
            | "insert"
            | "home"
            | "end"
            | "pageup"
            | "pagedown"
            | "up"
            | "down"
            | "left"
            | "right"
            | "backtick"
            | "minus"
            | "equal"
            | "lbracket"
            | "rbracket"
            | "backslash"
            | "semicolon"
            | "quote"
            | "comma"
            | "period"
            | "slash"
    )
}

/// Normalizes a user-recorded hotkey slug (e.g. `shift_ctrl_k` -> `ctrl_shift_k`).
///
/// Accepts `"none"`, modifier-only toggle chords (`"ctrl_shift"`, `"alt_shift"`), or 1–3
/// modifiers (`ctrl`, `shift`, `alt`) followed by a valid key token.
pub fn normalize_hotkey_slug(raw: &str) -> Option<String> {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    if lower == "none" {
        return Some("none".to_string());
    }
    if lower == "ctrl_shift" || lower == "alt_shift" {
        return Some(lower);
    }

    let mut has_ctrl = false;
    let mut has_shift = false;
    let mut has_alt = false;
    let mut key: Option<&str> = None;

    for part in lower.split('_') {
        match part {
            "ctrl" | "control" => {
                if has_ctrl {
                    return None;
                }
                has_ctrl = true;
            }
            "shift" => {
                if has_shift {
                    return None;
                }
                has_shift = true;
            }
            "alt" | "option" | "opt" => {
                if has_alt {
                    return None;
                }
                has_alt = true;
            }
            "escape" => {
                if key.is_some() {
                    return None;
                }
                key = Some("esc");
            }
            "grave" => {
                if key.is_some() {
                    return None;
                }
                key = Some("backtick");
            }
            "return" => {
                if key.is_some() {
                    return None;
                }
                key = Some("enter");
            }
            other => {
                if key.is_some() || !is_valid_hotkey_key_token(other) {
                    return None;
                }
                key = Some(other);
            }
        }
    }

    let key = key?;
    if !(has_ctrl || has_shift || has_alt) {
        return None;
    }

    let mut parts = Vec::with_capacity(4);
    if has_ctrl {
        parts.push("ctrl");
    }
    if has_alt {
        parts.push("alt");
    }
    if has_shift {
        parts.push("shift");
    }
    parts.push(key);
    Some(parts.join("_"))
}

/// Returns `true` if `raw` is a valid global hotkey slug (preset or user-recorded).
pub fn is_valid_hotkey_slug(raw: &str) -> bool {
    normalize_hotkey_slug(raw).is_some()
}

fn sanitize_hotkey(val: &mut String, _presets: &[&str], default_fn: fn() -> String) {
    match normalize_hotkey_slug(val) {
        Some(norm) => *val = norm,
        None => *val = default_fn(),
    }
}

/// Returns pairs of conflicting hotkey action identifiers `(action_a, action_b, normalized_slug)`.
pub fn find_hotkey_conflicts(entries: &[(&str, &str)]) -> Vec<(String, String, String)> {
    let mut seen: Vec<(&str, String)> = Vec::with_capacity(entries.len());
    let mut conflicts = Vec::new();
    for &(id, raw) in entries {
        let Some(norm) = normalize_hotkey_slug(raw) else {
            continue;
        };
        if norm == "none" {
            continue;
        }
        if let Some((prev_id, _)) = seen.iter().find(|(_, s)| s == &norm) {
            conflicts.push(((*prev_id).to_string(), id.to_string(), norm));
        } else {
            seen.push((id, norm));
        }
    }
    conflicts
}

impl AppConfig {
    /// Clamps numeric settings into their supported bounds.
    pub fn sanitize(&mut self) {
        self.terminal_pace_ms = self.terminal_pace_ms.clamp(0, 15);
        self.accel_backspace_speed = self.accel_backspace_speed.clamp(1, 5);
        self.ghost_opacity = self.ghost_opacity.clamp(15, 100);
        if self.ota_repo.trim().is_empty() {
            self.ota_repo = default_ota_repo();
        }
        let tc_trimmed = self.toggle_hotkey_custom.trim().to_string();
        if tc_trimmed.is_empty() {
            self.toggle_hotkey_custom.clear();
        } else if let Some(norm) = normalize_hotkey_slug(&tc_trimmed) {
            self.toggle_hotkey_custom = norm;
        } else {
            self.toggle_hotkey_custom.clear();
        }
        sanitize_hotkey(
            &mut self.search_hotkey,
            SEARCH_HOTKEY_PRESETS,
            default_search_hotkey,
        );
        sanitize_hotkey(
            &mut self.compact_hotkey,
            COMPACT_HOTKEY_PRESETS,
            default_compact_hotkey,
        );
        sanitize_hotkey(
            &mut self.rescue_hotkey,
            RESCUE_HOTKEY_PRESETS,
            default_rescue_hotkey,
        );
        sanitize_hotkey(
            &mut self.convert_hotkey,
            CONVERT_HOTKEY_PRESETS,
            default_convert_hotkey,
        );
        sanitize_hotkey(
            &mut self.smart_case_hotkey,
            SMART_CASE_HOTKEY_PRESETS,
            default_smart_case_hotkey,
        );
        sanitize_hotkey(
            &mut self.capture_region_hotkey,
            CAPTURE_REGION_HOTKEY_PRESETS,
            default_capture_region_hotkey,
        );
        sanitize_hotkey(
            &mut self.capture_fullscreen_hotkey,
            CAPTURE_FULLSCREEN_HOTKEY_PRESETS,
            default_capture_fullscreen_hotkey,
        );
        sanitize_hotkey(
            &mut self.capture_record_hotkey,
            CAPTURE_RECORD_HOTKEY_PRESETS,
            default_capture_record_hotkey,
        );
        sanitize_hotkey(
            &mut self.clipboard_hotkey,
            CLIPBOARD_HOTKEY_PRESETS,
            default_clipboard_hotkey,
        );
        sanitize_hotkey(
            &mut self.clipboard_stack_hotkey,
            CLIPBOARD_STACK_HOTKEY_PRESETS,
            default_clipboard_stack_hotkey,
        );
        sanitize_hotkey(
            &mut self.scanner_hotkey,
            &["alt_shift_s", "none"],
            default_scanner_hotkey,
        );
        let mut cleaned = BTreeMap::new();
        for (k, v) in &self.vn_word_overrides {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().to_string();
            // Also drops entries such as `files -> filé` written by the pre-v0.0.7 learner.
            if !key.is_empty() && key.len() <= 32 && is_valid_vn_syllable(&val) {
                cleaned.insert(key, val);
                if cleaned.len() >= 500 {
                    break;
                }
            }
        }
        self.vn_word_overrides = cleaned;
        self.banking_hosts.retain(|h| !h.trim().is_empty());
        self.banking_hosts.truncate(200);
        if self.schema_version < 1 {
            merge_missing(&mut self.browser_apps, DEFAULT_BROWSER_APPS);
            merge_missing(&mut self.code_terminal_apps, DEFAULT_CODE_TERMINAL_APPS);
        }
        if self.schema_version < 2 {
            merge_missing(&mut self.excluded_apps, DEFAULT_EXCLUDED_APPS);
        }
        if self.schema_version < 3 && self.smart_case_hotkey == "shift_a" {
            self.smart_case_hotkey = default_smart_case_hotkey();
        }
        if self.schema_version < CONFIG_SCHEMA_VERSION {
            self.schema_version = CONFIG_SCHEMA_VERSION;
        }
    }

    /// Applies a partial JSON object patch onto this config atomically.
    ///
    /// On validation or deserialization error, `self` remains unchanged.
    pub fn apply_patch(&mut self, patch: &serde_json::Value) -> Result<(), CoreError> {
        let Some(patch_obj) = patch.as_object() else {
            return Err(CoreError::InvalidConfig(
                "config patch must be a JSON object".to_string(),
            ));
        };
        let mut base = serde_json::to_value(&*self)?;
        let Some(base_obj) = base.as_object_mut() else {
            return Err(CoreError::InvalidConfig(
                "failed to serialize base config as JSON object".to_string(),
            ));
        };
        for (key, value) in patch_obj {
            base_obj.insert(key.clone(), value.clone());
        }
        let mut updated: Self = serde_json::from_value(base)?;
        updated.sanitize();
        *self = updated;
        Ok(())
    }

    /// Classifies `app_id` into an [`AppProfile`].
    ///
    /// Precedence: `cad_apps` -> `code_terminal_apps` -> `browser_apps`/`shift_left_apps` -> `Normal`.
    pub fn app_profile(&self, app_id: &str) -> AppProfile {
        let needle = normalize_app_id(app_id);
        if needle.is_empty() {
            return AppProfile::Normal;
        }
        if self
            .cad_apps
            .iter()
            .any(|entry| normalize_app_id(entry) == needle)
        {
            return AppProfile::CadClipboard;
        }
        if self
            .code_terminal_apps
            .iter()
            .any(|entry| normalize_app_id(entry) == needle)
        {
            return AppProfile::CodeTerminal;
        }
        if self
            .browser_apps
            .iter()
            .chain(self.shift_left_apps.iter())
            .any(|entry| normalize_app_id(entry) == needle)
        {
            return AppProfile::BrowserOmnibox;
        }
        AppProfile::Normal
    }

    /// Returns `true` if `app_id` (executable name or full path) is in `cad_apps`.
    pub fn is_cad_app(&self, app_id: &str) -> bool {
        self.app_profile(app_id) == AppProfile::CadClipboard
    }

    /// Returns `true` if `app_id` (executable name or full path) is in `code_terminal_apps`.
    pub fn is_code_terminal_app(&self, app_id: &str) -> bool {
        self.app_profile(app_id) == AppProfile::CodeTerminal
    }

    /// Returns `true` if `app_id` (executable name or full path) matches an entry in `excluded_apps`.
    pub fn is_excluded_app(&self, app_id: &str) -> bool {
        let needle = normalize_app_id(app_id);
        if needle.is_empty() {
            return false;
        }
        self.excluded_apps
            .iter()
            .any(|entry| matches_app_pattern(entry, &needle))
    }

    /// Returns `true` if `app_id` (executable name or full path) is in `shift_left_apps`.
    pub fn uses_shift_left(&self, app_id: &str) -> bool {
        let needle = normalize_app_id(app_id);
        if needle.is_empty() {
            return false;
        }
        self.shift_left_apps
            .iter()
            .any(|entry| normalize_app_id(entry) == needle)
    }

    /// Returns the default OS-specific path for `config.json`.
    pub fn config_path() -> PathBuf {
        #[cfg(target_os = "windows")]
        {
            if let Some(base) = std::env::var_os("APPDATA") {
                return PathBuf::from(base).join("zGo").join("config.json");
            }
            PathBuf::from("zGo").join("config.json")
        }
        #[cfg(target_os = "macos")]
        {
            if let Some(home) = std::env::var_os("HOME") {
                return PathBuf::from(home)
                    .join("Library")
                    .join("Application Support")
                    .join("zGo")
                    .join("config.json");
            }
            PathBuf::from("config.json")
        }
        #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
        {
            if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
                return PathBuf::from(xdg).join("zgo").join("config.json");
            }
            if let Some(home) = std::env::var_os("HOME") {
                return PathBuf::from(home)
                    .join(".config")
                    .join("zgo")
                    .join("config.json");
            }
            PathBuf::from("config.json")
        }
    }

    /// Loads configuration from [`Self::config_path`], falling back to defaults if missing or invalid.
    ///
    /// An unreadable file is first copied to `config.json.corrupt` so settings stay recoverable.
    pub fn load() -> Self {
        let path = Self::config_path();
        match Self::load_from(&path) {
            Ok(config) => config,
            Err(CoreError::Io(_)) => Self::default(),
            Err(_) => {
                let _ = fs::copy(&path, path.with_extension("json.corrupt"));
                Self::default()
            }
        }
    }

    /// Loads configuration from an explicit path.
    pub fn load_from(path: &Path) -> Result<Self, CoreError> {
        let bytes = fs::read(path)?;
        let mut config: Self = serde_json::from_slice(&bytes)?;
        config.sanitize();
        Ok(config)
    }

    /// Atomically saves configuration to [`Self::config_path`].
    pub fn save(&self) -> Result<(), CoreError> {
        self.save_to(&Self::config_path())
    }

    /// Atomically writes configuration to `path` via a sibling temp file, `sync_all`, and `rename`.
    pub fn save_to(&self, path: &Path) -> Result<(), CoreError> {
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent)?;

        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("config.json");
        let tmp_path = parent.join(format!(".{file_name}.tmp.{}", std::process::id()));

        let json = serde_json::to_vec_pretty(self)?;
        let write_result = (|| -> Result<(), CoreError> {
            let mut file = File::create(&tmp_path)?;
            file.write_all(&json)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&tmp_path, path)?;
            Ok(())
        })();

        if write_result.is_err() {
            let _ = fs::remove_file(&tmp_path);
        }
        write_result
    }
}
