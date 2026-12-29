//! C ABI bridge exposing `zgo-core` typing sessions, habits, OTA verification, and charset conversion.

mod host;
mod ocr;

pub use host::*;
pub use ocr::*;

use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::ptr;

use zgo_clipboard::{ClipboardQuery, ClipboardStore, ClipboardTransform};
use zgo_core::{
    AppConfig, AppProfile, CaseMode, GhostSuggestion, GrammarEngineMode, HabitStore, SessionAction,
    SessionKey, SmartCaseMode, TypingSession, charset_names, check_english_text_with_mode,
    convert_clipboard_text, cycle_smart_case, find_smart_case_range, parse_github_release,
    verify_file_sha256sums,
};
use zgo_search::{SearchConfig, SearchEngine, SearchRequest};
use zgo_translate::{
    ApiKeyLookup, HttpResponse, LANGUAGES, PreparedPlan, TranslateConfig, TranslateEngine,
    TranslateProviderKind, TranslationRequest,
};

/// Opaque session handle owned across the C ABI boundary.
pub struct ZgoSession {
    inner: TypingSession,
}

/// Opaque habit store handle owned across the C ABI boundary.
pub struct ZgoHabits {
    inner: HabitStore,
}

/// Opaque translation engine handle owned across the C ABI boundary.
pub struct ZgoTranslator {
    engine: TranslateEngine,
    config: TranslateConfig,
}

/// Opaque instant file & document-content search engine handle owned across the C ABI boundary.
pub struct ZgoSearch {
    inner: SearchEngine,
}

/// Opaque Super Clipboard history store handle owned across the C ABI boundary.
pub struct ZgoClipboard {
    inner: ClipboardStore,
}

struct MapKeyLookup(HashMap<String, String>);

impl ApiKeyLookup for MapKeyLookup {
    fn api_key(&self, kind: TranslateProviderKind) -> Option<String> {
        self.0
            .get(kind.id())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }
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

fn json_to_c_string<T: serde::Serialize>(value: &T) -> *mut c_char {
    serde_json::to_string(value)
        .map(into_c_string)
        .unwrap_or(ptr::null_mut())
}

fn action_to_c_json(action: &SessionAction) -> *mut c_char {
    json_to_c_string(action)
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

fn decode_app_profile(profile: u32) -> Option<AppProfile> {
    match profile {
        0 => Some(AppProfile::Normal),
        1 => Some(AppProfile::BrowserOmnibox),
        2 => Some(AppProfile::CodeTerminal),
        3 => Some(AppProfile::CadClipboard),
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

/// Sets the active application profile for `session` (`0=Normal, 1=BrowserOmnibox, 2=CodeTerminal`).
///
/// # Safety
/// `session` must be null or a valid uniquely accessed `ZgoSession` pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_session_set_profile(session: *mut ZgoSession, profile: u32) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if session.is_null() {
            return;
        }
        let Some(decoded) = decode_app_profile(profile) else {
            return;
        };
        // SAFETY: Checked non-null above; caller guarantees exclusive access for this call.
        let session_ref = unsafe { &mut *session };
        session_ref.inner.set_profile(decoded);
    }));
}

/// Resets the session's active typing buffer and shadow line.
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

/// Returns the shadow line buffer text currently before the caret.
///
/// Free the returned string with [`zgo_string_free`].
///
/// # Safety
/// `session` must be null or a valid `ZgoSession` pointer not mutated concurrently.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_session_current_line(session: *const ZgoSession) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if session.is_null() {
            return ptr::null_mut();
        }
        // SAFETY: Checked non-null above; caller guarantees shared valid access for this call.
        let session_ref = unsafe { &*session };
        into_c_string(session_ref.inner.current_line().to_string())
    }))
    .unwrap_or(ptr::null_mut())
}

/// Computes a Smart Enter JSON result for `session`'s current shadow line.
///
/// Free the returned string with [`zgo_string_free`].
///
/// # Safety
/// `session` must be null or a valid `ZgoSession` pointer not mutated concurrently.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_session_smart_enter_json(session: *const ZgoSession) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if session.is_null() {
            return ptr::null_mut();
        }
        // SAFETY: Checked non-null above; caller guarantees shared valid access for this call.
        let session_ref = unsafe { &*session };
        json_to_c_string(&session_ref.inner.smart_enter())
    }))
    .unwrap_or(ptr::null_mut())
}

/// Computes an accelerated Backspace JSON action for `session`.
///
/// Free the returned string with [`zgo_string_free`].
///
/// # Safety
/// `session` must be null or a valid uniquely accessed `ZgoSession` pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_session_backspace_accel_json(
    session: *mut ZgoSession,
    now_ms: u64,
    is_repeat: bool,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if session.is_null() {
            return ptr::null_mut();
        }
        // SAFETY: Checked non-null above; caller guarantees exclusive access for this call.
        let session_ref = unsafe { &mut *session };
        json_to_c_string(&session_ref.inner.accelerated_backspace(now_ms, is_repeat))
    }))
    .unwrap_or(ptr::null_mut())
}

/// Applies a JSON-encoded `GhostSuggestion` to `session` and returns the JSON `SessionAction`.
///
/// Free the returned string with [`zgo_string_free`].
///
/// # Safety
/// `session` must be null or a valid uniquely accessed `ZgoSession` pointer. `suggestion_json`
/// must be null or a valid NUL-terminated C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_session_accept_ghost_json(
    session: *mut ZgoSession,
    suggestion_json: *const c_char,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if session.is_null() || suggestion_json.is_null() {
            return ptr::null_mut();
        }
        // SAFETY: Checked non-null above; caller guarantees valid NUL-terminated C string.
        let Ok(Some(json_str)) = (unsafe { cstr_to_opt_str(suggestion_json) }) else {
            return ptr::null_mut();
        };
        let Ok(suggestion) = serde_json::from_str::<GhostSuggestion>(json_str) else {
            return ptr::null_mut();
        };
        // SAFETY: Checked non-null above; caller guarantees exclusive access for this call.
        let session_ref = unsafe { &mut *session };
        let action = session_ref.inner.accept_ghost(&suggestion);
        action_to_c_json(&action)
    }))
    .unwrap_or(ptr::null_mut())
}

/// Takes the most recently completed line captured on Enter (if non-empty and non-sensitive).
///
/// Returns `NULL` when no completed line is pending. Free non-null results with [`zgo_string_free`].
///
/// # Safety
/// `session` must be null or a valid uniquely accessed `ZgoSession` pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_session_take_completed_line(session: *mut ZgoSession) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if session.is_null() {
            return ptr::null_mut();
        }
        // SAFETY: Checked non-null above; caller guarantees exclusive access for this call.
        let session_ref = unsafe { &mut *session };
        session_ref
            .inner
            .take_completed_line()
            .map(into_c_string)
            .unwrap_or(ptr::null_mut())
    }))
    .unwrap_or(ptr::null_mut())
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

/// Creates a new `ZgoHabits` handle loaded from `path_utf8` (or default OS path if NULL/empty).
///
/// Free with [`zgo_habits_free`].
///
/// # Safety
/// If `path_utf8` is non-null, it must point to a valid NUL-terminated C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_habits_new(path_utf8: *const c_char) -> *mut ZgoHabits {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: Caller guarantees `path_utf8` is either null or a valid NUL-terminated C string.
        let path_opt = match unsafe { cstr_to_opt_str(path_utf8) } {
            Ok(opt) => opt,
            Err(()) => return ptr::null_mut(),
        };
        let store = match path_opt.map(str::trim).filter(|p| !p.is_empty()) {
            Some(p) => {
                let path = Path::new(p);
                HabitStore::load_from(path).unwrap_or_else(|_| {
                    let mut s = HabitStore::new_empty();
                    s.set_path(path);
                    s
                })
            }
            None => HabitStore::load(),
        };
        Box::into_raw(Box::new(ZgoHabits { inner: store }))
    }))
    .unwrap_or(ptr::null_mut())
}

/// Frees a `ZgoHabits` handle created by [`zgo_habits_new`]. Safe to call with `NULL`.
///
/// # Safety
/// `habits` must be either null or a pointer returned by `zgo_habits_new` that has not yet been
/// freed and is not concurrently accessed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_habits_free(habits: *mut ZgoHabits) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if habits.is_null() {
            return;
        }
        // SAFETY: Caller guarantees `habits` was allocated by `Box::into_raw` in `zgo_habits_new`
        // and is uniquely owned here.
        unsafe {
            drop(Box::from_raw(habits));
        }
    }));
}

