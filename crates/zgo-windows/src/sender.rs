use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc::{Receiver, RecvTimeoutError},
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use windows::Win32::{
    Foundation::{LPARAM, WPARAM},
    UI::{
        Input::KeyboardAndMouse::{
            INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
            KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC, MapVirtualKeyW, SendInput,
            VIRTUAL_KEY, VK_BACK, VK_DELETE, VK_LCONTROL, VK_LEFT, VK_RIGHT, VK_SHIFT,
        },
        WindowsAndMessaging::{
            GUITHREADINFO, GetClassNameW, GetGUIThreadInfo, IsWindowUnicode, SMTO_ABORTIFHUNG,
            SendMessageTimeoutW, WM_PASTE,
        },
    },
};

use zgo_core::ReplaceStep;

use crate::{
    clipboard, diag, hook,
    state::{SendJob, SharedApp, ZGO_INJECTED_TAG, wide_slice_to_string},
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
    let scan = unsafe { MapVirtualKeyW(vk.0 as u32, MAPVK_VK_TO_VSC) } as u16;
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: ZGO_INJECTED_TAG,
            },
        },
    }
}

/// Synchronously pastes `CF_UNICODETEXT` via `WM_PASTE` when the focused control is a standard
/// Unicode Win32 Edit/RichEdit box (e.g., AutoCAD's Enhanced Attribute Editor Value field).
fn try_wm_paste_focused_edit() -> bool {
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetGUIThreadInfo(0, &mut info) }.is_err() || info.hwndFocus.0.is_null() {
        return false;
    }
    let hwnd = info.hwndFocus;
    let mut buf = [0u16; 64];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len <= 0 {
        return false;
    }
    let class = wide_slice_to_string(&buf[..len as usize]).to_ascii_lowercase();
    if !matches!(class.as_str(), "edit" | "richedit20w" | "richedit50w") {
        return false;
    }
    if !unsafe { IsWindowUnicode(hwnd) }.as_bool() {
        diag::log(&format!(
            "cad focused edit control class={class} is ANSI (non-Unicode)"
        ));
        return false;
    }
    let mut result = 0usize;
    let res = unsafe {
        SendMessageTimeoutW(
            hwnd,
            WM_PASTE,
            WPARAM(0),
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            120,
            Some(&mut result),
        )
    };
    res.0 != 0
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

fn push_ctrl_keys(buf: &mut Vec<INPUT>, keys: &[(VIRTUAL_KEY, bool)], up: KEYBD_EVENT_FLAGS) {
    for &(vk, extended) in keys {
        let base = if extended {
            KEYEVENTF_EXTENDEDKEY
        } else {
            KEYBD_EVENT_FLAGS(0)
        };
        buf.push(vk_input(vk, base | up));
    }
}

fn push_unicode_text(buf: &mut Vec<INPUT>, text: &str) {
    for unit in text.encode_utf16() {
        buf.push(unicode_input(unit, false));
        buf.push(unicode_input(unit, true));
    }
}

