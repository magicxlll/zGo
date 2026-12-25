use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicBool, Ordering},
};

use windows::Win32::{
    Foundation::{LPARAM, LRESULT, WPARAM},
    System::{
        LibraryLoader::GetModuleHandleW, SystemInformation::GetTickCount64,
        Threading::GetCurrentThreadId,
    },
    UI::{
        Input::KeyboardAndMouse::{
            GetKeyState, VK_BACK, VK_CAPITAL, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE,
            VK_F6, VK_HOME, VK_INSERT, VK_LCONTROL, VK_LEFT, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU,
            VK_NEXT, VK_NUMPAD0, VK_NUMPAD9, VK_OEM_1, VK_OEM_2, VK_OEM_3, VK_OEM_4, VK_OEM_5,
            VK_OEM_6, VK_OEM_7, VK_OEM_COMMA, VK_OEM_MINUS, VK_OEM_PERIOD, VK_OEM_PLUS, VK_PRIOR,
            VK_RCONTROL, VK_RETURN, VK_RIGHT, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_SPACE,
            VK_TAB, VK_UP,
        },
        WindowsAndMessaging::{
            CallNextHookEx, DispatchMessageW, GetMessageW, HHOOK, KBDLLHOOKSTRUCT, LLKHF_INJECTED,
            MSG, PM_NOREMOVE, PeekMessageW, SetWindowsHookExW, TranslateMessage,
            UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN,
            WM_MBUTTONDOWN, WM_RBUTTONDOWN, WM_SYSKEYDOWN, WM_SYSKEYUP,
        },
    },
};
use zgo_core::{SessionAction, SessionKey, ToggleHotkey};

use crate::state::{
    SendJob, SharedApp, WM_APP_CONVERT_CLIPBOARD, WM_THREAD_QUIT, WM_THREAD_REINSTALL_HOOK,
    ZGO_INJECTED_TAG,
};

static SHARED: OnceLock<Arc<SharedApp>> = OnceLock::new();

static CTRL_LEFT: AtomicBool = AtomicBool::new(false);
static CTRL_RIGHT: AtomicBool = AtomicBool::new(false);
static ALT_LEFT: AtomicBool = AtomicBool::new(false);
static ALT_RIGHT: AtomicBool = AtomicBool::new(false);
static SHIFT_LEFT: AtomicBool = AtomicBool::new(false);
static SHIFT_RIGHT: AtomicBool = AtomicBool::new(false);
static WIN_LEFT: AtomicBool = AtomicBool::new(false);
static WIN_RIGHT: AtomicBool = AtomicBool::new(false);

static CHORD_CTRL_SHIFT_ARMED: AtomicBool = AtomicBool::new(false);
static CHORD_ALT_SHIFT_ARMED: AtomicBool = AtomicBool::new(false);
static CHORD_TAINTED: AtomicBool = AtomicBool::new(false);

pub fn set_shared(shared: Arc<SharedApp>) {
    let _ = SHARED.set(shared);
}

#[inline]
pub fn is_ctrl_down() -> bool {
    CTRL_LEFT.load(Ordering::Relaxed) || CTRL_RIGHT.load(Ordering::Relaxed)
}

#[inline]
pub fn is_alt_down() -> bool {
    ALT_LEFT.load(Ordering::Relaxed) || ALT_RIGHT.load(Ordering::Relaxed)
}

#[inline]
pub fn is_shift_down() -> bool {
    SHIFT_LEFT.load(Ordering::Relaxed) || SHIFT_RIGHT.load(Ordering::Relaxed)
}

#[inline]
pub fn is_win_down() -> bool {
    WIN_LEFT.load(Ordering::Relaxed) || WIN_RIGHT.load(Ordering::Relaxed)
}

fn update_heartbeat(shared: &SharedApp) {
    let now = unsafe { GetTickCount64() };
    shared.hook_heartbeat_ms.store(now, Ordering::Relaxed);
}

