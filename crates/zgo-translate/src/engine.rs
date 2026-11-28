//! Priority-ordered hybrid translation orchestrator with automatic fallback and 256-entry LRU cache.

use std::collections::HashMap;
use std::num::NonZeroUsize;
use std::sync::{Arc, Mutex};

use lru::LruCache;

use crate::prompt::preserve_case;
use crate::providers::byok::{GeminiByokProvider, GroqByokProvider, OpenAiByokProvider};
use crate::providers::free_web::{
    GoogleFreeProvider, TencentTransmartProvider, VolcanoEngineProvider,
};
use crate::providers::{ensure_non_empty_text, ApiKeyLookup, TranslationProvider};
use crate::types::{
    GlossaryEntry, ProviderConfig, ProviderKind, TonePreset, TranslationError, TranslationRequest,
    TranslationResult,
};

pub const DEFAULT_CACHE_CAPACITY: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct CacheKey {
    text: String,
    source_lang: String,
    target_lang: String,
    tone: TonePreset,
    glossary: Vec<GlossaryEntry>,
    preserve_case: bool,
    provider_chain: Vec<(ProviderKind, Option<String>, Option<String>)>,
}

/// Orchestrates Free Web & BYOK providers by priority, handles automatic fallback
/// on 429/timeout/network/missing-key errors, preserves case, and caches 256 recent items.
pub struct HybridTranslationEngine {
    client: reqwest::Client,
    providers: HashMap<ProviderKind, Arc<dyn TranslationProvider>>,
    configs: Mutex<Vec<ProviderConfig>>,
    cache: Mutex<LruCache<CacheKey, TranslationResult>>,
}

impl Default for HybridTranslationEngine {
    fn default() -> Self {
        Self::new(ProviderConfig::default_list())
    }
}

impl HybridTranslationEngine {
    pub fn new(configs: Vec<ProviderConfig>) -> Self {
        let mut providers: HashMap<ProviderKind, Arc<dyn TranslationProvider>> = HashMap::new();
        providers.insert(ProviderKind::GoogleFree, Arc::new(GoogleFreeProvider));
        providers.insert(
            ProviderKind::TencentTransmart,
            Arc::new(TencentTransmartProvider),
        );
        providers.insert(ProviderKind::VolcanoEngine, Arc::new(VolcanoEngineProvider));
        providers.insert(ProviderKind::ByokGroq, Arc::new(GroqByokProvider));
        providers.insert(ProviderKind::ByokOpenAi, Arc::new(OpenAiByokProvider));
        providers.insert(ProviderKind::ByokGemini, Arc::new(GeminiByokProvider));

        let client = reqwest::Client::builder()
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        let cap = NonZeroUsize::new(DEFAULT_CACHE_CAPACITY).expect("non-zero capacity");
        Self {
            client,
            providers,
            configs: Mutex::new(configs),
            cache: Mutex::new(LruCache::new(cap)),
        }
    }

    pub fn update_configs(&self, configs: Vec<ProviderConfig>) {
        if let Ok(mut guard) = self.configs.lock() {
            *guard = configs;
        }
        if let Ok(mut cache) = self.cache.lock() {
            cache.clear();
        }
    }

    pub fn clear_cache(&self) {
        if let Ok(mut cache) = self.cache.lock() {
            cache.clear();
        }
    }

    fn enabled_sorted_configs(&self) -> Vec<ProviderConfig> {
        let mut list: Vec<ProviderConfig> = self
            .configs
            .lock()
            .map(|g| g.iter().filter(|c| c.enabled).cloned().collect())
            .unwrap_or_default();
        list.sort_by_key(|c| c.priority);
        list
    }

    pub async fn translate(
        &self,
        req: &TranslationRequest,
        keys: Option<&dyn ApiKeyLookup>,
    ) -> Result<TranslationResult, TranslationError> {
        ensure_non_empty_text(&req.text)?;

        let active = self.enabled_sorted_configs();
        if active.is_empty() {
            return Err(TranslationError::NoEnabledProviders);
        }

        let cache_key = CacheKey {
            text: req.text.clone(),
            source_lang: req.source_lang.clone(),
            target_lang: req.target_lang.clone(),
            tone: req.tone,
            glossary: req.glossary.clone(),
            preserve_case: req.preserve_case,
            provider_chain: active
                .iter()
                .map(|c| (c.kind, c.base_url.clone(), c.model.clone()))
                .collect(),
        };

        if let Ok(mut cache) = self.cache.lock() {
            if let Some(cached) = cache.get(&cache_key) {
                let mut hit = cached.clone();
                hit.from_cache = true;
                return Ok(hit);
            }
        }

        let mut last_err: Option<TranslationError> = None;
        for cfg in active {
            let Some(provider) = self.providers.get(&cfg.kind) else {
                continue;
            };
            match provider.translate(&self.client, &cfg, req, keys).await {
                Ok(mut res) => {
                    if req.preserve_case {
                        res.translated_text = preserve_case(&req.text, &res.translated_text);
                    }
                    res.from_cache = false;
                    if let Ok(mut cache) = self.cache.lock() {
                        cache.put(cache_key, res.clone());
                    }
                    return Ok(res);
                }
                Err(err) => {
                    last_err = Some(err);
                }
            }
        }

        Err(last_err.unwrap_or(TranslationError::NoEnabledProviders))
    }
}
