//! HTTP transport abstraction and request/response codecs for all 6 translation providers.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    config::{ProviderConfig, TonePreset, TranslateProviderKind},
    crypto::{base64_encode, format_http_gmt_date, generate_hex_guid, hmac_sha256, url_encode},
    error::TranslateError,
    glossary::GlossaryEntry,
    language::provider_lang_code,
};

/// HTTP verb for a prepared translation request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum HttpMethod {
    Get,
    Post,
}

/// Platform-independent HTTP request executed by native OS stacks (`WinHTTP` / `URLSession`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HttpRequest {
    pub method: HttpMethod,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
    pub timeout_ms: u32,
}

/// Raw HTTP response returned by [`HttpTransport::send`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HttpResponse {
    pub status: u16,
    pub body: String,
}

/// Synchronous HTTP transport implemented by native host layers.
pub trait HttpTransport {
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, TranslateError>;
}

/// Optional read-only API key resolver backed by OS secure storage.
pub trait ApiKeyLookup {
    fn api_key(&self, kind: TranslateProviderKind) -> Option<String>;
}

const FREE_TIMEOUT_MS: u32 = 8_000;
const AI_TIMEOUT_MS: u32 = 20_000;
const BROWSER_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/133.0.0.0 Safari/537.36";

// Standard public client signing material for the zero-key web endpoint (from LunaTranslator `microsoft.py`).
const MS_SIGN_KEY: &[u8] = b"\xa2):=\xd0\xdd2s\x97zd\xdb\xc2\xf3'\xf5\xd7\xbf\x87\xd9E\x9d\xf0Z\tf\xc60\xc6j\xaa\x84\x9aA\xaa\x94:\xa8\xd5\x1anM\xaa\xc9\xa3p\x125\xc7\xeb\x12\xf6\xe8#\x07\x9eG\x10\x95\x91\x88U\xd8\x17";
const GOOGLE_WEB_KEY: &str = "AIzaSyATBXajvzQLTDHEQbcpq0Ihe0vWDHmO520";

/// Returns `true` for loopback endpoints used by local AI servers (Ollama, LM Studio, llama.cpp).
pub fn is_localhost_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("http://localhost")
        || lower.starts_with("http://127.0.0.1")
        || lower.starts_with("http://[::1]")
}

/// Enforces `https://` for remote endpoints while allowing `http://` strictly for loopback hosts.
pub fn validate_endpoint_url(url: &str) -> Result<(), TranslateError> {
    let trimmed = url.trim();
    let lower = trimmed.to_ascii_lowercase();
    if trimmed.is_empty() {
        return Err(TranslateError::InvalidUrl("URL trống".into()));
    }
    if lower.starts_with("https://") || is_localhost_url(trimmed) {
        return Ok(());
    }
    Err(TranslateError::InvalidUrl(
        "chỉ cho phép HTTPS (hoặc HTTP cục bộ trên localhost/127.0.0.1)".into(),
    ))
}

fn build_ai_system_prompt(
    src_lang: &str,
    tgt_lang: &str,
    tone: TonePreset,
    matched_glossary: &[GlossaryEntry],
) -> String {
    let src_name = provider_lang_code(TranslateProviderKind::AiOpenAiCompat, src_lang);
    let tgt_name = provider_lang_code(TranslateProviderKind::AiOpenAiCompat, tgt_lang);
    let mut prompt = format!(
        "You are a precise translator. Translate the user text from {src_name} into {tgt_name}. {} Output only the translated text with no commentary or quotes.",
        tone.instruction()
    );
    if !matched_glossary.is_empty() {
        prompt.push_str("\nFixed terminology rules:");
        for entry in matched_glossary {
            if !entry.dst.trim().is_empty() {
                prompt.push_str(&format!("\n- \"{}\" => \"{}\"", entry.src, entry.dst));
            } else if !entry.info.trim().is_empty() {
                prompt.push_str(&format!("\n- \"{}\": {}", entry.src, entry.info));
            }
        }
    }
    prompt
}

/// Strips reasoning blocks (`<think>...</think>`) emitted by reasoning LLMs.
pub fn strip_think_blocks(raw: &str) -> String {
    let mut s = raw.to_string();
    loop {
        let lower = s.to_ascii_lowercase();
        let Some(start) = lower.find("<think>") else {
            break;
        };
        if let Some(rel_end) = lower[start..].find("</think>") {
            let end = start + rel_end + "</think>".len();
            s.replace_range(start..end, "");
        } else {
            // Unclosed leading think tag: drop trailing reasoning fragment.
            s.truncate(start);
            break;
        }
    }
    // Handle prefill case where only a closing `</think>` appears.
    if let Some(end) = s.to_ascii_lowercase().find("</think>") {
        s = s[end + "</think>".len()..].to_string();
    }
    s.trim().to_string()
}

