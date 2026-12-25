//! C ABI bridge exposing `zgo-core` typing sessions and charset conversion.

use std::ffi::{CStr, CString, c_char};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;

use zgo_core::{
    AppConfig, CaseMode, SessionAction, SessionKey, TypingSession, charset_names,
    convert_clipboard_text,
};

/// Opaque session handle owned across the C ABI boundary.
pub struct ZgoSession {
    inner: TypingSession,
}

/// Converts a C string pointer into an optional `&str`.
///
/// Returns `Ok(None)` for null pointers, `Ok(Some(s))` for valid UTF-8, and `Err(())` for invalid UTF-8.
///
/// # Safety
/// If `ptr` is non-null, it must point to a valid, NUL-terminated C string that remains alive for
/// the duration of the returned borrow.
unsafe fn cstr_to_opt_str<'a>(ptr: *const c_char) -> Result<Option<&'a str>, ()> {
    if ptr.is_null() {
        return Ok(None);
    }
    // SAFETY: Caller guarantees non-null `ptr` points to a valid NUL-terminated C string
    // remaining valid for lifetime `'a`.
    let cstr = unsafe { CStr::from_ptr(ptr) };
    cstr.to_str().map(Some).map_err(|_| ())
}

fn into_c_string(value: String) -> *mut c_char {
    CString::new(value)
        .map(CString::into_raw)
        .unwrap_or(ptr::null_mut())
}

fn action_to_c_json(action: &SessionAction) -> *mut c_char {
    serde_json::to_string(action)
        .map(into_c_string)
        .unwrap_or(ptr::null_mut())
}

fn parse_config_opt(config_json: Option<&str>) -> Option<AppConfig> {
    match config_json {
        None => Some(AppConfig::default()),
        Some(s) if s.trim().is_empty() => Some(AppConfig::default()),
        Some(s) => serde_json::from_str(s).ok(),
    }
}

fn parse_case_mode(raw: Option<&str>) -> Option<CaseMode> {
    match raw.map(str::trim) {
        None | Some("") | Some("keep") => Some(CaseMode::Keep),
        Some("upper") => Some(CaseMode::Upper),
        Some("lower") => Some(CaseMode::Lower),
        Some("sentence") => Some(CaseMode::Sentence),
        Some("title") => Some(CaseMode::Title),
        Some(_) => None,
    }
}

fn decode_session_key(kind: u32, codepoint: u32) -> Option<SessionKey> {
    match kind {
        0 => char::from_u32(codepoint).map(SessionKey::Char),
        1 => Some(SessionKey::Backspace),
        2 => Some(SessionKey::Enter),
        3 => Some(SessionKey::Space),
        4 => Some(SessionKey::Tab),
        5 => Some(SessionKey::Escape),
        6 => Some(SessionKey::Boundary),
        _ => None,
    }
}

/// Creates a new `ZgoSession` from an optional UTF-8 JSON `AppConfig` string.
///
/// Pass `NULL` or an empty string to use default settings. Returns `NULL` on invalid UTF-8,
/// invalid JSON, or panic. Free the returned handle with [`zgo_session_free`].
///
/// # Safety
/// If `config_json` is non-null, it must point to a valid NUL-terminated C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_session_new(config_json: *const c_char) -> *mut ZgoSession {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: Caller guarantees `config_json` is either null or a valid NUL-terminated C string.
        let raw_opt = match unsafe { cstr_to_opt_str(config_json) } {
            Ok(opt) => opt,
            Err(()) => return ptr::null_mut(),
        };
        let Some(config) = parse_config_opt(raw_opt) else {
            return ptr::null_mut();
        };
        Box::into_raw(Box::new(ZgoSession {
            inner: TypingSession::new(&config),
        }))
    }))
    .unwrap_or(ptr::null_mut())
}

/// Frees a `ZgoSession` created by [`zgo_session_new`]. Safe to call with `NULL`.
///
/// # Safety
/// `session` must be either null or a pointer returned by `zgo_session_new` that has not yet been
/// freed and is not concurrently accessed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_session_free(session: *mut ZgoSession) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if session.is_null() {
            return;
        }
        // SAFETY: Caller guarantees `session` was allocated by `Box::into_raw` in `zgo_session_new`
        // and is uniquely owned here.
        unsafe {
            drop(Box::from_raw(session));
        }
    }));
}

