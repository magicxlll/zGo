use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use zgo_translate::{
    GlossaryEntry, HybridTranslationEngine, ProviderConfig, ProviderKind, StaticKeyLookup,
    TonePreset, TranslationError, TranslationRequest,
};

#[derive(Default)]
struct MockState {
    calls: AtomicUsize,
    captured_requests: Mutex<Vec<String>>,
    force_status_for_path: Mutex<Vec<(&'static str, u16)>>,
}

async fn spawn_mock_server(state: Arc<MockState>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let st = Arc::clone(&state);
            tokio::spawn(async move {
                let mut buf = Vec::with_capacity(4096);
                let mut tmp = [0u8; 2048];
                let header_end;
                loop {
                    let n = socket.read(&mut tmp).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        header_end = pos + 4;
                        break;
                    }
                }
                let headers_str = String::from_utf8_lossy(&buf[..header_end]).to_string();
                let content_len = headers_str
                    .lines()
                    .find_map(|line| {
                        let lower = line.to_ascii_lowercase();
                        lower
                            .strip_prefix("content-length:")
                            .and_then(|v| v.trim().parse::<usize>().ok())
                    })
                    .unwrap_or(0);
                while buf.len() < header_end + content_len {
                    let n = socket.read(&mut tmp).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                }

                let full_req = String::from_utf8_lossy(&buf).to_string();
                let first_line = full_req.lines().next().unwrap_or("");
                st.calls.fetch_add(1, Ordering::SeqCst);
                st.captured_requests.lock().unwrap().push(full_req.clone());

                let forced_status = {
                    let rules = st.force_status_for_path.lock().unwrap();
                    rules
                        .iter()
                        .find(|(prefix, _)| first_line.contains(prefix))
                        .map(|(_, code)| *code)
                };

                let (status_line, json_body) = match forced_status {
                    Some(429) => (
                        "429 Too Many Requests",
                        r#"{"error":"rate_limited"}"#.to_string(),
                    ),
                    Some(code) => ("500 Internal Server Error", format!(r#"{{"code":{code}}}"#)),
                    None if first_line.starts_with("GET /translate_a/single") => (
                        "200 OK",
                        r#"[[["xin chào","hello",null,null,1]],null,"en"]"#.to_string(),
                    ),
                    None if first_line.contains("/api/imt") => (
                        "200 OK",
                        r#"{"header":{"ret_code":"succ"},"auto_translation":["Chào bạn"]}"#
                            .to_string(),
                    ),
                    None if first_line.contains("/crx/translate/v1") => (
                        "200 OK",
                        r#"{"code":0,"translation":"Xin chào thế giới","detected_language":"en"}"#
                            .to_string(),
                    ),
                    None if first_line.contains("/groq/chat/completions") => (
                        "200 OK",
                        r#"{"choices":[{"message":{"content":"Xin chào Groq"}}]}"#.to_string(),
                    ),
                    None if first_line.contains("/openai/chat/completions") => (
                        "200 OK",
                        r#"{"choices":[{"message":{"content":"Xin chào OpenAI"}}]}"#.to_string(),
                    ),
                    None if first_line.contains(":generateContent") => (
                        "200 OK",
                        r#"{"candidates":[{"content":{"parts":[{"text":"Xin chào Gemini"}]}}]}"#
                            .to_string(),
                    ),
                    _ => ("404 Not Found", r#"{"error":"unknown route"}"#.to_string()),
                };

                let response = format!(
                    "HTTP/1.1 {status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json_body}",
                    json_body.len()
                );
                let _ = socket.write_all(response.as_bytes()).await;
            });
        }
    });

    format!("http://{addr}")
}

fn cfg_for(
    kind: ProviderKind,
    priority: u32,
    base_url: Option<String>,
    model: Option<&str>,
) -> ProviderConfig {
    ProviderConfig {
        kind,
        enabled: true,
        priority,
        base_url,
        model: model.map(ToString::to_string),
    }
}

