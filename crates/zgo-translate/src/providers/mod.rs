//! Translation provider trait, API key lookup abstraction, and shared HTTP helpers.

pub mod byok;
pub mod free_web;

use std::collections::HashMap;
use std::sync::RwLock;

use async_trait::async_trait;
use reqwest::StatusCode;

use crate::types::{
    ProviderConfig, ProviderKind, TranslationError, TranslationRequest, TranslationResult,
};

/// Secure runtime lookup for BYOK provider API keys (implemented by DPAPI `KeyVault` in `zgo-host`).
pub trait ApiKeyLookup: Send + Sync {
    fn api_key(&self, kind: ProviderKind) -> Option<String>;
}

/// Simple in-memory `ApiKeyLookup` useful for tests or headless harnesses.
#[derive(Debug, Default)]
pub struct StaticKeyLookup {
    keys: RwLock<HashMap<ProviderKind, String>>,
}

impl StaticKeyLookup {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_key(&self, kind: ProviderKind, key: impl Into<String>) {
        if let Ok(mut guard) = self.keys.write() {
            guard.insert(kind, key.into());
        }
    }

    pub fn clear_key(&self, kind: ProviderKind) {
        if let Ok(mut guard) = self.keys.write() {
            guard.remove(&kind);
        }
    }
}

impl ApiKeyLookup for StaticKeyLookup {
    fn api_key(&self, kind: ProviderKind) -> Option<String> {
        self.keys
            .read()
            .ok()
            .and_then(|g| g.get(&kind).cloned())
            .filter(|s| !s.trim().is_empty())
    }
}

/// Asynchronous translation provider contract.
#[async_trait]
pub trait TranslationProvider: Send + Sync {
    fn kind(&self) -> ProviderKind;

    async fn translate(
        &self,
        client: &reqwest::Client,
        config: &ProviderConfig,
        req: &TranslationRequest,
        keys: Option<&dyn ApiKeyLookup>,
    ) -> Result<TranslationResult, TranslationError>;
}

pub(crate) fn ensure_non_empty_text(text: &str) -> Result<(), TranslationError> {
    if text.trim().is_empty() {
        return Err(TranslationError::EmptyText);
    }
    Ok(())
}

pub(crate) fn map_reqwest_error(err: reqwest::Error) -> TranslationError {
    if err.is_timeout() {
        TranslationError::Timeout
    } else {
        TranslationError::Network(err.to_string())
    }
}

pub(crate) fn ensure_http_ok(
    status: StatusCode,
    provider_label: &str,
) -> Result<(), TranslationError> {
    if status == StatusCode::TOO_MANY_REQUESTS {
        return Err(TranslationError::RateLimited);
    }
    if !status.is_success() {
        return Err(TranslationError::Network(format!(
            "{provider_label} HTTP {}",
            status.as_u16()
        )));
    }
    Ok(())
}
