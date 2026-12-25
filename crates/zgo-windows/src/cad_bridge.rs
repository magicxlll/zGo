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
        Foundation::HWND,
        System::Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, REG_SZ, RegCloseKey, RegOpenKeyExW,
            RegQueryValueExW,
        },
        UI::WindowsAndMessaging::{GUITHREADINFO, GetClassNameW, GetGUIThreadInfo, GetWindowTextW},
    },
    core::PCWSTR,
};
use zgo_core::AppProfile;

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

    let active_title = get_window_text(hwnd_active).to_ascii_lowercase();
    if active_title.contains("enhanced attribute editor")
        || active_title.contains("edit attributes")
        || active_title.contains("text formatting")
        || active_title.contains("in-place text editor")
        || active_title.contains("multiline text")
        || active_title.contains("edit text")
        || active_title.contains("mleader")
    {
        return true;
    }

    let focus_class = get_window_class(hwnd_focus).to_ascii_lowercase();
    let focus_title = get_window_text(hwnd_focus).to_ascii_lowercase();
    // Avoid mistaking the command line window ("Command" / "MDIClient") for a text editor.
    if focus_title.contains("command") || focus_class.contains("commandline") {
        return false;
    }
    focus_class == "edit"
        || focus_class == "richedit20w"
        || focus_class == "richedit50w"
        || focus_class.contains("mtext")
        || focus_class.contains("attribute")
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
pub fn apply_cad_tick(shared: &SharedApp, last_in_text_editor: &mut bool) {
    let profile = u8_to_app_profile(shared.active_profile.load(Ordering::Acquire));
    if profile != AppProfile::CadClipboard {
        *last_in_text_editor = false;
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
        if let Some(lang) = sig.lang_override {
            let cur = shared.vn_enabled.load(Ordering::Acquire);
            if cur != lang {
                session.set_enabled(lang);
                shared.vn_enabled.store(lang, Ordering::Release);
                changed_lang = true;
            }
        } else if sig.in_text_editor_ui != *last_in_text_editor {
            // Transition-based fallback when AutoZGo.lsp is not loaded:
            // entering a text/attribute editor -> VN; returning to command line/canvas -> EN.
            let target_lang = sig.in_text_editor_ui;
            if shared.vn_enabled.load(Ordering::Acquire) != target_lang {
                session.set_enabled(target_lang);
                shared.vn_enabled.store(target_lang, Ordering::Release);
                changed_lang = true;
            }
        }
        *last_in_text_editor = sig.in_text_editor_ui;
    }

    if changed_lang {
        shared.notify_state_changed();
    }
}

/// Spawns a lightweight background poller that sleeps when idle and polls every 180ms only while
/// a CAD application is in the foreground.
pub fn run_cad_bridge_loop(shared: Arc<SharedApp>) {
    let mut was_in_cad = false;
    let mut last_in_text_editor = false;
    while !shared.app_quitting.load(Ordering::Acquire) {
        let profile = u8_to_app_profile(shared.active_profile.load(Ordering::Acquire));
        if profile == AppProfile::CadClipboard {
            was_in_cad = true;
            apply_cad_tick(&shared, &mut last_in_text_editor);
            std::thread::sleep(std::time::Duration::from_millis(180));
        } else {
            if was_in_cad {
                was_in_cad = false;
                last_in_text_editor = false;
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
