//! Persistent non-secret configuration for `zgo-translate`.
//!
//! API keys are deliberately excluded from `TranslateConfig` and stored separately in the OS
//! encrypted vault (DPAPI on Windows, `0600` local file on macOS).

use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    error::TranslateError,
    glossary::{ErrorFixRule, GlossaryEntry},
    preprocess::PreprocessConfig,
};

fn default_true() -> bool {
    true
}

fn default_source_lang() -> String {
    "auto".to_string()
}

fn default_target_lang() -> String {
    "vi".to_string()
}

fn default_swap_target_lang() -> String {
    "en".to_string()
}

fn default_overlay_auto_hide_sec() -> u32 {
    8
}

fn default_context_window() -> usize {
    2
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

/// Supported global hotkey presets for translation features.
pub const TRANSLATE_HOTKEY_PRESETS: &[&str] = &[
    "ctrl_shift_d",
    "ctrl_shift_o",
    "ctrl_shift_q",
    "ctrl_shift_t",
    "ctrl_alt_d",
    "ctrl_alt_o",
    "ctrl_alt_q",
    "ctrl_alt_t",
    "alt_d",
    "alt_o",
    "alt_q",
    "none",
];

fn is_valid_hotkey_key_token(token: &str) -> bool {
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

fn normalize_hotkey_slug(raw: &str) -> Option<String> {
    let lower = raw.trim().to_ascii_lowercase();
    if lower == "none" {
        return Some("none".to_string());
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
            "escape" if key.is_none() => key = Some("esc"),
            "grave" if key.is_none() => key = Some("backtick"),
            "return" if key.is_none() => key = Some("enter"),
            other if key.is_none() && is_valid_hotkey_key_token(other) => key = Some(other),
            _ => return None,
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

fn sanitize_hotkey(raw: &str, fallback: &str) -> String {
    normalize_hotkey_slug(raw).unwrap_or_else(|| fallback.to_string())
}

/// Supported translation engines (3 zero-cost web + 3 optional BYOK/local AI).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TranslateProviderKind {
    FreeGoogleGtx,
    FreeMicrosoft,
    FreeGoogleWeb,
    AiOpenAiCompat,
    AiGemini,
    AiClaude,
}

impl TranslateProviderKind {
    /// Stable lowercase identifier used in configs, IPC payloads, and secret vaults.
    pub const fn id(self) -> &'static str {
        match self {
            Self::FreeGoogleGtx => "free_google_gtx",
            Self::FreeMicrosoft => "free_microsoft",
            Self::FreeGoogleWeb => "free_google_web",
            Self::AiOpenAiCompat => "ai_openai_compat",
            Self::AiGemini => "ai_gemini",
            Self::AiClaude => "ai_claude",
        }
    }

    /// Parses a provider id string.
    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "free_google_gtx" => Some(Self::FreeGoogleGtx),
            "free_microsoft" => Some(Self::FreeMicrosoft),
            "free_google_web" => Some(Self::FreeGoogleWeb),
            "ai_openai_compat" => Some(Self::AiOpenAiCompat),
            "ai_gemini" => Some(Self::AiGemini),
            "ai_claude" => Some(Self::AiClaude),
            _ => None,
        }
    }

    /// Vietnamese user-facing name (free of unnecessary third-party brand clutter).
    pub const fn label(self) -> &'static str {
        match self {
            Self::FreeGoogleGtx => "Dịch nhanh 1 (Miễn phí)",
            Self::FreeMicrosoft => "Dịch nhanh 2 (Miễn phí)",
            Self::FreeGoogleWeb => "Dịch nhanh 3 (Miễn phí)",
            Self::AiOpenAiCompat => "Trợ lý AI / Local (Tùy chọn)",
            Self::AiGemini => "AI Đám mây A (Khóa riêng)",
            Self::AiClaude => "AI Đám mây B (Khóa riêng)",
        }
    }

    /// Whether this engine accepts a user-supplied API key.
    pub const fn supports_api_key(self) -> bool {
        matches!(self, Self::AiOpenAiCompat | Self::AiGemini | Self::AiClaude)
    }

    /// Whether this engine uses LLM prompts (and thus benefits from glossary/tone/context).
    pub const fn is_ai(self) -> bool {
        matches!(self, Self::AiOpenAiCompat | Self::AiGemini | Self::AiClaude)
    }

    /// Default HTTPS endpoint when the user leaves `endpoint` blank.
    pub const fn default_endpoint(self) -> &'static str {
        match self {
            Self::FreeGoogleGtx => "https://translate.googleapis.com/translate_a/single",
            Self::FreeMicrosoft => "https://api.cognitive.microsofttranslator.com/translate",
            Self::FreeGoogleWeb => "https://translate-pa.googleapis.com/v1/translateHtml",
            Self::AiOpenAiCompat => "https://api.openai.com/v1/chat/completions",
            Self::AiGemini => "https://generativelanguage.googleapis.com",
            Self::AiClaude => "https://api.anthropic.com/v1/messages",
        }
    }

    /// Default model identifier for AI engines.
    pub const fn default_model(self) -> &'static str {
        match self {
            Self::FreeGoogleGtx | Self::FreeMicrosoft | Self::FreeGoogleWeb => "",
            Self::AiOpenAiCompat => "gpt-4o-mini",
            Self::AiGemini => "gemini-2.5-flash",
            Self::AiClaude => "claude-3-5-haiku-latest",
        }
    }
}

