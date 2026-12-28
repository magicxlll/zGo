//! Entry points native hosts use for field policies, ghost helpers, configuration, and index caching.

use std::ffi::c_char;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;

use serde::de::DeserializeOwned;
use zgo_core::{
    AppConfig, FieldHints, GhostSuggestion, InputPolicy, MacroEntry, is_sensitive_text,
    shrink_suggestion, split_first_word,
};

use crate::{ZgoHabits, ZgoSearch, ZgoSession, ZgoTranslator, cstr_to_opt_str, json_to_c_string};

/// Reads a required UTF-8 argument.
///
/// # Safety
/// `ptr` must be null or a valid NUL-terminated C string outliving the returned borrow.
unsafe fn required_str<'a>(ptr: *const c_char) -> Option<&'a str> {
    // SAFETY: Forwarded caller contract.
    unsafe { cstr_to_opt_str(ptr) }.ok().flatten()
}

/// Parses a required JSON argument.
///
/// # Safety
/// `ptr` must be null or a valid NUL-terminated C string.
unsafe fn required_json<T: DeserializeOwned>(ptr: *const c_char) -> Option<T> {
    // SAFETY: Forwarded caller contract.
    let text = unsafe { required_str(ptr) }?;
    serde_json::from_str(text).ok()
}

/// Runs `body` and serializes its value, mapping `None` and panics to null.
fn json_or_null<T: serde::Serialize>(body: impl FnOnce() -> Option<T>) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        body().map_or(ptr::null_mut(), |value| json_to_c_string(&value))
    }))
    .unwrap_or(ptr::null_mut())
}

/// Resolves the input policy of the focused field from `hints_json` (`FieldHints`) and
/// `config_json` (`AppConfig`), applies it to `session`, and returns it as JSON.
///
/// # Safety
/// `session` must be null or uniquely accessed; strings must be null or valid C strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_session_apply_field_json(
    session: *mut ZgoSession,
    config_json: *const c_char,
    hints_json: *const c_char,
) -> *mut c_char {
    json_or_null(|| {
        // SAFETY: Caller guarantees null or valid C strings.
        let config: AppConfig = unsafe { required_json(config_json) }?;
        // SAFETY: Same contract.
        let hints: FieldHints = unsafe { required_json(hints_json) }?;
        // SAFETY: `as_mut` handles null; caller guarantees unique access.
        let session = &mut unsafe { session.as_mut() }?.inner;
        let policy = InputPolicy::resolve(&config, session.profile(), &hints);
        session.set_policy(policy);
        Some(policy)
    })
}

/// Applies the restrictive policy used between a focus change and the arrival of field hints.
///
/// A password field stays protected until [`zgo_session_apply_field_json`] names the new field.
///
/// # Safety
/// `session` must be null or uniquely accessed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_session_set_policy_pending(session: *mut ZgoSession) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `as_mut` handles null; caller guarantees unique access.
        if let Some(session) = unsafe { session.as_mut() } {
            let policy = session.inner.policy().while_probing();
            session.inner.set_policy(policy);
        }
    }));
}

/// Takes a newly confirmed word override as `{"raw":"her","vn":"hẻ"}`, or null.
///
/// # Safety
/// `session` must be null or uniquely accessed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_session_take_learned_override_json(
    session: *mut ZgoSession,
) -> *mut c_char {
    json_or_null(|| {
        // SAFETY: `as_mut` handles null; caller guarantees unique access.
        let session = unsafe { session.as_mut() }?;
        let (raw, vn) = session.inner.take_learned_vn_override()?;
        Some(serde_json::json!({ "raw": raw, "vn": vn }))
    })
}

/// Returns whether `text` looks like a secret. Unreadable input counts as sensitive.
///
/// # Safety
/// `text` must be null or a valid NUL-terminated C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_is_sensitive_text(text: *const c_char) -> bool {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: Forwarded caller contract.
        unsafe { required_str(text) }.is_none_or(is_sensitive_text)
    }))
    .unwrap_or(true)
}

