use ngosen_bamboo::typing;

use crate::config::CaseMode;
use crate::error::CoreError;

/// Returns all charset names supported by the underlying converter (`"Unicode"` first).
pub fn charset_names() -> Vec<String> {
    typing::charset_names()
}

/// Converts text between two charsets, optionally changing letter case or stripping diacritics.
pub fn convert_clipboard_text(
    text: &str,
    from: &str,
    to: &str,
    case_mode: CaseMode,
    strip_diacritics: bool,
) -> Result<String, CoreError> {
    typing::convert_text(text, from, to, case_mode.as_bamboo_case(), strip_diacritics).ok_or_else(
        || {
            CoreError::ConvertFailed(format!(
                "unsupported charset conversion: from={from:?}, to={to:?}"
            ))
        },
    )
}