fn reset_modifiers() {
    CTRL_LEFT.store(false, Ordering::Relaxed);
    CTRL_RIGHT.store(false, Ordering::Relaxed);
    ALT_LEFT.store(false, Ordering::Relaxed);
    ALT_RIGHT.store(false, Ordering::Relaxed);
    SHIFT_LEFT.store(false, Ordering::Relaxed);
    SHIFT_RIGHT.store(false, Ordering::Relaxed);
    WIN_LEFT.store(false, Ordering::Relaxed);
    WIN_RIGHT.store(false, Ordering::Relaxed);
    CHORD_CTRL_SHIFT_ARMED.store(false, Ordering::Relaxed);
    CHORD_ALT_SHIFT_ARMED.store(false, Ordering::Relaxed);
    CHORD_TAINTED.store(false, Ordering::Relaxed);
}

fn is_modifier_vk(vk: u16) -> bool {
    matches!(
        vk,
        x if x == VK_LCONTROL.0
            || x == VK_RCONTROL.0
            || x == VK_CONTROL.0
            || x == VK_LMENU.0
            || x == VK_RMENU.0
            || x == VK_MENU.0
            || x == VK_LSHIFT.0
            || x == VK_RSHIFT.0
            || x == VK_SHIFT.0
            || x == VK_LWIN.0
            || x == VK_RWIN.0
    )
}

fn track_modifier(vk: u16, is_down: bool) -> bool {
    if vk == VK_LCONTROL.0 {
        CTRL_LEFT.store(is_down, Ordering::Relaxed);
    } else if vk == VK_RCONTROL.0 {
        CTRL_RIGHT.store(is_down, Ordering::Relaxed);
    } else if vk == VK_CONTROL.0 {
        CTRL_LEFT.store(is_down, Ordering::Relaxed);
    } else if vk == VK_LMENU.0 {
        ALT_LEFT.store(is_down, Ordering::Relaxed);
    } else if vk == VK_RMENU.0 {
        ALT_RIGHT.store(is_down, Ordering::Relaxed);
    } else if vk == VK_MENU.0 {
        ALT_LEFT.store(is_down, Ordering::Relaxed);
    } else if vk == VK_LSHIFT.0 {
        SHIFT_LEFT.store(is_down, Ordering::Relaxed);
    } else if vk == VK_RSHIFT.0 {
        SHIFT_RIGHT.store(is_down, Ordering::Relaxed);
    } else if vk == VK_SHIFT.0 {
        SHIFT_LEFT.store(is_down, Ordering::Relaxed);
    } else if vk == VK_LWIN.0 {
        WIN_LEFT.store(is_down, Ordering::Relaxed);
    } else if vk == VK_RWIN.0 {
        WIN_RIGHT.store(is_down, Ordering::Relaxed);
    } else {
        return false;
    }

    let ctrl = is_ctrl_down();
    let alt = is_alt_down();
    let shift = is_shift_down();
    let win = is_win_down();

    if is_down {
        if ctrl && shift && !alt && !win {
            CHORD_CTRL_SHIFT_ARMED.store(true, Ordering::Relaxed);
            CHORD_TAINTED.store(false, Ordering::Relaxed);
        } else if alt && shift && !ctrl && !win {
            CHORD_ALT_SHIFT_ARMED.store(true, Ordering::Relaxed);
            CHORD_TAINTED.store(false, Ordering::Relaxed);
        } else if alt || win {
            CHORD_CTRL_SHIFT_ARMED.store(false, Ordering::Relaxed);
            if ctrl || win {
                CHORD_ALT_SHIFT_ARMED.store(false, Ordering::Relaxed);
            }
        }
    }
    true
}

