//! BYOK LLM translation providers: Groq, OpenAI / Compatible (Ollama/LM Studio), and Google Gemini.

use std::time::Duration;

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::prompt::build_system_prompt;
use crate::types::{
    ProviderConfig, ProviderKind, TranslationError, TranslationRequest, TranslationResult,
};

use super::{
    ensure_http_ok, ensure_non_empty_text, map_reqwest_error, ApiKeyLookup, TranslationProvider,
};

const BYOK_TIMEOUT: Duration = Duration::from_secs(10);

pub const DEFAULT_GROQ_URL: &str = "https://api.groq.com/openai/v1/chat/completions";
pub const DEFAULT_GROQ_MODEL: &str = "llama-3.3-70b-versatile";

pub const DEFAULT_OPENAI_URL: &str = "https://api.openai.com/v1/chat/completions";
pub const DEFAULT_OPENAI_MODEL: &str = "gpt-4o-mini";

pub const DEFAULT_GEMINI_BASE_URL: &str = "https://generativelanguage.googleapis.com";
pub const DEFAULT_GEMINI_MODEL: &str = "gemini-2.5-flash";

fn is_local_endpoint(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.starts_with("http://localhost")
        || lower.starts_with("http://127.0.0.1")
        || lower.starts_with("http://[::1]")
}

struct OpenAiCompatSpec {
    kind: ProviderKind,
    default_url: &'static str,
    default_model: &'static str,
    allow_keyless_localhost: bool,
}

async fn call_openai_compatible(
    spec: OpenAiCompatSpec,
    client: &reqwest::Client,
    config: &ProviderConfig,
    req: &TranslationRequest,
    keys: Option<&dyn ApiKeyLookup>,
) -> Result<TranslationResult, TranslationError> {
    ensure_non_empty_text(&req.text)?;

    let endpoint = config
        .base_url
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(spec.default_url);
    let model = config
        .model
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(spec.default_model);

    let api_key = keys.and_then(|lookup| lookup.api_key(spec.kind));
    if api_key.is_none() && !(spec.allow_keyless_localhost && is_local_endpoint(endpoint)) {
        return Err(TranslationError::MissingApiKey(spec.kind.id()));
    }

    let system_prompt =
        build_system_prompt(&req.source_lang, &req.target_lang, req.tone, &req.glossary);

    let body = json!({
        "model": model,
        "temperature": 0.1,
        "messages": [
            { "role": "system", "content": system_prompt },
            { "role": "user", "content": req.text }
        ]
    });

    let mut request_builder = client.post(endpoint).timeout(BYOK_TIMEOUT).json(&body);
    if let Some(key) = api_key {
        request_builder = request_builder.bearer_auth(key);
    }

    let resp = request_builder.send().await.map_err(map_reqwest_error)?;
    ensure_http_ok(resp.status(), spec.kind.id())?;

    let json: Value = resp
        .json()
        .await
        .map_err(|e| TranslationError::InvalidResponse(e.to_string()))?;

    let translated = json
        .get("choices")
        .and_then(|c| c.get(0))
        .and_then(|m| m.get("message"))
        .and_then(|msg| msg.get("content"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            TranslationError::InvalidResponse("missing choices[0].message.content".into())
        })?;

    Ok(TranslationResult {
        original_text: req.text.clone(),
        translated_text: translated.to_string(),
        detected_source_lang: (!req.source_lang.eq_ignore_ascii_case("auto"))
            .then(|| req.source_lang.clone()),
        target_lang: req.target_lang.clone(),
        provider_id: spec.kind.id().to_string(),
        from_cache: false,
    })
}

/// Groq LPU Chat Completions provider.
#[derive(Debug, Default)]
pub struct GroqByokProvider;

