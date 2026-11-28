use std::sync::atomic::Ordering;

use zgo_core::InputMethod;
use zgo_tsf::guids::{
    CLSID_ZGO_TEXT_SERVICE, GUID_ZGO_DISPLAY_ATTRIBUTE_INPUT, GUID_ZGO_PRESERVED_KEY_TOGGLE,
    GUID_ZGO_PRESERVED_KEY_TRANSLATE, GUID_ZGO_PROFILE_VI,
};
use zgo_tsf::ipc::{
    decode_pipe_frame, encode_pipe_frame, AppRule, IpcCommand, PipeFrameError, PresentationMode,
    SharedConfigSnapshot, ShmConfigBuffer, ShmError, UiaControlKind, UnderlineStyle,
};
use zgo_tsf::{RawWinKeyEvent, TsfEditPlan, TsfSessionController};

fn sc(scancode: u16, shift: bool) -> RawWinKeyEvent {
    RawWinKeyEvent::from_scancode(0, scancode, false, shift, false, false)
}

fn type_sequence(ctrl: &mut TsfSessionController, seq: &[RawWinKeyEvent]) -> Vec<TsfEditPlan> {
    let mut plans = Vec::new();
    for &ev in seq {
        if ctrl.on_test_key_down(ev) {
            plans.push(ctrl.on_key_down(ev));
        } else {
            plans.push(TsfEditPlan::PassThrough);
        }
    }
    plans
}

// PS/2 Set 1 scan codes for "truowngf "
const SC_T: u16 = 0x14;
const SC_R: u16 = 0x13;
const SC_U: u16 = 0x16;
const SC_O: u16 = 0x18;
const SC_W: u16 = 0x11;
const SC_N: u16 = 0x31;
const SC_G: u16 = 0x22;
const SC_F: u16 = 0x21;
const SC_SPACE: u16 = 0x39;
const SC_Y_QWERTY: u16 = 0x15;
const SC_BACK: u16 = 0x0E;
const SC_ENTER: u16 = 0x1C;
const SC_LEFT: u16 = 0x4B;

#[test]
fn on_test_key_down_never_mutates_controller_or_buffer() {
    let mut ctrl = TsfSessionController::new();
    for code in [SC_T, SC_R, SC_U, SC_O] {
        let ev = sc(code, false);
        assert!(ctrl.on_test_key_down(ev));
        let _ = ctrl.on_key_down(ev);
    }
    let word_before = ctrl.session().current_word();
    assert_eq!(word_before, "truo");

    let w_ev = sc(SC_W, false);
    for _ in 0..10 {
        assert!(ctrl.on_test_key_down(w_ev));
        assert_eq!(ctrl.session().current_word(), "truo");
        assert!(ctrl.is_composition_active());
    }

    let plan = ctrl.on_key_down(w_ev);
    assert_eq!(
        plan,
        TsfEditPlan::UpdateComposition {
            text_utf16: "trươ".encode_utf16().collect(),
            underline: true,
        }
    );
}

#[test]
fn composition_underline_full_lifecycle_and_enter_commit() {
    let mut ctrl = TsfSessionController::new();
    let seq: Vec<RawWinKeyEvent> = [SC_T, SC_R, SC_U, SC_O, SC_W, SC_N, SC_G, SC_F, SC_SPACE]
        .into_iter()
        .map(|s| sc(s, false))
        .collect();
    let plans = type_sequence(&mut ctrl, &seq);

    assert_eq!(
        plans[4],
        TsfEditPlan::UpdateComposition {
            text_utf16: "trươ".encode_utf16().collect(),
            underline: true,
        }
    );
    assert_eq!(
        plans[7],
        TsfEditPlan::UpdateComposition {
            text_utf16: "trường".encode_utf16().collect(),
            underline: true,
        }
    );
    assert_eq!(
        plans[8],
        TsfEditPlan::CommitComposition {
            text_utf16: "trường ".encode_utf16().collect(),
            pass_through_key: false,
        }
    );
    assert!(!ctrl.is_composition_active());

    // Now type "banj" + Enter -> commits "bạn" with pass_through_key = true so app receives VK_RETURN
    let seq2 = [
        sc(0x30, false), // b
        sc(0x1E, false), // a
        sc(SC_N, false), // n
        sc(0x24, false), // j
        sc(SC_ENTER, false),
    ];
    let plans2 = type_sequence(&mut ctrl, &seq2);
    assert_eq!(
        plans2[4],
        TsfEditPlan::CommitComposition {
            text_utf16: "bạn".encode_utf16().collect(),
            pass_through_key: true,
        }
    );
    assert!(!ctrl.is_composition_active());
}

