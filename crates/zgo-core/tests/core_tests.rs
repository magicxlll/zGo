use std::path::Path;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde_json::json;
use zgo_core::{
    AppConfig, AppProfile, BackspaceAccelerator, BackspaceAction, CaseMode, FieldHints,
    GhostSuggestion, HabitStore, InputMethod, InputPolicy, MacroEntry, OtaStatus, SessionAction,
    SessionKey, SmartEnterResult, ThemeMode, ToggleHotkey, TypingSession, charset_names,
    compute_smart_enter, convert_clipboard_text, english_dict_lookup, fold_vi, is_allowed_ota_url,
    is_newer_version, is_sensitive_text, minimal_char_diff, parse_github_release, parse_sha256sums,
    sha256_file_hex, verify_file_sha256sums, verify_sha256_hex,
};

fn apply_action(screen: &mut String, key: SessionKey, action: SessionAction) {
    match action {
        SessionAction::PassThrough => match key {
            SessionKey::Char(c) => screen.push(c),
            SessionKey::Space => screen.push(' '),
            SessionKey::Backspace => {
                screen.pop();
            }
            SessionKey::Enter => screen.push('\n'),
            SessionKey::Tab => screen.push('\t'),
            SessionKey::Escape | SessionKey::Boundary => {}
        },
        SessionAction::Consume => {}
        SessionAction::Replace { backspaces, text } => {
            for _ in 0..backspaces {
                screen.pop();
            }
            screen.push_str(&text);
        }
        SessionAction::ReplaceCursor {
            backspaces,
            text,
            move_left,
            move_right,
            forward_deletes,
        } => {
            for _ in 0..backspaces {
                screen.pop();
            }
            screen.push_str(&text);
            let _ = (move_left, move_right, forward_deletes);
        }
    }
}

fn apply_action_cursor(
    screen: &mut String,
    caret: &mut usize,
    key: SessionKey,
    action: SessionAction,
) {
    let char_count = |s: &str| s.chars().count();
    let byte_idx = |s: &str, ci: usize| s.char_indices().nth(ci).map(|(i, _)| i).unwrap_or(s.len());
    match action {
        SessionAction::PassThrough => {
            let ch = match key {
                SessionKey::Char(c) => Some(c),
                SessionKey::Space => Some(' '),
                SessionKey::Enter => Some('\n'),
                SessionKey::Tab => Some('\t'),
                SessionKey::Backspace => {
                    if *caret > 0 {
                        let start = byte_idx(screen, *caret - 1);
                        let end = byte_idx(screen, *caret);
                        screen.replace_range(start..end, "");
                        *caret -= 1;
                    }
                    None
                }
                SessionKey::Escape | SessionKey::Boundary => None,
            };
            if let Some(c) = ch {
                let pos = byte_idx(screen, *caret);
                screen.insert(pos, c);
                *caret += 1;
            }
        }
        SessionAction::Consume => {}
        SessionAction::Replace { backspaces, text } => {
            let del_start = caret.saturating_sub(backspaces);
            let s = byte_idx(screen, del_start);
            let e = byte_idx(screen, *caret);
            screen.replace_range(s..e, &text);
            *caret = del_start + char_count(&text);
        }
        SessionAction::ReplaceCursor {
            backspaces,
            text,
            move_left,
            move_right,
            forward_deletes,
        } => {
            let del_start = caret.saturating_sub(backspaces);
            let s = byte_idx(screen, del_start);
            let e = byte_idx(screen, *caret);
            screen.replace_range(s..e, &text);
            *caret = del_start + char_count(&text);
            for _ in 0..forward_deletes {
                if *caret < char_count(screen) {
                    let fs = byte_idx(screen, *caret);
                    let fe = byte_idx(screen, *caret + 1);
                    screen.replace_range(fs..fe, "");
                }
            }
            *caret = caret.saturating_sub(move_left);
            *caret = (*caret + move_right).min(char_count(screen));
        }
    }
}

fn type_with_cursor(session: &mut TypingSession, seq: &str) -> (String, usize) {
    let mut screen = String::new();
    let mut caret = 0usize;
    for c in seq.chars() {
        let key = match c {
            '\x08' => SessionKey::Backspace,
            '\n' => SessionKey::Enter,
            '\t' => SessionKey::Tab,
            ' ' => SessionKey::Space,
            ch => SessionKey::Char(ch),
        };
        let action = session.process_key(key);
        apply_action_cursor(&mut screen, &mut caret, key, action);
    }
    (screen, caret)
}

fn type_str(session: &mut TypingSession, seq: &str) -> String {
    let mut screen = String::new();
    for c in seq.chars() {
        let key = match c {
            '\x08' => SessionKey::Backspace,
            '\n' => SessionKey::Enter,
            '\t' => SessionKey::Tab,
            ' ' => SessionKey::Space,
            ch => SessionKey::Char(ch),
        };
        let action = session.process_key(key);
        apply_action(&mut screen, key, action);
    }
    screen
}

fn config_with_method(method: InputMethod) -> AppConfig {
    AppConfig {
        input_method: method,
        ..AppConfig::default()
    }
}

#[test]
fn telex_basic_and_advanced() {
    let cfg = config_with_method(InputMethod::Telex);
    assert_eq!(TypingSession::preview_sequence(&cfg, "vieetj"), "việt");
    assert_eq!(TypingSession::preview_sequence(&cfg, "tieengs"), "tiếng");
    assert_eq!(TypingSession::preview_sequence(&cfg, "dduowcj"), "được");
    assert_eq!(TypingSession::preview_sequence(&cfg, "giois"), "giói");
    assert_eq!(TypingSession::preview_sequence(&cfg, "quys"), "quý");
    assert_eq!(TypingSession::preview_sequence(&cfg, "w"), "w");
    assert_eq!(TypingSession::preview_sequence(&cfg, "W"), "W");
    assert_eq!(TypingSession::preview_sequence(&cfg, "ww"), "ư");
    assert_eq!(TypingSession::preview_sequence(&cfg, "WW"), "Ư");
    assert_eq!(TypingSession::preview_sequence(&cfg, "wws"), "ứ");
    assert_eq!(TypingSession::preview_sequence(&cfg, "www"), "ww");
    assert_eq!(TypingSession::preview_sequence(&cfg, "w "), "w ");
    assert_eq!(TypingSession::preview_sequence(&cfg, "ww "), "ư ");
    assert_eq!(TypingSession::preview_sequence(&cfg, "aw"), "ă");
    assert_eq!(TypingSession::preview_sequence(&cfg, "ow"), "ơ");
    assert_eq!(TypingSession::preview_sequence(&cfg, "uw"), "ư");
    assert_eq!(
        TypingSession::preview_sequence(&cfg, "tieengs vieetj "),
        "tiếng việt "
    );
}

#[test]
fn modern_vs_traditional_tone_placement() {
    let modern = AppConfig {
        modern_tone: true,
        ..AppConfig::default()
    };
    let old = AppConfig {
        modern_tone: false,
        ..AppConfig::default()
    };
    assert_eq!(TypingSession::preview_sequence(&modern, "hoaf"), "hoà");
    assert_eq!(TypingSession::preview_sequence(&old, "hoaf"), "hòa");
}

#[test]
fn vni_simple_telex_telex_w_viqr() {
    let vni = config_with_method(InputMethod::Vni);
    assert_eq!(TypingSession::preview_sequence(&vni, "vie6t5"), "việt");
    assert_eq!(TypingSession::preview_sequence(&vni, "d9u7o7c5"), "được");
    assert_eq!(TypingSession::preview_sequence(&vni, "duong7"), "dương");

    let simple_telex = config_with_method(InputMethod::SimpleTelex);
    assert_eq!(
        TypingSession::preview_sequence(&simple_telex, "tieengs"),
        "tiếng"
    );
    assert_eq!(TypingSession::preview_sequence(&simple_telex, "w"), "w");
    assert_eq!(TypingSession::preview_sequence(&simple_telex, "ww"), "ww");

    let telex_w = AppConfig {
        input_method: InputMethod::TelexW,
        w2u: false,
        ..AppConfig::default()
    };
    assert_eq!(TypingSession::preview_sequence(&telex_w, "w"), "ư");

    let viqr = config_with_method(InputMethod::Viqr);
    assert_eq!(TypingSession::preview_sequence(&viqr, "Vie^.t"), "Việt");
}

#[test]
fn auto_restore_non_vietnamese_words() {
    let cfg = config_with_method(InputMethod::Telex);
    for word in ["windows ", "issue ", "test ", "syntax "] {
        assert_eq!(
            TypingSession::preview_sequence(&cfg, word),
            word,
            "expected English word to restore: {word:?}"
        );
    }
}

#[test]
fn minimal_diff_invariant_and_utf16_helper() {
    let cases = [
        ("", "a"),
        ("a", "ab"),
        ("vie", "viê"),
        ("viêt", "việt"),
        ("việt", "viêt"),
        ("ưindows", "windows "),
        ("được", "dduowcj"),
        ("tieengs", "tiếng"),
        ("hello", "hello"),
    ];
    for (old, new) in cases {
        let (backspaces, text) = minimal_char_diff(old, new);
        let mut rebuilt: Vec<char> = old.chars().collect();
        rebuilt.truncate(rebuilt.len().saturating_sub(backspaces));
        rebuilt.extend(text.chars());
        let rebuilt_str: String = rebuilt.into_iter().collect();
        assert_eq!(
            rebuilt_str, new,
            "diff invariant failed for {old:?}->{new:?}"
        );

        let action = SessionAction::Replace { backspaces, text };
        assert_eq!(action.backspaces_utf16(), backspaces);
        assert_eq!(action.backspaces_utf16_for(old), backspaces);
    }

    assert_eq!(SessionAction::PassThrough.backspaces_utf16(), 0);
    assert_eq!(SessionAction::Consume.backspaces_utf16(), 0);
    let emoji_action = SessionAction::Replace {
        backspaces: 1,
        text: "a".to_string(),
    };
    assert_eq!(emoji_action.backspaces_utf16_for("😀"), 2);
}

