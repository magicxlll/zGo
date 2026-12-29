//! Multimodal HTTP request builders for AI extraction (Gemini, Claude, OpenAI-compat, Local VLM).
//!
//! Enforces `PrivacyMode` fail-closed before constructing any outbound request payload.

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    chunker::OpenTableState,
    privacy::{PrivacyMode, TransportTarget, assert_transport_allowed, is_loopback_url},
    schema::ExtractionSchema,
};

pub const DEFAULT_CONNECT_TIMEOUT_MS: u32 = 15_000;
pub const DEFAULT_RECEIVE_TIMEOUT_MS: u32 = 180_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderConfig {
    /// `"ai_gemini" | "ai_claude" | "ai_openai_compat" | "local_vlm"`
    pub provider_id: String,
    pub endpoint: String,
    pub model: String,
    #[serde(default)]
    pub api_key: String,
    #[serde(default = "default_max_tokens")]
    pub max_tokens: u32,
}

fn default_max_tokens() -> u32 {
    8192
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaAttachment {
    /// `"application/pdf" | "image/png" | "image/jpeg" | "image/webp"`
    pub mime_type: String,
    pub data_base64: String,
}

impl MediaAttachment {
    pub fn from_bytes(mime_type: &str, bytes: &[u8]) -> Self {
        Self {
            mime_type: mime_type.to_string(),
            data_base64: BASE64.encode(bytes),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OcrHttpRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
    pub connect_timeout_ms: u32,
    pub receive_timeout_ms: u32,
    pub provider_id: String,
}

fn build_extract_system_prompt(
    schema: &ExtractionSchema,
    carry_over: Option<&OpenTableState>,
) -> String {
    let mut s = format!(
        "Bạn là bộ trích xuất dữ liệu tài liệu chính xác tuyệt đối. Trả về JSON khớp đúng schema cho '{}'. \
         Giữ nguyên dấu tiếng Việt. Với mỗi bản ghi, điền _page (số trang), _confidence (0.0..1.0), và \
         _evidence (trích dẫn nguyên văn ngắn). Không bịa dữ liệu; nếu mờ/không đọc được để null và hạ _confidence.",
        schema.name
    );
    if let Some(co) = carry_over
        && (!co.headers.is_empty() || !co.tail_rows.is_empty())
    {
        s.push_str(&format!(
            "\nNGỮ CẢNH BẢNG NỐI TIẾP TỪ TRANG TRƯỚC: headers={:?}; tail_rows={:?}. \
             Nếu trang đầu tiếp nối bảng trên, dùng lại headers này và KHÔNG lặp lại tail_rows.",
            co.headers, co.tail_rows
        ));
    }
    s
}

/// Builds a schema-compiler request so a Vietnamese prompt becomes a strict `ExtractionSchema`.
pub fn plan_schema_request(
    privacy_mode: PrivacyMode,
    user_prompt: &str,
    provider: &ProviderConfig,
) -> Result<OcrHttpRequest, String> {
    let endpoint = resolve_endpoint(provider);
    assert_transport_allowed(privacy_mode, TransportTarget::HttpUrl(&endpoint))
        .map_err(|e| e.to_string())?;

    let is_local = is_loopback_url(&endpoint);
    if !is_local && provider.api_key.trim().is_empty() {
        return Err("Thiếu khóa API cho nhà cung cấp đã chọn.".into());
    }

    let prompt = format!(
        "Chuyển yêu cầu tiếng Việt sau thành JSON ExtractionSchema gồm \
         {{\"id\":\"custom\",\"name\":\"...\",\"summary_fields\":[{{\"key\":\"snake_case\",\"label\":\"Ten_Cot\",\"field_type\":\"text|number|currency|date|percent|bool\",\"required\":true,\"description\":\"\"}}],\"line_items\":null hoặc mảng field nếu có quan hệ 1-nhiều}}.\nYêu cầu: {user_prompt}"
    );
    let schema_meta = json!({
        "type": "object",
        "properties": {
            "id": { "type": "string" },
            "name": { "type": "string" },
            "summary_fields": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "key": { "type": "string" },
                        "label": { "type": "string" },
                        "field_type": { "type": "string" },
                        "required": { "type": "boolean" },
                        "description": { "type": "string" }
                    },
                    "required": ["key", "label", "field_type"]
                }
            },
            "line_items": { "type": ["array", "null"] }
        },
        "required": ["id", "name", "summary_fields"]
    });
    build_multimodal_request(
        provider,
        &endpoint,
        "Chỉ trả về JSON hợp lệ.",
        &prompt,
        &[],
        &schema_meta,
    )
}