#[test]
fn direct_commit_mode_utf16_backspace_and_insert_math() {
    let mut ctrl = TsfSessionController::new();
    ctrl.set_presentation_mode(PresentationMode::DirectCommit);
    // Typing "vieetj " in direct commit mode:
    // v -> DirectReplace(0, "v")
    // i -> DirectReplace(0, "i")
    // e -> DirectReplace(0, "e")
    // e -> DirectReplace(1, "ê")
    // t -> DirectReplace(0, "t")
    // j -> DirectReplace(2, "ệt")
    let seq = [
        sc(0x2F, false), // v
        sc(0x17, false), // i
        sc(0x12, false), // e
        sc(0x12, false), // e
        sc(SC_T, false), // t
        sc(0x24, false), // j
    ];
    let plans = type_sequence(&mut ctrl, &seq);
    assert_eq!(
        plans[3],
        TsfEditPlan::DirectReplace {
            delete_utf16_before_caret: 1,
            insert_utf16: "ê".encode_utf16().collect(),
        }
    );
    assert_eq!(
        plans[5],
        TsfEditPlan::DirectReplace {
            delete_utf16_before_caret: 2,
            insert_utf16: "ệt".encode_utf16().collect(),
        }
    );
    assert!(!ctrl.is_composition_active());
}

#[test]
fn password_and_disabled_compartment_passes_through_without_mutation() {
    let mut ctrl = TsfSessionController::new();
    let t_ev = sc(SC_T, false);
    assert!(ctrl.on_test_key_down(t_ev));
    let _ = ctrl.on_key_down(t_ev);
    assert!(ctrl.is_composition_active());

    ctrl.on_focus_changed(true);
    assert!(ctrl.is_secure_or_disabled());
    assert!(!ctrl.is_composition_active());
    assert!(!ctrl.on_test_key_down(sc(0x1E, false)));
    assert_eq!(ctrl.on_key_down(sc(0x1E, false)), TsfEditPlan::PassThrough);
    assert!(ctrl.session().engine().is_empty());
}

#[test]
fn composition_terminated_and_external_edit_and_navigation() {
    let mut ctrl = TsfSessionController::new();
    let _ = ctrl.on_key_down(sc(SC_T, false));
    assert!(ctrl.is_composition_active());

    ctrl.on_composition_terminated();
    assert!(!ctrl.is_composition_active());
    assert!(ctrl.session().engine().is_empty());

    let _ = ctrl.on_key_down(sc(SC_T, false));
    ctrl.on_external_text_edit();
    assert!(!ctrl.is_composition_active());

    // Extended ArrowLeft should not be eaten by OnTestKeyDown
    let left_ev = RawWinKeyEvent::from_scancode(0x25, SC_LEFT, true, false, false, false);
    assert!(!ctrl.on_test_key_down(left_ev));

    // Hardware scancode 0x15 maps to 'y' regardless of QWERTZ/AZERTY layout
    let y_ev = sc(SC_Y_QWERTY, false);
    assert_eq!(y_ev.to_input_event().key, zgo_core::LogicalKey::Char('y'));

    // Backspace deletes from composition
    let mut ctrl2 = TsfSessionController::new();
    let _ = ctrl2.on_key_down(sc(0x1E, false)); // a
    let _ = ctrl2.on_key_down(sc(SC_W, false)); // ă
    assert_eq!(ctrl2.session().current_word(), "ă");
    let bs_ev = sc(SC_BACK, false);
    assert!(ctrl2.on_test_key_down(bs_ev));
    assert_eq!(
        ctrl2.on_key_down(bs_ev),
        TsfEditPlan::CommitComposition {
            text_utf16: Vec::new(),
            pass_through_key: false,
        }
    );
}

#[test]
fn shm_seqlock_write_read_crc_and_controller_hot_reload() {
    let mut shm = ShmConfigBuffer::new_boxed();
    assert_eq!(shm.try_read_snapshot(0), Ok(None));

    let mut snap = SharedConfigSnapshot::default();
    snap.settings.input_method = InputMethod::Vni;
    snap.presentation_mode = PresentationMode::DirectCommit;
    snap.underline_style = UnderlineStyle::Solid;
    snap.macros = vec![("hn".to_string(), "Hà Nội".to_string())];
    snap.user_dictionary = vec!["zGoApp".to_string()];
    snap.direct_commit_apps = vec!["notepad.exe".to_string()];

    let gen1 = shm.write_snapshot(&snap).expect("shm write");
    assert_eq!(gen1 % 2, 0);
    // Unchanged generation -> O(1) None
    assert_eq!(shm.try_read_snapshot(gen1), Ok(None));

    // New reader (last_gen = 0) gets updated snapshot
    let (read_gen, read_snap) = shm.try_read_snapshot(0).unwrap().unwrap();
    assert_eq!(read_gen, gen1);
    assert_eq!(read_snap, snap);

    let mut ctrl = TsfSessionController::new();
    ctrl.set_process_name("NOTEPAD.EXE");
    ctrl.apply_config_snapshot(read_gen, &read_snap);
    assert_eq!(ctrl.session().method(), InputMethod::Vni);
    assert_eq!(
        ctrl.effective_presentation_mode(),
        PresentationMode::DirectCommit
    );
    assert!(ctrl
        .session()
        .user_dictionary()
        .contains_lowercase("zgoapp"));

    // Corrupt a payload byte -> CRC mismatch detected
    shm.payload[2] ^= 0xFF;
    assert_eq!(shm.try_read_snapshot(0), Err(ShmError::ChecksumMismatch));

    // Odd generation -> WriteInProgress detected
    shm.generation.store(gen1 + 1, Ordering::Release);
    assert_eq!(shm.try_read_snapshot(0), Err(ShmError::WriteInProgress));
}

