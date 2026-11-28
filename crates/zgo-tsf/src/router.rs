//! OS-agnostic TSF key routing, scan-code normalization, and composition/direct-commit planning.

use zgo_core::{InputAction, InputEvent, InputMethod, InputSession, LogicalKey, VNEngine};

use crate::ipc::{
    glob_match_ascii_ci, AppRule, PresentationMode, SharedConfigSnapshot, UiaControlKind,
    UnderlineStyle,
};

/// Raw Windows `WM_KEYDOWN` / `ITfKeyEventSink` input state passed by TSF.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RawWinKeyEvent {
    pub vk: u16,
    pub lparam: isize,
    pub shift: bool,
    pub caps_lock: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub win: bool,
}

impl RawWinKeyEvent {
    /// Builds a `RawWinKeyEvent` from explicit PS/2 Set 1 hardware scan code fields.
    pub fn from_scancode(
        vk: u16,
        scancode: u16,
        extended: bool,
        shift: bool,
        caps_lock: bool,
        is_repeat: bool,
    ) -> Self {
        let mut lparam = ((scancode as isize) & 0xFF) << 16;
        if extended {
            lparam |= 1 << 24;
        }
        if is_repeat {
            lparam |= 1 << 30;
        }
        Self {
            vk,
            lparam,
            shift,
            caps_lock,
            ctrl: false,
            alt: false,
            win: false,
        }
    }

    /// Converts this Windows key event into an OS-agnostic `zgo_core::InputEvent`.
    pub fn to_input_event(&self) -> InputEvent {
        let scancode = ((self.lparam >> 16) & 0xFF) as u16;
        let extended = ((self.lparam >> 24) & 1) != 0;
        let is_repeat = ((self.lparam >> 30) & 1) != 0;
        let has_control_modifier = self.ctrl || self.alt || self.win;

        let mut logical = if scancode != 0 {
            LogicalKey::from_windows_scancode(scancode, extended, self.shift)
        } else {
            vk_to_logical_fallback(self.vk, self.shift)
        };

        // Honor CapsLock for alphabetic characters when Shift isn't toggling case back down
        let effective_upper = if let LogicalKey::Char(ch) = logical {
            if ch.is_ascii_alphabetic() {
                let upper = self.shift ^ self.caps_lock;
                logical = LogicalKey::Char(if upper {
                    ch.to_ascii_uppercase()
                } else {
                    ch.to_ascii_lowercase()
                });
                upper
            } else {
                self.shift
            }
        } else {
            self.shift ^ self.caps_lock
        };

        InputEvent {
            key: logical,
            is_uppercase: effective_upper,
            has_control_modifier,
            is_repeat,
        }
    }
}

fn vk_to_logical_fallback(vk: u16, shift: bool) -> LogicalKey {
    match vk {
        0x08 => LogicalKey::Backspace,
        0x09 => LogicalKey::Tab,
        0x0D => LogicalKey::Enter,
        0x1B => LogicalKey::Escape,
        0x20 => LogicalKey::Space,
        0x21 => LogicalKey::PageUp,
        0x22 => LogicalKey::PageDown,
        0x23 => LogicalKey::End,
        0x24 => LogicalKey::Home,
        0x25 => LogicalKey::ArrowLeft,
        0x26 => LogicalKey::ArrowUp,
        0x27 => LogicalKey::ArrowRight,
        0x28 => LogicalKey::ArrowDown,
        0x41..=0x5A => {
            let base = (vk as u8) - 0x41 + b'a';
            let ch = if shift {
                (base as char).to_ascii_uppercase()
            } else {
                base as char
            };
            LogicalKey::Char(ch)
        }
        0x30..=0x39 => LogicalKey::Char(vk as u8 as char),
        0xDB => LogicalKey::Char(if shift { '{' } else { '[' }),
        0xDD => LogicalKey::Char(if shift { '}' } else { ']' }),
        _ => LogicalKey::Unknown(vk),
    }
}

/// Atomic edit plan executed inside Windows `ITfEditSession`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TsfEditPlan {
    /// Let the target application handle the keystroke directly (`*pfEaten = FALSE`).
    PassThrough,
    /// Consume keystroke with no text mutation.
    ConsumeOnly,
    /// Replace active `ITfComposition` range with `text_utf16` and attach optional underline.
    UpdateComposition {
        text_utf16: Vec<u16>,
        underline: bool,
    },
    /// Commit `text_utf16` cleanly and close the active `ITfComposition`.
    /// When `pass_through_key` is true, `OnKeyDown` sets `*pfEaten = FALSE` after committing
    /// so `Enter`/`Tab` still perform form submission or navigation.
    CommitComposition {
        text_utf16: Vec<u16>,
        pass_through_key: bool,
    },
    /// Delete `delete_utf16_before_caret` UTF-16 code units before caret and insert `insert_utf16`.
    DirectReplace {
        delete_utf16_before_caret: usize,
        insert_utf16: Vec<u16>,
    },
    /// Close active `ITfComposition` cleanly without touching text and pass key through.
    EndCompositionAndPassThrough,
}