#[test]
fn backspace_mid_word_and_enter() {
    let cfg = config_with_method(InputMethod::Telex);
    assert_eq!(
        TypingSession::preview_sequence(&cfg, "vieetj\x08\x08a"),
        "via"
    );
    assert_eq!(
        TypingSession::preview_sequence(&cfg, "windows\n"),
        "windows\n"
    );
}

#[test]
fn macro_expansion_enabled_and_disabled() {
    let cfg = AppConfig {
        macros: vec![
            MacroEntry {
                id: "1".into(),
                trigger: "ko".into(),
                replacement: "không".into(),
                enabled: true,
            },
            MacroEntry {
                id: "2".into(),
                trigger: "bt".into(),
                replacement: "bình thường".into(),
                enabled: false,
            },
        ],
        ..AppConfig::default()
    };
    assert_eq!(TypingSession::preview_sequence(&cfg, "ko "), "không ");
    assert_eq!(TypingSession::preview_sequence(&cfg, "bt "), "bt ");
}

#[test]
fn rescue_last_word_and_toggle_raw_composed() {
    let cfg = AppConfig {
        enabled: false,
        ..AppConfig::default()
    };
    let mut session = TypingSession::new(&cfg);

    // Rescue while disabled after typing a word + Space
    let mut screen = type_str(&mut session, "vieetj ");
    assert_eq!(screen, "vieetj ");
    let rescue_action = session.rescue_last_word();
    apply_action(&mut screen, SessionKey::Boundary, rescue_action);
    assert_eq!(screen, "việt ");

    // Rescue while disabled without trailing Space
    session.reset();
    let mut screen2 = type_str(&mut session, "dduowcj");
    assert_eq!(screen2, "dduowcj");
    let rescue_action2 = session.rescue_last_word();
    apply_action(&mut screen2, SessionKey::Boundary, rescue_action2);
    assert_eq!(screen2, "được");

    // Toggle Raw <-> Composed on active word
    session.set_enabled(true);
    session.reset();
    let mut screen3 = type_str(&mut session, "tieengs");
    assert_eq!(screen3, "tiếng");
    let to_raw = session.toggle_raw_composed();
    apply_action(&mut screen3, SessionKey::Boundary, to_raw);
    assert_eq!(screen3, "tieengs");
    let to_vn = session.toggle_raw_composed();
    apply_action(&mut screen3, SessionKey::Boundary, to_vn);
    assert_eq!(screen3, "tiếng");

    // Toggle Raw <-> Composed on last committed word (with trailing space)
    session.reset();
    let mut screen4 = type_str(&mut session, "vieetj ");
    assert_eq!(screen4, "việt ");
    let to_raw4 = session.toggle_raw_composed();
    apply_action(&mut screen4, SessionKey::Boundary, to_raw4);
    assert_eq!(screen4, "vieetj ");
    let to_vn4 = session.toggle_raw_composed();
    apply_action(&mut screen4, SessionKey::Boundary, to_vn4);
    assert_eq!(screen4, "việt ");
}

#[test]
fn buffer_length_cap_remains_bounded() {
    let mut session = TypingSession::new(&AppConfig::default());
    let long_input = "a".repeat(250);
    let _ = type_str(&mut session, &long_input);
    assert!(session.raw_keys().chars().count() <= 64);
    assert!(session.displayed().chars().count() <= 64);
}

#[test]
fn charset_conversion_round_trips_and_case_modes() {
    let names = charset_names();
    assert_eq!(names.first().map(String::as_str), Some("Unicode"));
    assert!(names.iter().any(|n| n.contains("TCVN3")));
    assert!(names.iter().any(|n| n.contains("VNI")));

    let tcvn_name = names.iter().find(|n| n.contains("TCVN3")).unwrap();
    let vni_name = names.iter().find(|n| n.as_str() == "VNI Windows").unwrap();

    let src = "người việt nam";
    let tcvn = convert_clipboard_text(src, "Unicode", tcvn_name, CaseMode::Keep, false).unwrap();
    let back_tcvn =
        convert_clipboard_text(&tcvn, tcvn_name, "Unicode", CaseMode::Keep, false).unwrap();
    assert_eq!(back_tcvn, src);

    let vni = convert_clipboard_text(src, "Unicode", vni_name, CaseMode::Keep, false).unwrap();
    let back_vni =
        convert_clipboard_text(&vni, vni_name, "Unicode", CaseMode::Keep, false).unwrap();
    assert_eq!(back_vni, src);

    assert_eq!(
        convert_clipboard_text("tiếng việt", "Unicode", "Unicode", CaseMode::Upper, false).unwrap(),
        "TIẾNG VIỆT"
    );
    assert_eq!(
        convert_clipboard_text("TIẾNG VIỆT", "Unicode", "Unicode", CaseMode::Lower, false).unwrap(),
        "tiếng việt"
    );
    assert_eq!(
        convert_clipboard_text("tiếng việt", "Unicode", "Unicode", CaseMode::Title, false).unwrap(),
        "Tiếng Việt"
    );
    assert_eq!(
        convert_clipboard_text("tiếng việt", "Unicode", "Unicode", CaseMode::Keep, true).unwrap(),
        "tieng viet"
    );
    assert!(
        convert_clipboard_text("abc", "NoSuchCharset", "Unicode", CaseMode::Keep, false).is_err()
    );
}