/// Applies a JSON `AppConfig` string to an existing session.
///
/// # Safety
/// `session` must be null or a valid uniquely accessed `ZgoSession` pointer. `config_json` must be
/// null or a valid NUL-terminated C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_session_apply_config(
    session: *mut ZgoSession,
    config_json: *const c_char,
) -> bool {
    catch_unwind(AssertUnwindSafe(|| {
        if session.is_null() || config_json.is_null() {
            return false;
        }
        // SAFETY: Checked non-null above; caller guarantees valid NUL-terminated C string.
        let Ok(Some(json_str)) = (unsafe { cstr_to_opt_str(config_json) }) else {
            return false;
        };
        let Ok(config) = serde_json::from_str::<AppConfig>(json_str) else {
            return false;
        };
        // SAFETY: Checked non-null above; caller guarantees exclusive access for this call.
        let session_ref = unsafe { &mut *session };
        session_ref.inner.apply_config(&config);
        true
    }))
    .unwrap_or(false)
}

/// Enables or disables Vietnamese composition for `session`.
///
/// # Safety
/// `session` must be null or a valid uniquely accessed `ZgoSession` pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_session_set_enabled(session: *mut ZgoSession, enabled: bool) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if session.is_null() {
            return;
        }
        // SAFETY: Checked non-null above; caller guarantees exclusive access for this call.
        let session_ref = unsafe { &mut *session };
        session_ref.inner.set_enabled(enabled);
    }));
}

/// Returns whether Vietnamese composition is enabled on `session` (`false` if `NULL`).
///
/// # Safety
/// `session` must be null or a valid `ZgoSession` pointer not mutated concurrently.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_session_is_enabled(session: *const ZgoSession) -> bool {
    catch_unwind(AssertUnwindSafe(|| {
        if session.is_null() {
            return false;
        }
        // SAFETY: Checked non-null above; caller guarantees shared valid access for this call.
        let session_ref = unsafe { &*session };
        session_ref.inner.is_enabled()
    }))
    .unwrap_or(false)
}

/// Resets the session's active typing buffer.
///
/// # Safety
/// `session` must be null or a valid uniquely accessed `ZgoSession` pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_session_reset(session: *mut ZgoSession) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if session.is_null() {
            return;
        }
        // SAFETY: Checked non-null above; caller guarantees exclusive access for this call.
        let session_ref = unsafe { &mut *session };
        session_ref.inner.reset();
    }));
}

/// Processes a single key event and returns a JSON-encoded `SessionAction`.
///
/// Free the returned string with [`zgo_string_free`].
///
/// # Safety
/// `session` must be null or a valid uniquely accessed `ZgoSession` pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_session_process_key_json(
    session: *mut ZgoSession,
    kind: u32,
    codepoint: u32,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if session.is_null() {
            return ptr::null_mut();
        }
        let Some(key) = decode_session_key(kind, codepoint) else {
            return ptr::null_mut();
        };
        // SAFETY: Checked non-null above; caller guarantees exclusive access for this call.
        let session_ref = unsafe { &mut *session };
        let action = session_ref.inner.process_key(key);
        action_to_c_json(&action)
    }))
    .unwrap_or(ptr::null_mut())
}

/// Replays the last English/raw word through Vietnamese rules and returns a JSON `SessionAction`.
///
/// Free the returned string with [`zgo_string_free`].
///
/// # Safety
/// `session` must be null or a valid uniquely accessed `ZgoSession` pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_session_rescue_last_word_json(
    session: *mut ZgoSession,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if session.is_null() {
            return ptr::null_mut();
        }
        // SAFETY: Checked non-null above; caller guarantees exclusive access for this call.
        let session_ref = unsafe { &mut *session };
        let action = session_ref.inner.rescue_last_word();
        action_to_c_json(&action)
    }))
    .unwrap_or(ptr::null_mut())
}

/// Toggles the active or most recently committed word between raw and composed forms.
///
/// Free the returned string with [`zgo_string_free`].
///
/// # Safety
/// `session` must be null or a valid uniquely accessed `ZgoSession` pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_session_toggle_raw_json(session: *mut ZgoSession) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if session.is_null() {
            return ptr::null_mut();
        }
        // SAFETY: Checked non-null above; caller guarantees exclusive access for this call.
        let session_ref = unsafe { &mut *session };
        let action = session_ref.inner.toggle_raw_composed();
        action_to_c_json(&action)
    }))
    .unwrap_or(ptr::null_mut())
}

/// Runs a temporary typing preview over `raw_utf8` using `config_json` (`NULL`/empty uses defaults).
///
/// Free the returned string with [`zgo_string_free`].
///
/// # Safety
/// Non-null pointers must reference valid NUL-terminated C strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_preview_sequence(
    config_json: *const c_char,
    raw_utf8: *const c_char,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if raw_utf8.is_null() {
            return ptr::null_mut();
        }
        // SAFETY: Caller guarantees non-null pointers reference valid NUL-terminated C strings.
        let Ok(cfg_opt) = (unsafe { cstr_to_opt_str(config_json) }) else {
            return ptr::null_mut();
        };
        let Some(config) = parse_config_opt(cfg_opt) else {
            return ptr::null_mut();
        };
        // SAFETY: Checked non-null above; caller guarantees valid NUL-terminated C string.
        let Ok(Some(raw)) = (unsafe { cstr_to_opt_str(raw_utf8) }) else {
            return ptr::null_mut();
        };
        into_c_string(TypingSession::preview_sequence(&config, raw))
    }))
    .unwrap_or(ptr::null_mut())
}

