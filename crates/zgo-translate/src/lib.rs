//! Hybrid translation subsystem for zGo.
//!
//! Combines zero-cost web endpoints (Google, Tencent TranSmart, Volcano Engine)
//! with optional BYOK LLM providers (Groq, OpenAI/Compatible, Gemini).

pub mod engine;
pub mod prompt;
pub mod providers;
pub mod types;

pub use engine::{HybridTranslationEngine, DEFAULT_CACHE_CAPACITY};
pub use prompt::{build_system_prompt, preserve_case};
pub use providers::{ApiKeyLookup, StaticKeyLookup, TranslationProvider};
pub use types::{
    provider_catalog, GlossaryEntry, ProviderConfig, ProviderDescriptor, ProviderKind, TonePreset,
    TranslationError, TranslationRequest, TranslationResult,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_contains_three_free_and_three_byok_providers() {
        let catalog = provider_catalog();
        assert_eq!(catalog.len(), 6);
        assert_eq!(catalog.iter().filter(|p| !p.requires_api_key).count(), 3);
        assert_eq!(catalog.iter().filter(|p| p.requires_api_key).count(), 3);
    }

    #[test]
    fn preserve_case_handles_upper_lower_and_title() {
        assert_eq!(preserve_case("ĐƯỢC", "okay"), "OKAY");
        assert_eq!(preserve_case("được", "OKAY"), "okay");
        assert_eq!(preserve_case("Được", "OKAY"), "Okay");
        assert_eq!(preserve_case("CamelCase", "FooBar"), "FooBar");
    }
}