#[test]
fn config_round_trip_patch_and_atomic_save() {
    // Partial legacy JSON loads defaults cleanly
    let partial: AppConfig = serde_json::from_str(r#"{"enabled":false}"#).unwrap();
    assert!(!partial.enabled);
    assert!(partial.modern_tone);
    assert!(partial.smart_switch);
    assert!(partial.is_excluded_app(r"C:\Games\CS2.EXE"));
    assert_eq!(
        partial.app_profile("CHROME.EXE"),
        AppProfile::BrowserOmnibox
    );
    assert!(!partial.uses_shift_left("CHROME.EXE"));
    assert_eq!(partial.app_profile("acad.exe"), AppProfile::CadClipboard);
    assert!(partial.is_cad_app(r"C:\Program Files\Autodesk\AutoCAD 2025\acad.exe"));
    assert!(!partial.is_excluded_app("notepad.exe"));

    let mut cfg = AppConfig {
        theme: ThemeMode::Dark,
        toggle_hotkey: ToggleHotkey::AltZ,
        ..AppConfig::default()
    };
    cfg.apply_patch(&json!({
        "input_method": "vni",
        "modern_tone": false,
        "teencode": true
    }))
    .unwrap();
    assert_eq!(cfg.input_method, InputMethod::Vni);
    assert!(!cfg.modern_tone);
    assert!(cfg.teencode);

    // Invalid patch leaves config unchanged
    let before = cfg.clone();
    assert!(cfg.apply_patch(&json!([1, 2, 3])).is_err());
    assert!(cfg.apply_patch(&json!({"input_method": "bogus"})).is_err());
    assert_eq!(cfg, before);

    // Atomic save & reload in temp dir
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("zgo_core_test_{}_{nonce}", std::process::id()));
    let path = dir.join("config.json");
    cfg.save_to(&path).unwrap();
    let loaded = AppConfig::load_from(&path).unwrap();
    assert_eq!(loaded, cfg);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn telex_corpus_report_and_latency_sanity() {
    let csv_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../xkey/XKeyTests/Resources/telex_test_suite.csv");

    let cfg = config_with_method(InputMethod::Telex);
    let mut session = TypingSession::new(&cfg);

    if csv_path.exists() {
        let content = std::fs::read_to_string(&csv_path).unwrap();
        let cases: Vec<(&str, &str, bool)> = content
            .lines()
            .skip(1)
            .filter_map(|line| {
                let mut cols = line.split(',');
                let _suite = cols.next()?;
                let input = cols.next()?;
                let _rank = cols.next()?;
                let _naive = cols.next()?;
                let expected = cols.next()?;
                let behavior = cols.next()?.trim();
                if input.is_empty() {
                    return None;
                }
                let with_space = matches!(behavior, "restore_raw" | "keep_as_typed");
                Some((input, expected, with_space))
            })
            .collect();

        let total = cases.len();
        let mut matched = 0usize;
        let mut keys = 0usize;
        let mut screen = String::with_capacity(64);
        let mut total_elapsed = std::time::Duration::ZERO;

        for (input, expected, with_space) in cases {
            session.reset();
            screen.clear();
            let start = Instant::now();
            for c in input.chars() {
                let key = SessionKey::Char(c);
                let action = session.process_key(key);
                apply_action(&mut screen, key, action);
            }
            if with_space {
                let action = session.process_key(SessionKey::Space);
                apply_action(&mut screen, SessionKey::Space, action);
                keys += input.chars().count() + 1;
            } else {
                keys += input.chars().count();
            }
            total_elapsed += start.elapsed();

            let out = if with_space {
                screen.trim_end()
            } else {
                screen.as_str()
            };
            if out == expected {
                matched += 1;
            }
        }
        let avg_us = total_elapsed.as_secs_f64() * 1_000_000.0 / keys.max(1) as f64;
        eprintln!(
            "telex_test_suite.csv: matched {matched}/{total} ({:.1}%), avg {avg_us:.2} µs/key ({keys} keys)",
            100.0 * matched as f64 / total.max(1) as f64
        );
        assert!(total > 0);
        // Sanity bound in debug builds is generous; release runs much faster (< 8 µs/key).
        if !cfg!(debug_assertions) {
            assert!(avg_us < 8.0, "release latency too high: {avg_us:.2} µs/key");
        }
    } else {
        let sample = "tieengs vieetj dduowcj windows issue test syntax ";
        let iters = 200usize;
        let start = Instant::now();
        for _ in 0..iters {
            session.reset();
            let _ = type_str(&mut session, sample);
        }
        let keys = sample.chars().count() * iters;
        let avg_us = start.elapsed().as_secs_f64() * 1_000_000.0 / keys as f64;
        eprintln!("synthetic benchmark: avg {avg_us:.2} µs/key ({keys} keys)");
        if !cfg!(debug_assertions) {
            assert!(avg_us < 8.0, "release latency too high: {avg_us:.2} µs/key");
        }
    }
}

#[test]
fn app_profile_and_config_clamping() {
    let mut cfg = AppConfig::default();
    assert!(cfg.code_mode);
    assert_eq!(cfg.terminal_pace_ms, 2);
    assert!(cfg.ghost_enabled);
    assert!(cfg.auto_learn_enabled);
    assert!(cfg.smart_enter_enabled);
    assert!(cfg.accel_backspace_enabled);
    assert_eq!(cfg.accel_backspace_speed, 3);
    assert!(cfg.ota_auto_check);
    assert_eq!(cfg.ota_repo, "magicxlll/zGo");

    assert_eq!(
        cfg.app_profile(r"C:\Windows\System32\WindowsTerminal.exe"),
        AppProfile::CodeTerminal
    );
    assert_eq!(
        cfg.app_profile("com.apple.Terminal"),
        AppProfile::CodeTerminal
    );
    assert_eq!(cfg.app_profile("code.exe"), AppProfile::CodeTerminal);
    assert_eq!(cfg.app_profile("zdr.exe"), AppProfile::CodeTerminal);
    assert_eq!(cfg.app_profile("CHROME.EXE"), AppProfile::BrowserOmnibox);
    assert_eq!(cfg.app_profile("notepad.exe"), AppProfile::Normal);

    cfg.apply_patch(&json!({
        "terminal_pace_ms": 99,
        "accel_backspace_speed": 0,
        "ota_repo": "   "
    }))
    .unwrap();
    assert_eq!(cfg.terminal_pace_ms, 15);
    assert_eq!(cfg.accel_backspace_speed, 1);
    assert_eq!(cfg.ota_repo, "magicxlll/zGo");

    cfg.apply_patch(&json!({ "accel_backspace_speed": 10 }))
        .unwrap();
    assert_eq!(cfg.accel_backspace_speed, 5);

    // Partial legacy JSON deserializes cleanly with defaults for all new fields
    let legacy: AppConfig =
        serde_json::from_str(r#"{"enabled":true,"modern_tone":false}"#).unwrap();
    assert!(legacy.code_mode);
    assert_eq!(legacy.terminal_pace_ms, 2);
    assert_eq!(legacy.accel_backspace_speed, 3);
    assert!(!legacy.code_terminal_apps.is_empty());
}

#[test]
fn lexicon_secret_filter_fold_vi_predict_and_speed() {
    assert_eq!(fold_vi("Tiếng Việt Đẹp"), "tieng viet dep");

    // Secret filter blocks keys, tokens, hex digests, emails, and long URLs
    assert!(is_sensitive_text("sk-abc123456789"));
    assert!(is_sensitive_text("ghp_1234567890abcdef"));
    assert!(is_sensitive_text("gho_1234567890abcdef"));
    assert!(is_sensitive_text("AIzaSyFakeKey12345"));
    assert!(is_sensitive_text("AKIAIOSFODNN7EXAMPLE"));
    assert!(is_sensitive_text("eyJhbGciOiJIUzI1NiJ9.payload.sig"));
    assert!(is_sensitive_text("Bearer my_secret_token"));
    assert!(is_sensitive_text("token=supersecret"));
    assert!(is_sensitive_text("password=hunter2"));
    assert!(is_sensitive_text("deadbeefdeadbeefdeadbeefdeadbeef"));
    assert!(is_sensitive_text("contact user@example.com please"));
    assert!(is_sensitive_text(
        "https://example.com/very/long/path/with/query?session=abc12345"
    ));
    assert!(!is_sensitive_text("triển khai tính năng tìm kiếm"));
    assert!(!is_sensitive_text("desk-top layout"));

    let mut store = HabitStore::new_empty();
    let now = 1_700_000_000_000u64;
    store.learn_text("triển khai tính năng mới cho bộ gõ", now);
    store.learn_text("sk-shouldneverbelearned123", now);
    store.learn_text("password=secretvalue", now);
    store.learn_text("contact admin@example.com", now);
    assert!(
        store
            .top_words(50)
            .iter()
            .all(|w| !w.contains("sk-") && !w.contains("password=") && !w.contains("admin@"))
    );

    // Unaccented prefix predicts Vietnamese diacritic form with replace_len
    let vi_pred = store.predict("trien kh", now).unwrap();
    assert!(vi_pred.replacement.contains("triển khai"));
    assert!(vi_pred.replace_len > 0);

    // Curated bigram after space
    let git_pred = store.predict("git ", now).unwrap();
    assert_eq!(git_pred.suffix, "status");
    assert_eq!(git_pred.replace_len, 0);

    // Custom word priority & remove/clear
    store.add_word("CustomTermXYZ");
    assert_eq!(
        store.top_words(3).first().map(String::as_str),
        Some("CustomTermXYZ")
    );
    let custom_pred = store.predict("CustomT", now).unwrap();
    assert_eq!(custom_pred.suffix, "ermXYZ");
    assert_eq!(custom_pred.replace_len, 0);
    assert!(store.remove_word("customtermxyz"));
    assert!(!store.remove_word("missingword"));

    // Binary search English dictionary lookup speed
    let _warmup = english_dict_lookup("win", 5);
    let iters = 1_000usize;
    let start = Instant::now();
    for _ in 0..iters {
        let hits = english_dict_lookup("devel", 8);
        assert!(!hits.is_empty());
    }
    let avg_ns = start.elapsed().as_nanos() as f64 / iters as f64;
    eprintln!("english_dict_lookup(\"devel\"): avg {avg_ns:.0} ns/lookup");

    // Persistence round-trip
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("zgo_habits_test_{}_{nonce}", std::process::id()));
    let path = dir.join("habits.json");
    store.save_to(&path).unwrap();
    let loaded = HabitStore::load_from(&path).unwrap();
    assert_eq!(loaded.phrases, store.phrases);
    assert_eq!(loaded.words, store.words);
    store.clear();
    assert!(store.top_words(10).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn smart_enter_and_accelerated_backspace() {
    // Task continuation & empty outdent / exit
    assert_eq!(
        compute_smart_enter("  - [x] Xong việc"),
        SmartEnterResult::Replace {
            backspaces: 0,
            text: "\n  - [ ] ".to_string()
        }
    );
    assert_eq!(
        compute_smart_enter("  - [ ] "),
        SmartEnterResult::Replace {
            backspaces: 8,
            text: "- [ ] ".to_string()
        }
    );
    assert_eq!(
        compute_smart_enter("- [ ] "),
        SmartEnterResult::Replace {
            backspaces: 6,
            text: String::new()
        }
    );

    // Bullet continuation & numbering increment
    assert_eq!(
        compute_smart_enter("• mục một"),
        SmartEnterResult::Replace {
            backspaces: 0,
            text: "\n• ".to_string()
        }
    );
    assert_eq!(
        compute_smart_enter("3) bước ba"),
        SmartEnterResult::Replace {
            backspaces: 0,
            text: "\n4) ".to_string()
        }
    );
    assert_eq!(
        compute_smart_enter("    code line"),
        SmartEnterResult::Replace {
            backspaces: 0,
            text: "\n    ".to_string()
        }
    );
    assert_eq!(compute_smart_enter("plain line"), SmartEnterResult::None);

    // Empty bullet deleted in one beat by BackspaceAccelerator
    let mut accel = BackspaceAccelerator::new(3);
    assert_eq!(
        accel.on_backspace("  - ", 1000, false),
        BackspaceAction::DeleteChars { count: 4 }
    );
    assert_eq!(
        accel.on_backspace("1. ", 1050, false),
        BackspaceAction::DeleteChars { count: 3 }
    );

    // Escalation tiers for speed=5 (3/7/12)
    let mut fast = BackspaceAccelerator::new(5);
    let line = "Một câu đầu tiên. Một vế trước, rồi từ cuối";
    for i in 0..3u64 {
        assert_eq!(
            fast.on_backspace(line, i * 50, true),
            BackspaceAction::Normal
        );
    }
    let word_del = fast.on_backspace(line, 200, true);
    assert!(matches!(word_del, BackspaceAction::DeleteChars { count } if count == 4));
    for i in 5..8u64 {
        let _ = fast.on_backspace(line, i * 50, true);
    }
    let clause_del = fast.on_backspace(line, 400, true);
    assert!(matches!(clause_del, BackspaceAction::DeleteChars { count } if count >= 10));
    for i in 9..13u64 {
        let _ = fast.on_backspace(line, i * 50, true);
    }
    let sent_del = fast.on_backspace(line, 700, true);
    assert!(matches!(sent_del, BackspaceAction::DeleteChars { count } if count >= 20));

    // Empty buffer falls back to native word delete
    assert_eq!(
        fast.on_backspace("", 750, true),
        BackspaceAction::DeleteWordFallback
    );

    // Slow speed=1 keeps Normal longer than speed=5
    let mut slow = BackspaceAccelerator::new(1);
    for i in 0..9u64 {
        assert_eq!(
            slow.on_backspace(line, i * 50, true),
            BackspaceAction::Normal
        );
    }
    assert!(matches!(
        slow.on_backspace(line, 500, true),
        BackspaceAction::DeleteChars { .. }
    ));
}

#[test]
fn code_token_guard_and_no_macro_on_terminal_enter() {
    let cfg = AppConfig {
        code_mode: true,
        macros: vec![MacroEntry {
            id: "1".into(),
            trigger: "ko".into(),
            replacement: "không".into(),
            enabled: true,
        }],
        ..AppConfig::default()
    };
    let mut session = TypingSession::new(&cfg);
    session.set_profile(AppProfile::CodeTerminal);

    // Path, flag, env var, dotfile, snake_case, camelCase, scope operator pass through verbatim
    for token in [
        "/userr/local ",
        "--verbosee ",
        ".gitignorre ",
        "$HOOME ",
        "vieet_name ",
        "getUserName ",
        "std::vectoor ",
    ] {
        session.reset();
        let out = type_str(&mut session, token);
        assert_eq!(out, token, "code token mangled: {token:?}");
    }

    // Enter in CodeTerminal MUST NOT expand macro
    session.reset();
    let out = type_str(&mut session, "ko\n");
    assert_eq!(out, "ko\n");

    // Enter in Normal profile STILL expands macro
    session.set_profile(AppProfile::Normal);
    session.reset();
    let out_normal = type_str(&mut session, "ko\n");
    assert_eq!(out_normal, "không\n");

    // accept_ghost updates current_line
    session.reset();
    let _ = type_str(&mut session, "trien");
    let action = session.accept_ghost(&GhostSuggestion {
        suffix: " khai".to_string(),
        replace_len: 5,
        replacement: "triển khai".to_string(),
    });
    assert_eq!(
        action,
        SessionAction::Replace {
            backspaces: 5,
            text: "triển khai".to_string()
        }
    );
    assert_eq!(session.current_line(), "triển khai");

    // take_completed_line captures normal lines and drops secrets
    let _ = session.process_key(SessionKey::Enter);
    assert_eq!(session.take_completed_line().as_deref(), Some("triển khai"));
    assert_eq!(session.take_completed_line(), None);

    let _ = type_str(&mut session, "sk-topsecret12345\n");
    assert_eq!(session.take_completed_line(), None);
}

#[test]
fn stress_500_words_rapid_tone_changes_and_backspace_diff_invariant() {
    let base_words = [
        "tieengs",
        "vieetj",
        "dduowcj",
        "nguwowif",
        "truwowngf",
        "khawngs",
        "dduwa",
        "hoa",
        "thuwowngf",
        "quaan",
        "chieens",
        "dduwocs",
        "nhieeus",
        "tuowis",
        "phawngs",
        "bieetj",
        "giois",
        "quys",
        "windows",
        "syntax",
    ];
    let tones = ['s', 'f', 'r', 'x', 'j', 'z'];

    let mut session = TypingSession::new(&AppConfig::default());
    let mut screen = String::with_capacity(64);
    let start = Instant::now();
    let mut total_keys = 0usize;

    for i in 0..500usize {
        session.reset();
        screen.clear();
        let word = base_words[i % base_words.len()];

        // Type base word
        for c in word.chars() {
            let key = SessionKey::Char(c);
            let action = session.process_key(key);
            apply_action(&mut screen, key, action);
            assert_eq!(
                screen,
                session.current_line(),
                "shadow line diverged at word #{i} ({word:?})"
            );
            total_keys += 1;
        }

        // Rapidly switch tones on the active word
        for t in 0..3usize {
            let key = SessionKey::Char(tones[(i + t) % tones.len()]);
            let action = session.process_key(key);
            apply_action(&mut screen, key, action);
            assert_eq!(screen, session.current_line());
            total_keys += 1;
        }

        // Interleave backspaces and retype a character
        for _ in 0..2 {
            let action = session.process_key(SessionKey::Backspace);
            apply_action(&mut screen, SessionKey::Backspace, action);
            assert_eq!(screen, session.current_line());
            total_keys += 1;
        }

        let tail_key = SessionKey::Char(if i % 2 == 0 { 'a' } else { 'e' });
        let action = session.process_key(tail_key);
        apply_action(&mut screen, tail_key, action);
        assert_eq!(screen, session.current_line());
        total_keys += 1;

        // Displayed preedit must match end of screen before Space
        assert!(
            screen.ends_with(session.displayed()),
            "screen={screen:?} does not end with displayed={:?} (word #{i})",
            session.displayed()
        );

        let space_action = session.process_key(SessionKey::Space);
        apply_action(&mut screen, SessionKey::Space, space_action);
        assert_eq!(screen, session.current_line());
        total_keys += 1;
    }

    let avg_us = start.elapsed().as_secs_f64() * 1_000_000.0 / total_keys as f64;
    eprintln!("stress 500 words ({total_keys} keys): avg {avg_us:.2} µs/key");
}

#[test]
fn ota_url_semver_release_parse_and_sha256_verification() {
    assert!(is_allowed_ota_url("https://github.com/magicxlll/zGo"));
    assert!(is_allowed_ota_url(
        "https://api.github.com/repos/magicxlll/zGo/releases/latest"
    ));
    assert!(is_allowed_ota_url(
        "https://objects.githubusercontent.com/some/blob"
    ));
    assert!(is_allowed_ota_url(
        "https://release-assets.githubusercontent.com/github-production-release-asset/123"
    ));
    assert!(is_allowed_ota_url(
        "https://github-releases.githubusercontent.com/123/zgo-x64.exe"
    ));
    assert!(!is_allowed_ota_url("http://github.com/magicxlll/zGo"));
    assert!(!is_allowed_ota_url(
        "https://github.com@evil.example/zgo.exe"
    ));
    assert!(!is_allowed_ota_url("https://evil.example/zgo.exe"));

    assert!(is_newer_version("0.0.1", "0.0.2"));
    assert!(is_newer_version("v0.0.1", "v0.1.0"));
    assert!(is_newer_version("0.0.2-alpha.1", "0.0.2"));
    assert!(!is_newer_version("0.0.2", "0.0.2"));
    assert!(!is_newer_version("0.1.0", "0.0.9"));

    let payload = r#"{
        "tag_name": "v0.0.2",
        "html_url": "https://github.com/magicxlll/zGo/releases/tag/v0.0.2",
        "body": "Bug fixes",
        "assets": [
            {
                "name": "zgo-x64.exe",
                "browser_download_url": "https://github.com/magicxlll/zGo/releases/download/v0.0.2/zgo-x64.exe",
                "size": 1234
            },
            {
                "name": "SHA256SUMS.txt",
                "browser_download_url": "https://github.com/magicxlll/zGo/releases/download/v0.0.2/SHA256SUMS.txt",
                "size": 128
            },
            {
                "name": "evil.exe",
                "browser_download_url": "https://evil.example/evil.exe",
                "size": 99
            }
        ]
    }"#;
    match parse_github_release(payload, "0.0.1", "zgo-x64.exe") {
        OtaStatus::UpdateAvailable { release, .. } => {
            assert_eq!(release.version, "0.0.2");
            assert_eq!(release.asset.unwrap().name, "zgo-x64.exe");
            assert!(release.sha256sums_url.is_some());
        }
        other => panic!("expected UpdateAvailable, got {other:?}"),
    }
    assert!(matches!(
        parse_github_release(payload, "0.0.2", "zgo-x64.exe"),
        OtaStatus::UpToDate { .. }
    ));

    // Array parsing skips drafts, prereleases, and legacy v0.1 releases lacking preferred_asset.
    let list_payload = r#"[
        {
            "tag_name": "v0.1.1",
            "html_url": "https://github.com/magicxlll/zGo/releases/tag/v0.1.1",
            "body": "Legacy v0.1",
            "draft": false,
            "prerelease": false,
            "assets": [
                {
                    "name": "zgo-host-0.1.1-windows-x64.exe",
                    "browser_download_url": "https://github.com/magicxlll/zGo/releases/download/v0.1.1/zgo-host-0.1.1-windows-x64.exe",
                    "size": 999
                }
            ]
        },
        {
            "tag_name": "v0.0.9",
            "html_url": "https://github.com/magicxlll/zGo/releases/tag/v0.0.9",
            "draft": true,
            "prerelease": false,
            "assets": [
                {
                    "name": "zgo-x64.exe",
                    "browser_download_url": "https://github.com/magicxlll/zGo/releases/download/v0.0.9/zgo-x64.exe",
                    "size": 100
                }
            ]
        },
        {
            "tag_name": "v0.0.8-beta.1",
            "html_url": "https://github.com/magicxlll/zGo/releases/tag/v0.0.8-beta.1",
            "draft": false,
            "prerelease": true,
            "assets": [
                {
                    "name": "zgo-x64.exe",
                    "browser_download_url": "https://github.com/magicxlll/zGo/releases/download/v0.0.8-beta.1/zgo-x64.exe",
                    "size": 100
                }
            ]
        },
        {
            "tag_name": "v0.0.3",
            "html_url": "https://github.com/magicxlll/zGo/releases/tag/v0.0.3",
            "body": "v2 release",
            "draft": false,
            "prerelease": false,
            "assets": [
                {
                    "name": "zgo-x64.exe",
                    "browser_download_url": "https://github.com/magicxlll/zGo/releases/download/v0.0.3/zgo-x64.exe",
                    "size": 2048
                },
                {
                    "name": "SHA256SUMS.txt",
                    "browser_download_url": "https://release-assets.githubusercontent.com/123/SHA256SUMS.txt",
                    "size": 128
                }
            ]
        }
    ]"#;
    match parse_github_release(list_payload, "0.0.2", "zgo-x64.exe") {
        OtaStatus::UpdateAvailable { release, .. } => {
            assert_eq!(release.version, "0.0.3");
            assert_eq!(release.asset.unwrap().name, "zgo-x64.exe");
            assert!(release.sha256sums_url.is_some());
        }
        other => panic!("expected UpdateAvailable v0.0.3, got {other:?}"),
    }
    assert!(matches!(
        parse_github_release(list_payload, "0.0.3", "zgo-x64.exe"),
        OtaStatus::UpToDate { .. }
    ));

    let legacy_only = r#"[{
        "tag_name": "v0.1.1",
        "html_url": "https://github.com/magicxlll/zGo/releases/tag/v0.1.1",
        "assets": [{
            "name": "zgo-host-0.1.1-windows-x64.exe",
            "browser_download_url": "https://github.com/magicxlll/zGo/releases/download/v0.1.1/zgo-host-0.1.1-windows-x64.exe",
            "size": 999
        }]
    }]"#;
    assert!(matches!(
        parse_github_release(legacy_only, "0.0.2", "zgo-x64.exe"),
        OtaStatus::UpToDate { .. }
    ));

    // SHA-256 checksum parsing & constant-time verification
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("zgo_ota_test_{}_{nonce}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file_path = dir.join("zgo-x64.exe");
    std::fs::write(&file_path, b"hello-zgo-ota").unwrap();
    let actual = sha256_file_hex(&file_path).unwrap();
    let sums = format!("{actual}  *./zgo-x64.exe\n");
    assert_eq!(
        parse_sha256sums(&sums, "zgo-x64.exe").as_deref(),
        Some(actual.as_str())
    );
    assert!(verify_sha256_hex(&actual, &actual.to_ascii_uppercase()));
    assert!(!verify_sha256_hex(&actual, &"0".repeat(64)));
    assert!(verify_file_sha256sums(&file_path, &sums, "zgo-x64.exe").unwrap());
    assert!(!verify_file_sha256sums(&file_path, &sums, "other.exe").unwrap());
    let _ = std::fs::remove_dir_all(&dir);
}

