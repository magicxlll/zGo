//! Core domain types, bitmasks, settings, events, and actions for zGo.

use serde::{Deserialize, Serialize};
use smallvec::SmallVec;

use crate::keys::LogicalKey;

// -----------------------------------------------------------------------------
// Bitmasks for packed 32-bit Vietnamese character states (XKey/OpenKey parity)
// -----------------------------------------------------------------------------
pub const CHAR_MASK: u32 = 0xFFFF;
pub const CAPS_MASK: u32 = 0x1_0000;
pub const TONE_MASK: u32 = 0x2_0000;
pub const TONEW_MASK: u32 = 0x4_0000;
/// Sắc (`'`)
pub const MARK1_MASK: u32 = 0x8_0000;
/// Huyền (`` ` ``)
pub const MARK2_MASK: u32 = 0x10_0000;
/// Hỏi (`?`)
pub const MARK3_MASK: u32 = 0x20_0000;
/// Ngã (`~`)
pub const MARK4_MASK: u32 = 0x40_0000;
/// Nặng (`.`)
pub const MARK5_MASK: u32 = 0x80_0000;
pub const MARK_MASK: u32 = 0xF8_0000;
pub const STANDALONE_MASK: u32 = 0x100_0000;
pub const CHAR_IS_SHIFT: u32 = 0x200_0000;
pub const PURE_CHARACTER_MASK: u32 = 0x8000_0000;

/// Supported Vietnamese input methods.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum InputMethod {
    #[default]
    Telex,
    Vni,
    SimpleTelex1,
    SimpleTelex2,
    Adaptive,
}

impl InputMethod {
    pub fn uses_telex_rules(self) -> bool {
        !matches!(self, Self::Vni)
    }

    pub fn is_adaptive(self) -> bool {
        matches!(self, Self::Adaptive)
    }
}

/// Supported Vietnamese output encodings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CodeTable {
    #[default]
    Unicode,
    UnicodeCompound,
    Tcvn3,
    VniWindows,
    Cp1258,
}

/// Vietnamese tone marks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum VNTone {
    #[default]
    None,
    /// Dấu sắc (')
    Acute,
    /// Dấu huyền (`)
    Grave,
    /// Dấu hỏi (?)
    HookAbove,
    /// Dấu ngã (~)
    Tilde,
    /// Dấu nặng (.)
    DotBelow,
}

impl VNTone {
    #[inline]
    pub const fn mark_mask(self) -> u32 {
        match self {
            Self::None => 0,
            Self::Acute => MARK1_MASK,
            Self::Grave => MARK2_MASK,
            Self::HookAbove => MARK3_MASK,
            Self::Tilde => MARK4_MASK,
            Self::DotBelow => MARK5_MASK,
        }
    }

    #[inline]
    pub const fn from_mark_mask(word: u32) -> Self {
        match word & MARK_MASK {
            MARK1_MASK => Self::Acute,
            MARK2_MASK => Self::Grave,
            MARK3_MASK => Self::HookAbove,
            MARK4_MASK => Self::Tilde,
            MARK5_MASK => Self::DotBelow,
            _ => Self::None,
        }
    }

    /// Index `0..=5` into Unicode/code-table arrays.
    #[inline]
    pub const fn index(self) -> usize {
        match self {
            Self::None => 0,
            Self::Acute => 1,
            Self::Grave => 2,
            Self::HookAbove => 3,
            Self::Tilde => 4,
            Self::DotBelow => 5,
        }
    }
}

/// Vietnamese vowel diacritics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum VNVowel {
    #[default]
    None,
    /// Â, Ê, Ô
    Circumflex,
    /// Ơ, Ư
    Horn,
    /// Ă
    Breve,
}

/// Complete engine runtime configuration replacing global singletons.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineSettings {
    pub vietnamese_enabled: bool,
    pub input_method: InputMethod,
    pub code_table: CodeTable,
    pub check_spelling: bool,
    pub restore_if_wrong_spelling: bool,
    pub instant_restore_on_wrong_spelling: bool,
    pub use_modern_orthography: bool,
    pub free_mark: bool,
    pub quick_telex: bool,
    pub quick_start_consonant: bool,
    pub quick_end_consonant: bool,
    pub allow_consonant_zfwj: bool,
    pub upper_case_first_char: bool,
    pub undo_after_mark_cancel: bool,
    pub use_macro: bool,
    pub use_macro_in_english_mode: bool,
    pub auto_caps_macro: bool,
    pub fix_recommend_browser: bool,
    /// Dictionary-assisted English restoration at word boundaries.
    pub use_dictionary_spell_check: bool,
}

impl Default for EngineSettings {
    fn default() -> Self {
        Self {
            vietnamese_enabled: true,
            input_method: InputMethod::Telex,
            code_table: CodeTable::Unicode,
            check_spelling: true,
            restore_if_wrong_spelling: true,
            instant_restore_on_wrong_spelling: false,
            use_modern_orthography: true,
            free_mark: false,
            quick_telex: true,
            quick_start_consonant: false,
            quick_end_consonant: false,
            allow_consonant_zfwj: true,
            upper_case_first_char: false,
            undo_after_mark_cancel: false,
            use_macro: true,
            use_macro_in_english_mode: false,
            auto_caps_macro: false,
            fix_recommend_browser: false,
            use_dictionary_spell_check: true,
        }
    }
}

/// Normalized input event passed from transport layers (TSF or test harness).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputEvent {
    pub key: LogicalKey,
    pub is_uppercase: bool,
    pub has_control_modifier: bool,
    pub is_repeat: bool,
}

impl InputEvent {
    pub fn from_char(ch: char) -> Self {
        Self {
            key: LogicalKey::Char(ch),
            is_uppercase: ch.is_ascii_uppercase(),
            has_control_modifier: false,
            is_repeat: false,
        }
    }

    pub fn from_key(key: LogicalKey, is_uppercase: bool) -> Self {
        Self {
            key,
            is_uppercase,
            has_control_modifier: false,
            is_repeat: false,
        }
    }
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

/// Low-level engine hook classification (XKey `VNHookState` parity).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookCodeState {
    DoNothing,
    WillProcess,
    BreakWord,
    Restore,
    RestoreAndStartNewSession,
    Macro,
}

/// Low-level engine processing outcome (zero-allocation stack strings).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookResult {
    pub state: HookCodeState,
    pub backspace_count: usize,
    pub new_char_count: usize,
    pub output_chars: SmallVec<[u32; 32]>,
    pub macro_replacement: Option<String>,
    pub macro_trigger_char: Option<char>,
}

impl Default for HookResult {
    fn default() -> Self {
        Self {
            state: HookCodeState::DoNothing,
            backspace_count: 0,
            new_char_count: 0,
            output_chars: SmallVec::new(),
            macro_replacement: None,
            macro_trigger_char: None,
        }
    }
}
