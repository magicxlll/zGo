//! Core translation orchestration: preprocessing, glossary masking, LRU cache, rolling context,
//! provider health tracking, history ring buffer, and the two-phase `prepare`/`commit` API.

use std::{
    collections::{HashMap, VecDeque},
    hash::{DefaultHasher, Hash, Hasher},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

use crate::{
    chunk::{MAX_CHUNK_CHARS, split_chunks},
    config::{TranslateConfig, TranslateProviderKind},
    error::TranslateError,
    glossary::{apply_error_fixes, protect_terms, restore_terms},
    language::looks_vietnamese,
    preprocess::preprocess_text,
    providers::{ApiKeyLookup, HttpRequest, HttpResponse, parse_response, prepare_request},
};

const MAX_CACHE_ENTRIES: usize = 512;
const MAX_HISTORY_ENTRIES: usize = 100;
/// Consecutive failures after which a provider is tried last for [`COOLDOWN`].
const FAILURES_BEFORE_COOLDOWN: u8 = 2;
const COOLDOWN: Duration = Duration::from_secs(90);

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

/// One provider ready to be called by the host network stack (`WinHTTP` / `URLSession`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreparedCandidate {
    pub provider_id: String,
    pub provider_label: String,
    pub is_ai: bool,
    /// One request per text chunk, in order.
    pub requests: Vec<HttpRequest>,
    /// Whitespace that followed each chunk in the source text.
    pub separators: Vec<String>,
    pub placeholders: Vec<(String, String)>,
}

/// Request facts carried from [`TranslateEngine::prepare_plan`] to the commit step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanMeta {
    pub original_text: String,
    pub cleaned_text: String,
    pub source_lang: String,
    pub target_lang: String,
    pub origin: String,
}

/// Two-phase execution plan returned by [`TranslateEngine::prepare_plan`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PreparedPlan {
    CacheHit {
        output: TranslationOutput,
    },
    Requests {
        #[serde(flatten)]
        meta: PlanMeta,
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
    /// Consecutive failures and the time of the last one, per provider id.
    failures: HashMap<String, (u8, Instant)>,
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
            failures: HashMap::new(),
        }
    }

    /// Records that a provider did not deliver a usable response.
    pub fn note_failure(&mut self, provider_id: &str) {
        let entry = self
            .failures
            .entry(provider_id.to_string())
            .or_insert((0, Instant::now()));
        *entry = (entry.0.saturating_add(1), Instant::now());
    }

    fn is_cooling_down(&self, provider_id: &str) -> bool {
        self.failures
            .get(provider_id)
            .is_some_and(|(n, at)| *n >= FAILURES_BEFORE_COOLDOWN && at.elapsed() < COOLDOWN)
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

    /// Every setting that changes the translation is part of the key, so editing the glossary or
    /// switching providers never returns a stale result.
    fn cache_key(src: &str, tgt: &str, cleaned: &str, cfg: &TranslateConfig) -> String {
        let mut hasher = DefaultHasher::new();
        format!("{:?}{:?}{:?}", cfg.tone, cfg.glossary, cfg.error_fixes).hash(&mut hasher);
        for p in cfg.enabled_providers() {
            (p.kind, &p.endpoint, &p.model).hash(&mut hasher);
        }
        format!("{src}|{tgt}|{:x}|{cleaned}", hasher.finish())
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
        let mut target_lang = req
            .target_lang
            .as_deref()
            .filter(|s| !s.trim().is_empty() && !s.eq_ignore_ascii_case("auto"))
            .unwrap_or(&cfg.target_lang)
            .to_string();
        // Vietnamese into Vietnamese is never what the user wants: flip to the other direction.
        if source_lang == "auto" && target_lang == "vi" && looks_vietnamese(&cleaned) {
            target_lang = cfg.swap_target_lang.clone();
        }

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

        let mut enabled = cfg.enabled_providers();
        enabled.sort_by_key(|p| self.is_cooling_down(p.kind.id()));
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
            let chunks = if p.kind.is_ai() {
                vec![(text_for_provider.clone(), String::new())]
            } else {
                split_chunks(text_for_provider, MAX_CHUNK_CHARS)
            };
            let requests: Result<Vec<_>, _> = chunks
                .iter()
                .map(|(chunk, _)| {
                    prepare_request(
                        p,
                        chunk,
                        &source_lang,
                        &target_lang,
                        cfg.tone,
                        &matched_glossary,
                        ctx,
                        api_key.as_deref(),
                        now_secs,
                        now_nanos,
                    )
                })
                .collect();
            match requests {
                Ok(requests) => candidates.push(PreparedCandidate {
                    provider_id: p.kind.id().to_string(),
                    provider_label: p.kind.label().to_string(),
                    is_ai: p.kind.is_ai(),
                    requests,
                    separators: chunks.into_iter().map(|(_, sep)| sep).collect(),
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
            meta: PlanMeta {
                original_text: req.text.clone(),
                cleaned_text: cleaned,
                source_lang,
                target_lang,
                origin: req.origin.clone(),
            },
            candidates,
        })
    }

    /// Commits the responses of one candidate (one per chunk), restoring glossary placeholders,
    /// applying error-fix rules, and updating cache, context, and history.
    pub fn commit_responses(
        &mut self,
        cfg: &TranslateConfig,
        meta: &PlanMeta,
        candidate: &PreparedCandidate,
        responses: &[HttpResponse],
        latency_ms: u32,
    ) -> Result<TranslationOutput, TranslateError> {
        let kind = TranslateProviderKind::from_id(&candidate.provider_id).ok_or_else(|| {
            TranslateError::InvalidConfig(format!(
                "provider không hợp lệ: {}",
                candidate.provider_id
            ))
        })?;
        if responses.is_empty() || responses.len() != candidate.requests.len() {
            return Err(TranslateError::InvalidResponse {
                provider: kind.id(),
                detail: "thiếu phản hồi của một phần văn bản".into(),
            });
        }
        let mut raw_translated = String::new();
        let mut detected_lang = None;
        let last = responses.len() - 1;
        for (i, response) in responses.iter().enumerate() {
            let (part, detected) = parse_response(kind, response)?;
            if i < last {
                raw_translated.push_str(part.trim_end());
                raw_translated.push_str(candidate.separators.get(i).map_or(" ", String::as_str));
            } else {
                raw_translated.push_str(&part);
            }
            detected_lang = detected_lang.or(detected);
        }
        self.failures.remove(&candidate.provider_id);

        let restored = if candidate.placeholders.is_empty() {
            raw_translated
        } else {
            restore_terms(&raw_translated, &candidate.placeholders)
        };
        let output = TranslationOutput {
            original_text: meta.original_text.clone(),
            cleaned_text: meta.cleaned_text.clone(),
            translated_text: apply_error_fixes(&restored, &cfg.error_fixes),
            source_lang: meta.source_lang.clone(),
            detected_lang,
            target_lang: meta.target_lang.clone(),
            provider_id: candidate.provider_id.clone(),
            provider_label: candidate.provider_label.clone(),
            from_cache: false,
            latency_ms,
            origin: meta.origin.clone(),
        };

        let (_, _, now_ms) = Self::now_stamps();
        self.record_completion(cfg, &output, now_ms);
        Ok(output)
    }
}