/// Predicts an inline ghost suggestion for `line_before_cursor`.
///
/// Returns a JSON `GhostSuggestion` string or `NULL` if no suggestion matches.
/// Free non-null results with [`zgo_string_free`].
///
/// # Safety
/// `habits` must be null or a valid `ZgoHabits` pointer not mutated concurrently.
/// `line_before_cursor` must be null or a valid NUL-terminated C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_habits_predict_json(
    habits: *const ZgoHabits,
    line_before_cursor: *const c_char,
    now_ms: u64,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if habits.is_null() || line_before_cursor.is_null() {
            return ptr::null_mut();
        }
        // SAFETY: Checked non-null above; caller guarantees valid NUL-terminated C string.
        let Ok(Some(line)) = (unsafe { cstr_to_opt_str(line_before_cursor) }) else {
            return ptr::null_mut();
        };
        // SAFETY: Checked non-null above; caller guarantees shared valid access for this call.
        let store = unsafe { &*habits };
        store
            .inner
            .predict(line, now_ms)
            .map(|sug| json_to_c_string(&sug))
            .unwrap_or(ptr::null_mut())
    }))
    .unwrap_or(ptr::null_mut())
}

/// Learns words, bigrams, and phrases from `text` (automatically skipping secrets).
///
/// # Safety
/// `habits` must be null or a valid uniquely accessed `ZgoHabits` pointer.
/// `text` must be null or a valid NUL-terminated C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_habits_learn(
    habits: *mut ZgoHabits,
    text: *const c_char,
    now_ms: u64,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if habits.is_null() || text.is_null() {
            return;
        }
        // SAFETY: Checked non-null above; caller guarantees valid NUL-terminated C string.
        let Ok(Some(s)) = (unsafe { cstr_to_opt_str(text) }) else {
            return;
        };
        // SAFETY: Checked non-null above; caller guarantees exclusive access for this call.
        let store = unsafe { &mut *habits };
        store.inner.learn_text(s, now_ms);
    }));
}

/// Adds a custom word to `habits`.
///
/// # Safety
/// `habits` must be null or a valid uniquely accessed `ZgoHabits` pointer.
/// `word` must be null or a valid NUL-terminated C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_habits_add_word(habits: *mut ZgoHabits, word: *const c_char) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if habits.is_null() || word.is_null() {
            return;
        }
        // SAFETY: Checked non-null above; caller guarantees valid NUL-terminated C string.
        let Ok(Some(w)) = (unsafe { cstr_to_opt_str(word) }) else {
            return;
        };
        // SAFETY: Checked non-null above; caller guarantees exclusive access for this call.
        let store = unsafe { &mut *habits };
        store.inner.add_word(w);
    }));
}

/// Removes `word` from custom and learned words.
///
/// # Safety
/// `habits` must be null or a valid uniquely accessed `ZgoHabits` pointer.
/// `word` must be null or a valid NUL-terminated C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_habits_remove_word(
    habits: *mut ZgoHabits,
    word: *const c_char,
) -> bool {
    catch_unwind(AssertUnwindSafe(|| {
        if habits.is_null() || word.is_null() {
            return false;
        }
        // SAFETY: Checked non-null above; caller guarantees valid NUL-terminated C string.
        let Ok(Some(w)) = (unsafe { cstr_to_opt_str(word) }) else {
            return false;
        };
        // SAFETY: Checked non-null above; caller guarantees exclusive access for this call.
        let store = unsafe { &mut *habits };
        store.inner.remove_word(w)
    }))
    .unwrap_or(false)
}

/// Clears all learned habits and custom words from `habits`.
///
/// # Safety
/// `habits` must be null or a valid uniquely accessed `ZgoHabits` pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_habits_clear(habits: *mut ZgoHabits) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if habits.is_null() {
            return;
        }
        // SAFETY: Checked non-null above; caller guarantees exclusive access for this call.
        let store = unsafe { &mut *habits };
        store.inner.clear();
    }));
}

/// Returns a JSON array containing up to `limit` top words from `habits`.
///
/// Free with [`zgo_string_free`].
///
/// # Safety
/// `habits` must be null or a valid `ZgoHabits` pointer not mutated concurrently.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_habits_top_words_json(
    habits: *const ZgoHabits,
    limit: u32,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if habits.is_null() {
            return ptr::null_mut();
        }
        // SAFETY: Checked non-null above; caller guarantees shared valid access for this call.
        let store = unsafe { &*habits };
        json_to_c_string(&store.inner.top_words(limit as usize))
    }))
    .unwrap_or(ptr::null_mut())
}

/// Atomically saves `habits` to its backing path.
///
/// # Safety
/// `habits` must be null or a valid `ZgoHabits` pointer not mutated concurrently.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_habits_save(habits: *const ZgoHabits) -> bool {
    catch_unwind(AssertUnwindSafe(|| {
        if habits.is_null() {
            return false;
        }
        // SAFETY: Checked non-null above; caller guarantees shared valid access for this call.
        let store = unsafe { &*habits };
        store.inner.save().is_ok()
    }))
    .unwrap_or(false)
}

/// Parses a GitHub Releases API JSON response and returns a JSON `OtaStatus`.
///
/// Free with [`zgo_string_free`].
///
/// # Safety
/// Non-null pointers must reference valid NUL-terminated C strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_ota_parse_release_json(
    body: *const c_char,
    current_version: *const c_char,
    asset_name: *const c_char,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if body.is_null() || current_version.is_null() {
            return ptr::null_mut();
        }
        // SAFETY: Caller guarantees non-null pointers reference valid NUL-terminated C strings.
        let Ok(Some(body_str)) = (unsafe { cstr_to_opt_str(body) }) else {
            return ptr::null_mut();
        };
        // SAFETY: Checked non-null above; caller guarantees valid NUL-terminated C string.
        let Ok(Some(cur_str)) = (unsafe { cstr_to_opt_str(current_version) }) else {
            return ptr::null_mut();
        };
        // SAFETY: Caller guarantees `asset_name` is null or a valid NUL-terminated C string.
        let Ok(asset_opt) = (unsafe { cstr_to_opt_str(asset_name) }) else {
            return ptr::null_mut();
        };
        let status = parse_github_release(body_str, cur_str, asset_opt.unwrap_or(""));
        json_to_c_string(&status)
    }))
    .unwrap_or(ptr::null_mut())
}

/// Verifies `file_path`'s SHA-256 hash against `asset_name` inside `sha256sums_text`.
///
/// # Safety
/// Non-null pointers must reference valid NUL-terminated C strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_ota_verify_sha256(
    file_path: *const c_char,
    sha256sums_text: *const c_char,
    asset_name: *const c_char,
) -> bool {
    catch_unwind(AssertUnwindSafe(|| {
        if file_path.is_null() || sha256sums_text.is_null() || asset_name.is_null() {
            return false;
        }
        // SAFETY: Caller guarantees non-null pointers reference valid NUL-terminated C strings.
        let Ok(Some(path_str)) = (unsafe { cstr_to_opt_str(file_path) }) else {
            return false;
        };
        // SAFETY: Checked non-null above; caller guarantees valid NUL-terminated C string.
        let Ok(Some(sums_str)) = (unsafe { cstr_to_opt_str(sha256sums_text) }) else {
            return false;
        };
        // SAFETY: Checked non-null above; caller guarantees valid NUL-terminated C string.
        let Ok(Some(asset_str)) = (unsafe { cstr_to_opt_str(asset_name) }) else {
            return false;
        };
        verify_file_sha256sums(Path::new(path_str), sums_str, asset_str).unwrap_or(false)
    }))
    .unwrap_or(false)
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

/// Cycles smart letter case (`upper -> lower -> title -> upper`) while preserving technical
/// acronyms, consonant-only abbreviations, and alphanumeric codes in uppercase.
/// Returns JSON `{"text":"...","mode":"upper"|"lower"|"title"}`.
///
/// Free the returned string with [`zgo_string_free`].
///
/// # Safety
/// Non-null pointers must reference valid NUL-terminated C strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_cycle_smart_case(
    text: *const c_char,
    prev_mode: *const c_char,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if text.is_null() {
            return ptr::null_mut();
        }
        // SAFETY: Checked non-null above; caller guarantees valid NUL-terminated C string.
        let Ok(Some(text_str)) = (unsafe { cstr_to_opt_str(text) }) else {
            return ptr::null_mut();
        };
        // SAFETY: Caller guarantees `prev_mode` is null or a valid NUL-terminated C string.
        let Ok(prev_opt) = (unsafe { cstr_to_opt_str(prev_mode) }) else {
            return ptr::null_mut();
        };
        let prev = prev_opt.and_then(SmartCaseMode::from_slug);
        let (converted, applied) = cycle_smart_case(text_str, prev);
        serde_json::to_string(&serde_json::json!({
            "text": converted,
            "mode": applied.as_str(),
        }))
        .map(into_c_string)
        .unwrap_or(ptr::null_mut())
    }))
    .unwrap_or(ptr::null_mut())
}