/// Builds a multimodal extraction request with PDF/PNG attachments and strict JSON Schema.
pub fn plan_extract_request(
    privacy_mode: PrivacyMode,
    user_prompt: &str,
    schema: &ExtractionSchema,
    attachments: &[MediaAttachment],
    carry_over: Option<&OpenTableState>,
    provider: &ProviderConfig,
) -> Result<OcrHttpRequest, String> {
    let endpoint = resolve_endpoint(provider);
    assert_transport_allowed(privacy_mode, TransportTarget::HttpUrl(&endpoint))
        .map_err(|e| e.to_string())?;

    let is_local = is_loopback_url(&endpoint);
    if !is_local && provider.api_key.trim().is_empty() {
        return Err("Thiếu khóa API cho nhà cung cấp đã chọn.".into());
    }

    let sys = build_extract_system_prompt(schema, carry_over);
    let json_schema = schema.to_json_schema();
    build_multimodal_request(
        provider,
        &endpoint,
        &sys,
        user_prompt,
        attachments,
        &json_schema,
    )
}

fn resolve_endpoint(provider: &ProviderConfig) -> String {
    let ep = provider.endpoint.trim();
    if !ep.is_empty() {
        return ep.to_string();
    }
    match provider.provider_id.as_str() {
        "ai_gemini" => {
            let model = if provider.model.trim().is_empty() {
                "gemini-2.5-flash"
            } else {
                provider.model.trim()
            };
            format!(
                "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent"
            )
        }
        "ai_claude" => "https://api.anthropic.com/v1/messages".to_string(),
        _ => "https://api.openai.com/v1/chat/completions".to_string(),
    }
}

