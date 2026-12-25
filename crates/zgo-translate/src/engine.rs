//! Core translation orchestration: preprocessing, glossary masking, LRU cache, rolling context,
//! priority fallback chain, history ring buffer, and FFI two-phase `prepare`/`commit` API.

use std::{
    collections::{HashMap, VecDeque},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

use crate::{
    config::{TranslateConfig, TranslateProviderKind},
    error::TranslateError,
    glossary::{apply_error_fixes, protect_terms, restore_terms},
    preprocess::preprocess_text,
    providers::{
        ApiKeyLookup, HttpRequest, HttpResponse, HttpTransport, parse_response, prepare_request,
    },
};

const MAX_CACHE_ENTRIES: usize = 512;
const MAX_HISTORY_ENTRIES: usize = 100;

/// Caller-supplied translation request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslationRequest {
    pub text: String,
    #[serde(default)]
    pub source_lang: Option<String>,
    #[serde(default)]
    pub target_lang: Option<String>,
    #[serde(default = "default_source_label")]
    pub origin: String,
}

fn default_source_label() -> String {
    "manual".to_string()
}

/// Completed translation result returned to UI and floating overlays.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslationOutput {
    pub original_text: String,
    pub cleaned_text: String,
    pub translated_text: String,
    pub source_lang: String,
    pub detected_lang: Option<String>,
    pub target_lang: String,
    pub provider_id: String,
    pub provider_label: String,
    pub from_cache: bool,
    pub latency_ms: u32,
    pub origin: String,
}

/// Compact history item exposed to the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub original_text: String,
    pub translated_text: String,
    pub source_lang: String,
    pub target_lang: String,
    pub provider_label: String,
    pub origin: String,
    pub timestamp_ms: u64,
}

/// A single prepared HTTP candidate returned to FFI hosts (e.g. macOS Swift `URLSession`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreparedCandidate {
    pub provider_id: String,
    pub provider_label: String,
    pub is_ai: bool,
    pub request: HttpRequest,
    pub placeholders: Vec<(String, String)>,
}

/// Two-phase execution plan returned by [`TranslateEngine::prepare_plan`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PreparedPlan {
    CacheHit {
        output: TranslationOutput,
    },
    Requests {
        original_text: String,
        cleaned_text: String,
        source_lang: String,
        target_lang: String,
        origin: String,
        candidates: Vec<PreparedCandidate>,
    },
}

struct LruCache {
    cap: usize,
    map: HashMap<String, (String, Option<String>, String, String)>,
    order: VecDeque<String>,
}

impl LruCache {
    fn new(cap: usize) -> Self {
        Self {
            cap,
            map: HashMap::with_capacity(cap.min(64)),
            order: VecDeque::with_capacity(cap.min(64)),
        }
    }

    fn get(&mut self, key: &str) -> Option<(String, Option<String>, String, String)> {
        let value = self.map.get(key)?.clone();
        if let Some(pos) = self.order.iter().position(|k| k == key) {
            self.order.remove(pos);
        }
        self.order.push_back(key.to_string());
        Some(value)
    }

    fn insert(&mut self, key: String, val: (String, Option<String>, String, String)) {
        if self.map.contains_key(&key) {
            if let Some(pos) = self.order.iter().position(|k| k == &key) {
                self.order.remove(pos);
            }
        } else if self.order.len() >= self.cap
            && let Some(oldest) = self.order.pop_front()
        {
            self.map.remove(&oldest);
        }
        self.order.push_back(key.clone());
        self.map.insert(key, val);
    }

    fn clear(&mut self) {
        self.map.clear();
        self.order.clear();
    }
}

/// Stateful translation coordinator owning cache, rolling context, and history.
pub struct TranslateEngine {
    cache: LruCache,
    context: VecDeque<(String, String)>,
    history: VecDeque<HistoryEntry>,
}

impl Default for TranslateEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl TranslateEngine {
    /// Creates a new translation engine with bounded cache (512) and history (100).
    pub fn new() -> Self {
        Self {
            cache: LruCache::new(MAX_CACHE_ENTRIES),
            context: VecDeque::with_capacity(8),
            history: VecDeque::with_capacity(MAX_HISTORY_ENTRIES),
        }
    }

