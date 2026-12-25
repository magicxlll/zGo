use std::{
    env,
    fs::{self, OpenOptions},
    io::Write,
    path::PathBuf,
    thread,
    time::{SystemTime, UNIX_EPOCH},
};

use windows::{
    Win32::{
        System::{
            Diagnostics::Debug::{EXCEPTION_POINTERS, SetUnhandledExceptionFilter},
            LibraryLoader::GetModuleHandleW,
        },
        UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW},
    },
    core::PCWSTR,
};

use crate::state::to_wide_null;

const MAX_LOG_BYTES: u64 = 256 * 1024;

pub fn log_path() -> PathBuf {
    let base = env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| env::var_os("TEMP").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("zGo").join("zgo.log")
}

/// Appends a privacy-safe diagnostic line to `%LOCALAPPDATA%\zGo\zgo.log`.
/// Never pass keystrokes, typed text, or clipboard contents into this function.
pub fn log(msg: &str) {
    let path = log_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }

    if let Ok(meta) = fs::metadata(&path)
        && meta.len() > MAX_LOG_BYTES
    {
        let mut old_path = path.clone();
        old_path.set_extension("log.old");
        let _ = fs::remove_file(&old_path);
        let _ = fs::rename(&path, &old_path);
    }

    let ts_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let pid = std::process::id();

    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(file, "[{ts_ms} pid={pid}] {msg}");
    }
}

pub fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = thread::current();
        let thread_name = thread.name().unwrap_or("<unnamed>");
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "<unknown>".to_string());
        let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "<non-string panic>".to_string()
        };
        log(&format!(
            "PANIC thread={thread_name} location={location} payload={payload}"
        ));
        default_hook(info);
    }));
}

extern "system" fn unhandled_exception_filter(info: *const EXCEPTION_POINTERS) -> i32 {
    if !info.is_null() {
        let rec = unsafe { (*info).ExceptionRecord };
        if !rec.is_null() {
            let code = unsafe { (*rec).ExceptionCode.0 as u32 };
            let addr = unsafe { (*rec).ExceptionAddress as usize };
            let base = unsafe { GetModuleHandleW(None) }
                .map(|h| h.0 as usize)
                .unwrap_or(0);
            let rva = addr.saturating_sub(base);
            let current_thread = thread::current();
            let thread_name = current_thread.name().unwrap_or("<unnamed>");
            log(&format!(
                "UNHANDLED SEH EXCEPTION thread={thread_name} code=0x{code:08x} addr=0x{addr:x} base=0x{base:x} rva=0x{rva:x}"
            ));
        }
    }
    0 // EXCEPTION_CONTINUE_SEARCH
}

pub fn install_unhandled_exception_filter() {
    unsafe {
        let _ = SetUnhandledExceptionFilter(Some(unhandled_exception_filter));
    }
}

pub fn show_error_dialog(title: &str, body: &str) {
    let title_w = to_wide_null(title);
    let body_w = to_wide_null(body);
    unsafe {
        let _ = MessageBoxW(
            None,
            PCWSTR(body_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            MB_OK | MB_ICONERROR,
        );
    }
}