/// Stateful per-`ZgoTextService` TSF controller mediating between `InputSession` and Win32 TSF.
#[derive(Debug)]
pub struct TsfSessionController {
    session: InputSession,
    presentation_mode: PresentationMode,
    underline_style: UnderlineStyle,
    composition_active: bool,
    last_word_str: String,
    is_secure_or_disabled: bool,
    last_config_generation: u64,
    process_name: String,
    window_title: String,
    uia_control: UiaControlKind,
    direct_commit_apps: Vec<String>,
    app_rules: Vec<AppRule>,
    base_vietnamese_enabled: bool,
    base_input_method: InputMethod,
}

impl Default for TsfSessionController {
    fn default() -> Self {
        Self::new()
    }
}

impl TsfSessionController {
    pub fn new() -> Self {
        let session = InputSession::default();
        let base_vietnamese_enabled = session.settings().vietnamese_enabled;
        let base_input_method = session.settings().input_method;
        Self {
            session,
            presentation_mode: PresentationMode::CompositionUnderline,
            underline_style: UnderlineStyle::Dot,
            composition_active: false,
            last_word_str: String::new(),
            is_secure_or_disabled: false,
            last_config_generation: 0,
            process_name: String::new(),
            window_title: String::new(),
            uia_control: UiaControlKind::Unknown,
            direct_commit_apps: Vec::new(),
            app_rules: Vec::new(),
            base_vietnamese_enabled,
            base_input_method,
        }
    }

    pub fn session(&self) -> &InputSession {
        &self.session
    }

    pub fn session_mut(&mut self) -> &mut InputSession {
        &mut self.session
    }

    pub fn is_composition_active(&self) -> bool {
        self.composition_active
    }

    pub fn is_secure_or_disabled(&self) -> bool {
        self.is_secure_or_disabled || self.uia_control == UiaControlKind::Password
    }

    pub fn last_config_generation(&self) -> u64 {
        self.last_config_generation
    }

    pub fn effective_underline_style(&self) -> UnderlineStyle {
        self.underline_style
    }

    fn best_matching_rule(&self) -> Option<&AppRule> {
        self.app_rules
            .iter()
            .filter(|rule| rule.matches(&self.process_name, &self.window_title, self.uia_control))
            .max_by_key(|rule| (rule.priority, rule.specificity()))
    }

    fn reconcile_active_rules(&mut self) {
        let matched_vn = self
            .best_matching_rule()
            .and_then(|rule| rule.vietnamese_enabled);
        let matched_method = self.best_matching_rule().and_then(|rule| rule.input_method);

        let settings = self.session.settings_mut();
        settings.vietnamese_enabled = matched_vn.unwrap_or(self.base_vietnamese_enabled);
        settings.input_method = matched_method.unwrap_or(self.base_input_method);
    }

    pub fn effective_presentation_mode(&self) -> PresentationMode {
        if let Some(mode) = self
            .best_matching_rule()
            .and_then(|rule| rule.presentation_mode)
        {
            return mode;
        }
        if !self.process_name.is_empty()
            && self
                .direct_commit_apps
                .iter()
                .any(|app| glob_match_ascii_ci(app, &self.process_name))
        {
            PresentationMode::DirectCommit
        } else {
            self.presentation_mode
        }
    }

    pub fn set_process_name(&mut self, process_name: impl Into<String>) {
        self.process_name = process_name.into();
        self.reconcile_active_rules();
    }

    pub fn set_window_context(
        &mut self,
        process_name: impl Into<String>,
        window_title: impl Into<String>,
        uia_control: UiaControlKind,
    ) {
        self.process_name = process_name.into();
        self.window_title = window_title.into();
        self.uia_control = uia_control;
        self.reconcile_active_rules();
    }

    pub fn set_presentation_mode(&mut self, mode: PresentationMode) {
        self.presentation_mode = mode;
    }

    pub fn set_underline_style(&mut self, style: UnderlineStyle) {
        self.underline_style = style;
    }

