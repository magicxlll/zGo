use std::{
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use windows::Win32::{
    Foundation::{LPARAM, LRESULT, WPARAM},
    System::{
        LibraryLoader::GetModuleHandleW,
        SystemInformation::GetTickCount64,
        Threading::{
            GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL,
        },
    },
    UI::{
        Input::KeyboardAndMouse::{
            GetKeyState, VIRTUAL_KEY, VK_BACK, VK_CAPITAL, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END,
            VK_ESCAPE, VK_HOME, VK_INSERT, VK_LCONTROL, VK_LEFT, VK_LMENU, VK_LSHIFT, VK_LWIN,
            VK_MENU, VK_NEXT, VK_NUMPAD0, VK_NUMPAD9, VK_OEM_1, VK_OEM_2, VK_OEM_3, VK_OEM_4,
            VK_OEM_5, VK_OEM_6, VK_OEM_7, VK_OEM_COMMA, VK_OEM_MINUS, VK_OEM_PERIOD, VK_OEM_PLUS,
            VK_PRIOR, VK_RCONTROL, VK_RETURN, VK_RIGHT, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT,
            VK_SPACE, VK_TAB, VK_UP,
        },
        WindowsAndMessaging::{
            CallNextHookEx, DispatchMessageW, GetMessageW, HHOOK, KBDLLHOOKSTRUCT, LLKHF_EXTENDED,
            LLKHF_INJECTED, MSG, PM_NOREMOVE, PeekMessageW, SetWindowsHookExW, TranslateMessage,
            UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
        },
    },
};
use zgo_core::{
    AppProfile, BackspaceAction, GhostSuggestion, SessionAction, SessionKey, SmartEnterResult,
    autocorrect_english_word, shrink_suggestion, split_first_word,
};

use crate::{
    diag, ghost_overlay,
    state::{
        SendJob, SharedApp, WM_APP_CONVERT_CLIPBOARD, WM_APP_OCR_TRANSLATE, WM_APP_OPEN_SEARCH,
        WM_APP_OPEN_TRANSLATE, WM_APP_TRANSLATE_SELECTION, WM_THREAD_QUIT,
        WM_THREAD_REINSTALL_HOOK, ZGO_INJECTED_TAG, matches_translate_hotkey, u8_to_app_profile,
    },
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
static PREV_BS_DOWN: AtomicBool = AtomicBool::new(false);
/// A key passed through while the session was busy, so its buffer no longer matches the screen.
static MISSED_KEY: AtomicBool = AtomicBool::new(false);

/// 256-bit table matching consumed WM_KEYDOWN events to their WM_KEYUP events so no stray
/// keyup leaks into the target application.
static CONSUMED_VKS: [AtomicU64; 4] = [
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
];

pub fn set_shared(shared: Arc<SharedApp>) {
    let _ = SHARED.set(shared);
}

#[inline]
pub fn is_ctrl_down() -> bool {
    CTRL_LEFT.load(Ordering::Relaxed) || CTRL_RIGHT.load(Ordering::Relaxed)
}

/// Physically held Ctrl keys as `(virtual key, extended)`.
pub fn held_ctrl_keys() -> impl Iterator<Item = (VIRTUAL_KEY, bool)> {
    [
        (&CTRL_LEFT, VK_LCONTROL, false),
        (&CTRL_RIGHT, VK_RCONTROL, true),
    ]
    .into_iter()
    .filter(|(held, ..)| held.load(Ordering::Relaxed))
    .map(|(_, vk, extended)| (vk, extended))
}

/// Physically held Shift keys as `(virtual key, extended)`.
pub fn held_shift_keys() -> impl Iterator<Item = (VIRTUAL_KEY, bool)> {
    [
        (&SHIFT_LEFT, VK_LSHIFT, false),
        (&SHIFT_RIGHT, VK_RSHIFT, false),
    ]
    .into_iter()
    .filter(|(held, ..)| held.load(Ordering::Relaxed))
    .map(|(_, vk, extended)| (vk, extended))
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

#[inline]
fn mark_vk_consumed(vk: u16) {
    if vk < 256 {
        let idx = (vk as usize) >> 6;
        let bit = 1u64 << (vk & 63);
        CONSUMED_VKS[idx].fetch_or(bit, Ordering::Relaxed);
    }
}

#[inline]
fn take_vk_consumed(vk: u16) -> bool {
    if vk < 256 {
        let idx = (vk as usize) >> 6;
        let bit = 1u64 << (vk & 63);
        (CONSUMED_VKS[idx].fetch_and(!bit, Ordering::Relaxed) & bit) != 0
    } else {
        false
    }
}

#[inline]
fn consume_key(vk: u16) -> Option<LRESULT> {
    mark_vk_consumed(vk);
    Some(LRESULT(1))
}

#[inline]
fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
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
    PREV_BS_DOWN.store(false, Ordering::Relaxed);
    for slot in &CONSUMED_VKS {
        slot.store(0, Ordering::Relaxed);
    }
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
    if vk == VK_LCONTROL.0 || vk == VK_CONTROL.0 {
        CTRL_LEFT.store(is_down, Ordering::Relaxed);
    } else if vk == VK_RCONTROL.0 {
        CTRL_RIGHT.store(is_down, Ordering::Relaxed);
    } else if vk == VK_LMENU.0 || vk == VK_MENU.0 {
        ALT_LEFT.store(is_down, Ordering::Relaxed);
    } else if vk == VK_RMENU.0 {
        ALT_RIGHT.store(is_down, Ordering::Relaxed);
    } else if vk == VK_LSHIFT.0 || vk == VK_SHIFT.0 {
        SHIFT_LEFT.store(is_down, Ordering::Relaxed);
    } else if vk == VK_RSHIFT.0 {
        SHIFT_RIGHT.store(is_down, Ordering::Relaxed);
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

fn toggle_enabled_try_lock(shared: &SharedApp) {
    let next = !shared.vn_enabled.load(Ordering::Acquire);
    shared.vn_enabled.store(next, Ordering::Release);
    shared.clear_active_ghost();
    ghost_overlay::hide();

    if let Ok(mut session) = shared.session.try_lock() {
        session.set_enabled(next);
        session.reset();
    }
    if let Ok(mut state) = shared.engine.try_lock() {
        state.config.enabled = next;
        let app_name = state.active_app.name.clone();
        if state.config.smart_switch && !app_name.is_empty() && !state.active_app.excluded {
            state.config.app_lang_memory.insert(app_name, next);
        }
    }
    shared.notify_state_changed();
}

fn check_tap_release_toggle(shared: &SharedApp) {
    if is_ctrl_down() || is_alt_down() || is_shift_down() || is_win_down() {
        return;
    }

    let tainted = CHORD_TAINTED.swap(false, Ordering::Relaxed);
    let cs_armed = CHORD_CTRL_SHIFT_ARMED.swap(false, Ordering::Relaxed);
    let as_armed = CHORD_ALT_SHIFT_ARMED.swap(false, Ordering::Relaxed);
    if tainted || (!cs_armed && !as_armed) {
        return;
    }

    if shared.toggle_hotkey_custom_packed.load(Ordering::Relaxed) != 0 {
        return;
    }
    let kind = shared.toggle_hotkey_kind.load(Ordering::Acquire);
    let should_toggle = (kind == 0 && cs_armed) || (kind == 2 && as_armed);
    if should_toggle {
        toggle_enabled_try_lock(shared);
    }
}

fn is_caps_lock_on() -> bool {
    (unsafe { GetKeyState(VK_CAPITAL.0 as i32) } & 0x0001) != 0
}

fn is_nav_or_clear_vk(vk: u16) -> bool {
    vk == VK_ESCAPE.0
        || vk == VK_LEFT.0
        || vk == VK_RIGHT.0
        || vk == VK_UP.0
        || vk == VK_DOWN.0
        || vk == VK_HOME.0
        || vk == VK_END.0
        || vk == VK_PRIOR.0
        || vk == VK_NEXT.0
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
    // The numeric keypad always types digits: it must never add VNI tones.
    if (VK_NUMPAD0.0..=VK_NUMPAD9.0).contains(&vk) {
        return Some(SessionKey::Boundary);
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

fn replace_job(
    shared: &SharedApp,
    backspaces: usize,
    text: String,
    profile: AppProfile,
) -> SendJob {
    let is_terminal = profile == AppProfile::CodeTerminal;
    let is_cad = profile == AppProfile::CadClipboard;
    let is_browser = profile == AppProfile::BrowserOmnibox;
    let use_clipboard = is_cad && shared.cad_auto_clipboard.load(Ordering::Relaxed);
    let use_shift_left = if is_terminal || is_cad || is_browser {
        false
    } else {
        shared.active_use_shift_left.load(Ordering::Relaxed)
    };
    // Browsers get deletion and text in one batch: a pause lets the page draw the gap.
    let pace_ms = if is_terminal {
        shared.terminal_pace_ms.load(Ordering::Relaxed)
    } else {
        0
    };
    SendJob::Replace {
        backspaces,
        removed: String::new(),
        text,
        use_shift_left,
        pace_ms,
        use_clipboard,
        address_bar: is_browser && shared.in_address_bar.load(Ordering::Relaxed),
    }
}

fn hide_ghost(shared: &SharedApp) {
    shared.clear_active_ghost();
    ghost_overlay::hide();
}

/// Shrinks, replaces, or dismisses the suggestion after `key` changed the line. Prediction itself
/// runs on the overlay thread.
fn update_ghost(shared: &SharedApp, key: SessionKey, action: &SessionAction, line: String) {
    let dark = shared.dark_mode_active.load(Ordering::Relaxed);
    if ghost_overlay::is_visible()
        && let Some(shown) = shared.peek_active_ghost()
    {
        let typed = match key {
            SessionKey::Char(c) => Some(c),
            SessionKey::Space => Some(' '),
            _ => None,
        };
        // A replacement only rewrites the current word (tones), so it says nothing about interest.
        if let Some(c) = typed.filter(|_| *action == SessionAction::PassThrough) {
            if let Some(rest) = shrink_suggestion(&shown, c.encode_utf8(&mut [0; 4])) {
                let text = rest.suffix.clone();
                if shared.try_set_active_ghost(rest) {
                    ghost_overlay::update(text, dark);
                    return;
                }
            } else {
                shared.queue_ghost_outcome(shown, false);
            }
        }
    }
    shared.clear_active_ghost();
    ghost_overlay::predict(line, dark);
}

/// Inserts `suggestion`, returning whether the triggering key must be swallowed.
fn accept_ghost(shared: &SharedApp, suggestion: &GhostSuggestion, profile: AppProfile) -> bool {
    let Ok(mut session) = shared.session.try_lock() else {
        return false;
    };
    let SessionAction::Replace { backspaces, text } = session.accept_ghost(suggestion) else {
        return false;
    };
    drop(session);
    shared.queue_ghost_outcome(suggestion.clone(), true);
    shared.enqueue_send(replace_job(shared, backspaces, text, profile))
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

    // Never re-process zGo's own injected events. For external injected events (remote desktop
    // hosts such as SkyPC/UltraViewer/RustDesk), honor `process_remote_keys` and skip VK_PACKET.
    if kbd.dwExtraInfo == ZGO_INJECTED_TAG {
        return None;
    }
    if (kbd.flags.0 & LLKHF_INJECTED.0) != 0
        && (!shared.process_remote_keys.load(Ordering::Relaxed) || kbd.vkCode == 0xE7)
    {
        return None;
    }

    let vk = kbd.vkCode as u16;
    let extended = (kbd.flags.0 & LLKHF_EXTENDED.0) != 0;

    if is_modifier_vk(vk) {
        track_modifier(vk, is_down);
        if is_up {
            check_tap_release_toggle(shared);
        }
        return None;
    }

    if is_up {
        if vk == VK_BACK.0 {
            PREV_BS_DOWN.store(false, Ordering::Relaxed);
        }
        if take_vk_consumed(vk) {
            return Some(LRESULT(1));
        }
        return None;
    }

    // Any non-modifier keydown taints tap-release modifier chords and hides the selection icon.
    CHORD_TAINTED.store(true, Ordering::Relaxed);
    crate::selection_icon::hide();
    let is_bs_key = vk == VK_BACK.0;
    let is_bs_repeat = if is_bs_key {
        PREV_BS_DOWN.swap(true, Ordering::Relaxed)
    } else {
        PREV_BS_DOWN.store(false, Ordering::Relaxed);
        false
    };

    let ctrl = is_ctrl_down();
    let alt = is_alt_down();
    let shift = is_shift_down();
    let win = is_win_down();

    // Diagnostic build: Ctrl+Alt+F9 marks "the text just went wrong".
    #[cfg(feature = "trace")]
    if crate::trace::is_on() && ctrl && alt && !shift && !win && vk == 0x78 {
        crate::trace::mark();
        return consume_key(vk);
    }

    // Configurable hotkey: rescue last word.
    if matches_translate_hotkey(
        shared.rescue_hotkey_packed.load(Ordering::Relaxed),
        ctrl,
        shift,
        alt,
        win,
        vk,
    ) {
        hide_ghost(shared);
        let profile = u8_to_app_profile(shared.active_profile.load(Ordering::Relaxed));
        let Ok(mut session) = shared.session.try_lock() else {
            return None;
        };
        if let SessionAction::Replace { backspaces, text } = session.rescue_last_word() {
            drop(session);
            let job = replace_job(shared, backspaces, text, profile);
            if shared.enqueue_send(job) {
                return consume_key(vk);
            }
        }
        return None;
    }

    // Configurable hotkey: convert clipboard now.
    if matches_translate_hotkey(
        shared.convert_hotkey_packed.load(Ordering::Relaxed),
        ctrl,
        shift,
        alt,
        win,
        vk,
    ) {
        shared.post_tray(WM_APP_CONVERT_CLIPBOARD);
        return consume_key(vk);
    }

    // Custom recorded toggle hotkey (e.g. ctrl_shift_k).
    let custom_toggle = shared.toggle_hotkey_custom_packed.load(Ordering::Relaxed);
    if custom_toggle != 0 && matches_translate_hotkey(custom_toggle, ctrl, shift, alt, win, vk) {
        toggle_enabled_try_lock(shared);
        return consume_key(vk);
    }

    // Configurable hotkey: cycle smart case of active selection or typing word/sentence.
    let sc_packed = shared.smart_case_hotkey_packed.load(Ordering::Relaxed);
    let active_prof = u8_to_app_profile(shared.active_profile.load(Ordering::Relaxed));
    if sc_packed != 0
        && !shared.active_excluded.load(Ordering::Relaxed)
        && !shared.is_field_protected.load(Ordering::Relaxed)
        && active_prof != AppProfile::CodeTerminal
        && matches_translate_hotkey(sc_packed, ctrl, shift, alt, win, vk)
    {
        let is_shift_a = sc_packed == crate::state::encode_hotkey_preset("shift_a");
        if crate::smart_case::is_cycle_armed() || shared.maybe_has_selection.load(Ordering::Relaxed)
        {
            shared.post_tray(crate::state::WM_APP_CYCLE_SMART_CASE);
            return consume_key(vk);
        }
        if let Ok(session) = shared.session.try_lock() {
            let line = session.current_line();
            if let Some((start, end, _kind)) = zgo_core::find_smart_case_range(line) {
                let target = line[start..end].to_string();
                let trailing_ws = line[end..].to_string();
                drop(session);
                crate::smart_case::set_pending_typing_target_try_lock(target, trailing_ws);
                shared.post_tray(crate::state::WM_APP_CYCLE_SMART_CASE);
                return consume_key(vk);
            }
        }
        if !is_shift_a {
            shared.post_tray(crate::state::WM_APP_CYCLE_SMART_CASE);
            return consume_key(vk);
        }
    }

    // Any other non-modifier keydown ends an active smart-case cycling burst.
    if crate::smart_case::is_cycle_armed() {
        crate::smart_case::reset_cycle_state();
    }

    // Configurable hotkey: open compact quick menu.
    if matches_translate_hotkey(
        shared.compact_hotkey_packed.load(Ordering::Relaxed),
        ctrl,
        shift,
        alt,
        win,
        vk,
    ) {
        shared.post_tray(crate::state::WM_APP_OPEN_SETTINGS);
        return consume_key(vk);
    }

    // Configurable hotkey: translate selected text into floating overlay.
    if matches_translate_hotkey(
        shared.tr_hotkey_selection.load(Ordering::Relaxed),
        ctrl,
        shift,
        alt,
        win,
        vk,
    ) {
        shared.post_tray(WM_APP_TRANSLATE_SELECTION);
        return consume_key(vk);
    }

    // Configurable hotkey: capture screen region OCR & translate.
    if matches_translate_hotkey(
        shared.tr_hotkey_ocr.load(Ordering::Relaxed),
        ctrl,
        shift,
        alt,
        win,
        vk,
    ) {
        shared.post_tray(WM_APP_OCR_TRANSLATE);
        return consume_key(vk);
    }

    // Configurable hotkey: open quick 2-pane translator panel.
    if matches_translate_hotkey(
        shared.tr_hotkey_panel.load(Ordering::Relaxed),
        ctrl,
        shift,
        alt,
        win,
        vk,
    ) {
        shared.post_tray(WM_APP_OPEN_TRANSLATE);
        return consume_key(vk);
    }

    // Configurable hotkey: open instant file & content search window.
    if matches_translate_hotkey(
        shared.search_hotkey_packed.load(Ordering::Relaxed),
        ctrl,
        shift,
        alt,
        win,
        vk,
    ) {
        shared.post_tray(WM_APP_OPEN_SEARCH);
        return consume_key(vk);
    }

    // Configurable hotkeys: Capture Studio & Super Clipboard.
    if matches_translate_hotkey(
        shared.capture_region_hotkey_packed.load(Ordering::Relaxed),
        ctrl,
        shift,
        alt,
        win,
        vk,
    ) {
        shared.post_tray(crate::state::WM_APP_CAPTURE_REGION);
        return consume_key(vk);
    }
    if matches_translate_hotkey(
        shared
            .capture_fullscreen_hotkey_packed
            .load(Ordering::Relaxed),
        ctrl,
        shift,
        alt,
        win,
        vk,
    ) {
        shared.post_tray(crate::state::WM_APP_CAPTURE_FULLSCREEN);
        return consume_key(vk);
    }
    if matches_translate_hotkey(
        shared.capture_record_hotkey_packed.load(Ordering::Relaxed),
        ctrl,
        shift,
        alt,
        win,
        vk,
    ) {
        shared.post_tray(crate::state::WM_APP_CAPTURE_RECORD_TOGGLE);
        return consume_key(vk);
    }
    if matches_translate_hotkey(
        shared.clipboard_hotkey_packed.load(Ordering::Relaxed),
        ctrl,
        shift,
        alt,
        win,
        vk,
    ) {
        shared.post_tray(crate::state::WM_APP_OPEN_CLIPBOARD);
        return consume_key(vk);
    }
    if matches_translate_hotkey(
        shared.clipboard_stack_hotkey_packed.load(Ordering::Relaxed),
        ctrl,
        shift,
        alt,
        win,
        vk,
    ) {
        shared.post_tray(crate::state::WM_APP_PASTE_STACK_NEXT);
        return consume_key(vk);
    }
    if matches_translate_hotkey(
        shared.scanner_hotkey_packed.load(Ordering::Relaxed),
        ctrl,
        shift,
        alt,
        win,
        vk,
    ) {
        shared.post_tray(crate::state::WM_APP_OPEN_SCANNER);
        return consume_key(vk);
    }

    // Toggle hotkey: Alt+Z (when no custom recorded toggle hotkey is active).
    if alt
        && !ctrl
        && !shift
        && !win
        && vk == b'Z' as u16
        && shared.toggle_hotkey_custom_packed.load(Ordering::Relaxed) == 0
        && shared.toggle_hotkey_kind.load(Ordering::Acquire) == 1
    {
        toggle_enabled_try_lock(shared);
        return consume_key(vk);
    }

    let profile = u8_to_app_profile(shared.active_profile.load(Ordering::Relaxed));

    // Ctrl+Right accepts the next word of a visible suggestion.
    if ctrl
        && !alt
        && !shift
        && !win
        && vk == VK_RIGHT.0
        && ghost_overlay::is_visible()
        && let Some(word) = shared
            .peek_active_ghost()
            .and_then(|shown| split_first_word(&shown))
    {
        hide_ghost(shared);
        if accept_ghost(shared, &word, profile) {
            // Offer the rest of the phrase, so repeated presses keep accepting words.
            if let Ok(session) = shared.session.try_lock() {
                let dark = shared.dark_mode_active.load(Ordering::Relaxed);
                ghost_overlay::predict(session.current_line().to_string(), dark);
            }
            return consume_key(vk);
        }
    }

    // Track keyboard selection gestures (Ctrl+A, Shift+Arrow/Home/End/PageUp/PageDown) lock-free.
    let is_select_all = ctrl && !shift && !alt && !win && vk == b'A' as u16;
    let is_shift_nav = shift
        && !ctrl
        && !alt
        && !win
        && matches!(
            vk,
            x if x == VK_LEFT.0
                || x == VK_RIGHT.0
                || x == VK_UP.0
                || x == VK_DOWN.0
                || x == VK_HOME.0
                || x == VK_END.0
                || x == VK_PRIOR.0
                || x == VK_NEXT.0
        );
    shared
        .maybe_has_selection
        .store(is_select_all || is_shift_nav, Ordering::Relaxed);

    // Any system shortcut modifier held: hide ghost, reset typing buffer, and pass through.
    if ctrl || alt || win {
        hide_ghost(shared);
        if let Ok(mut session) = shared.session.try_lock() {
            session.reset();
        }
        return None;
    }

    // Lock-free excluded check before touching session mutex.
    if shared.active_excluded.load(Ordering::Relaxed) {
        hide_ghost(shared);
        return None;
    }

    // Dismiss active ghost immediately on Esc or navigation arrows.
    if is_nav_or_clear_vk(vk) {
        hide_ghost(shared);
    }

    let key = translate_vk(vk, shift, is_caps_lock_on())?;

    // Tab accepts a suggestion only while the user can actually see it, appending a trailing
    // space for smooth continuous typing (unless it already ends with whitespace or an opener).
    if vk == VK_TAB.0
        && !shift
        && ghost_overlay::is_visible()
        && let Some(mut ghost) = shared.take_active_ghost()
    {
        ghost_overlay::hide();
        if !ghost.replacement.is_empty()
            && !ghost.replacement.ends_with(char::is_whitespace)
            && !ghost
                .replacement
                .ends_with(['/', '\\', '(', '[', '{', '"', '\''])
        {
            ghost.replacement.push(' ');
        }
        return if accept_ghost(shared, &ghost, profile) {
            consume_key(vk)
        } else {
            None
        };
    }

    // CRITICAL: never block the low-level keyboard hook. If the session mutex is contended, pass through.
    let Ok(mut session) = shared.session.try_lock() else {
        MISSED_KEY.store(true, Ordering::Relaxed);
        trace_event!("ev": "missed", "vk": vk);
        // Still queue behind replacements in flight, or this key would land before them.
        return dispatch_action(
            shared,
            vk,
            extended,
            shift,
            profile,
            SessionAction::PassThrough,
            "",
        );
    };
    if MISSED_KEY.swap(false, Ordering::Relaxed) {
        session.reset();
    }
    let policy = session.policy();

    // Accelerated Backspace when holding Backspace without modifiers.
    if is_bs_key && !shift {
        hide_ghost(shared);
        let accel_action = if shared.accel_backspace_enabled.load(Ordering::Relaxed) {
            session.accelerated_backspace(now_unix_ms(), is_bs_repeat)
        } else {
            BackspaceAction::Normal
        };

        match accel_action {
            BackspaceAction::Normal => {}
            BackspaceAction::DeleteChars { count } => {
                session.reset();
                drop(session);
                let job = replace_job(shared, count, String::new(), profile);
                if shared.enqueue_send(job) {
                    return consume_key(vk);
                }
                return None;
            }
            BackspaceAction::DeleteWordFallback => {
                session.reset();
                drop(session);
                if shared.enqueue_send(SendJob::DeleteWord) {
                    return consume_key(vk);
                }
                return None;
            }
        }
    }

    // Smart Enter & auto-learn completed line.
    if vk == VK_RETURN.0 && !shift {
        hide_ghost(shared);
        let smart_enter_action = if policy.smart_enter {
            session.smart_enter()
        } else {
            SmartEnterResult::None
        };

        let action = session.process_key(SessionKey::Enter);
        let completed = session.take_completed_line();
        drop(session);

        if policy.learn
            && let Some(line) = completed
        {
            shared.queue_learn_line(line);
        }

        if let SmartEnterResult::Replace { backspaces, text } = smart_enter_action {
            let job = replace_job(shared, backspaces, text, profile);
            if shared.enqueue_send(job) {
                return consume_key(vk);
            }
            return None;
        }

        return dispatch_action(shared, vk, extended, shift, profile, action, "");
    }

    let displayed_before = if profile == AppProfile::CadClipboard {
        session.displayed().to_string()
    } else {
        String::new()
    };
    let action = session.process_key(key);
    let learned_override = session.take_learned_vn_override();
    let line_after = if matches!(key, SessionKey::Char(_) | SessionKey::Space) {
        Some(session.current_line().to_string())
    } else {
        None
    };

    // Conservative live English autocorrect on Space when in English mode (skip Code/CAD).
    let en_autocorrect_action = if key == SessionKey::Space
        && !shared.vn_enabled.load(Ordering::Relaxed)
        && shared.english_autocorrect.load(Ordering::Relaxed)
        && !matches!(profile, AppProfile::CodeTerminal | AppProfile::CadClipboard)
        && let Some(line) = line_after.as_deref()
        && let Some(before_space) = line.strip_suffix(' ')
    {
        let word = before_space
            .rsplit(|c: char| !c.is_ascii_alphabetic())
            .next()
            .unwrap_or("");
        // Skip words attached to URLs, paths, or snake_case tokens.
        let prefix_len = before_space.len().saturating_sub(word.len());
        let prev_char = before_space[..prefix_len].chars().next_back();
        let attached_to_code =
            prev_char.is_some_and(|c| matches!(c, '_' | '/' | '\\' | '@' | ':' | '.' | '-' | '$'));
        if !attached_to_code && let Some(fixed) = autocorrect_english_word(word) {
            Some(SessionAction::Replace {
                backspaces: word.len(),
                text: format!("{fixed} "),
            })
        } else {
            None
        }
    } else {
        None
    };
    drop(session);

    if let Some((raw_ov, vn_ov)) = learned_override
        && let Ok(mut state) = shared.engine.try_lock()
    {
        state.config.vn_word_overrides.insert(raw_ov, vn_ov);
        shared.save_config_async(state.config.clone());
    }

    // Real-time word-pair learning when user finishes a word with Space.
    if key == SessionKey::Space
        && policy.learn
        && let Some(line) = line_after.as_deref()
        && let Some(before_sp) = line.strip_suffix(' ')
    {
        let mut iter = before_sp.split_whitespace().rev();
        if let Some(last_word) = iter.next() {
            let prev_word = iter.next().map(str::to_string);
            shared.queue_learn_word_pair(prev_word, last_word.to_string());
        }
    }

    let final_action = en_autocorrect_action.unwrap_or(action);
    match line_after {
        Some(line) if policy.ghost => update_ghost(shared, key, &final_action, line),
        _ => hide_ghost(shared),
    }

    dispatch_action(
        shared,
        vk,
        extended,
        shift,
        profile,
        final_action,
        &displayed_before,
    )
}

fn dispatch_action(
    shared: &SharedApp,
    vk: u16,
    extended: bool,
    shift: bool,
    profile: AppProfile,
    action: SessionAction,
    displayed_before: &str,
) -> Option<LRESULT> {
    match action {
        SessionAction::PassThrough => {
            // Preserve strict FIFO ordering: never let a PassThrough overtake an in-flight SendJob.
            if shared.pending_jobs.load(Ordering::Acquire) > 0 {
                let job = SendJob::PassVk {
                    vk,
                    extended,
                    shift,
                    ctrl: false,
                };
                if shared.enqueue_send(job) {
                    return consume_key(vk);
                }
            }
            None
        }
        SessionAction::Consume => consume_key(vk),
        SessionAction::Replace { backspaces, text } => {
            let mut job = replace_job(shared, backspaces, text, profile);
            if let SendJob::Replace { removed, .. } = &mut job {
                let kept = displayed_before.chars().count().checked_sub(backspaces);
                *removed =
                    kept.map_or_else(String::new, |n| displayed_before.chars().skip(n).collect());
            }
            if shared.enqueue_send(job) {
                consume_key(vk)
            } else {
                None
            }
        }
        SessionAction::ReplaceCursor {
            backspaces,
            text,
            move_left,
            move_right,
            forward_deletes,
        } => {
            let pace_ms = if profile == AppProfile::CodeTerminal {
                shared.terminal_pace_ms.load(Ordering::Relaxed)
            } else {
                0
            };
            let job = SendJob::ReplaceCursor {
                backspaces,
                text,
                move_left,
                move_right,
                forward_deletes,
                pace_ms,
            };
            if shared.enqueue_send(job) {
                consume_key(vk)
            } else {
                None
            }
        }
    }
}

/// Records a key event together with what zGo decided and believes is on screen. zGo's own injected
/// events come back through the hook too, which shows the order the system really used.
#[cfg(feature = "trace")]
fn trace_key(
    n_code: i32,
    w_param: WPARAM,
    l_param: LPARAM,
    consumed: bool,
    started: std::time::Instant,
) {
    if n_code < 0 || l_param.0 == 0 || !crate::trace::is_on() {
        return;
    }
    let Some(shared) = SHARED.get() else {
        return;
    };
    if shared.is_field_protected.load(Ordering::Relaxed) {
        return;
    }
    // SAFETY: for `n_code >= 0` the system passes a valid `KBDLLHOOKSTRUCT` for this call.
    let kbd = unsafe { &*(l_param.0 as *const KBDLLHOOKSTRUCT) };
    let down = matches!(w_param.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
    let own = kbd.dwExtraInfo == ZGO_INJECTED_TAG;
    let session = (down && !own)
        .then(|| shared.session.try_lock().ok())
        .flatten()
        .map(|s| (s.raw_keys().to_string(), s.displayed().to_string()));
    trace_event!("ev": "key", "vk": kbd.vkCode, "scan": kbd.scanCode, "down": down, "own": own,
        "flags": kbd.flags.0, "consumed": consumed, "shift": is_shift_down(),
        "ctrl": is_ctrl_down(), "alt": is_alt_down(),
        "vn": shared.vn_enabled.load(Ordering::Relaxed),
        "pending": shared.pending_jobs.load(Ordering::Relaxed),
        "session": session, "us": started.elapsed().as_micros() as u64);
}

extern "system" fn low_level_keyboard_proc(
    n_code: i32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    #[cfg(feature = "trace")]
    let started = std::time::Instant::now();
    let result = std::panic::catch_unwind(|| handle_keyboard(n_code, w_param, l_param));
    #[cfg(feature = "trace")]
    trace_key(
        n_code,
        w_param,
        l_param,
        matches!(result, Ok(Some(_))),
        started,
    );
    if let Ok(Some(consumed)) = result {
        return consumed;
    }
    unsafe { CallNextHookEx(HHOOK::default(), n_code, w_param, l_param) }
}

pub fn on_global_mouse_click(shared: &SharedApp) {
    update_heartbeat(shared);
    hide_ghost(shared);
    if let Ok(mut session) = shared.session.try_lock() {
        if session.policy().learn {
            let line = session.current_line().trim().to_string();
            if line.chars().count() >= 6 {
                shared.queue_learn_line(line);
            }
        }
        session.reset();
    }
}

fn install_hooks() -> Option<HHOOK> {
    let hmod = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
    unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(low_level_keyboard_proc), hmod, 0) }.ok()
}

fn uninstall_hooks(kbd: &mut Option<HHOOK>) {
    if let Some(h) = kbd.take() {
        unsafe {
            let _ = UnhookWindowsHookEx(h);
        }
    }
}

pub fn run_hook_loop(shared: Arc<SharedApp>) {
    let tid = unsafe { GetCurrentThreadId() };
    shared.hook_thread_id.store(tid, Ordering::Release);

    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
    }

    // Ensure the thread message queue exists before other threads call PostThreadMessageW.
    let mut init_msg = MSG::default();
    unsafe {
        let _ = PeekMessageW(&mut init_msg, None, 0, 0, PM_NOREMOVE);
    }

    reset_modifiers();
    let mut kbd_hook = install_hooks();
    let active = kbd_hook.is_some();
    shared.hook_active.store(active, Ordering::Release);
    if !active {
        diag::log("keyboard hook installation failed");
        shared.set_last_error(Some("Không thể cài đặt bộ bắt phím hệ thống.".to_string()));
    } else {
        diag::log("keyboard hook installed");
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
                uninstall_hooks(&mut kbd_hook);
                reset_modifiers();
                kbd_hook = install_hooks();
                let ok = kbd_hook.is_some();
                shared.hook_active.store(ok, Ordering::Release);
                if ok {
                    diag::log("keyboard hook reinstalled");
                    update_heartbeat(&shared);
                    shared.set_last_error(None);
                } else {
                    diag::log("keyboard hook reinstall failed");
                    shared.set_last_error(Some("Làm mới bộ bắt phím thất bại.".to_string()));
                }
            }
            WM_THREAD_QUIT => break,
            _ => unsafe {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            },
        }
    }

    uninstall_hooks(&mut kbd_hook);
    shared.hook_active.store(false, Ordering::Release);
    shared.hook_thread_id.store(0, Ordering::Release);
}
