use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use zgo_core::InputMethod;
use zgo_host::{
    base64_decode, base64_encode, compute_overlay_rect, resolve_context, ActiveWindowContext,
    CaptureBackend, DaemonEvent, HostConfig, HostDaemon, InMemoryShmPublisher, InMemoryTestCrypto,
    KeyVault, Rect, SmartSwitchMap, TextCapturePipeline, TextSource,
};
use zgo_translate::{ApiKeyLookup, ProviderConfig, ProviderKind};
use zgo_tsf::ipc::{AppRule, IpcCommand, PresentationMode, UiaControlKind};

struct MockCaptureBackend {
    uia_selection: Option<(String, Option<Rect>)>,
    uia_value: Option<(String, Option<Rect>)>,
    clipboard: Mutex<Option<String>>,
    seq: Mutex<u32>,
    caret: Option<Rect>,
    /// Queue of (seq_delta_after_poll, optional_copied_text)
    poll_events: Mutex<VecDeque<(u32, Option<String>)>>,
    paste_called: Mutex<Vec<(bool, String)>>,
}

impl MockCaptureBackend {
    fn with_clipboard_prev(prev: Option<&str>) -> Self {
        Self {
            uia_selection: None,
            uia_value: None,
            clipboard: Mutex::new(prev.map(ToString::to_string)),
            seq: Mutex::new(10),
            caret: Some(Rect {
                left: 100,
                top: 200,
                right: 110,
                bottom: 220,
            }),
            poll_events: Mutex::new(VecDeque::new()),
            paste_called: Mutex::new(Vec::new()),
        }
    }
}

impl CaptureBackend for MockCaptureBackend {
    fn try_uia_selected_text(&self) -> Option<(String, Option<Rect>)> {
        self.uia_selection.clone()
    }

    fn try_uia_value_text(&self) -> Option<(String, Option<Rect>)> {
        self.uia_value.clone()
    }

    fn clipboard_sequence_number(&self) -> u32 {
        *self.seq.lock().unwrap()
    }

    fn read_clipboard_text(&self) -> Option<String> {
        self.clipboard.lock().unwrap().clone()
    }

    fn write_clipboard_text(&self, text: &str) -> bool {
        *self.clipboard.lock().unwrap() = Some(text.to_string());
        *self.seq.lock().unwrap() += 1;
        true
    }

    fn clear_clipboard(&self) -> bool {
        *self.clipboard.lock().unwrap() = None;
        *self.seq.lock().unwrap() += 1;
        true
    }

    fn send_copy_shortcut(&self) -> bool {
        true
    }

    fn send_paste_shortcut(&self, select_all_first: bool) -> bool {
        let cur = self.clipboard.lock().unwrap().clone().unwrap_or_default();
        self.paste_called
            .lock()
            .unwrap()
            .push((select_all_first, cur));
        true
    }

    fn focused_caret_rect(&self) -> Option<Rect> {
        self.caret
    }

    fn sleep_ms(&self, _ms: u64) {
        if let Some((delta, txt)) = self.poll_events.lock().unwrap().pop_front() {
            if delta > 0 {
                *self.seq.lock().unwrap() += delta;
                if let Some(t) = txt {
                    *self.clipboard.lock().unwrap() = Some(t);
                }
            }
        }
    }
}

