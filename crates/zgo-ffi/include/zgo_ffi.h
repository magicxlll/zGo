#ifndef ZGO_FFI_H
#define ZGO_FFI_H

#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/** Opaque handle owning a zGo typing session. */
typedef struct ZgoSession ZgoSession;

/**
 * Key kinds accepted by `zgo_session_process_key_json`:
 *   0 = Char (uses `codepoint` as a Unicode scalar value)
 *   1 = Backspace
 *   2 = Enter
 *   3 = Space
 *   4 = Tab
 *   5 = Escape
 *   6 = Boundary (focus change / mouse click / cursor jump)
 */
enum ZgoKeyKind {
    ZGO_KEY_CHAR = 0,
    ZGO_KEY_BACKSPACE = 1,
    ZGO_KEY_ENTER = 2,
    ZGO_KEY_SPACE = 3,
    ZGO_KEY_TAB = 4,
    ZGO_KEY_ESCAPE = 5,
    ZGO_KEY_BOUNDARY = 6
};

/**
 * Creates a new `ZgoSession` from an optional UTF-8 JSON `AppConfig` string.
 * Pass NULL or "" for default configuration.
 * Returns NULL on invalid UTF-8, invalid JSON, or panic.
 * Free with `zgo_session_free`.
 */
ZgoSession* zgo_session_new(const char* config_json);

/** Frees a `ZgoSession` previously returned by `zgo_session_new`. Safe on NULL. */
void zgo_session_free(ZgoSession* session);

/**
 * Applies a UTF-8 JSON `AppConfig` string to an existing session.
 * Returns false on NULL pointers, invalid UTF-8, invalid JSON, or panic.
 */
bool zgo_session_apply_config(ZgoSession* session, const char* config_json);

/** Enables or disables Vietnamese composition for `session`. Safe on NULL. */
void zgo_session_set_enabled(ZgoSession* session, bool enabled);

/** Returns whether Vietnamese composition is currently enabled. Returns false on NULL. */
bool zgo_session_is_enabled(const ZgoSession* session);

/** Clears the session's active typing buffer. Safe on NULL. */
void zgo_session_reset(ZgoSession* session);

/**
 * Processes a keystroke and returns a heap-allocated JSON string describing `SessionAction`:
 *   - `{"kind":"pass_through"}`
 *   - `{"kind":"consume"}`
 *   - `{"kind":"replace","backspaces":N,"text":"..."}`
 * Returns NULL on NULL session, invalid key kind/codepoint, or panic.
 * Free with `zgo_string_free`.
 */
char* zgo_session_process_key_json(ZgoSession* session, uint32_t kind, uint32_t codepoint);

/**
 * Replays the last English/raw word through Vietnamese rules and returns a JSON `SessionAction`.
 * Returns NULL on NULL session or panic.
 * Free with `zgo_string_free`.
 */
char* zgo_session_rescue_last_word_json(ZgoSession* session);

/**
 * Toggles the active or last committed word between raw ASCII keys and composed Vietnamese,
 * returning a JSON `SessionAction`.
 * Returns NULL on NULL session or panic.
 * Free with `zgo_string_free`.
 */
char* zgo_session_toggle_raw_json(ZgoSession* session);

/**
 * Runs a temporary typing session over `raw_utf8` (supports `\b` and `\n`) using `config_json`
 * (NULL or "" uses defaults). Returns a UTF-8 C string, or NULL on error.
 * Free with `zgo_string_free`.
 */
char* zgo_preview_sequence(const char* config_json, const char* raw_utf8);

/**
 * Converts `text` from charset `from` to charset `to` with optional `case_mode`
 * ("keep", "upper", "lower", "sentence", "title"; NULL/"" defaults to "keep")
 * and `strip_diacritics`. Returns NULL on error or unsupported charset/case mode.
 * Free with `zgo_string_free`.
 */
char* zgo_convert_text(
    const char* text,
    const char* from,
    const char* to,
    const char* case_mode,
    bool strip_diacritics
);

/**
 * Returns a JSON array string containing all supported charset names.
 * Returns NULL on error.
 * Free with `zgo_string_free`.
 */
char* zgo_charsets_json(void);

/** Frees a C string previously returned by any `zgo_*` function. Safe on NULL. */
void zgo_string_free(char* ptr);

#ifdef __cplusplus
}
#endif

#endif /* ZGO_FFI_H */