/// Finds the word or sentence range immediately before the caret for typing-time smart case.
///
/// Returns JSON `{"text":"...","trailing_ws":"...","backspaces":N,"kind":"word"|"sentence"}`,
/// or `NULL` when there is no valid target (e.g. right after `. ` or empty line).
///
/// Free the returned string with [`zgo_string_free`].
///
/// # Safety
/// `before_cursor` must be NULL or a valid NUL-terminated UTF-8 C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_find_smart_case_target(before_cursor: *const c_char) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if before_cursor.is_null() {
            return ptr::null_mut();
        }
        // SAFETY: Checked non-null above; caller guarantees valid NUL-terminated C string.
        let Ok(Some(line)) = (unsafe { cstr_to_opt_str(before_cursor) }) else {
            return ptr::null_mut();
        };
        let Some((start, end, kind)) = find_smart_case_range(line) else {
            return ptr::null_mut();
        };
        let target = &line[start..end];
        let trailing_ws = &line[end..];
        let backspaces = target.chars().count() + trailing_ws.chars().count();
        serde_json::to_string(&serde_json::json!({
            "text": target,
            "trailing_ws": trailing_ws,
            "backspaces": backspaces,
            "kind": kind.as_str(),
        }))
        .map(into_c_string)
        .unwrap_or(ptr::null_mut())
    }))
    .unwrap_or(ptr::null_mut())
}

/// Updates a session's shadow line suffix after an external smart-case replacement and resets
/// active composition state. Safe on NULL pointers.
///
/// # Safety
/// `session` must be NULL or a valid `ZgoSession*`; `text` must be NULL or a valid NUL-terminated
/// UTF-8 C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_session_replace_line_suffix(
    session: *mut ZgoSession,
    backspaces: usize,
    text: *const c_char,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if session.is_null() {
            return;
        }
        // SAFETY: Checked non-null above; caller guarantees valid session handle.
        let sess = unsafe { &mut (*session).inner };
        // SAFETY: Caller guarantees `text` is NULL or a valid NUL-terminated C string.
        let replacement = unsafe { cstr_to_opt_str(text) }
            .ok()
            .flatten()
            .unwrap_or("");
        sess.replace_line_suffix(backspaces, replacement);
    }));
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

/// Creates a new `ZgoTranslator` handle from an optional UTF-8 JSON `TranslateConfig` string.
///
/// # Safety
/// If `config_json` is non-null, it must point to a valid NUL-terminated C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_translator_new(config_json: *const c_char) -> *mut ZgoTranslator {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: Caller guarantees valid NUL-terminated C string if non-null.
        let raw_opt = match unsafe { cstr_to_opt_str(config_json) } {
            Ok(opt) => opt,
            Err(()) => return ptr::null_mut(),
        };
        let mut config = match raw_opt {
            None => TranslateConfig::default(),
            Some(s) if s.trim().is_empty() => TranslateConfig::default(),
            Some(s) => match serde_json::from_str::<TranslateConfig>(s) {
                Ok(c) => c,
                Err(_) => return ptr::null_mut(),
            },
        };
        config.sanitize();
        Box::into_raw(Box::new(ZgoTranslator {
            engine: TranslateEngine::new(),
            config,
        }))
    }))
    .unwrap_or(ptr::null_mut())
}

/// Frees a `ZgoTranslator` created by [`zgo_translator_new`]. Safe on `NULL`.
///
/// # Safety
/// `translator` must be null or a uniquely owned pointer returned by `zgo_translator_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_translator_free(translator: *mut ZgoTranslator) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if translator.is_null() {
            return;
        }
        // SAFETY: Caller guarantees unique ownership from `zgo_translator_new`.
        unsafe {
            drop(Box::from_raw(translator));
        }
    }));
}

/// Applies a JSON `TranslateConfig` onto an existing `ZgoTranslator`.
///
/// # Safety
/// `translator` must be null or a valid uniquely accessed handle. `config_json` must be null or
/// a valid NUL-terminated C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_translator_apply_config(
    translator: *mut ZgoTranslator,
    config_json: *const c_char,
) -> bool {
    catch_unwind(AssertUnwindSafe(|| {
        if translator.is_null() || config_json.is_null() {
            return false;
        }
        // SAFETY: Checked non-null; caller guarantees valid NUL-terminated C string.
        let Ok(Some(json_str)) = (unsafe { cstr_to_opt_str(config_json) }) else {
            return false;
        };
        let Ok(mut cfg) = serde_json::from_str::<TranslateConfig>(json_str) else {
            return false;
        };
        cfg.sanitize();
        // SAFETY: Checked non-null; caller guarantees unique access.
        let handle = unsafe { &mut *translator };
        handle.config = cfg;
        true
    }))
    .unwrap_or(false)
}

/// Prepares either a cache hit or ordered HTTP request candidates JSON for a `TranslationRequest`.
///
/// # Safety
/// `translator` must be null or uniquely accessed. String pointers must be null or valid
/// NUL-terminated C strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_translator_prepare_json(
    translator: *mut ZgoTranslator,
    request_json: *const c_char,
    api_keys_json: *const c_char,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if translator.is_null() || request_json.is_null() {
            return ptr::null_mut();
        }
        // SAFETY: Checked non-null; caller guarantees valid NUL-terminated C strings.
        let Ok(Some(req_str)) = (unsafe { cstr_to_opt_str(request_json) }) else {
            return ptr::null_mut();
        };
        let Ok(req) = serde_json::from_str::<TranslationRequest>(req_str) else {
            return ptr::null_mut();
        };
        // SAFETY: Caller guarantees null or valid NUL-terminated C string.
        let keys_opt = match unsafe { cstr_to_opt_str(api_keys_json) } {
            Ok(Some(s)) if !s.trim().is_empty() => {
                serde_json::from_str::<HashMap<String, String>>(s)
                    .ok()
                    .map(MapKeyLookup)
            }
            _ => None,
        };
        // SAFETY: Checked non-null; caller guarantees unique access.
        let handle = unsafe { &mut *translator };
        let key_ref = keys_opt.as_ref().map(|m| m as &dyn ApiKeyLookup);
        match handle.engine.prepare_plan(&req, &handle.config, key_ref) {
            Ok(plan) => json_to_c_string(&plan),
            Err(_) => ptr::null_mut(),
        }
    }))
    .unwrap_or(ptr::null_mut())
}

/// Commits the HTTP responses of one prepared candidate and returns a JSON `TranslationOutput`.
///
/// `plan_json` is the document returned by [`zgo_translator_prepare_json`]; `responses_json` is an
/// array of `{"status": 200, "body": "..."}`, one per entry of the candidate's `requests`.
///
/// # Safety
/// `translator` must be null or uniquely accessed. String pointers must be null or valid
/// NUL-terminated C strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_translator_commit_json(
    translator: *mut ZgoTranslator,
    plan_json: *const c_char,
    candidate_index: u32,
    responses_json: *const c_char,
    latency_ms: u32,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if translator.is_null() || plan_json.is_null() || responses_json.is_null() {
            return ptr::null_mut();
        }
        // SAFETY: Checked non-null; caller guarantees valid NUL-terminated C strings.
        let (Ok(Some(plan_s)), Ok(Some(responses_s))) =
            (unsafe { (cstr_to_opt_str(plan_json), cstr_to_opt_str(responses_json)) })
        else {
            return ptr::null_mut();
        };
        let Ok(PreparedPlan::Requests { meta, candidates }) = serde_json::from_str(plan_s) else {
            return ptr::null_mut();
        };
        let Ok(responses) = serde_json::from_str::<Vec<HttpResponse>>(responses_s) else {
            return ptr::null_mut();
        };
        let Some(candidate) = candidates.get(candidate_index as usize) else {
            return ptr::null_mut();
        };
        // SAFETY: Checked non-null; caller guarantees unique access.
        let handle = unsafe { &mut *translator };
        match handle.engine.commit_responses(
            &handle.config,
            &meta,
            candidate,
            &responses,
            latency_ms,
        ) {
            Ok(out) => json_to_c_string(&out),
            Err(_) => {
                handle.engine.note_failure(&candidate.provider_id);
                ptr::null_mut()
            }
        }
    }))
    .unwrap_or(ptr::null_mut())
}

