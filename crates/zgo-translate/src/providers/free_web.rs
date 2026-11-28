//! Zero-cost Free Web translation providers: Google Translate, Tencent TranSmart, Volcano Engine.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::types::{
    ProviderConfig, ProviderKind, TranslationError, TranslationRequest, TranslationResult,
};

use super::{
    ensure_http_ok, ensure_non_empty_text, map_reqwest_error, ApiKeyLookup, TranslationProvider,
};

const FREE_WEB_TIMEOUT: Duration = Duration::from_secs(5);
const BROWSER_USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36";

pub const DEFAULT_GOOGLE_FREE_URL: &str = "https://translate.googleapis.com/translate_a/single";
pub const DEFAULT_TENCENT_URL: &str = "https://transmart.qq.com/api/imt";
pub const DEFAULT_VOLCANO_URL: &str = "https://translate.volcengine.com/crx/translate/v1/";

/// Free `translate.googleapis.com` GTX endpoint provider.
#[derive(Debug, Default)]
pub struct GoogleFreeProvider;

#[async_trait]
impl TranslationProvider for GoogleFreeProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::GoogleFree
    }

    async fn translate(
        &self,
        client: &reqwest::Client,
        config: &ProviderConfig,
        req: &TranslationRequest,
        _keys: Option<&dyn ApiKeyLookup>,
    ) -> Result<TranslationResult, TranslationError> {
        ensure_non_empty_text(&req.text)?;
        let base_url = config
            .base_url
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(DEFAULT_GOOGLE_FREE_URL);

        let resp = client
            .get(base_url)
            .timeout(FREE_WEB_TIMEOUT)
            .header(reqwest::header::USER_AGENT, BROWSER_USER_AGENT)
            .query(&[
                ("client", "gtx"),
                ("sl", req.source_lang.as_str()),
                ("tl", req.target_lang.as_str()),
                ("dt", "t"),
                ("q", req.text.as_str()),
            ])
            .send()
            .await
            .map_err(map_reqwest_error)?;

        ensure_http_ok(resp.status(), "GoogleFree")?;
        let json: Value = resp
            .json()
            .await
            .map_err(|e| TranslationError::InvalidResponse(e.to_string()))?;

        let segments = json
            .get(0)
            .and_then(|v| v.as_array())
            .ok_or_else(|| TranslationError::InvalidResponse("missing translation array".into()))?;

        let mut translated = String::new();
        for seg in segments {
            if let Some(part) = seg.get(0).and_then(|v| v.as_str()) {
                translated.push_str(part);
            }
        }
        if translated.trim().is_empty() {
            return Err(TranslationError::InvalidResponse(
                "empty translation text from GoogleFree".into(),
            ));
        }

        let detected = json
            .get(2)
            .and_then(|v| v.as_str())
            .map(ToString::to_string);

        Ok(TranslationResult {
            original_text: req.text.clone(),
            translated_text: translated,
            detected_source_lang: detected,
            target_lang: req.target_lang.clone(),
            provider_id: ProviderKind::GoogleFree.id().to_string(),
            from_cache: false,
        })
    }
}

/// Free Tencent TranSmart (`transmart.qq.com/api/imt`) provider.
#[derive(Debug, Default)]
pub struct TencentTransmartProvider;

impl TencentTransmartProvider {
    fn map_lang(code: &str) -> &str {
        match code.to_ascii_lowercase().as_str() {
            "auto" => "auto",
            "zh" | "zh-cn" => "zh",
            "zh-tw" => "zh-TW",
            "en" => "en",
            "ja" => "ja",
            "ko" => "ko",
            "vi" => "vi",
            "th" => "th",
            "id" => "id",
            "ms" => "ms",
            "fr" => "fr",
            "de" => "de",
            "es" => "es",
            "pt" => "pt",
            "it" => "it",
            "ru" => "ru",
            "ar" => "ar",
            "hi" => "hi",
            "tr" => "tr",
            "pl" => "pl",
            "nl" => "nl",
            _ => code,
        }
    }
}

