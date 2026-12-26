use std::{
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use windows::Win32::UI::{
    Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP,
        KEYEVENTF_UNICODE, SendInput, VIRTUAL_KEY, VK_BACK, VK_CONTROL, VK_INSERT, VK_LSHIFT,
        VK_MENU, VK_RSHIFT, VK_SHIFT,
    },
    WindowsAndMessaging::GetForegroundWindow,
};
use zgo_core::{AppProfile, SmartCaseMode, cycle_smart_case};

use crate::{
    clipboard, hook,
    state::{SharedApp, ZGO_INJECTED_TAG, u8_to_app_profile},
};

struct LastCycleState {
    hwnd: isize,
    current: String,
    mode: SmartCaseMode,
    at: Instant,
}

static LAST_CYCLE: OnceLock<Mutex<Option<LastCycleState>>> = OnceLock::new();
static IN_FLIGHT: AtomicBool = AtomicBool::new(false);

fn last_cycle() -> &'static Mutex<Option<LastCycleState>> {
    LAST_CYCLE.get_or_init(|| Mutex::new(None))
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
    if hook::is_alt_down() {
        buf.push(kb_input(VK_MENU, KEYEVENTF_KEYUP));
    }
}

fn send_copy(terminal: bool) {
    let mut inputs = Vec::with_capacity(8);
    release_modifiers_inputs(&mut inputs);
    let copy_vk = if terminal {
        VK_INSERT
    } else {
        VIRTUAL_KEY(b'C' as u16)
    };
    inputs.push(kb_input(VK_CONTROL, KEYBD_EVENT_FLAGS(0)));
    inputs.push(kb_input(copy_vk, KEYBD_EVENT_FLAGS(0)));
    inputs.push(kb_input(copy_vk, KEYEVENTF_KEYUP));
    inputs.push(kb_input(VK_CONTROL, KEYEVENTF_KEYUP));
    send_key_chord(&inputs);
}

fn send_paste() {
    let mut inputs = Vec::with_capacity(8);
    release_modifiers_inputs(&mut inputs);
    let v_vk = VIRTUAL_KEY(b'V' as u16);
    inputs.push(kb_input(VK_CONTROL, KEYBD_EVENT_FLAGS(0)));
    inputs.push(kb_input(v_vk, KEYBD_EVENT_FLAGS(0)));
    inputs.push(kb_input(v_vk, KEYEVENTF_KEYUP));
    inputs.push(kb_input(VK_CONTROL, KEYEVENTF_KEYUP));
    send_key_chord(&inputs);
}

fn send_backspaces(count: usize) {
    if count == 0 {
        return;
    }
    let mut inputs = Vec::with_capacity(count * 2);
    for _ in 0..count {
        inputs.push(kb_input(VK_BACK, KEYBD_EVENT_FLAGS(0)));
        inputs.push(kb_input(VK_BACK, KEYEVENTF_KEYUP));
    }
    send_key_chord(&inputs);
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

/// Clears cached smart-case cycle state when focus moves or user clicks elsewhere.
pub fn reset_cycle_state() {
    if let Ok(mut guard) = last_cycle().try_lock() {
        *guard = None;
    }
}

/// Cycles smart letter case (`upper -> lower -> title -> upper`) on the active selection.
/// Runs off the UI and hook threads so clipboard waits never stall input.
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

            shared
                .clipboard_ignore_until_ms
                .store(now_ms() + 1_500, Ordering::Release);
            let previous_clip = clipboard::read_unicode().ok();
            let before_seq = clipboard::sequence_number();

            send_copy(profile == AppProfile::CodeTerminal);
            let copied_ok = wait_until(Duration::from_millis(220), || {
                clipboard::sequence_number() != before_seq
            });

            let selected = if copied_ok {
                thread::sleep(Duration::from_millis(16));
                clipboard::read_unicode().unwrap_or_default()
            } else {
                String::new()
            };

            if !selected.is_empty() {
                let prev_mode = last_cycle().lock().ok().and_then(|guard| {
                    let s = guard.as_ref()?;
                    if s.hwnd == fg_hwnd
                        && s.at.elapsed() < Duration::from_secs(5)
                        && s.current == selected
                    {
                        Some(s.mode)
                    } else {
                        None
                    }
                });
                let (next_text, next_mode) = cycle_smart_case(&selected, prev_mode);
                if clipboard::write_unicode(&next_text).is_ok() {
                    let paste_seq = clipboard::sequence_number();
                    send_paste();
                    thread::sleep(Duration::from_millis(80));
                    if let Some(old) = previous_clip
                        && clipboard::sequence_number() == paste_seq
                    {
                        shared
                            .clipboard_ignore_until_ms
                            .store(now_ms() + 600, Ordering::Release);
                        let _ = clipboard::write_unicode(&old);
                    }
                    if let Ok(mut guard) = last_cycle().lock() {
                        *guard = Some(LastCycleState {
                            hwnd: fg_hwnd,
                            current: next_text,
                            mode: next_mode,
                            at: Instant::now(),
                        });
                    }
                    shared.maybe_has_selection.store(true, Ordering::Relaxed);
                }
            } else {
                // Repeat press inside an app that collapsed selection after paste.
                let cached = last_cycle().lock().ok().and_then(|guard| {
                    let s = guard.as_ref()?;
                    if s.hwnd == fg_hwnd
                        && s.at.elapsed() < Duration::from_secs(5)
                        && s.current.chars().count() <= 300
                    {
                        Some((s.current.clone(), s.mode))
                    } else {
                        None
                    }
                });
                if let Some((cur, mode)) = cached {
                    let (next_text, next_mode) = cycle_smart_case(&cur, Some(mode));
                    send_backspaces(cur.chars().count());
                    thread::sleep(Duration::from_millis(16));
                    if clipboard::write_unicode(&next_text).is_ok() {
                        let paste_seq = clipboard::sequence_number();
                        send_paste();
                        thread::sleep(Duration::from_millis(80));
                        if let Some(old) = previous_clip
                            && clipboard::sequence_number() == paste_seq
                        {
                            shared
                                .clipboard_ignore_until_ms
                                .store(now_ms() + 600, Ordering::Release);
                            let _ = clipboard::write_unicode(&old);
                        }
                        if let Ok(mut guard) = last_cycle().lock() {
                            *guard = Some(LastCycleState {
                                hwnd: fg_hwnd,
                                current: next_text,
                                mode: next_mode,
                                at: Instant::now(),
                            });
                        }
                    }
                } else if is_shift_a {
                    // Nothing was selected; restore literal 'A' so Shift+A is never lost.
                    shared.maybe_has_selection.store(false, Ordering::Relaxed);
                    inject_char_unicode('A');
                }
            }

            IN_FLIGHT.store(false, Ordering::Release);
        });
}