/// Returns recent translation history (newest first) as a JSON array string.
///
/// # Safety
/// `translator` must be null or a valid `ZgoTranslator` pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_translator_history_json(
    translator: *const ZgoTranslator,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if translator.is_null() {
            return ptr::null_mut();
        }
        // SAFETY: Checked non-null; caller guarantees valid shared access.
        let handle = unsafe { &*translator };
        json_to_c_string(&handle.engine.history())
    }))
    .unwrap_or(ptr::null_mut())
}

/// Clears recent translation history inside `translator`. Safe on `NULL`.
///
/// # Safety
/// `translator` must be null or a valid uniquely accessed `ZgoTranslator` pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_translator_clear_history(translator: *mut ZgoTranslator) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if translator.is_null() {
            return;
        }
        // SAFETY: Checked non-null; caller guarantees unique access.
        unsafe {
            (*translator).engine.clear_history();
        }
    }));
}

/// Returns a JSON array string of all 24 supported languages.
#[unsafe(no_mangle)]
pub extern "C" fn zgo_languages_json() -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| json_to_c_string(&LANGUAGES))).unwrap_or(ptr::null_mut())
}

/// Checks English spelling & grammar in `text` using `engine` ("basic" or "harper").
///
/// # Safety
/// Non-null pointers must reference valid NUL-terminated UTF-8 C strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_check_english_grammar_json(
    text: *const c_char,
    engine: *const c_char,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: Caller guarantees non-null pointers reference valid NUL-terminated C strings.
        let Ok(text_opt) = (unsafe { cstr_to_opt_str(text) }) else {
            return ptr::null_mut();
        };
        // SAFETY: Caller guarantees non-null pointers reference valid NUL-terminated C strings.
        let Ok(engine_opt) = (unsafe { cstr_to_opt_str(engine) }) else {
            return ptr::null_mut();
        };
        let mode = match engine_opt.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
            Some("harper") => GrammarEngineMode::Harper,
            _ => GrammarEngineMode::Basic,
        };
        let report = check_english_text_with_mode(text_opt.unwrap_or(""), mode);
        json_to_c_string(&report)
    }))
    .unwrap_or(ptr::null_mut())
}

/// Creates a new `ZgoSearch` handle loaded from disk. Free with [`zgo_search_free`].
#[unsafe(no_mangle)]
pub extern "C" fn zgo_search_new() -> *mut ZgoSearch {
    catch_unwind(AssertUnwindSafe(|| {
        Box::into_raw(Box::new(ZgoSearch {
            inner: SearchEngine::load(),
        }))
    }))
    .unwrap_or(ptr::null_mut())
}

/// Creates a temporary `ZgoSearch` handle from a JSON `SearchConfig` string.
///
/// # Safety
/// `config_json` must be null or a valid NUL-terminated UTF-8 C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_search_new_with_config(config_json: *const c_char) -> *mut ZgoSearch {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: Caller guarantees `config_json` is null or a valid NUL-terminated C string.
        let Ok(cfg_opt) = (unsafe { cstr_to_opt_str(config_json) }) else {
            return ptr::null_mut();
        };
        let mut cfg: SearchConfig = match cfg_opt {
            Some(s) if !s.trim().is_empty() => serde_json::from_str(s).unwrap_or_default(),
            _ => SearchConfig::default(),
        };
        cfg.sanitize();
        Box::into_raw(Box::new(ZgoSearch {
            inner: SearchEngine::with_config(cfg),
        }))
    }))
    .unwrap_or(ptr::null_mut())
}

/// Frees a `ZgoSearch` handle previously returned by `zgo_search_new*`. Safe on `NULL`.
///
/// # Safety
/// `search` must be null or a pointer returned by `zgo_search_new*` not yet freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_search_free(search: *mut ZgoSearch) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if !search.is_null() {
            // SAFETY: Non-null pointer came from `Box::into_raw` and is freed once here.
            drop(unsafe { Box::from_raw(search) });
        }
    }));
}

/// Returns the active `SearchConfig` as JSON.
///
/// # Safety
/// `search` must be null or a valid `ZgoSearch` pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_search_config_json(search: *const ZgoSearch) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if search.is_null() {
            return ptr::null_mut();
        }
        // SAFETY: Checked non-null; caller guarantees valid shared access.
        let handle = unsafe { &*search };
        json_to_c_string(&handle.inner.config)
    }))
    .unwrap_or(ptr::null_mut())
}

/// Returns a `SearchStatus` snapshot as JSON.
///
/// # Safety
/// `search` must be null or a valid `ZgoSearch` pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_search_status_json(
    search: *const ZgoSearch,
    indexing: bool,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if search.is_null() {
            return ptr::null_mut();
        }
        // SAFETY: Checked non-null; caller guarantees valid shared access.
        let handle = unsafe { &*search };
        json_to_c_string(&handle.inner.status(indexing))
    }))
    .unwrap_or(ptr::null_mut())
}

/// Rebuilds the index of `search` and returns summary metrics as JSON.
///
/// # Safety
/// `search` must be null or a valid uniquely accessed `ZgoSearch` pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_search_rebuild_json(search: *mut ZgoSearch) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if search.is_null() {
            return ptr::null_mut();
        }
        // SAFETY: Checked non-null; caller guarantees unique access.
        let handle = unsafe { &mut *search };
        let (total_entries, indexed_contents, elapsed_ms) = handle.inner.rebuild_index();
        json_to_c_string(&serde_json::json!({
            "total_entries": total_entries,
            "indexed_contents": indexed_contents,
            "elapsed_ms": elapsed_ms,
        }))
    }))
    .unwrap_or(ptr::null_mut())
}

/// Swaps the index table and scan timing from `src` into `dst`. Safe on `NULL`.
///
/// # Safety
/// Both non-null pointers must be valid, distinct, uniquely accessed `ZgoSearch` pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_search_swap_table(dst: *mut ZgoSearch, src: *mut ZgoSearch) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if dst.is_null() || src.is_null() || dst == src {
            return;
        }
        // SAFETY: Checked non-null and distinct; caller guarantees unique access.
        unsafe {
            std::mem::swap(&mut (*dst).inner.table, &mut (*src).inner.table);
            (*dst).inner.last_scan_ms = (*src).inner.last_scan_ms;
        }
    }));
}

/// Executes a search request described by `request_json` and returns a `SearchResponse` JSON.
///
/// # Safety
/// `search` must be null or uniquely accessed; `request_json` must be null or valid UTF-8 C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_search_query_json(
    search: *mut ZgoSearch,
    request_json: *const c_char,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if search.is_null() || request_json.is_null() {
            return ptr::null_mut();
        }
        // SAFETY: Checked non-null; caller guarantees valid NUL-terminated C string.
        let Ok(Some(req_str)) = (unsafe { cstr_to_opt_str(request_json) }) else {
            return ptr::null_mut();
        };
        let Ok(req) = serde_json::from_str::<SearchRequest>(req_str) else {
            return ptr::null_mut();
        };
        // SAFETY: Checked non-null; caller guarantees unique access.
        let handle = unsafe { &mut *search };
        let resp = handle.inner.search(&req);
        json_to_c_string(&resp)
    }))
    .unwrap_or(ptr::null_mut())
}