/// Optional style guidance injected into AI translation prompts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TonePreset {
    #[default]
    Natural,
    Technical,
    Formal,
    Concise,
}

impl TonePreset {
    /// Parses a tone identifier safely.
    pub fn from_slug(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "natural" => Some(Self::Natural),
            "technical" => Some(Self::Technical),
            "formal" => Some(Self::Formal),
            "concise" => Some(Self::Concise),
            _ => None,
        }
    }

    pub const fn instruction(self) -> &'static str {
        match self {
            Self::Natural => "Use natural, fluent everyday phrasing.",
            Self::Technical => {
                "Use accurate software engineering and technical terminology; keep code tokens intact."
            }
            Self::Formal => "Use polite, formal, business-ready register.",
            Self::Concise => "Be concise and direct without losing meaning.",
        }
    }
}

/// Non-secret configuration for a single translation provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderConfig {
    pub kind: TranslateProviderKind,
    pub enabled: bool,
    pub priority: u32,
    #[serde(default)]
    pub endpoint: String,
    #[serde(default)]
    pub model: String,
}

/// Default provider list: all 3 zero-cost web engines enabled first, AI engines opt-in.
pub fn default_providers() -> Vec<ProviderConfig> {
    vec![
        ProviderConfig {
            kind: TranslateProviderKind::FreeGoogleGtx,
            enabled: true,
            priority: 0,
            endpoint: String::new(),
            model: String::new(),
        },
        ProviderConfig {
            kind: TranslateProviderKind::FreeMicrosoft,
            enabled: true,
            priority: 1,
            endpoint: String::new(),
            model: String::new(),
        },
        ProviderConfig {
            kind: TranslateProviderKind::FreeGoogleWeb,
            enabled: true,
            priority: 2,
            endpoint: String::new(),
            model: String::new(),
        },
        ProviderConfig {
            kind: TranslateProviderKind::AiOpenAiCompat,
            enabled: false,
            priority: 10,
            endpoint: TranslateProviderKind::AiOpenAiCompat
                .default_endpoint()
                .to_string(),
            model: TranslateProviderKind::AiOpenAiCompat
                .default_model()
                .to_string(),
        },
        ProviderConfig {
            kind: TranslateProviderKind::AiGemini,
            enabled: false,
            priority: 11,
            endpoint: TranslateProviderKind::AiGemini
                .default_endpoint()
                .to_string(),
            model: TranslateProviderKind::AiGemini.default_model().to_string(),
        },
        ProviderConfig {
            kind: TranslateProviderKind::AiClaude,
            enabled: false,
            priority: 12,
            endpoint: TranslateProviderKind::AiClaude
                .default_endpoint()
                .to_string(),
            model: TranslateProviderKind::AiClaude.default_model().to_string(),
        },
    ]
}

/// Complete non-secret translation settings stored in `translate.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslateConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_source_lang")]
    pub source_lang: String,
    #[serde(default = "default_target_lang")]
    pub target_lang: String,
    /// Target used instead when the source text is already Vietnamese.
    #[serde(default = "default_swap_target_lang")]
    pub swap_target_lang: String,
    #[serde(default)]
    pub tone: TonePreset,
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
    #[serde(default = "default_context_window")]
    pub context_window: usize,
    #[serde(default = "default_hotkey_selection")]
    pub hotkey_selection: String,
    #[serde(default = "default_hotkey_ocr")]
    pub hotkey_ocr: String,
    #[serde(default = "default_hotkey_quick_panel")]
    pub hotkey_quick_panel: String,
    #[serde(default)]
    pub preprocess: PreprocessConfig,
    #[serde(default = "default_providers")]
    pub providers: Vec<ProviderConfig>,
    #[serde(default)]
    pub glossary: Vec<GlossaryEntry>,
    #[serde(default)]
    pub error_fixes: Vec<ErrorFixRule>,
}

impl Default for TranslateConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            source_lang: default_source_lang(),
            target_lang: default_target_lang(),
            swap_target_lang: default_swap_target_lang(),
            tone: TonePreset::default(),
            selection_translate_icon: true,
            auto_clipboard: false,
            show_original_in_overlay: true,
            overlay_auto_hide_sec: default_overlay_auto_hide_sec(),
            tts_enabled: true,
            tts_auto_speak: false,
            context_window: default_context_window(),
            hotkey_selection: default_hotkey_selection(),
            hotkey_ocr: default_hotkey_ocr(),
            hotkey_quick_panel: default_hotkey_quick_panel(),
            preprocess: PreprocessConfig::default(),
            providers: default_providers(),
            glossary: Vec::new(),
            error_fixes: Vec::new(),
        }
    }
}

