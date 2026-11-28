//! Core OS-agnostic linguistic engine and input session layer for zGo.

use serde::{Deserialize, Serialize};

/// Supported Vietnamese input methods.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum InputMethod {
    Telex,
    Vni,
    SimpleTelex1,
    SimpleTelex2,
    Adaptive,
}

/// Supported Vietnamese output encodings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CodeTable {
    Unicode,
    UnicodeCompound,
    Tcvn3,
    VniWindows,
    Cp1258,
}

/// Hardware-normalized key identity (QWERTY-aligned across QWERTY/QWERTZ/AZERTY).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LogicalKey {
    Char(char),
    Backspace,
    Space,
    Enter,
    Tab,
    Escape,
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    ArrowDown,
    Home,
    End,
    PageUp,
    PageDown,
    Unknown(u16),
}

/// Normalized input event passed from transport layers (TSF or test harness).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputEvent {
    pub key: LogicalKey,
    pub is_uppercase: bool,
    pub has_control_modifier: bool,
    pub is_repeat: bool,
}

/// Action returned by `InputSession` to the transport layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputAction {
    PassThrough,
    Consume,
    Replace {
        backspaces: usize,
        text: String,
        full_composition: String,
    },
    Commit {
        text: String,
    },
    Reset,
}

/// Stateful typing session coordinating `VNEngine`, macros, and policy state.
#[derive(Debug)]
pub struct InputSession {
    method: InputMethod,
    code_table: CodeTable,
    vietnamese_enabled: bool,
}

impl Default for InputSession {
    fn default() -> Self {
        Self::new(InputMethod::Telex, CodeTable::Unicode)
    }
}

impl InputSession {
    pub fn new(method: InputMethod, code_table: CodeTable) -> Self {
        Self {
            method,
            code_table,
            vietnamese_enabled: true,
        }
    }

    pub fn method(&self) -> InputMethod {
        self.method
    }

    pub fn code_table(&self) -> CodeTable {
        self.code_table
    }

    pub fn set_vietnamese_enabled(&mut self, enabled: bool) {
        self.vietnamese_enabled = enabled;
    }

    /// Dry-run inspection for TSF `OnTestKeyDown` — MUST NOT mutate engine state.
    pub fn peek(&self, event: &InputEvent) -> InputAction {
        if !self.vietnamese_enabled || event.has_control_modifier {
            return InputAction::PassThrough;
        }
        match event.key {
            LogicalKey::Char(_) => InputAction::PassThrough,
            _ => InputAction::PassThrough,
        }
    }

    /// Processes a normalized key event and updates composition state.
    pub fn handle(&mut self, event: &InputEvent) -> InputAction {
        self.peek(event)
    }
}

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