/// Like `zgo_habits_predict_json`, checking the enabled entries of `macros_json` first.
///
/// # Safety
/// `habits` must be null or not mutated concurrently; strings must be null or valid C strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_habits_predict_with_macros_json(
    habits: *const ZgoHabits,
    line_before_cursor: *const c_char,
    macros_json: *const c_char,
    now_ms: u64,
) -> *mut c_char {
    json_or_null(|| {
        // SAFETY: `as_ref` handles null; caller guarantees no concurrent mutation.
        let habits = unsafe { habits.as_ref() }?;
        // SAFETY: Caller guarantees null or valid C strings.
        let line = unsafe { required_str(line_before_cursor) }?;
        // SAFETY: Same contract. Missing macros simply disable that tier.
        let macros: Vec<MacroEntry> = unsafe { required_json(macros_json) }.unwrap_or_default();
        habits.inner.predict_with_macros(line, &macros, now_ms)
    })
}

/// Learns `word`, optionally as the successor of `prev` (may be null).
///
/// # Safety
/// `habits` must be null or uniquely accessed; strings must be null or valid C strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_habits_learn_word_pair(
    habits: *mut ZgoHabits,
    prev: *const c_char,
    word: *const c_char,
    now_ms: u64,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: Caller guarantees null or valid C strings.
        let (prev, word) = unsafe { (required_str(prev), required_str(word)) };
        // SAFETY: `as_mut` handles null; caller guarantees unique access.
        if let (Some(habits), Some(word)) = (unsafe { habits.as_mut() }, word) {
            habits.inner.learn_word_pair(prev, word, now_ms);
        }
    }));
}

/// Records whether a suggestion that was visible got accepted or ignored.
///
/// # Safety
/// `habits` must be null or uniquely accessed; `suggestion_json` null or a valid C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_habits_note_ghost_outcome(
    habits: *mut ZgoHabits,
    suggestion_json: *const c_char,
    accepted: bool,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: Caller guarantees null or a valid C string.
        let suggestion: Option<GhostSuggestion> = unsafe { required_json(suggestion_json) };
        // SAFETY: `as_mut` handles null; caller guarantees unique access.
        if let (Some(habits), Some(suggestion)) = (unsafe { habits.as_mut() }, suggestion) {
            habits.inner.note_ghost_outcome(&suggestion, accepted);
        }
    }));
}

/// Shortens a visible suggestion after the user typed `typed`; null when it no longer matches.
///
/// # Safety
/// Pointers must be null or valid NUL-terminated C strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_ghost_shrink_json(
    suggestion_json: *const c_char,
    typed: *const c_char,
) -> *mut c_char {
    json_or_null(|| {
        // SAFETY: Forwarded caller contract.
        let current: GhostSuggestion = unsafe { required_json(suggestion_json) }?;
        // SAFETY: Same contract.
        shrink_suggestion(&current, unsafe { required_str(typed) }?)
    })
}

/// Returns the part of a suggestion that accepts only its next word, or null.
///
/// # Safety
/// `suggestion_json` must be null or a valid NUL-terminated C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_ghost_first_word_json(suggestion_json: *const c_char) -> *mut c_char {
    json_or_null(|| {
        // SAFETY: Forwarded caller contract.
        let current: GhostSuggestion = unsafe { required_json(suggestion_json) }?;
        split_first_word(&current)
    })
}

/// Loads the user's `config.json` (or defaults), migrated and validated.
#[unsafe(no_mangle)]
pub extern "C" fn zgo_config_load_json() -> *mut c_char {
    json_or_null(|| Some(AppConfig::load()))
}

/// Validates `config_json` and atomically saves it as the user's `config.json`.
///
/// # Safety
/// `config_json` must be null or a valid NUL-terminated C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_config_save_json(config_json: *const c_char) -> bool {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: Forwarded caller contract.
        let Some(mut config) = (unsafe { required_json::<AppConfig>(config_json) }) else {
            return false;
        };
        config.sanitize();
        config.save().is_ok()
    }))
    .unwrap_or(false)
}

/// Applies the JSON object `patch_json` onto `config_json` and returns the validated result.
///
/// Returns null, leaving the caller's configuration as it was, when the patch is invalid.
///
/// # Safety
/// Pointers must be null or valid NUL-terminated C strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_config_apply_patch_json(
    config_json: *const c_char,
    patch_json: *const c_char,
) -> *mut c_char {
    json_or_null(|| {
        // SAFETY: Forwarded caller contract.
        let mut config: AppConfig = unsafe { required_json(config_json) }?;
        // SAFETY: Same contract.
        let patch: serde_json::Value = unsafe { required_json(patch_json) }?;
        config.apply_patch(&patch).ok()?;
        Some(config)
    })
}