/// Injects `inputs`, returning whether the system accepted all of them.
fn flush_inputs(inputs: &[INPUT]) -> bool {
    if inputs.is_empty() {
        return true;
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
    offset >= inputs.len()
}

pub fn run_sender_loop(shared: Arc<SharedApp>, rx: Receiver<SendJob>) {
    let pending_jobs = Arc::clone(&shared.pending_jobs);
    let clipboard_ignore_until_ms = Arc::clone(&shared.clipboard_ignore_until_ms);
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
            match rx.recv_timeout(Duration::from_millis(260)) {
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
        let mut delivered = true;

        match job {
            SendJob::Replace {
                backspaces,
                text,
                use_shift_left,
                pace_ms,
                use_clipboard,
                address_bar,
            } => {
                // With Ctrl held (Ctrl+Right, Ctrl+Shift+R) each Backspace would delete a word.
                let held_ctrl: Vec<_> = hook::held_ctrl_keys().collect();
                if !held_ctrl.is_empty() {
                    push_ctrl_keys(&mut buf, &held_ctrl, KEYEVENTF_KEYUP);
                    delivered &= flush_inputs(&buf);
                    buf.clear();
                }
                // AutoCAD & legacy dialogs drop non-ASCII KEYEVENTF_UNICODE into '?'.
                // Use clipboard paste (WM_PASTE on Unicode Edit controls, Ctrl+V fallback) for
                // non-ASCII bursts, preserving the user's prior clipboard.
                if use_clipboard && !text.is_empty() && !text.is_ascii() {
                    if backspaces > 0 {
                        for _ in 0..backspaces {
                            push_vk_tap(&mut buf, VK_BACK, false);
                        }
                        delivered &= flush_inputs(&buf);
                        buf.clear();
                        thread::sleep(Duration::from_millis(4));
                    }
                    if saved_clipboard.is_none() {
                        saved_clipboard = clipboard::read_unicode().ok();
                    }
                    clipboard_ignore_until_ms.store(now_unix_ms() + 900, Ordering::Release);
                    match clipboard::write_unicode(&text) {
                        Ok(()) => {
                            if try_wm_paste_focused_edit() {
                                thread::sleep(Duration::from_millis(6));
                            } else {
                                let need_release_shift = hook::is_shift_down();
                                if need_release_shift {
                                    buf.push(vk_input(VK_SHIFT, KEYEVENTF_KEYUP));
                                }
                                buf.push(vk_input(VK_LCONTROL, KEYBD_EVENT_FLAGS(0)));
                                push_vk_tap(&mut buf, VK_V_CODE, false);
                                buf.push(vk_input(VK_LCONTROL, KEYEVENTF_KEYUP));
                                if need_release_shift {
                                    buf.push(vk_input(VK_SHIFT, KEYBD_EVENT_FLAGS(0)));
                                }
                                delivered &= flush_inputs(&buf);
                                thread::sleep(Duration::from_millis(28));
                            }
                        }
                        Err(err) => {
                            diag::log(&format!(
                                "cad clipboard write failed; falling back to unicode input: {err}"
                            ));
                            push_unicode_text(&mut buf, &text);
                            delivered &= flush_inputs(&buf);
                        }
                    }
                } else if address_bar {
                    for step in zgo_core::address_bar_steps(backspaces, &text) {
                        match step {
                            ReplaceStep::Type(text) => push_unicode_text(&mut buf, &text),
                            ReplaceStep::Backspace(count) => {
                                for _ in 0..count {
                                    push_vk_tap(&mut buf, VK_BACK, false);
                                }
                            }
                        }
                    }
                    delivered &= flush_inputs(&buf);
                // Paced VK_BACK + split UTF-16 injection for CodeTerminal & BrowserOmnibox:
                // NEVER send Shift+Left, split backspace batch from UTF-16 batch with a small sleep.
                } else if pace_ms > 0 {
                    if backspaces > 0 {
                        for _ in 0..backspaces {
                            push_vk_tap(&mut buf, VK_BACK, false);
                        }
                        delivered &= flush_inputs(&buf);
                        buf.clear();
                        if !text.is_empty() {
                            thread::sleep(Duration::from_millis(pace_ms.min(200) as u64));
                        }
                    }
                    if !text.is_empty() {
                        push_unicode_text(&mut buf, &text);
                        delivered &= flush_inputs(&buf);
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
                    delivered &= flush_inputs(&buf);
                } else {
                    for _ in 0..backspaces {
                        push_vk_tap(&mut buf, VK_BACK, false);
                    }
                    push_unicode_text(&mut buf, &text);
                    delivered &= flush_inputs(&buf);
                }
                // Only keys the user is still holding go back down.
                if !held_ctrl.is_empty() {
                    let still_held: Vec<_> = hook::held_ctrl_keys().collect();
                    buf.clear();
                    push_ctrl_keys(&mut buf, &still_held, KEYBD_EVENT_FLAGS(0));
                    delivered &= flush_inputs(&buf);
                }
            }
            SendJob::ReplaceCursor {
                backspaces,
                text,
                move_left,
                move_right,
                forward_deletes,
                pace_ms,
            } => {
                // Temporarily release both Ctrl and Shift so `VK_BACK`, `VK_DELETE`, `VK_LEFT`,
                // and `VK_RIGHT` never become `Shift+Left` (selecting the closing bracket) or
                // `Shift+Delete` (cutting text).
                let held_ctrl: Vec<_> = hook::held_ctrl_keys().collect();
                let held_shift: Vec<_> = hook::held_shift_keys().collect();
                if !held_ctrl.is_empty() || !held_shift.is_empty() {
                    push_ctrl_keys(&mut buf, &held_ctrl, KEYEVENTF_KEYUP);
                    push_ctrl_keys(&mut buf, &held_shift, KEYEVENTF_KEYUP);
                    delivered &= flush_inputs(&buf);
                    buf.clear();
                }
                if backspaces > 0 {
                    for _ in 0..backspaces {
                        push_vk_tap(&mut buf, VK_BACK, false);
                    }
                    delivered &= flush_inputs(&buf);
                    buf.clear();
                    if pace_ms > 0 && !text.is_empty() {
                        thread::sleep(Duration::from_millis(pace_ms.min(50) as u64));
                    }
                }
                if !text.is_empty() {
                    push_unicode_text(&mut buf, &text);
                }
                for _ in 0..forward_deletes {
                    push_vk_tap(&mut buf, VK_DELETE, true);
                }
                for _ in 0..move_left {
                    push_vk_tap(&mut buf, VK_LEFT, true);
                }
                for _ in 0..move_right {
                    push_vk_tap(&mut buf, VK_RIGHT, true);
                }
                delivered &= flush_inputs(&buf);
                if !held_ctrl.is_empty() || !held_shift.is_empty() {
                    let still_ctrl: Vec<_> = hook::held_ctrl_keys().collect();
                    let still_shift: Vec<_> = hook::held_shift_keys().collect();
                    buf.clear();
                    push_ctrl_keys(&mut buf, &still_ctrl, KEYBD_EVENT_FLAGS(0));
                    push_ctrl_keys(&mut buf, &still_shift, KEYBD_EVENT_FLAGS(0));
                    delivered &= flush_inputs(&buf);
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
                delivered &= flush_inputs(&buf);
            }
            SendJob::Quit => {
                restore_clipboard(&mut saved_clipboard);
                break;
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
                delivered &= flush_inputs(&buf);
            }
        }

        trace_event!("ev": "sent", "ok": delivered);
        if !delivered {
            // The screen no longer matches the typing buffer: start the next word from scratch.
            diag::log("SendInput rejected part of a replacement; typing state reset");
            if let Ok(mut session) = shared.session.lock() {
                session.reset();
            }
        }
    }
}
