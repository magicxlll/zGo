use std::{
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use windows::Win32::UI::{
    Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
        KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, SendInput, VIRTUAL_KEY, VK_BACK, VK_CONTROL, VK_INSERT,
        VK_LCONTROL, VK_LEFT, VK_LMENU, VK_LSHIFT, VK_MENU, VK_RCONTROL, VK_RMENU, VK_RSHIFT,
        VK_SHIFT,
    },
    WindowsAndMessaging::GetForegroundWindow,
};
use zgo_core::{AppProfile, SmartCaseMode, cycle_smart_case, minimal_char_diff};

use crate::{
    clipboard, hook,
    state::{SharedApp, ZGO_INJECTED_TAG, u8_to_app_profile},
};

struct PendingTypingTarget {
    text: String,
    trailing_ws: String,
}

struct LastCycleState {
    hwnd: isize,
    current: String,
    trailing_ws: String,
    orig_clip: Option<String>,
    mode: SmartCaseMode,
    had_selection: bool,
    reselected: bool,
    at: Instant,
}

static LAST_CYCLE: OnceLock<Mutex<Option<LastCycleState>>> = OnceLock::new();
static PENDING_TYPING: OnceLock<Mutex<Option<PendingTypingTarget>>> = OnceLock::new();
static CYCLE_ARMED: AtomicBool = AtomicBool::new(false);
static IN_FLIGHT: AtomicBool = AtomicBool::new(false);
static RESTORE_GEN: AtomicU64 = AtomicU64::new(0);

fn last_cycle() -> &'static Mutex<Option<LastCycleState>> {
    LAST_CYCLE.get_or_init(|| Mutex::new(None))
}

fn pending_typing() -> &'static Mutex<Option<PendingTypingTarget>> {
    PENDING_TYPING.get_or_init(|| Mutex::new(None))
}

/// Lock-free check called inside `WH_KEYBOARD_LL` for instant repeated `Shift+A` cycling.
pub fn is_cycle_armed() -> bool {
    CYCLE_ARMED.load(Ordering::Relaxed)
}

/// Stores a typing-time word/sentence target captured in the hook thread without blocking.
pub fn set_pending_typing_target_try_lock(text: String, trailing_ws: String) {
    if let Ok(mut guard) = pending_typing().try_lock() {
        *guard = Some(PendingTypingTarget { text, trailing_ws });
    }
    CYCLE_ARMED.store(true, Ordering::Relaxed);
}

fn take_pending_typing_target() -> Option<PendingTypingTarget> {
    pending_typing().lock().ok().and_then(|mut g| g.take())
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn wait_until(limit: Duration, mut done: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    while !done() {
        if start.elapsed() >= limit {
            return false;
        }
        thread::sleep(Duration::from_millis(12));
    }
    true
}

fn send_key_chord(inputs: &[INPUT]) {
    unsafe {
        let _ = SendInput(inputs, size_of::<INPUT>() as i32);
    }
}

fn kb_input(vk: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: flags,
                dwExtraInfo: ZGO_INJECTED_TAG,
                ..Default::default()
            },
        },
    }
}

fn release_modifiers_inputs(buf: &mut Vec<INPUT>) {
    if hook::is_shift_down() {
        buf.push(kb_input(VK_LSHIFT, KEYEVENTF_KEYUP));
        buf.push(kb_input(VK_RSHIFT, KEYEVENTF_KEYUP));
        buf.push(kb_input(VK_SHIFT, KEYEVENTF_KEYUP));
    }
    if hook::is_ctrl_down() {
        buf.push(kb_input(VK_LCONTROL, KEYEVENTF_KEYUP));
        buf.push(kb_input(
            VK_RCONTROL,
            KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP,
        ));
        buf.push(kb_input(VK_CONTROL, KEYEVENTF_KEYUP));
    }
    if hook::is_alt_down() {
        buf.push(kb_input(VK_LMENU, KEYEVENTF_KEYUP));
        buf.push(kb_input(VK_RMENU, KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP));
        buf.push(kb_input(VK_MENU, KEYEVENTF_KEYUP));
    }
}