/// Applies a partial JSON patch onto `search`'s config, saves `search.json`, and returns JSON
/// containing `need_reindex`, `hotkey`, and updated `status`.
///
/// # Safety
/// `search` must be null or uniquely accessed; `patch_json` must be null or valid UTF-8 C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_search_update_config_json(
    search: *mut ZgoSearch,
    patch_json: *const c_char,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if search.is_null() || patch_json.is_null() {
            return ptr::null_mut();
        }
        // SAFETY: Checked non-null; caller guarantees valid NUL-terminated C string.
        let Ok(Some(patch_str)) = (unsafe { cstr_to_opt_str(patch_json) }) else {
            return ptr::null_mut();
        };
        let Ok(patch) = serde_json::from_str::<serde_json::Value>(patch_str) else {
            return ptr::null_mut();
        };
        // SAFETY: Checked non-null; caller guarantees unique access.
        let handle = unsafe { &mut *search };
        let prev_roots = handle.inner.config.roots.clone();
        let prev_ic = handle.inner.config.index_contents;
        if handle.inner.config.apply_patch(&patch).is_err() {
            return ptr::null_mut();
        }
        let _ = handle.inner.config.save();
        let need_reindex = handle.inner.config.roots != prev_roots
            || handle.inner.config.index_contents != prev_ic;
        let hotkey = handle.inner.config.hotkey.clone();
        let status = handle.inner.status(false);
        json_to_c_string(&serde_json::json!({
            "need_reindex": need_reindex,
            "hotkey": hotkey,
            "status": status,
        }))
    }))
    .unwrap_or(ptr::null_mut())
}

/// Records a file open event in `search` for usage-boosted ranking. Safe on `NULL`.
///
/// # Safety
/// `search` must be null or uniquely accessed; `path` must be null or valid UTF-8 C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_search_record_open(search: *mut ZgoSearch, path: *const c_char) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if search.is_null() || path.is_null() {
            return;
        }
        // SAFETY: Checked non-null; caller guarantees valid NUL-terminated C string.
        let Ok(Some(path_str)) = (unsafe { cstr_to_opt_str(path) }) else {
            return;
        };
        if !path_str.is_empty() {
            // SAFETY: Checked non-null; caller guarantees unique access.
            unsafe {
                (*search).inner.record_open(path_str);
            }
        }
    }));
}

/// Creates or loads a `ZgoClipboard` handle backed by `dir_utf8` (NULL/"" uses default dir).
///
/// # Safety
/// `dir_utf8` must be null or a valid NUL-terminated UTF-8 C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_clipboard_new(dir_utf8: *const c_char) -> *mut ZgoClipboard {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: Caller guarantees valid NUL-terminated UTF-8 C string if non-null.
        let Ok(dir_opt) = (unsafe { cstr_to_opt_str(dir_utf8) }) else {
            return ptr::null_mut();
        };
        let dir = match dir_opt {
            Some(s) if !s.trim().is_empty() => std::path::PathBuf::from(s),
            _ => ClipboardStore::default_dir(),
        };
        Box::into_raw(Box::new(ZgoClipboard {
            inner: ClipboardStore::load_from_dir(dir),
        }))
    }))
    .unwrap_or(ptr::null_mut())
}

/// Frees a `ZgoClipboard` handle returned by [`zgo_clipboard_new`]. Safe on `NULL`.
///
/// # Safety
/// `cb` must be null or a uniquely owned pointer from `zgo_clipboard_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_clipboard_free(cb: *mut ZgoClipboard) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if cb.is_null() {
            return;
        }
        // SAFETY: Caller guarantees unique ownership from `zgo_clipboard_new`.
        unsafe {
            drop(Box::from_raw(cb));
        }
    }));
}

/// Records a plain-text clip and returns JSON `ClipEntry` or `NULL`.
///
/// # Safety
/// `cb` must be null or uniquely accessed; non-null strings must be valid NUL-terminated UTF-8.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_clipboard_record_text_json(
    cb: *mut ZgoClipboard,
    text: *const c_char,
    source_app: *const c_char,
    now_ms: u64,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if cb.is_null() || text.is_null() {
            return ptr::null_mut();
        }
        // SAFETY: Checked non-null; caller guarantees valid NUL-terminated UTF-8 C strings.
        let Ok(Some(text_s)) = (unsafe { cstr_to_opt_str(text) }) else {
            return ptr::null_mut();
        };
        // SAFETY: Caller guarantees null or valid NUL-terminated UTF-8 C string.
        let app_s = unsafe { cstr_to_opt_str(source_app) }
            .ok()
            .flatten()
            .unwrap_or("");
        // SAFETY: Checked non-null; caller guarantees unique access.
        let store = unsafe { &mut (*cb).inner };
        match store.record_text(text_s, app_s, now_ms) {
            Some(entry) => json_to_c_string(&entry),
            None => ptr::null_mut(),
        }
    }))
    .unwrap_or(ptr::null_mut())
}

/// Records a PNG image clip and returns JSON `ClipEntry` or `NULL`.
///
/// # Safety
/// `cb` must be null or uniquely accessed. `png_ptr` must be valid for `png_len` bytes when non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_clipboard_record_image_json(
    cb: *mut ZgoClipboard,
    png_ptr: *const u8,
    png_len: usize,
    width: u32,
    height: u32,
    source_app: *const c_char,
    now_ms: u64,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if cb.is_null() || png_ptr.is_null() || png_len == 0 {
            return ptr::null_mut();
        }
        // SAFETY: Checked non-null and non-zero; caller guarantees readable byte slice.
        let bytes = unsafe { std::slice::from_raw_parts(png_ptr, png_len) };
        // SAFETY: Caller guarantees null or valid NUL-terminated UTF-8 C string.
        let app_s = unsafe { cstr_to_opt_str(source_app) }
            .ok()
            .flatten()
            .unwrap_or("");
        // SAFETY: Checked non-null; caller guarantees unique access.
        let store = unsafe { &mut (*cb).inner };
        match store.record_image_png(bytes, width, height, app_s, now_ms) {
            Some(entry) => json_to_c_string(&entry),
            None => ptr::null_mut(),
        }
    }))
    .unwrap_or(ptr::null_mut())
}

/// Runs a JSON `ClipboardQuery` and returns JSON `ClipboardQueryResponse`.
///
/// # Safety
/// `cb` must be null or validly shared; `query_json` must be null or valid NUL-terminated UTF-8.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_clipboard_query_json(
    cb: *const ZgoClipboard,
    query_json: *const c_char,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if cb.is_null() {
            return ptr::null_mut();
        }
        // SAFETY: Caller guarantees null or valid NUL-terminated UTF-8 C string.
        let req = match unsafe { cstr_to_opt_str(query_json) } {
            Ok(Some(s)) if !s.trim().is_empty() => {
                serde_json::from_str::<ClipboardQuery>(s).unwrap_or_default()
            }
            _ => ClipboardQuery::default(),
        };
        // SAFETY: Checked non-null; caller guarantees valid shared access.
        let store = unsafe { &(*cb).inner };
        json_to_c_string(&store.query(&req))
    }))
    .unwrap_or(ptr::null_mut())
}

