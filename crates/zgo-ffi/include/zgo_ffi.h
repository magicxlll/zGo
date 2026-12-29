#ifndef ZGO_FFI_H
#define ZGO_FFI_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/** Opaque handle owning a zGo typing session. */
typedef struct ZgoSession ZgoSession;

/** Opaque handle owning a zGo local habit & dictionary prediction store. */
typedef struct ZgoHabits ZgoHabits;

/** Opaque handle owning a zGo translation engine (cache, context, history, config). */
typedef struct ZgoTranslator ZgoTranslator;

/** Opaque handle owning a zGo instant file & document-content search engine. */
typedef struct ZgoSearch ZgoSearch;

/** Opaque handle owning a zGo Super Clipboard history store. */
typedef struct ZgoClipboard ZgoClipboard;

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
 * Application profile kinds accepted by `zgo_session_set_profile`:
 *   0 = Normal
 *   1 = BrowserOmnibox
 *   2 = CodeTerminal
 *   3 = CadClipboard
 */
enum ZgoAppProfile {
    ZGO_PROFILE_NORMAL = 0,
    ZGO_PROFILE_BROWSER_OMNIBOX = 1,
    ZGO_PROFILE_CODE_TERMINAL = 2,
    ZGO_PROFILE_CAD_CLIPBOARD = 3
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

/**
 * Sets the active application profile for `session`
 * (`0=Normal`, `1=BrowserOmnibox`, `2=CodeTerminal`). Safe on NULL.
 */
void zgo_session_set_profile(ZgoSession* session, uint32_t profile);

/** Clears the session's active typing buffer and shadow line. Safe on NULL. */
void zgo_session_reset(ZgoSession* session);

/**
 * Returns the shadow buffer text accumulated on the current line before the caret.
 * Returns NULL on NULL session or panic.
 * Free with `zgo_string_free`.
 */
char* zgo_session_current_line(const ZgoSession* session);

/**
 * Computes a Smart Enter JSON result (`{"kind":"none"}` or
 * `{"kind":"replace","backspaces":N,"text":"..."}`) for the session's current shadow line.
 * Returns NULL on NULL session or panic.
 * Free with `zgo_string_free`.
 */
char* zgo_session_smart_enter_json(const ZgoSession* session);

/**
 * Computes an accelerated Backspace JSON action (`{"kind":"normal"}`,
 * `{"kind":"delete_chars","count":N}`, or `{"kind":"delete_word_fallback"}`).
 * Returns NULL on NULL session or panic.
 * Free with `zgo_string_free`.
 */
char* zgo_session_backspace_accel_json(ZgoSession* session, uint64_t now_ms, bool is_repeat);

/**
 * Applies a JSON `GhostSuggestion` (`{"suffix":"...","replace_len":N,"replacement":"..."}`)
 * to `session` and returns the resulting JSON `SessionAction`.
 * Returns NULL on NULL pointers, invalid JSON, or panic.
 * Free with `zgo_string_free`.
 */
char* zgo_session_accept_ghost_json(ZgoSession* session, const char* suggestion_json);

/**
 * Takes the most recently completed line captured on Enter (if non-empty and non-sensitive).
 * Returns NULL if no line is pending, on NULL session, or on panic.
 * Free with `zgo_string_free`.
 */
char* zgo_session_take_completed_line(ZgoSession* session);

/**
 * Processes a keystroke and returns a heap-allocated JSON string describing `SessionAction`:
 *   - `{"kind":"pass_through"}`
 *   - `{"kind":"consume"}`
 *   - `{"kind":"replace","backspaces":N,"text":"..."}`
 *   - `{"kind":"replace_cursor","backspaces":N,"text":"...","move_left":L,"move_right":R,"forward_deletes":D}`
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
 * Creates a new `ZgoHabits` store loaded from `path_utf8`.
 * Pass NULL or "" to use the default OS-specific `habits.json` path.
 * Returns NULL on invalid UTF-8 or panic.
 * Free with `zgo_habits_free`.
 */
ZgoHabits* zgo_habits_new(const char* path_utf8);

/** Frees a `ZgoHabits` handle previously returned by `zgo_habits_new`. Safe on NULL. */
void zgo_habits_free(ZgoHabits* habits);

/**
 * Predicts an inline ghost suggestion for `line_before_cursor`.
 * Returns a JSON `GhostSuggestion` string, or NULL when there is no suggestion or on error.
 * Free with `zgo_string_free`.
 */
char* zgo_habits_predict_json(
    const ZgoHabits* habits,
    const char* line_before_cursor,
    uint64_t now_ms
);

/** Learns words, bigrams, and phrases from `text` (automatically skipping secrets). Safe on NULL. */
void zgo_habits_learn(ZgoHabits* habits, const char* text, uint64_t now_ms);

/** Adds a custom word to `habits` (automatically skipping secrets). Safe on NULL. */
void zgo_habits_add_word(ZgoHabits* habits, const char* word);

/** Removes `word` from custom and learned words. Returns false if not found or on NULL/error. */
bool zgo_habits_remove_word(ZgoHabits* habits, const char* word);

/** Clears all learned words, bigrams, phrases, and custom words from `habits`. Safe on NULL. */
void zgo_habits_clear(ZgoHabits* habits);

/**
 * Returns a JSON array string containing up to `limit` top words from `habits`.
 * Returns NULL on NULL handle or panic.
 * Free with `zgo_string_free`.
 */
char* zgo_habits_top_words_json(const ZgoHabits* habits, uint32_t limit);

/** Atomically saves `habits` to its backing file path. Returns false on NULL or I/O error. */
bool zgo_habits_save(const ZgoHabits* habits);

/**
 * Parses a GitHub Releases API JSON response against `current_version` and `asset_name`,
 * returning a JSON `OtaStatus` object.
 * Returns NULL on NULL pointers, invalid UTF-8, or panic.
 * Free with `zgo_string_free`.
 */
char* zgo_ota_parse_release_json(
    const char* body,
    const char* current_version,
    const char* asset_name
);

/**
 * Verifies the SHA-256 digest of `file_path` against `asset_name` in `sha256sums_text`
 * using constant-time comparison.
 * Returns false on mismatch, missing entry, NULL pointers, invalid UTF-8, I/O error, or panic.
 */
bool zgo_ota_verify_sha256(
    const char* file_path,
    const char* sha256sums_text,
    const char* asset_name
);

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

/**
 * Creates a new `ZgoTranslator` handle initialized with an optional JSON `TranslateConfig` string.
 * Pass NULL or "" for defaults. Free with `zgo_translator_free`.
 */
ZgoTranslator* zgo_translator_new(const char* config_json);

/** Frees a `ZgoTranslator` handle previously returned by `zgo_translator_new`. Safe on NULL. */
void zgo_translator_free(ZgoTranslator* translator);

/** Applies a UTF-8 JSON `TranslateConfig` string onto `translator`. Returns false on error. */
bool zgo_translator_apply_config(ZgoTranslator* translator, const char* config_json);

/**
 * Prepares either a cached translation output or ordered HTTP request candidates as JSON
 * (`{"kind":"cache_hit",...}` or `{"kind":"requests",...}`).
 * `api_keys_json` is an optional JSON object mapping provider id -> key string (may be NULL).
 * Free with `zgo_string_free`.
 */
char* zgo_translator_prepare_json(
    ZgoTranslator* translator,
    const char* request_json,
    const char* api_keys_json
);

/**
 * Commits the HTTP responses of one prepared candidate, restores glossary placeholders, applies
 * error-fix rules, records cache/context/history, and returns a JSON `TranslationOutput`.
 *
 * `plan_json` is the unmodified document returned by `zgo_translator_prepare_json`.
 * `responses_json` is `[{"status":200,"body":"..."}]` with one entry per item of
 * `candidates[candidate_index].requests`, in the same order.
 * Returns NULL on invalid input or response parse failure (which also counts as a provider failure).
 * Free with `zgo_string_free`.
 */
char* zgo_translator_commit_json(
    ZgoTranslator* translator,
    const char* plan_json,
    uint32_t candidate_index,
    const char* responses_json,
    uint32_t latency_ms
);

/**
 * Returns a JSON array of recent translation history entries (newest first).
 * Free with `zgo_string_free`.
 */
char* zgo_translator_history_json(const ZgoTranslator* translator);

/** Clears recent translation history stored inside `translator`. Safe on NULL. */
void zgo_translator_clear_history(ZgoTranslator* translator);

/**
 * Returns a JSON array of all 24 supported language metadata records.
 * Free with `zgo_string_free`.
 */
char* zgo_languages_json(void);

/**
 * Checks English spelling & grammar in `text` using `engine` ("basic" or "harper";
 * NULL/"" defaults to "basic") and returns a JSON `GrammarReport`.
 * Free with `zgo_string_free`.
 */
char* zgo_check_english_grammar_json(const char* text, const char* engine);

/**
 * Creates a new `ZgoSearch` handle loaded from disk (`search.json` & `search_usage.json`).
 * Free with `zgo_search_free`.
 */
ZgoSearch* zgo_search_new(void);

/**
 * Creates a temporary `ZgoSearch` handle from a JSON `SearchConfig` string for off-thread
 * indexing. Free with `zgo_search_free`.
 */
ZgoSearch* zgo_search_new_with_config(const char* config_json);

/** Frees a `ZgoSearch` handle previously returned by `zgo_search_new*`. Safe on NULL. */
void zgo_search_free(ZgoSearch* search);

/** Returns a JSON snapshot of the active `SearchConfig`. Free with `zgo_string_free`. */
char* zgo_search_config_json(const ZgoSearch* search);

/** Returns a JSON `SearchStatus` snapshot. Free with `zgo_string_free`. */
char* zgo_search_status_json(const ZgoSearch* search, bool indexing);

/**
 * Rebuilds the in-memory index of `search` across its configured roots and returns JSON
 * `{"total_entries":N,"indexed_contents":N,"elapsed_ms":N}`.
 * Free with `zgo_string_free`.
 */
char* zgo_search_rebuild_json(ZgoSearch* search);

/** Swaps the built index table & scan duration from `src` into `dst`. Safe on NULL. */
void zgo_search_swap_table(ZgoSearch* dst, ZgoSearch* src);

/**
 * Executes a search query described by `request_json` (`SearchRequest`) and returns a JSON
 * `SearchResponse`. Free with `zgo_string_free`.
 */
char* zgo_search_query_json(ZgoSearch* search, const char* request_json);

/**
 * Applies a partial JSON patch onto `search`'s config, saves `search.json`, and returns JSON
 * `{"need_reindex":bool,"hotkey":"...","status":{...}}`.
 * Free with `zgo_string_free`.
 */
char* zgo_search_update_config_json(ZgoSearch* search, const char* patch_json);

/** Records a file open event in `search` for usage-boosted ranking. Safe on NULL. */
void zgo_search_record_open(ZgoSearch* search, const char* path);

/** Frees a C string previously returned by any `zgo_*` function. Safe on NULL. */
void zgo_string_free(char* ptr);

/* ---- Host helpers: field policy, ghost, configuration, index cache ----
 * All returned strings are freed with `zgo_string_free`; NULL means "nothing" or invalid input. */

/**
 * Resolves the input policy of the focused field, applies it to `session`, and returns it as
 * `{"field","compose","ghost","learn","smart_enter","strip_accents","banking"}`.
 * `hints_json`: `{"app_id","is_password","role","label","location","multiline"}` (all optional).
 * Set the profile first. Call `zgo_session_reset` when the application changes: equal policies
 * keep the typing buffer.
 */
char* zgo_session_apply_field_json(
    ZgoSession* session,
    const char* config_json,
    const char* hints_json
);

/**
 * Call when focus moves: nothing is suggested or learned until the field is known, and a password
 * field stays protected until `zgo_session_apply_field_json` names the new one. Safe on NULL.
 */
void zgo_session_set_policy_pending(ZgoSession* session);

/** Takes a newly confirmed word override (`{"raw":"her","vn":"..."}`), or NULL. */
char* zgo_session_take_learned_override_json(ZgoSession* session);

/** Returns whether `text` looks like a secret. NULL or invalid UTF-8 returns true. */
bool zgo_is_sensitive_text(const char* text);

/** `zgo_habits_predict_json` that checks `macros_json` (array of macro entries) first. */
char* zgo_habits_predict_with_macros_json(
    const ZgoHabits* habits,
    const char* line_before_cursor,
    const char* macros_json,
    uint64_t now_ms
);

/** Learns `word`, optionally as the successor of `prev` (may be NULL). Safe on NULL. */
void zgo_habits_learn_word_pair(
    ZgoHabits* habits,
    const char* prev,
    const char* word,
    uint64_t now_ms
);

/** Records whether a suggestion that was visible got accepted or ignored. Safe on NULL. */
void zgo_habits_note_ghost_outcome(ZgoHabits* habits, const char* suggestion_json, bool accepted);

/** Shortens a visible suggestion after the user typed `typed`; NULL when it no longer matches. */
char* zgo_ghost_shrink_json(const char* suggestion_json, const char* typed);

/** Returns the part of a suggestion that accepts only its next word, or NULL. */
char* zgo_ghost_first_word_json(const char* suggestion_json);

/** Loads the user's `config.json` (or defaults), migrated and validated. */
char* zgo_config_load_json(void);

/** Validates and atomically saves the user's `config.json`. Returns false on error. */
bool zgo_config_save_json(const char* config_json);

/** Applies a JSON object patch and returns the validated configuration, or NULL if invalid. */
char* zgo_config_apply_patch_json(const char* config_json, const char* patch_json);

/** Restores the on-disk index snapshot if it matches the settings of `search`. */
bool zgo_search_load_cache(ZgoSearch* search);

/** Saves the current index of `search` for `zgo_search_load_cache`. */
bool zgo_search_save_cache(const ZgoSearch* search);

/** Reports a network failure so repeatedly failing providers move to the back. Safe on NULL. */
void zgo_translator_note_failure(ZgoTranslator* translator, const char* provider_id);

/**
 * Cycles smart letter case (`upper` -> `lower` -> `title` -> `upper`) while preserving
 * technical acronyms, consonant-only abbreviations, and alphanumeric codes in uppercase.
 * `prev_mode` may be NULL, "", "upper", "lower", or "title".
 * Returns JSON `{"text":"...","mode":"upper"|"lower"|"title"}`, or NULL on error.
 * Free with `zgo_string_free`.
 */
char* zgo_cycle_smart_case(const char* text, const char* prev_mode);

/**
 * Finds the word or sentence range immediately before the caret for typing-time smart case.
 * Returns JSON `{"text":"...","trailing_ws":"...","backspaces":N,"kind":"word"|"sentence"}`,
 * or NULL when there is no valid target. Free with `zgo_string_free`.
 */
char* zgo_find_smart_case_target(const char* before_cursor);

/**
 * Updates a session's shadow line suffix after an external smart-case replacement and resets
 * active composition state. Safe on NULL pointers.
 */
void zgo_session_replace_line_suffix(ZgoSession* session, size_t backspaces, const char* text);

/* ---- Super Clipboard (persistent history, fuzzy/regex search, merge, paste stack) ---- */

/** Creates or loads a `ZgoClipboard` handle backed by `dir_utf8` (NULL/"" uses default dir). */
ZgoClipboard* zgo_clipboard_new(const char* dir_utf8);

/** Frees a `ZgoClipboard` previously returned by `zgo_clipboard_new`. Safe on NULL. */
void zgo_clipboard_free(ZgoClipboard* cb);

/** Records a plain-text clip; returns JSON `ClipEntry` or NULL when ignored/empty. */
char* zgo_clipboard_record_text_json(
    ZgoClipboard* cb,
    const char* text,
    const char* source_app,
    uint64_t now_ms
);

/** Records a PNG image clip; returns JSON `ClipEntry` or NULL when ignored/invalid. */
char* zgo_clipboard_record_image_json(
    ZgoClipboard* cb,
    const uint8_t* png_ptr,
    size_t png_len,
    uint32_t width,
    uint32_t height,
    const char* source_app,
    uint64_t now_ms
);

/** Runs a JSON `ClipboardQuery` and returns JSON `ClipboardQueryResponse`. */
char* zgo_clipboard_query_json(const ZgoClipboard* cb, const char* query_json);

/**
 * Applies a JSON mutation op (`toggle_pin`, `set_note`, `set_tags`, `set_caption`, `delete`,
 * `clear_unpinned`, `transform`, `merge`, `stack_mode`, `stack_enqueue`, `stack_pop`,
 * `stack_clear`, `update_config`). Returns a JSON result object or NULL on invalid input.
 */
char* zgo_clipboard_mutate_json(ZgoClipboard* cb, const char* op_json);

/** Atomically saves clipboard history to disk. Returns false on NULL or I/O error. */
bool zgo_clipboard_save(const ZgoClipboard* cb);

/* ---- OCR, CamScanner Studio & AI Extraction -> 3-Sheet Excel ---- */

typedef struct ZgoOcrSession ZgoOcrSession;

ZgoOcrSession* zgo_ocr_session_new(const char* jobs_dir_utf8);
void           zgo_ocr_session_free(ZgoOcrSession* session);

bool    zgo_ocr_set_privacy_mode(ZgoOcrSession* session, const char* mode_utf8);
char*   zgo_ocr_list_cli_agents_json(void);
char*   zgo_ocr_probe_pdf_json(const char* path_utf8);
char*   zgo_ocr_extract_digital_pdf_json(const char* path_utf8, const char* pages_json);

char*   zgo_ocr_detect_quad_json(const uint8_t* rgba, uint32_t w, uint32_t h);
float   zgo_ocr_estimate_skew_deg(const uint8_t* rgba, uint32_t w, uint32_t h);
int32_t zgo_ocr_detect_spread_split(const uint8_t* rgba, uint32_t w, uint32_t h);
char*   zgo_ocr_apply_recipe_file_json(const char* src_path, const char* dst_path, const char* recipe_json);

char*   zgo_ocr_build_doc_ir_json(const char* pages_json, const char* mode_utf8, const char* ignore_regions_json);
char*   zgo_ocr_export_json(const char* doc_ir_json, const char* format_utf8, const char* out_path_utf8, const char* options_json);

char*   zgo_ocr_preset_schemas_json(void);
char*   zgo_ocr_plan_schema_request_json(const ZgoOcrSession* session, const char* prompt_utf8, const char* provider_json);
char*   zgo_ocr_plan_extract_request_json(const ZgoOcrSession* session, const char* job_json, const char* chunk_json, const char* provider_json);
char*   zgo_ocr_commit_extract_response_json(const ZgoOcrSession* session, const char* job_id, const char* chunk_id, const char* raw_body_utf8, const char* schema_json, const char* evidence_text_utf8);
char*   zgo_ocr_run_cli_extract_json(const ZgoOcrSession* session, const char* agent_id, const char* staged_paths_json, const char* prompt_utf8, const char* schema_json, uint32_t timeout_ms);
char*   zgo_ocr_export_extract_xlsx_json(const ZgoOcrSession* session, const char* job_id, const char* schema_json, const char* out_path_utf8);

#ifdef __cplusplus
}
#endif

#endif /* ZGO_FFI_H */
