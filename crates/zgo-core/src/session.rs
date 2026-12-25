use std::sync::OnceLock;

use ngosen_bamboo::typing::{BracketMode, Key, Lists, Macros, Settings, Typing, W2uMode};
use serde::{Deserialize, Serialize};

use crate::config::{AppConfig, AppProfile, InputMethod};
use crate::lexicon::{GhostSuggestion, is_sensitive_text};
use crate::smart::{BackspaceAccelerator, BackspaceAction, SmartEnterResult, compute_smart_enter};

const ENGLISH_WORDS: &str = include_str!("../../../assets/dictionaries/english-common.txt");
const KEEP_WORDS: &str = include_str!("../../../assets/dictionaries/keep-words.txt");

/// Maximum word buffer length (in Unicode scalar values) before forcing a safe boundary reset.
const MAX_WORD_CHARS: usize = 64;
/// Maximum shadow line buffer length (in Unicode scalar values).
const MAX_LINE_CHARS: usize = 256;

static SHARED_LISTS: OnceLock<Lists> = OnceLock::new();

fn shared_lists() -> &'static Lists {
    SHARED_LISTS.get_or_init(|| Lists::new(ENGLISH_WORDS, KEEP_WORDS))
}

fn bamboo_settings(config: &AppConfig) -> Settings {
    let w2u = match config.input_method {
        InputMethod::SimpleTelex => W2uMode::Disabled,
        InputMethod::TelexW => W2uMode::Everywhere,
        InputMethod::Telex | InputMethod::Vni | InputMethod::Viqr => {
            if config.w2u {
                W2uMode::Everywhere
            } else {
                W2uMode::Disabled
            }
        }
    };

    let brackets = if config.brackets && !matches!(config.input_method, InputMethod::SimpleTelex) {
        BracketMode::Everywhere
    } else {
        BracketMode::Disabled
    };

    Settings {
        input_method: config.input_method.as_bamboo_name().to_string(),
        modern_tone_place: config.modern_tone,
        teencode: config.teencode,
        short_finals: config.short_finals,
        short_onsets: config.short_onsets,
        w2u,
        brackets,
        raw_after_slash: false,
        restore_non_vietnamese: config.restore_non_vn,
        output_charset: "Unicode".to_string(),
    }
}

fn build_typing(config: &AppConfig) -> Typing {
    let settings = bamboo_settings(config);
    let mut typing = Typing::new(&settings, shared_lists());
    let macro_pairs: Vec<(&str, &str)> = config
        .macros
        .iter()
        .filter(|entry| entry.enabled && !entry.trigger.trim().is_empty())
        .map(|entry| (entry.trigger.as_str(), entry.replacement.as_str()))
        .collect();
    if !macro_pairs.is_empty() {
        let macros = Macros::new(macro_pairs, true);
        typing.set_macros(Some(&macros));
    }
    typing
}

/// Platform-independent keystroke event fed into [`TypingSession`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionKey {
    Char(char),
    Backspace,
    Enter,
    Space,
    Tab,
    Escape,
    Boundary,
}

/// Action returned by [`TypingSession`] telling the host hook how to handle the keystroke.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SessionAction {
    /// Forward the original key event untouched to the target application.
    PassThrough,
    /// Swallow the original key event without emitting replacement text.
    Consume,
    /// Swallow the original key event, delete `backspaces` characters, and insert `text`.
    Replace { backspaces: usize, text: String },
}

impl SessionAction {
    /// Number of UTF-16 code units to delete before the caret for this action.
    ///
    /// For Vietnamese text in the BMP (`U+0000..=U+FFFF`), one Unicode scalar value equals one
    /// UTF-16 code unit, so this matches `backspaces` directly. For non-BMP surrogate pairs, prefer
    /// [`Self::backspaces_utf16_for`] when the prior text is available.
    pub fn backspaces_utf16(&self) -> usize {
        match self {
            Self::Replace { backspaces, .. } => *backspaces,
            Self::PassThrough | Self::Consume => 0,
        }
    }

    /// Computes exact UTF-16 code unit deletion count against `previous_text`.
    pub fn backspaces_utf16_for(&self, previous_text: &str) -> usize {
        match self {
            Self::Replace { backspaces, .. } => previous_text
                .chars()
                .rev()
                .take(*backspaces)
                .map(char::len_utf16)
                .sum(),
            Self::PassThrough | Self::Consume => 0,
        }
    }
}