#[test]
fn pipe_framing_and_guid_formatting() {
    let cmds = [
        IpcCommand::ToggleVietnamese { enabled: false },
        IpcCommand::TriggerTranslate,
        IpcCommand::Ping,
        IpcCommand::ActiveProcessChanged {
            process_name: "winword.exe".to_string(),
        },
    ];
    for cmd in &cmds {
        let frame = encode_pipe_frame(cmd).expect("encode");
        let (decoded, consumed) = decode_pipe_frame(&frame).expect("decode");
        assert_eq!(&decoded, cmd);
        assert_eq!(consumed, frame.len());
    }

    assert_eq!(
        decode_pipe_frame(&[0, 1]),
        Err(PipeFrameError::TruncatedFrame)
    );
    let bad_len = u32::MAX.to_le_bytes();
    assert_eq!(
        decode_pipe_frame(&bad_len),
        Err(PipeFrameError::PayloadTooLarge)
    );

    assert_eq!(
        CLSID_ZGO_TEXT_SERVICE.format_braced(),
        "{8E4A9F10-3C72-4B9E-9A51-7D2C6E8F1A01}"
    );
    assert_eq!(
        GUID_ZGO_PROFILE_VI.format_braced(),
        "{8E4A9F10-3C72-4B9E-9A51-7D2C6E8F1A02}"
    );
    assert_ne!(
        GUID_ZGO_DISPLAY_ATTRIBUTE_INPUT,
        GUID_ZGO_PRESERVED_KEY_TOGGLE
    );
    assert_ne!(
        GUID_ZGO_PRESERVED_KEY_TOGGLE,
        GUID_ZGO_PRESERVED_KEY_TRANSLATE
    );
}

#[test]
fn app_rules_title_and_uia_control_type_precedence_and_password_safe_guard() {
    let mut ctrl = TsfSessionController::new();
    ctrl.set_process_name("code.exe");

    let snap = SharedConfigSnapshot {
        presentation_mode: PresentationMode::CompositionUnderline,
        underline_style: UnderlineStyle::Solid,
        app_rules: vec![
            AppRule {
                name: "vscode-default".to_string(),
                process_pattern: "code.exe".to_string(),
                title_contains: None,
                uia_control_type: None,
                presentation_mode: Some(PresentationMode::CompositionUnderline),
                vietnamese_enabled: Some(true),
                input_method: Some(InputMethod::Telex),
                priority: 10,
                enabled: true,
            },
            AppRule {
                name: "vscode-terminal-pane".to_string(),
                process_pattern: "code.exe".to_string(),
                title_contains: Some("Terminal".to_string()),
                uia_control_type: Some(UiaControlKind::Terminal),
                presentation_mode: Some(PresentationMode::DirectCommit),
                vietnamese_enabled: Some(false),
                input_method: None,
                priority: 20,
                enabled: true,
            },
            AppRule {
                name: "password-field-disable".to_string(),
                process_pattern: "*".to_string(),
                title_contains: None,
                uia_control_type: Some(UiaControlKind::Password),
                presentation_mode: Some(PresentationMode::DirectCommit),
                vietnamese_enabled: Some(false),
                input_method: None,
                priority: 100,
                enabled: true,
            },
        ],
        active_process_name: "code.exe".to_string(),
        active_window_title: "zGo - main.rs".to_string(),
        active_uia_control: UiaControlKind::Document,
        ..Default::default()
    };

    ctrl.apply_config_snapshot(1, &snap);
    assert_eq!(ctrl.effective_underline_style(), UnderlineStyle::Solid);
    assert_eq!(
        ctrl.effective_presentation_mode(),
        PresentationMode::CompositionUnderline
    );
    assert!(ctrl.session().settings().vietnamese_enabled);

    // Switch active focus to embedded Terminal pane inside VS Code
    ctrl.set_window_context(
        "code.exe",
        "zGo — Terminal powershell",
        UiaControlKind::Terminal,
    );
    assert_eq!(
        ctrl.effective_presentation_mode(),
        PresentationMode::DirectCommit
    );
    assert!(!ctrl.session().settings().vietnamese_enabled);

    // Password control forces safe pass-through regardless of prior state
    ctrl.set_window_context("edge.exe", "Sign in", UiaControlKind::Password);
    assert!(ctrl.is_secure_or_disabled());
    assert!(!ctrl.on_test_key_down(sc(SC_T, false)));

    // IpcCommand::ActiveContextChanged roundtrips cleanly
    let ctx_cmd = IpcCommand::ActiveContextChanged {
        process_name: "code.exe".to_string(),
        window_title: "Terminal".to_string(),
        uia_control: UiaControlKind::Terminal,
    };
    let frame = encode_pipe_frame(&ctx_cmd).expect("encode ctx cmd");
    let (decoded, _) = decode_pipe_frame(&frame).expect("decode ctx cmd");
    assert_eq!(decoded, ctx_cmd);
}
