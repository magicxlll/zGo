//! High-level stateful typing session (`InputSession.swift` parity) with non-mutating `peek`.

use crate::data::encode_word;
use crate::dictionary::UserDictionary;
use crate::engine::VNEngine;
use crate::keys::LogicalKey;
use crate::macro_engine::MacroManager;
use crate::types::{
    CodeTable, EngineSettings, HookCodeState, HookResult, InputAction, InputEvent, InputMethod,
};

/// Stateful typing session coordinating `VNEngine`, macros, and dictionary policy.
///
/// Transport layers (such as Windows `zgo-tsf`) call:
/// - `peek(&event)` in `ITfKeyEventSink::OnTestKeyDown` (guaranteed non-mutating).
/// - `handle(&event)` in `ITfKeyEventSink::OnKeyDown`.
#[derive(Debug, Clone)]
pub struct InputSession {
    settings: EngineSettings,
    engine: VNEngine,
    macros: MacroManager,
    user_dict: UserDictionary,
    english_macro_buf: String,
}

impl Default for InputSession {
    fn default() -> Self {
        Self::new(InputMethod::Telex, CodeTable::Unicode)
    }
}

impl InputSession {
    pub fn new(method: InputMethod, code_table: CodeTable) -> Self {
        let settings = EngineSettings {
            input_method: method,
            code_table,
            ..Default::default()
        };
        Self {
            settings,
            engine: VNEngine::new(),
            macros: MacroManager::new(),
            user_dict: UserDictionary::new(),
            english_macro_buf: String::new(),
        }
    }

    pub fn with_settings(settings: EngineSettings) -> Self {
        Self {
            settings,
            engine: VNEngine::new(),
            macros: MacroManager::new(),
            user_dict: UserDictionary::new(),
            english_macro_buf: String::new(),
        }
    }

    pub fn method(&self) -> InputMethod {
        self.settings.input_method
    }

    pub fn code_table(&self) -> CodeTable {
        self.settings.code_table
    }

    pub fn settings(&self) -> &EngineSettings {
        &self.settings
    }

    pub fn settings_mut(&mut self) -> &mut EngineSettings {
        &mut self.settings
    }

    pub fn set_vietnamese_enabled(&mut self, enabled: bool) {
        self.settings.vietnamese_enabled = enabled;
        self.engine.reset();
        self.english_macro_buf.clear();
    }

    pub fn macros(&self) -> &MacroManager {
        &self.macros
    }

    pub fn macros_mut(&mut self) -> &mut MacroManager {
        &mut self.macros
    }

    pub fn user_dictionary(&self) -> &UserDictionary {
        &self.user_dict
    }

    pub fn user_dictionary_mut(&mut self) -> &mut UserDictionary {
        &mut self.user_dict
    }

    pub fn engine(&self) -> &VNEngine {
        &self.engine
    }

    pub fn current_word(&self) -> String {
        self.engine.get_current_word(self.settings.code_table)
    }

    pub fn reset(&mut self) {
        self.engine.reset();
        self.english_macro_buf.clear();
    }

    pub fn notify_focus_changed(&mut self) {
        self.engine.reset();
        self.english_macro_buf.clear();
    }

    /// Dry-run inspection for TSF `OnTestKeyDown` — guaranteed NOT to mutate `self`.
    pub fn peek(&self, event: &InputEvent) -> InputAction {
        let mut temp_engine = self.engine.clone();
        let mut temp_eng_macro = self.english_macro_buf.clone();
        Self::dispatch_event(
            &self.settings,
            &self.macros,
            &self.user_dict,
            &mut temp_engine,
            &mut temp_eng_macro,
            event,
        )
    }

    /// Processes a normalized key event, mutating engine state and returning the edit action.
    pub fn handle(&mut self, event: &InputEvent) -> InputAction {
        Self::dispatch_event(
            &self.settings,
            &self.macros,
            &self.user_dict,
            &mut self.engine,
            &mut self.english_macro_buf,
            event,
        )
    }

