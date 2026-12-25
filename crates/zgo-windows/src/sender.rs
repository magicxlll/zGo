use std::sync::mpsc::Receiver;

use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, SendInput, VIRTUAL_KEY, VK_BACK, VK_LEFT, VK_SHIFT,
};

use crate::{
    hook,
    state::{SendJob, ZGO_INJECTED_TAG},
};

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

pub fn run_sender_loop(rx: Receiver<SendJob>) {
    let mut buf: Vec<INPUT> = Vec::with_capacity(128);

    while let Ok(job) = rx.recv() {
        buf.clear();

        if job.use_shift_left && job.backspaces > 0 {
            let need_shift = !hook::is_shift_down();
            if need_shift {
                buf.push(vk_input(VK_SHIFT, KEYBD_EVENT_FLAGS(0)));
            }
            for _ in 0..job.backspaces {
                push_vk_tap(&mut buf, VK_LEFT, true);
            }
            if need_shift {
                buf.push(vk_input(VK_SHIFT, KEYEVENTF_KEYUP));
            }
            push_unicode_text(&mut buf, &job.text);
            flush_inputs(&buf);
        } else {
            for _ in 0..job.backspaces {
                push_vk_tap(&mut buf, VK_BACK, false);
            }
            push_unicode_text(&mut buf, &job.text);
            flush_inputs(&buf);
        }
    }
}