/// Computes the minimal common-prefix char diff between `old` and `new`, returning
/// `(backspaces, borrowed_suffix)` without allocating.
fn minimal_char_diff_str<'a>(old: &str, new: &'a str) -> (usize, &'a str) {
    let mut old_chars = old.chars();
    let mut new_chars = new.chars();
    let mut byte_prefix = 0usize;

    loop {
        match (old_chars.clone().next(), new_chars.clone().next()) {
            (Some(a), Some(b)) if a == b => {
                old_chars.next();
                new_chars.next();
                byte_prefix += a.len_utf8();
            }
            _ => break,
        }
    }

    (old_chars.count(), &new[byte_prefix..])
}

/// Computes the minimal common-prefix char diff between `old` and `new`.
///
/// Applying `backspaces` deletions to the end of `old` and then appending `text` always yields
/// `new`.
pub fn minimal_char_diff(old: &str, new: &str) -> (usize, String) {
    let (backspaces, suffix) = minimal_char_diff_str(old, new);
    (backspaces, suffix.to_string())
}

fn is_word_separator(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '.' | ',' | ';' | ':' | '!' | '?' | ')' | ']' | '}' | '"' | '/' | '\\'
        )
}

fn is_en_word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '\'' | '-' | '[' | ']')
}

fn split_trailing_char(s: &str, expected: char) -> (&str, Option<char>) {
    if let Some(stripped) = s.strip_suffix(expected) {
        (stripped, Some(expected))
    } else {
        (s, None)
    }
}

fn is_code_prefix(c: char) -> bool {
    matches!(
        c,
        '/' | '\\' | '-' | '.' | '@' | '$' | '#' | ':' | '~' | '`'
    )
}

fn has_camel_case(s: &str) -> bool {
    let mut prev_lower = false;
    for c in s.chars() {
        if prev_lower && c.is_ascii_uppercase() {
            return true;
        }
        prev_lower = c.is_ascii_lowercase();
    }
    false
}

fn triggers_code_token_guard(candidate: &str) -> bool {
    candidate.contains('_')
        || candidate.contains("::")
        || candidate.contains("->")
        || candidate.contains("=>")
        || candidate.contains("://")
        || has_camel_case(candidate)
}

fn trim_line_front(line: &mut String) {
    // Fast O(1) path: UTF-8 byte length is always >= Unicode scalar count.
    if line.len() <= MAX_LINE_CHARS {
        return;
    }
    let count = line.chars().count();
    if count > MAX_LINE_CHARS {
        let drop_n = count - MAX_LINE_CHARS;
        if let Some((byte_idx, _)) = line.char_indices().nth(drop_n) {
            line.drain(..byte_idx);
        }
    }
}

fn pop_chars(target: &mut String, count: usize) {
    for _ in 0..count {
        if target.pop().is_none() {
            break;
        }
    }
}

/// Stateful per-context typing session wrapping `ngosen_bamboo::typing::Typing`.
pub struct TypingSession {
    typing: Typing,
    config: AppConfig,
    profile: AppProfile,
    /// Unicode text currently displayed in the active word before the caret.
    displayed: String,
    /// Raw ASCII keys typed for the active word.
    raw_keys: String,
    /// Shadow buffer tracking up to `MAX_LINE_CHARS` characters on the current line before the caret.
    current_line: String,
    /// Line captured on the most recent `Enter` press, awaiting host learning.
    completed_line: Option<String>,
    /// True when the active token is bypassed verbatim by the Code Token Guard.
    code_token_bypass: bool,
    /// Tracks consecutive Backspace streaks for accelerated deletion.
    backspace_accel: BackspaceAccelerator,
    /// Last committed (or currently typed when disabled) raw ASCII word.
    last_committed_raw: String,
    /// Last committed Unicode form corresponding to `last_committed_raw`.
    last_committed_displayed: String,
    /// Trailing separator (e.g. `" "`) that ended the last committed word, if any.
    last_committed_suffix: String,
    /// Whether `last_committed_raw` already ended with a separator while VN mode was disabled.
    en_word_closed: bool,
    /// Tracks whether `toggle_raw_composed` is currently displaying the raw form.
    toggled_raw: bool,
}