fn send_copy(terminal: bool) {
    let mut release = Vec::with_capacity(8);
    release_modifiers_inputs(&mut release);
    if !release.is_empty() {
        send_key_chord(&release);
        thread::sleep(Duration::from_millis(15));
    }
    let copy_vk = if terminal {
        VK_INSERT
    } else {
        VIRTUAL_KEY(b'C' as u16)
    };
    let inputs = [
        kb_input(VK_CONTROL, KEYBD_EVENT_FLAGS(0)),
        kb_input(copy_vk, KEYBD_EVENT_FLAGS(0)),
        kb_input(copy_vk, KEYEVENTF_KEYUP),
        kb_input(VK_CONTROL, KEYEVENTF_KEYUP),
    ];
    send_key_chord(&inputs);
}

fn send_paste() {
    let mut release = Vec::with_capacity(8);
    release_modifiers_inputs(&mut release);
    if !release.is_empty() {
        send_key_chord(&release);
        thread::sleep(Duration::from_millis(15));
    }
    let v_vk = VIRTUAL_KEY(b'V' as u16);
    let inputs = [
        kb_input(VK_CONTROL, KEYBD_EVENT_FLAGS(0)),
        kb_input(v_vk, KEYBD_EVENT_FLAGS(0)),
        kb_input(v_vk, KEYEVENTF_KEYUP),
        kb_input(VK_CONTROL, KEYEVENTF_KEYUP),
    ];
    send_key_chord(&inputs);
}

fn send_backspaces(count: usize) {
    if count == 0 {
        return;
    }
    let mut release = Vec::with_capacity(8);
    release_modifiers_inputs(&mut release);
    if !release.is_empty() {
        send_key_chord(&release);
        thread::sleep(Duration::from_millis(10));
    }
    let mut inputs = Vec::with_capacity(count * 2);
    for _ in 0..count {
        inputs.push(kb_input(VK_BACK, KEYBD_EVENT_FLAGS(0)));
        inputs.push(kb_input(VK_BACK, KEYEVENTF_KEYUP));
    }
    send_key_chord(&inputs);
}

/// Replaces only the differing suffix of a typing-time target while temporarily releasing held
/// modifiers (`Ctrl`/`Shift`/`Alt`) so `VK_BACK` never turns into `Ctrl+Backspace` (which wipes
/// whole words). Keeps the cursor pinned cleanly at the end of the line/word/trailing space.
fn send_replace_typing_smooth(old_text: &str, new_text: &str) {
    let (backspaces, insert_text) = minimal_char_diff(old_text, new_text);
    if backspaces == 0 && insert_text.is_empty() {
        return;
    }
    let mut release = Vec::with_capacity(8);
    release_modifiers_inputs(&mut release);
    if !release.is_empty() {
        send_key_chord(&release);
        thread::sleep(Duration::from_millis(8));
    }

    let mut inputs = Vec::with_capacity(backspaces * 2 + insert_text.len() * 2);
    for _ in 0..backspaces {
        inputs.push(kb_input(VK_BACK, KEYBD_EVENT_FLAGS(0)));
        inputs.push(kb_input(VK_BACK, KEYEVENTF_KEYUP));
    }
    let mut buf = [0u16; 2];
    for ch in insert_text.chars() {
        for &u in ch.encode_utf16(&mut buf).iter() {
            inputs.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wScan: u,
                        dwFlags: KEYEVENTF_UNICODE,
                        dwExtraInfo: ZGO_INJECTED_TAG,
                        ..Default::default()
                    },
                },
            });
            inputs.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wScan: u,
                        dwFlags: KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
                        dwExtraInfo: ZGO_INJECTED_TAG,
                        ..Default::default()
                    },
                },
            });
        }
    }
    send_key_chord(&inputs);

    // Restore Ctrl/Shift only if the user is still physically holding them so repeated cycling is instant.
    let mut restore = Vec::with_capacity(4);
    for (vk, extended) in hook::held_ctrl_keys() {
        let base = if extended {
            KEYEVENTF_EXTENDEDKEY
        } else {
            KEYBD_EVENT_FLAGS(0)
        };
        restore.push(kb_input(vk, base));
    }
    for (vk, _) in hook::held_shift_keys() {
        restore.push(kb_input(vk, KEYBD_EVENT_FLAGS(0)));
    }
    if !restore.is_empty() {
        send_key_chord(&restore);
    }
}