    fn dispatch_event(
        settings: &EngineSettings,
        macros: &MacroManager,
        user_dict: &UserDictionary,
        engine: &mut VNEngine,
        english_macro_buf: &mut String,
        event: &InputEvent,
    ) -> InputAction {
        if event.is_repeat && event.key != LogicalKey::Backspace {
            engine.reset_with_cursor_moved();
            english_macro_buf.clear();
            return InputAction::PassThrough;
        }

        if event.has_control_modifier {
            if event.key.is_navigation_key() {
                engine.reset_with_cursor_moved();
            } else {
                engine.reset();
            }
            english_macro_buf.clear();
            return InputAction::Reset;
        }

        if event.key == LogicalKey::Backspace {
            if !settings.vietnamese_enabled {
                if settings.use_macro && settings.use_macro_in_english_mode {
                    english_macro_buf.pop();
                }
                return InputAction::PassThrough;
            }
            let res = engine.process_backspace(settings);
            return Self::to_input_action(&res, engine, settings.code_table);
        }

        if event.key.is_navigation_key() {
            engine.reset_with_cursor_moved();
            english_macro_buf.clear();
            return InputAction::Reset;
        }

        if event.key == LogicalKey::Tab {
            if !engine.is_empty() {
                let res = engine.process_word_break(settings, macros, Some(user_dict), '\t');
                let action = Self::to_input_action(&res, engine, settings.code_table);
                if action != InputAction::PassThrough {
                    return action;
                }
            }
            engine.reset();
            english_macro_buf.clear();
            return InputAction::Reset;
        }

        let boundary_char = match event.key {
            LogicalKey::Space => Some(' '),
            LogicalKey::Enter => Some('\r'),
            LogicalKey::Char(ch) => Some(ch),
            _ => None,
        };
        let Some(ch) = boundary_char else {
            return InputAction::PassThrough;
        };

        let english_macro_mode = !settings.vietnamese_enabled
            && settings.use_macro
            && settings.use_macro_in_english_mode;
        if !settings.vietnamese_enabled && !english_macro_mode {
            return InputAction::PassThrough;
        }

        if english_macro_mode {
            if !ch.is_alphanumeric() {
                if let Some(m) = macros.find_macro(
                    english_macro_buf,
                    settings.auto_caps_macro,
                    settings.code_table,
                ) {
                    let backspaces = english_macro_buf.chars().count();
                    let mut text = m.expanded;
                    text.push(ch);
                    english_macro_buf.clear();
                    return InputAction::Replace {
                        backspaces,
                        text: text.clone(),
                        full_composition: text,
                    };
                }
                english_macro_buf.clear();
                return InputAction::PassThrough;
            }
            english_macro_buf.push(ch);
            return InputAction::PassThrough;
        }

        if VNEngine::is_word_break(ch, settings.input_method) {
            if engine.is_empty() {
                engine.update_upper_case_status(ch);
                engine.reset();
                return InputAction::PassThrough;
            }
            let res = engine.process_word_break(settings, macros, Some(user_dict), ch);
            return Self::to_input_action(&res, engine, settings.code_table);
        }

        let Some((kc, is_shifted)) = event.key.to_keycode(event.is_uppercase) else {
            return InputAction::PassThrough;
        };
        let is_upper = if ch.is_ascii_alphabetic() {
            ch.is_ascii_uppercase() || event.is_uppercase
        } else {
            event.is_uppercase
        };
        let res = engine.process_key(settings, Some(user_dict), kc, is_upper, is_shifted);
        Self::to_input_action(&res, engine, settings.code_table)
    }

    fn to_input_action(res: &HookResult, engine: &VNEngine, code_table: CodeTable) -> InputAction {
        match res.state {
            HookCodeState::DoNothing | HookCodeState::BreakWord => InputAction::PassThrough,
            HookCodeState::Macro => {
                if let Some(ref replacement) = res.macro_replacement {
                    InputAction::Replace {
                        backspaces: res.backspace_count,
                        text: replacement.clone(),
                        full_composition: replacement.clone(),
                    }
                } else {
                    InputAction::PassThrough
                }
            }
            HookCodeState::WillProcess
            | HookCodeState::Restore
            | HookCodeState::RestoreAndStartNewSession => {
                let text = encode_word(&res.output_chars, code_table);
                if res.backspace_count == 0 && text.is_empty() {
                    InputAction::Consume
                } else {
                    InputAction::Replace {
                        backspaces: res.backspace_count,
                        text: text.clone(),
                        full_composition: if engine.is_empty() {
                            text
                        } else {
                            engine.get_current_word(code_table)
                        },
                    }
                }
            }
        }
    }
}