#[tokio::test]
async fn all_three_free_and_three_byok_providers_succeed() {
    let state = Arc::new(MockState::default());
    let base = spawn_mock_server(Arc::clone(&state)).await;

    let keys = StaticKeyLookup::new();
    keys.set_key(ProviderKind::ByokGroq, "gsk-secret");
    keys.set_key(ProviderKind::ByokOpenAi, "sk-openai-secret");
    keys.set_key(ProviderKind::ByokGemini, "AIzaGeminiSecretHeaderOnly");

    let cases = [
        (
            ProviderKind::GoogleFree,
            format!("{base}/translate_a/single"),
            "xin chào",
        ),
        (
            ProviderKind::TencentTransmart,
            format!("{base}/api/imt"),
            "chào bạn",
        ),
        (
            ProviderKind::VolcanoEngine,
            format!("{base}/crx/translate/v1"),
            "xin chào thế giới",
        ),
        (
            ProviderKind::ByokGroq,
            format!("{base}/groq/chat/completions"),
            "xin chào groq",
        ),
        (
            ProviderKind::ByokOpenAi,
            format!("{base}/openai/chat/completions"),
            "xin chào openai",
        ),
        (ProviderKind::ByokGemini, base.clone(), "xin chào gemini"),
    ];

    for (kind, url, expected) in cases {
        let engine = HybridTranslationEngine::new(vec![cfg_for(kind, 0, Some(url), None)]);
        let req = TranslationRequest::simple("hello", "en", "vi");
        let res = engine
            .translate(&req, Some(&keys))
            .await
            .expect("translate ok");
        assert_eq!(res.translated_text, expected);
        assert_eq!(res.provider_id, kind.id());
        assert!(!res.from_cache);
    }

    // Verify Gemini sent API key ONLY via `x-goog-api-key` header and never in URL query string
    let captured = state.captured_requests.lock().unwrap();
    let gemini_req = captured
        .iter()
        .find(|r| r.contains(":generateContent"))
        .expect("gemini request captured");
    let first_line = gemini_req.lines().next().unwrap();
    assert!(!first_line.contains("AIzaGeminiSecretHeaderOnly"));
    assert!(!first_line.contains("?key="));
    assert!(gemini_req
        .to_ascii_lowercase()
        .contains("x-goog-api-key: aizageminisecretheaderonly"));
}

#[tokio::test]
async fn rate_limit_429_and_missing_key_fallback_and_lru_cache() {
    let state = Arc::new(MockState::default());
    state
        .force_status_for_path
        .lock()
        .unwrap()
        .push(("/groq/chat/completions", 429));
    let base = spawn_mock_server(Arc::clone(&state)).await;

    let keys = StaticKeyLookup::new();
    keys.set_key(ProviderKind::ByokGroq, "gsk-rate-limited");
    // Gemini intentionally has NO key -> MissingApiKey falls through cleanly to GoogleFree

    let configs = vec![
        cfg_for(
            ProviderKind::ByokGroq,
            0,
            Some(format!("{base}/groq/chat/completions")),
            None,
        ),
        cfg_for(ProviderKind::ByokGemini, 1, Some(base.clone()), None),
        cfg_for(
            ProviderKind::GoogleFree,
            2,
            Some(format!("{base}/translate_a/single")),
            None,
        ),
    ];

    let engine = HybridTranslationEngine::new(configs);
    let req = TranslationRequest::simple("HELLO", "en", "vi");

    let first = engine
        .translate(&req, Some(&keys))
        .await
        .expect("fallback ok");
    assert_eq!(first.provider_id, ProviderKind::GoogleFree.id());
    assert_eq!(first.translated_text, "XIN CHÀO");
    assert!(!first.from_cache);

    let calls_after_first = state.calls.load(Ordering::SeqCst);
    // Groq (1 call -> 429), OpenAI skipped before HTTP (missing key), GoogleFree (1 call -> 200)
    assert_eq!(calls_after_first, 2);

    // Identical second call MUST hit 256-entry LRU cache without hitting network
    let second = engine
        .translate(&req, Some(&keys))
        .await
        .expect("cache hit ok");
    assert!(second.from_cache);
    assert_eq!(second.translated_text, "XIN CHÀO");
    assert_eq!(state.calls.load(Ordering::SeqCst), calls_after_first);
}

#[tokio::test]
async fn tone_preset_and_glossary_included_and_empty_text_rejected() {
    let state = Arc::new(MockState::default());
    let base = spawn_mock_server(Arc::clone(&state)).await;

    let engine = HybridTranslationEngine::new(vec![cfg_for(
        ProviderKind::ByokOpenAi,
        0,
        Some(format!("{base}/openai/chat/completions")),
        Some("qwen2.5:14b"),
    )]);

    // Empty text rejection
    let empty = TranslationRequest::simple("   ", "en", "vi");
    assert!(matches!(
        engine.translate(&empty, None).await,
        Err(TranslationError::EmptyText)
    ));

    // Localhost OpenAI-Compatible endpoint (Ollama/LM Studio) works cleanly WITHOUT API key
    let req = TranslationRequest {
        text: "Commit composition".to_string(),
        source_lang: "en".to_string(),
        target_lang: "vi".to_string(),
        tone: TonePreset::TechnicalIt,
        glossary: vec![GlossaryEntry {
            source_term: "composition".to_string(),
            target_term: "tổ hợp phím".to_string(),
        }],
        preserve_case: false,
    };
    let res = engine
        .translate(&req, None)
        .await
        .expect("local ollama-style ok");
    assert_eq!(res.translated_text, "Xin chào OpenAI");

    let req_raw = state
        .captured_requests
        .lock()
        .unwrap()
        .last()
        .unwrap()
        .clone();
    assert!(req_raw.contains("tổ hợp phím"));
    assert!(req_raw.contains("qwen2.5:14b"));
}