impl TypingSession {
    /// Creates a new typing session using `config` and the process-wide shared offline word lists.
    pub fn new(config: &AppConfig) -> Self {
        let mut clean = config.clone();
        clean.sanitize();
        let typing = build_typing(&clean);
        let speed = clean.accel_backspace_speed;
        Self {
            typing,
            config: clean,
            profile: AppProfile::Normal,
            displayed: String::new(),
            raw_keys: String::new(),
            current_line: String::new(),
            completed_line: None,
            code_token_bypass: false,
            backspace_accel: BackspaceAccelerator::new(speed),
            last_committed_raw: String::new(),
            last_committed_displayed: String::new(),
            last_committed_suffix: String::new(),
            en_word_closed: false,
            toggled_raw: false,
        }
    }

    /// Rebuilds the underlying engine with updated settings and enabled macros.
    pub fn apply_config(&mut self, config: &AppConfig) {
        let mut clean = config.clone();
        clean.sanitize();
        self.config = clean;
        self.typing = build_typing(&self.config);
        self.backspace_accel
            .set_speed(self.config.accel_backspace_speed);
        self.backspace_accel.reset();
        self.displayed.clear();
        self.raw_keys.clear();
        self.code_token_bypass = false;
        self.toggled_raw = false;
    }

    /// Sets the active application profile (normal, browser omnibox, or code/terminal).
    pub fn set_profile(&mut self, profile: AppProfile) {
        if self.profile != profile {
            self.profile = profile;
            self.code_token_bypass = false;
        }
    }

    /// Returns the currently active application profile.
    pub fn profile(&self) -> AppProfile {
        self.profile
    }

    /// Returns whether the Code Token Guard is currently bypassing Vietnamese composition.
    pub fn is_code_token_guard_active(&self) -> bool {
        self.profile == AppProfile::CodeTerminal && self.config.code_mode && self.code_token_bypass
    }

    /// Returns the shadow buffer text accumulated on the current line before the caret.
    pub fn current_line(&self) -> &str {
        &self.current_line
    }

    /// Takes the most recently completed line (captured on `Enter`) for optional habit learning.
    ///
    /// Sensitive content (tokens, keys, emails, long URLs) and slash/bang commands are already
    /// filtered out before capture.
    pub fn take_completed_line(&mut self) -> Option<String> {
        self.completed_line.take()
    }

    /// Applies an accepted ghost-text autocomplete suggestion and updates the shadow line buffer.
    pub fn accept_ghost(&mut self, suggestion: &GhostSuggestion) -> SessionAction {
        self.typing.reset();
        self.displayed.clear();
        self.raw_keys.clear();
        self.code_token_bypass = false;
        self.toggled_raw = false;
        self.backspace_accel.reset();

        pop_chars(&mut self.current_line, suggestion.replace_len);
        self.current_line.push_str(&suggestion.replacement);
        trim_line_front(&mut self.current_line);

        if suggestion.replace_len == 0 && suggestion.replacement.is_empty() {
            SessionAction::Consume
        } else {
            SessionAction::Replace {
                backspaces: suggestion.replace_len,
                text: suggestion.replacement.clone(),
            }
        }
    }

    /// Computes a smart-enter continuation/outdent action for the current shadow line.
    pub fn smart_enter(&self) -> SmartEnterResult {
        if !self.config.smart_enter_enabled {
            return SmartEnterResult::None;
        }
        compute_smart_enter(&self.current_line)
    }

    /// Computes an accelerated backspace action for the current shadow line and streak timing.
    pub fn accelerated_backspace(&mut self, now_ms: u64, is_repeat: bool) -> BackspaceAction {
        if !self.config.accel_backspace_enabled {
            return BackspaceAction::Normal;
        }
        self.backspace_accel
            .on_backspace(&self.current_line, now_ms, is_repeat)
    }

    /// Enables or disables Vietnamese composition.
    ///
    /// Preserves `last_committed_raw` so *Rescue Last Word* works immediately after toggling modes.
    pub fn set_enabled(&mut self, enabled: bool) {
        if self.config.enabled == enabled {
            return;
        }
        if !self.displayed.is_empty() || !self.raw_keys.is_empty() {
            self.last_committed_raw = self.raw_keys.clone();
            self.last_committed_displayed = self.displayed.clone();
            self.last_committed_suffix.clear();
            self.en_word_closed = false;
        }
        self.config.enabled = enabled;
        self.typing.reset();
        self.displayed.clear();
        self.raw_keys.clear();
        self.code_token_bypass = false;
        self.toggled_raw = false;
        self.backspace_accel.reset();
    }