fn check_tap_release_toggle(shared: &SharedApp) {
    let ctrl = is_ctrl_down();
    let alt = is_alt_down();
    let shift = is_shift_down();
    let win = is_win_down();

    // Only fire when the entire chord has been released cleanly.
    if ctrl || alt || shift || win {
        return;
    }

    let tainted = CHORD_TAINTED.swap(false, Ordering::Relaxed);
    let cs_armed = CHORD_CTRL_SHIFT_ARMED.swap(false, Ordering::Relaxed);
    let as_armed = CHORD_ALT_SHIFT_ARMED.swap(false, Ordering::Relaxed);
    if tainted || (!cs_armed && !as_armed) {
        return;
    }

    let Ok(mut state) = shared.engine.lock() else {
        return;
    };
    let should_toggle = match state.config.toggle_hotkey {
        ToggleHotkey::CtrlShift => cs_armed,
        ToggleHotkey::AltShift => as_armed,
        ToggleHotkey::AltZ => false,
    };
    if should_toggle {
        let next = !state.session.is_enabled();
        state.session.set_enabled(next);
        state.config.enabled = next;
        state.session.reset();
        let app_name = state.active_app.name.clone();
        if state.config.smart_switch && !app_name.is_empty() && !state.active_app.excluded {
            state.config.app_lang_memory.insert(app_name, next);
        }
        drop(state);
        shared.notify_state_changed();
    }
}

fn toggle_enabled_try_lock(shared: &SharedApp) {
    let Ok(mut state) = shared.engine.try_lock() else {
        return;
    };
    let next = !state.session.is_enabled();
    state.session.set_enabled(next);
    state.config.enabled = next;
    state.session.reset();
    let app_name = state.active_app.name.clone();
    if state.config.smart_switch && !app_name.is_empty() && !state.active_app.excluded {
        state.config.app_lang_memory.insert(app_name, next);
    }
    drop(state);
    shared.notify_state_changed();
}

fn is_caps_lock_on() -> bool {
    (unsafe { GetKeyState(VK_CAPITAL.0 as i32) } & 0x0001) != 0
}

fn translate_vk(vk: u16, shift: bool, caps: bool) -> Option<SessionKey> {
    if (0x41..=0x5A).contains(&vk) {
        let upper = shift ^ caps;
        let base = if upper { b'A' } else { b'a' };
        let ch = (base + (vk as u8 - 0x41)) as char;
        return Some(SessionKey::Char(ch));
    }
    if (0x30..=0x39).contains(&vk) {
        let idx = (vk - 0x30) as usize;
        if shift {
            const SHIFTED: [char; 10] = [')', '!', '@', '#', '$', '%', '^', '&', '*', '('];
            return Some(SessionKey::Char(SHIFTED[idx]));
        }
        return Some(SessionKey::Char((b'0' + idx as u8) as char));
    }
    if (VK_NUMPAD0.0..=VK_NUMPAD9.0).contains(&vk) {
        let ch = (b'0' + (vk - VK_NUMPAD0.0) as u8) as char;
        return Some(SessionKey::Char(ch));
    }

    match vk {
        x if x == VK_BACK.0 => Some(SessionKey::Backspace),
        x if x == VK_RETURN.0 => Some(SessionKey::Enter),
        x if x == VK_SPACE.0 => Some(SessionKey::Space),
        x if x == VK_TAB.0 => Some(SessionKey::Tab),
        x if x == VK_ESCAPE.0 => Some(SessionKey::Escape),
        x if x == VK_LEFT.0
            || x == VK_RIGHT.0
            || x == VK_UP.0
            || x == VK_DOWN.0
            || x == VK_HOME.0
            || x == VK_END.0
            || x == VK_PRIOR.0
            || x == VK_NEXT.0
            || x == VK_DELETE.0
            || x == VK_INSERT.0 =>
        {
            Some(SessionKey::Boundary)
        }
        x if x == VK_OEM_1.0 => Some(SessionKey::Char(if shift { ':' } else { ';' })),
        x if x == VK_OEM_PLUS.0 => Some(SessionKey::Char(if shift { '+' } else { '=' })),
        x if x == VK_OEM_COMMA.0 => Some(SessionKey::Char(if shift { '<' } else { ',' })),
        x if x == VK_OEM_MINUS.0 => Some(SessionKey::Char(if shift { '_' } else { '-' })),
        x if x == VK_OEM_PERIOD.0 => Some(SessionKey::Char(if shift { '>' } else { '.' })),
        x if x == VK_OEM_2.0 => Some(SessionKey::Char(if shift { '?' } else { '/' })),
        x if x == VK_OEM_3.0 => Some(SessionKey::Char(if shift { '~' } else { '`' })),
        x if x == VK_OEM_4.0 => Some(SessionKey::Char(if shift { '{' } else { '[' })),
        x if x == VK_OEM_5.0 => Some(SessionKey::Char(if shift { '|' } else { '\\' })),
        x if x == VK_OEM_6.0 => Some(SessionKey::Char(if shift { '}' } else { ']' })),
        x if x == VK_OEM_7.0 => Some(SessionKey::Char(if shift { '"' } else { '\'' })),
        0x6A => Some(SessionKey::Char('*')),
        0x6B => Some(SessionKey::Char('+')),
        0x6D => Some(SessionKey::Char('-')),
        0x6E => Some(SessionKey::Char('.')),
        0x6F => Some(SessionKey::Char('/')),
        _ => None,
    }
}