/// Restores the on-disk index snapshot if it matches the settings of `search`.
///
/// # Safety
/// `search` must be null or uniquely accessed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_search_load_cache(search: *mut ZgoSearch) -> bool {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `as_mut` handles null; caller guarantees unique access.
        unsafe { search.as_mut() }.is_some_and(|s| s.inner.load_cached_index())
    }))
    .unwrap_or(false)
}

/// Saves the current index of `search` for [`zgo_search_load_cache`].
///
/// # Safety
/// `search` must be null or not mutated concurrently.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_search_save_cache(search: *const ZgoSearch) -> bool {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `as_ref` handles null; caller guarantees no concurrent mutation.
        unsafe { search.as_ref() }.is_some_and(|s| s.inner.save_cached_index().is_ok())
    }))
    .unwrap_or(false)
}

/// Reports a network failure of `provider_id` so repeated failures move it to the back.
///
/// # Safety
/// `translator` must be null or uniquely accessed; `provider_id` null or a valid C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_translator_note_failure(
    translator: *mut ZgoTranslator,
    provider_id: *const c_char,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: Forwarded caller contract.
        let id = unsafe { required_str(provider_id) };
        // SAFETY: `as_mut` handles null; caller guarantees unique access.
        if let (Some(translator), Some(id)) = (unsafe { translator.as_mut() }, id) {
            translator.engine.note_failure(id);
        }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        zgo_habits_free, zgo_habits_new, zgo_session_free, zgo_session_new,
        zgo_session_process_key_json, zgo_string_free,
    };
    use serde_json::{Value, json};
    use std::ffi::{CStr, CString};

    fn c(text: impl ToString) -> CString {
        CString::new(text.to_string()).unwrap()
    }

    fn take(ptr: *mut c_char) -> Value {
        if ptr.is_null() {
            return Value::Null;
        }
        // SAFETY: Non-null string returned by this library, freed exactly once.
        unsafe {
            let value = serde_json::from_str(CStr::from_ptr(ptr).to_str().unwrap()).unwrap();
            zgo_string_free(ptr);
            value
        }
    }

    fn key(session: *mut ZgoSession, kind: u32, ch: char) -> Value {
        // SAFETY: Tests own `session` exclusively.
        take(unsafe { zgo_session_process_key_json(session, kind, ch as u32) })
    }

    #[test]
    fn null_arguments_are_safe() {
        let (n, m) = (ptr::null::<c_char>(), ptr::null_mut());
        // SAFETY: Null pointers are part of every documented contract.
        unsafe {
            assert!(zgo_session_apply_field_json(m, n, n).is_null());
            zgo_session_set_policy_pending(ptr::null_mut());
            assert!(zgo_session_take_learned_override_json(ptr::null_mut()).is_null());
            assert!(zgo_habits_predict_with_macros_json(ptr::null(), n, n, 0).is_null());
            zgo_habits_learn_word_pair(ptr::null_mut(), n, n, 0);
            zgo_habits_note_ghost_outcome(ptr::null_mut(), n, true);
            assert!(zgo_ghost_shrink_json(n, n).is_null());
            assert!(zgo_ghost_first_word_json(n).is_null());
            assert!(!zgo_config_save_json(n));
            assert!(zgo_config_apply_patch_json(n, n).is_null());
            assert!(!zgo_search_load_cache(ptr::null_mut()));
            assert!(!zgo_search_save_cache(ptr::null()));
            zgo_translator_note_failure(ptr::null_mut(), n);
        }
    }

    #[test]
    fn sensitive_text_fails_closed() {
        let bad_utf8 = [0xffu8 as c_char, 0];
        // SAFETY: Null or NUL-terminated strings.
        unsafe {
            assert!(zgo_is_sensitive_text(ptr::null()));
            assert!(zgo_is_sensitive_text(bad_utf8.as_ptr()));
            assert!(zgo_is_sensitive_text(c("4111 1111 1111 1111").as_ptr()));
            assert!(!zgo_is_sensitive_text(c("hôm nay trời đẹp").as_ptr()));
        }
    }

    #[test]
    fn field_policy_round_trip() {
        let config = c(json!({}));
        // SAFETY: Valid handle and strings, freed once.
        unsafe {
            let session = zgo_session_new(ptr::null());
            let secure = c(json!({ "is_password": true }));
            let policy = take(zgo_session_apply_field_json(
                session,
                config.as_ptr(),
                secure.as_ptr(),
            ));
            assert_eq!(policy["compose"], false);
            assert_eq!(policy["learn"], false);
            for _ in 0..2 {
                assert_eq!(key(session, 0, 'a')["kind"], "pass_through");
            }

            // Still protected until the next field is known.
            zgo_session_set_policy_pending(session);
            key(session, 0, 'a');
            assert_eq!(key(session, 0, 'a')["kind"], "pass_through");

            let unknown = c(json!({}));
            let policy = take(zgo_session_apply_field_json(
                session,
                config.as_ptr(),
                unknown.as_ptr(),
            ));
            assert_eq!(policy["compose"], true);
            assert_eq!(policy["learn"], false);
            key(session, 0, 'a');
            assert_eq!(key(session, 0, 'a')["text"], "â");
            zgo_session_free(session);
        }
    }

    #[test]
    fn learned_override_round_trip() {
        // SAFETY: Valid handle, freed once.
        unsafe {
            let session = zgo_session_new(ptr::null());
            for round in 0..2 {
                for ch in ['h', 'e', 'r'] {
                    key(session, 0, ch);
                }
                key(session, 1, '\0');
                key(session, 0, 'r');
                key(session, 3, '\0');
                let learned = take(zgo_session_take_learned_override_json(session));
                if round == 0 {
                    assert_eq!(learned, Value::Null);
                } else {
                    assert_eq!(learned, json!({ "raw": "her", "vn": "hẻ" }));
                }
            }
            assert!(zgo_session_take_learned_override_json(session).is_null());
            zgo_session_free(session);
        }
    }

    #[test]
    fn ghost_helpers_round_trip() {
        let sug = c(json!({ "suffix": "ơn bạn", "replace_len": 0, "replacement": "ơn bạn" }));
        let path = std::env::temp_dir().join(format!("zgo-ffi-ghost-{}.json", std::process::id()));
        // SAFETY: Valid handle and strings, freed once.
        unsafe {
            assert_eq!(
                take(zgo_ghost_first_word_json(sug.as_ptr()))["suffix"],
                "ơn"
            );
            assert_eq!(
                take(zgo_ghost_shrink_json(sug.as_ptr(), c("ơ").as_ptr()))["suffix"],
                "n bạn"
            );
            assert!(zgo_ghost_shrink_json(sug.as_ptr(), c("x").as_ptr()).is_null());

            let habits = zgo_habits_new(c(path.display()).as_ptr());
            for _ in 0..3 {
                zgo_habits_learn_word_pair(habits, c("dự").as_ptr(), c("toán").as_ptr(), 1);
            }
            let macros = c(
                json!([{ "id": "1", "trigger": "vn", "replacement": "Việt Nam", "enabled": true }]),
            );
            let predict = |line: &str| {
                take(zgo_habits_predict_with_macros_json(
                    habits,
                    c(line).as_ptr(),
                    macros.as_ptr(),
                    2,
                ))
            };
            assert_eq!(predict("vn")["replacement"], "Việt Nam");
            let shown = predict("dự ");
            assert_eq!(shown["replacement"], "toán");
            for _ in 0..3 {
                zgo_habits_note_ghost_outcome(habits, c(&shown).as_ptr(), false);
            }
            assert_ne!(predict("dự ")["replacement"], "toán");
            zgo_habits_free(habits);
        }
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn config_patch_preserves_fields_the_host_does_not_know() {
        let original = json!({
            "schema_version": zgo_core::config::CONFIG_SCHEMA_VERSION,
            "vn_word_overrides": { "her": "hẻ" },
            "cad_smart_mode": false,
            "browser_apps": ["only.browser"],
        });
        // SAFETY: Valid strings.
        unsafe {
            let patched = take(zgo_config_apply_patch_json(
                c(&original).as_ptr(),
                c(json!({ "theme": "dark" })).as_ptr(),
            ));
            assert_eq!(patched["theme"], "dark");
            for field in [
                "schema_version",
                "vn_word_overrides",
                "cad_smart_mode",
                "browser_apps",
            ] {
                assert_eq!(patched[field], original[field], "{field}");
            }
            let bad = c(json!({ "theme": 5 }));
            assert!(zgo_config_apply_patch_json(c(&original).as_ptr(), bad.as_ptr()).is_null());
        }
    }
}