fn build_multimodal_request(
    provider: &ProviderConfig,
    endpoint: &str,
    system_prompt: &str,
    user_prompt: &str,
    attachments: &[MediaAttachment],
    json_schema: &Value,
) -> Result<OcrHttpRequest, String> {
    let max_tokens = provider.max_tokens.clamp(2048, 32768);
    let model = provider.model.trim();
    let key = provider.api_key.trim();

    let (url, headers, body_val) = match provider.provider_id.as_str() {
        "ai_gemini" => {
            let mut parts = vec![json!({ "text": format!("{system_prompt}\n\n{user_prompt}") })];
            for att in attachments {
                parts.push(json!({
                    "inlineData": {
                        "mimeType": att.mime_type,
                        "data": att.data_base64
                    }
                }));
            }
            let body = json!({
                "contents": [{ "role": "user", "parts": parts }],
                "generationConfig": {
                    "temperature": 0.0,
                    "maxOutputTokens": max_tokens,
                    "responseMimeType": "application/json",
                    "responseJsonSchema": json_schema
                }
            });
            let mut hdrs = vec![("Content-Type".to_string(), "application/json".to_string())];
            if !key.is_empty() {
                hdrs.push(("x-goog-api-key".to_string(), key.to_string()));
            }
            (endpoint.to_string(), hdrs, body)
        }
        "ai_claude" => {
            let mut content = Vec::new();
            for att in attachments {
                if att.mime_type == "application/pdf" {
                    content.push(json!({
                        "type": "document",
                        "source": {
                            "type": "base64",
                            "media_type": "application/pdf",
                            "data": att.data_base64
                        }
                    }));
                } else {
                    content.push(json!({
                        "type": "image",
                        "source": {
                            "type": "base64",
                            "media_type": att.mime_type,
                            "data": att.data_base64
                        }
                    }));
                }
            }
            content.push(json!({ "type": "text", "text": user_prompt }));
            let body = json!({
                "model": if model.is_empty() { "claude-sonnet-4-20250514" } else { model },
                "max_tokens": max_tokens,
                "system": system_prompt,
                "messages": [{ "role": "user", "content": content }],
                "output_config": {
                    "format": {
                        "type": "json_schema",
                        "schema": json_schema
                    }
                }
            });
            let mut hdrs = vec![
                ("Content-Type".to_string(), "application/json".to_string()),
                ("anthropic-version".to_string(), "2023-06-01".to_string()),
            ];
            if !key.is_empty() {
                hdrs.push(("x-api-key".to_string(), key.to_string()));
            }
            (endpoint.to_string(), hdrs, body)
        }
        _ => {
            // OpenAI-compatible & Local VLM (Ollama / LM Studio / llama-server).
            let mut content = vec![json!({ "type": "text", "text": user_prompt })];
            for att in attachments {
                if att.mime_type == "application/pdf" {
                    content.push(json!({
                        "type": "file",
                        "file": {
                            "filename": "document.pdf",
                            "file_data": format!("data:application/pdf;base64,{}", att.data_base64)
                        }
                    }));
                } else {
                    content.push(json!({
                        "type": "image_url",
                        "image_url": {
                            "url": format!("data:{};base64,{}", att.mime_type, att.data_base64)
                        }
                    }));
                }
            }
            let body = json!({
                "model": if model.is_empty() { "gpt-4o-mini" } else { model },
                "temperature": 0.0,
                "max_tokens": max_tokens,
                "messages": [
                    { "role": "system", "content": system_prompt },
                    { "role": "user", "content": content }
                ],
                "response_format": {
                    "type": "json_schema",
                    "json_schema": {
                        "name": "zgo_extract",
                        "strict": false,
                        "schema": json_schema
                    }
                }
            });
            let mut hdrs = vec![("Content-Type".to_string(), "application/json".to_string())];
            if !key.is_empty() {
                hdrs.push(("Authorization".to_string(), format!("Bearer {key}")));
            }
            (endpoint.to_string(), hdrs, body)
        }
    };

    Ok(OcrHttpRequest {
        method: "POST".to_string(),
        url,
        headers,
        body: serde_json::to_string(&body_val).map_err(|e| e.to_string())?,
        connect_timeout_ms: DEFAULT_CONNECT_TIMEOUT_MS,
        receive_timeout_ms: DEFAULT_RECEIVE_TIMEOUT_MS,
        provider_id: provider.provider_id.clone(),
    })
}

/// Extracts the model's raw text output from Gemini / Claude / OpenAI / CLI envelopes.
pub fn unwrap_provider_text(raw_body: &str) -> String {
    let Ok(val) = serde_json::from_str::<Value>(raw_body) else {
        return raw_body.to_string();
    };
    // Gemini
    if let Some(txt) = val
        .pointer("/candidates/0/content/parts/0/text")
        .and_then(Value::as_str)
    {
        return txt.to_string();
    }
    // Claude Messages
    if let Some(arr) = val.get("content").and_then(Value::as_array) {
        let mut combined = String::new();
        for item in arr {
            if let Some(t) = item.get("text").and_then(Value::as_str) {
                combined.push_str(t);
            }
        }
        if !combined.is_empty() {
            return combined;
        }
    }
    // OpenAI chat completions
    if let Some(txt) = val
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)
    {
        return txt.to_string();
    }
    // CLI envelopes (`claude -p`, `gemini -p`)
    if let Some(res) = val.get("structured_output") {
        return res.to_string();
    }
    if let Some(txt) = val.get("result").and_then(Value::as_str) {
        return txt.to_string();
    }
    if let Some(txt) = val.get("response").and_then(Value::as_str) {
        return txt.to_string();
    }
    raw_body.to_string()
}