fn handle_keyboard(n_code: i32, w_param: WPARAM, l_param: LPARAM) -> Option<LRESULT> {
    if n_code < 0 {
        return None;
    }
    let shared = SHARED.get()?;
    update_heartbeat(shared);

    let msg = w_param.0 as u32;
    let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
    let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
    if !is_down && !is_up {
        return None;
    }

    let kbd_ptr = l_param.0 as *const KBDLLHOOKSTRUCT;
    if kbd_ptr.is_null() {
        return None;
    }
    let kbd = unsafe { &*kbd_ptr };

    // Never re-process our own or any other injected keystrokes.
    if kbd.dwExtraInfo == ZGO_INJECTED_TAG || (kbd.flags.0 & LLKHF_INJECTED.0) != 0 {
        return None;
    }

    let vk = kbd.vkCode as u16;

    if is_modifier_vk(vk) {
        track_modifier(vk, is_down);
        if is_up {
            check_tap_release_toggle(shared);
        }
        return None;
    }

    if is_up {
        return None;
    }

    // Any non-modifier keydown taints tap-release modifier chords.
    CHORD_TAINTED.store(true, Ordering::Relaxed);

    let ctrl = is_ctrl_down();
    let alt = is_alt_down();
    let shift = is_shift_down();
    let win = is_win_down();

    // Quick hotkey: Ctrl+Shift+R — rescue last word.
    if ctrl && shift && !alt && !win && vk == b'R' as u16 {
        let Ok(mut state) = shared.engine.try_lock() else {
            return None;
        };
        let use_shift_left = state.active_app.use_shift_left;
        if let SessionAction::Replace { backspaces, text } = state.session.rescue_last_word() {
            let _ = shared.sender_tx.try_send(SendJob {
                backspaces,
                text,
                use_shift_left,
            });
            return Some(LRESULT(1));
        }
        return None;
    }

    // Quick hotkey: Ctrl+Shift+F6 — convert clipboard now.
    if ctrl && shift && !alt && !win && vk == VK_F6.0 {
        shared.post_tray(WM_APP_CONVERT_CLIPBOARD);
        return Some(LRESULT(1));
    }

    // Toggle hotkey: Alt+Z.
    if alt && !ctrl && !shift && !win && vk == b'Z' as u16 {
        let is_alt_z = shared
            .engine
            .try_lock()
            .is_ok_and(|s| s.config.toggle_hotkey == ToggleHotkey::AltZ);
        if is_alt_z {
            toggle_enabled_try_lock(shared);
            return Some(LRESULT(1));
        }
    }

    // Any system shortcut modifier held: reset typing buffer and pass through.
    if ctrl || alt || win {
        if let Ok(mut state) = shared.engine.try_lock() {
            state.session.reset();
        }
        return None;
    }

    let key = translate_vk(vk, shift, is_caps_lock_on())?;

    // CRITICAL: never block the low-level keyboard hook. If the mutex is contended, pass through.
    let Ok(mut state) = shared.engine.try_lock() else {
        return None;
    };
    if state.active_app.excluded {
        return None;
    }
    let use_shift_left = state.active_app.use_shift_left;
    let action = state.session.process_key(key);
    drop(state);

    match action {
        SessionAction::PassThrough => None,
        SessionAction::Consume => Some(LRESULT(1)),
        SessionAction::Replace { backspaces, text } => {
            if shared
                .sender_tx
                .try_send(SendJob {
                    backspaces,
                    text,
                    use_shift_left,
                })
                .is_ok()
            {
                Some(LRESULT(1))
            } else {
                None
            }
        }
    }
}