    /// Applies an updated `SharedConfigSnapshot` pushed by `zgo-host.exe`.
    pub fn apply_config_snapshot(&mut self, generation: u64, snapshot: &SharedConfigSnapshot) {
        self.last_config_generation = generation;
        self.base_vietnamese_enabled = snapshot.settings.vietnamese_enabled;
        self.base_input_method = snapshot.settings.input_method;
        *self.session.settings_mut() = snapshot.settings.clone();
        self.presentation_mode = snapshot.presentation_mode;
        self.underline_style = snapshot.underline_style;
        self.direct_commit_apps = snapshot.direct_commit_apps.clone();
        self.app_rules = snapshot.app_rules.clone();

        if self.process_name.is_empty() && !snapshot.active_process_name.is_empty() {
            self.process_name = snapshot.active_process_name.clone();
        }
        if snapshot.active_process_name.is_empty()
            || self
                .process_name
                .eq_ignore_ascii_case(&snapshot.active_process_name)
        {
            self.window_title = snapshot.active_window_title.clone();
            self.uia_control = snapshot.active_uia_control;
        } else {
            self.window_title.clear();
            self.uia_control = UiaControlKind::Unknown;
        }
        self.reconcile_active_rules();

        self.session.macros_mut().clear();
        for (trigger, content) in &snapshot.macros {
            self.session.macros_mut().add_macro(trigger, content);
        }

        let ud = self.session.user_dictionary_mut();
        *ud = zgo_core::UserDictionary::new();
        for word in &snapshot.user_dictionary {
            ud.insert(word);
        }
    }

    /// Dry-run key inspection for `ITfKeyEventSink::OnTestKeyDown` — MUST NOT mutate engine state.
    pub fn on_test_key_down(&self, raw: RawWinKeyEvent) -> bool {
        if self.is_secure_or_disabled() {
            return false;
        }
        let ev = raw.to_input_event();
        if ev.has_control_modifier || (ev.is_repeat && ev.key != LogicalKey::Backspace) {
            return false;
        }
        if ev.key.is_navigation_key() {
            return false;
        }

        let peek_action = self.session.peek(&ev);
        if !matches!(peek_action, InputAction::PassThrough | InputAction::Reset) {
            return true;
        }

        match ev.key {
            LogicalKey::Backspace => !self.session.engine().is_empty(),
            LogicalKey::Space | LogicalKey::Enter | LogicalKey::Tab => self.composition_active,
            LogicalKey::Char(ch) => {
                let vn_enabled = self.session.settings().vietnamese_enabled;
                if VNEngine::is_word_break(ch, self.session.method()) {
                    self.composition_active
                } else {
                    vn_enabled
                }
            }
            _ => false,
        }
    }

    /// Handles a key event inside `ITfKeyEventSink::OnKeyDown` and returns an atomic edit plan.
    pub fn on_key_down(&mut self, raw: RawWinKeyEvent) -> TsfEditPlan {
        if self.is_secure_or_disabled() {
            let was_active = self.composition_active;
            self.clear_composition_tracking();
            self.session.reset();
            return if was_active {
                TsfEditPlan::EndCompositionAndPassThrough
            } else {
                TsfEditPlan::PassThrough
            };
        }

        let ev = raw.to_input_event();
        let was_active = self.composition_active;
        let mode = self.effective_presentation_mode();
        let action = self.session.handle(&ev);
        let new_word = self.session.current_word();
        let engine_empty = self.session.engine().is_empty();

        match mode {
            PresentationMode::CompositionUnderline => {
                self.plan_composition_mode(action, &ev, &new_word, engine_empty, was_active)
            }
            PresentationMode::DirectCommit => {
                self.plan_direct_commit_mode(action, &ev, &new_word, engine_empty)
            }
        }
    }

    fn plan_composition_mode(
        &mut self,
        action: InputAction,
        ev: &InputEvent,
        new_word: &str,
        engine_empty: bool,
        was_active: bool,
    ) -> TsfEditPlan {
        let underline = !matches!(self.underline_style, UnderlineStyle::None);

        match action {
            InputAction::Consume => {
                if was_active {
                    TsfEditPlan::ConsumeOnly
                } else {
                    TsfEditPlan::PassThrough
                }
            }
            InputAction::Reset => {
                let prev = std::mem::take(&mut self.last_word_str);
                self.composition_active = false;
                if was_active {
                    if !prev.is_empty() {
                        TsfEditPlan::CommitComposition {
                            text_utf16: prev.encode_utf16().collect(),
                            pass_through_key: true,
                        }
                    } else {
                        TsfEditPlan::EndCompositionAndPassThrough
                    }
                } else {
                    TsfEditPlan::PassThrough
                }
            }
            InputAction::Commit { text } => {
                self.clear_composition_tracking();
                TsfEditPlan::CommitComposition {
                    text_utf16: text.encode_utf16().collect(),
                    pass_through_key: false,
                }
            }
            InputAction::Replace {
                full_composition, ..
            } => {
                if engine_empty {
                    // Word boundary restore or macro replacement: commit final text & close composition.
                    self.clear_composition_tracking();
                    TsfEditPlan::CommitComposition {
                        text_utf16: full_composition.encode_utf16().collect(),
                        pass_through_key: false,
                    }
                } else {
                    self.composition_active = true;
                    self.last_word_str = full_composition.clone();
                    TsfEditPlan::UpdateComposition {
                        text_utf16: full_composition.encode_utf16().collect(),
                        underline,
                    }
                }
            }
            InputAction::PassThrough => {
                if !engine_empty {
                    self.composition_active = true;
                    self.last_word_str = new_word.to_string();
                    TsfEditPlan::UpdateComposition {
                        text_utf16: new_word.encode_utf16().collect(),
                        underline,
                    }
                } else if was_active {
                    let mut final_text = std::mem::take(&mut self.last_word_str);
                    self.composition_active = false;
                    match ev.key {
                        LogicalKey::Backspace => TsfEditPlan::CommitComposition {
                            text_utf16: Vec::new(),
                            pass_through_key: false,
                        },
                        LogicalKey::Space => {
                            final_text.push(' ');
                            TsfEditPlan::CommitComposition {
                                text_utf16: final_text.encode_utf16().collect(),
                                pass_through_key: false,
                            }
                        }
                        LogicalKey::Enter | LogicalKey::Tab => TsfEditPlan::CommitComposition {
                            text_utf16: final_text.encode_utf16().collect(),
                            pass_through_key: true,
                        },
                        LogicalKey::Char(ch) => {
                            final_text.push(ch);
                            TsfEditPlan::CommitComposition {
                                text_utf16: final_text.encode_utf16().collect(),
                                pass_through_key: false,
                            }
                        }
                        _ => TsfEditPlan::EndCompositionAndPassThrough,
                    }
                } else {
                    self.clear_composition_tracking();
                    TsfEditPlan::PassThrough
                }
            }
        }
    }