fn send_reselect_left(char_count: usize) {
    if char_count == 0 || char_count > 120 {
        return;
    }
    // Release Ctrl/Alt first so `Ctrl+Shift+Left` does not jump by word instead of char,
    // and include `KEYEVENTF_EXTENDEDKEY` so browsers treat `VK_LEFT` as ArrowLeft.
    let held_ctrl: Vec<_> = hook::held_ctrl_keys().collect();
    let mut release = Vec::with_capacity(6);
    for &(vk, extended) in &held_ctrl {
        let base = if extended {
            KEYEVENTF_EXTENDEDKEY
        } else {
            KEYBD_EVENT_FLAGS(0)
        };
        release.push(kb_input(vk, base | KEYEVENTF_KEYUP));
    }
    if hook::is_alt_down() {
        release.push(kb_input(VK_LMENU, KEYEVENTF_KEYUP));
        release.push(kb_input(VK_RMENU, KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP));
    }
    if !release.is_empty() {
        send_key_chord(&release);
        thread::sleep(Duration::from_millis(12));
    }

    let mut inputs = Vec::with_capacity(char_count * 2 + 4);
    inputs.push(kb_input(VK_LSHIFT, KEYBD_EVENT_FLAGS(0)));
    for _ in 0..char_count {
        inputs.push(kb_input(VK_LEFT, KEYEVENTF_EXTENDEDKEY));
        inputs.push(kb_input(VK_LEFT, KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP));
    }
    inputs.push(kb_input(VK_LSHIFT, KEYEVENTF_KEYUP));
    send_key_chord(&inputs);

    // Restore Ctrl/Shift only if the user is still physically holding them.
    let mut restore = Vec::with_capacity(4);
    for (vk, extended) in hook::held_ctrl_keys() {
        let base = if extended {
            KEYEVENTF_EXTENDEDKEY
        } else {
            KEYBD_EVENT_FLAGS(0)
        };
        restore.push(kb_input(vk, base));
    }
    for (vk, _) in hook::held_shift_keys() {
        restore.push(kb_input(vk, KEYBD_EVENT_FLAGS(0)));
    }
    if !restore.is_empty() {
        send_key_chord(&restore);
    }
}

fn inject_char_unicode(ch: char) {
    let mut buf = [0u16; 2];
    let units = ch.encode_utf16(&mut buf);
    let mut inputs = Vec::with_capacity(units.len() * 2);
    for &u in units.iter() {
        inputs.push(INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wScan: u,
                    dwFlags: KEYEVENTF_UNICODE,
                    dwExtraInfo: ZGO_INJECTED_TAG,
                    ..Default::default()
                },
            },
        });
        inputs.push(INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wScan: u,
                    dwFlags: KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
                    dwExtraInfo: ZGO_INJECTED_TAG,
                    ..Default::default()
                },
            },
        });
    }
    send_key_chord(&inputs);
}

/// Clears cached smart-case cycle state when focus moves, user clicks, or presses another key.
pub fn reset_cycle_state() {
    CYCLE_ARMED.store(false, Ordering::Relaxed);
    if let Ok(mut guard) = last_cycle().try_lock() {
        *guard = None;
    }
    if let Ok(mut guard) = pending_typing().try_lock() {
        *guard = None;
    }
}

fn restore_clipboard_later(shared: &SharedApp, orig: &Option<String>, expected_seq: u32) {
    let Some(old) = orig.clone() else {
        return;
    };
    let my_gen = RESTORE_GEN.fetch_add(1, Ordering::AcqRel) + 1;
    let shared_cl = Arc::clone(&shared.clipboard_ignore_until_ms);
    let _ = thread::Builder::new()
        .name("zgo-clip-restore".to_string())
        .spawn(move || {
            // Give heavy apps like Excel/Sheets enough time to consume Ctrl+V before restoring.
            thread::sleep(Duration::from_millis(350));
            if RESTORE_GEN.load(Ordering::Acquire) == my_gen
                && clipboard::sequence_number() == expected_seq
            {
                shared_cl.store(now_ms() + 600, Ordering::Release);
                let _ = clipboard::write_unicode(&old);
            }
        });
}

