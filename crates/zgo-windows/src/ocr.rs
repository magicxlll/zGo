//! Native Windows screen-region selector + GDI capture + WinRT `OcrEngine` (0 MB model, offline).

use std::{cell::RefCell, ptr};

use windows::{
    Globalization::Language,
    Graphics::Imaging::{BitmapDecoder, BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::OcrEngine,
    Storage::Streams::{DataWriter, InMemoryRandomAccessStream},
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleBitmap,
            CreateCompatibleDC, CreatePen, CreateSolidBrush, DIB_RGB_COLORS, DeleteDC,
            DeleteObject, GetDC, GetDIBits, InvalidateRect, PS_SOLID, ReleaseDC, SRCCOPY,
            SelectObject,
        },
        System::{
            Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize},
            LibraryLoader::GetModuleHandleW,
        },
        UI::{
            Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, VK_ESCAPE},
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
                GetSystemMetrics, IDC_CROSS, LWA_ALPHA, LoadCursorW, MSG, PostQuitMessage,
                RegisterClassW, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
                SM_YVIRTUALSCREEN, SW_SHOW, SetForegroundWindow, SetLayeredWindowAttributes,
                ShowWindow, TranslateMessage, WM_DESTROY, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
                WM_MOUSEMOVE, WM_PAINT, WM_RBUTTONDOWN, WNDCLASSW, WS_EX_LAYERED, WS_EX_TOOLWINDOW,
                WS_EX_TOPMOST, WS_POPUP,
            },
        },
    },
    core::{HSTRING, PCWSTR},
};
use zgo_translate::language::os_bcp47_tag;

use crate::state::to_wide_null;

const OCR_SEL_CLASS: &str = "zGo_OcrRegionSelector";

struct SelectorState {
    dragging: bool,
    start: POINT,
    cur: POINT,
    origin_x: i32,
    origin_y: i32,
    result: Option<RECT>,
}

thread_local! {
    static SEL_STATE: RefCell<SelectorState> = const {
        RefCell::new(SelectorState {
            dragging: false,
            start: POINT { x: 0, y: 0 },
            cur: POINT { x: 0, y: 0 },
            origin_x: 0,
            origin_y: 0,
            result: None,
        })
    };
}

#[inline]
const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
}

#[inline]
fn lo_word_signed(lparam: LPARAM) -> i32 {
    (lparam.0 as i16) as i32
}

#[inline]
fn hi_word_signed(lparam: LPARAM) -> i32 {
    ((lparam.0 >> 16) as i16) as i32
}

fn normalized_rect(a: POINT, b: POINT) -> RECT {
    RECT {
        left: a.x.min(b.x),
        top: a.y.min(b.y),
        right: a.x.max(b.x),
        bottom: a.y.max(b.y),
    }
}

