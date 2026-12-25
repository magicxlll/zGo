//! Self-contained offline settings UI bundle and Host <-> UI IPC contracts for zGo v2.
//!
//! Aesthetic specification: `docs/design/PHILOSOPHY.md` & `docs/design/DESIGN.md`.
//! Movement: *Tactile Ink & Warm Paper*.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Complete offline settings interface HTML (inline CSS + JS + SVG primitives).
pub const SETTINGS_HTML: &str = include_str!("../assets/index.html");

/// Official vector brand glyph (`#1B6B5A` lacquer jade + `#F7F6F3` roman `z` & acute mark).
pub const APP_ICON_SVG: &str = include_str!("../../../assets/icons/zgo-logo.svg");

/// Theme selection supported by the settings UI.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

/// Commands sent from the WebView UI (`window.__zgoPost`) to the native host.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum UiCommand {
    /// Signals that the WebView finished initializing and requests the initial `UiSnapshot`.
    Ready,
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
    /// Restores all user settings to factory defaults.
    ResetDefaults,
    /// Opens the OS configuration directory in Explorer or Finder.
    OpenConfigFolder,
    /// Reinstalls or restarts the OS input hook / text service.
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

/// Real-time diagnostics reported by the host (no invented values).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostStatus {
    pub engine: String,
    pub version: String,
    pub hook_active: bool,
    pub focused_app: String,
    pub config_path: String,
    pub platform: String,
}

impl Default for HostStatus {
    fn default() -> Self {
        Self {
            engine: "ngosen-bamboo".to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            hook_active: false,
            focused_app: String::new(),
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
    pub input_method: String,
    pub modern_tone_placement: bool,
    pub auto_restore_english: bool,
    pub w_to_u_horn: bool,
    pub bracket_keys: bool,
    pub toggle_hotkey: String,
    pub rescue_hotkey: String,
    pub short_finals: bool,
    pub short_onsets: bool,
    pub teencode: bool,
    pub smart_switch: bool,
    pub launch_at_login: bool,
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
            input_method: "telex".to_string(),
            modern_tone_placement: true,
            auto_restore_english: true,
            w_to_u_horn: true,
            bracket_keys: false,
            toggle_hotkey: "ctrl_shift".to_string(),
            rescue_hotkey: "ctrl_shift_r".to_string(),
            short_finals: false,
            short_onsets: false,
            teencode: false,
            smart_switch: true,
            launch_at_login: false,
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

    #[test]
    fn ui_command_roundtrip_all_variants() {
        let cases = vec![
            (UiCommand::Ready, json!({ "cmd": "ready" })),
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
        snapshot.excluded_apps.push("VALORANT.exe".to_string());

        let json_str = serde_json::to_string(&snapshot).expect("serialize snapshot");
        let parsed: UiSnapshot = serde_json::from_str(&json_str).expect("deserialize snapshot");
        assert_eq!(parsed, snapshot);
        assert_eq!(parsed.theme, ThemeMode::System);
        assert_eq!(parsed.status.engine, "ngosen-bamboo");
    }

    #[test]
    fn settings_html_contains_locked_tokens_and_ipc() {
        let required_tokens = [
            "Hallmark · pre-emit critique:",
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
            "preview_typing",
            "convert_clipboard",
            "reset_defaults",
            "open_config_folder",
            "reinstall_hook",
            "quit_app",
        ];

        for needle in required_tokens {
            assert!(
                SETTINGS_HTML.contains(needle),
                "SETTINGS_HTML is missing required token/hook: {needle}"
            );
        }
    }

    #[test]
    fn settings_html_has_no_banned_patterns_or_emoji() {
        let lower = SETTINGS_HTML
            .to_ascii_lowercase()
            // Allow the W3C SVG XML namespace inside offline data:image/svg+xml URIs.
            .replace("xmlns='http://www.w3.org/2000/svg'", "")
            .replace("xmlns=\"http://www.w3.org/2000/svg\"", "");
        let banned = [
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

        for item in banned {
            assert!(
                !lower.contains(item),
                "SETTINGS_HTML contains banned pattern: {item}"
            );
        }

        // Guard against accidental emoji characters anywhere in the HTML bundle.
        for ch in SETTINGS_HTML.chars() {
            let cp = ch as u32;
            let is_emoji = matches!(
                cp,
                0x1F300..=0x1FAFF | 0x2600..=0x26FF | 0x2700..=0x27BF | 0xFE0F
            );
            assert!(
                !is_emoji,
                "SETTINGS_HTML contains emoji character U+{cp:04X}"
            );
        }
    }

    #[test]
    fn app_icon_svg_is_valid_inline_svg() {
        assert!(APP_ICON_SVG.contains("<svg"));
        assert!(APP_ICON_SVG.contains("viewBox=\"0 0 64 64\""));
        assert!(APP_ICON_SVG.contains("#1B6B5A"));
        assert!(APP_ICON_SVG.contains("#F7F6F3"));
    }
}
