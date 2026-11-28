//! Per-application SmartSwitch memory and App / Window Title / UIA ControlType rule resolution.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use zgo_core::InputMethod;
use zgo_tsf::ipc::{glob_match_ascii_ci, AppRule, PresentationMode, UiaControlKind};

/// Remembered IME state per normalized application `.exe` name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmartSwitchEntry {
    pub vietnamese_enabled: bool,
    pub input_method: InputMethod,
}

/// Persisted SmartSwitch per-app language & input-method map (inspired by XKey `SmartSwitchManager`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmartSwitchMap {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub entries: BTreeMap<String, SmartSwitchEntry>,
}

fn default_true() -> bool {
    true
}

impl Default for SmartSwitchMap {
    fn default() -> Self {
        Self {
            enabled: true,
            entries: BTreeMap::new(),
        }
    }
}

impl SmartSwitchMap {
    /// Normalizes a full `.exe` path or filename into a lowercase key (e.g. `C:\...\Code.exe` -> `code.exe`).
    pub fn normalize_app_key(process_name: &str) -> String {
        process_name
            .trim()
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase()
    }

    pub fn get(&self, process_name: &str) -> Option<SmartSwitchEntry> {
        let key = Self::normalize_app_key(process_name);
        if key.is_empty() {
            return None;
        }
        self.entries.get(&key).copied()
    }

    pub fn record(
        &mut self,
        process_name: &str,
        vietnamese_enabled: bool,
        input_method: InputMethod,
    ) {
        let key = Self::normalize_app_key(process_name);
        if key.is_empty() {
            return;
        }
        self.entries.insert(
            key,
            SmartSwitchEntry {
                vietnamese_enabled,
                input_method,
            },
        );
    }

    pub fn remove(&mut self, process_name: &str) -> bool {
        let key = Self::normalize_app_key(process_name);
        if key.is_empty() {
            return false;
        }
        self.entries.remove(&key).is_some()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

/// Active desktop focus metadata resolved by Windows `EVENT_SYSTEM_FOREGROUND` + UIA.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ActiveWindowContext {
    pub process_name: String,
    pub window_title: String,
    pub uia_control: UiaControlKind,
}

/// Outcome of evaluating `AppRule` entries and `direct_commit_apps` for a window context.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleResolution {
    pub matched_rule_name: Option<String>,
    pub presentation_mode: PresentationMode,
    pub vietnamese_enabled: Option<bool>,
    pub input_method: Option<InputMethod>,
}

const BUILTIN_DIRECT_COMMIT_EXES: &[&str] = &[
    "windowsterminal.exe",
    "cmd.exe",
    "powershell.exe",
    "pwsh.exe",
    "conhost.exe",
    "wezterm-gui.exe",
    "alacritty.exe",
    "mintty.exe",
    "putty.exe",
    "idea64.exe",
    "pycharm64.exe",
    "clion64.exe",
    "webstorm64.exe",
    "rustrover64.exe",
    "goland64.exe",
];

/// Default compatibility rules shipped with zGo (lower priority than user rules).
pub fn builtin_default_rules() -> Vec<AppRule> {
    let mut rules = Vec::with_capacity(BUILTIN_DIRECT_COMMIT_EXES.len() + 2);
    for exe in BUILTIN_DIRECT_COMMIT_EXES {
        rules.push(AppRule {
            name: format!("builtin-direct:{exe}"),
            process_pattern: (*exe).to_string(),
            title_contains: None,
            uia_control_type: None,
            presentation_mode: Some(PresentationMode::DirectCommit),
            vietnamese_enabled: None,
            input_method: None,
            priority: -10,
            enabled: true,
        });
    }
    rules.push(AppRule {
        name: "builtin-uia-terminal".to_string(),
        process_pattern: "*".to_string(),
        title_contains: None,
        uia_control_type: Some(UiaControlKind::Terminal),
        presentation_mode: Some(PresentationMode::DirectCommit),
        vietnamese_enabled: None,
        input_method: None,
        priority: -5,
        enabled: true,
    });
    rules.push(AppRule {
        name: "builtin-uia-password-safe".to_string(),
        process_pattern: "*".to_string(),
        title_contains: None,
        uia_control_type: Some(UiaControlKind::Password),
        presentation_mode: Some(PresentationMode::DirectCommit),
        vietnamese_enabled: Some(false),
        input_method: None,
        priority: 100,
        enabled: true,
    });
    rules
}

/// Combines built-in rules (shifted slightly below user rules at equal priority) and user rules
/// into the compact slice published over Shared Memory to `zgo_tsf.dll`.
pub fn merged_rules_for_tsf(user_rules: &[AppRule]) -> Vec<AppRule> {
    let mut combined = Vec::with_capacity(user_rules.len() + BUILTIN_DIRECT_COMMIT_EXES.len() + 2);
    for r in user_rules {
        combined.push(r.clone());
    }
    for b in builtin_default_rules() {
        combined.push(b);
    }
    combined
}

/// Evaluates user rules + built-in rules + legacy `direct_commit_apps` deterministically.
pub fn resolve_context(
    ctx: &ActiveWindowContext,
    default_mode: PresentationMode,
    user_rules: &[AppRule],
    direct_commit_apps: &[String],
) -> RuleResolution {
    let builtins = builtin_default_rules();
    let best = user_rules
        .iter()
        .map(|r| (r, true))
        .chain(builtins.iter().map(|r| (r, false)))
        .filter(|(rule, _)| rule.matches(&ctx.process_name, &ctx.window_title, ctx.uia_control))
        .max_by_key(|(rule, is_user)| (rule.priority, rule.specificity(), *is_user));

    if let Some((rule, _)) = best {
        let mode = rule.presentation_mode.unwrap_or_else(|| {
            if !ctx.process_name.is_empty()
                && direct_commit_apps
                    .iter()
                    .any(|p| glob_match_ascii_ci(p, &ctx.process_name))
            {
                PresentationMode::DirectCommit
            } else {
                default_mode
            }
        });
        return RuleResolution {
            matched_rule_name: Some(rule.name.clone()),
            presentation_mode: mode,
            vietnamese_enabled: rule.vietnamese_enabled,
            input_method: rule.input_method,
        };
    }

    let direct_fallback = !ctx.process_name.is_empty()
        && direct_commit_apps
            .iter()
            .any(|p| glob_match_ascii_ci(p, &ctx.process_name));

    RuleResolution {
        matched_rule_name: None,
        presentation_mode: if direct_fallback {
            PresentationMode::DirectCommit
        } else {
            default_mode
        },
        vietnamese_enabled: None,
        input_method: None,
    }
}