#[async_trait]
impl TranslationProvider for TencentTransmartProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::TencentTransmart
    }

    async fn translate(
        &self,
        client: &reqwest::Client,
        config: &ProviderConfig,
        req: &TranslationRequest,
        _keys: Option<&dyn ApiKeyLookup>,
    ) -> Result<TranslationResult, TranslationError> {
        ensure_non_empty_text(&req.text)?;
        let base_url = config
            .base_url
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(DEFAULT_TENCENT_URL);

        let src = Self::map_lang(&req.source_lang);
        let dst = Self::map_lang(&req.target_lang);
        let millis = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);

        let body = json!({
            "header": {
                "fn": "auto_translation",
                "client_key": format!("browser-firefox-{millis}")
            },
            "source": {
                "lang": src,
                "text_list": [&req.text]
            },
            "target": {
                "lang": dst
            }
        });

        let resp = client
            .post(base_url)
            .timeout(FREE_WEB_TIMEOUT)
            .header(reqwest::header::ORIGIN, "https://transmart.qq.com")
            .header(reqwest::header::REFERER, "https://transmart.qq.com/")
            .header(reqwest::header::USER_AGENT, BROWSER_USER_AGENT)
            .json(&body)
            .send()
            .await
            .map_err(map_reqwest_error)?;

        ensure_http_ok(resp.status(), "TencentTranSmart")?;
        let json: Value = resp
            .json()
            .await
            .map_err(|e| TranslationError::InvalidResponse(e.to_string()))?;

        if let Some(ret) = json
            .get("header")
            .and_then(|h| h.get("ret_code"))
            .and_then(|v| v.as_str())
        {
            if ret != "succ" {
                return Err(TranslationError::InvalidResponse(format!(
                    "Tencent ret_code={ret}"
                )));
            }
        }

        let translated = json
            .get("auto_translation")
            .and_then(|a| a.get(0))
            .and_then(|v| v.as_str())
            .ok_or_else(|| {
                TranslationError::InvalidResponse("missing auto_translation[0]".into())
            })?;

        if translated.trim().is_empty() {
            return Err(TranslationError::InvalidResponse(
                "empty translation from TencentTranSmart".into(),
            ));
        }

        Ok(TranslationResult {
            original_text: req.text.clone(),
            translated_text: translated.to_string(),
            detected_source_lang: (src != "auto").then(|| src.to_string()),
            target_lang: dst.to_string(),
            provider_id: ProviderKind::TencentTransmart.id().to_string(),
            from_cache: false,
        })
    }
}

/// Free ByteDance Volcano Engine (`translate.volcengine.com`) provider.
#[derive(Debug, Default)]
pub struct VolcanoEngineProvider;

impl VolcanoEngineProvider {
    fn map_lang(code: &str) -> &str {
        match code.to_ascii_lowercase().as_str() {
            "auto" => "detect",
            "zh" | "zh-cn" => "zh",
            "zh-tw" => "zh-Hant",
            "en" => "en",
            "ja" => "ja",
            "ko" => "ko",
            "vi" => "vi",
            "th" => "th",
            "id" => "id",
            "ms" => "ms",
            "fr" => "fr",
            "de" => "de",
            "es" => "es",
            "pt" => "pt",
            "it" => "it",
            "ru" => "ru",
            "ar" => "ar",
            "hi" => "hi",
            "tr" => "tr",
            "pl" => "pl",
            "nl" => "nl",
            _ => code,
        }
    }
}

#[async_trait]
impl TranslationProvider for VolcanoEngineProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::VolcanoEngine
    }

    async fn translate(
        &self,
        client: &reqwest::Client,
        config: &ProviderConfig,
        req: &TranslationRequest,
        _keys: Option<&dyn ApiKeyLookup>,
    ) -> Result<TranslationResult, TranslationError> {
        ensure_non_empty_text(&req.text)?;
        let base_url = config
            .base_url
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(DEFAULT_VOLCANO_URL);

        let src = Self::map_lang(&req.source_lang);
        let dst = Self::map_lang(&req.target_lang);

        let body = json!({
            "source_language": src,
            "target_language": dst,
            "text": req.text
        });

        let resp = client
            .post(base_url)
            .timeout(FREE_WEB_TIMEOUT)
            .header(reqwest::header::ORIGIN, "https://translate.volcengine.com")
            .header(
                reqwest::header::REFERER,
                "https://translate.volcengine.com/",
            )
            .header(reqwest::header::USER_AGENT, BROWSER_USER_AGENT)
            .json(&body)
            .send()
            .await
            .map_err(map_reqwest_error)?;

        ensure_http_ok(resp.status(), "VolcanoEngine")?;
        let json: Value = resp
            .json()
            .await
            .map_err(|e| TranslationError::InvalidResponse(e.to_string()))?;

        if let Some(code) = json.get("code").and_then(|v| v.as_i64()) {
            if code != 0 {
                let msg = json
                    .get("message")
                    .and_then(|m| m.as_str())
                    .unwrap_or("Volcano API error");
                return Err(TranslationError::InvalidResponse(format!(
                    "{msg} (code={code})"
                )));
            }
        }

        let translated = json
            .get("translation")
            .and_then(|v| v.as_str())
            .or_else(|| {
                json.get("data")
                    .and_then(|d| d.get("translation"))
                    .and_then(|v| v.as_str())
            })
            .or_else(|| {
                json.get("translations")
                    .and_then(|a| a.get(0))
                    .and_then(|o| o.get("text"))
                    .and_then(|v| v.as_str())
            })
            .or_else(|| {
                json.get("TranslationList")
                    .and_then(|a| a.get(0))
                    .and_then(|o| o.get("Translation"))
                    .and_then(|v| v.as_str())
            })
            .ok_or_else(|| {
                TranslationError::InvalidResponse("missing Volcano translation text".into())
            })?;

        if translated.trim().is_empty() {
            return Err(TranslationError::InvalidResponse(
                "empty translation from VolcanoEngine".into(),
            ));
        }

        let detected = json
            .get("detected_language")
            .or_else(|| json.get("DetectedSourceLanguage"))
            .and_then(|v| v.as_str())
            .map(ToString::to_string);

        Ok(TranslationResult {
            original_text: req.text.clone(),
            translated_text: translated.to_string(),
            detected_source_lang: detected,
            target_lang: dst.to_string(),
            provider_id: ProviderKind::VolcanoEngine.id().to_string(),
            from_cache: false,
        })
    }
}
