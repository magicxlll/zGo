use zgo_core::{
    convert_code_table, dictionary_len, remove_marks, to_capitalize, to_lowercase,
    to_sentence_case, to_uppercase, CodeTable, DictionaryStyle, EngineSettings, HookCodeState,
    InputAction, InputEvent, InputMethod, InputSession, LogicalKey,
};

fn type_str(session: &mut InputSession, input: &str) -> String {
    let mut doc = String::new();
    for ch in input.chars() {
        let ev = match ch {
            ' ' => InputEvent::from_key(LogicalKey::Space, false),
            '\n' => InputEvent::from_key(LogicalKey::Enter, false),
            '\x08' => InputEvent::from_key(LogicalKey::Backspace, false),
            other => InputEvent::from_char(other),
        };
        match session.handle(&ev) {
            InputAction::PassThrough => match ch {
                '\x08' => {
                    doc.pop();
                }
                other => doc.push(other),
            },
            InputAction::Consume => {}
            InputAction::Replace {
                backspaces, text, ..
            } => {
                for _ in 0..backspaces {
                    doc.pop();
                }
                doc.push_str(&text);
            }
            InputAction::Commit { text } => doc.push_str(&text),
            InputAction::Reset => {
                if ch != '\x08' {
                    doc.push(ch);
                }
            }
        }
    }
    doc
}

#[test]
fn telex_and_vni_basic_transforms() {
    let mut telex = InputSession::new(InputMethod::Telex, CodeTable::Unicode);
    assert_eq!(type_str(&mut telex, "truowngf "), "trường ");
    assert_eq!(type_str(&mut telex, "ddi "), "đi ");
    assert_eq!(type_str(&mut telex, "dddi "), "ddi ");
    assert_eq!(type_str(&mut telex, "nguowif "), "người ");

    let mut vni = InputSession::new(InputMethod::Vni, CodeTable::Unicode);
    assert_eq!(type_str(&mut vni, "truo7ng2 "), "trường ");
    assert_eq!(type_str(&mut vni, "d9i "), "đi ");
    assert_eq!(type_str(&mut vni, "Vie6t5 "), "Việt ");
}

#[test]
fn orthography_modern_vs_old() {
    let modern_cfg = EngineSettings {
        use_modern_orthography: true,
        ..Default::default()
    };
    let mut modern = InputSession::with_settings(modern_cfg);
    assert_eq!(type_str(&mut modern, "hoaf "), "hoà ");
    assert_eq!(type_str(&mut modern, "thuyr "), "thuỷ ");
    assert_eq!(type_str(&mut modern, "tuys "), "tuý ");

    let old_cfg = EngineSettings {
        use_modern_orthography: false,
        ..Default::default()
    };
    let mut old = InputSession::with_settings(old_cfg);
    assert_eq!(type_str(&mut old, "hoaf "), "hòa ");
    assert_eq!(type_str(&mut old, "thuyr "), "thủy ");
    assert_eq!(type_str(&mut old, "tuys "), "túy ");
}

#[test]
fn quick_telex_and_quick_consonants() {
    let mut session = InputSession::default();
    assert_eq!(type_str(&mut session, "ccao "), "chao ");
    assert_eq!(type_str(&mut session, "kko "), "kho ");

    let qc = EngineSettings {
        quick_start_consonant: true,
        quick_end_consonant: true,
        ..Default::default()
    };
    let mut s_qc = InputSession::with_settings(qc);
    assert_eq!(type_str(&mut s_qc, "fai "), "phai ");
    assert_eq!(type_str(&mut s_qc, "ag "), "ang ");
}

#[test]
fn auto_caps_sentence_and_macros() {
    let cfg = EngineSettings {
        upper_case_first_char: true,
        auto_caps_macro: true,
        ..Default::default()
    };
    let mut session = InputSession::with_settings(cfg);
    session.macros_mut().add_macro("gv", "giảng viên");

    assert_eq!(type_str(&mut session, "chao. ban "), "chao. Ban ");
    assert_eq!(type_str(&mut session, "gv "), "giảng viên ");
    assert_eq!(type_str(&mut session, "Gv "), "Giảng viên ");
    assert_eq!(type_str(&mut session, "GV "), "GIẢNG VIÊN ");

    let exported = session.macros().export_txt();
    assert!(exported.contains("gv:giảng viên"));
}