extern "system" fn low_level_keyboard_proc(
    n_code: i32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    let result = std::panic::catch_unwind(|| handle_keyboard(n_code, w_param, l_param));
    if let Ok(Some(consumed)) = result {
        return consumed;
    }
    unsafe { CallNextHookEx(HHOOK::default(), n_code, w_param, l_param) }
}

extern "system" fn low_level_mouse_proc(n_code: i32, w_param: WPARAM, l_param: LPARAM) -> LRESULT {
    let _ = std::panic::catch_unwind(|| {
        if n_code < 0 {
            return;
        }
        let msg = w_param.0 as u32;
        if (msg == WM_LBUTTONDOWN || msg == WM_RBUTTONDOWN || msg == WM_MBUTTONDOWN)
            && let Some(shared) = SHARED.get()
        {
            update_heartbeat(shared);
            if let Ok(mut state) = shared.engine.try_lock() {
                state.session.reset();
            }
        }
    });
    unsafe { CallNextHookEx(HHOOK::default(), n_code, w_param, l_param) }
}

fn install_hooks() -> (Option<HHOOK>, Option<HHOOK>) {
    let hmod = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
    let kbd =
        unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(low_level_keyboard_proc), hmod, 0) }.ok();
    let mouse = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(low_level_mouse_proc), hmod, 0) }.ok();
    (kbd, mouse)
}

fn uninstall_hooks(kbd: &mut Option<HHOOK>, mouse: &mut Option<HHOOK>) {
    if let Some(h) = kbd.take() {
        unsafe {
            let _ = UnhookWindowsHookEx(h);
        }
    }
    if let Some(h) = mouse.take() {
        unsafe {
            let _ = UnhookWindowsHookEx(h);
        }
    }
}

pub fn run_hook_loop(shared: Arc<SharedApp>) {
    let tid = unsafe { GetCurrentThreadId() };
    shared.hook_thread_id.store(tid, Ordering::Release);

    // Ensure the thread message queue exists before other threads call PostThreadMessageW.
    let mut init_msg = MSG::default();
    unsafe {
        let _ = PeekMessageW(&mut init_msg, None, 0, 0, PM_NOREMOVE);
    }

    reset_modifiers();
    let (mut kbd_hook, mut mouse_hook) = install_hooks();
    let active = kbd_hook.is_some();
    shared.hook_active.store(active, Ordering::Release);
    if !active {
        shared.set_last_error(Some(
            "Không thể cài đặt hook bàn phím hệ thống.".to_string(),
        ));
    } else {
        update_heartbeat(&shared);
        shared.notify_state_changed();
    }

    let mut msg = MSG::default();
    loop {
        let ret = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if ret.0 <= 0 {
            break;
        }
        match msg.message {
            WM_THREAD_REINSTALL_HOOK => {
                uninstall_hooks(&mut kbd_hook, &mut mouse_hook);
                reset_modifiers();
                let (new_kbd, new_mouse) = install_hooks();
                kbd_hook = new_kbd;
                mouse_hook = new_mouse;
                let ok = kbd_hook.is_some();
                shared.hook_active.store(ok, Ordering::Release);
                if ok {
                    update_heartbeat(&shared);
                    shared.set_last_error(None);
                } else {
                    shared
                        .set_last_error(Some("Khởi động lại hook bàn phím thất bại.".to_string()));
                }
            }
            WM_THREAD_QUIT => break,
            _ => unsafe {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            },
        }
    }

    uninstall_hooks(&mut kbd_hook, &mut mouse_hook);
    shared.hook_active.store(false, Ordering::Release);
    shared.hook_thread_id.store(0, Ordering::Release);
}