/// Converts text between charsets with optional casing and diacritic stripping.
///
/// Free the returned string with [`zgo_string_free`].
///
/// # Safety
/// Non-null pointers must reference valid NUL-terminated C strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_convert_text(
    text: *const c_char,
    from: *const c_char,
    to: *const c_char,
    case_mode: *const c_char,
    strip_diacritics: bool,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if text.is_null() || from.is_null() || to.is_null() {
            return ptr::null_mut();
        }
        // SAFETY: Caller guarantees non-null pointers reference valid NUL-terminated C strings.
        let Ok(Some(text_str)) = (unsafe { cstr_to_opt_str(text) }) else {
            return ptr::null_mut();
        };
        // SAFETY: Checked non-null above; caller guarantees valid NUL-terminated C string.
        let Ok(Some(from_str)) = (unsafe { cstr_to_opt_str(from) }) else {
            return ptr::null_mut();
        };
        // SAFETY: Checked non-null above; caller guarantees valid NUL-terminated C string.
        let Ok(Some(to_str)) = (unsafe { cstr_to_opt_str(to) }) else {
            return ptr::null_mut();
        };
        // SAFETY: Caller guarantees `case_mode` is null or a valid NUL-terminated C string.
        let Ok(case_opt) = (unsafe { cstr_to_opt_str(case_mode) }) else {
            return ptr::null_mut();
        };
        let Some(case) = parse_case_mode(case_opt) else {
            return ptr::null_mut();
        };
        convert_clipboard_text(text_str, from_str, to_str, case, strip_diacritics)
            .map(into_c_string)
            .unwrap_or(ptr::null_mut())
    }))
    .unwrap_or(ptr::null_mut())
}

/// Returns a JSON array string listing all supported charset names.
///
/// Free the returned string with [`zgo_string_free`].
#[unsafe(no_mangle)]
pub extern "C" fn zgo_charsets_json() -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        serde_json::to_string(&charset_names())
            .map(into_c_string)
            .unwrap_or(ptr::null_mut())
    }))
    .unwrap_or(ptr::null_mut())
}

