//! AutoCAD smart mode & charset bridge (optional companion AutoLISP + UI heuristics).
//!
//! Reads `HKCU\Software\zGo\AutoCAD` (written by `AutoZGo.lsp`) and falls back to
//! existing `HKCU\Software\Sigma\AutoLang` / `AutoCharset` keys if present.
//! Also inspects the focused window title/class via Win32 `GetGUIThreadInfo` so
//! AutoCAD text/attribute editors (such as *Enhanced Attribute Editor*) switch
//! cleanly to Vietnamese + clipboard injection even without loading the LISP file.

use std::{
    env, fs,
    path::PathBuf,
    sync::{Arc, atomic::Ordering},
};

use windows::{
    Win32::{
        Foundation::{BOOL, HWND, LPARAM},
        System::Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, REG_SZ, RegCloseKey, RegOpenKeyExW,
            RegQueryValueExW,
        },
        UI::WindowsAndMessaging::{
            EnumThreadWindows, GUITHREADINFO, GetClassNameW, GetGUIThreadInfo, GetWindowTextW,
            GetWindowThreadProcessId, IsWindowVisible,
        },
    },
    core::PCWSTR,
};
use zgo_core::AppProfile;

use zgo_core::CadContext;

use crate::{
    diag,
    state::{SharedApp, to_wide_null, u8_to_app_profile, wide_slice_to_string},
};

const AUTOZGO_LSP_EMBEDDED: &str = include_str!("../../../scripts/autocad/AutoZGo.lsp");

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CadSignal {
    pub lang_override: Option<bool>,
    pub charset: Option<String>,
    pub in_text_editor_ui: bool,
}

fn read_hkcu_string(subkey: &str, value_name: &str) -> Option<String> {
    let subkey_w = to_wide_null(subkey);
    let val_w = to_wide_null(value_name);
    let mut hkey = HKEY::default();
    let opened = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        )
    };
    if opened.is_err() {
        return None;
    }

    let mut reg_type = 0u32;
    let mut buf = vec![0u16; 128];
    let mut byte_len = (buf.len() * size_of::<u16>()) as u32;
    let status = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            Some((&raw mut reg_type).cast()),
            Some(buf.as_mut_ptr().cast::<u8>()),
            Some(&mut byte_len),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if status.is_err() || reg_type != REG_SZ.0 || byte_len < 2 {
        return None;
    }
    let u16_len = (byte_len as usize / 2).min(buf.len());
    let s = wide_slice_to_string(&buf[..u16_len]).trim().to_string();
    if s.is_empty() { None } else { Some(s) }
}

fn parse_auto_lang(raw: Option<String>) -> Option<bool> {
    match raw?.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "vn" | "vi" => Some(true),
        "false" | "0" | "en" => Some(false),
        _ => None, // "Reset" or unknown
    }
}

fn parse_auto_charset(raw: Option<String>) -> Option<String> {
    let val = raw?;
    let trimmed = val.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("reset") {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("tcvn3") || lower == "abc" {
        Some("TCVN3 (ABC)".to_string())
    } else if lower.contains("vni") {
        Some("VNI Windows".to_string())
    } else if lower.contains("unicode") {
        Some("Unicode".to_string())
    } else {
        Some(trimmed.to_string())
    }
}

fn get_window_text(hwnd: HWND) -> String {
    if hwnd.0.is_null() {
        return String::new();
    }
    let mut buf = [0u16; 256];
    let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
    if len <= 0 {
        String::new()
    } else {
        wide_slice_to_string(&buf[..len as usize])
    }
}

fn get_window_class(hwnd: HWND) -> String {
    if hwnd.0.is_null() {
        return String::new();
    }
    let mut buf = [0u16; 128];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len <= 0 {
        String::new()
    } else {
        wide_slice_to_string(&buf[..len as usize])
    }
}

fn is_cad_text_editor_focused() -> bool {
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetGUIThreadInfo(0, &mut info) }.is_err() {
        return false;
    }
    let hwnd_active = info.hwndActive;
    let hwnd_focus = info.hwndFocus;

    let title = get_window_text(hwnd_active);
    let class = get_window_class(hwnd_focus);
    if zgo_core::is_cad_text_field(&title, &class, &get_window_text(hwnd_focus))
        || zgo_core::is_cad_panel_text_box(&class, !info.hwndCaret.0.is_null())
    {
        return true;
    }
    // Text edited on the drawing: the canvas has the focus, next to the text toolbar.
    class.starts_with("Afx:")
        && visible_window_titles(hwnd_active)
            .iter()
            .any(|t| t == zgo_core::CAD_TEXT_TOOLBAR)
}

/// Titles of the visible top-level windows of the thread that owns `hwnd`.
fn visible_window_titles(hwnd: HWND) -> Vec<String> {
    unsafe extern "system" fn collect(hwnd: HWND, l_param: LPARAM) -> BOOL {
        // SAFETY: `l_param` is the vector passed below, which outlives the enumeration.
        let titles = unsafe { &mut *(l_param.0 as *mut Vec<String>) };
        // SAFETY: only queries the window handed over by the system.
        if unsafe { IsWindowVisible(hwnd) }.as_bool() {
            let title = get_window_text(hwnd);
            if !title.is_empty() {
                titles.push(title);
            }
        }
        true.into()
    }
    let mut titles: Vec<String> = Vec::new();
    // SAFETY: the callback only runs during this call, while `titles` is alive.
    unsafe {
        let thread = GetWindowThreadProcessId(hwnd, None);
        if thread != 0 {
            let _ = EnumThreadWindows(thread, Some(collect), LPARAM(&raw mut titles as isize));
        }
    }
    titles
}

