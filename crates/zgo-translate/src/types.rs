//! Shared types for hybrid translation (`zgo-translate`).

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Supported translation providers across Free Web and BYOK tiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProviderKind {
    GoogleFree,
    TencentTransmart,
    VolcanoEngine,
    ByokGroq,
    ByokOpenAi,
    ByokGemini,
}

impl ProviderKind {
    pub fn id(self) -> &'static str {
        match self {
            Self::GoogleFree => "google_free",
            Self::TencentTransmart => "tencent_transmart",
            Self::VolcanoEngine => "volcano_engine",
            Self::ByokGroq => "byok_groq",
            Self::ByokOpenAi => "byok_openai",
            Self::ByokGemini => "byok_gemini",
        }
    }

    pub fn requires_api_key(self) -> bool {
        matches!(self, Self::ByokGroq | Self::ByokOpenAi | Self::ByokGemini)
    }
}

/// Public metadata descriptor for UI provider selection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderDescriptor {
    pub kind: ProviderKind,
    pub id: &'static str,
    pub display_name: &'static str,
    pub requires_api_key: bool,
}

/// Optional style guidance applied to BYOK LLM providers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TonePreset {
    #[default]
    Natural,
    TechnicalIt,
    FormalEmail,
}

/// Fixed terminology rule enforced in BYOK LLM prompts.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct GlossaryEntry {
    pub source_term: String,
    pub target_term: String,
}

/// Non-secret provider configuration safe to serialize in `HostConfig`.
/// BYOK API keys MUST live in OS DPAPI storage, never here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderConfig {
    pub kind: ProviderKind,
    pub enabled: bool,
    pub priority: u32,
    pub base_url: Option<String>,
    pub model: Option<String>,
}

impl ProviderConfig {
    pub fn default_list() -> Vec<Self> {
        vec![
            Self {
                kind: ProviderKind::ByokGroq,
                enabled: false,
                priority: 0,
                base_url: None,
                model: Some("llama-3.3-70b-versatile".to_string()),
            },
            Self {
                kind: ProviderKind::ByokOpenAi,
                enabled: false,
                priority: 1,
                base_url: None,
                model: Some("gpt-4o-mini".to_string()),
            },
            Self {
                kind: ProviderKind::ByokGemini,
                enabled: false,
                priority: 2,
                base_url: None,
                model: Some("gemini-2.5-flash".to_string()),
            },
            Self {
                kind: ProviderKind::GoogleFree,
                enabled: true,
                priority: 3,
                base_url: None,
                model: None,
            },
            Self {
                kind: ProviderKind::TencentTransmart,
                enabled: true,
                priority: 4,
                base_url: None,
                model: None,
            },
            Self {
                kind: ProviderKind::VolcanoEngine,
                enabled: true,
                priority: 5,
                base_url: None,
                model: None,
            },
        ]
    }
}

/// Request payload passed to providers and the hybrid translation engine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslationRequest {
    pub text: String,
    pub source_lang: String,
    pub target_lang: String,
    pub tone: TonePreset,
    pub glossary: Vec<GlossaryEntry>,
    pub preserve_case: bool,
}

impl TranslationRequest {
    pub fn simple(
        text: impl Into<String>,
        source_lang: impl Into<String>,
        target_lang: impl Into<String>,
    ) -> Self {
        Self {
            text: text.into(),
            source_lang: source_lang.into(),
            target_lang: target_lang.into(),
            tone: TonePreset::Natural,
            glossary: Vec::new(),
            preserve_case: true,
        }
    }
}

/// Output produced by a translation provider or the LRU cache.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslationResult {
    pub original_text: String,
    pub translated_text: String,
    pub detected_source_lang: Option<String>,
    pub target_lang: String,
    pub provider_id: String,
    pub from_cache: bool,
}

#[derive(Debug, Error)]
pub enum TranslationError {
    #[error("text to translate is empty")]
    EmptyText,
    #[error("provider {0} is disabled")]
    ProviderDisabled(&'static str),
    #[error("no translation providers are enabled")]
    NoEnabledProviders,
    #[error("provider {0} requires an API key")]
    MissingApiKey(&'static str),
    #[error("rate limited by provider")]
    RateLimited,
    #[error("request timed out")]
    Timeout,
    #[error("network error: {0}")]
    Network(String),
    #[error("invalid response: {0}")]
    InvalidResponse(String),
}

/// Returns descriptors for all 6 registered providers (3 Free Web + 3 BYOK).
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