#[test]
fn undo_and_backspace_across_word_boundary() {
    let mut session = InputSession::default();
    let cfg = session.settings().clone();
    assert_eq!(type_str(&mut session, "vieetj"), "việt");
    assert!(session.engine().can_undo_typing(&cfg));

    let mut engine = session.engine().clone();
    let res = engine.undo_typing(&cfg);
    assert_eq!(res.state, HookCodeState::Restore);
    let raw = zgo_core::data::encode_word(&res.output_chars, CodeTable::Unicode);
    assert_eq!(raw, "vieetj");

    // Typing "banj " then hitting backspace returns into the word
    let mut s2 = InputSession::default();
    assert_eq!(type_str(&mut s2, "banj "), "bạn ");
    assert_eq!(
        s2.handle(&InputEvent::from_key(LogicalKey::Backspace, false)),
        InputAction::PassThrough
    );
    assert_eq!(s2.current_word(), "bạn");
}

#[test]
fn peek_never_mutates_session() {
    let mut session = InputSession::default();
    let _ = session.handle(&InputEvent::from_char('t'));
    let _ = session.handle(&InputEvent::from_char('r'));
    let _ = session.handle(&InputEvent::from_char('u'));
    let _ = session.handle(&InputEvent::from_char('o'));

    let word_before = session.current_word();
    let w_event = InputEvent::from_char('w');
    let p1 = session.peek(&w_event);
    let p2 = session.peek(&w_event);
    assert_eq!(p1, p2);
    assert_eq!(session.current_word(), word_before);

    let real = session.handle(&w_event);
    assert_eq!(real, p1);
    assert_eq!(session.current_word(), "trươ");
}

#[test]
fn all_five_code_tables_and_case_converters() {
    let sample = "Tiếng Việt Đẹp";
    for table in [
        CodeTable::UnicodeCompound,
        CodeTable::Tcvn3,
        CodeTable::VniWindows,
        CodeTable::Cp1258,
    ] {
        let encoded = convert_code_table(sample, CodeTable::Unicode, table);
        assert_ne!(encoded, sample);
        let decoded = convert_code_table(&encoded, table, CodeTable::Unicode);
        assert_eq!(decoded, sample, "roundtrip failed for {table:?}");
    }

    assert_eq!(remove_marks("Tiếng Việt Đẹp"), "Tieng Viet Dep");
    assert_eq!(to_uppercase("tiếng việt"), "TIẾNG VIỆT");
    assert_eq!(to_lowercase("TIẾNG VIỆT"), "tiếng việt");
    assert_eq!(to_capitalize("tiếng việt đẹp"), "Tiếng Việt Đẹp");
    assert_eq!(
        to_sentence_case("chào bạn. khỏe không?"),
        "Chào bạn. Khỏe không?"
    );
}

#[test]
fn embedded_fst_dictionaries_and_scancodes() {
    assert!(dictionary_len(DictionaryStyle::DauMoi) > 5000);
    assert!(dictionary_len(DictionaryStyle::DauCu) > 5000);
    assert!(zgo_core::dictionary::contains_word_alloc(
        "thuỷ",
        DictionaryStyle::DauMoi
    ));
    assert!(zgo_core::dictionary::contains_word_alloc(
        "thủy",
        DictionaryStyle::DauCu
    ));

    // Windows PS/2 Set 1 physical scancode 0x15 = US 'y' key (QWERTZ 'z' still produces 'y')
    assert_eq!(
        LogicalKey::from_windows_scancode(0x15, false, false),
        LogicalKey::Char('y')
    );
    assert_eq!(
        LogicalKey::from_windows_scancode(0x10, false, false),
        LogicalKey::Char('q')
    );
    assert_eq!(
        LogicalKey::from_windows_scancode(0x4B, true, false),
        LogicalKey::ArrowLeft
    );
}