fn press(session: &mut TypingSession, screen: &mut String, key: SessionKey) {
    let action = session.process_key(key);
    apply_action(screen, key, action);
}

#[test]
fn backspace_only_deletes_one_char_of_english_words() {
    let cfg = config_with_method(InputMethod::Telex);
    for word in ["files", "class", "her", "for", "windows", "status"] {
        let mut session = TypingSession::new(&cfg);
        let mut screen = type_str(&mut session, word);
        assert_eq!(screen, word);
        press(&mut session, &mut screen, SessionKey::Backspace);
        assert_eq!(screen, word[..word.len() - 1], "{word}");
        assert_eq!(session.take_learned_vn_override(), None, "{word}");
    }
}

#[test]
fn retyping_the_deleted_tone_key_forces_vietnamese_and_learns_on_second_time() {
    let cfg = config_with_method(InputMethod::Telex);
    let mut session = TypingSession::new(&cfg);

    // Active word: her <BS> r -> hẻ, applied now but not yet remembered.
    let mut screen = type_str(&mut session, "her");
    press(&mut session, &mut screen, SessionKey::Backspace);
    press(&mut session, &mut screen, SessionKey::Char('r'));
    assert_eq!(screen, "hẻ");
    press(&mut session, &mut screen, SessionKey::Space);
    assert_eq!(screen, "hẻ ");
    assert_eq!(session.take_learned_vn_override(), None);

    // The one-off choice does not leak into the next word.
    let mut screen = type_str(&mut session, "her ");
    assert_eq!(screen, "her ");

    // Second confirmation (after a space this time) is remembered.
    press(&mut session, &mut screen, SessionKey::Backspace);
    press(&mut session, &mut screen, SessionKey::Backspace);
    assert_eq!(screen, "he");
    press(&mut session, &mut screen, SessionKey::Char('r'));
    assert_eq!(screen, "hẻ");
    assert_eq!(
        session.take_learned_vn_override(),
        Some(("her".to_string(), "hẻ".to_string()))
    );

    // Results that are not Vietnamese syllables are never forced.
    for word in ["files", "class", "windows"] {
        let mut session = TypingSession::new(&cfg);
        let mut screen = type_str(&mut session, word);
        press(&mut session, &mut screen, SessionKey::Backspace);
        let last = word.chars().last().unwrap();
        press(&mut session, &mut screen, SessionKey::Char(last));
        assert_eq!(screen, word);
    }
}

