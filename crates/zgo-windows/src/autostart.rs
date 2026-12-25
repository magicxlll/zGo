use std::env;

use windows::{
    Win32::{
        Foundation::ERROR_FILE_NOT_FOUND,
        System::Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ, RegCloseKey,
            RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
        },
    },
    core::PCWSTR,
};

use crate::state::{to_wide_null, wide_slice_to_string};

const RUN_KEY_PATH: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const VALUE_NAME: &str = "zGo";

struct RegKeyGuard(HKEY);

impl Drop for RegKeyGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

fn open_run_key(access: u32) -> Result<RegKeyGuard, String> {
    let subkey = to_wide_null(RUN_KEY_PATH);
    let mut hkey = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            windows::Win32::System::Registry::REG_SAM_FLAGS(access),
            &mut hkey,
        )
    };
    if status.is_err() {
        return Err(format!("Không mở được Registry Run key: {status:?}"));
    }
    Ok(RegKeyGuard(hkey))
}

fn quoted_current_exe() -> Result<String, String> {
    let exe = env::current_exe().map_err(|e| format!("Không xác định được đường dẫn exe: {e}"))?;
    Ok(format!("\"{}\" --background", exe.display()))
}

fn parse_exe_from_command_line(value: &str) -> &str {
    let trimmed = value.trim();
    if let Some(rest) = trimmed.strip_prefix('"') {
        if let Some(end_quote) = rest.find('"') {
            return &rest[..end_quote];
        }
        return rest.trim_matches('"');
    }
    trimmed.split_whitespace().next().unwrap_or(trimmed)
}

pub fn is_enabled() -> bool {
    let Ok(key) = open_run_key(KEY_QUERY_VALUE.0) else {
        return false;
    };
    let name = to_wide_null(VALUE_NAME);
    let mut buf_bytes: u32 = 0;
    let query_size = unsafe {
        RegQueryValueExW(
            key.0,
            PCWSTR(name.as_ptr()),
            None,
            None,
            None,
            Some(&mut buf_bytes),
        )
    };
    if query_size.is_err() || buf_bytes == 0 || buf_bytes > 4096 {
        return false;
    }
    let mut buf = vec![0u16; (buf_bytes as usize).div_ceil(2)];
    let status = unsafe {
        RegQueryValueExW(
            key.0,
            PCWSTR(name.as_ptr()),
            None,
            None,
            Some(buf.as_mut_ptr().cast::<u8>()),
            Some(&mut buf_bytes),
        )
    };
    if status.is_err() {
        return false;
    }
    let value = wide_slice_to_string(&buf);
    if value.trim().is_empty() {
        return false;
    }
    let Ok(exe) = env::current_exe() else {
        return false;
    };
    let exe_str = exe.display().to_string();
    let registered_exe = parse_exe_from_command_line(&value);
    registered_exe.eq_ignore_ascii_case(&exe_str)
}

pub fn set_enabled(enable: bool) -> Result<(), String> {
    let key = open_run_key(KEY_SET_VALUE.0)?;
    let name = to_wide_null(VALUE_NAME);

    if enable {
        let val = quoted_current_exe()?;
        let wide = to_wide_null(&val);
        let bytes = unsafe {
            std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), wide.len() * size_of::<u16>())
        };
        let status =
            unsafe { RegSetValueExW(key.0, PCWSTR(name.as_ptr()), 0, REG_SZ, Some(bytes)) };
        if status.is_err() {
            return Err(format!("Không ghi được mục khởi động Windows: {status:?}"));
        }
    } else {
        let status = unsafe { RegDeleteValueW(key.0, PCWSTR(name.as_ptr())) };
        if status.is_err() && status != ERROR_FILE_NOT_FOUND {
            return Err(format!("Không xóa được mục khởi động Windows: {status:?}"));
        }
    }
    Ok(())
}
