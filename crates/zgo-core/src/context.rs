//! Focused-field classification and the input policy derived from it.
//!
//! Hosts gather cheap accessibility hints off the keyboard hot path, classify the focused field
//! once per focus change, and hand the resulting [`InputPolicy`] to the typing session.

use serde::{Deserialize, Serialize};

use crate::config::{AppConfig, AppProfile};
use crate::lexicon::fold_vi;

/// Semantic kind of the focused input field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    /// The host could not identify the field yet; treated conservatively (never learned from).
    #[default]
    Unknown,
    Text,
    /// Password, OTP, PIN, or card-verification field.
    Secure,
    Terminal,
    Editor,
    /// Chat or AI prompt box where `Enter` must always reach the application.
    Prompt,
    AddressBar,
}

/// Accessibility attributes describing the focused element. Every field is optional.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FieldHints {
    /// Executable name or bundle identifier owning the field.
    pub app_id: String,
    pub is_password: bool,
    /// Accessibility role or control type (`AXTextArea`, `edit`, `document`, ...).
    pub role: String,
    /// Label, placeholder, identifier, and class names joined by spaces.
    pub label: String,
    /// Page URL or window title, used only for banking detection.
    pub location: String,
    pub multiline: bool,
}

/// What zGo is allowed to do in the current field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputPolicy {
    pub field: FieldKind,
    /// Compose Vietnamese; when `false` every key passes through untouched and untracked.
    pub compose: bool,
    pub ghost: bool,
    pub learn: bool,
    pub smart_enter: bool,
    /// Emit composed words without diacritics (bank transfer memo mode).
    pub strip_accents: bool,
    pub banking: bool,
}

impl Default for InputPolicy {
    fn default() -> Self {
        Self {
            field: FieldKind::Text,
            compose: true,
            ghost: true,
            learn: true,
            smart_enter: true,
            strip_accents: false,
            banking: false,
        }
    }
}

/// Applications whose whole window is a terminal emulator (no embedded editor).
const PURE_TERMINALS: &[&str] = &[
    "windowsterminal.exe",
    "wt.exe",
    "powershell.exe",
    "pwsh.exe",
    "cmd.exe",
    "conhost.exe",
    "openconsole.exe",
    "alacritty.exe",
    "wezterm-gui.exe",
    "mintty.exe",
    "kitty.exe",
    "tabby.exe",
    "hyper.exe",
    "com.apple.terminal",
    "com.googlecode.iterm2",
    "dev.warp.warp-stable",
    "com.mitchellh.ghostty",
    "net.kovidgoyal.kitty",
    "org.alacritty",
    "com.github.wez.wezterm",
    "co.zeit.hyper",
    "org.tabby",
];

const CHAT_APPS: &[&str] = &[
    "slack.exe",
    "discord.exe",
    "telegram.exe",
    "zalo.exe",
    "teams.exe",
    "ms-teams.exe",
    "whatsapp.exe",
    "claude.exe",
    "chatgpt.exe",
    "com.tinyspeck.slackmacgap",
    "com.hnc.discord",
    "ru.keepcoder.telegram",
    "com.vng.zalo",
    "com.microsoft.teams2",
    "net.whatsapp.whatsapp",
    "com.apple.mobilesms",
    "com.facebook.archon",
    "com.anthropic.claudefordesktop",
    "com.openai.chat",
];

/// Folded label fragments marking a credential field even when the app forgets the password role.
const SECURE_LABELS: &[&str] = &[
    "password",
    "passwd",
    "passcode",
    "passphrase",
    "mat khau",
    "ma pin",
    "pin code",
    "smart otp",
    "ma otp",
    "otp",
    "one-time code",
    "ma xac thuc",
    "ma xac nhan",
    "verification code",
    "security code",
    "cvv",
    "cvc",
    "so the",
    "card number",
];

const PROMPT_LABELS: &[&str] = &[
    "prompt",
    "chat",
    "ask ",
    "message",
    "composer",
    "agent",
    "reply",
    "comment",
    "tin nhan",
    "binh luan",
    "tra loi",
];

const ADDRESS_LABELS: &[&str] = &[
    "address and search",
    "address bar",
    "smart search field",
    "omnibox",
    "urlbar",
    "thanh dia chi",
    "dia chi va tim kiem",
];

/// Host suffixes of Vietnamese banks and payment gateways.
pub const DEFAULT_BANKING_HOSTS: &[&str] = &[
    "vietcombank.com.vn",
    "vietinbank.vn",
    "bidv.com.vn",
    "bidv.vn",
    "agribank.com.vn",
    "techcombank.com",
    "techcombank.com.vn",
    "mbbank.com.vn",
    "acb.com.vn",
    "vpbank.com.vn",
    "tpb.vn",
    "tpb.com.vn",
    "sacombank.com",
    "sacombank.com.vn",
    "hdbank.com.vn",
    "vib.com.vn",
    "shb.com.vn",
    "msb.com.vn",
    "seabank.com.vn",
    "ocb.com.vn",
    "eximbank.com.vn",
    "scb.com.vn",
    "lpbank.com.vn",
    "namabank.com.vn",
    "abbank.vn",
    "bacabank.com.vn",
    "pvcombank.com.vn",
    "vietabank.com.vn",
    "baovietbank.vn",
    "kienlongbank.com",
    "ncb-bank.vn",
    "shinhan.com.vn",
    "hsbc.com.vn",
    "standardchartered.com",
    "vnpayment.vn",
    "vnpay.vn",
    "napas.com.vn",
    "onepay.vn",
    "momo.vn",
    "zalopay.vn",
];