extern "system" fn selector_wnd_proc(
    hwnd: HWND,
    msg: u32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    match msg {
        WM_KEYDOWN => {
            if w_param.0 as u16 == VK_ESCAPE.0 {
                SEL_STATE.with(|c| c.borrow_mut().result = None);
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
                return LRESULT(0);
            }
        }
        WM_RBUTTONDOWN => {
            SEL_STATE.with(|c| c.borrow_mut().result = None);
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            return LRESULT(0);
        }
        WM_LBUTTONDOWN => {
            let pt = POINT {
                x: lo_word_signed(l_param),
                y: hi_word_signed(l_param),
            };
            SEL_STATE.with(|c| {
                let mut st = c.borrow_mut();
                st.dragging = true;
                st.start = pt;
                st.cur = pt;
            });
            unsafe {
                let _ = SetCapture(hwnd);
                let _ = InvalidateRect(hwnd, None, true);
            }
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            let pt = POINT {
                x: lo_word_signed(l_param),
                y: hi_word_signed(l_param),
            };
            let redraw = SEL_STATE.with(|c| {
                let mut st = c.borrow_mut();
                if st.dragging {
                    st.cur = pt;
                    true
                } else {
                    false
                }
            });
            if redraw {
                unsafe {
                    let _ = InvalidateRect(hwnd, None, true);
                }
            }
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            let pt = POINT {
                x: lo_word_signed(l_param),
                y: hi_word_signed(l_param),
            };
            unsafe {
                let _ = ReleaseCapture();
            }
            SEL_STATE.with(|c| {
                let mut st = c.borrow_mut();
                if st.dragging {
                    st.dragging = false;
                    let r = normalized_rect(st.start, pt);
                    if (r.right - r.left) >= 8 && (r.bottom - r.top) >= 8 {
                        st.result = Some(RECT {
                            left: r.left + st.origin_x,
                            top: r.top + st.origin_y,
                            right: r.right + st.origin_x,
                            bottom: r.bottom + st.origin_y,
                        });
                    } else {
                        st.result = None;
                    }
                }
            });
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            return LRESULT(0);
        }
        WM_PAINT => {
            let mut ps = windows::Win32::Graphics::Gdi::PAINTSTRUCT::default();
            let hdc = unsafe { windows::Win32::Graphics::Gdi::BeginPaint(hwnd, &mut ps) };
            let bg_brush = unsafe { CreateSolidBrush(rgb(18, 18, 16)) };
            unsafe {
                let _ = windows::Win32::Graphics::Gdi::FillRect(hdc, &ps.rcPaint, bg_brush);
                let _ = DeleteObject(bg_brush);
            }

            let maybe_rect = SEL_STATE.with(|c| {
                let st = c.borrow();
                st.dragging.then(|| normalized_rect(st.start, st.cur))
            });
            if let Some(rc) = maybe_rect {
                let fill = unsafe { CreateSolidBrush(rgb(69, 181, 155)) };
                let pen = unsafe { CreatePen(PS_SOLID, 2, rgb(69, 181, 155)) };
                unsafe {
                    let old_pen = SelectObject(hdc, pen);
                    let old_brush = SelectObject(hdc, fill);
                    let _ = windows::Win32::Graphics::Gdi::Rectangle(
                        hdc, rc.left, rc.top, rc.right, rc.bottom,
                    );
                    SelectObject(hdc, old_brush);
                    SelectObject(hdc, old_pen);
                    let _ = DeleteObject(pen);
                    let _ = DeleteObject(fill);
                }
            }
            unsafe {
                let _ = windows::Win32::Graphics::Gdi::EndPaint(hwnd, &ps);
            }
            return LRESULT(0);
        }
        WM_DESTROY => {
            unsafe {
                PostQuitMessage(0);
            }
            return LRESULT(0);
        }
        _ => {}
    }
    unsafe { DefWindowProcW(hwnd, msg, w_param, l_param) }
}

