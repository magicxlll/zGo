use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, AtomicUsize, Ordering},
        mpsc::{Receiver, RecvTimeoutError},
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, SendInput, VIRTUAL_KEY, VK_BACK, VK_LCONTROL, VK_LEFT,
    VK_SHIFT,
};

use crate::{
    clipboard, hook,
    state::{SendJob, ZGO_INJECTED_TAG},
};

const VK_V_CODE: VIRTUAL_KEY = VIRTUAL_KEY(0x56);

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

struct PendingGuard(Arc<AtomicUsize>);

impl Drop for PendingGuard {
    fn drop(&mut self) {
        crate::state::saturating_dec(&self.0);
    }
}

#[inline]
fn vk_input(vk: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: ZGO_INJECTED_TAG,
            },
        },
    }
}

#[inline]
fn unicode_input(code_unit: u16, key_up: bool) -> INPUT {
    let mut flags = KEYEVENTF_UNICODE;
    if key_up {
        flags |= KEYEVENTF_KEYUP;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(0),
                wScan: code_unit,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: ZGO_INJECTED_TAG,
            },
        },
    }
}

fn push_vk_tap(buf: &mut Vec<INPUT>, vk: VIRTUAL_KEY, extended: bool) {
    let down = if extended {
        KEYEVENTF_EXTENDEDKEY
    } else {
        KEYBD_EVENT_FLAGS(0)
    };
    buf.push(vk_input(vk, down));
    buf.push(vk_input(vk, down | KEYEVENTF_KEYUP));
}

fn push_unicode_text(buf: &mut Vec<INPUT>, text: &str) {
    for unit in text.encode_utf16() {
        buf.push(unicode_input(unit, false));
        buf.push(unicode_input(unit, true));
    }
}

fn flush_inputs(inputs: &[INPUT]) {
    if inputs.is_empty() {
        return;
    }
    let size = size_of::<INPUT>() as i32;
    let mut offset = 0usize;
    for _ in 0..4 {
        if offset >= inputs.len() {
            break;
        }
        let sent = unsafe { SendInput(&inputs[offset..], size) } as usize;
        if sent == 0 {
            break;
        }
        offset += sent;
    }
}