/// Frees a C string previously returned by this library. Safe to call with `NULL`.
///
/// # Safety
/// `ptr` must be either null or a pointer previously returned by `zgo_*` via `CString::into_raw`
/// that has not yet been freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_string_free(ptr: *mut c_char) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if ptr.is_null() {
            return;
        }
        // SAFETY: Caller guarantees `ptr` originated from `CString::into_raw` in this library and
        // is freed exactly once.
        unsafe {
            drop(CString::from_raw(ptr));
        }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn take_c_string(ptr: *mut c_char) -> String {
        assert!(!ptr.is_null(), "expected non-null C string");
        // SAFETY: `ptr` was returned by our FFI function and verified non-null.
        let s = unsafe { CStr::from_ptr(ptr) }
            .to_str()
            .expect("valid UTF-8")
            .to_string();
        // SAFETY: `ptr` was allocated by our FFI function and is freed once here.
        unsafe { zgo_string_free(ptr) };
        s
    }

    #[test]
    fn null_safety_all_entry_points() {
        // SAFETY: Testing null-pointer contracts explicitly documented as safe.
        unsafe {
            zgo_session_free(ptr::null_mut());
            zgo_string_free(ptr::null_mut());
            assert!(!zgo_session_apply_config(ptr::null_mut(), ptr::null()));
            zgo_session_set_enabled(ptr::null_mut(), false);
            assert!(!zgo_session_is_enabled(ptr::null()));
            zgo_session_reset(ptr::null_mut());
            assert!(zgo_session_process_key_json(ptr::null_mut(), 0, b'a' as u32).is_null());
            assert!(zgo_session_rescue_last_word_json(ptr::null_mut()).is_null());
            assert!(zgo_session_toggle_raw_json(ptr::null_mut()).is_null());
            assert!(zgo_preview_sequence(ptr::null(), ptr::null()).is_null());
            assert!(
                zgo_convert_text(ptr::null(), ptr::null(), ptr::null(), ptr::null(), false)
                    .is_null()
            );
        }
    }

    #[test]
    fn invalid_config_and_key_return_null_or_false() {
        let bad_json = CString::new("{not json").unwrap();
        let bad_utf8 = [0xffu8 as c_char, 0];
        // SAFETY: Valid NUL-terminated C strings passed to FFI entry points.
        unsafe {
            assert!(zgo_session_new(bad_json.as_ptr()).is_null());
            assert!(zgo_session_new(bad_utf8.as_ptr()).is_null());

            let session = zgo_session_new(ptr::null());
            assert!(!session.is_null());
            assert!(!zgo_session_apply_config(session, bad_json.as_ptr()));
            assert!(!zgo_session_apply_config(session, bad_utf8.as_ptr()));
            assert!(zgo_session_process_key_json(session, 99, 0).is_null());
            assert!(zgo_session_process_key_json(session, 0, 0xD800).is_null());
            zgo_session_free(session);
        }
    }

    #[test]
    fn session_happy_path_type_toggle_rescue() {
        // SAFETY: Properly allocated/freed session and valid NUL-terminated C strings.
        unsafe {
            let session = zgo_session_new(ptr::null());
            assert!(!session.is_null());
            assert!(zgo_session_is_enabled(session));

            let mut out = String::new();
            for c in "vieetj".chars() {
                let json = take_c_string(zgo_session_process_key_json(session, 0, c as u32));
                let action: SessionAction = serde_json::from_str(&json).unwrap();
                match action {
                    SessionAction::PassThrough => out.push(c),
                    SessionAction::Consume => {}
                    SessionAction::Replace { backspaces, text } => {
                        for _ in 0..backspaces {
                            out.pop();
                        }
                        out.push_str(&text);
                    }
                }
            }
            assert_eq!(out, "việt");

            let toggle_raw = take_c_string(zgo_session_toggle_raw_json(session));
            let action: SessionAction = serde_json::from_str(&toggle_raw).unwrap();
            assert!(matches!(action, SessionAction::Replace { .. }));

            let toggle_back = take_c_string(zgo_session_toggle_raw_json(session));
            let action: SessionAction = serde_json::from_str(&toggle_back).unwrap();
            assert!(matches!(action, SessionAction::Replace { .. }));

            // Disable, type raw word, then rescue
            zgo_session_set_enabled(session, false);
            assert!(!zgo_session_is_enabled(session));
            zgo_session_reset(session);
            for c in "dduowcj".chars() {
                let json = take_c_string(zgo_session_process_key_json(session, 0, c as u32));
                let action: SessionAction = serde_json::from_str(&json).unwrap();
                assert_eq!(action, SessionAction::PassThrough);
            }
            let rescued = take_c_string(zgo_session_rescue_last_word_json(session));
            let rescue_action: SessionAction = serde_json::from_str(&rescued).unwrap();
            assert!(matches!(rescue_action, SessionAction::Replace { .. }));

            let vni_cfg = CString::new(r#"{"input_method":"vni"}"#).unwrap();
            assert!(zgo_session_apply_config(session, vni_cfg.as_ptr()));
            zgo_session_free(session);
        }
    }

    #[test]
    fn preview_convert_and_charsets_work() {
        let cfg = CString::new(r#"{"input_method":"telex","modern_tone":true}"#).unwrap();
        let raw = CString::new("tieengs vieetj").unwrap();
        let text = CString::new("Tiếng Việt").unwrap();
        let uni = CString::new("Unicode").unwrap();
        let tcvn = CString::new("TCVN3 (ABC)").unwrap();
        let upper = CString::new("upper").unwrap();
        let bad_case = CString::new("invalid").unwrap();

        // SAFETY: Valid NUL-terminated C strings passed to FFI entry points.
        unsafe {
            let preview = take_c_string(zgo_preview_sequence(cfg.as_ptr(), raw.as_ptr()));
            assert_eq!(preview, "tiếng việt");

            let preview_default = take_c_string(zgo_preview_sequence(ptr::null(), raw.as_ptr()));
            assert_eq!(preview_default, "tiếng việt");

            let charsets_json = take_c_string(zgo_charsets_json());
            let charsets: Vec<String> = serde_json::from_str(&charsets_json).unwrap();
            assert_eq!(charsets.first().map(String::as_str), Some("Unicode"));

            let tcvn_out = take_c_string(zgo_convert_text(
                text.as_ptr(),
                uni.as_ptr(),
                tcvn.as_ptr(),
                ptr::null(),
                false,
            ));
            assert!(!tcvn_out.is_empty());

            let upper_out = take_c_string(zgo_convert_text(
                text.as_ptr(),
                uni.as_ptr(),
                uni.as_ptr(),
                upper.as_ptr(),
                false,
            ));
            assert_eq!(upper_out, "TIẾNG VIỆT");

            let stripped = take_c_string(zgo_convert_text(
                text.as_ptr(),
                uni.as_ptr(),
                uni.as_ptr(),
                ptr::null(),
                true,
            ));
            assert_eq!(stripped, "Tieng Viet");

            assert!(
                zgo_convert_text(
                    text.as_ptr(),
                    uni.as_ptr(),
                    uni.as_ptr(),
                    bad_case.as_ptr(),
                    false
                )
                .is_null()
            );
        }
    }
}
