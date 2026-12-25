//! Lean pure-Rust translation core for zGo.
//!
//! Provides 24-language metadata & provider code mapping, OCR/subtitle text preprocessing,
//! opaque placeholder glossary protection (`ZX..Z`), post-translation error-fix rules,
//! pure-Rust HMAC-SHA256/Base64/URL helpers, 6 translation providers (3 zero-cost web engines +
//! 3 optional BYOK/local AI engines), LRU caching, rolling context, and history management.
//!
//! Network I/O is intentionally abstracted behind [`HttpTransport`] so hosts reuse native OS TLS
//! stacks (`WinHTTP` on Windows, `URLSession` on macOS) with zero `tokio`/`reqwest` binary bloat.

pub mod chunk;
pub mod config;
pub mod crypto;
pub mod dispatch;
pub mod engine;
pub mod error;
pub mod glossary;
pub mod language;
pub mod preprocess;
pub mod providers;

pub use config::{
    ProviderConfig, TRANSLATE_HOTKEY_PRESETS, TonePreset, TranslateConfig, TranslateProviderKind,
    default_providers,
};
pub use crypto::{base64_encode, format_http_gmt_date, generate_hex_guid, hmac_sha256, url_encode};
pub use dispatch::{HEDGE_DELAY, translate_shared};
pub use engine::{
    HistoryEntry, PlanMeta, PreparedCandidate, PreparedPlan, TranslateEngine, TranslationOutput,
    TranslationRequest,
};
pub use error::TranslateError;
pub use glossary::{ErrorFixRule, GlossaryEntry, apply_error_fixes, protect_terms, restore_terms};
pub use language::{LANGUAGES, LanguageInfo, find_language, looks_vietnamese, provider_lang_code};
pub use preprocess::{PreprocessConfig, preprocess_text};
pub use providers::{
    ApiKeyLookup, HttpMethod, HttpRequest, HttpResponse, HttpTransport, parse_response,
    prepare_request, validate_endpoint_url,
};