fn contains_label(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| haystack.contains(n))
}

/// Matches `otp`-like short needles only on word boundaries so `"footprint"` is not a secret.
fn contains_secure_label(haystack: &str) -> bool {
    SECURE_LABELS.iter().any(|needle| {
        let mut from = 0usize;
        while let Some(rel) = haystack[from..].find(needle) {
            let start = from + rel;
            let end = start + needle.len();
            let bounded = !haystack[..start]
                .chars()
                .next_back()
                .is_some_and(char::is_alphanumeric)
                && !haystack[end..]
                    .chars()
                    .next()
                    .is_some_and(char::is_alphanumeric);
            // Long needles also match inside identifiers such as `loginPassword1`.
            if bounded || needle.len() >= 8 {
                return true;
            }
            from = end;
        }
        false
    })
}

/// Extracts the lowercase host from a URL, or returns `None` for plain window titles.
fn host_of(location: &str) -> Option<String> {
    let rest = location
        .trim()
        .split_once("://")
        .filter(|(scheme, _)| matches!(*scheme, "http" | "https"))?
        .1;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit('@').next()?.split(':').next()?;
    (!host.is_empty()).then(|| host.to_ascii_lowercase())
}

/// Returns `true` if `location` is a page on a known banking host (exact host or subdomain).
pub fn is_banking_location(location: &str, extra_hosts: &[String]) -> bool {
    let Some(host) = host_of(location) else {
        return false;
    };
    let matches_suffix = |suffix: &str| {
        let suffix = suffix.trim().trim_start_matches('.');
        !suffix.is_empty()
            && host
                .strip_suffix(suffix)
                .is_some_and(|head| head.is_empty() || head.ends_with('.'))
    };
    DEFAULT_BANKING_HOSTS.iter().any(|h| matches_suffix(h))
        || extra_hosts
            .iter()
            .any(|h| matches_suffix(&h.to_ascii_lowercase()))
}

/// Returns `true` if `app_id` is a standalone terminal emulator.
pub fn is_pure_terminal(app_id: &str) -> bool {
    let lower = app_id
        .trim()
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    PURE_TERMINALS.contains(&lower.as_str())
}

fn is_chat_app(app_id: &str) -> bool {
    let lower = app_id
        .trim()
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    CHAT_APPS.contains(&lower.as_str())
}

/// Classifies the focused field from accessibility hints.
pub fn classify_field(profile: AppProfile, hints: &FieldHints) -> FieldKind {
    let label = fold_vi(&hints.label);
    if hints.is_password || contains_secure_label(&label) {
        return FieldKind::Secure;
    }
    if is_pure_terminal(&hints.app_id) {
        return FieldKind::Terminal;
    }
    if profile == AppProfile::CodeTerminal {
        if label.contains("terminal") || label.contains("xterm") {
            return FieldKind::Terminal;
        }
        if contains_label(&label, PROMPT_LABELS) {
            return FieldKind::Prompt;
        }
        return FieldKind::Editor;
    }
    if contains_label(&label, ADDRESS_LABELS) {
        return FieldKind::AddressBar;
    }
    if is_chat_app(&hints.app_id) || contains_label(&label, PROMPT_LABELS) {
        return FieldKind::Prompt;
    }
    if hints.role.trim().is_empty() {
        FieldKind::Unknown
    } else {
        FieldKind::Text
    }
}

impl InputPolicy {
    /// Derives the policy for the focused field.
    pub fn resolve(config: &AppConfig, profile: AppProfile, hints: &FieldHints) -> Self {
        let field = classify_field(profile, hints);
        let banking = is_banking_location(&hints.location, &config.banking_hosts);
        let compose = field != FieldKind::Secure;
        let quiet = config.private_mode || banking || !compose;
        Self {
            field,
            compose,
            banking,
            ghost: config.ghost_enabled
                && !quiet
                && match field {
                    FieldKind::Terminal => config.ghost_in_terminal,
                    FieldKind::Text | FieldKind::Prompt | FieldKind::Unknown => true,
                    FieldKind::Secure | FieldKind::Editor | FieldKind::AddressBar => false,
                },
            learn: config.auto_learn_enabled
                && !quiet
                && matches!(field, FieldKind::Text | FieldKind::Prompt),
            smart_enter: config.smart_enter_enabled
                && !quiet
                && profile == AppProfile::Normal
                && field == FieldKind::Text
                && hints.multiline,
            strip_accents: compose && banking && config.banking_strip_accents,
        }
    }