impl TranslateConfig {
    /// Clamps numeric settings and ensures all known provider entries exist.
    pub fn sanitize(&mut self) {
        self.overlay_auto_hide_sec = self.overlay_auto_hide_sec.min(30);
        self.context_window = self.context_window.min(6);
        self.hotkey_selection = sanitize_hotkey(&self.hotkey_selection, "ctrl_shift_d");
        self.hotkey_ocr = sanitize_hotkey(&self.hotkey_ocr, "ctrl_shift_o");
        self.hotkey_quick_panel = sanitize_hotkey(&self.hotkey_quick_panel, "ctrl_shift_q");
        if self.source_lang.trim().is_empty() {
            self.source_lang = default_source_lang();
        }
        if self.target_lang.trim().is_empty() || self.target_lang.eq_ignore_ascii_case("auto") {
            self.target_lang = default_target_lang();
        }
        if matches!(self.swap_target_lang.trim(), "" | "auto" | "vi") {
            self.swap_target_lang = default_swap_target_lang();
        }

        // Preserve user order/settings while backfilling any newly introduced providers.
        for default_entry in default_providers() {
            if !self.providers.iter().any(|p| p.kind == default_entry.kind) {
                self.providers.push(default_entry);
            }
        }
        self.providers.sort_by_key(|p| p.priority);
    }

    /// Returns enabled providers sorted by ascending priority.
    pub fn enabled_providers(&self) -> Vec<&ProviderConfig> {
        let mut list: Vec<&ProviderConfig> = self.providers.iter().filter(|p| p.enabled).collect();
        list.sort_by_key(|p| p.priority);
        list
    }

    /// Applies a partial JSON patch atomically; leaves `self` unchanged on error.
    pub fn apply_patch(&mut self, patch: &Value) -> Result<(), TranslateError> {
        let patch_obj = patch
            .as_object()
            .ok_or_else(|| TranslateError::InvalidConfig("patch phải là đối tượng JSON".into()))?;
        let mut current = serde_json::to_value(&*self)?;
        let Some(current_obj) = current.as_object_mut() else {
            return Err(TranslateError::InvalidConfig(
                "không chuyển đổi được cấu hình dịch".into(),
            ));
        };
        for (k, v) in patch_obj {
            if k == "preprocess"
                && let (Some(dst), Some(src)) = (
                    current_obj.get_mut(k).and_then(Value::as_object_mut),
                    v.as_object(),
                )
            {
                for (pk, pv) in src {
                    dst.insert(pk.clone(), pv.clone());
                }
                continue;
            }
            current_obj.insert(k.clone(), v.clone());
        }
        let mut updated: Self = serde_json::from_value(current)?;
        updated.sanitize();
        *self = updated;
        Ok(())
    }

    /// Platform-standard path for `translate.json`.
    pub fn config_path() -> PathBuf {
        #[cfg(target_os = "windows")]
        {
            if let Some(base) = std::env::var_os("APPDATA") {
                return PathBuf::from(base).join("zGo").join("translate.json");
            }
            PathBuf::from("zGo").join("translate.json")
        }
        #[cfg(target_os = "macos")]
        {
            if let Some(home) = std::env::var_os("HOME") {
                return PathBuf::from(home)
                    .join("Library")
                    .join("Application Support")
                    .join("zGo")
                    .join("translate.json");
            }
            PathBuf::from("translate.json")
        }
        #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
        {
            if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
                return PathBuf::from(xdg).join("zgo").join("translate.json");
            }
            if let Some(home) = std::env::var_os("HOME") {
                return PathBuf::from(home)
                    .join(".config")
                    .join("zgo")
                    .join("translate.json");
            }
            PathBuf::from("translate.json")
        }
    }

    /// Loads `translate.json`, falling back to defaults if absent or corrupted.
    pub fn load() -> Self {
        Self::load_from(&Self::config_path()).unwrap_or_default()
    }

    /// Loads translation configuration from an explicit path.
    pub fn load_from(path: &Path) -> Result<Self, TranslateError> {
        let bytes = fs::read(path)?;
        let mut cfg: Self = serde_json::from_slice(&bytes)?;
        cfg.sanitize();
        Ok(cfg)
    }

    /// Atomically saves configuration to [`Self::config_path`].
    pub fn save(&self) -> Result<(), TranslateError> {
        self.save_to(&Self::config_path())
    }

    /// Atomically writes configuration to `path` via temp file + `sync_all` + `rename`.
    pub fn save_to(&self, path: &Path) -> Result<(), TranslateError> {
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent)?;

        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("translate.json");
        let tmp_path = parent.join(format!(".{file_name}.tmp.{}", std::process::id()));

        let json = serde_json::to_vec_pretty(self)?;
        let write_result = (|| -> Result<(), TranslateError> {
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