/// Applies a JSON mutation operation on `ZgoClipboard`.
///
/// # Safety
/// `cb` must be null or uniquely accessed; `op_json` must be null or valid NUL-terminated UTF-8.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_clipboard_mutate_json(
    cb: *mut ZgoClipboard,
    op_json: *const c_char,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if cb.is_null() || op_json.is_null() {
            return ptr::null_mut();
        }
        // SAFETY: Checked non-null; caller guarantees valid NUL-terminated UTF-8 C string.
        let Ok(Some(s)) = (unsafe { cstr_to_opt_str(op_json) }) else {
            return ptr::null_mut();
        };
        let Ok(val) = serde_json::from_str::<serde_json::Value>(s) else {
            return ptr::null_mut();
        };
        let op = val.get("op").and_then(|v| v.as_str()).unwrap_or("");
        // SAFETY: Checked non-null; caller guarantees unique access.
        let store = unsafe { &mut (*cb).inner };
        let res = match op {
            "toggle_pin" => {
                let id = val.get("id").and_then(|v| v.as_str()).unwrap_or("");
                match store.toggle_pin(id) {
                    Some(pinned) => serde_json::json!({ "ok": true, "pinned": pinned }),
                    None => serde_json::json!({ "ok": false }),
                }
            }
            "set_note" => {
                let id = val.get("id").and_then(|v| v.as_str()).unwrap_or("");
                let note = val.get("note").and_then(|v| v.as_str()).unwrap_or("");
                serde_json::json!({ "ok": store.set_note(id, note) })
            }
            "set_tags" => {
                let id = val.get("id").and_then(|v| v.as_str()).unwrap_or("");
                let tags: Vec<String> = val
                    .get("tags")
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
                    .unwrap_or_default();
                serde_json::json!({ "ok": store.set_tags(id, tags) })
            }
            "set_caption" => {
                let id = val.get("id").and_then(|v| v.as_str()).unwrap_or("");
                let text = val.get("text").and_then(|v| v.as_str()).unwrap_or("");
                serde_json::json!({ "ok": store.set_image_caption(id, text) })
            }
            "delete" => {
                let id = val.get("id").and_then(|v| v.as_str()).unwrap_or("");
                serde_json::json!({ "ok": store.delete_item(id) })
            }
            "clear_unpinned" => {
                let removed = store.clear_unpinned();
                serde_json::json!({ "ok": true, "removed": removed })
            }
            "transform" => {
                let id = val.get("id").and_then(|v| v.as_str()).unwrap_or("");
                let kind_val = val.get("kind").cloned().unwrap_or(serde_json::Value::Null);
                let Ok(tf) = serde_json::from_value::<ClipboardTransform>(kind_val) else {
                    return json_to_c_string(&serde_json::json!({ "ok": false }));
                };
                match store.apply_transform_to_item(id, tf) {
                    Some(text) => serde_json::json!({ "ok": true, "text": text }),
                    None => serde_json::json!({ "ok": false }),
                }
            }
            "merge" => {
                let ids: Vec<String> = val
                    .get("ids")
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
                    .unwrap_or_default();
                let sep = val
                    .get("separator")
                    .and_then(|v| v.as_str())
                    .unwrap_or("\n");
                serde_json::json!({ "ok": true, "text": store.merge_clips(&ids, sep) })
            }
            "get" => {
                let id = val.get("id").and_then(|v| v.as_str()).unwrap_or("");
                match store.get(id) {
                    Some(entry) => serde_json::json!({ "ok": true, "entry": entry }),
                    None => serde_json::json!({ "ok": false }),
                }
            }
            "stack_mode" => {
                if let Some(enabled) = val.get("enabled").and_then(|v| v.as_bool()) {
                    store.config.paste_stack_mode = enabled;
                }
                if let Some(fifo) = val.get("fifo").and_then(|v| v.as_bool()) {
                    store.config.stack_fifo = fifo;
                }
                serde_json::json!({
                    "ok": true,
                    "paste_stack_mode": store.config.paste_stack_mode,
                    "stack_fifo": store.config.stack_fifo,
                    "stack_ids": store.paste_stack_ids(),
                })
            }
            "stack_enqueue" => {
                let ids: Vec<String> = val
                    .get("ids")
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
                    .unwrap_or_default();
                store.enqueue_paste_stack(&ids);
                serde_json::json!({ "ok": true, "stack_ids": store.paste_stack_ids() })
            }
            "stack_pop" => match store.pop_paste_stack() {
                Some(entry) => serde_json::json!({
                    "ok": true,
                    "entry": entry,
                    "stack_ids": store.paste_stack_ids(),
                }),
                None => serde_json::json!({ "ok": false, "stack_ids": store.paste_stack_ids() }),
            },
            "stack_clear" => {
                store.clear_paste_stack();
                serde_json::json!({ "ok": true, "stack_ids": [] })
            }
            "update_config" => {
                if let Some(b) = val.get("enabled").and_then(|v| v.as_bool()) {
                    store.config.enabled = b;
                }
                if let Some(b) = val.get("mask_secrets").and_then(|v| v.as_bool()) {
                    store.config.mask_secrets = b;
                }
                if let Some(b) = val.get("auto_capture_images").and_then(|v| v.as_bool()) {
                    store.config.auto_capture_images = b;
                }
                if let Some(n) = val.get("max_items").and_then(|v| v.as_u64()) {
                    store.config.max_items = n as usize;
                }
                if let Some(n) = val.get("retention_days").and_then(|v| v.as_u64()) {
                    store.config.retention_days = n as u32;
                }
                store.config.sanitize();
                serde_json::json!({ "ok": true })
            }
            _ => serde_json::json!({ "ok": false, "error": "unknown_op" }),
        };
        json_to_c_string(&res)
    }))
    .unwrap_or(ptr::null_mut())
}