    /// Returns whether Vietnamese composition is currently enabled.
    pub fn is_enabled(&self) -> bool {
        self.config.enabled
    }

    /// Clears the active word buffer (e.g., on focus change, mouse click, or password field).
    pub fn reset(&mut self) {
        self.typing.reset();
        self.displayed.clear();
        self.raw_keys.clear();
        self.current_line.clear();
        self.completed_line = None;
        self.code_token_bypass = false;
        self.backspace_accel.reset();
        self.last_committed_raw.clear();
        self.last_committed_displayed.clear();
        self.last_committed_suffix.clear();
        self.en_word_closed = false;
        self.toggled_raw = false;
    }

    /// Returns the currently displayed active preedit text tracked by this session.
    pub fn displayed(&self) -> &str {
        &self.displayed
    }

    /// Returns the raw ASCII keys tracked for the active word.
    pub fn raw_keys(&self) -> &str {
        &self.raw_keys
    }

    /// Processes a single keystroke and returns the action to perform in the host application.
    pub fn process_key(&mut self, key: SessionKey) -> SessionAction {
        if key != SessionKey::Backspace {
            self.backspace_accel.reset();
        }

        if !self.config.enabled {
            self.record_disabled_key(key);
            self.update_current_line(key, &SessionAction::PassThrough);
            return SessionAction::PassThrough;
        }

        let action = match key {
            SessionKey::Boundary => {
                self.reset();
                return SessionAction::PassThrough;
            }
            SessionKey::Escape => {
                self.typing.reset();
                self.displayed.clear();
                self.raw_keys.clear();
                self.code_token_bypass = false;
                self.toggled_raw = false;
                self.current_line.clear();
                return SessionAction::PassThrough;
            }
            SessionKey::Space => self.process_char(' '),
            SessionKey::Char(c) => self.process_char(c),
            SessionKey::Backspace => self.process_backspace(),
            SessionKey::Enter => self.process_enter(),
            SessionKey::Tab => self.process_tab(),
        };

        self.update_current_line(key, &action);
        action
    }

    fn capture_completed_line(&mut self) {
        let trimmed = self.current_line.trim();
        if !trimmed.is_empty()
            && !trimmed.starts_with('/')
            && !trimmed.starts_with('!')
            && !is_sensitive_text(trimmed)
        {
            self.completed_line = Some(trimmed.to_string());
        } else {
            self.completed_line = None;
        }
        self.current_line.clear();
    }

    fn update_current_line(&mut self, key: SessionKey, action: &SessionAction) {
        match action {
            SessionAction::Consume => {}
            SessionAction::PassThrough => match key {
                SessionKey::Char(c) => {
                    self.current_line.push(c);
                    trim_line_front(&mut self.current_line);
                }
                SessionKey::Space => {
                    self.current_line.push(' ');
                    trim_line_front(&mut self.current_line);
                }
                SessionKey::Tab => {
                    self.current_line.push('\t');
                    trim_line_front(&mut self.current_line);
                }
                SessionKey::Backspace => {
                    self.current_line.pop();
                }
                SessionKey::Enter => {
                    self.capture_completed_line();
                }
                SessionKey::Escape | SessionKey::Boundary => {
                    self.current_line.clear();
                }
            },
            SessionAction::Replace { backspaces, text } => {
                pop_chars(&mut self.current_line, *backspaces);
                if key == SessionKey::Enter {
                    if let Some(before_nl) = text.strip_suffix('\n') {
                        self.current_line.push_str(before_nl);
                        self.capture_completed_line();
                    } else {
                        self.current_line.push_str(text);
                        trim_line_front(&mut self.current_line);
                    }
                } else {
                    self.current_line.push_str(text);
                    trim_line_front(&mut self.current_line);
                }
            }
        }
    }

