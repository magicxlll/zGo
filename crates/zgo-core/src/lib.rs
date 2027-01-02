//! Core Vietnamese input engine, configuration, smart editing, lexicon, updater, and charset conversion for zGo v2.

mod compounds;
pub mod config;
pub mod context;
pub mod convert;
pub mod english_check;
pub mod error;
pub mod inject;
pub mod lexicon;
pub mod session;
pub mod smart;
pub mod syllable;
pub mod updater;

pub use compounds::warm_up_compounds;
pub use config::{
    AppConfig, AppProfile, CAPTURE_FULLSCREEN_HOTKEY_PRESETS, CAPTURE_RECORD_HOTKEY_PRESETS,
    CAPTURE_REGION_HOTKEY_PRESETS, CLIPBOARD_HOTKEY_PRESETS, CLIPBOARD_STACK_HOTKEY_PRESETS,
    COMPACT_HOTKEY_PRESETS, CONVERT_HOTKEY_PRESETS, CaseMode, DEFAULT_BROWSER_APPS,
    DEFAULT_CAD_APPS, DEFAULT_CODE_TERMINAL_APPS, DEFAULT_EXCLUDED_APPS, DEFAULT_OTA_REPO,
    DEFAULT_SHIFT_LEFT_APPS, GrammarEngineMode, InputMethod, MacroEntry, RESCUE_HOTKEY_PRESETS,
    SEARCH_HOTKEY_PRESETS, SMART_CASE_HOTKEY_PRESETS, ThemeMode, ToggleHotkey, UiStyle,
    find_hotkey_conflicts, is_valid_hotkey_key_token, is_valid_hotkey_slug, language_on_app_switch,
    matches_app_pattern, normalize_hotkey_slug,
};
pub use context::{
    DEFAULT_BANKING_HOSTS, FieldHints, FieldKind, InputPolicy, classify_field, is_banking_location,
    is_pure_terminal,
};
pub use convert::{
    SmartCaseMode, SmartCaseTarget, charset_names, convert_clipboard_text, convert_smart_case,
    cycle_smart_case, find_smart_case_range, next_smart_case_mode,
};
pub use english_check::{
    GrammarCategory, GrammarIssue, GrammarReport, autocorrect_english_word, check_english_text,
    check_english_text_with_mode,
};
pub use error::CoreError;
pub use inject::{
    CAD_TEXT_TOOLBAR, CadContext, CadInsert, PasteTarget, ReplaceStep, address_bar_steps,
    cad_insert_for, cad_language_change, edit_replace_range, is_cad_panel_text_box,
    is_cad_text_field, paste_in_order, typed_keys_arrived,
};
pub use lexicon::{
    GhostSuggestion, HabitStore, PhraseCount, WordCount, english_dict_lookup, fold_vi,
    is_known_english_word, is_sensitive_text, shrink_suggestion, split_first_word,
};
pub use ngosen_bamboo::typing;
pub use session::{SessionAction, SessionKey, TypingSession, minimal_char_diff};
pub use smart::{
    BackspaceAccelerator, BackspaceAction, SmartEnterResult, compute_smart_enter,
    is_auto_space_punct, is_smart_bracket_closer, should_suppress_auto_space, smart_bracket_pair,
};
pub use syllable::is_valid_vn_syllable;
pub use updater::{
    OtaRelease, OtaStatus, ReleaseAsset, build_direct_ota_status, is_allowed_ota_url,
    is_newer_version, parse_github_release, parse_release_tag_from_url, parse_sha256sums,
    sha256_file_hex, verify_file_sha256sums, verify_sha256_hex,
};