#[test]
fn host_config_serializes_without_secrets_and_saves_atomically() {
    let dir = std::env::temp_dir().join(format!("zgo_cfg_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("config.json");

    let mut cfg = HostConfig::default();
    cfg.ime.settings.use_modern_orthography = false;
    cfg.translation.target_lang = "en".to_string();
    cfg.save_atomic(&path).expect("save atomic");

    let json = std::fs::read_to_string(&path).expect("read saved config");
    assert!(!json.contains("api_key"));
    assert!(!json.contains("sk-"));

    let loaded = HostConfig::load_or_default(&path).expect("reload");
    assert_eq!(loaded, cfg);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn key_vault_encrypts_at_rest_and_redacts_debug() {
    let dir = std::env::temp_dir().join(format!("zgo_vault_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let vault_file = dir.join("keys.vault.json");

    let vault = KeyVault::new(InMemoryTestCrypto, Some(vault_file.clone())).expect("init vault");
    vault
        .set_key(ProviderKind::ByokGroq, "gsk_super_secret_12345")
        .expect("set key");
    vault
        .set_key(ProviderKind::ByokGemini, "AIza_secret_gemini_999")
        .expect("set gemini");

    let raw_disk = std::fs::read_to_string(&vault_file).expect("read vault file");
    assert!(!raw_disk.contains("gsk_super_secret_12345"));
    assert!(!raw_disk.contains("AIza_secret_gemini_999"));

    let debug_str = format!("{vault:?}");
    assert!(debug_str.contains("[REDACTED]"));
    assert!(!debug_str.contains("gsk_super_secret_12345"));

    let reloaded = KeyVault::new(InMemoryTestCrypto, Some(vault_file)).expect("reload vault");
    assert_eq!(
        reloaded.api_key(ProviderKind::ByokGroq).as_deref(),
        Some("gsk_super_secret_12345")
    );
    assert_eq!(
        reloaded.api_key(ProviderKind::ByokGemini).as_deref(),
        Some("AIza_secret_gemini_999")
    );

    // Base64 roundtrip sanity
    for sample in [b"".as_slice(), b"a", b"ab", b"abc", b"zGo-DPAPI-Blob!"] {
        assert_eq!(base64_decode(&base64_encode(sample)).unwrap(), sample);
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn capture_pipeline_three_tiers_and_clipboard_restoration() {
    // Tier 1: Direct UIA Selection
    let mut b1 = MockCaptureBackend::with_clipboard_prev(Some("keep-me"));
    b1.uia_selection = Some(("selected text".to_string(), None));
    let res1 = TextCapturePipeline::capture(&b1).expect("tier 1");
    assert_eq!(res1.source, TextSource::UiaSelection);
    assert_eq!(res1.text, "selected text");
    assert_eq!(b1.read_clipboard_text().as_deref(), Some("keep-me"));

    // Tier 2: Clipboard Sequence Number poll + exact restoration of old clipboard
    let b2 = MockCaptureBackend::with_clipboard_prev(Some("user-clipboard"));
    {
        let mut q = b2.poll_events.lock().unwrap();
        q.push_back((0, None));
        q.push_back((1, Some("copied via ctrl+c".to_string())));
    }
    let res2 = TextCapturePipeline::capture(&b2).expect("tier 2");
    assert_eq!(res2.source, TextSource::ClipboardSync);
    assert_eq!(res2.text, "copied via ctrl+c");
    assert_eq!(b2.read_clipboard_text().as_deref(), Some("user-clipboard"));

    // Tier 3: Timeout on clipboard falls back to UIA Value AND STILL restores clipboard!
    let mut b3 = MockCaptureBackend::with_clipboard_prev(Some("preserved-after-timeout"));
    b3.uia_value = Some(("full field text".to_string(), None));
    let res3 = TextCapturePipeline::capture(&b3).expect("tier 3");
    assert_eq!(res3.source, TextSource::UiaValue);
    assert_eq!(res3.text, "full field text");
    assert_eq!(
        b3.read_clipboard_text().as_deref(),
        Some("preserved-after-timeout")
    );

    // Replace text writes new clipboard, sends Ctrl+V, and restores user clipboard
    assert!(TextCapturePipeline::replace_text(&b3, "đã dịch", true));
    let pastes = b3.paste_called.lock().unwrap();
    assert_eq!(pastes[0], (true, "đã dịch".to_string()));
    drop(pastes);
    assert_eq!(
        b3.read_clipboard_text().as_deref(),
        Some("preserved-after-timeout")
    );
}

#[test]
fn overlay_rect_clamps_within_screen_work_area() {
    let work = Rect {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1040,
    };

    // Near bottom-right corner -> flips above anchor and clamps left inside work area
    let near_edge = Rect {
        left: 1850,
        top: 980,
        right: 1860,
        bottom: 1000,
    };
    let placed = compute_overlay_rect(Some(near_edge), work, 400, 150);
    assert!(placed.right <= work.right - 8);
    assert!(placed.bottom <= near_edge.top);
    assert!(placed.top >= work.top + 8);
}

#[tokio::test]
async fn daemon_handles_ipc_commands_and_capture_translate_end_to_end() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let mut buf = [0u8; 1024];
            let _ = sock.read(&mut buf).await;
            let body = r#"[[["bộ gõ tiếng việt","vietnamese ime",null,null,1]],null,"en"]"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = sock.write_all(resp.as_bytes()).await;
        }
    });

    let mut cfg = HostConfig::default();
    cfg.translation.providers = vec![ProviderConfig {
        kind: ProviderKind::GoogleFree,
        enabled: true,
        priority: 0,
        base_url: Some(format!("http://{addr}/translate_a/single")),
        model: None,
    }];
    cfg.translation.preserve_case = false;

    let vault = Arc::new(KeyVault::new(InMemoryTestCrypto, None).unwrap());
    let shm = Arc::new(InMemoryShmPublisher::default());
    let daemon = HostDaemon::new(cfg, vault, Arc::clone(&shm) as Arc<_>);

    let ev = daemon
        .handle_ipc_command(IpcCommand::ToggleVietnamese { enabled: false })
        .unwrap();
    assert!(matches!(ev, DaemonEvent::ConfigPublished { generation: 2 }));
    let (read_gen, snap) = shm.try_read(0).expect("shm published");
    assert_eq!(read_gen, 2);
    assert!(!snap.settings.vietnamese_enabled);

    assert_eq!(
        daemon.handle_ipc_command(IpcCommand::Ping).unwrap(),
        DaemonEvent::Pong
    );
    assert_eq!(
        daemon
            .handle_ipc_command(IpcCommand::TriggerTranslate)
            .unwrap(),
        DaemonEvent::TranslateRequested
    );

    let mut backend = MockCaptureBackend::with_clipboard_prev(None);
    backend.uia_selection = Some(("vietnamese ime".to_string(), None));
    let work = Rect {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1040,
    };
    let overlay = daemon.capture_and_translate(&backend, work).await;
    assert!(overlay.visible);
    assert!(overlay.error_message.is_none());
    assert_eq!(overlay.translated_text, "bộ gõ tiếng việt");
    assert_eq!(overlay.provider_id, "google_free");
}

#[test]
fn smart_switch_learns_and_restores_per_app_preferences_and_rules_resolve() {
    let dir = std::env::temp_dir().join(format!("zgo_m4_smart_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let cfg_path = dir.join("config.json");

    let mut cfg = HostConfig::default();
    cfg.user_rules.push(AppRule {
        name: "browser-address-bar-en".to_string(),
        process_pattern: "msedge.exe".to_string(),
        title_contains: Some("New Tab".to_string()),
        uia_control_type: Some(UiaControlKind::Edit),
        presentation_mode: Some(PresentationMode::CompositionUnderline),
        vietnamese_enabled: Some(false),
        input_method: None,
        priority: 40,
        enabled: true,
    });

    let vault = Arc::new(KeyVault::new(InMemoryTestCrypto, None).unwrap());
    let shm = Arc::new(InMemoryShmPublisher::default());
    let daemon = HostDaemon::with_config_path(
        cfg,
        vault,
        Arc::clone(&shm) as Arc<_>,
        Some(cfg_path.clone()),
    );

    // 1. Focus notepad -> turn VN ON with VNI and record SmartSwitch
    let _ = daemon
        .handle_ipc_command(IpcCommand::ActiveContextChanged {
            process_name: r"C:\Windows\System32\NOTEPAD.EXE".to_string(),
            window_title: "Untitled - Notepad".to_string(),
            uia_control: UiaControlKind::Document,
        })
        .unwrap();
    daemon.set_vietnamese_and_remember(true).unwrap();
    daemon
        .set_input_method_and_remember(InputMethod::Vni)
        .unwrap();

    // 2. Focus Code.exe -> turn VN OFF with Telex and record SmartSwitch
    let _ = daemon
        .handle_ipc_command(IpcCommand::ActiveContextChanged {
            process_name: "Code.exe".to_string(),
            window_title: "zGo - main.rs".to_string(),
            uia_control: UiaControlKind::Document,
        })
        .unwrap();
    daemon.set_vietnamese_and_remember(false).unwrap();
    daemon
        .set_input_method_and_remember(InputMethod::Telex)
        .unwrap();

    // 3. Switch back to Notepad -> SmartSwitch restores VN=true, VNI automatically + persists to disk!
    let ev = daemon
        .handle_ipc_command(IpcCommand::ActiveProcessChanged {
            process_name: "notepad.exe".to_string(),
        })
        .unwrap();
    assert_eq!(
        ev,
        DaemonEvent::ActiveProcessUpdated("notepad.exe".to_string())
    );
    let snap_now = daemon.config_snapshot();
    assert!(snap_now.ime.settings.vietnamese_enabled);
    assert_eq!(snap_now.ime.settings.input_method, InputMethod::Vni);
    assert!(
        !snap_now
            .smart_switch
            .get("code.exe")
            .unwrap()
            .vietnamese_enabled
    );

    // 4. Built-in + user AppRuleEngine evaluation across Terminal, Password, and Title+UIA rule
    let term_res = resolve_context(
        &ActiveWindowContext {
            process_name: "WindowsTerminal.exe".to_string(),
            window_title: "PowerShell".to_string(),
            uia_control: UiaControlKind::Terminal,
        },
        PresentationMode::CompositionUnderline,
        &snap_now.user_rules,
        &snap_now.ime.direct_commit_apps,
    );
    assert_eq!(term_res.presentation_mode, PresentationMode::DirectCommit);

    let edge_res = resolve_context(
        &ActiveWindowContext {
            process_name: "msedge.exe".to_string(),
            window_title: "New Tab - Personal".to_string(),
            uia_control: UiaControlKind::Edit,
        },
        PresentationMode::CompositionUnderline,
        &snap_now.user_rules,
        &snap_now.ime.direct_commit_apps,
    );
    assert_eq!(
        edge_res.matched_rule_name.as_deref(),
        Some("browser-address-bar-en")
    );
    assert_eq!(edge_res.vietnamese_enabled, Some(false));

    // 5. Export sanitized JSON preserves SmartSwitch + rules without secrets
    let exported = snap_now.export_sanitized_json().expect("export json");
    assert!(!exported.contains("api_key"));
    let reimported = HostConfig::import_json(&exported).expect("reimport json");
    assert_eq!(
        SmartSwitchMap::normalize_app_key(r"C:\Apps\Code.EXE"),
        "code.exe"
    );
    assert_eq!(reimported.user_rules, snap_now.user_rules);

    let _ = std::fs::remove_dir_all(&dir);
}
