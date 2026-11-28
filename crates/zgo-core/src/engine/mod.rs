//! Core `VNEngine` state machine orchestrating keystrokes, backspace, undo, and word boundaries.

mod orthography;
mod transforms;

use crate::buffer::{BufferSnapshot, TypingBuffer, TypingHistory};
use crate::data::{
    encode_word, is_break_code, is_letter_key, is_macro_break_code, is_processing_char,
    push_encoded_char,
};
use crate::dictionary::UserDictionary;
use crate::english::{
    has_english_start_pattern, is_definitely_english, is_definitely_not_vietnamese_for_raw_input,
};
use crate::keys::{char_to_keycode, keycode::*, keycode_to_char, KeyCode};
use crate::macro_engine::MacroManager;
use crate::types::{
    CodeTable, EngineSettings, HookCodeState, HookResult, InputMethod, CAPS_MASK, CHAR_IS_SHIFT,
    PURE_CHARACTER_MASK,
};

#[derive(Debug, Clone)]
pub struct VNEngine {
    pub(crate) buffer: TypingBuffer,
    pub(crate) history: TypingHistory,
    pub(crate) hook_state: HookResult,

    pub(crate) vowel_count: usize,
    pub(crate) vowel_start_index: usize,
    pub(crate) vowel_end_index: usize,
    pub(crate) has_end_consonant: bool,

    pub(crate) temp_disable_key: bool,
    pub(crate) force_literal_word: bool,
    pub(crate) upper_case_status: bool,
    pub(crate) space_count: usize,
    pub(crate) last_key_is_special: bool,
    pub(crate) has_handle_quick_consonant: bool,

    pub(crate) cursor_moved_since_reset: bool,
    pub(crate) focus_changed_during_typing: bool,
    pub(crate) buffer_desync_detected: bool,

    pub(crate) spell_scratch: String,
    pub(crate) word_scratch: String,
    pub(crate) raw_scratch: String,
}

impl Default for VNEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl VNEngine {
    pub fn new() -> Self {
        Self {
            buffer: TypingBuffer::new(),
            history: TypingHistory::default(),
            hook_state: HookResult::default(),
            vowel_count: 0,
            vowel_start_index: 0,
            vowel_end_index: 0,
            has_end_consonant: false,
            temp_disable_key: false,
            force_literal_word: false,
            upper_case_status: false,
            space_count: 0,
            last_key_is_special: false,
            has_handle_quick_consonant: false,
            cursor_moved_since_reset: false,
            focus_changed_during_typing: false,
            buffer_desync_detected: false,
            spell_scratch: String::with_capacity(64),
            word_scratch: String::with_capacity(64),
            raw_scratch: String::with_capacity(64),
        }
    }

    pub fn buffer(&self) -> &TypingBuffer {
        &self.buffer
    }

    pub fn len(&self) -> usize {
        self.buffer.count()
    }

    pub fn is_empty(&self) -> bool {
        self.buffer.is_empty()
    }

    pub fn reset(&mut self) {
        self.buffer.clear();
        self.hook_state = HookResult::default();
        self.vowel_count = 0;
        self.vowel_start_index = 0;
        self.vowel_end_index = 0;
        self.has_end_consonant = false;
        self.temp_disable_key = false;
        self.force_literal_word = false;
        self.last_key_is_special = false;
        self.has_handle_quick_consonant = false;
        self.space_count = 0;
        self.cursor_moved_since_reset = false;
        self.focus_changed_during_typing = false;
        self.buffer_desync_detected = false;
    }

    pub fn reset_with_cursor_moved(&mut self) {
        self.reset();
        self.history.clear();
        self.cursor_moved_since_reset = true;
    }

    pub fn update_upper_case_status(&mut self, boundary: char) {
        if matches!(boundary, '.' | '!' | '?') {
            self.upper_case_status = true;
        } else if boundary != ' ' && boundary != '\n' && boundary != '\r' {
            self.upper_case_status = false;
        }
    }

    pub fn is_word_break(ch: char, method: InputMethod) -> bool {
        let Some((kc, shifted)) = char_to_keycode(ch) else {
            return true;
        };
        if !is_processing_char(method, false, kc) && !ch.is_ascii_alphanumeric() {
            return true;
        }
        is_break_code(kc, shifted)
    }

    pub fn has_vietnamese_processing(&self) -> bool {
        self.buffer
            .entries()
            .iter()
            .any(|e| e.has_tone() || e.has_tone_w() || e.has_mark() || e.is_standalone)
    }

    pub fn get_current_word(&self, code_table: CodeTable) -> String {
        let mut out = String::with_capacity(self.buffer.count() * 2);
        for e in self.buffer.entries() {
            push_encoded_char(&mut out, e.typed_data, code_table);
        }
        out
    }

    pub(crate) fn get_current_word_into_scratch(&mut self, settings: &EngineSettings) {
        self.word_scratch.clear();
        for e in self.buffer.entries() {
            push_encoded_char(&mut self.word_scratch, e.typed_data, settings.code_table);
        }
    }