/// Records the focused control and its parents whenever they change.
#[cfg(feature = "trace")]
fn trace_focus_chain(last: &mut String) {
    use windows::Win32::UI::WindowsAndMessaging::GetParent;
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    if !crate::trace::is_on() || unsafe { GetGUIThreadInfo(0, &mut info) }.is_err() {
        return;
    }
    let mut chain = Vec::new();
    let mut hwnd = info.hwndFocus;
    while !hwnd.0.is_null() && chain.len() < 8 {
        chain.push([get_window_class(hwnd), get_window_text(hwnd)]);
        hwnd = unsafe { GetParent(hwnd) }.unwrap_or_default();
    }
    let has_caret = !info.hwndCaret.0.is_null();
    let signal = poll_cad_signal();
    let windows = visible_window_titles(info.hwndActive);
    let now = format!("{chain:?}{has_caret}{signal:?}{windows:?}");
    if *last != now {
        *last = now;
        trace_event!("ev": "cad_focus", "chain": chain, "caret": has_caret, "windows": windows,
            "active": get_window_text(info.hwndActive), "signal": format!("{signal:?}"));
    }
}

/// Samples Registry signals (AutoZGo.lsp or compatible keys) and focused dialog controls.
pub fn poll_cad_signal() -> CadSignal {
    let zgo_lang = read_hkcu_string("Software\\zGo\\AutoCAD", "AutoLang");
    let zgo_charset = read_hkcu_string("Software\\zGo\\AutoCAD", "AutoCharset");

    let lang_override = parse_auto_lang(zgo_lang)
        .or_else(|| parse_auto_lang(read_hkcu_string("Software\\Sigma\\AutoLang", "Value")));
    let charset = parse_auto_charset(zgo_charset)
        .or_else(|| parse_auto_charset(read_hkcu_string("Software\\Sigma\\AutoCharset", "Value")));
    let in_text_editor_ui = is_cad_text_editor_focused();

    CadSignal {
        lang_override,
        charset,
        in_text_editor_ui,
    }
}

/// Applies one CAD poll tick into `SharedApp` when the foreground app is a CAD application.
pub fn apply_cad_tick(shared: &SharedApp, last: &mut CadContext) {
    let profile = u8_to_app_profile(shared.active_profile.load(Ordering::Acquire));
    if profile != AppProfile::CadClipboard {
        *last = CadContext::default();
        // Reset back to Unicode when leaving CAD.
        if let Ok(mut session) = shared.session.try_lock()
            && !session.output_charset().eq_ignore_ascii_case("Unicode")
        {
            session.set_output_charset("Unicode");
        }
        return;
    }

    if !shared.cad_smart_mode.load(Ordering::Relaxed) {
        return;
    }

    let sig = poll_cad_signal();
    let desired_charset = sig.charset.as_deref().unwrap_or("Unicode");
    let mut changed_lang = false;

    if let Ok(mut session) = shared.session.try_lock() {
        if !session
            .output_charset()
            .eq_ignore_ascii_case(desired_charset)
        {
            session.set_output_charset(desired_charset);
            diag::log(&format!("cad charset switched to {desired_charset}"));
        }
        // Only changes switch the language, so Ctrl+Shift keeps working in between.
        let now = CadContext {
            in_text_field: sig.in_text_editor_ui,
            script: sig.lang_override,
        };
        if let Some(target) = zgo_core::cad_language_change(*last, now)
            && shared.vn_enabled.load(Ordering::Acquire) != target
        {
            session.set_enabled(target);
            shared.vn_enabled.store(target, Ordering::Release);
            changed_lang = true;
        }
        *last = now;
    }

    if changed_lang {
        shared.notify_state_changed();
    }
}

/// Spawns a lightweight background poller that sleeps when idle and polls every 180ms only while
/// a CAD application is in the foreground.
pub fn run_cad_bridge_loop(shared: Arc<SharedApp>) {
    let mut was_in_cad = false;
    let mut last = CadContext::default();
    #[cfg(feature = "trace")]
    let mut last_chain = String::new();
    while !shared.app_quitting.load(Ordering::Acquire) {
        let profile = u8_to_app_profile(shared.active_profile.load(Ordering::Acquire));
        if profile == AppProfile::CadClipboard {
            was_in_cad = true;
            apply_cad_tick(&shared, &mut last);
            #[cfg(feature = "trace")]
            trace_focus_chain(&mut last_chain);
            std::thread::sleep(std::time::Duration::from_millis(180));
        } else {
            if was_in_cad {
                was_in_cad = false;
                last = CadContext::default();
                if let Ok(mut session) = shared.session.lock() {
                    session.set_output_charset("Unicode");
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
    }
}

/// Writes the embedded `AutoZGo.lsp` companion script to `%APPDATA%\zGo\AutoZGo.lsp`.
pub fn export_autocad_lisp() -> Result<PathBuf, String> {
    let base = env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| env::var_os("LOCALAPPDATA").map(PathBuf::from))
        .ok_or_else(|| "Không xác định được thư mục APPDATA.".to_string())?;
    let dir = base.join("zGo");
    fs::create_dir_all(&dir)
        .map_err(|e| format!("Không tạo được thư mục {}: {e}", dir.display()))?;
    let path = dir.join("AutoZGo.lsp");
    fs::write(&path, AUTOZGO_LSP_EMBEDDED)
        .map_err(|e| format!("Không ghi được {}: {e}", path.display()))?;
    diag::log(&format!("exported AutoZGo.lsp to {}", path.display()));
    Ok(path)
}