/// Shows a fullscreen matte translucent selector overlay and returns the selected screen `RECT`.
pub fn select_screen_region() -> Option<RECT> {
    let vx = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) };
    let vy = unsafe { GetSystemMetrics(SM_YVIRTUALSCREEN) };
    let vw = unsafe { GetSystemMetrics(SM_CXVIRTUALSCREEN) }.max(1);
    let vh = unsafe { GetSystemMetrics(SM_CYVIRTUALSCREEN) }.max(1);

    SEL_STATE.with(|c| {
        let mut st = c.borrow_mut();
        st.dragging = false;
        st.origin_x = vx;
        st.origin_y = vy;
        st.result = None;
    });

    let hmod = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
    let class_name = to_wide_null(OCR_SEL_CLASS);
    let cursor = unsafe { LoadCursorW(None, IDC_CROSS) }.unwrap_or_default();
    let wc = WNDCLASSW {
        lpfnWndProc: Some(selector_wnd_proc),
        hInstance: hmod.into(),
        hCursor: cursor,
        lpszClassName: PCWSTR(class_name.as_ptr()),
        ..Default::default()
    };
    unsafe {
        let _ = RegisterClassW(&wc);
    }

    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
            PCWSTR(class_name.as_ptr()),
            PCWSTR(class_name.as_ptr()),
            WS_POPUP,
            vx,
            vy,
            vw,
            vh,
            None,
            None,
            hmod,
            None,
        )
    }
    .ok()?;

    unsafe {
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 96, LWA_ALPHA);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
    }

    let mut msg = MSG::default();
    loop {
        let ret = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if ret.0 <= 0 {
            break;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    SEL_STATE.with(|c| c.borrow().result)
}

/// Captures a screen rectangle into a 32-bit uncompressed top-down BMP buffer.
pub fn capture_region_bmp(rc: RECT) -> Result<Vec<u8>, String> {
    let w = rc.right - rc.left;
    let h = rc.bottom - rc.top;
    if w <= 0 || h <= 0 {
        return Err("Vùng chụp màn hình không hợp lệ.".into());
    }

    let hdc_screen = unsafe { GetDC(None) };
    if hdc_screen.0.is_null() {
        return Err("Không lấy được ngữ cảnh màn hình.".into());
    }
    let hdc_mem = unsafe { CreateCompatibleDC(hdc_screen) };
    let hbmp = unsafe { CreateCompatibleBitmap(hdc_screen, w, h) };
    if hdc_mem.0.is_null() || hbmp.0.is_null() {
        unsafe {
            if !hbmp.0.is_null() {
                let _ = DeleteObject(hbmp);
            }
            if !hdc_mem.0.is_null() {
                let _ = DeleteDC(hdc_mem);
            }
            let _ = ReleaseDC(None, hdc_screen);
        }
        return Err("Không tạo được ảnh chụp vùng màn hình.".into());
    }

    let old = unsafe { SelectObject(hdc_mem, hbmp) };
    let blt_ok =
        unsafe { BitBlt(hdc_mem, 0, 0, w, h, hdc_screen, rc.left, rc.top, SRCCOPY) }.is_ok();
    unsafe {
        SelectObject(hdc_mem, old);
    }

    let mut bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let pixel_bytes = (w as usize) * (h as usize) * 4;
    let mut pixels = vec![0u8; pixel_bytes];
    let lines = if blt_ok {
        unsafe {
            GetDIBits(
                hdc_mem,
                hbmp,
                0,
                h as u32,
                Some(pixels.as_mut_ptr().cast()),
                &mut bmi,
                DIB_RGB_COLORS,
            )
        }
    } else {
        0
    };

    unsafe {
        let _ = DeleteObject(hbmp);
        let _ = DeleteDC(hdc_mem);
        let _ = ReleaseDC(None, hdc_screen);
    }

    if !blt_ok || lines == 0 {
        return Err("Không đọc được điểm ảnh vùng đã chọn.".into());
    }

    let header_size = 14usize + 40usize;
    let total_size = header_size + pixel_bytes;
    let mut bmp = Vec::with_capacity(total_size);
    bmp.extend_from_slice(b"BM");
    bmp.extend_from_slice(&(total_size as u32).to_le_bytes());
    bmp.extend_from_slice(&0u32.to_le_bytes());
    bmp.extend_from_slice(&(header_size as u32).to_le_bytes());

    let bih = bmi.bmiHeader;
    let bih_bytes = unsafe {
        std::slice::from_raw_parts(
            ptr::addr_of!(bih).cast::<u8>(),
            size_of::<BITMAPINFOHEADER>(),
        )
    };
    bmp.extend_from_slice(bih_bytes);
    bmp.extend_from_slice(&pixels);
    Ok(bmp)
}

/// Checks whether the Windows OCR language pack for Vietnamese (`vi-VN` / `vi`) is installed.
pub fn check_vi_ocr_pack_installed() -> bool {
    let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let ok = ["vi-VN", "vi"].iter().any(|tag| {
        Language::CreateLanguage(&HSTRING::from(*tag))
            .ok()
            .and_then(|lang| OcrEngine::IsLanguageSupported(&lang).ok())
            .unwrap_or(false)
    });
    if com_ok {
        unsafe {
            CoUninitialize();
        }
    }
    ok
}

/// Runs native WinRT `Windows.Media.Ocr` on encoded image bytes and returns structured word/line bboxes
/// normalized to `[0.0, 1.0]` with top-left origin.
pub fn recognize_image_structured(
    image_bytes: &[u8],
    source_lang_code: &str,
    page_index: u32,
) -> Result<zgo_ocr::OcrPageRaw, String> {
    let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let result = (|| -> Result<zgo_ocr::OcrPageRaw, String> {
        let engine = os_bcp47_tag(source_lang_code)
            .and_then(|tag| Language::CreateLanguage(&HSTRING::from(tag)).ok())
            .and_then(|lang| OcrEngine::TryCreateFromLanguage(&lang).ok())
            .or_else(|| OcrEngine::TryCreateFromUserProfileLanguages().ok())
            .ok_or_else(|| {
                "Không tìm thấy gói nhận diện chữ (OCR) phù hợp trên Windows.".to_string()
            })?;

        let stream = InMemoryRandomAccessStream::new()
            .map_err(|e| format!("Không tạo được luồng ảnh OCR: {e}"))?;
        let writer = DataWriter::CreateDataWriter(&stream)
            .map_err(|e| format!("Không ghi được ảnh vào bộ nhớ OCR: {e}"))?;
        writer
            .WriteBytes(image_bytes)
            .map_err(|e| format!("Lỗi nạp dữ liệu ảnh OCR: {e}"))?;
        writer
            .StoreAsync()
            .and_then(|op| op.get())
            .map_err(|e| format!("Lỗi lưu ảnh tạm OCR: {e}"))?;
        writer
            .FlushAsync()
            .and_then(|op| op.get())
            .map_err(|e| format!("Lỗi đồng bộ ảnh OCR: {e}"))?;
        let _ = writer.DetachStream();
        stream
            .Seek(0)
            .map_err(|e| format!("Lỗi đặt lại con trỏ luồng OCR: {e}"))?;

        let decoder = BitmapDecoder::CreateAsync(&stream)
            .and_then(|op| op.get())
            .map_err(|e| format!("Lỗi giải mã ảnh chụp OCR: {e}"))?;
        let raw_bitmap = decoder
            .GetSoftwareBitmapAsync()
            .and_then(|op| op.get())
            .map_err(|e| format!("Lỗi chuyển đổi ảnh OCR: {e}"))?;
        let bitmap = if raw_bitmap.BitmapPixelFormat().ok() == Some(BitmapPixelFormat::Bgra8) {
            raw_bitmap
        } else {
            SoftwareBitmap::Convert(&raw_bitmap, BitmapPixelFormat::Bgra8)
                .map_err(|e| format!("Lỗi chuyển đổi định dạng màu OCR: {e}"))?
        };

        let img_w = bitmap.PixelWidth().unwrap_or(1).max(1) as f32;
        let img_h = bitmap.PixelHeight().unwrap_or(1).max(1) as f32;

        let ocr_result = engine
            .RecognizeAsync(&bitmap)
            .and_then(|op| op.get())
            .map_err(|e| format!("Nhận diện văn bản OCR thất bại: {e}"))?;
        let angle_deg = ocr_result
            .TextAngle()
            .ok()
            .and_then(|v| v.Value().ok())
            .unwrap_or(0.0) as f32;
        let lines = ocr_result
            .Lines()
            .map_err(|e| format!("Không đọc được kết quả dòng OCR: {e}"))?;
        let count = lines.Size().unwrap_or(0);
        let mut out_lines = Vec::with_capacity(count as usize);

        for i in 0..count {
            if let Ok(line) = lines.GetAt(i) {
                let text = line.Text().map(|t| t.to_string()).unwrap_or_default();
                if text.trim().is_empty() {
                    continue;
                }
                let mut words_ir = Vec::new();
                let mut line_bbox: Option<zgo_ocr::BBox> = None;
                if let Ok(words) = line.Words() {
                    for wi in 0..words.Size().unwrap_or(0) {
                        if let Ok(w) = words.GetAt(wi) {
                            let wt = w.Text().map(|t| t.to_string()).unwrap_or_default();
                            if wt.trim().is_empty() {
                                continue;
                            }
                            let wb = w
                                .BoundingRect()
                                .map(|r| {
                                    zgo_ocr::BBox::from_pixels(
                                        r.X, r.Y, r.Width, r.Height, img_w, img_h,
                                    )
                                })
                                .unwrap_or_default();
                            line_bbox = Some(match line_bbox {
                                Some(b) => b.union(&wb),
                                None => wb,
                            });
                            words_ir.push(zgo_ocr::WordIr {
                                bbox: wb,
                                text: wt,
                                confidence: Some(0.9),
                            });
                        }
                    }
                }
                out_lines.push(zgo_ocr::LineIr {
                    bbox: line_bbox.unwrap_or_default(),
                    text,
                    words: words_ir,
                });
            }
        }

        let mut warnings = Vec::new();
        if !check_vi_ocr_pack_installed() {
            warnings.push("missing_vi_ocr_pack".to_string());
        }

        Ok(zgo_ocr::OcrPageRaw {
            page_index,
            width_px: img_w as u32,
            height_px: img_h as u32,
            rotation_deg: 0,
            engine_used: "winrt".to_string(),
            angle_deg,
            warnings,
            lines: out_lines,
            native_tables: Vec::new(),
        })
    })();

    if com_ok {
        unsafe {
            CoUninitialize();
        }
    }
    result
}

/// Runs native WinRT `Windows.Media.Ocr.OcrEngine` on a BMP byte buffer (must run off the UI thread).
pub fn recognize_bmp(bmp_bytes: &[u8], source_lang_code: &str) -> Result<String, String> {
    let page = recognize_image_structured(bmp_bytes, source_lang_code, 0)?;
    let joined = page
        .lines
        .iter()
        .map(|l| l.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    if joined.trim().is_empty() {
        return Err("Không nhận diện được chữ nào trong vùng đã chọn.".into());
    }
    Ok(joined)
}