/// Atomically saves clipboard history to disk. Returns `false` on `NULL` or I/O error.
///
/// # Safety
/// `cb` must be null or a valid shared `ZgoClipboard` handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn zgo_clipboard_save(cb: *const ZgoClipboard) -> bool {
    catch_unwind(AssertUnwindSafe(|| {
        if cb.is_null() {
            return false;
        }
        // SAFETY: Checked non-null; caller guarantees valid shared access.
        unsafe { (*cb).inner.save().is_ok() }
    }))
    .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};
    use zgo_core::{BackspaceAction, OtaStatus, SmartEnterResult, sha256_file_hex};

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
            zgo_habits_free(ptr::null_mut());
            zgo_search_free(ptr::null_mut());
            zgo_string_free(ptr::null_mut());
            zgo_search_swap_table(ptr::null_mut(), ptr::null_mut());
            zgo_search_record_open(ptr::null_mut(), ptr::null());
            assert!(zgo_search_config_json(ptr::null()).is_null());
            assert!(zgo_search_status_json(ptr::null(), false).is_null());
            assert!(zgo_search_rebuild_json(ptr::null_mut()).is_null());
            assert!(zgo_search_query_json(ptr::null_mut(), ptr::null()).is_null());
            assert!(zgo_search_update_config_json(ptr::null_mut(), ptr::null()).is_null());
            assert!(!zgo_session_apply_config(ptr::null_mut(), ptr::null()));
            zgo_session_set_enabled(ptr::null_mut(), false);
            assert!(!zgo_session_is_enabled(ptr::null()));
            zgo_session_set_profile(ptr::null_mut(), 2);
            zgo_session_reset(ptr::null_mut());
            assert!(zgo_session_current_line(ptr::null()).is_null());
            assert!(zgo_session_smart_enter_json(ptr::null()).is_null());
            assert!(zgo_session_backspace_accel_json(ptr::null_mut(), 0, false).is_null());
            assert!(zgo_session_accept_ghost_json(ptr::null_mut(), ptr::null()).is_null());
            assert!(zgo_session_take_completed_line(ptr::null_mut()).is_null());
            assert!(zgo_session_process_key_json(ptr::null_mut(), 0, b'a' as u32).is_null());
            assert!(zgo_session_rescue_last_word_json(ptr::null_mut()).is_null());
            assert!(zgo_session_toggle_raw_json(ptr::null_mut()).is_null());
            assert!(zgo_habits_predict_json(ptr::null(), ptr::null(), 0).is_null());
            zgo_habits_learn(ptr::null_mut(), ptr::null(), 0);
            zgo_habits_add_word(ptr::null_mut(), ptr::null());
            assert!(!zgo_habits_remove_word(ptr::null_mut(), ptr::null()));
            zgo_habits_clear(ptr::null_mut());
            assert!(zgo_habits_top_words_json(ptr::null(), 10).is_null());
            assert!(!zgo_habits_save(ptr::null()));
            assert!(zgo_ota_parse_release_json(ptr::null(), ptr::null(), ptr::null()).is_null());
            assert!(!zgo_ota_verify_sha256(
                ptr::null(),
                ptr::null(),
                ptr::null()
            ));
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
            assert!(zgo_habits_new(bad_utf8.as_ptr()).is_null());

            let session = zgo_session_new(ptr::null());
            assert!(!session.is_null());
            assert!(!zgo_session_apply_config(session, bad_json.as_ptr()));
            assert!(!zgo_session_apply_config(session, bad_utf8.as_ptr()));
            assert!(zgo_session_accept_ghost_json(session, bad_json.as_ptr()).is_null());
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
                    SessionAction::ReplaceCursor {
                        backspaces, text, ..
                    } => {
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
    fn session_smart_features_and_profile_work() {
        // SAFETY: Valid pointers allocated and freed cleanly within this test.
        unsafe {
            let session = zgo_session_new(ptr::null());
            assert!(!session.is_null());

            // Type bullet item and test Smart Enter
            for c in "- mucj 1".chars() {
                let _ = take_c_string(zgo_session_process_key_json(session, 0, c as u32));
            }
            let line = take_c_string(zgo_session_current_line(session));
            assert_eq!(line, "- mục 1");

            let smart_json = take_c_string(zgo_session_smart_enter_json(session));
            let smart: SmartEnterResult = serde_json::from_str(&smart_json).unwrap();
            assert_eq!(
                smart,
                SmartEnterResult::Replace {
                    backspaces: 0,
                    text: "\n- ".to_string()
                }
            );

            // Accelerated backspace returns Normal first, then DeleteChars on hold
            for step in 0..5u64 {
                let bs_json = take_c_string(zgo_session_backspace_accel_json(
                    session,
                    1000 + step * 50,
                    true,
                ));
                let bs: BackspaceAction = serde_json::from_str(&bs_json).unwrap();
                assert_eq!(bs, BackspaceAction::Normal);
            }
            let bs_json = take_c_string(zgo_session_backspace_accel_json(session, 1300, true));
            let bs: BackspaceAction = serde_json::from_str(&bs_json).unwrap();
            assert!(matches!(bs, BackspaceAction::DeleteChars { count } if count >= 1));

            // Accept ghost suggestion updates current_line
            let ghost =
                CString::new(r#"{"suffix":"0","replace_len":0,"replacement":"0"}"#).unwrap();
            let ghost_action_json =
                take_c_string(zgo_session_accept_ghost_json(session, ghost.as_ptr()));
            let ghost_action: SessionAction = serde_json::from_str(&ghost_action_json).unwrap();
            assert_eq!(
                ghost_action,
                SessionAction::Replace {
                    backspaces: 0,
                    text: "0".to_string()
                }
            );
            assert_eq!(take_c_string(zgo_session_current_line(session)), "- mục 10");

            // Enter captures completed line
            let _ = take_c_string(zgo_session_process_key_json(session, 2, 0));
            let completed = take_c_string(zgo_session_take_completed_line(session));
            assert_eq!(completed, "- mục 10");
            assert!(zgo_session_take_completed_line(session).is_null());

            // CodeTerminal profile bypasses path tokens
            zgo_session_set_profile(session, 2);
            let mut term_out = String::new();
            for c in "/userr/local".chars() {
                let json = take_c_string(zgo_session_process_key_json(session, 0, c as u32));
                let action: SessionAction = serde_json::from_str(&json).unwrap();
                assert_eq!(action, SessionAction::PassThrough);
                term_out.push(c);
            }
            assert_eq!(term_out, "/userr/local");

            zgo_session_free(session);
        }
    }

    #[test]
    fn habits_and_ota_ffi_round_trip() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("zgo_ffi_test_{}_{nonce}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let habits_path = dir.join("habits.json");
        let asset_path = dir.join("zgo-x64.exe");
        std::fs::write(&asset_path, b"zgo-test-binary").unwrap();
        let expected_hash = sha256_file_hex(&asset_path).unwrap();

        let habits_c = CString::new(habits_path.to_str().unwrap()).unwrap();
        let sample = CString::new("triển khai tính năng tìm kiếm").unwrap();
        let custom = CString::new("zGoEngine").unwrap();
        let prefix = CString::new("zGoE").unwrap();
        let asset_c = CString::new(asset_path.to_str().unwrap()).unwrap();
        let asset_name = CString::new("zgo-x64.exe").unwrap();
        let sums = CString::new(format!("{expected_hash}  zgo-x64.exe\n")).unwrap();
        let release_json = CString::new(
            r#"{
                "tag_name": "v0.0.2",
                "html_url": "https://github.com/magicxlll/zGo/releases/tag/v0.0.2",
                "body": "Notes",
                "assets": [{
                    "name": "zgo-x64.exe",
                    "browser_download_url": "https://github.com/magicxlll/zGo/releases/download/v0.0.2/zgo-x64.exe",
                    "size": 15
                }]
            }"#,
        )
        .unwrap();
        let cur_ver = CString::new("0.0.1").unwrap();

        // SAFETY: All pointers are valid NUL-terminated C strings or live handles.
        unsafe {
            let habits = zgo_habits_new(habits_c.as_ptr());
            assert!(!habits.is_null());
            zgo_habits_learn(habits, sample.as_ptr(), 1_700_000_000_000);
            zgo_habits_add_word(habits, custom.as_ptr());
            let top_json = take_c_string(zgo_habits_top_words_json(habits, 5));
            let top: Vec<String> = serde_json::from_str(&top_json).unwrap();
            assert_eq!(top.first().map(String::as_str), Some("zGoEngine"));

            let pred_json = take_c_string(zgo_habits_predict_json(
                habits,
                prefix.as_ptr(),
                1_700_000_001_000,
            ));
            let pred: GhostSuggestion = serde_json::from_str(&pred_json).unwrap();
            assert_eq!(pred.suffix, "ngine");

            assert!(zgo_habits_save(habits));
            assert!(zgo_habits_remove_word(habits, custom.as_ptr()));
            zgo_habits_clear(habits);
            let empty_top: Vec<String> =
                serde_json::from_str(&take_c_string(zgo_habits_top_words_json(habits, 5))).unwrap();
            assert!(empty_top.is_empty());
            zgo_habits_free(habits);

            let ota_json = take_c_string(zgo_ota_parse_release_json(
                release_json.as_ptr(),
                cur_ver.as_ptr(),
                asset_name.as_ptr(),
            ));
            let status: OtaStatus = serde_json::from_str(&ota_json).unwrap();
            assert!(matches!(status, OtaStatus::UpdateAvailable { .. }));

            assert!(zgo_ota_verify_sha256(
                asset_c.as_ptr(),
                sums.as_ptr(),
                asset_name.as_ptr()
            ));
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn translator_ffi_round_trip() {
        let bad_json = CString::new("{not json").unwrap();
        let bad_utf8 = [0xffu8 as c_char, 0];
        let req = CString::new(
            r#"{"text":"Hello","source_lang":"auto","target_lang":"vi","origin":"manual"}"#,
        )
        .unwrap();
        // SAFETY: Valid handles and NUL-terminated C strings freed within this test.
        unsafe {
            zgo_translator_free(ptr::null_mut());
            assert!(zgo_translator_new(bad_utf8.as_ptr()).is_null());
            let tr = zgo_translator_new(ptr::null());
            assert!(!tr.is_null());
            assert!(!zgo_translator_apply_config(tr, bad_json.as_ptr()));
            assert!(zgo_translator_prepare_json(tr, ptr::null(), ptr::null()).is_null());

            let plan_json =
                take_c_string(zgo_translator_prepare_json(tr, req.as_ptr(), ptr::null()));
            let plan: serde_json::Value = serde_json::from_str(&plan_json).unwrap();
            assert_eq!(plan.get("kind").and_then(|v| v.as_str()), Some("requests"));

            let plan_c = CString::new(plan_json).unwrap();
            let replies_c = CString::new(
                serde_json::json!([
                    { "status": 200, "body": r#"[[["Xin chào","Hello"]],null,"en"]"# }
                ])
                .to_string(),
            )
            .unwrap();
            let no_replies = CString::new("[]").unwrap();
            for (plan, index, replies) in [
                (&plan_c, 999, &replies_c),
                (&bad_json, 0, &replies_c),
                (&plan_c, 0, &bad_json),
                (&plan_c, 0, &no_replies),
            ] {
                assert!(
                    zgo_translator_commit_json(tr, plan.as_ptr(), index, replies.as_ptr(), 1)
                        .is_null()
                );
            }
            let out_json = take_c_string(zgo_translator_commit_json(
                tr,
                plan_c.as_ptr(),
                0,
                replies_c.as_ptr(),
                12,
            ));
            let out: serde_json::Value = serde_json::from_str(&out_json).unwrap();
            assert_eq!(out["translated_text"].as_str(), Some("Xin chào"));

            let hist: Vec<serde_json::Value> =
                serde_json::from_str(&take_c_string(zgo_translator_history_json(tr))).unwrap();
            assert_eq!(hist.len(), 1);
            zgo_translator_clear_history(tr);
            let hist2: Vec<serde_json::Value> =
                serde_json::from_str(&take_c_string(zgo_translator_history_json(tr))).unwrap();
            assert!(hist2.is_empty());

            let langs: Vec<serde_json::Value> =
                serde_json::from_str(&take_c_string(zgo_languages_json())).unwrap();
            assert_eq!(langs.len(), 24);
            zgo_translator_free(tr);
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

            assert!(zgo_cycle_smart_case(ptr::null(), ptr::null()).is_null());
            let sample = CString::new("bản vẽ pdf sus304 hđmb").unwrap();
            let r1: serde_json::Value = serde_json::from_str(&take_c_string(zgo_cycle_smart_case(
                sample.as_ptr(),
                ptr::null(),
            )))
            .unwrap();
            assert_eq!(r1["mode"], "upper");
            assert_eq!(r1["text"], "BẢN VẼ PDF SUS304 HĐMB");

            let upper_slug = CString::new("upper").unwrap();
            let t1 = CString::new(r1["text"].as_str().unwrap()).unwrap();
            let r2: serde_json::Value = serde_json::from_str(&take_c_string(zgo_cycle_smart_case(
                t1.as_ptr(),
                upper_slug.as_ptr(),
            )))
            .unwrap();
            assert_eq!(r2["mode"], "lower");
            assert_eq!(r2["text"], "bản vẽ PDF SUS304 HĐMB");

            let lower_slug = CString::new("lower").unwrap();
            let t2 = CString::new(r2["text"].as_str().unwrap()).unwrap();
            let r3: serde_json::Value = serde_json::from_str(&take_c_string(zgo_cycle_smart_case(
                t2.as_ptr(),
                lower_slug.as_ptr(),
            )))
            .unwrap();
            assert_eq!(r3["mode"], "title");
            assert_eq!(r3["text"], "Bản Vẽ PDF SUS304 HĐMB");
        }
    }

    #[test]
    fn grammar_and_search_ffi_round_trip() {
        let text = CString::new("This is an apple and a orange.").unwrap();
        let basic = CString::new("basic").unwrap();
        let harper = CString::new("harper").unwrap();
        // SAFETY: Valid C strings passed to grammar FFI.
        let (basic_json, harper_json) = unsafe {
            (
                take_c_string(zgo_check_english_grammar_json(
                    text.as_ptr(),
                    basic.as_ptr(),
                )),
                take_c_string(zgo_check_english_grammar_json(
                    text.as_ptr(),
                    harper.as_ptr(),
                )),
            )
        };
        let basic_val: serde_json::Value = serde_json::from_str(&basic_json).unwrap();
        let harper_val: serde_json::Value = serde_json::from_str(&harper_json).unwrap();
        assert!(basic_val.get("issues").is_some());
        assert!(harper_val.get("issues").is_some());

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("zgo_search_ffi_{}_{nonce}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("BaoCaoTaiChinh.txt");
        std::fs::write(&file, "Ket qua kinh doanh quy 4").unwrap();

        let cfg_json = CString::new(
            serde_json::json!({
                "roots": [dir.display().to_string()],
                "index_contents": true,
            })
            .to_string(),
        )
        .unwrap();
        let req_json = CString::new(
            serde_json::json!({
                "query": "baocao",
                "mode": "all",
                "category": "all",
                "limit": 20,
            })
            .to_string(),
        )
        .unwrap();

        // SAFETY: Handles allocated and freed cleanly within this test.
        unsafe {
            let search = zgo_search_new_with_config(cfg_json.as_ptr());
            assert!(!search.is_null());
            let rebuilt = take_c_string(zgo_search_rebuild_json(search));
            assert!(rebuilt.contains("\"total_entries\":1"));
            let results = take_c_string(zgo_search_query_json(search, req_json.as_ptr()));
            assert!(results.contains("BaoCaoTaiChinh.txt"));
            let path_c = CString::new(file.display().to_string()).unwrap();
            zgo_search_record_open(search, path_c.as_ptr());
            zgo_search_free(search);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn clipboard_ffi_round_trip() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("zgo_cb_ffi_{}_{nonce}", std::process::id()));
        let dir_c = CString::new(dir.display().to_string()).unwrap();
        let text_c = CString::new("Xin chào Super Clipboard").unwrap();
        let app_c = CString::new("Terminal.app").unwrap();
        let q_c = CString::new(r#"{"query":"super"}"#).unwrap();
        // SAFETY: Valid pointers created and freed within this test.
        unsafe {
            let cb = zgo_clipboard_new(dir_c.as_ptr());
            assert!(!cb.is_null());
            let rec = take_c_string(zgo_clipboard_record_text_json(
                cb,
                text_c.as_ptr(),
                app_c.as_ptr(),
                100,
            ));
            let rec_val: serde_json::Value = serde_json::from_str(&rec).unwrap();
            let id = rec_val["id"].as_str().unwrap();
            let resp = take_c_string(zgo_clipboard_query_json(cb, q_c.as_ptr()));
            assert!(resp.contains("Xin chào Super Clipboard"));
            let pin_op =
                CString::new(serde_json::json!({ "op": "toggle_pin", "id": id }).to_string())
                    .unwrap();
            let pin_res = take_c_string(zgo_clipboard_mutate_json(cb, pin_op.as_ptr()));
            assert!(pin_res.contains("\"pinned\":true"));
            assert!(zgo_clipboard_save(cb));
            zgo_clipboard_free(cb);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ocr_ffi_round_trip_and_null_safety() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("zgo_ocr_ffi_{}_{nonce}", std::process::id()));
        let dir_c = CString::new(dir.display().to_string()).unwrap();
        let local_c = CString::new("local_only").unwrap();
        let cloud_c = CString::new("cloud_allowed").unwrap();
        let bad_c = CString::new("invalid_mode").unwrap();
        let rgba = vec![240u8; 64 * 64 * 4];

        // SAFETY: Valid pointers and explicit null checks.
        unsafe {
            assert!(!zgo_ocr_set_privacy_mode(ptr::null_mut(), local_c.as_ptr()));
            assert!(zgo_ocr_probe_pdf_json(ptr::null()).is_null());
            assert!(zgo_ocr_detect_quad_json(ptr::null(), 10, 10).is_null());
            assert_eq!(zgo_ocr_estimate_skew_deg(ptr::null(), 10, 10), 0.0);
            assert_eq!(zgo_ocr_detect_spread_split(ptr::null(), 10, 10), -1);
            assert!(
                zgo_ocr_apply_recipe_file_json(ptr::null(), ptr::null(), ptr::null()).is_null()
            );
            assert!(zgo_ocr_build_doc_ir_json(ptr::null(), ptr::null(), ptr::null()).is_null());
            assert!(
                zgo_ocr_export_json(ptr::null(), ptr::null(), ptr::null(), ptr::null()).is_null()
            );
            assert!(
                zgo_ocr_plan_schema_request_json(ptr::null(), ptr::null(), ptr::null()).is_null()
            );
            assert!(
                zgo_ocr_plan_extract_request_json(
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null()
                )
                .is_null()
            );
            assert!(
                zgo_ocr_commit_extract_response_json(
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null()
                )
                .is_null()
            );
            assert!(
                zgo_ocr_run_cli_extract_json(
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    1000
                )
                .is_null()
            );
            assert!(
                zgo_ocr_export_extract_xlsx_json(
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null()
                )
                .is_null()
            );
            zgo_ocr_session_free(ptr::null_mut());
        }

        let presets = take_c_string(zgo_ocr_preset_schemas_json());
        assert!(presets.contains("invoice_vat"));
        let agents = take_c_string(zgo_ocr_list_cli_agents_json());
        assert!(agents.contains("claude"));

        // SAFETY: Valid C strings, RGBA buffer, and session pointer freed before exit.
        unsafe {
            let sess = zgo_ocr_session_new(dir_c.as_ptr());
            assert!(!sess.is_null());
            assert!(zgo_ocr_set_privacy_mode(sess, local_c.as_ptr()));
            assert!(!zgo_ocr_set_privacy_mode(sess, bad_c.as_ptr()));
            assert!(zgo_ocr_set_privacy_mode(sess, cloud_c.as_ptr()));

            let quad = take_c_string(zgo_ocr_detect_quad_json(rgba.as_ptr(), 64, 64));
            assert!(quad.contains("quad"));
            let _skew = zgo_ocr_estimate_skew_deg(rgba.as_ptr(), 64, 64);

            let pages_c = CString::new(r#"[{"page_index":0,"width_px":100,"height_px":100,"lines":[{"bbox":{"x":0.1,"y":0.1,"w":0.5,"h":0.05},"text":"Xin chào","words":[]}]}]"#).unwrap();
            let ir = take_c_string(zgo_ocr_build_doc_ir_json(
                pages_c.as_ptr(),
                ptr::null(),
                ptr::null(),
            ));
            assert!(ir.contains("Xin chào"));

            zgo_ocr_session_free(sess);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
