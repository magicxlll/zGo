//! Hybrid translation subsystem for zGo.
//!
//! Combines zero-cost web endpoints (Google, Tencent TranSmart, Volcano Engine)
//! with optional BYOK LLM providers (Groq, OpenAI/Compatible, Gemini).

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProviderKind {
    GoogleFree,
    TencentTransmart,
    VolcanoEngine,
    ByokGroq,
    ByokOpenAi,
    ByokGemini,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderDescriptor {
    pub kind: ProviderKind,
    pub id: &'static str,
    pub display_name: &'static str,
    pub requires_api_key: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslationRequest {
    pub text: String,
    pub source_lang: String,
    pub target_lang: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslationResult {
    pub original_text: String,
    pub translated_text: String,
    pub detected_source_lang: Option<String>,
    pub target_lang: String,
    pub provider_id: String,
}

#[derive(Debug, Error)]
pub enum TranslationError {
    #[error("text to translate is empty")]
    EmptyText,
    #[error("provider {0} requires an API key")]
    MissingApiKey(&'static str),
    #[error("rate limited by provider")]
    RateLimited,
    #[error("network error: {0}")]
    Network(String),
    #[error("invalid response: {0}")]
    InvalidResponse(String),
}

pub fn provider_catalog() -> Vec<ProviderDescriptor> {
    vec![
        ProviderDescriptor {
            kind: ProviderKind::GoogleFree,
            id: "google_free",
            display_name: "Google Translate (Free)",
            requires_api_key: false,
        },
        ProviderDescriptor {
            kind: ProviderKind::TencentTransmart,
            id: "tencent_transmart",
            display_name: "Tencent TranSmart (Free)",
            requires_api_key: false,
        },
        ProviderDescriptor {
            kind: ProviderKind::VolcanoEngine,
            id: "volcano_engine",
            display_name: "Volcano Engine (Free)",
            requires_api_key: false,
        },
        ProviderDescriptor {
            kind: ProviderKind::ByokGroq,
            id: "byok_groq",
            display_name: "Groq (BYOK)",
            requires_api_key: true,
        },
        ProviderDescriptor {
            kind: ProviderKind::ByokOpenAi,
            id: "byok_openai",
            display_name: "OpenAI / Compatible (BYOK)",
            requires_api_key: true,
        },
        ProviderDescriptor {
            kind: ProviderKind::ByokGemini,
            id: "byok_gemini",
            display_name: "Google Gemini (BYOK)",
            requires_api_key: true,
        },
    ]
}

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
}
