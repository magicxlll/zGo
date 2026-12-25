use std::path::Path;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde_json::json;
use zgo_core::{
    AppConfig, CaseMode, InputMethod, MacroEntry, SessionAction, SessionKey, ThemeMode,
    ToggleHotkey, TypingSession, charset_names, convert_clipboard_text, minimal_char_diff,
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
    }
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
    assert_eq!(TypingSession::preview_sequence(&cfg, "w"), "ư");
    assert_eq!(TypingSession::preview_sequence(&cfg, "W"), "Ư");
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
    assert!(partial.uses_shift_left("CHROME.EXE"));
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
        // Sanity bound in debug builds is generous; release runs much faster (< 5 µs/key).
        if !cfg!(debug_assertions) {
            assert!(avg_us < 5.0, "release latency too high: {avg_us:.2} µs/key");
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
            assert!(avg_us < 5.0, "release latency too high: {avg_us:.2} µs/key");
        }
    }
}
