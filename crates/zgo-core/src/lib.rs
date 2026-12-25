//! Core Vietnamese input engine, configuration, and charset conversion for zGo v2.

pub mod config;
pub mod convert;
pub mod error;
pub mod session;

pub use config::{
    AppConfig, CaseMode, DEFAULT_EXCLUDED_APPS, DEFAULT_SHIFT_LEFT_APPS, InputMethod, MacroEntry,
    ThemeMode, ToggleHotkey,
};
pub use convert::{charset_names, convert_clipboard_text};
pub use error::CoreError;
pub use ngosen_bamboo::typing;
pub use session::{SessionAction, SessionKey, TypingSession, minimal_char_diff};