    /// Replays the last English/raw word (or active buffer) through Vietnamese rules and replaces
    /// the text on screen if it transforms.
    pub fn rescue_last_word(&mut self) -> SessionAction {
        let (target_raw, target_displayed, suffix, was_active) = if !self.raw_keys.is_empty() {
            (
                self.raw_keys.clone(),
                self.displayed.clone(),
                String::new(),
                true,
            )
        } else if !self.last_committed_raw.is_empty() {
            (
                self.last_committed_raw.clone(),
                self.last_committed_displayed.clone(),
                self.last_committed_suffix.clone(),
                false,
            )
        } else {
            return SessionAction::PassThrough;
        };

        let mut vn_config = self.config.clone();
        vn_config.enabled = true;
        let rescued_core = if suffix.is_empty() {
            preview_with_config(&vn_config, &target_raw)
        } else {
            let full = preview_with_config(&vn_config, &format!("{target_raw}{suffix}"));
            full.strip_suffix(&suffix).unwrap_or(&full).to_string()
        };

        let old_text = format!("{target_displayed}{suffix}");
        let new_text = format!("{rescued_core}{suffix}");
        if old_text == new_text {
            return SessionAction::PassThrough;
        }

        let (backspaces, text) = minimal_char_diff(&old_text, &new_text);

        if was_active {
            self.displayed = rescued_core.clone();
            self.last_committed_raw = target_raw;
            self.last_committed_displayed = rescued_core;
            self.last_committed_suffix.clear();
        } else {
            self.last_committed_raw = target_raw;
            self.last_committed_displayed = rescued_core;
            self.last_committed_suffix = suffix;
        }
        self.toggled_raw = false;

        if backspaces == 0 && text.is_empty() {
            SessionAction::Consume
        } else {
            SessionAction::Replace { backspaces, text }
        }
    }

    /// Toggles the active or most recently committed word between its raw ASCII keys and composed
    /// Vietnamese form.
    pub fn toggle_raw_composed(&mut self) -> SessionAction {
        let (raw, composed, suffix, is_active) = if !self.raw_keys.is_empty() {
            (
                self.raw_keys.clone(),
                self.displayed.clone(),
                String::new(),
                true,
            )
        } else if !self.last_committed_raw.is_empty() {
            (
                self.last_committed_raw.clone(),
                self.last_committed_displayed.clone(),
                self.last_committed_suffix.clone(),
                false,
            )
        } else {
            return SessionAction::PassThrough;
        };

        if raw == composed {
            return SessionAction::PassThrough;
        }

        let (from_core, to_core, next_toggled) = if self.toggled_raw {
            (&raw, &composed, false)
        } else {
            (&composed, &raw, true)
        };

        let from_full = format!("{from_core}{suffix}");
        let to_full = format!("{to_core}{suffix}");
        let (backspaces, text) = minimal_char_diff(&from_full, &to_full);

        self.toggled_raw = next_toggled;
        if is_active {
            // Leave underlying raw_keys/displayed intact only when toggling back,
            // and keep displayed in sync with screen text if further typing occurs.
            self.last_committed_raw = raw;
            self.last_committed_displayed = composed;
            self.last_committed_suffix.clear();
        }

        if backspaces == 0 && text.is_empty() {
            SessionAction::Consume
        } else {
            SessionAction::Replace { backspaces, text }
        }
    }

    /// Runs a temporary typing session over `raw` (supporting `\b` for Backspace and `\n` for Enter)
    /// for live sandbox previews in UI settings.
    pub fn preview_sequence(config: &AppConfig, raw: &str) -> String {
        let mut session = Self::new(config);
        let mut out = String::with_capacity(raw.len());
        for c in raw.chars() {
            let key = match c {
                '\x08' => SessionKey::Backspace,
                '\n' | '\r' => SessionKey::Enter,
                '\t' => SessionKey::Tab,
                ' ' => SessionKey::Space,
                other => SessionKey::Char(other),
            };
            match session.process_key(key) {
                SessionAction::PassThrough => match key {
                    SessionKey::Backspace => {
                        out.pop();
                    }
                    SessionKey::Enter => out.push('\n'),
                    SessionKey::Tab => out.push('\t'),
                    SessionKey::Space => out.push(' '),
                    SessionKey::Char(ch) => out.push(ch),
                    SessionKey::Escape | SessionKey::Boundary => {}
                },
                SessionAction::Consume => {}
                SessionAction::Replace { backspaces, text } => {
                    for _ in 0..backspaces {
                        out.pop();
                    }
                    out.push_str(&text);
                }
            }
        }
        out
    }

