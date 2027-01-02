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
            CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber,
            GetOpenClipboardWindow, IsClipboardFormatAvailable, OpenClipboard,
            RegisterClipboardFormatW, SetClipboardData,
        },
        Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
    },
};
use windows::core::{PCWSTR, w};
use zgo_core::{CaseMode, convert_clipboard_text};

const CF_UNICODETEXT_FMT: u32 = 13;
const CF_DIB_FMT: u32 = 8;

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

/// Counter that changes whenever any application writes the clipboard.
pub fn sequence_number() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

/// Whether some program has the clipboard open right now.
pub fn is_open() -> bool {
    unsafe { GetOpenClipboardWindow() }.is_ok_and(|hwnd| !hwnd.0.is_null())
}

/// Returns whether the owner (typically a password manager) asked monitors to skip this content.
pub fn is_marked_private() -> bool {
    let format = |name: PCWSTR| unsafe { RegisterClipboardFormatW(name) };
    let present = |id: u32| id != 0 && unsafe { IsClipboardFormatAvailable(id) }.is_ok();
    if present(format(w!("ExcludeClipboardContentFromMonitorProcessing")))
        || present(format(w!("Clipboard Viewer Ignore")))
    {
        return true;
    }
    let history = format(w!("CanIncludeInClipboardHistory"));
    if !present(history) {
        return false;
    }
    // A DWORD of zero opts out. Content that cannot be inspected is treated as private.
    let read = || -> Result<u32, String> {
        let _guard = ClipboardGuard::open()?;
        let handle = unsafe { GetClipboardData(history) }.map_err(|e| e.to_string())?;
        let hglobal = HGLOBAL(handle.0);
        if unsafe { GlobalSize(hglobal) } < size_of::<u32>() {
            return Ok(0);
        }
        let lock = GlobalLockGuard::lock(hglobal)?;
        Ok(unsafe { ptr::read_unaligned(lock.ptr.cast::<u32>()) })
    };
    read().unwrap_or(0) == 0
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

/// Writes both a universal `CF_DIB` bitmap (for chat/office apps) and registered `"PNG"` bytes
/// onto the Windows clipboard atomically.
pub fn write_image_bgra_and_png(
    width: u32,
    height: u32,
    bgra_top_down: &[u8],
    png_bytes: &[u8],
) -> Result<(), String> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| "Kích thước ảnh chụp không hợp lệ.".to_string())?;
    if bgra_top_down.len() < expected || width == 0 || height == 0 {
        return Err("Dữ liệu điểm ảnh không hợp lệ.".to_string());
    }
    let _guard = ClipboardGuard::open()?;
    if unsafe { EmptyClipboard() }.is_err() {
        return Err("Không xóa được nội dung Clipboard cũ.".to_string());
    }

    // Build bottom-up 32-bit uncompressed BI_RGB DIB for maximum Windows app compatibility.
    let stride = (width as usize) * 4;
    let dib_size = 40usize + expected;
    let h_dib = unsafe { GlobalAlloc(GMEM_MOVEABLE, dib_size) }
        .map_err(|_| "Không cấp phát được bộ nhớ DIB Clipboard.".to_string())?;
    {
        let lock = match GlobalLockGuard::lock(h_dib) {
            Ok(l) => l,
            Err(err) => {
                unsafe {
                    let _ = GlobalFree(h_dib);
                }
                return Err(err);
            }
        };
        let dst = unsafe { std::slice::from_raw_parts_mut(lock.ptr.cast::<u8>(), dib_size) };
        dst[0..4].copy_from_slice(&40u32.to_le_bytes()); // biSize
        dst[4..8].copy_from_slice(&(width as i32).to_le_bytes()); // biWidth
        dst[8..12].copy_from_slice(&(height as i32).to_le_bytes()); // biHeight (positive = bottom-up)
        dst[12..14].copy_from_slice(&1u16.to_le_bytes()); // biPlanes
        dst[14..16].copy_from_slice(&32u16.to_le_bytes()); // biBitCount
        dst[16..20].copy_from_slice(&0u32.to_le_bytes()); // BI_RGB
        dst[20..24].copy_from_slice(&(expected as u32).to_le_bytes()); // biSizeImage
        dst[24..40].fill(0);
        for y in 0..height as usize {
            let src_row = (height as usize - 1 - y) * stride;
            let dst_row = 40 + y * stride;
            dst[dst_row..dst_row + stride]
                .copy_from_slice(&bgra_top_down[src_row..src_row + stride]);
        }
    }
    if unsafe { SetClipboardData(CF_DIB_FMT, HANDLE(h_dib.0)) }.is_err() {
        unsafe {
            let _ = GlobalFree(h_dib);
        }
        return Err("Không ghi được ảnh DIB vào Clipboard.".to_string());
    }

    if !png_bytes.is_empty() {
        let png_fmt = unsafe { RegisterClipboardFormatW(w!("PNG")) };
        if png_fmt != 0
            && let Ok(h_png) = unsafe { GlobalAlloc(GMEM_MOVEABLE, png_bytes.len()) }
        {
            if let Ok(lock) = GlobalLockGuard::lock(h_png) {
                unsafe {
                    ptr::copy_nonoverlapping(
                        png_bytes.as_ptr(),
                        lock.ptr.cast::<u8>(),
                        png_bytes.len(),
                    );
                }
                drop(lock);
                if unsafe { SetClipboardData(png_fmt, HANDLE(h_png.0)) }.is_err() {
                    unsafe {
                        let _ = GlobalFree(h_png);
                    }
                }
            } else {
                unsafe {
                    let _ = GlobalFree(h_png);
                }
            }
        }
    }
    Ok(())
}