fn unescape_html_basic(input: &str) -> String {
    if !input.contains('&') {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        if let Some(semi) = rest.find(';') {
            let entity = &rest[1..semi];
            let decoded = match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some(' '),
                _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                    u32::from_str_radix(&entity[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                }
                _ if entity.starts_with('#') => {
                    entity[1..].parse::<u32>().ok().and_then(char::from_u32)
                }
                _ => None,
            };
            if let Some(ch) = decoded {
                out.push(ch);
                rest = &rest[semi + 1..];
            } else {
                out.push('&');
                rest = &rest[1..];
            }
        } else {
            out.push_str(rest);
            break;
        }
    }
    if rest.is_empty() {
        return out;
    }
    // Remaining trailing segment when no '&' was left.
    if !out.ends_with(rest) {
        out.push_str(rest);
    }
    out
}

/// Builds a platform-independent [`HttpRequest`] for the given provider.
#[allow(clippy::too_many_arguments)]
pub fn prepare_request(
    provider: &ProviderConfig,
    text: &str,
    source_lang: &str,
    target_lang: &str,
    tone: TonePreset,
    matched_glossary: &[GlossaryEntry],
    context_pairs: &[(String, String)],
    api_key: Option<&str>,
    now_unix_secs: u64,
    now_nanos: u128,
) -> Result<HttpRequest, TranslateError> {
    let endpoint = if provider.endpoint.trim().is_empty() {
        provider.kind.default_endpoint()
    } else {
        provider.endpoint.trim()
    };
    validate_endpoint_url(endpoint)?;

    match provider.kind {
        TranslateProviderKind::FreeGoogleGtx => {
            let sl = provider_lang_code(provider.kind, source_lang);
            let tl = provider_lang_code(provider.kind, target_lang);
            let sep = if endpoint.contains('?') { '&' } else { '?' };
            let url = format!(
                "{endpoint}{sep}client=gtx&sl={}&tl={}&dt=t",
                url_encode(sl),
                url_encode(tl)
            );
            // The text travels in the body: URLs are length-limited and end up in proxy logs.
            Ok(HttpRequest {
                method: HttpMethod::Post,
                url,
                headers: vec![
                    (
                        "Content-Type".into(),
                        "application/x-www-form-urlencoded;charset=UTF-8".into(),
                    ),
                    ("User-Agent".into(), BROWSER_USER_AGENT.into()),
                ],
                body: Some(format!("q={}", url_encode(text))),
                timeout_ms: FREE_TIMEOUT_MS,
            })
        }
        TranslateProviderKind::FreeMicrosoft => {
            let to = provider_lang_code(provider.kind, target_lang);
            let from = provider_lang_code(provider.kind, source_lang);
            let mut url = format!("{endpoint}?api-version=3.0&to={}", url_encode(to));
            if from != "auto-detect" {
                url.push_str("&from=");
                url.push_str(&url_encode(from));
            }
            let sign_target = url
                .strip_prefix("https://")
                .or_else(|| url.strip_prefix("http://"))
                .unwrap_or(&url);
            let date = format_http_gmt_date(now_unix_secs);
            let guid = generate_hex_guid(now_nanos);
            let escaped = url_encode(sign_target);
            let payload =
                format!("MSTranslatorAndroidApp{escaped}{date}{guid}").to_ascii_lowercase();
            let mac = hmac_sha256(MS_SIGN_KEY, payload.as_bytes());
            let sig = format!(
                "MSTranslatorAndroidApp::{}::{date}::{guid}",
                base64_encode(&mac)
            );
            let body = json!([{ "Text": text }]).to_string();
            Ok(HttpRequest {
                method: HttpMethod::Post,
                url,
                headers: vec![
                    ("Content-Type".into(), "application/json".into()),
                    ("X-MT-Signature".into(), sig),
                ],
                body: Some(body),
                timeout_ms: FREE_TIMEOUT_MS,
            })
        }
        TranslateProviderKind::FreeGoogleWeb => {
            let sl = provider_lang_code(provider.kind, source_lang);
            let tl = provider_lang_code(provider.kind, target_lang);
            let lines: Vec<&str> = text.lines().collect();
            let body = json!([[lines, sl, tl], "wt_lib"]).to_string();
            Ok(HttpRequest {
                method: HttpMethod::Post,
                url: endpoint.to_string(),
                headers: vec![
                    ("Accept".into(), "*/*".into()),
                    ("Content-Type".into(), "application/json+protobuf".into()),
                    ("X-Goog-Api-Key".into(), GOOGLE_WEB_KEY.into()),
                    ("User-Agent".into(), BROWSER_USER_AGENT.into()),
                ],
                body: Some(body),
                timeout_ms: FREE_TIMEOUT_MS,
            })
        }
        TranslateProviderKind::AiOpenAiCompat => {
            let key = api_key.map(str::trim).filter(|s| !s.is_empty());
            if key.is_none() && !is_localhost_url(endpoint) {
                return Err(TranslateError::MissingApiKey(provider.kind.id()));
            }
            let model = if provider.model.trim().is_empty() {
                provider.kind.default_model()
            } else {
                provider.model.trim()
            };
            let sys = build_ai_system_prompt(source_lang, target_lang, tone, matched_glossary);
            let mut messages = vec![json!({ "role": "system", "content": sys })];
            for (prev_src, prev_dst) in context_pairs {
                messages.push(json!({ "role": "user", "content": prev_src }));
                messages.push(json!({ "role": "assistant", "content": prev_dst }));
            }
            messages.push(json!({ "role": "user", "content": text }));
            let body = json!({
                "model": model,
                "temperature": 0.1,
                "messages": messages
            })
            .to_string();
            let mut headers = vec![("Content-Type".into(), "application/json".into())];
            if let Some(k) = key {
                headers.push(("Authorization".into(), format!("Bearer {k}")));
            }
            Ok(HttpRequest {
                method: HttpMethod::Post,
                url: endpoint.to_string(),
                headers,
                body: Some(body),
                timeout_ms: AI_TIMEOUT_MS,
            })
        }
        TranslateProviderKind::AiGemini => {
            let key = api_key
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| TranslateError::MissingApiKey(provider.kind.id()))?;
            let model = if provider.model.trim().is_empty() {
                provider.kind.default_model()
            } else {
                provider.model.trim()
            };
            let base = endpoint.trim_end_matches('/');
            let url = format!("{base}/v1beta/models/{}:generateContent", url_encode(model));
            let sys = build_ai_system_prompt(source_lang, target_lang, tone, matched_glossary);
            let mut contents = Vec::new();
            for (prev_src, prev_dst) in context_pairs {
                contents.push(json!({ "role": "user", "parts": [{ "text": prev_src }] }));
                contents.push(json!({ "role": "model", "parts": [{ "text": prev_dst }] }));
            }
            contents.push(json!({ "role": "user", "parts": [{ "text": text }] }));
            let body = json!({
                "systemInstruction": { "parts": [{ "text": sys }] },
                "contents": contents,
                "generationConfig": { "temperature": 0.1 }
            })
            .to_string();
            Ok(HttpRequest {
                method: HttpMethod::Post,
                url,
                headers: vec![
                    ("Content-Type".into(), "application/json".into()),
                    ("x-goog-api-key".into(), key.to_string()),
                ],
                body: Some(body),
                timeout_ms: AI_TIMEOUT_MS,
            })
        }
        TranslateProviderKind::AiClaude => {
            let key = api_key
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| TranslateError::MissingApiKey(provider.kind.id()))?;
            let model = if provider.model.trim().is_empty() {
                provider.kind.default_model()
            } else {
                provider.model.trim()
            };
            let sys = build_ai_system_prompt(source_lang, target_lang, tone, matched_glossary);
            let mut messages = Vec::new();
            for (prev_src, prev_dst) in context_pairs {
                messages.push(json!({ "role": "user", "content": prev_src }));
                messages.push(json!({ "role": "assistant", "content": prev_dst }));
            }
            messages.push(json!({ "role": "user", "content": text }));
            let body = json!({
                "model": model,
                "max_tokens": 2048,
                "temperature": 0.1,
                "system": sys,
                "messages": messages
            })
            .to_string();
            Ok(HttpRequest {
                method: HttpMethod::Post,
                url: endpoint.to_string(),
                headers: vec![
                    ("Content-Type".into(), "application/json".into()),
                    ("x-api-key".into(), key.to_string()),
                    ("anthropic-version".into(), "2023-06-01".into()),
                ],
                body: Some(body),
                timeout_ms: AI_TIMEOUT_MS,
            })
        }
    }
}