    /// Processes a single non-boundary keystroke (`VNEngine.processKey` parity).
    pub fn process_key(
        &mut self,
        settings: &EngineSettings,
        user_dict: Option<&UserDictionary>,
        key_code: KeyCode,
        is_caps: bool,
        is_shifted: bool,
    ) -> HookResult {
        self.hook_state = HookResult::default();
        self.has_handle_quick_consonant = false;
        let displayed_before = self.buffer.count();

        if !settings.vietnamese_enabled {
            return HookResult::default();
        }

        if self.force_literal_word {
            self.buffer.append_key(key_code, is_caps, is_shifted);
            if settings.upper_case_first_char && self.upper_case_status && self.buffer.count() == 1
            {
                self.upper_case_first_character();
                self.upper_case_status = false;
            }
            return self.hook_state.clone();
        }

        // Check early English pattern on raw input before any transformation
        self.buffer.raw_string_into(&mut self.raw_scratch);
        if let Some(ch) = keycode_to_char(key_code, is_caps || is_shifted) {
            self.raw_scratch.push(ch);
        }
        if self.buffer.is_empty()
            && is_definitely_not_vietnamese_for_raw_input(
                &self.raw_scratch,
                settings.input_method,
                settings.allow_consonant_zfwj,
            )
        {
            self.force_literal_word = true;
            self.temp_disable_key = true;
            self.buffer.append_key(key_code, is_caps, is_shifted);
            return HookResult::default();
        }

        // Adaptive Mode: if raw prefix cannot be Vietnamese and isn't Telex double starter
        if settings.input_method.is_adaptive()
            && is_definitely_not_vietnamese_for_raw_input(
                &self.raw_scratch,
                settings.input_method,
                settings.allow_consonant_zfwj,
            )
        {
            self.force_literal_word = true;
            self.temp_disable_key = true;
            self.buffer.append_key(key_code, is_caps, is_shifted);
            return HookResult::default();
        }

        let special_key = self.is_special_key(settings, key_code);
        if is_processing_char(settings.input_method, false, key_code) {
            if !self.temp_disable_key {
                self.handle_main_key(settings, key_code, is_caps, is_shifted);
            } else {
                self.insert_key(settings, key_code, is_caps, is_shifted, true);
            }
        } else {
            // Digits/symbols under Telex/SimpleTelex act as literal append without resetting
            self.insert_key(settings, key_code, is_caps, is_shifted, true);
        }

        self.last_key_is_special = special_key;

        // Auto capitalize first character after sentence terminator `. ! ?`
        if settings.upper_case_first_char && self.upper_case_status && self.buffer.count() == 1 {
            self.upper_case_first_character();
            self.upper_case_status = false;
        }

        // Instant restore on English pattern mid-word
        if settings.instant_restore_on_wrong_spelling
            && self.buffer.count() >= 3
            && self.has_vietnamese_processing()
        {
            self.get_current_word_into_scratch(settings);
            if has_english_start_pattern(&self.word_scratch) {
                self.temp_disable_key = true;
                let _ = self.check_restore_if_wrong_spelling(HookCodeState::Restore, settings);
                self.force_literal_word = true;
                return self.hook_state.clone();
            }
        }

        // Early literal guard on dead structural states
        if self.apply_early_literal_guard(
            settings,
            user_dict,
            key_code,
            is_caps,
            is_shifted,
            displayed_before,
        ) {
            return self.hook_state.clone();
        }

        self.hook_state.clone()
    }

    /// Processes Backspace inside buffer or pops previous word from history (`handleDelete` parity).
    pub fn process_backspace(&mut self, settings: &EngineSettings) -> HookResult {
        self.hook_state = HookResult::default();
        if !settings.vietnamese_enabled {
            return HookResult::default();
        }

        if self.buffer.is_empty() {
            if self.space_count > 0 {
                self.space_count -= 1;
            }
            if self.space_count == 0 {
                if let Some(prev) = self.history.pop() {
                    self.buffer = prev.buffer;
                    self.last_key_is_special = prev.last_is_special;
                    self.temp_disable_key = prev.temp_disable_key;
                    self.space_count = prev.space_count;
                    self.force_literal_word = false;
                    self.find_and_calculate_vowel(true);
                }
            }
            return HookResult::default();
        }

        self.buffer.remove_last();
        if !self.buffer.is_empty() && !self.force_literal_word {
            self.check_spelling(settings, false);
            if !self.temp_disable_key {
                self.check_vowel_auto_fix(settings, 0);
                self.check_mark_position(settings, 0);
            }
        } else {
            self.temp_disable_key = false;
            self.force_literal_word = false;
        }
        self.hook_state.clone()
    }