/// Reads an image from the Windows clipboard, preferring registered `"PNG"`, falling back to
/// converting 32-bit/24-bit `CF_DIB` into PNG via `capture::encode_bgra_to_png`.
pub fn read_image_png() -> Result<Option<(Vec<u8>, u32, u32)>, String> {
    let png_fmt = unsafe { RegisterClipboardFormatW(w!("PNG")) };
    let has_png = png_fmt != 0 && unsafe { IsClipboardFormatAvailable(png_fmt) }.is_ok();
    let has_dib = unsafe { IsClipboardFormatAvailable(CF_DIB_FMT) }.is_ok();
    if !has_png && !has_dib {
        return Ok(None);
    }

    let _guard = ClipboardGuard::open()?;
    if has_png && let Ok(handle) = unsafe { GetClipboardData(png_fmt) } {
        let hglobal = HGLOBAL(handle.0);
        let len = unsafe { GlobalSize(hglobal) };
        if (24..=20 * 1024 * 1024).contains(&len) {
            let lock = GlobalLockGuard::lock(hglobal)?;
            let slice = unsafe { std::slice::from_raw_parts(lock.ptr.cast::<u8>(), len) };
            let width = u32::from_be_bytes([slice[16], slice[17], slice[18], slice[19]]);
            let height = u32::from_be_bytes([slice[20], slice[21], slice[22], slice[23]]);
            return Ok(Some((slice.to_vec(), width, height)));
        }
    }

    if has_dib && let Ok(handle) = unsafe { GetClipboardData(CF_DIB_FMT) } {
        let hglobal = HGLOBAL(handle.0);
        let len = unsafe { GlobalSize(hglobal) };
        if !(40..=32 * 1024 * 1024).contains(&len) {
            return Ok(None);
        }
        let lock = GlobalLockGuard::lock(hglobal)?;
        let data = unsafe { std::slice::from_raw_parts(lock.ptr.cast::<u8>(), len) };
        let header_size = u32::from_le_bytes([data[0], data[1], data[2], data[3]]) as usize;
        let width_i = i32::from_le_bytes([data[4], data[5], data[6], data[7]]);
        let height_i = i32::from_le_bytes([data[8], data[9], data[10], data[11]]);
        let bpp = u16::from_le_bytes([data[14], data[15]]);
        let compression = u32::from_le_bytes([data[16], data[17], data[18], data[19]]);
        if width_i <= 0 || height_i == 0 || (compression != 0 && compression != 3) {
            return Ok(None);
        }
        let width = width_i as u32;
        let top_down = height_i < 0;
        let height = height_i.unsigned_abs();
        if width > 8192 || height > 8192 {
            return Ok(None);
        }
        let pixel_off = header_size + if compression == 3 { 12 } else { 0 };
        if pixel_off >= data.len() {
            return Ok(None);
        }
        let pixels = &data[pixel_off..];
        let mut bgra = vec![0u8; (width as usize) * (height as usize) * 4];
        match bpp {
            32 => {
                let stride = (width as usize) * 4;
                if pixels.len() < stride * height as usize {
                    return Ok(None);
                }
                for y in 0..height as usize {
                    let sy = if top_down { y } else { height as usize - 1 - y };
                    let dst_off = y * stride;
                    let src_off = sy * stride;
                    bgra[dst_off..dst_off + stride]
                        .copy_from_slice(&pixels[src_off..src_off + stride]);
                    // Ensure alpha is opaque for screenshots lacking alpha channel.
                    for x in 0..width as usize {
                        if bgra[dst_off + x * 4 + 3] == 0 {
                            bgra[dst_off + x * 4 + 3] = 255;
                        }
                    }
                }
            }
            24 => {
                let src_stride = ((width as usize) * 3).div_ceil(4) * 4;
                if pixels.len() < src_stride * height as usize {
                    return Ok(None);
                }
                for y in 0..height as usize {
                    let sy = if top_down { y } else { height as usize - 1 - y };
                    for x in 0..width as usize {
                        let s = sy * src_stride + x * 3;
                        let d = (y * width as usize + x) * 4;
                        bgra[d] = pixels[s];
                        bgra[d + 1] = pixels[s + 1];
                        bgra[d + 2] = pixels[s + 2];
                        bgra[d + 3] = 255;
                    }
                }
            }
            _ => return Ok(None),
        }
        let png = crate::capture::encode_bgra_to_png(width, height, &bgra);
        return Ok(Some((png, width, height)));
    }
    Ok(None)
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