    /// Clears cached translations (call when glossary, error-fix rules, or tone change).
    pub fn clear_cache(&mut self) {
        self.cache.clear();
    }

    /// Clears rolling AI context history.
    pub fn clear_context(&mut self) {
        self.context.clear();
    }

    /// Clears user-visible translation history.
    pub fn clear_history(&mut self) {
        self.history.clear();
    }

    /// Returns recent translation history, newest first.
    pub fn history(&self) -> Vec<HistoryEntry> {
        self.history.iter().rev().cloned().collect()
    }

    fn cache_key(src: &str, tgt: &str, cleaned: &str, cfg: &TranslateConfig) -> String {
        let tone_tag = format!("{:?}", cfg.tone);
        format!("{src}|{tgt}|{tone_tag}|{cleaned}")
    }

    fn now_stamps() -> (u64, u128, u64) {
        let dur = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        (dur.as_secs(), dur.as_nanos(), dur.as_millis() as u64)
    }

    fn record_completion(
        &mut self,
        cfg: &TranslateConfig,
        output: &TranslationOutput,
        timestamp_ms: u64,
    ) {
        let key = Self::cache_key(
            &output.source_lang,
            &output.target_lang,
            &output.cleaned_text,
            cfg,
        );
        self.cache.insert(
            key,
            (
                output.translated_text.clone(),
                output.detected_lang.clone(),
                output.provider_id.clone(),
                output.provider_label.clone(),
            ),
        );

        let window = cfg.context_window.min(6);
        if window == 0 {
            self.context.clear();
        } else {
            self.context
                .push_back((output.cleaned_text.clone(), output.translated_text.clone()));
            while self.context.len() > window {
                self.context.pop_front();
            }
        }

        if self.history.len() >= MAX_HISTORY_ENTRIES {
            self.history.pop_front();
        }
        self.history.push_back(HistoryEntry {
            original_text: output.original_text.clone(),
            translated_text: output.translated_text.clone(),
            source_lang: output.source_lang.clone(),
            target_lang: output.target_lang.clone(),
            provider_label: output.provider_label.clone(),
            origin: output.origin.clone(),
            timestamp_ms,
        });
    }

    /// Builds a cache hit or ordered HTTP request candidates for external async/native callers.
    pub fn prepare_plan(
        &mut self,
        req: &TranslationRequest,
        cfg: &TranslateConfig,
        keys: Option<&dyn ApiKeyLookup>,
    ) -> Result<PreparedPlan, TranslateError> {
        let cleaned =
            preprocess_text(&req.text, &cfg.preprocess).ok_or(TranslateError::EmptyInput)?;
        let source_lang = req
            .source_lang
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&cfg.source_lang)
            .to_string();
        let target_lang = req
            .target_lang
            .as_deref()
            .filter(|s| !s.trim().is_empty() && !s.eq_ignore_ascii_case("auto"))
            .unwrap_or(&cfg.target_lang)
            .to_string();

        let key = Self::cache_key(&source_lang, &target_lang, &cleaned, cfg);
        if let Some((translated, detected, pid, plabel)) = self.cache.get(&key) {
            return Ok(PreparedPlan::CacheHit {
                output: TranslationOutput {
                    original_text: req.text.clone(),
                    cleaned_text: cleaned,
                    translated_text: translated,
                    source_lang,
                    detected_lang: detected,
                    target_lang,
                    provider_id: pid,
                    provider_label: plabel,
                    from_cache: true,
                    latency_ms: 0,
                    origin: req.origin.clone(),
                },
            });
        }

        let enabled = cfg.enabled_providers();
        if enabled.is_empty() {
            return Err(TranslateError::NoEnabledProvider);
        }

        let (masked_text, placeholders, matched_glossary) = protect_terms(&cleaned, &cfg.glossary);
        let context_pairs: Vec<(String, String)> = if cfg.context_window == 0 {
            Vec::new()
        } else {
            self.context.iter().cloned().collect()
        };
        let (now_secs, now_nanos, _) = Self::now_stamps();