    fn record_disabled_key(&mut self, key: SessionKey) {
        match key {
            SessionKey::Char(c) if is_en_word_char(c) => {
                if self.en_word_closed {
                    self.last_committed_raw.clear();
                    self.last_committed_displayed.clear();
                    self.last_committed_suffix.clear();
                    self.en_word_closed = false;
                }
                if self.last_committed_raw.chars().count() < MAX_WORD_CHARS {
                    self.last_committed_raw.push(c);
                    self.last_committed_displayed = self.last_committed_raw.clone();
                } else {
                    self.last_committed_raw.clear();
                    self.last_committed_displayed.clear();
                }
                self.toggled_raw = false;
            }
            SessionKey::Space => {
                if !self.last_committed_raw.is_empty() && !self.en_word_closed {
                    self.last_committed_suffix.push(' ');
                    self.en_word_closed = true;
                } else {
                    self.last_committed_raw.clear();
                    self.last_committed_displayed.clear();
                    self.last_committed_suffix.clear();
                    self.en_word_closed = false;
                }
            }
            SessionKey::Char(c) if is_word_separator(c) => {
                if !self.last_committed_raw.is_empty() && !self.en_word_closed {
                    self.last_committed_suffix.push(c);
                    self.en_word_closed = true;
                } else {
                    self.last_committed_raw.clear();
                    self.last_committed_displayed.clear();
                    self.last_committed_suffix.clear();
                    self.en_word_closed = false;
                }
            }
            SessionKey::Backspace => {
                if !self.last_committed_suffix.is_empty() {
                    self.last_committed_suffix.pop();
                    if self.last_committed_suffix.is_empty() {
                        self.en_word_closed = false;
                    }
                } else {
                    self.last_committed_raw.pop();
                    self.last_committed_displayed = self.last_committed_raw.clone();
                }
            }
            SessionKey::Char(_)
            | SessionKey::Enter
            | SessionKey::Tab
            | SessionKey::Escape
            | SessionKey::Boundary => {
                self.last_committed_raw.clear();
                self.last_committed_displayed.clear();
                self.last_committed_suffix.clear();
                self.en_word_closed = false;
                self.toggled_raw = false;
            }
        }
    }

    fn enforce_length_limit(&mut self) {
        if self.raw_keys.chars().count() >= MAX_WORD_CHARS
            || self.displayed.chars().count() >= MAX_WORD_CHARS
        {
            self.typing.reset();
            self.displayed.clear();
            self.raw_keys.clear();
            self.toggled_raw = false;
        }
    }