pub fn run_sender_loop(
    rx: Receiver<SendJob>,
    pending_jobs: Arc<AtomicUsize>,
    clipboard_ignore_until_ms: Arc<AtomicU64>,
) {
    let mut buf: Vec<INPUT> = Vec::with_capacity(128);
    let mut saved_clipboard: Option<String> = None;

    let restore_clipboard = |saved: &mut Option<String>| {
        if let Some(prev) = saved.take() {
            clipboard_ignore_until_ms.store(now_unix_ms() + 600, Ordering::Release);
            let _ = clipboard::write_unicode(&prev);
        }
    };

    loop {
        let job = if saved_clipboard.is_some() {
            match rx.recv_timeout(Duration::from_millis(180)) {
                Ok(j) => j,
                Err(RecvTimeoutError::Timeout) => {
                    restore_clipboard(&mut saved_clipboard);
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => {
                    restore_clipboard(&mut saved_clipboard);
                    break;
                }
            }
        } else {
            match rx.recv() {
                Ok(j) => j,
                Err(_) => break,
            }
        };

        let _guard = PendingGuard(Arc::clone(&pending_jobs));
        buf.clear();

        match job {
            SendJob::Replace {
                backspaces,
                text,
                use_shift_left,
                pace_ms,
                use_clipboard,
            } => {
                // AutoCAD & legacy dialogs drop non-ASCII KEYEVENTF_UNICODE into '?'.
                // Use clipboard paste (Ctrl+V) for non-ASCII text bursts, preserving prior clipboard.
                if use_clipboard && !text.is_empty() && !text.is_ascii() {
                    if backspaces > 0 {
                        for _ in 0..backspaces {
                            push_vk_tap(&mut buf, VK_BACK, false);
                        }
                        flush_inputs(&buf);
                        buf.clear();
                        thread::sleep(Duration::from_millis(2));
                    }
                    if saved_clipboard.is_none() {
                        saved_clipboard = clipboard::read_unicode().ok();
                    }
                    clipboard_ignore_until_ms.store(now_unix_ms() + 800, Ordering::Release);
                    if clipboard::write_unicode(&text).is_ok() {
                        let need_release_shift = hook::is_shift_down();
                        if need_release_shift {
                            buf.push(vk_input(VK_SHIFT, KEYEVENTF_KEYUP));
                        }
                        let need_ctrl = !hook::is_ctrl_down();
                        if need_ctrl {
                            buf.push(vk_input(VK_LCONTROL, KEYBD_EVENT_FLAGS(0)));
                        }
                        push_vk_tap(&mut buf, VK_V_CODE, false);
                        if need_ctrl {
                            buf.push(vk_input(VK_LCONTROL, KEYEVENTF_KEYUP));
                        }
                        if need_release_shift {
                            buf.push(vk_input(VK_SHIFT, KEYBD_EVENT_FLAGS(0)));
                        }
                        flush_inputs(&buf);
                        thread::sleep(Duration::from_millis(12));
                    } else {
                        push_unicode_text(&mut buf, &text);
                        flush_inputs(&buf);
                    }
                // Paced VK_BACK + split UTF-16 injection for CodeTerminal & BrowserOmnibox:
                // NEVER send Shift+Left, split backspace batch from UTF-16 batch with a small sleep.
                } else if pace_ms > 0 {
                    if backspaces > 0 {
                        for _ in 0..backspaces {
                            push_vk_tap(&mut buf, VK_BACK, false);
                        }
                        flush_inputs(&buf);
                        buf.clear();
                        if !text.is_empty() {
                            thread::sleep(Duration::from_millis(pace_ms.min(200) as u64));
                        }
                    }
                    if !text.is_empty() {
                        push_unicode_text(&mut buf, &text);
                        flush_inputs(&buf);
                    }
                } else if use_shift_left && backspaces > 0 {
                    let need_shift = !hook::is_shift_down();
                    if need_shift {
                        buf.push(vk_input(VK_SHIFT, KEYBD_EVENT_FLAGS(0)));
                    }
                    for _ in 0..backspaces {
                        push_vk_tap(&mut buf, VK_LEFT, true);
                    }
                    if need_shift {
                        buf.push(vk_input(VK_SHIFT, KEYEVENTF_KEYUP));
                    }
                    push_unicode_text(&mut buf, &text);
                    flush_inputs(&buf);
                } else {
                    for _ in 0..backspaces {
                        push_vk_tap(&mut buf, VK_BACK, false);
                    }
                    push_unicode_text(&mut buf, &text);
                    flush_inputs(&buf);
                }
            }
            SendJob::PassVk {
                vk,
                extended,
                shift,
                ctrl,
            } => {
                let shift_now = hook::is_shift_down();
                let ctrl_now = hook::is_ctrl_down();
                let need_press_ctrl = ctrl && !ctrl_now;
                let need_press_shift = shift && !shift_now;
                let need_release_shift = !shift && shift_now;

                if need_release_shift {
                    buf.push(vk_input(VK_SHIFT, KEYEVENTF_KEYUP));
                }
                if need_press_ctrl {
                    buf.push(vk_input(VK_LCONTROL, KEYBD_EVENT_FLAGS(0)));
                }
                if need_press_shift {
                    buf.push(vk_input(VK_SHIFT, KEYBD_EVENT_FLAGS(0)));
                }

                push_vk_tap(&mut buf, VIRTUAL_KEY(vk), extended);

                if need_press_shift {
                    buf.push(vk_input(VK_SHIFT, KEYEVENTF_KEYUP));
                }
                if need_press_ctrl {
                    buf.push(vk_input(VK_LCONTROL, KEYEVENTF_KEYUP));
                }
                if need_release_shift {
                    buf.push(vk_input(VK_SHIFT, KEYBD_EVENT_FLAGS(0)));
                }
                flush_inputs(&buf);
            }
            SendJob::DeleteWord => {
                let need_ctrl = !hook::is_ctrl_down();
                if need_ctrl {
                    buf.push(vk_input(VK_LCONTROL, KEYBD_EVENT_FLAGS(0)));
                }
                push_vk_tap(&mut buf, VK_BACK, false);
                if need_ctrl {
                    buf.push(vk_input(VK_LCONTROL, KEYEVENTF_KEYUP));
                }
                flush_inputs(&buf);
            }
        }
    }
}