    /// Processes word boundary characters: macros, dictionary/spelling restoration, and history save.
    pub fn process_word_break(
        &mut self,
        settings: &EngineSettings,
        macros: &MacroManager,
        user_dict: Option<&UserDictionary>,
        boundary: char,
    ) -> HookResult {
        self.hook_state = HookResult::default();
        let (kc, is_shifted) = char_to_keycode(boundary).unwrap_or((KEY_SPACE, false));

        if self.buffer.is_empty() {
            self.update_upper_case_status(boundary);
            self.space_count += 1;
            return HookResult::default();
        }

        // Save snapshot BEFORE modifying/clearing so Backspace after space restores the word
        if !self.force_literal_word {
            self.history.push(BufferSnapshot {
                buffer: self.buffer.clone(),
                last_is_special: self.last_key_is_special,
                temp_disable_key: self.temp_disable_key,
                space_count: 1,
                temp_off_engine: self.temp_disable_key,
            });
        }

        // 1. Macro expansion check on macro break boundaries
        if settings.use_macro && is_macro_break_code(kc, is_shifted) {
            self.get_current_word_into_scratch(settings);
            if let Some(m) = macros.find_macro(
                &self.word_scratch,
                settings.auto_caps_macro,
                settings.code_table,
            ) {
                let mut text = m.expanded;
                text.push(boundary);
                self.hook_state.state = HookCodeState::Macro;
                self.hook_state.backspace_count = self.buffer.count();
                self.hook_state.new_char_count = text.chars().count();
                self.hook_state.macro_replacement = Some(text);
                self.hook_state.macro_trigger_char = Some(boundary);
                let result = self.hook_state.clone();
                self.reset();
                self.update_upper_case_status(boundary);
                return result;
            }
        }

        // 2. Restore invalid Vietnamese / English word at boundary
        let is_restore_trigger = matches!(kc, KEY_SPACE | KEY_RETURN | KEY_ENTER | KEY_TAB)
            || is_break_code(kc, is_shifted);
        if is_restore_trigger
            && settings.check_spelling
            && settings.restore_if_wrong_spelling
            && !self.force_literal_word
            && !self.buffer_desync_detected
            && !self.cursor_moved_since_reset
            && !self.focus_changed_during_typing
        {
            self.get_current_word_into_scratch(settings);
            let mut is_valid = self.check_word_spelling(settings, user_dict);

            if is_valid
                && is_definitely_english(&self.word_scratch)
                && !self.has_vietnamese_processing()
            {
                is_valid = false;
            }

            if !is_valid {
                let has_vn = self.has_vietnamese_processing();
                if has_vn {
                    self.temp_disable_key = true;
                } else if !self.temp_disable_key {
                    self.check_spelling(settings, true);
                }

                if self.temp_disable_key
                    && has_vn
                    && self.check_restore_if_wrong_spelling(HookCodeState::Restore, settings)
                {
                    // Append the boundary char to `output_chars` as pure literal (XKey vRestore parity)
                    let packed_boundary = (kc as u32)
                        | if is_shifted { CHAR_IS_SHIFT } else { 0 }
                        | PURE_CHARACTER_MASK;
                    self.hook_state.output_chars.push(packed_boundary);
                    self.hook_state.new_char_count = self.hook_state.output_chars.len();
                    let result = self.hook_state.clone();
                    self.reset();
                    self.update_upper_case_status(boundary);
                    return result;
                }
            }
        }

        // Check raw English-mode macro if we restored? Handled cleanly via reset below.
        let result = HookResult {
            state: HookCodeState::BreakWord,
            ..Default::default()
        };
        self.reset();
        self.update_upper_case_status(boundary);
        result
    }

    pub fn can_undo_typing(&self, settings: &EngineSettings) -> bool {
        if self.buffer.is_empty() || self.buffer.has_overflow() {
            return false;
        }
        if self.has_vietnamese_processing() {
            return true;
        }
        settings.undo_after_mark_cancel && self.buffer.keystroke_count() != self.buffer.count()
    }

    /// Reverts current transformed word back to its raw typed ASCII keystrokes (e.g. `ESC` undo).
    pub fn undo_typing(&mut self, settings: &EngineSettings) -> HookResult {
        if !self.can_undo_typing(settings) {
            return HookResult::default();
        }
        let raw = self.buffer.keystroke_sequence().to_vec();
        let old_count = self.buffer.count();
        self.hook_state = HookResult::default();
        self.hook_state.state = HookCodeState::Restore;
        self.hook_state.backspace_count = old_count;
        self.hook_state.new_char_count = raw.len();
        for ks in &raw {
            self.hook_state.output_chars.push(ks.as_packed_raw());
        }

        self.buffer.clear();
        for ks in &raw {
            self.buffer
                .append_key(ks.key_code, ks.is_caps, ks.is_shifted);
        }
        self.force_literal_word = true;
        self.temp_disable_key = true;
        let _ = is_letter_key;
        let _ = CAPS_MASK;
        let _ = encode_word;
        self.hook_state.clone()
    }
}
