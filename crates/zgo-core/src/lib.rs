//! Core OS-agnostic linguistic engine and input session layer for zGo.

pub mod buffer;
pub mod convert_tool;
pub mod data;
pub mod dictionary;
pub mod engine;
pub mod english;
pub mod keys;
pub mod macro_engine;
pub mod session;
pub mod types;
pub mod vowel;

pub use convert_tool::{
    convert_code_table, remove_marks, to_capitalize, to_lowercase, to_sentence_case, to_uppercase,
};
pub use dictionary::{dictionary_len, DictionaryStyle, UserDictionary};
pub use engine::VNEngine;
pub use keys::{char_to_keycode, keycode, keycode_to_char, KeyCode, LogicalKey};
pub use macro_engine::{MacroEntry, MacroManager, MacroMatch};
pub use session::InputSession;
pub use types::{
    CodeTable, EngineSettings, HookCodeState, HookResult, InputAction, InputEvent, InputMethod,
    VNTone, VNVowel,
};

/// Returns the crate version for diagnostics and IPC handshake.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_session_passes_through_when_disabled() {
        let mut session = InputSession::default();
        session.set_vietnamese_enabled(false);
        let event = InputEvent {
            key: LogicalKey::Char('a'),
            is_uppercase: false,
            has_control_modifier: false,
            is_repeat: false,
        };
        assert_eq!(session.peek(&event), InputAction::PassThrough);
        assert_eq!(session.handle(&event), InputAction::PassThrough);
    }
}