    fn process_char(&mut self, c: char) -> SessionAction {
        if self.toggled_raw {
            // User manually switched to raw text; treat subsequent typing cleanly from scratch.
            self.typing.reset();
            self.displayed.clear();
            self.raw_keys.clear();
            self.toggled_raw = false;
        }

        // Code Token Guard for terminal and IDE profiles.
        if self.profile == AppProfile::CodeTerminal && self.config.code_mode {
            if self.code_token_bypass {
                if c.is_whitespace() {
                    self.code_token_bypass = false;
                }
                return SessionAction::PassThrough;
            }
            if self.raw_keys.is_empty() && self.displayed.is_empty() && is_code_prefix(c) {
                self.code_token_bypass = true;
                return SessionAction::PassThrough;
            }
            if !c.is_whitespace() && !self.raw_keys.is_empty() {
                let mut candidate = String::with_capacity(self.raw_keys.len() + c.len_utf8());
                candidate.push_str(&self.raw_keys);
                candidate.push(c);
                if triggers_code_token_guard(&candidate) {
                    let prev_displayed = std::mem::take(&mut self.displayed);
                    let prev_raw = std::mem::take(&mut self.raw_keys);
                    self.typing.reset();
                    self.code_token_bypass = true;
                    if prev_displayed != prev_raw {
                        let (backspaces, text) = minimal_char_diff(&prev_displayed, &candidate);
                        return SessionAction::Replace { backspaces, text };
                    }
                    return SessionAction::PassThrough;
                }
            }
        } else {
            self.code_token_bypass = false;
        }

        self.enforce_length_limit();

        let took = self.typing.key(Key::Char(c));
        let commit = self.typing.take_commit();
        let preedit = self.typing.preedit();

        if !took {
            // Engine left the character to the app (e.g., punctuation or non-composing char).
            if !commit.is_empty() {
                let (word, sep) = split_trailing_char(&commit, c);
                let action = if word != self.displayed {
                    let (backspaces, suffix) = minimal_char_diff_str(&self.displayed, word);
                    let mut text = String::with_capacity(suffix.len() + c.len_utf8());
                    text.push_str(suffix);
                    text.push(c);
                    SessionAction::Replace { backspaces, text }
                } else {
                    SessionAction::PassThrough
                };
                if self.raw_keys.is_empty() {
                    self.last_committed_raw.clear();
                    self.last_committed_raw.push_str(word);
                } else {
                    std::mem::swap(&mut self.last_committed_raw, &mut self.raw_keys);
                    self.raw_keys.clear();
                }
                self.last_committed_displayed.clear();
                self.last_committed_displayed.push_str(word);
                self.last_committed_suffix.clear();
                self.last_committed_suffix.push(sep.unwrap_or(c));
                self.displayed.clear();
                self.en_word_closed = true;
                return action;
            }
            if !self.raw_keys.is_empty() {
                std::mem::swap(&mut self.last_committed_raw, &mut self.raw_keys);
                self.raw_keys.clear();
                std::mem::swap(&mut self.last_committed_displayed, &mut self.displayed);
                self.displayed.clear();
                self.last_committed_suffix.clear();
                self.last_committed_suffix.push(c);
                self.en_word_closed = true;
            } else {
                self.displayed.clear();
            }
            return SessionAction::PassThrough;
        }

        let (backspaces, insert_slice, combined);
        if commit.is_empty() {
            (backspaces, insert_slice) = minimal_char_diff_str(&self.displayed, preedit);
        } else if preedit.is_empty() {
            (backspaces, insert_slice) = minimal_char_diff_str(&self.displayed, &commit);
        } else {
            combined = format!("{commit}{preedit}");
            (backspaces, insert_slice) = minimal_char_diff_str(&self.displayed, &combined);
        }

        let action = if backspaces == 0 && insert_slice.is_empty() {
            SessionAction::Consume
        } else if backspaces == 0
            && insert_slice.len() == c.len_utf8()
            && insert_slice.starts_with(c)
        {
            SessionAction::PassThrough
        } else {
            SessionAction::Replace {
                backspaces,
                text: insert_slice.to_string(),
            }
        };

        if !commit.is_empty() && preedit.is_empty() {
            let (word, sep) = split_trailing_char(&commit, c);
            if self.raw_keys.is_empty() {
                self.last_committed_raw.clear();
                self.last_committed_raw.push_str(word);
            } else {
                std::mem::swap(&mut self.last_committed_raw, &mut self.raw_keys);
                self.raw_keys.clear();
            }
            self.last_committed_displayed.clear();
            self.last_committed_displayed.push_str(word);
            self.last_committed_suffix.clear();
            if let Some(ch) = sep {
                self.last_committed_suffix.push(ch);
            }
            self.displayed.clear();
            self.en_word_closed = !self.last_committed_suffix.is_empty();
        } else {
            self.displayed.clear();
            self.displayed.push_str(preedit);
            if commit.is_empty() {
                if self.raw_keys.chars().count() < MAX_WORD_CHARS {
                    self.raw_keys.push(c);
                }
            } else {
                let raw = self.typing.raw_text();
                self.raw_keys.clear();
                if raw.chars().count() <= MAX_WORD_CHARS {
                    self.raw_keys.push_str(&raw);
                } else {
                    self.raw_keys.extend(raw.chars().take(MAX_WORD_CHARS));
                }
            }
        }

        action
    }