#[test]
fn legacy_garbage_overrides_are_dropped_on_load() {
    let mut cfg = AppConfig::default();
    for (raw, vn) in [("files", "filé"), ("class", "clás"), ("her", "hẻ")] {
        cfg.vn_word_overrides.insert(raw.into(), vn.into());
    }
    cfg.sanitize();
    assert_eq!(
        cfg.vn_word_overrides.keys().collect::<Vec<_>>(),
        vec!["her"]
    );
}

#[test]
fn builtin_app_lists_migrate_once_and_keep_user_removals() {
    let mut old: AppConfig = serde_json::from_value(json!({
        "browser_apps": ["chrome.exe"],
        "code_terminal_apps": ["my-term.exe"]
    }))
    .unwrap();
    old.sanitize();
    assert_eq!(
        old.app_profile("com.google.Chrome"),
        AppProfile::BrowserOmnibox
    );
    assert_eq!(
        old.app_profile("com.mitchellh.ghostty"),
        AppProfile::CodeTerminal
    );
    assert_eq!(old.app_profile("my-term.exe"), AppProfile::CodeTerminal);

    old.code_terminal_apps
        .retain(|a| a != "com.mitchellh.ghostty");
    let mut again: AppConfig = serde_json::from_value(serde_json::to_value(&old).unwrap()).unwrap();
    again.sanitize();
    assert_eq!(
        again.app_profile("com.mitchellh.ghostty"),
        AppProfile::Normal
    );
}

#[test]
fn secure_policy_passes_keys_through_without_remembering_them() {
    let cfg = AppConfig::default();
    let mut session = TypingSession::new(&cfg);
    let hints = FieldHints {
        is_password: true,
        role: "edit".into(),
        ..FieldHints::default()
    };
    session.set_policy(InputPolicy::resolve(&cfg, AppProfile::Normal, &hints));
    assert_eq!(type_str(&mut session, "matkhaaus "), "matkhaaus ");
    assert_eq!(session.current_line(), "");
    assert_eq!(session.raw_keys(), "");
    assert_eq!(session.rescue_last_word(), SessionAction::PassThrough);
    assert_eq!(
        type_str(&mut session, "mot dong bi mat\n"),
        "mot dong bi mat\n"
    );
    assert_eq!(session.take_completed_line(), None);

    session.set_policy(InputPolicy::default());
    assert_eq!(type_str(&mut session, "vieetj "), "việt ");
}

#[test]
fn no_line_is_captured_when_policy_forbids_learning() {
    let mut session = TypingSession::new(&AppConfig::default());
    session.set_policy(InputPolicy::pending());
    assert_eq!(type_str(&mut session, "xin chaof\n"), "xin chào\n");
    assert_eq!(session.take_completed_line(), None);
}

#[test]
fn banking_policy_emits_unaccented_text_while_typing_telex() {
    let mut session = TypingSession::new(&AppConfig::default());
    session.set_policy(InputPolicy {
        strip_accents: true,
        banking: true,
        ..InputPolicy::default()
    });
    assert_eq!(
        type_str(&mut session, "Nguyeenx Vawn DDuwcs chuyeenr tieenf nhaf "),
        "Nguyen Van Duc chuyen tien nha "
    );
    let mut screen = type_str(&mut session, "tieengs");
    assert_eq!(screen, "tieng");
    for left in ["tien", "tie", "ti", "t", ""] {
        press(&mut session, &mut screen, SessionKey::Backspace);
        assert_eq!(screen, left);
    }
}

#[test]
fn sensitive_filter_catches_passwords_cards_and_otp() {
    for s in [
        "MatKhau@2024",
        "Sunshine2024!",
        "hunter2hunter2",
        "4111111111111111",
        "4111 1111 1111 1111",
        "123456",
        "OTP 482913",
        "ma pin la 1234",
        "mật khẩu wifi abc12345",
    ] {
        assert!(is_sensitive_text(s), "{s}");
    }
    for s in [
        "họp lúc 14h30 ngày 25",
        "Windows11",
        "năm 2024 tăng 15%",
        "quên mật khẩu thì làm sao",
        "cargo test --workspace",
        "phiên bản v0.0.6",
    ] {
        assert!(!is_sensitive_text(s), "{s}");
    }
}

#[test]
fn her_override_applies_with_casing() {
    // Applying learned override makes future "her"/"Her"/"HER" emit "hẻ"/"Hẻ"/"HẺ".
    let mut cfg_with_ov = config_with_method(InputMethod::Telex);
    cfg_with_ov
        .vn_word_overrides
        .insert("her".to_string(), "hẻ".to_string());
    assert_eq!(TypingSession::preview_sequence(&cfg_with_ov, "her "), "hẻ ");
    assert_eq!(TypingSession::preview_sequence(&cfg_with_ov, "Her "), "Hẻ ");
    assert_eq!(TypingSession::preview_sequence(&cfg_with_ov, "HER "), "HẺ ");
}

#[test]
fn free_tone_allows_q_without_u_and_preserves_english() {
    let telex = AppConfig {
        free_tone: true,
        input_method: InputMethod::Telex,
        ..AppConfig::default()
    };
    assert_eq!(TypingSession::preview_sequence(&telex, "qar "), "qả ");
    assert_eq!(TypingSession::preview_sequence(&telex, "qowr "), "qở ");
    assert_eq!(TypingSession::preview_sequence(&telex, "Qar "), "Qả ");
    assert_eq!(TypingSession::preview_sequence(&telex, "test "), "test ");
    assert_eq!(
        TypingSession::preview_sequence(&telex, "windows "),
        "windows "
    );

    let vni = AppConfig {
        free_tone: true,
        input_method: InputMethod::Vni,
        ..AppConfig::default()
    };
    assert_eq!(TypingSession::preview_sequence(&vni, "qa3 "), "qả ");
    assert_eq!(TypingSession::preview_sequence(&vni, "qo73 "), "qở ");

    let strict = AppConfig {
        free_tone: false,
        input_method: InputMethod::Telex,
        ..AppConfig::default()
    };
    assert_ne!(TypingSession::preview_sequence(&strict, "qar "), "qả ");
}

#[test]
fn dynamic_output_charset_tcvn3_and_vni_windows() {
    let cfg = config_with_method(InputMethod::Telex);
    let mut session = TypingSession::new(&cfg);
    session.set_output_charset("VNI Windows");
    assert_eq!(session.output_charset(), "VNI Windows");
    let screen = type_str(&mut session, "vieetj ");
    let expected =
        convert_clipboard_text("việt ", "Unicode", "VNI Windows", CaseMode::Keep, false).unwrap();
    assert_eq!(screen, expected);

    session.reset();
    session.set_output_charset("TCVN3 (ABC)");
    let screen2 = type_str(&mut session, "vieetj ");
    let expected2 =
        convert_clipboard_text("việt ", "Unicode", "TCVN3 (ABC)", CaseMode::Keep, false).unwrap();
    assert_eq!(screen2, expected2);

    session.set_output_charset("Unicode");
    assert_eq!(session.output_charset(), "Unicode");
}

#[test]
fn english_grammar_and_autocorrect_checker() {
    use zgo_core::{autocorrect_english_word, check_english_text};

    assert_eq!(autocorrect_english_word("teh").as_deref(), Some("the"));
    assert_eq!(autocorrect_english_word("Teh").as_deref(), Some("The"));
    assert_eq!(autocorrect_english_word("TEH"), None); // keep acronyms
    assert_eq!(
        autocorrect_english_word("recieve").as_deref(),
        Some("receive")
    );
    assert_eq!(autocorrect_english_word("dont").as_deref(), Some("don't"));
    assert_eq!(autocorrect_english_word("hello"), None);

    let report = check_english_text("i recieve a apple. he are could of gone the the");
    assert!(!report.issues.is_empty());
    assert!(report.corrected_text.contains("I receive an apple."));
    assert!(report.corrected_text.contains("He is"));
    assert!(report.corrected_text.contains("could have"));
    assert!(report.corrected_text.contains("the"));
    assert!(!report.corrected_text.contains("the the"));
}