    fn plan_direct_commit_mode(
        &mut self,
        action: InputAction,
        ev: &InputEvent,
        new_word: &str,
        engine_empty: bool,
    ) -> TsfEditPlan {
        self.composition_active = false;
        match action {
            InputAction::Consume => TsfEditPlan::ConsumeOnly,
            InputAction::Reset => {
                self.last_word_str.clear();
                TsfEditPlan::PassThrough
            }
            InputAction::Commit { text } => {
                let delete_utf16_before_caret = self.last_word_str.encode_utf16().count();
                self.last_word_str.clear();
                TsfEditPlan::DirectReplace {
                    delete_utf16_before_caret,
                    insert_utf16: text.encode_utf16().collect(),
                }
            }
            InputAction::Replace {
                backspaces,
                text,
                full_composition,
            } => {
                let delete_utf16_before_caret: usize = self
                    .last_word_str
                    .chars()
                    .rev()
                    .take(backspaces)
                    .map(|c| c.len_utf16())
                    .sum();
                if engine_empty {
                    self.last_word_str.clear();
                } else {
                    self.last_word_str = full_composition;
                }
                TsfEditPlan::DirectReplace {
                    delete_utf16_before_caret,
                    insert_utf16: text.encode_utf16().collect(),
                }
            }
            InputAction::PassThrough => {
                if !engine_empty {
                    let prev_chars = self.last_word_str.chars().count();
                    let tail: String = new_word.chars().skip(prev_chars).collect();
                    self.last_word_str = new_word.to_string();
                    if tail.is_empty() && ev.key == LogicalKey::Backspace {
                        TsfEditPlan::PassThrough
                    } else {
                        TsfEditPlan::DirectReplace {
                            delete_utf16_before_caret: 0,
                            insert_utf16: tail.encode_utf16().collect(),
                        }
                    }
                } else {
                    self.last_word_str.clear();
                    TsfEditPlan::PassThrough
                }
            }
        }
    }

    pub fn on_composition_terminated(&mut self) {
        self.clear_composition_tracking();
        self.session.reset();
    }

    pub fn on_focus_changed(&mut self, is_secure_or_disabled: bool) {
        self.clear_composition_tracking();
        self.is_secure_or_disabled = is_secure_or_disabled;
        self.session.notify_focus_changed();
    }

    pub fn on_external_text_edit(&mut self) {
        self.clear_composition_tracking();
        self.session.reset();
    }

    pub fn toggle_vietnamese(&mut self) -> bool {
        let next = !self.session.settings().vietnamese_enabled;
        self.clear_composition_tracking();
        self.base_vietnamese_enabled = next;
        self.session.set_vietnamese_enabled(next);
        next
    }

    fn clear_composition_tracking(&mut self) {
        self.composition_active = false;
        self.last_word_str.clear();
    }
}

/// Thin stateless/stateful adapter kept compatible with M1 contract tests.
#[derive(Default)]
pub struct TsfKeyRouter {
    session: InputSession,
}

impl TsfKeyRouter {
    pub fn test_key_down(&self, event: &InputEvent) -> bool {
        !matches!(self.session.peek(event), InputAction::PassThrough)
    }

    pub fn key_down(&mut self, event: &InputEvent) -> InputAction {
        self.session.handle(event)
    }
}