    fn process_backspace(&mut self) -> SessionAction {
        if self.toggled_raw {
            self.typing.reset();
            self.displayed.clear();
            self.raw_keys.clear();
            self.toggled_raw = false;
            return SessionAction::PassThrough;
        }

        let prev_displayed = self.displayed.clone();
        let took = self.typing.key(Key::Backspace);
        let commit = self.typing.take_commit();
        let preedit = self.typing.preedit().to_string();

        if !took {
            self.displayed.clear();
            self.raw_keys.clear();
            if !self.last_committed_suffix.is_empty() {
                self.last_committed_suffix.pop();
                if self.last_committed_suffix.is_empty() {
                    self.en_word_closed = false;
                }
            } else if !self.last_committed_raw.is_empty() {
                self.last_committed_raw.pop();
                self.last_committed_displayed.pop();
            }
            return SessionAction::PassThrough;
        }

        let new_displayed = if commit.is_empty() {
            preedit.clone()
        } else {
            format!("{commit}{preedit}")
        };

        let (backspaces, insert_text) = minimal_char_diff(&prev_displayed, &new_displayed);

        self.displayed = preedit;
        self.raw_keys = self.typing.raw_text();

        if backspaces == 1 && insert_text.is_empty() {
            SessionAction::PassThrough
        } else if backspaces == 0 && insert_text.is_empty() {
            SessionAction::Consume
        } else {
            SessionAction::Replace {
                backspaces,
                text: insert_text,
            }
        }
    }

    fn process_enter(&mut self) -> SessionAction {
        self.toggled_raw = false;
        self.code_token_bypass = false;
        let prev_displayed = self.displayed.clone();
        let prev_raw = self.raw_keys.clone();

        // Never expand macros on Enter inside terminal/code profiles.
        let has_enabled_macro = self
            .config
            .macros
            .iter()
            .any(|m| m.enabled && !m.trigger.trim().is_empty());
        let commit = if self.profile == AppProfile::CodeTerminal
            && has_enabled_macro
            && !prev_raw.is_empty()
        {
            let mut no_macro = Typing::new(&bamboo_settings(&self.config), shared_lists());
            for ch in prev_raw.chars() {
                let _ = no_macro.key(Key::Char(ch));
            }
            let _ = no_macro.key(Key::Enter);
            self.typing.reset();
            no_macro.take_commit()
        } else {
            let _took = self.typing.key(Key::Enter);
            self.typing.take_commit()
        };

        self.displayed.clear();
        self.raw_keys.clear();

        if !commit.is_empty() {
            self.last_committed_raw = if prev_raw.is_empty() {
                commit.clone()
            } else {
                prev_raw
            };
            self.last_committed_displayed = commit.clone();
            self.last_committed_suffix = "\n".to_string();
            self.en_word_closed = true;

            if commit != prev_displayed {
                let (backspaces, mut text) = minimal_char_diff(&prev_displayed, &commit);
                text.push('\n');
                return SessionAction::Replace { backspaces, text };
            }
        } else if !prev_raw.is_empty() {
            self.last_committed_raw = prev_raw;
            self.last_committed_displayed = prev_displayed;
            self.last_committed_suffix = "\n".to_string();
            self.en_word_closed = true;
        }

        SessionAction::PassThrough
    }

    fn process_tab(&mut self) -> SessionAction {
        self.toggled_raw = false;
        self.code_token_bypass = false;
        let prev_displayed = self.displayed.clone();
        let prev_raw = self.raw_keys.clone();
        let took = self.typing.key(Key::Char('\t'));
        let commit = self.typing.take_commit();
        let preedit = self.typing.preedit().to_string();

        if !took {
            self.displayed.clear();
            self.raw_keys.clear();
            if !commit.is_empty() && commit != prev_displayed {
                let (word, _) = split_trailing_char(&commit, '\t');
                self.last_committed_raw = if prev_raw.is_empty() {
                    word.to_string()
                } else {
                    prev_raw
                };
                self.last_committed_displayed = word.to_string();
                self.last_committed_suffix = "\t".to_string();
                self.en_word_closed = true;
                let (backspaces, mut text) = minimal_char_diff(&prev_displayed, word);
                text.push('\t');
                return SessionAction::Replace { backspaces, text };
            }
            return SessionAction::PassThrough;
        }

        let new_displayed = if commit.is_empty() {
            preedit.clone()
        } else {
            format!("{commit}{preedit}")
        };
        let (backspaces, insert_text) = minimal_char_diff(&prev_displayed, &new_displayed);
        self.displayed = preedit;
        self.raw_keys = self.typing.raw_text();

        if backspaces == 0 && insert_text == "\t" {
            SessionAction::PassThrough
        } else if backspaces == 0 && insert_text.is_empty() {
            SessionAction::Consume
        } else {
            SessionAction::Replace {
                backspaces,
                text: insert_text,
            }
        }
    }
}

fn preview_with_config(config: &AppConfig, raw: &str) -> String {
    TypingSession::preview_sequence(config, raw)
}