#[test]
fn harper_grammar_engine_and_ghost_v2_learning_helpers() {
    use zgo_core::{GrammarEngineMode, check_english_text_with_mode, shrink_suggestion};

    // 1. Harper-core offline grammar check
    let basic = check_english_text_with_mode(
        "This is an test. I recieve many messsages.",
        GrammarEngineMode::Basic,
    );
    assert!(!basic.issues.is_empty());

    let harper = check_english_text_with_mode(
        "This is an test. I recieve many messsages.",
        GrammarEngineMode::Harper,
    );
    assert!(
        !harper.issues.is_empty(),
        "harper should flag grammar/spelling"
    );
    assert_ne!(
        harper.corrected_text,
        "This is an test. I recieve many messsages."
    );

    // 2. Real-time word-pair learning
    let mut store = HabitStore::new_empty();
    store.learn_word_pair(Some("kiểm"), "định", 1_000);
    store.learn_word_pair(Some("kiểm"), "định", 2_000);
    store.learn_word_pair(Some("token"), "sk-1234567890abcdef", 3_000); // filtered secret
    let pred = store.predict("kiem ", 2_500);
    assert!(pred.is_some());
    assert!(store.words.keys().all(|k| !k.starts_with("sk-")));

    // 3. Tier-0 macro preview
    let macros = vec![MacroEntry {
        id: "m1".into(),
        trigger: ";rca".into(),
        replacement: "Phân tích nguyên nhân gốc rễ".into(),
        enabled: true,
    }];
    let m_pred = store
        .predict_with_macros("xin ;rca", &macros, 2_500)
        .unwrap();
    assert_eq!(m_pred.replace_len, 4);
    assert_eq!(m_pred.replacement, "Phân tích nguyên nhân gốc rễ");

    // 4. Zero-flicker diacritic-tolerant shrink
    let sug = GhostSuggestion {
        suffix: "kiểm tra lỗi".into(),
        replace_len: 0,
        replacement: "kiểm tra lỗi".into(),
    };
    let shrunk = shrink_suggestion(&sug, "kiem ").unwrap();
    assert_eq!(shrunk.suffix, "tra lỗi");
    assert_eq!(shrunk.replace_len, 5);
    assert_eq!(shrunk.replacement, "kiểm tra lỗi");
    assert!(shrink_suggestion(&sug, "xyz").is_none());
}

#[test]
fn ghost_is_confident_language_aware_and_learns_from_rejection() {
    use zgo_core::split_first_word;
    let mut store = HabitStore::new_empty();
    let sug = |store: &HabitStore, line: &str| {
        store
            .predict(line, 1_000)
            .map(|s| (s.suffix, s.replace_len, s.replacement))
    };
    let plain = |t: &str| Some((t.to_string(), 0, t.to_string()));

    // Ambiguous short prefixes stay quiet; Vietnamese lines never get English completions.
    assert_eq!(sug(&store, "to"), None);
    assert_eq!(sug(&store, "tra"), None);
    assert_eq!(sug(&store, "toi"), None);
    assert_eq!(sug(&store, "để trans"), None);

    // Everyday compounds, accented and unaccented.
    assert_eq!(sug(&store, "công"), plain(" việc"));
    assert_eq!(sug(&store, "được "), plain("không"));
    assert_eq!(sug(&store, "công ty "), plain("cổ phần"));
    assert_eq!(sug(&store, "hợp đồng lao độ"), plain("ng"));
    assert_eq!(
        sug(&store, "Trien kh"),
        Some(("ai".into(), 8, "Triển khai".into()))
    );
    // English keeps working in English lines.
    assert_eq!(sug(&store, "transac"), plain("tion"));

    // One sighting is not a habit, two are.
    store.learn_word_pair(Some("gặp"), "Khánh", 900);
    assert_eq!(sug(&store, "gặp Kh"), plain("ó khăn"));
    store.learn_word_pair(Some("gặp"), "Khánh", 950);
    assert_eq!(sug(&store, "gặp Kh"), plain("ánh"));

    // Typing over the same visible suggestion three times mutes it.
    let shown = store.predict("được ", 1_000).unwrap();
    for _ in 0..3 {
        assert_eq!(sug(&store, "được "), plain("không"));
        store.note_ghost_outcome(&shown, false);
    }
    assert_ne!(sug(&store, "được "), plain("không"));

    // Word-by-word acceptance.
    let long = GhostSuggestion {
        suffix: "tra lỗi hệ thống".into(),
        replace_len: 5,
        replacement: "kiểm tra lỗi hệ thống".into(),
    };
    let first = split_first_word(&long).unwrap();
    assert_eq!(
        (first.replacement.as_str(), first.replace_len),
        ("kiểm tra", 5)
    );
    let macro_preview = GhostSuggestion {
        suffix: " → xin chào".into(),
        replace_len: 3,
        replacement: "xin chào".into(),
    };
    assert_eq!(split_first_word(&macro_preview), None);

    // The last word is accepted whole, whether it completes a typed word or follows a space.
    for (suffix, replacement, replace_len) in [("tra", "tra", 0), ("ình", "trình", 2)] {
        let last = GhostSuggestion {
            suffix: suffix.into(),
            replacement: replacement.into(),
            replace_len,
        };
        assert_eq!(split_first_word(&last), Some(last));
    }
}

#[test]
fn backspace_over_the_space_brings_back_the_vietnamese_form() {
    let cfg = config_with_method(InputMethod::Telex);
    for (typed, kept, vietnamese) in [
        ("kas", "kas ", "ká"),
        ("Kas", "Kas ", "Ká"),
        ("KAS", "KAS ", "KÁ"),
    ] {
        let mut session = TypingSession::new(&cfg);
        let mut screen = type_str(&mut session, typed);
        assert_eq!(screen, vietnamese);
        press(&mut session, &mut screen, SessionKey::Space);
        assert_eq!(screen, kept);
        press(&mut session, &mut screen, SessionKey::Backspace);
        assert_eq!(screen, vietnamese);
        assert_eq!(session.current_line(), vietnamese);
        // The choice holds when the word ends again, and deleting that space is an ordinary delete.
        press(&mut session, &mut screen, SessionKey::Space);
        assert_eq!(screen, format!("{vietnamese} "));
        press(&mut session, &mut screen, SessionKey::Backspace);
        assert_eq!(screen, vietnamese);
        press(&mut session, &mut screen, SessionKey::Backspace);
        assert_eq!(screen.chars().count(), 1);
    }
}

#[test]
fn the_word_brought_back_can_be_edited_further() {
    let cfg = config_with_method(InputMethod::Telex);
    let mut session = TypingSession::new(&cfg);
    // Typing on goes as if the space had never been there, and punctuation and Enter keep it.
    for more in ["f", "s", "n", "\x08"] {
        let direct = type_str(&mut session, &format!("kas{more}"));
        session.reset();
        assert_eq!(type_str(&mut session, &format!("kas \x08{more}")), direct);
        session.reset();
    }
    session.reset();
    assert_eq!(type_str(&mut session, "kas \x08, "), "ká, ");
    session.reset();
    assert_eq!(type_str(&mut session, "kas \x08\n"), "ká\n");
    session.reset();
    // It applies to one word only.
    assert_eq!(type_str(&mut session, "kas \x08 kas "), "ká kas ");
}

#[test]
fn backspace_over_the_space_leaves_other_words_alone() {
    let cfg = config_with_method(InputMethod::Telex);
    for (typed, expected) in [
        ("test \x08", "test"),
        ("windows \x08", "windows"),
        ("facebook \x08", "facebook"),
        ("her \x08", "her"),
        ("nhaf \x08", "nhà"),
        // Two spaces: only the last one goes.
        ("kas  \x08", "kas "),
        ("kas. \x08", "kas."),
    ] {
        let mut session = TypingSession::new(&cfg);
        assert_eq!(type_str(&mut session, typed), expected, "{typed:?}");
    }
}

#[test]
fn swapped_neighbour_keys_are_fixed_when_the_word_ends() {
    let telex = config_with_method(InputMethod::Telex);
    for (typed, expected) in [
        ("nawgn ", "năng "),
        ("Nawgn ", "Năng "),
        ("NAWGN ", "NĂNG "),
        ("thuowgn ", "thương "),
        ("dduowgnf ", "đường "),
        ("tieegns ", "tiếng "),
        ("htuowng ", "thương "),
        ("nawgn.", "năng. "),
        ("thwur ", "thử "),
        ("thwus ", "thứ "),
        ("nhwung ", "nhưng "),
        ("nawgn\n", "năng\n"),
        ("tooi nawgn dduwowcj ", "tôi năng được "),
    ] {
        let mut session = TypingSession::new(&telex);
        assert_eq!(type_str(&mut session, typed), expected, "{typed:?}");
    }
    let mut session = TypingSession::new(&config_with_method(InputMethod::Vni));
    assert_eq!(type_str(&mut session, "na8gn "), "năng ");
}

#[test]
fn swapped_key_fix_never_touches_plain_text_or_known_words() {
    let cfg = config_with_method(InputMethod::Telex);
    for typed in [
        "tmux ", "lsof ", "cron ", "href ", "objs ", "gti ", "khogn ", "nginx ", "kubectl ",
        "status ", "github ", "wuhan ", "awk ", "gawk ", "kas ", "windows ", "dns ", "https ",
    ] {
        let mut session = TypingSession::new(&cfg);
        assert_eq!(type_str(&mut session, typed), typed);
    }
    let off = AppConfig {
        fix_swapped_keys: false,
        ..cfg
    };
    let mut session = TypingSession::new(&off);
    assert_eq!(type_str(&mut session, "nawgn "), "nawgn ");
}

