use std::{
    ffi::c_void,
    ptr,
    sync::atomic::{AtomicIsize, Ordering},
    thread,
    time::Duration,
};

use windows::Win32::{
    Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND},
    System::{
        DataExchange::{
            CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
        },
        Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
    },
};
use zgo_core::{CaseMode, convert_clipboard_text};

const CF_UNICODETEXT_FMT: u32 = 13;

/// Valid process window handle used as clipboard owner so `EmptyClipboard` + `SetClipboardData`
/// never run with a NULL owner (which MSDN documents as causing `SetClipboardData` failures).
static CLIPBOARD_OWNER_HWND: AtomicIsize = AtomicIsize::new(0);

pub fn set_owner_hwnd(hwnd: isize) {
    CLIPBOARD_OWNER_HWND.store(hwnd, Ordering::Release);
}

struct ClipboardGuard;

impl ClipboardGuard {
    fn open() -> Result<Self, String> {
        let owner = HWND(CLIPBOARD_OWNER_HWND.load(Ordering::Acquire) as *mut c_void);
        for attempt in 0..10 {
            let ok = unsafe { OpenClipboard(owner) };
            if ok.is_ok() {
                return Ok(Self);
            }
            if attempt < 9 {
                thread::sleep(Duration::from_millis(15));
            }
        }
        Err("Không thể mở Clipboard (đang bị ứng dụng khác khóa).".to_string())
    }
}

impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

struct GlobalLockGuard {
    handle: HGLOBAL,
    ptr: *mut c_void,
}

impl GlobalLockGuard {
    fn lock(handle: HGLOBAL) -> Result<Self, String> {
        let ptr = unsafe { GlobalLock(handle) };
        if ptr.is_null() {
            return Err("Không thể khóa vùng nhớ Clipboard.".to_string());
        }
        Ok(Self { handle, ptr })
    }
}

impl Drop for GlobalLockGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = GlobalUnlock(self.handle);
        }
    }
}

pub fn read_unicode() -> Result<String, String> {
    let _guard = ClipboardGuard::open()?;
    let handle = unsafe { GetClipboardData(CF_UNICODETEXT_FMT) }
        .map_err(|_| "Clipboard hiện không có văn bản Unicode.".to_string())?;
    let hglobal = HGLOBAL(handle.0);
    let size_bytes = unsafe { GlobalSize(hglobal) };
    if size_bytes < 2 {
        return Ok(String::new());
    }
    let lock = GlobalLockGuard::lock(hglobal)?;
    let max_u16 = size_bytes / 2;
    let units = unsafe { std::slice::from_raw_parts(lock.ptr.cast::<u16>(), max_u16) };
    let len = units.iter().position(|&c| c == 0).unwrap_or(units.len());
    Ok(String::from_utf16_lossy(&units[..len]))
}

pub fn write_unicode(text: &str) -> Result<(), String> {
    let _guard = ClipboardGuard::open()?;
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    wide.push(0);
    let byte_len = wide.len() * size_of::<u16>();

    let hglobal = unsafe { GlobalAlloc(GMEM_MOVEABLE, byte_len) }
        .map_err(|_| "Không cấp phát được bộ nhớ ghi Clipboard.".to_string())?;

    {
        let lock = match GlobalLockGuard::lock(hglobal) {
            Ok(l) => l,
            Err(err) => {
                unsafe {
                    let _ = GlobalFree(hglobal);
                }
                return Err(err);
            }
        };
        unsafe {
            ptr::copy_nonoverlapping(wide.as_ptr().cast::<u8>(), lock.ptr.cast::<u8>(), byte_len);
        }
    }

    if unsafe { EmptyClipboard() }.is_err() {
        unsafe {
            let _ = GlobalFree(hglobal);
        }
        return Err("Không xóa được nội dung Clipboard cũ.".to_string());
    }

    if unsafe { SetClipboardData(CF_UNICODETEXT_FMT, HANDLE(hglobal.0)) }.is_err() {
        unsafe {
            let _ = GlobalFree(hglobal);
        }
        return Err("Không ghi được văn bản vào Clipboard.".to_string());
    }

    // Ownership transferred to the OS upon SetClipboardData success.
    Ok(())
}

fn normalize_charset_name(name: &str) -> &str {
    match name.trim().to_ascii_lowercase().as_str() {
        "unicode" => "Unicode",
        "tcvn3" | "tcvn3 (abc)" | "abc" => "TCVN3 (ABC)",
        "vni_windows" | "vni windows" | "vni" => "VNI Windows",
        "unicode_comp" | "unicode_compound" | "unicode tổ hợp" => "Unicode tổ hợp",
        "windows_1258" | "windows 1258 codepage" => "Windows 1258 codepage",
        "viqr" => "VIQR",
        "viscii" => "VISCII",
        "vps" => "VPS",
        "bkhcm1" | "bkhcm 1" => "BKHCM 1",
        "bkhcm2" | "bkhcm 2" => "BKHCM 2",
        "vietware_x" | "vietware x" => "Vietware X",
        "vietware_full" | "vietware full" => "Vietware Full",
        "utf8" | "utf-8" => "UTF-8",
        "ncr_decimal" | "ncr decimal" => "NCR Decimal",
        "ncr_hex" | "ncr hex" => "NCR Hex",
        _ => name,
    }
}

pub fn convert_clipboard_now(
    from: &str,
    to: &str,
    case_mode: CaseMode,
    strip_diacritics: bool,
) -> Result<String, String> {
    let input = read_unicode()?;
    if input.is_empty() {
        return Err("Clipboard đang trống, hãy sao chép văn bản trước.".to_string());
    }
    let from_name = normalize_charset_name(from);
    let to_name = normalize_charset_name(to);
    let converted = convert_clipboard_text(&input, from_name, to_name, case_mode, strip_diacritics)
        .map_err(|e| format!("Chuyển mã thất bại: {e}"))?;
    let chars = converted.chars().count();
    write_unicode(&converted)?;
    Ok(format!(
        "Đã chuyển mã {chars} ký tự ({from_name} → {to_name}) vào Clipboard."
    ))
}