/// Cycles smart letter case (`upper -> lower -> title -> upper`) on the active selection or
/// typing-time word/sentence target. Runs off the UI and hook threads.
pub fn spawn_cycle_smart_case(shared: Arc<SharedApp>) {
    if IN_FLIGHT
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }
    let _ = thread::Builder::new()
        .name("zgo-smart-case".to_string())
        .spawn(move || {
            let fg_hwnd = unsafe { GetForegroundWindow() }.0 as isize;
            let is_shift_a = shared.smart_case_hotkey_packed.load(Ordering::Relaxed)
                == crate::state::encode_hotkey_preset("shift_a");
            let profile = u8_to_app_profile(shared.active_profile.load(Ordering::Acquire));

            // Path 0: Instant repeat cycle (no 220ms Ctrl+C wait while holding Shift and tapping A).
            let active_cached = last_cycle().lock().ok().and_then(|guard| {
                let s = guard.as_ref()?;
                if CYCLE_ARMED.load(Ordering::Relaxed)
                    && s.hwnd == fg_hwnd
                    && s.at.elapsed() < Duration::from_secs(12)
                    && (!s.had_selection || s.reselected)
                {
                    Some((
                        s.current.clone(),
                        s.trailing_ws.clone(),
                        s.orig_clip.clone(),
                        s.mode,
                        s.had_selection,
                        s.reselected,
                    ))
                } else {
                    None
                }
            });
            if let Some((cur, trailing_ws, orig_clip, mode, had_selection, reselected)) =
                active_cached
            {
                let (next_text, next_mode) = cycle_smart_case(&cur, Some(mode));
                let full_next = format!("{next_text}{trailing_ws}");
                let old_full_len = cur.chars().count() + trailing_ws.chars().count();
                let mut now_reselected = false;

                if had_selection && reselected {
                    shared
                        .clipboard_ignore_until_ms
                        .store(now_ms() + 1_800, Ordering::Release);
                    if clipboard::write_unicode(&full_next).is_ok() {
                        RESTORE_GEN.fetch_add(1, Ordering::AcqRel);
                        let paste_seq = clipboard::sequence_number();
                        send_paste();
                        thread::sleep(Duration::from_millis(95));
                        if full_next.chars().count() <= 120 && !full_next.contains('\n') {
                            send_reselect_left(full_next.chars().count());
                            now_reselected = true;
                        }
                        restore_clipboard_later(&shared, &orig_clip, paste_seq);
                    }
                } else if !had_selection
                    && full_next.chars().count() <= 120
                    && !full_next.contains('\n')
                {
                    let old_full = format!("{cur}{trailing_ws}");
                    send_replace_typing_smooth(&old_full, &full_next);
                    if let Ok(mut session) = shared.session.lock() {
                        session.replace_line_suffix(old_full_len, &full_next);
                    }
                } else {
                    shared
                        .clipboard_ignore_until_ms
                        .store(now_ms() + 1_800, Ordering::Release);
                    send_backspaces(old_full_len);
                    thread::sleep(Duration::from_millis(14));
                    if clipboard::write_unicode(&full_next).is_ok() {
                        RESTORE_GEN.fetch_add(1, Ordering::AcqRel);
                        let paste_seq = clipboard::sequence_number();
                        send_paste();
                        thread::sleep(Duration::from_millis(95));
                        restore_clipboard_later(&shared, &orig_clip, paste_seq);
                        if !had_selection && let Ok(mut session) = shared.session.lock() {
                            session.replace_line_suffix(old_full_len, &full_next);
                        }
                    }
                }

                if let Ok(mut guard) = last_cycle().lock() {
                    *guard = Some(LastCycleState {
                        hwnd: fg_hwnd,
                        current: next_text,
                        trailing_ws,
                        orig_clip,
                        mode: next_mode,
                        had_selection,
                        reselected: now_reselected,
                        at: Instant::now(),
                    });
                }
                CYCLE_ARMED.store(true, Ordering::Relaxed);
                IN_FLIGHT.store(false, Ordering::Release);
                return;
            }

            // Path 1: Typing-time word or sentence target captured from session shadow line.
            if let Some(pending) = take_pending_typing_target() {
                let (next_text, next_mode) = cycle_smart_case(&pending.text, None);
                let full_next = format!("{next_text}{}", pending.trailing_ws);
                let old_full_len =
                    pending.text.chars().count() + pending.trailing_ws.chars().count();
                let mut orig_clip: Option<String> = None;

                if full_next.chars().count() <= 120 && !full_next.contains('\n') {
                    let old_full = format!("{}{}", pending.text, pending.trailing_ws);
                    send_replace_typing_smooth(&old_full, &full_next);
                } else {
                    shared
                        .clipboard_ignore_until_ms
                        .store(now_ms() + 1_800, Ordering::Release);
                    orig_clip = clipboard::read_unicode().ok();
                    if clipboard::write_unicode(&full_next).is_ok() {
                        RESTORE_GEN.fetch_add(1, Ordering::AcqRel);
                        let paste_seq = clipboard::sequence_number();
                        send_backspaces(old_full_len);
                        thread::sleep(Duration::from_millis(14));
                        send_paste();
                        thread::sleep(Duration::from_millis(95));
                        restore_clipboard_later(&shared, &orig_clip, paste_seq);
                    }
                }
                if let Ok(mut session) = shared.session.lock() {
                    session.replace_line_suffix(old_full_len, &full_next);
                }
                if let Ok(mut guard) = last_cycle().lock() {
                    *guard = Some(LastCycleState {
                        hwnd: fg_hwnd,
                        current: next_text,
                        trailing_ws: pending.trailing_ws,
                        orig_clip,
                        mode: next_mode,
                        had_selection: false,
                        reselected: false,
                        at: Instant::now(),
                    });
                }
                CYCLE_ARMED.store(true, Ordering::Relaxed);
                IN_FLIGHT.store(false, Ordering::Release);
                return;
            }

            // Path 2: Selection mode via Ctrl+C / Ctrl+V + re-select for continuous cycling.
            shared
                .clipboard_ignore_until_ms
                .store(now_ms() + 1_800, Ordering::Release);
            let previous_clip = clipboard::read_unicode().ok();
            let before_seq = clipboard::sequence_number();

            send_copy(profile == AppProfile::CodeTerminal);
            let copied_ok = wait_until(Duration::from_millis(300), || {
                clipboard::sequence_number() != before_seq
            });

            let selected = if copied_ok {
                thread::sleep(Duration::from_millis(20));
                clipboard::read_unicode().unwrap_or_default()
            } else {
                String::new()
            };

            if !selected.is_empty() {
                let (next_text, next_mode) = cycle_smart_case(&selected, None);
                let mut reselected = false;
                if clipboard::write_unicode(&next_text).is_ok() {
                    RESTORE_GEN.fetch_add(1, Ordering::AcqRel);
                    let paste_seq = clipboard::sequence_number();
                    send_paste();
                    thread::sleep(Duration::from_millis(95));
                    if next_text.chars().count() <= 120 && !next_text.contains('\n') {
                        send_reselect_left(next_text.chars().count());
                        reselected = true;
                    }
                    restore_clipboard_later(&shared, &previous_clip, paste_seq);
                    if let Ok(mut guard) = last_cycle().lock() {
                        *guard = Some(LastCycleState {
                            hwnd: fg_hwnd,
                            current: next_text,
                            trailing_ws: String::new(),
                            orig_clip: previous_clip,
                            mode: next_mode,
                            had_selection: true,
                            reselected,
                            at: Instant::now(),
                        });
                    }
                    CYCLE_ARMED.store(true, Ordering::Relaxed);
                    shared.maybe_has_selection.store(true, Ordering::Relaxed);
                }
            } else if is_shift_a {
                CYCLE_ARMED.store(false, Ordering::Relaxed);
                shared.maybe_has_selection.store(false, Ordering::Relaxed);
                inject_char_unicode('A');
            }

            IN_FLIGHT.store(false, Ordering::Release);
        });
}