#[test]
fn a_tone_undone_by_its_second_key_stays_undone() {
    let cfg = config_with_method(InputMethod::Telex);
    for (typed, expected) in [
        ("terr ", "ter "),
        ("Terr ", "Ter "),
        ("error ", "error "),
        ("purr ", "purr "),
        ("tarr ", "tar "),
    ] {
        let mut session = TypingSession::new(&cfg);
        assert_eq!(type_str(&mut session, typed), expected, "{typed:?}");
    }
}

#[test]
fn toggle_gives_back_the_keys_of_a_fixed_word() {
    let cfg = config_with_method(InputMethod::Telex);
    let mut session = TypingSession::new(&cfg);
    let mut screen = type_str(&mut session, "nawgn ");
    let action = session.toggle_raw_composed();
    apply_action(&mut screen, SessionKey::Boundary, action);
    assert_eq!(screen, "nawgn ");
}

fn assert_typed(method: InputMethod, cases: &[(&str, &str)]) {
    let mut cfg = config_with_method(method);
    cfg.auto_space_punctuation = false;
    for (typed, expected) in cases {
        let mut session = TypingSession::new(&cfg);
        assert_eq!(type_str(&mut session, typed), *expected, "{typed:?}");
    }
}

#[test]
fn a_mark_typed_after_deleting_the_separator_changes_the_word() {
    assert_typed(
        InputMethod::Telex,
        &[
            ("vieetj \x08s ", "viết "),
            ("vieetj.\x08s", "viết"),
            ("Vieetj \x08s", "Viết"),
            ("vieetj \x08z ", "viêt "),
            ("khong \x08o ", "không "),
            ("nawgn \x08s ", "nắng "),
            ("vieetj x\x08\x08s ", "viết "),
            ("ca \x08os ", "cáo "),
            ("vieej \x08t ", "việt "),
        ],
    );
    assert_typed(InputMethod::Vni, &[("vie6t5 \x081 ", "viết ")]);
}

#[test]
fn other_keys_after_deleting_the_separator_are_only_appended() {
    assert_typed(
        InputMethod::Telex,
        &[
            ("vieetj \x08nam ", "việtnam "),
            ("vieetj  \x08s ", "việt s "),
            ("the \x08s ", "thes "),
            ("test \x08s ", "tests "),
            ("vieetj \x08\x08s", "việs"),
        ],
    );
}

#[test]
fn removing_the_tone_keeps_the_word_when_it_ends() {
    assert_typed(
        InputMethod::Telex,
        &[
            ("vieetjz ", "viêt "),
            ("vieetjz.", "viêt."),
            ("vieetjz\n", "viêt\n"),
            ("vietjz ", "viet "),
            ("Vieetjz ", "Viêt "),
            ("vieetz ", "vieetz "),
            ("jazz quiz waltz ", "jazz quiz waltz "),
        ],
    );
    assert_typed(InputMethod::Vni, &[("vie6t50 ", "viêt ")]);
}

#[test]
fn rescue_turns_an_english_word_into_vietnamese() {
    let cfg = config_with_method(InputMethod::Telex);
    for (typed, then, expected) in [("test ", "", "tét "), ("test", " ", "tét ")] {
        let mut session = TypingSession::new(&cfg);
        let mut screen = type_str(&mut session, typed);
        assert_eq!(screen, typed);
        let action = session.rescue_last_word();
        apply_action(&mut screen, SessionKey::Boundary, action);
        if !then.is_empty() {
            press(&mut session, &mut screen, SessionKey::Space);
        }
        assert_eq!(screen, expected);
    }
    let mut session = TypingSession::new(&cfg);
    type_str(&mut session, "windows ");
    assert_eq!(session.rescue_last_word(), SessionAction::PassThrough);
}

#[test]
fn smart_case_preserves_acronyms_codes_and_cycles() {
    use zgo_core::{SmartCaseMode, convert_smart_case, cycle_smart_case};

    // 1. Lowercase technical phrase -> Upper -> Lower -> Title -> Upper
    let input = "bản vẽ pdf sus304 hđmb al rc";
    let (s1, m1) = cycle_smart_case(input, None);
    assert_eq!(m1, SmartCaseMode::Upper);
    assert_eq!(s1, "BẢN VẼ PDF SUS304 HĐMB AL RC");

    let (s2, m2) = cycle_smart_case(&s1, Some(m1));
    assert_eq!(m2, SmartCaseMode::Lower);
    assert_eq!(s2, "bản vẽ PDF SUS304 HĐMB AL RC");

    let (s3, m3) = cycle_smart_case(&s2, Some(m2));
    assert_eq!(m3, SmartCaseMode::Title);
    assert_eq!(s3, "Bản Vẽ PDF SUS304 HĐMB AL RC");

    let (s4, m4) = cycle_smart_case(&s3, Some(m3));
    assert_eq!(m4, SmartCaseMode::Upper);
    assert_eq!(s4, "BẢN VẼ PDF SUS304 HĐMB AL RC");

    // 2. All-uppercase Vietnamese sentence starts cycling at Lower while preserving codes
    let all_up = "HỢP ĐỒNG MUA BÁN THÉP SUS304 VÀ NHÔM AL TẠI TPHCM";
    let (down, dm) = cycle_smart_case(all_up, None);
    assert_eq!(dm, SmartCaseMode::Lower);
    assert_eq!(down, "hợp đồng mua bán thép SUS304 và nhôm AL tại TPHCM");

    // 3. Slash/amp pairs & hyphenated/slashed alphanumeric codes
    assert_eq!(
        convert_smart_case(
            "hồ sơ co/cq và r&d hđmb/2026 sus304-2b",
            SmartCaseMode::Lower
        ),
        "hồ sơ CO/CQ và R&D HĐMB/2026 SUS304-2B"
    );
    assert_eq!(
        convert_smart_case(
            "hồ sơ co/cq và r&d hđmb/2026 sus304-2b",
            SmartCaseMode::Title
        ),
        "Hồ Sơ CO/CQ Và R&D HĐMB/2026 SUS304-2B"
    );

    // 4. Deliberate uppercase ambiguous acronyms preserved in mixed-case sentences
    assert_eq!(
        convert_smart_case("Đèn LED và RAM cho hệ thống IT", SmartCaseMode::Lower),
        "đèn LED và RAM cho hệ thống IT"
    );
    assert_eq!(
        convert_smart_case("Đèn LED và RAM cho hệ thống IT", SmartCaseMode::Title),
        "Đèn LED Và RAM Cho Hệ Thống IT"
    );

    // 5. Vietnamese diacritics & ordinary words must NOT be forced uppercase
    assert_eq!(
        convert_smart_case("CÓ ĐÃ DO IT HELLO SOFTWARE ZALO TIKI", SmartCaseMode::Lower),
        "có đã do it hello software zalo tiki"
    );
    assert_eq!(
        convert_smart_case("đường ước ộ", SmartCaseMode::Upper),
        "ĐƯỜNG ƯỚC Ộ"
    );
    assert_eq!(
        convert_smart_case("ĐƯỜNG ƯỚC Ộ", SmartCaseMode::Title),
        "Đường Ước Ộ"
    );
}

#[test]
fn smart_case_typing_target_word_and_sentence() {
    use zgo_core::{SmartCaseMode, SmartCaseTarget, cycle_smart_case, find_smart_case_range};

    // Word at end of cursor (no trailing space).
    let line_word = "Câu một. hôm nay trời đẹp";
    let (ws, we, wk) = find_smart_case_range(line_word).expect("word target");
    assert_eq!(wk, SmartCaseTarget::Word);
    assert_eq!(&line_word[ws..we], "đẹp");

    // Sentence after space (ONLY the current sentence, keeping decimals intact).
    let line_sent = "Câu một. giá là 3.5 triệu đồng ";
    let (ss, se, sk) = find_smart_case_range(line_sent).expect("sentence target");
    assert_eq!(sk, SmartCaseTarget::Sentence);
    assert_eq!(&line_sent[ss..se], "giá là 3.5 triệu đồng");

    // Starting a new sentence after ". " or empty line -> None (lets literal 'A' type).
    assert_eq!(find_smart_case_range("Câu một. "), None);
    assert_eq!(find_smart_case_range(""), None);
    assert_eq!(find_smart_case_range("   "), None);

    // Continuous cycle: Upper -> Lower -> Title -> Upper.
    let (c1, m1) = cycle_smart_case("trời đẹp", None);
    assert_eq!((c1.as_str(), m1), ("TRỜI ĐẸP", SmartCaseMode::Upper));
    let (c2, m2) = cycle_smart_case(&c1, Some(m1));
    assert_eq!((c2.as_str(), m2), ("trời đẹp", SmartCaseMode::Lower));
    let (c3, m3) = cycle_smart_case(&c2, Some(m2));
    assert_eq!((c3.as_str(), m3), ("Trời Đẹp", SmartCaseMode::Title));
    let (c4, m4) = cycle_smart_case(&c3, Some(m3));
    assert_eq!((c4.as_str(), m4), ("TRỜI ĐẸP", SmartCaseMode::Upper));
}

#[test]
fn custom_hotkey_normalization_and_conflict_detection() {
    use zgo_core::{find_hotkey_conflicts, normalize_hotkey_slug};

    assert_eq!(
        normalize_hotkey_slug("alt_ctrl_shift_k").as_deref(),
        Some("ctrl_alt_shift_k")
    );
    assert_eq!(
        normalize_hotkey_slug("ctrl_shift_f8").as_deref(),
        Some("ctrl_shift_f8")
    );
    assert_eq!(
        normalize_hotkey_slug("alt_shift_space").as_deref(),
        Some("alt_shift_space")
    );
    assert_eq!(normalize_hotkey_slug("none").as_deref(), Some("none"));
    assert_eq!(normalize_hotkey_slug("a"), None);
    assert_eq!(normalize_hotkey_slug("ctrl_ctrl_a"), None);

    let conflicts = find_hotkey_conflicts(&[
        ("search", "alt_shift_space"),
        ("capture", "ctrl_shift_s"),
        ("dup", "shift_alt_space"),
        ("off1", "none"),
        ("off2", "none"),
    ]);
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].0, "search");
    assert_eq!(conflicts[0].1, "dup");
    assert_eq!(conflicts[0].2, "alt_shift_space");

    let mut cfg = AppConfig {
        search_hotkey: "ctrl_shift_f9".to_string(),
        toggle_hotkey_custom: "alt_shift_k".to_string(),
        ..Default::default()
    };
    cfg.sanitize();
    assert_eq!(cfg.search_hotkey, "ctrl_shift_f9");
    assert_eq!(cfg.toggle_hotkey_custom, "alt_shift_k");
}