#[async_trait]
impl TranslationProvider for GroqByokProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::ByokGroq
    }

    async fn translate(
        &self,
        client: &reqwest::Client,
        config: &ProviderConfig,
        req: &TranslationRequest,
        keys: Option<&dyn ApiKeyLookup>,
    ) -> Result<TranslationResult, TranslationError> {
        call_openai_compatible(
            OpenAiCompatSpec {
                kind: ProviderKind::ByokGroq,
                default_url: DEFAULT_GROQ_URL,
                default_model: DEFAULT_GROQ_MODEL,
                allow_keyless_localhost: false,
            },
            client,
            config,
            req,
            keys,
        )
        .await
    }
}

/// OpenAI / OpenAI-Compatible provider (supports custom `base_url` incl. Ollama & LM Studio).
#[derive(Debug, Default)]
pub struct OpenAiByokProvider;

#[async_trait]
impl TranslationProvider for OpenAiByokProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::ByokOpenAi
    }

    async fn translate(
        &self,
        client: &reqwest::Client,
        config: &ProviderConfig,
        req: &TranslationRequest,
        keys: Option<&dyn ApiKeyLookup>,
    ) -> Result<TranslationResult, TranslationError> {
        call_openai_compatible(
            OpenAiCompatSpec {
                kind: ProviderKind::ByokOpenAi,
                default_url: DEFAULT_OPENAI_URL,
                default_model: DEFAULT_OPENAI_MODEL,
                allow_keyless_localhost: true,
            },
            client,
            config,
            req,
            keys,
        )
        .await
    }
}

/// Google Gemini `generateContent` provider transmitting keys strictly via `x-goog-api-key` header.
#[derive(Debug, Default)]
pub struct GeminiByokProvider;

#[async_trait]
impl TranslationProvider for GeminiByokProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::ByokGemini
    }

    async fn translate(
        &self,
        client: &reqwest::Client,
        config: &ProviderConfig,
        req: &TranslationRequest,
        keys: Option<&dyn ApiKeyLookup>,
    ) -> Result<TranslationResult, TranslationError> {
        ensure_non_empty_text(&req.text)?;

        let api_key = keys
            .and_then(|lookup| lookup.api_key(ProviderKind::ByokGemini))
            .ok_or_else(|| TranslationError::MissingApiKey(ProviderKind::ByokGemini.id()))?;

        let base_url = config
            .base_url
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(DEFAULT_GEMINI_BASE_URL)
            .trim_end_matches('/');
        let model = config
            .model
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(DEFAULT_GEMINI_MODEL);

        let url = format!("{base_url}/v1beta/models/{model}:generateContent");
        let system_prompt =
            build_system_prompt(&req.source_lang, &req.target_lang, req.tone, &req.glossary);

        let body = json!({
            "systemInstruction": {
                "parts": [{ "text": system_prompt }]
            },
            "contents": [
                {
                    "role": "user",
                    "parts": [{ "text": req.text }]
                }
            ],
            "generationConfig": {
                "temperature": 0.1
            }
        });

        let resp = client
            .post(&url)
            .timeout(BYOK_TIMEOUT)
            .header("x-goog-api-key", api_key)
            .json(&body)
            .send()
            .await
            .map_err(map_reqwest_error)?;

        ensure_http_ok(resp.status(), ProviderKind::ByokGemini.id())?;

        let json: Value = resp
            .json()
            .await
            .map_err(|e| TranslationError::InvalidResponse(e.to_string()))?;

        let translated = json
            .get("candidates")
            .and_then(|c| c.get(0))
            .and_then(|c| c.get("content"))
            .and_then(|content| content.get("parts"))
            .and_then(|parts| parts.get(0))
            .and_then(|part| part.get("text"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                TranslationError::InvalidResponse(
                    "missing candidates[0].content.parts[0].text".into(),
                )
            })?;

        Ok(TranslationResult {
            original_text: req.text.clone(),
            translated_text: translated.to_string(),
            detected_source_lang: (!req.source_lang.eq_ignore_ascii_case("auto"))
                .then(|| req.source_lang.clone()),
            target_lang: req.target_lang.clone(),
            provider_id: ProviderKind::ByokGemini.id().to_string(),
            from_cache: false,
        })
    }
}
