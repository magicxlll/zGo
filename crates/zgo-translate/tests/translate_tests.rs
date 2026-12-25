use std::{
    collections::HashMap,
    fs,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde_json::json;
use zgo_translate::{
    ApiKeyLookup, ErrorFixRule, GlossaryEntry, HttpRequest, HttpResponse, HttpTransport, LANGUAGES,
    PreparedPlan, PreprocessConfig, ProviderConfig, TonePreset, TranslateConfig, TranslateEngine,
    TranslateError, TranslateProviderKind, TranslationRequest, apply_error_fixes, base64_encode,
    find_language, format_http_gmt_date, hmac_sha256, parse_response, prepare_request,
    preprocess_text, protect_terms, provider_lang_code, providers::strip_think_blocks,
    restore_terms, translate_shared, url_encode, validate_endpoint_url,
};

/// Answers per provider host after an optional delay, recording every request.
struct MockTransport {
    routes: Vec<(&'static str, u64, Result<HttpResponse, TranslateError>)>,
    calls: Mutex<Vec<HttpRequest>>,
}

const GTX: &str = "translate.googleapis.com";
const MICROSOFT: &str = "microsofttranslator.com";

impl MockTransport {
    fn new(routes: Vec<(&'static str, u64, Result<HttpResponse, TranslateError>)>) -> Arc<Self> {
        Arc::new(Self {
            routes,
            calls: Mutex::new(Vec::new()),
        })
    }

    fn calls_to(&self, host: &str) -> usize {
        let calls = self.calls.lock().unwrap();
        calls.iter().filter(|c| c.url.contains(host)).count()
    }
}

impl HttpTransport for MockTransport {
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, TranslateError> {
        self.calls.lock().unwrap().push(request.clone());
        for (host, delay_ms, reply) in &self.routes {
            if request.url.contains(host) {
                std::thread::sleep(Duration::from_millis(*delay_ms));
                return match reply {
                    Ok(resp) => Ok(resp.clone()),
                    Err(err) => Err(TranslateError::Transport(err.to_string())),
                };
            }
        }
        Err(TranslateError::Transport("no route".into()))
    }
}

fn gtx_reply(text: &str) -> Result<HttpResponse, TranslateError> {
    Ok(HttpResponse {
        status: 200,
        body: json!([[[text, "src"]], null, "en"]).to_string(),
    })
}

fn ms_reply(text: &str) -> Result<HttpResponse, TranslateError> {
    Ok(HttpResponse {
        status: 200,
        body: json!([{ "translations": [{ "text": text }] }]).to_string(),
    })
}

fn request(text: &str) -> TranslationRequest {
    TranslationRequest {
        text: text.into(),
        source_lang: None,
        target_lang: None,
        origin: "manual".into(),
    }
}

struct MockKeys(HashMap<TranslateProviderKind, String>);

impl ApiKeyLookup for MockKeys {
    fn api_key(&self, kind: TranslateProviderKind) -> Option<String> {
        self.0.get(&kind).cloned()
    }
}

#[test]
fn language_catalog_and_provider_mapping() {
    assert_eq!(LANGUAGES.len(), 24);
    assert_eq!(find_language("zh-CN").map(|l| l.code), Some("zh"));
    assert_eq!(find_language("zh-Hant").map(|l| l.code), Some("cht"));
    assert_eq!(
        provider_lang_code(TranslateProviderKind::FreeGoogleGtx, "zh"),
        "zh-CN"
    );
    assert_eq!(
        provider_lang_code(TranslateProviderKind::FreeGoogleGtx, "cht"),
        "zh-TW"
    );
    assert_eq!(
        provider_lang_code(TranslateProviderKind::FreeMicrosoft, "zh"),
        "zh-Hans"
    );
    assert_eq!(
        provider_lang_code(TranslateProviderKind::FreeMicrosoft, "auto"),
        "auto-detect"
    );
    assert_eq!(
        provider_lang_code(TranslateProviderKind::AiOpenAiCompat, "vi"),
        "Vietnamese"
    );
}

#[test]
fn preprocess_skip_punctuation_and_tags() {
    let cfg = PreprocessConfig::default();
    assert_eq!(preprocess_text("   ... !? —  ", &cfg), None);
    assert_eq!(
        preprocess_text("<b>Hello</b> {color=red}world{/color}", &cfg).as_deref(),
        Some("Hello world")
    );
    assert_eq!(
        preprocess_text("Xin   \t chào\r\nthế giới", &cfg).as_deref(),
        Some("Xin chào\nthế giới")
    );
    // Math/code comparisons stay intact.
    assert_eq!(
        preprocess_text("x < 10 and y > 2", &cfg).as_deref(),
        Some("x < 10 and y > 2")
    );
}

#[test]
fn preprocess_dedup_chars_and_phrases() {
    let cfg = PreprocessConfig {
        dedup_repeated_chars: true,
        dedup_repeated_phrases: true,
        ..PreprocessConfig::default()
    };
    assert_eq!(preprocess_text("HHeelloo", &cfg).as_deref(), Some("Helo"));
    assert_eq!(preprocess_text("abcabcabc", &cfg).as_deref(), Some("abc"));
}

#[test]
fn glossary_placeholder_masking_and_case_insensitive_restore() {
    let glossary = vec![
        GlossaryEntry {
            src: "Rust Programming".into(),
            dst: "Lập trình Rust".into(),
            info: String::new(),
            case_sensitive: false,
            whole_word: true,
        },
        GlossaryEntry {
            src: "zGo".into(),
            dst: "zGo IME".into(),
            info: String::new(),
            case_sensitive: true,
            whole_word: true,
        },
    ];
    let (masked, placeholders, matched) =
        protect_terms("Use rust programming inside zGo today.", &glossary);
    assert_eq!(placeholders.len(), 2);
    assert_eq!(matched.len(), 2);
    assert!(masked.contains("ZXBZ") && masked.contains("ZXCZ"));

    // Simulate translator lowercasing placeholder tokens.
    let simulated_translation = format!("Dùng {} trong {} hôm nay.", "zxbz", "zxcz");
    let restored = restore_terms(&simulated_translation, &placeholders);
    assert_eq!(restored, "Dùng Lập trình Rust trong zGo IME hôm nay.");
}

#[test]
fn error_fix_rules_apply_in_order() {
    let rules = vec![
        ErrorFixRule {
            find: "cơ sở dữ liẹu".into(),
            replace: "cơ sở dữ liệu".into(),
            case_sensitive: false,
        },
        ErrorFixRule {
            find: "zgo".into(),
            replace: "zGo".into(),
            case_sensitive: false,
        },
    ];
    assert_eq!(
        apply_error_fixes("dùng zgo với Cơ sở dữ liẹu", &rules),
        "dùng zGo với cơ sở dữ liệu"
    );
}

#[test]
fn hmac_sha256_rfc4231_test_vector_2() {
    let key = b"Jefe";
    let data = b"what do ya want for nothing?";
    let mac = hmac_sha256(key, data);
    let hex: String = mac.iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(
        hex,
        "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
    );
}

#[test]
fn base64_url_encode_and_gmt_date() {
    assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
    assert_eq!(base64_encode(b"f"), "Zg==");
    assert_eq!(url_encode("a b/c?đ"), "a%20b%2Fc%3F%C4%91");
    assert_eq!(
        format_http_gmt_date(1_445_412_480),
        "Wed, 21 Oct 2015 07:28:00 GMT"
    );
}

#[test]
fn url_validation_enforces_https_except_localhost() {
    assert!(validate_endpoint_url("https://api.openai.com/v1/chat/completions").is_ok());
    assert!(validate_endpoint_url("http://localhost:11434/v1/chat/completions").is_ok());
    assert!(validate_endpoint_url("http://127.0.0.1:1234/v1/chat/completions").is_ok());
    assert!(validate_endpoint_url("http://[::1]:8080/v1/chat/completions").is_ok());
    assert!(validate_endpoint_url("http://evil.example.com/api").is_err());
    assert!(validate_endpoint_url("file:///etc/passwd").is_err());
}

#[test]
fn parse_free_google_gtx_response() {
    let resp = HttpResponse {
        status: 200,
        body: json!([
            [
                ["Xin chào ", "Hello ", null, null, 1],
                ["thế giới", "world"]
            ],
            null,
            "en"
        ])
        .to_string(),
    };
    let (text, detected) =
        parse_response(TranslateProviderKind::FreeGoogleGtx, &resp).expect("gtx parse");
    assert_eq!(text, "Xin chào thế giới");
    assert_eq!(detected.as_deref(), Some("en"));
}

#[test]
fn parse_free_microsoft_response_and_signature_header() {
    let p = ProviderConfig {
        kind: TranslateProviderKind::FreeMicrosoft,
        enabled: true,
        priority: 1,
        endpoint: String::new(),
        model: String::new(),
    };
    let req = prepare_request(
        &p,
        "Hello",
        "auto",
        "vi",
        TonePreset::Natural,
        &[],
        &[],
        None,
        1_700_000_000,
        42,
    )
    .expect("ms request");
    assert!(
        req.headers
            .iter()
            .any(|(k, v)| k == "X-MT-Signature" && v.starts_with("MSTranslatorAndroidApp::"))
    );

    let resp = HttpResponse {
        status: 200,
        body: json!([{
            "detectedLanguage": { "language": "en" },
            "translations": [{ "text": "Xin chào" }]
        }])
        .to_string(),
    };
    let (text, detected) =
        parse_response(TranslateProviderKind::FreeMicrosoft, &resp).expect("ms parse");
    assert_eq!(text, "Xin chào");
    assert_eq!(detected.as_deref(), Some("en"));
}

#[test]
fn parse_free_google_web_html_unescape() {
    let resp = HttpResponse {
        status: 200,
        body: json!([["Tom &amp; Jerry", "It&#39;s fine"]]).to_string(),
    };
    let (text, _) =
        parse_response(TranslateProviderKind::FreeGoogleWeb, &resp).expect("google web parse");
    assert_eq!(text, "Tom & Jerry\nIt's fine");
}

#[test]
fn parse_ai_openai_gemini_claude_and_strip_think() {
    assert_eq!(
        strip_think_blocks("<think>internal reasoning</think>\nXin chào"),
        "Xin chào"
    );
    assert_eq!(
        strip_think_blocks("partial thought</think>\nChào bạn"),
        "Chào bạn"
    );

    let oai = HttpResponse {
        status: 200,
        body: json!({
            "choices": [{
                "message": { "content": "<think>plan</think>Bản dịch chuẩn" }
            }]
        })
        .to_string(),
    };
    assert_eq!(
        parse_response(TranslateProviderKind::AiOpenAiCompat, &oai)
            .expect("openai")
            .0,
        "Bản dịch chuẩn"
    );

    let gem = HttpResponse {
        status: 200,
        body: json!({
            "candidates": [{
                "content": { "parts": [{ "text": "Xin " }, { "text": "chào Gemini" }] }
            }]
        })
        .to_string(),
    };
    assert_eq!(
        parse_response(TranslateProviderKind::AiGemini, &gem)
            .expect("gemini")
            .0,
        "Xin chào Gemini"
    );

    let claude = HttpResponse {
        status: 200,
        body: json!({
            "content": [{ "type": "text", "text": "Xin chào Claude" }]
        })
        .to_string(),
    };
    assert_eq!(
        parse_response(TranslateProviderKind::AiClaude, &claude)
            .expect("claude")
            .0,
        "Xin chào Claude"
    );
}

#[test]
fn engine_fallback_cache_and_history_ring_buffer() {
    let engine = Mutex::new(TranslateEngine::new());
    let mut cfg = TranslateConfig::default();
    let transport = MockTransport::new(vec![
        (GTX, 0, Err(TranslateError::Transport("timeout".into()))),
        (MICROSOFT, 0, ms_reply("Xin chào")),
    ]);
    let run = |cfg: &TranslateConfig| {
        translate_shared(
            &engine,
            &request("Hello"),
            cfg,
            None,
            &transport,
            Duration::from_secs(5),
        )
        .unwrap()
    };

    let first = run(&cfg);
    assert_eq!(first.translated_text, "Xin chào");
    assert_eq!(first.provider_id, "free_microsoft");
    assert!(!first.from_cache);
    assert!(run(&cfg).from_cache);
    assert_eq!(transport.calls_to(GTX), 1);
    assert_eq!(engine.lock().unwrap().history().len(), 1);

    // Changing the glossary must not return the stale cached text.
    cfg.glossary.push(GlossaryEntry {
        src: "Hello".into(),
        dst: "Chào".into(),
        ..GlossaryEntry::default()
    });
    assert!(!run(&cfg).from_cache);

    // Two failures in a row put the provider at the back of the queue.
    assert_eq!(transport.calls_to(GTX), 2);
    cfg.glossary.clear();
    cfg.error_fixes.push(ErrorFixRule::default());
    assert_eq!(run(&cfg).provider_id, "free_microsoft");
    assert_eq!(transport.calls_to(GTX), 2);
}

#[test]
fn slow_provider_is_hedged_and_the_engine_stays_unlocked() {
    let engine = Arc::new(Mutex::new(TranslateEngine::new()));
    let transport = MockTransport::new(vec![
        (GTX, 1_500, gtx_reply("chậm")),
        (MICROSOFT, 100, ms_reply("nhanh")),
    ]);
    let worker = {
        let (engine, transport) = (Arc::clone(&engine), Arc::clone(&transport));
        std::thread::spawn(move || {
            let started = Instant::now();
            let out = translate_shared(
                &engine,
                &request("Hello"),
                &TranslateConfig::default(),
                None,
                &transport,
                Duration::from_millis(100),
            );
            (out.unwrap(), started.elapsed())
        })
    };
    std::thread::sleep(Duration::from_millis(50));
    assert!(engine.try_lock().is_ok(), "lock held during network I/O");
    let (out, elapsed) = worker.join().unwrap();
    assert_eq!(out.translated_text, "nhanh");
    assert!(elapsed < Duration::from_millis(1_200), "{elapsed:?}");
}

#[test]
fn paid_provider_is_called_only_after_every_free_one_failed() {
    const AI: &str = "127.0.0.1:11434";
    let mut cfg = TranslateConfig::default();
    for p in &mut cfg.providers {
        p.enabled = !p.kind.is_ai() || p.kind == TranslateProviderKind::AiOpenAiCompat;
        if p.kind == TranslateProviderKind::AiOpenAiCompat {
            p.endpoint = format!("http://{AI}/v1/chat/completions");
        }
    }
    let run = |transport: &Arc<MockTransport>| {
        translate_shared(
            &Mutex::new(TranslateEngine::new()),
            &request("Hello"),
            &cfg,
            None,
            transport,
            Duration::from_millis(10),
        )
        .unwrap()
    };
    let ai_reply = || {
        Ok(HttpResponse {
            status: 200,
            body: r#"{"choices":[{"message":{"content":"Chào AI"}}]}"#.into(),
        })
    };

    // Free providers are slow but healthy: hedging must not reach the paid one.
    let slow = MockTransport::new(vec![
        (GTX, 200, gtx_reply("Xin chào")),
        (AI, 0, ai_reply()),
        ("", 300, Err(TranslateError::Transport("down".into()))),
    ]);
    assert_eq!(run(&slow).translated_text, "Xin chào");
    assert_eq!(slow.calls_to(AI), 0);

    let down = MockTransport::new(vec![(AI, 0, ai_reply())]);
    assert_eq!(run(&down).translated_text, "Chào AI");
}

#[test]
fn vietnamese_input_flips_direction_and_long_text_is_chunked_in_post_bodies() {
    let mut engine = TranslateEngine::new();
    let cfg = TranslateConfig::default();
    let plan = |engine: &mut TranslateEngine, text: &str| match engine
        .prepare_plan(&request(text), &cfg, None)
        .unwrap()
    {
        PreparedPlan::Requests { meta, candidates } => (meta, candidates),
        other => panic!("{other:?}"),
    };
    let (meta, _) = plan(&mut engine, "Hôm nay trời đẹp quá");
    assert_eq!(meta.target_lang, "en");
    let (meta, _) = plan(
        &mut engine,
        "Mr. Nguyễn joined the company in Hanoi last year",
    );
    assert_eq!(meta.target_lang, "vi");

    let long = "This sentence is repeated many times. ".repeat(300);
    let (meta, candidates) = plan(&mut engine, &long);
    let gtx = &candidates[0];
    assert_eq!(gtx.requests.len(), 3);
    assert!(gtx.requests.iter().all(|r| r.url.len() < 200));
    let replies: Vec<HttpResponse> = ["một.", "hai.", "ba."]
        .iter()
        .map(|t| gtx_reply(t).unwrap())
        .collect();
    let out = engine
        .commit_responses(&cfg, &meta, gtx, &replies, 5)
        .unwrap();
    assert_eq!(out.translated_text, "một. hai. ba.");
    assert!(
        engine
            .commit_responses(&cfg, &meta, gtx, &replies[..2], 5)
            .is_err()
    );
}

#[test]
fn preprocess_keeps_code_and_paragraphs() {
    let cfg = PreprocessConfig::default();
    for text in [
        "let v: Vec<String> = HashMap<u8, Vec<T>>::new();",
        r#"{"name": "zgo", "size": {"w": 1}}"#,
        "fn main() { println!(\"{x:?}\"); }",
        "Đoạn một.\n\nĐoạn hai.",
    ] {
        assert_eq!(preprocess_text(text, &cfg).as_deref(), Some(text));
    }
    assert_eq!(
        preprocess_text("{\\an8}<i>Hi</i><br/> {漢字:かんじ}\n\n\n\nBye\n\n", &cfg).as_deref(),
        Some("Hi 漢字\n\nBye")
    );
}

#[test]
fn engine_ai_provider_requires_key_for_remote_but_not_localhost() {
    let mut cfg = TranslateConfig::default();
    for p in &mut cfg.providers {
        p.enabled = p.kind == TranslateProviderKind::AiOpenAiCompat;
        if p.kind == TranslateProviderKind::AiOpenAiCompat {
            p.endpoint = "https://api.openai.com/v1/chat/completions".into();
        }
    }
    let mut engine = TranslateEngine::new();
    let req = TranslationRequest {
        text: "Hello".into(),
        source_lang: Some("en".into()),
        target_lang: Some("vi".into()),
        origin: "manual".into(),
    };
    assert!(engine.prepare_plan(&req, &cfg, None).is_err());

    let mut map = HashMap::new();
    map.insert(TranslateProviderKind::AiOpenAiCompat, "test-key".into());
    let keys = MockKeys(map);
    assert!(engine.prepare_plan(&req, &cfg, Some(&keys)).is_ok());

    if let Some(p) = cfg
        .providers
        .iter_mut()
        .find(|p| p.kind == TranslateProviderKind::AiOpenAiCompat)
    {
        p.endpoint = "http://127.0.0.1:11434/v1/chat/completions".into();
    }
    assert!(engine.prepare_plan(&req, &cfg, None).is_ok());
}

#[test]
fn translate_config_atomic_save_and_patch() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let path = std::env::temp_dir().join(format!("zgo-translate-test-{nonce}.json"));

    let mut cfg = TranslateConfig::default();
    assert_eq!(cfg.hotkey_selection, "ctrl_shift_d");
    assert_eq!(cfg.hotkey_ocr, "ctrl_shift_o");
    assert_eq!(cfg.hotkey_quick_panel, "ctrl_shift_q");
    cfg.apply_patch(&json!({
        "auto_clipboard": true,
        "overlay_auto_hide_sec": 99,
        "context_window": 12,
        "hotkey_selection": "ctrl_alt_d",
        "hotkey_ocr": "invalid_hotkey",
        "hotkey_quick_panel": "ctrl_shift_t",
        "preprocess": { "dedup_repeated_chars": true }
    }))
    .expect("patch");
    assert!(cfg.auto_clipboard);
    assert_eq!(cfg.overlay_auto_hide_sec, 30);
    assert_eq!(cfg.context_window, 6);
    assert_eq!(cfg.hotkey_selection, "ctrl_alt_d");
    assert_eq!(cfg.hotkey_ocr, "ctrl_shift_o");
    assert_eq!(cfg.hotkey_quick_panel, "ctrl_shift_t");
    assert!(cfg.preprocess.dedup_repeated_chars);
    assert!(cfg.preprocess.skip_only_punctuation);

    cfg.save_to(&path).expect("save");
    let loaded = TranslateConfig::load_from(&path).expect("load");
    assert_eq!(loaded, cfg);
    let _ = fs::remove_file(&path);
}