#[test]
fn remote_desktop_wildcard_exclusion_and_schema_v2_migration() {
    let mut old: AppConfig = serde_json::from_value(json!({
        "schema_version": 1,
        "excluded_apps": ["mstsc.exe"]
    }))
    .unwrap();
    old.sanitize();
    assert!(old.is_excluded_app("UltraViewer_Desktop.exe"));
    assert!(old.is_excluded_app("SkyPC-2.4.exe"));
    assert!(old.is_excluded_app("C:\\Program Files\\UltraViewer\\UltraViewer_Service.exe"));
    assert!(old.is_excluded_app("com.skypc.viewer"));
    assert!(old.is_excluded_app("com.carriez.rustdesk"));
    assert!(!old.is_excluded_app("chrome.exe"));
    assert!(old.process_remote_keys);
    assert!(old.tray_click_toggle);
    assert!(old.smart_brackets_enabled);
    assert!(old.auto_space_punctuation);
    assert_eq!(old.smart_case_hotkey, "ctrl_shift_a");
}

#[test]
fn ota_redirect_tag_parser_and_direct_fallback() {
    use zgo_core::{OtaStatus, build_direct_ota_status, parse_release_tag_from_url};

    assert_eq!(
        parse_release_tag_from_url(
            "https://github.com/magicxlll/zGo/releases/tag/v0.0.21",
            "magicxlll/zGo"
        ),
        Some("v0.0.21".to_string())
    );
    assert_eq!(
        parse_release_tag_from_url(
            "https://github.com/magicxlll/zGo/releases/tag/v0.0.21?ref=ota",
            "magicxlll/zGo"
        ),
        Some("v0.0.21".to_string())
    );
    assert_eq!(
        parse_release_tag_from_url(
            "http://github.com/magicxlll/zGo/releases/tag/v0.0.21",
            "magicxlll/zGo"
        ),
        None
    );
    assert_eq!(
        parse_release_tag_from_url(
            "https://evil.example/magicxlll/zGo/releases/tag/v0.0.21",
            "magicxlll/zGo"
        ),
        None
    );
    assert_eq!(
        parse_release_tag_from_url(
            "https://github.com/other/repo/releases/tag/v0.0.21",
            "magicxlll/zGo"
        ),
        None
    );

    match build_direct_ota_status("magicxlll/zGo", "v0.0.21", "0.0.20", "zgo-x64.exe") {
        OtaStatus::UpdateAvailable { release, .. } => {
            assert_eq!(release.version, "0.0.21");
            assert_eq!(release.tag, "v0.0.21");
            assert_eq!(
                release.asset.as_ref().map(|a| a.url.as_str()),
                Some("https://github.com/magicxlll/zGo/releases/download/v0.0.21/zgo-x64.exe")
            );
            assert_eq!(
                release.sha256sums_url.as_deref(),
                Some("https://github.com/magicxlll/zGo/releases/download/v0.0.21/SHA256SUMS.txt")
            );
        }
        other => panic!("expected UpdateAvailable, got {other:?}"),
    }

    assert!(matches!(
        build_direct_ota_status("magicxlll/zGo", "v0.0.20", "0.0.20", "zgo-x64.exe"),
        OtaStatus::UpToDate { .. }
    ));
}

#[test]
fn smart_brackets_autopair_overtype_tab_exit_and_backspace() {
    let cfg = AppConfig::default();

    // Auto-pair + Tab quick-exit
    let mut session = TypingSession::new(&cfg);
    let (screen, caret) = type_with_cursor(&mut session, "(hello\t world");
    assert_eq!(screen, "(hello) world");
    assert_eq!(caret, screen.chars().count());

    // Vietnamese word finalized before opening bracket
    let mut session = TypingSession::new(&cfg);
    let (screen, caret) = type_with_cursor(&mut session, "vieetj(");
    assert_eq!(screen, "việt()");
    assert_eq!(caret, 5); // between '(' and ')'

    // Overtype closing bracket/quote
    let mut session = TypingSession::new(&cfg);
    let (screen, caret) = type_with_cursor(&mut session, "\"xin chaof\"");
    assert_eq!(screen, "\"xin chào\"");
    assert_eq!(caret, screen.chars().count());

    // Empty pair Backspace deletes both chars
    let mut session = TypingSession::new(&cfg);
    let (screen, caret) = type_with_cursor(&mut session, "(\x08");
    assert_eq!(screen, "");
    assert_eq!(caret, 0);

    // Contraction guard: don't must NOT auto-close apostrophe
    let mut en_cfg = AppConfig {
        enabled: false,
        ..AppConfig::default()
    };
    en_cfg.sanitize();
    let mut session = TypingSession::new(&en_cfg);
    let (screen, caret) = type_with_cursor(&mut session, "don't");
    assert_eq!(screen, "don't");
    assert_eq!(caret, 5);

    // Disabled inside CodeTerminal profile
    let mut session = TypingSession::new(&cfg);
    session.set_policy(InputPolicy::resolve(
        &cfg,
        AppProfile::CodeTerminal,
        &FieldHints::default(),
    ));
    session.set_profile(AppProfile::CodeTerminal);
    let (screen, caret) = type_with_cursor(&mut session, "(");
    assert_eq!(screen, "(");
    assert_eq!(caret, 1);

    // Yields '[' when Vietnamese bracket keys mode is active
    let vn_brackets_cfg = AppConfig {
        brackets: true,
        ..AppConfig::default()
    };
    let mut session = TypingSession::new(&vn_brackets_cfg);
    let (screen, _) = type_with_cursor(&mut session, "[");
    assert_eq!(screen, "ơ");
}

#[test]
fn auto_space_punctuation_with_smart_guards() {
    let cfg = AppConfig::default();

    // Adds single space after comma/period and swallows manual duplicate space
    let mut session = TypingSession::new(&cfg);
    let (screen, _) = type_with_cursor(&mut session, "xin chaof, thees giois. tot");
    assert_eq!(screen, "xin chào, thế giói. tot");

    // Ellipsis collapses auto-space cleanly
    let mut session = TypingSession::new(&cfg);
    let (screen, _) = type_with_cursor(&mut session, "cho... ");
    assert_eq!(screen, "cho... ");

    // Decimals, versions, emails, and URLs are preserved without spaces
    for token in ["3.14", "1,000", "v0.0.19", "user@gmail.com"] {
        let mut session = TypingSession::new(&AppConfig {
            enabled: false,
            ..AppConfig::default()
        });
        let (screen, _) = type_with_cursor(&mut session, token);
        assert_eq!(screen, token, "token={token}");
    }

    // Browser omnibox preserves domains without space
    let mut session = TypingSession::new(&AppConfig {
        enabled: false,
        ..AppConfig::default()
    });
    session.set_profile(AppProfile::BrowserOmnibox);
    let (screen, _) = type_with_cursor(&mut session, "google.com");
    assert_eq!(screen, "google.com");

    // Closing bracket absorbs auto-space before closer
    let mut session = TypingSession::new(&cfg);
    let (screen, _) = type_with_cursor(&mut session, "(a,)");
    assert_eq!(screen, "(a,)");

    // Disabled in CodeTerminal and CadClipboard profiles
    for prof in [AppProfile::CodeTerminal, AppProfile::CadClipboard] {
        let mut session = TypingSession::new(&cfg);
        session.set_profile(prof);
        let (screen, _) = type_with_cursor(&mut session, "a,b");
        assert_eq!(screen, "a,b", "profile={prof:?}");
    }

    // Respects setting toggle off
    let off_cfg = AppConfig {
        auto_space_punctuation: false,
        ..AppConfig::default()
    };
    let mut session = TypingSession::new(&off_cfg);
    let (screen, _) = type_with_cursor(&mut session, "a,b");
    assert_eq!(screen, "a,b");
}

#[test]
fn free_tone_nonsense_words_and_double_z_restore() {
    let telex = AppConfig {
        free_tone: true,
        input_method: InputMethod::Telex,
        ..AppConfig::default()
    };
    for (typed, expected) in [
        ("Atus", "Atú"),
        ("Atus ", "Atú "),
        ("Atusz", "Atu"),
        ("Atusz ", "Atu "),
        ("Atuszz", "Atus"),
        ("Atuszz ", "Atus "),
        ("atus ", "atú "),
        ("ATUS ", "ATÚ "),
        ("Atuns ", "Atún "),
        ("Atunszz ", "Atuns "),
        ("Atus\x08", "At"),
        ("banszz ", "bans "),
        ("vieetjzz ", "vieetj "),
    ] {
        let mut session = TypingSession::new(&telex);
        assert_eq!(type_str(&mut session, typed), expected, "telex {typed:?}");
    }

    let vni = AppConfig {
        free_tone: true,
        input_method: InputMethod::Vni,
        ..AppConfig::default()
    };
    for (typed, expected) in [("Atu1", "Atú"), ("Atu10", "Atu"), ("Atu100", "Atu1")] {
        let mut session = TypingSession::new(&vni);
        assert_eq!(type_str(&mut session, typed), expected, "vni {typed:?}");
    }
}

#[test]
fn terminals_start_in_english_without_leaking_it_to_other_apps() {
    let mut before = None;
    let mut switch = |from, to, current, remembered| {
        zgo_core::language_on_app_switch(from, to, current, remembered, &mut before)
    };
    // A remembered Vietnamese does not win over the default.
    assert!(!switch(
        "chrome.exe",
        "WindowsTerminal.exe",
        true,
        Some(true)
    ));
    assert!(!switch("windowsterminal.exe", "cmd.exe", false, None));
    // An application never seen before goes on with what was used before the terminal.
    assert!(switch("cmd.exe", "notepad.exe", false, None));
    assert!(!switch("notepad.exe", "excel.exe", true, Some(false)));
    assert!(!switch("excel.exe", "paint.exe", false, None));
    // IDEs hold prose too, so they keep their own language.
    assert!(switch("paint.exe", "code.exe", false, Some(true)));
}