/// Parses an HTTP response from a provider into `(translated_text, detected_source_lang)`.
pub fn parse_response(
    kind: TranslateProviderKind,
    response: &HttpResponse,
) -> Result<(String, Option<String>), TranslateError> {
    if !(200..300).contains(&response.status) {
        let preview: String = response.body.chars().take(180).collect();
        return Err(TranslateError::HttpStatus {
            provider: kind.id(),
            status: response.status,
            body_preview: preview,
        });
    }

    let value: Value =
        serde_json::from_str(&response.body).map_err(|e| TranslateError::InvalidResponse {
            provider: kind.id(),
            detail: e.to_string(),
        })?;

    match kind {
        TranslateProviderKind::FreeGoogleGtx => {
            let segments = value.get(0).and_then(Value::as_array).ok_or_else(|| {
                TranslateError::InvalidResponse {
                    provider: kind.id(),
                    detail: "thiếu mảng bản dịch".into(),
                }
            })?;
            let mut out = String::new();
            for seg in segments {
                if let Some(part) = seg.get(0).and_then(Value::as_str) {
                    out.push_str(part);
                }
            }
            if out.trim().is_empty() {
                return Err(TranslateError::InvalidResponse {
                    provider: kind.id(),
                    detail: "kết quả dịch trống".into(),
                });
            }
            let detected = value
                .get(2)
                .and_then(Value::as_str)
                .map(ToString::to_string);
            Ok((out, detected))
        }
        TranslateProviderKind::FreeMicrosoft => {
            let first = value
                .get(0)
                .ok_or_else(|| TranslateError::InvalidResponse {
                    provider: kind.id(),
                    detail: "thiếu phần tử phản hồi".into(),
                })?;
            let text = first
                .get("translations")
                .and_then(|t| t.get(0))
                .and_then(|t| t.get("text"))
                .and_then(Value::as_str)
                .map(ToString::to_string)
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| TranslateError::InvalidResponse {
                    provider: kind.id(),
                    detail: "thiếu trường translations[0].text".into(),
                })?;
            let detected = first
                .get("detectedLanguage")
                .and_then(|d| d.get("language"))
                .and_then(Value::as_str)
                .map(ToString::to_string);
            Ok((text, detected))
        }
        TranslateProviderKind::FreeGoogleWeb => {
            let arr = value.get(0).and_then(Value::as_array).ok_or_else(|| {
                TranslateError::InvalidResponse {
                    provider: kind.id(),
                    detail: "thiếu mảng translateHtml".into(),
                }
            })?;
            let mut lines = Vec::with_capacity(arr.len());
            for item in arr {
                if let Some(s) = item.as_str() {
                    lines.push(unescape_html_basic(s));
                }
            }
            let joined = lines.join("\n");
            if joined.trim().is_empty() {
                return Err(TranslateError::InvalidResponse {
                    provider: kind.id(),
                    detail: "kết quả dịch trống".into(),
                });
            }
            Ok((joined, None))
        }
        TranslateProviderKind::AiOpenAiCompat => {
            let raw = value
                .get("choices")
                .and_then(|c| c.get(0))
                .and_then(|c| c.get("message"))
                .and_then(|m| m.get("content"))
                .and_then(Value::as_str)
                .ok_or_else(|| TranslateError::InvalidResponse {
                    provider: kind.id(),
                    detail: "thiếu choices[0].message.content".into(),
                })?;
            let cleaned = strip_think_blocks(raw);
            if cleaned.is_empty() {
                return Err(TranslateError::InvalidResponse {
                    provider: kind.id(),
                    detail: "phản hồi AI trống sau khi lọc suy luận".into(),
                });
            }
            Ok((cleaned, None))
        }
        TranslateProviderKind::AiGemini => {
            let parts = value
                .get("candidates")
                .and_then(|c| c.get(0))
                .and_then(|c| c.get("content"))
                .and_then(|c| c.get("parts"))
                .and_then(Value::as_array)
                .ok_or_else(|| TranslateError::InvalidResponse {
                    provider: kind.id(),
                    detail: "thiếu candidates[0].content.parts".into(),
                })?;
            let mut combined = String::new();
            for part in parts {
                if let Some(t) = part.get("text").and_then(Value::as_str) {
                    combined.push_str(t);
                }
            }
            let cleaned = strip_think_blocks(&combined);
            if cleaned.is_empty() {
                return Err(TranslateError::InvalidResponse {
                    provider: kind.id(),
                    detail: "phản hồi AI trống".into(),
                });
            }
            Ok((cleaned, None))
        }
        TranslateProviderKind::AiClaude => {
            let blocks = value
                .get("content")
                .and_then(Value::as_array)
                .ok_or_else(|| TranslateError::InvalidResponse {
                    provider: kind.id(),
                    detail: "thiếu mảng content".into(),
                })?;
            let mut combined = String::new();
            for block in blocks {
                if block.get("type").and_then(Value::as_str) == Some("text")
                    && let Some(t) = block.get("text").and_then(Value::as_str)
                {
                    combined.push_str(t);
                }
            }
            let cleaned = strip_think_blocks(&combined);
            if cleaned.is_empty() {
                return Err(TranslateError::InvalidResponse {
                    provider: kind.id(),
                    detail: "phản hồi AI trống".into(),
                });
            }
            Ok((cleaned, None))
        }
    }
}