        let mut candidates = Vec::with_capacity(enabled.len());
        let mut errors = Vec::new();
        for p in enabled {
            let api_key = keys.and_then(|lookup| lookup.api_key(p.kind));
            let text_for_provider = if p.kind.is_ai() {
                &cleaned
            } else {
                &masked_text
            };
            let ctx = if p.kind.is_ai() {
                &context_pairs[..]
            } else {
                &[]
            };
            match prepare_request(
                p,
                text_for_provider,
                &source_lang,
                &target_lang,
                cfg.tone,
                &matched_glossary,
                ctx,
                api_key.as_deref(),
                now_secs,
                now_nanos,
            ) {
                Ok(request) => candidates.push(PreparedCandidate {
                    provider_id: p.kind.id().to_string(),
                    provider_label: p.kind.label().to_string(),
                    is_ai: p.kind.is_ai(),
                    request,
                    placeholders: if p.kind.is_ai() {
                        Vec::new()
                    } else {
                        placeholders.clone()
                    },
                }),
                Err(err) => errors.push(format!("{}: {err}", p.kind.id())),
            }
        }

        if candidates.is_empty() {
            return Err(TranslateError::AllProvidersFailed(errors.join(" | ")));
        }

        Ok(PreparedPlan::Requests {
            original_text: req.text.clone(),
            cleaned_text: cleaned,
            source_lang,
            target_lang,
            origin: req.origin.clone(),
            candidates,
        })
    }

    /// Commits a raw HTTP response for one prepared candidate, restoring glossary placeholders,
    /// applying error-fix rules, and updating cache/context/history.
    #[allow(clippy::too_many_arguments)]
    pub fn commit_response(
        &mut self,
        cfg: &TranslateConfig,
        original_text: &str,
        cleaned_text: &str,
        source_lang: &str,
        target_lang: &str,
        origin: &str,
        candidate: &PreparedCandidate,
        response: &HttpResponse,
        latency_ms: u32,
    ) -> Result<TranslationOutput, TranslateError> {
        let kind = TranslateProviderKind::from_id(&candidate.provider_id).ok_or_else(|| {
            TranslateError::InvalidConfig(format!(
                "provider không hợp lệ: {}",
                candidate.provider_id
            ))
        })?;
        let (raw_translated, detected_lang) = parse_response(kind, response)?;
        let restored = if candidate.placeholders.is_empty() {
            raw_translated
        } else {
            restore_terms(&raw_translated, &candidate.placeholders)
        };
        let fixed = apply_error_fixes(&restored, &cfg.error_fixes);

        let output = TranslationOutput {
            original_text: original_text.to_string(),
            cleaned_text: cleaned_text.to_string(),
            translated_text: fixed,
            source_lang: source_lang.to_string(),
            detected_lang,
            target_lang: target_lang.to_string(),
            provider_id: candidate.provider_id.clone(),
            provider_label: candidate.provider_label.clone(),
            from_cache: false,
            latency_ms,
            origin: origin.to_string(),
        };

        let (_, _, now_ms) = Self::now_stamps();
        self.record_completion(cfg, &output, now_ms);
        Ok(output)
    }

    /// Executes the full translation pipeline synchronously across priority-ordered providers.
    pub fn translate(
        &mut self,
        req: &TranslationRequest,
        cfg: &TranslateConfig,
        keys: Option<&dyn ApiKeyLookup>,
        transport: &dyn HttpTransport,
    ) -> Result<TranslationOutput, TranslateError> {
        let started = Instant::now();
        match self.prepare_plan(req, cfg, keys)? {
            PreparedPlan::CacheHit { output } => Ok(output),
            PreparedPlan::Requests {
                original_text,
                cleaned_text,
                source_lang,
                target_lang,
                origin,
                candidates,
            } => {
                let mut errors = Vec::new();
                for candidate in &candidates {
                    let response = match transport.send(&candidate.request) {
                        Ok(resp) => resp,
                        Err(err) => {
                            errors.push(format!("{}: {err}", candidate.provider_id));
                            continue;
                        }
                    };
                    let elapsed_ms = started.elapsed().as_millis().min(u32::MAX as u128) as u32;
                    match self.commit_response(
                        cfg,
                        &original_text,
                        &cleaned_text,
                        &source_lang,
                        &target_lang,
                        &origin,
                        candidate,
                        &response,
                        elapsed_ms,
                    ) {
                        Ok(output) => return Ok(output),
                        Err(err) => errors.push(format!("{}: {err}", candidate.provider_id)),
                    }
                }
                Err(TranslateError::AllProvidersFailed(errors.join(" | ")))
            }
        }
    }
}