    /// Policy applied between a focus change and the arrival of accessibility hints: typing works,
    /// but nothing is suggested, learned, or rewritten.
    pub fn pending() -> Self {
        Self {
            field: FieldKind::Unknown,
            compose: true,
            ghost: false,
            learn: false,
            smart_enter: false,
            strip_accents: false,
            banking: false,
        }
    }

    /// Policy to use from the moment focus moves until the new field is identified.
    ///
    /// Like [`Self::pending`], except that a password field stays protected until the new field is
    /// known, and accent stripping does not flicker while moving between fields of one page.
    pub fn while_probing(self) -> Self {
        if self.field == FieldKind::Secure {
            return self;
        }
        Self {
            strip_accents: self.strip_accents,
            ..Self::pending()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hints(app: &str, role: &str, label: &str) -> FieldHints {
        FieldHints {
            app_id: app.into(),
            role: role.into(),
            label: label.into(),
            ..FieldHints::default()
        }
    }

    #[test]
    fn password_and_otp_fields_are_fully_passthrough() {
        let cfg = AppConfig::default();
        let mut pw = hints("chrome.exe", "edit", "Email");
        pw.is_password = true;
        for h in [
            pw,
            hints("chrome.exe", "edit", "Mật khẩu"),
            hints("chrome.exe", "edit", "Nhập mã OTP"),
            hints("app", "AXTextField", "loginPassword1"),
        ] {
            let p = InputPolicy::resolve(&cfg, AppProfile::BrowserOmnibox, &h);
            assert_eq!(p.field, FieldKind::Secure, "{h:?}");
            assert!(!p.compose && !p.ghost && !p.learn && !p.smart_enter);
        }
        let ok = hints("app", "edit", "Footprint notes");
        assert_eq!(classify_field(AppProfile::Normal, &ok), FieldKind::Text);
    }

    #[test]
    fn ide_panes_are_told_apart() {
        let p = AppProfile::CodeTerminal;
        assert_eq!(
            classify_field(p, &hints("code.exe", "edit", "Terminal 1, zsh")),
            FieldKind::Terminal
        );
        assert_eq!(
            classify_field(p, &hints("code.exe", "edit", "main.rs, Editor Group 1")),
            FieldKind::Editor
        );
        assert_eq!(
            classify_field(p, &hints("cursor.exe", "edit", "Chat input")),
            FieldKind::Prompt
        );
    }

    #[test]
    fn terminals_and_prompts_never_hijack_enter_or_learn_shell_input() {
        let cfg = AppConfig::default();
        let mut term = hints("com.apple.Terminal", "AXTextArea", "shell");
        term.multiline = true;
        let p = InputPolicy::resolve(&cfg, AppProfile::CodeTerminal, &term);
        assert!(p.compose && !p.ghost && !p.learn && !p.smart_enter);

        let mut chat = hints("com.anthropic.claudefordesktop", "AXTextArea", "");
        chat.multiline = true;
        let p = InputPolicy::resolve(&cfg, AppProfile::Normal, &chat);
        assert!(p.compose && p.ghost && p.learn && !p.smart_enter);
    }

    #[test]
    fn unknown_fields_are_never_learned_from() {
        let p = InputPolicy::resolve(
            &AppConfig::default(),
            AppProfile::Normal,
            &hints("app", "", ""),
        );
        assert!(p.compose && !p.learn);
    }

    #[test]
    fn banking_hosts_match_only_real_subdomains() {
        let none: Vec<String> = Vec::new();
        assert!(is_banking_location(
            "https://vcbdigibank.vietcombank.com.vn/login",
            &none
        ));
        assert!(!is_banking_location(
            "https://vietcombank.com.vn.evil.example/",
            &none
        ));
        assert!(!is_banking_location(
            "https://notvietcombank.com.vn/",
            &none
        ));
        assert!(!is_banking_location(
            "Vietcombank - vietcombank.com.vn",
            &none
        ));
        assert!(is_banking_location(
            "https://my.bank.test/a",
            &["bank.test".to_string()]
        ));

        let cfg = AppConfig {
            banking_strip_accents: true,
            ..AppConfig::default()
        };
        let mut memo = hints("chrome.exe", "edit", "Nội dung chuyển khoản");
        memo.location = "https://online.acb.com.vn/transfer".into();
        let p = InputPolicy::resolve(&cfg, AppProfile::BrowserOmnibox, &memo);
        assert!(p.compose && p.banking && p.strip_accents && !p.ghost && !p.learn);
    }

    #[test]
    fn password_fields_stay_protected_while_the_next_field_is_probed() {
        let config = AppConfig::default();
        let secure = FieldHints {
            is_password: true,
            ..FieldHints::default()
        };
        let policy = InputPolicy::resolve(&config, AppProfile::Normal, &secure);
        assert_eq!(policy.while_probing(), policy);

        let probing = InputPolicy::default().while_probing();
        assert!(probing.compose);
        assert!(!probing.learn && !probing.ghost && !probing.smart_enter);
    }
}
