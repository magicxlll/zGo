use std::{
    cell::RefCell,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicIsize, AtomicU64, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM},
        Graphics::Gdi::{
            AC_SRC_ALPHA, AC_SRC_OVER, ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER,
            BLENDFUNCTION, BeginPaint, CLIP_DEFAULT_PRECIS, ClientToScreen, CreateCompatibleDC,
            CreateDIBSection, CreateFontW, DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS,
            DRAW_TEXT_FORMAT, DT_CENTER, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteDC,
            DeleteObject, DrawTextW, EndPaint, FW_NORMAL, GdiFlush, GetDC, GetMonitorInfoW,
            GetTextExtentPoint32W, HDC, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
            OPAQUE, OUT_DEFAULT_PRECIS, PAINTSTRUCT, ReleaseDC, SelectObject, SetBkColor,
            SetBkMode, SetTextColor,
        },
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
            LibraryLoader::GetModuleHandleW,
        },
        UI::{
            Accessibility::{AccessibleObjectFromWindow, IAccessible},
            HiDpi::GetDpiForWindow,
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GUITHREADINFO,
                GetGUIThreadInfo, GetMessageW, KillTimer, MSG, OBJID_CARET, PM_NOREMOVE,
                PeekMessageW, PostMessageW, RegisterClassW, SW_HIDE, SW_SHOWNOACTIVATE, SetTimer,
                ShowWindow, TranslateMessage, ULW_ALPHA, UpdateLayeredWindow, WM_APP, WM_DESTROY,
                WM_ERASEBKGND, WM_PAINT, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
                WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
            },
        },
    },
    core::{Interface, PCWSTR, VARIANT},
};
use zgo_core::GhostSuggestion;

use crate::state::{SharedApp, to_wide_null};

const GHOST_CLASS_NAME: &str = "zGo_GhostOverlay";
const WM_APP_GHOST_WAKE: u32 = WM_APP + 40;
const WM_APP_GHOST_QUIT: u32 = WM_APP + 41;
const TIMER_GHOST_DEBOUNCE: usize = 1;
const TIMER_GHOST_FADE: usize = 2;
const GHOST_PAUSE_MS: u32 = 65;
const GHOST_FADE_TICK_MS: u32 = 16;
const GHOST_FADE_FRACS: [u32; 4] = [30, 62, 86, 100];

#[derive(Debug, Clone)]
pub enum GhostMsg {
    /// Look for a completion of `line` once typing pauses.
    Predict {
        generation: u64,
        line: String,
        dark: bool,
    },
    /// Replace the visible text after the user typed part of it.
    Update {
        text: String,
        dark: bool,
    },
    Hide,
}

struct Pending {
    generation: u64,
    line: String,
    dark: bool,
}

struct GhostRenderState {
    text: String,
    dark: bool,
    show_bg: bool,
    opacity_pct: u8,
    dpi: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    visible: bool,
    fade_step: u8,
    pending: Option<Pending>,
    rx: Option<Receiver<GhostMsg>>,
}

static GHOST_TX: OnceLock<SyncSender<GhostMsg>> = OnceLock::new();
static GHOST_HWND: AtomicIsize = AtomicIsize::new(0);
static SHARED: OnceLock<Arc<SharedApp>> = OnceLock::new();

/// Incremented by every keystroke that changes or dismisses the suggestion.
static GENERATION: AtomicU64 = AtomicU64::new(1);
/// Generation whose suggestion is on screen; stale whenever it differs from [`GENERATION`].
static VISIBLE_GENERATION: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static RENDER_STATE: RefCell<GhostRenderState> = const {
        RefCell::new(GhostRenderState {
            text: String::new(),
            dark: false,
            show_bg: false,
            opacity_pct: 65,
            dpi: 96,
            x: 0,
            y: 0,
            w: 100,
            h: 26,
            visible: false,
            fade_step: 0,
            pending: None,
            rx: None,
        })
    };
}

#[inline]
fn scale_px(px: i32, dpi: u32) -> i32 {
    (((px as i64 * dpi.max(96) as i64) + 48) / 96) as i32
}

pub fn init_channel() -> Receiver<GhostMsg> {
    let (tx, rx) = mpsc::sync_channel::<GhostMsg>(64);
    let _ = GHOST_TX.set(tx);
    rx
}

pub fn set_shared(shared: Arc<SharedApp>) {
    let _ = SHARED.set(shared);
}

fn send(msg: GhostMsg) {
    if let Some(tx) = GHOST_TX.get() {
        let _ = tx.try_send(msg);
    }
    let raw = GHOST_HWND.load(Ordering::Acquire);
    if raw != 0 {
        let hwnd = HWND(raw as *mut core::ffi::c_void);
        unsafe {
            let _ = PostMessageW(hwnd, WM_APP_GHOST_WAKE, WPARAM(0), LPARAM(0));
        }
    }
}

/// Returns whether the user can see the suggestion for the text as it is now.
pub fn is_visible() -> bool {
    VISIBLE_GENERATION.load(Ordering::Acquire) == GENERATION.load(Ordering::Acquire)
}

/// Requests a completion of `line`. Non-blocking: prediction runs on the overlay thread.
pub fn predict(line: String, dark: bool) {
    let generation = GENERATION.fetch_add(1, Ordering::AcqRel) + 1;
    send(GhostMsg::Predict {
        generation,
        line,
        dark,
    });
}

/// Shortens the visible suggestion in place. Non-blocking.
pub fn update(text: String, dark: bool) {
    let generation = GENERATION.fetch_add(1, Ordering::AcqRel) + 1;
    VISIBLE_GENERATION.store(generation, Ordering::Release);
    send(GhostMsg::Update { text, dark });
}

/// Dismisses any visible or pending suggestion. Non-blocking.
pub fn hide() {
    GENERATION.fetch_add(1, Ordering::AcqRel);
    send(GhostMsg::Hide);
}

pub fn quit() {
    let raw = GHOST_HWND.load(Ordering::Acquire);
    if raw != 0 {
        let hwnd = HWND(raw as *mut core::ffi::c_void);
        unsafe {
            let _ = PostMessageW(hwnd, WM_APP_GHOST_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

/// Caret position reported through MSAA, which Chromium and Electron support although they never
/// create a Win32 caret.
fn accessible_caret_rect(hwnd: HWND) -> Option<(RECT, u32)> {
    let mut raw = std::ptr::null_mut();
    let caret: IAccessible = unsafe {
        AccessibleObjectFromWindow(hwnd, OBJID_CARET.0 as u32, &IAccessible::IID, &mut raw).ok()?;
        if raw.is_null() {
            return None;
        }
        IAccessible::from_raw(raw)
    };
    let (mut x, mut y, mut w, mut h) = (0, 0, 0, 0);
    unsafe { caret.accLocation(&mut x, &mut y, &mut w, &mut h, &VARIANT::from(0i32)) }.ok()?;
    if h <= 0 || h > 200 || (x == 0 && y == 0) {
        return None;
    }
    let dpi = match unsafe { GetDpiForWindow(hwnd) } {
        0 => 96,
        dpi => dpi,
    };
    Some((
        RECT {
            left: x,
            top: y,
            right: x + w.max(1),
            bottom: y + h,
        },
        dpi,
    ))
}

fn query_caret_rect() -> Option<(RECT, u32)> {
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetGUIThreadInfo(0, &mut info) }.is_err() {
        return None;
    }
    let hwnd_caret = info.hwndCaret;
    if hwnd_caret.0.is_null() {
        return (!info.hwndFocus.0.is_null())
            .then(|| accessible_caret_rect(info.hwndFocus))
            .flatten();
    }
    let rc = info.rcCaret;
    if rc.right <= rc.left && rc.bottom <= rc.top {
        return None;
    }
    // Reject degenerate zero caret at origin which some Electron/browser views report.
    if rc.left == 0 && rc.top == 0 && rc.right == 0 && rc.bottom == 0 {
        return None;
    }
    let mut tl = POINT {
        x: rc.left,
        y: rc.top,
    };
    let mut br = POINT {
        x: rc.right,
        y: rc.bottom,
    };
    unsafe {
        if !ClientToScreen(hwnd_caret, &mut tl).as_bool()
            || !ClientToScreen(hwnd_caret, &mut br).as_bool()
        {
            return None;
        }
    }
    let dpi = unsafe { GetDpiForWindow(hwnd_caret) };
    let dpi = if dpi == 0 { 96 } else { dpi };
    Some((
        RECT {
            left: tl.x,
            top: tl.y,
            right: br.x,
            bottom: br.y,
        },
        dpi,
    ))
}

fn create_ui_font(height_px: i32, weight: i32) -> windows::Win32::Graphics::Gdi::HFONT {
    // Use grayscale ANTIALIASED_QUALITY (4) instead of ClearType so per-pixel alpha compositing
    // via `UpdateLayeredWindow` never shows color fringing when drawn without a background.
    let face = to_wide_null("Segoe UI Variable Text");
    unsafe {
        CreateFontW(
            -height_px,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET.0 as u32,
            OUT_DEFAULT_PRECIS.0 as u32,
            CLIP_DEFAULT_PRECIS.0 as u32,
            ANTIALIASED_QUALITY.0 as u32,
            DEFAULT_PITCH.0 as u32,
            PCWSTR(face.as_ptr()),
        )
    }
}

/// Calls `DrawTextW` only for non-empty text so Rust's empty `Vec<u16>` dangling
/// pointer (`0x2`) is never dereferenced inside `user32.dll`.
fn draw_text_safe(hdc: HDC, text: &str, rc: &mut RECT, format: DRAW_TEXT_FORMAT) {
    if text.is_empty() {
        return;
    }
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    if wide.is_empty() {
        return;
    }
    unsafe {
        let _ = DrawTextW(hdc, &mut wide, rc, format);
    }
}

struct OverlayMetrics {
    pad_x: i32,
    gap: i32,
    pill_w: i32,
    pill_h: i32,
    width: i32,
    height: i32,
}

fn compute_overlay_metrics(hdc: HDC, text: &str, dpi: u32, max_width: i32) -> OverlayMetrics {
    let font_main = create_ui_font(scale_px(13, dpi), FW_NORMAL.0 as i32);
    let font_pill = create_ui_font(scale_px(8, dpi), FW_NORMAL.0 as i32);

    let wide_text = to_wide_null(text);
    let text_len = wide_text.len().saturating_sub(1);
    let wide_pill = to_wide_null("Tab");
    let pill_len = wide_pill.len().saturating_sub(1);

    let mut main_sz = windows::Win32::Foundation::SIZE::default();
    let mut pill_sz = windows::Win32::Foundation::SIZE::default();

    unsafe {
        let old = SelectObject(hdc, font_main);
        if text_len > 0 {
            let _ = GetTextExtentPoint32W(hdc, &wide_text[..text_len], &mut main_sz);
        }
        SelectObject(hdc, font_pill);
        if pill_len > 0 {
            let _ = GetTextExtentPoint32W(hdc, &wide_pill[..pill_len], &mut pill_sz);
        }
        SelectObject(hdc, old);
        let _ = DeleteObject(font_main);
        let _ = DeleteObject(font_pill);
    }

    let pad_x = scale_px(6, dpi);
    let gap = scale_px(5, dpi);
    let pill_pad_x = scale_px(3, dpi);
    let pill_w = pill_sz.cx + pill_pad_x * 2;
    let pill_h = (pill_sz.cy + scale_px(2, dpi)).max(scale_px(12, dpi));
    let slack_x = scale_px(8, dpi);
    let max_w = max_width.clamp(scale_px(52, dpi), scale_px(560, dpi));
    let width = (pad_x * 2 + main_sz.cx + slack_x + gap + pill_w).clamp(scale_px(52, dpi), max_w);
    let height = main_sz.cy.max(scale_px(16, dpi)) + scale_px(8, dpi);

    OverlayMetrics {
        pad_x,
        gap,
        pill_w,
        pill_h,
        width,
        height,
    }
}

fn measure_overlay_size(hwnd: HWND, text: &str, dpi: u32, max_width: i32) -> (i32, i32) {
    let hdc = unsafe { windows::Win32::Graphics::Gdi::GetDC(hwnd) };
    if hdc.0.is_null() {
        return (scale_px(140, dpi), scale_px(26, dpi));
    }
    let m = compute_overlay_metrics(hdc, text, dpi, max_width);
    unsafe {
        let _ = windows::Win32::Graphics::Gdi::ReleaseDC(hwnd, hdc);
    }
    (m.width, m.height)
}

fn monitor_work_area(pt: POINT) -> Option<RECT> {
    let hmon = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetMonitorInfoW(hmon, &mut mi) }.as_bool() {
        Some(mi.rcWork)
    } else {
        None
    }
}

/// Places the overlay strictly after the caret without shifting left onto typed text.
fn place_overlay(caret: RECT, w: i32, h: i32, dpi: u32) -> (i32, i32) {
    let caret_h = (caret.bottom - caret.top).max(scale_px(14, dpi));
    let raw_x = caret.right + scale_px(6, dpi);
    let raw_y = caret.top + (caret_h - h) / 2;
    let margin = scale_px(8, dpi);

    let Some(wa) = monitor_work_area(POINT {
        x: caret.right,
        y: caret.top,
    }) else {
        return (raw_x, raw_y);
    };

    if raw_x + w > wa.right - margin {
        let mut alt_y = caret.bottom + scale_px(4, dpi);
        if alt_y + h > wa.bottom - margin {
            alt_y = caret.top - h - scale_px(4, dpi);
        }
        let ny = alt_y.min(wa.bottom - h - margin).max(wa.top + margin);
        let nx = raw_x.min(wa.right - w - margin).max(wa.left + margin);
        return (nx, ny);
    }

    let nx = raw_x.max(wa.left + margin);
    let ny = raw_y.min(wa.bottom - h - margin).max(wa.top + margin);
    (nx, ny)
}

fn rounded_rect_sdf(px: f32, py: f32, left: f32, top: f32, right: f32, bottom: f32, r: f32) -> f32 {
    let cx = (left + right) * 0.5;
    let cy = (top + bottom) * 0.5;
    let hx = ((right - left) * 0.5 - r).max(0.0);
    let hy = ((bottom - top) * 0.5 - r).max(0.0);
    let dx = (px - cx).abs() - hx;
    let dy = (py - cy).abs() - hy;
    let ox = dx.max(0.0);
    let oy = dy.max(0.0);
    (ox * ox + oy * oy).sqrt() + dx.max(dy).min(0.0) - r
}

#[inline]
fn blend_over(dst: &mut [u32; 4], src_r: u32, src_g: u32, src_b: u32, src_a: u32) {
    if src_a == 0 {
        return;
    }
    let sa = src_a.min(255);
    let da = dst[3];
    let inv = 255 - sa;
    let out_a = sa + (da * inv + 127) / 255;
    if out_a == 0 {
        *dst = [0, 0, 0, 0];
        return;
    }
    let dr = (src_r * sa * 255 + dst[0] * da * inv + (out_a * 255) / 2) / (out_a * 255);
    let dg = (src_g * sa * 255 + dst[1] * da * inv + (out_a * 255) / 2) / (out_a * 255);
    let db = (src_b * sa * 255 + dst[2] * da * inv + (out_a * 255) / 2) / (out_a * 255);
    *dst = [dr.min(255), dg.min(255), db.min(255), out_a.min(255)];
}

#[allow(clippy::too_many_arguments)]
fn render_layered_overlay(
    hwnd: HWND,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    text: &str,
    dark: bool,
    dpi: u32,
    show_bg: bool,
    opacity_pct: u8,
    fade_step: usize,
) {
    if w <= 0 || h <= 0 || text.is_empty() {
        return;
    }
    let fade_frac = GHOST_FADE_FRACS[fade_step.min(GHOST_FADE_FRACS.len() - 1)];
    let opacity_scale = (opacity_pct as u32).clamp(15, 100) * fade_frac / 100;

    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top-down DIB
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    unsafe {
        let hdc_screen = GetDC(hwnd);
        if hdc_screen.0.is_null() {
            return;
        }
        let hdc_dst = CreateCompatibleDC(hdc_screen);
        let hdc_mask = CreateCompatibleDC(hdc_screen);
        let mut dst_ptr: *mut core::ffi::c_void = std::ptr::null_mut();
        let mut mask_ptr: *mut core::ffi::c_void = std::ptr::null_mut();
        let hbm_dst = CreateDIBSection(hdc_dst, &bmi, DIB_RGB_COLORS, &mut dst_ptr, None, 0);
        let hbm_mask = CreateDIBSection(hdc_mask, &bmi, DIB_RGB_COLORS, &mut mask_ptr, None, 0);

        if let (Ok(hbm_dst), Ok(hbm_mask)) = (hbm_dst, hbm_mask)
            && !dst_ptr.is_null()
            && !mask_ptr.is_null()
        {
            let old_dst = SelectObject(hdc_dst, hbm_dst);
            let old_mask = SelectObject(hdc_mask, hbm_mask);
            let pixel_count = (w as usize) * (h as usize);

            // Clear both DIBs to zero (transparent / black mask).
            std::ptr::write_bytes(dst_ptr.cast::<u32>(), 0, pixel_count);
            std::ptr::write_bytes(mask_ptr.cast::<u32>(), 0, pixel_count);

            let m = compute_overlay_metrics(hdc_mask, text, dpi, w);
            let pill_right = (w - m.pad_x) as f32;
            let pill_left_i = (w - m.pad_x - m.pill_w).max(m.pad_x);
            let pill_left = pill_left_i as f32;
            let pill_top_i = (h - m.pill_h) / 2;
            let pill_bottom_i = pill_top_i + m.pill_h;
            let pill_top = pill_top_i as f32;
            let pill_bottom = pill_bottom_i as f32;

            let font_main = create_ui_font(scale_px(13, dpi), FW_NORMAL.0 as i32);
            let font_pill = create_ui_font(scale_px(8, dpi), FW_NORMAL.0 as i32);
            let old_font = SelectObject(hdc_mask, font_main);

            let _ = SetBkMode(hdc_mask, OPAQUE);
            let _ = SetBkColor(hdc_mask, COLORREF(0x0000_0000));
            let _ = SetTextColor(hdc_mask, COLORREF(0x00FF_FFFF));

            let mut text_rc = RECT {
                left: m.pad_x,
                top: 0,
                right: (pill_left_i - m.gap).max(m.pad_x),
                bottom: h,
            };
            draw_text_safe(
                hdc_mask,
                text,
                &mut text_rc,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );

            SelectObject(hdc_mask, font_pill);
            let mut pill_rc = RECT {
                left: pill_left_i,
                top: pill_top_i,
                right: w - m.pad_x,
                bottom: pill_bottom_i,
            };
            draw_text_safe(
                hdc_mask,
                "Tab",
                &mut pill_rc,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );

            SelectObject(hdc_mask, old_font);
            let _ = DeleteObject(font_main);
            let _ = DeleteObject(font_pill);

            // Flush batched GDI commands before reading the grayscale mask pixels.
            let _ = GdiFlush();

            // SAFETY: Both DIBs are allocated with `pixel_count` 32-bit pixels and remain valid
            // until `DeleteObject` below.
            let mask_pixels = std::slice::from_raw_parts(mask_ptr.cast::<u32>(), pixel_count);
            let dst_pixels = std::slice::from_raw_parts_mut(dst_ptr.cast::<u32>(), pixel_count);

            let (card_r, card_g, card_b, card_a_base, brd_r, brd_g, brd_b, brd_a_base) = if dark {
                (
                    0x1Au32, 0x1Au32, 0x17u32, 194u32, 0xF2u32, 0xF1u32, 0xECu32, 42u32,
                )
            } else {
                (
                    0xFCu32, 0xFBu32, 0xF8u32, 208u32, 0x16u32, 0x16u32, 0x14u32, 34u32,
                )
            };
            let (ink_r, ink_g, ink_b) = if dark {
                (0xF2u32, 0xF1u32, 0xECu32)
            } else {
                (0x16u32, 0x16u32, 0x14u32)
            };

            let card_r_px = scale_px(6, dpi) as f32;
            let pill_r_px = scale_px(3, dpi) as f32;
            let wf = w as f32;
            let hf = h as f32;

            for py_i in 0..h {
                let row_off = (py_i as usize) * (w as usize);
                let py = py_i as f32 + 0.5;
                for px_i in 0..w {
                    let px = px_i as f32 + 0.5;
                    let idx = row_off + (px_i as usize);
                    let mut out = [0u32; 4];

                    if show_bg {
                        let d = rounded_rect_sdf(px, py, 0.0, 0.0, wf, hf, card_r_px);
                        let outer_cov = (0.5 - d).clamp(0.0, 1.0);
                        if outer_cov > 0.0 {
                            let inner_cov = (0.5 - (d + 1.0)).clamp(0.0, 1.0);
                            let border_cov = (outer_cov - inner_cov).max(0.0);
                            let fill_a =
                                ((card_a_base * opacity_scale / 100) as f32 * outer_cov) as u32;
                            blend_over(&mut out, card_r, card_g, card_b, fill_a);
                            let border_a =
                                ((brd_a_base * opacity_scale / 100) as f32 * border_cov) as u32;
                            blend_over(&mut out, brd_r, brd_g, brd_b, border_a);
                        }
                    }

                    // Subtle `Tab` keycap outline (no solid fill when background is disabled).
                    if px >= pill_left - 1.0
                        && px <= pill_right + 1.0
                        && py >= pill_top - 1.0
                        && py <= pill_bottom + 1.0
                    {
                        let pd = rounded_rect_sdf(
                            px,
                            py,
                            pill_left,
                            pill_top,
                            pill_right,
                            pill_bottom,
                            pill_r_px,
                        );
                        let p_outer = (0.5 - pd).clamp(0.0, 1.0);
                        if p_outer > 0.0 {
                            let p_inner = (0.5 - (pd + 0.85)).clamp(0.0, 1.0);
                            let p_border = (p_outer - p_inner).max(0.0);
                            if show_bg {
                                let pf_a = ((20 * opacity_scale / 100) as f32 * p_outer) as u32;
                                blend_over(&mut out, ink_r, ink_g, ink_b, pf_a);
                            }
                            let pb_a = ((46 * opacity_scale / 100) as f32 * p_border) as u32;
                            blend_over(&mut out, ink_r, ink_g, ink_b, pb_a);
                        }
                    }

                    // Anti-aliased glyph coverage from grayscale mask DIB.
                    let mp = mask_pixels[idx];
                    let mr = (mp >> 16) & 0xFF;
                    let mg = (mp >> 8) & 0xFF;
                    let mb = mp & 0xFF;
                    let cov = mr.max(mg).max(mb);
                    if cov > 0 {
                        let base_a = if px_i >= pill_left_i { 112u32 } else { 238u32 };
                        let glyph_a = (cov * base_a * opacity_scale) / (100 * 255);
                        blend_over(&mut out, ink_r, ink_g, ink_b, glyph_a);
                    }

                    // Premultiply RGB by alpha for `AC_SRC_ALPHA`.
                    let da = out[3].min(255);
                    if da == 0 {
                        dst_pixels[idx] = 0;
                    } else {
                        let pr = (out[0] * da + 127) / 255;
                        let pg = (out[1] * da + 127) / 255;
                        let pb = (out[2] * da + 127) / 255;
                        dst_pixels[idx] = (da << 24) | (pr << 16) | (pg << 8) | pb;
                    }
                }
            }

            let pt_dst = POINT { x, y };
            let sz = SIZE { cx: w, cy: h };
            let pt_src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = UpdateLayeredWindow(
                hwnd,
                None,
                Some(&pt_dst),
                Some(&sz),
                hdc_dst,
                Some(&pt_src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );

            SelectObject(hdc_dst, old_dst);
            SelectObject(hdc_mask, old_mask);
            let _ = DeleteObject(hbm_dst);
            let _ = DeleteObject(hbm_mask);
        }
        let _ = DeleteDC(hdc_dst);
        let _ = DeleteDC(hdc_mask);
        let _ = ReleaseDC(hwnd, hdc_screen);
    }
}

fn hide_overlay_window(hwnd: HWND) {
    RENDER_STATE.with(|cell| {
        let mut st = cell.borrow_mut();
        st.visible = false;
        st.fade_step = 0;
    });
    unsafe {
        let _ = KillTimer(hwnd, TIMER_GHOST_FADE);
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
}

/// Shows `text` next to the caret, returning whether a caret was found.
fn show_overlay_window(hwnd: HWND, text: String, dark: bool) -> bool {
    let Some((caret, dpi)) = query_caret_rect() else {
        hide_overlay_window(hwnd);
        return false;
    };

    let (show_bg, opacity_pct) = SHARED
        .get()
        .map(|s| {
            (
                s.ghost_show_background.load(Ordering::Relaxed),
                s.ghost_opacity.load(Ordering::Relaxed),
            )
        })
        .unwrap_or((false, 65));

    let wa_max_w = monitor_work_area(POINT {
        x: caret.right,
        y: caret.top,
    })
    .map(|wa| (wa.right - wa.left - scale_px(16, dpi)).max(scale_px(120, dpi)))
    .unwrap_or_else(|| scale_px(560, dpi));

    let (w, h) = measure_overlay_size(hwnd, &text, dpi, wa_max_w);
    let (x, y) = place_overlay(caret, w, h, dpi);

    let (was_visible, fade_step) = RENDER_STATE.with(|cell| {
        let mut st = cell.borrow_mut();
        let prev = st.visible;
        st.text = text.clone();
        st.dark = dark;
        st.show_bg = show_bg;
        st.opacity_pct = opacity_pct;
        st.dpi = dpi;
        st.x = x;
        st.y = y;
        st.w = w;
        st.h = h;
        st.visible = true;
        if !prev {
            st.fade_step = 0;
        }
        (prev, st.fade_step as usize)
    });

    render_layered_overlay(
        hwnd,
        x,
        y,
        w,
        h,
        &text,
        dark,
        dpi,
        show_bg,
        opacity_pct,
        fade_step,
    );
    unsafe {
        if !was_visible {
            let _ = SetTimer(hwnd, TIMER_GHOST_FADE, GHOST_FADE_TICK_MS, None);
        }
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    true
}

fn predict_line(shared: &SharedApp, line: &str) -> Option<GhostSuggestion> {
    let macros = shared.engine.lock().ok()?.config.macros.clone();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let habits = shared.habits.lock().ok()?;
    habits
        .predict_with_macros(line, &macros, now)
        .filter(|s| !s.suffix.is_empty())
}

/// Predicts and shows the completion of `pending`, unless the user typed on in the meantime.
fn show_prediction(hwnd: HWND, pending: Pending) {
    let current = || GENERATION.load(Ordering::Acquire) == pending.generation;
    let shown = SHARED.get().is_some_and(|shared| {
        let Some(suggestion) = predict_line(shared, &pending.line).filter(|_| current()) else {
            return false;
        };
        let text = suggestion.suffix.clone();
        if let Ok(mut slot) = shared.active_ghost.lock() {
            *slot = Some(suggestion);
            shared.has_active_ghost.store(true, Ordering::Release);
        }
        if show_overlay_window(hwnd, text, pending.dark) && current() {
            // From here on Tab accepts the suggestion.
            VISIBLE_GENERATION.store(pending.generation, Ordering::Release);
            return true;
        }
        false
    });
    if !shown {
        hide_overlay_window(hwnd);
    }
}

fn paint_overlay(hwnd: HWND) {
    // Layered bitmap is owned by DWM via `UpdateLayeredWindow`; acknowledge WM_PAINT cleanly.
    let mut ps = PAINTSTRUCT::default();
    let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
    if !hdc.0.is_null() {
        unsafe {
            let _ = EndPaint(hwnd, &ps);
        }
    }
}

fn drain_messages_and_apply(hwnd: HWND) {
    let latest = RENDER_STATE.with(|cell| {
        let mut st = cell.borrow_mut();
        let rx = st.rx.take()?;
        let mut last: Option<GhostMsg> = None;
        while let Ok(m) = rx.try_recv() {
            last = Some(m);
        }
        st.rx = Some(rx);
        last
    });

    let stop_debounce = || unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::KillTimer(hwnd, TIMER_GHOST_DEBOUNCE);
    };
    match latest {
        Some(GhostMsg::Update { text, dark }) => {
            stop_debounce();
            show_overlay_window(hwnd, text, dark);
        }
        Some(GhostMsg::Predict {
            generation,
            line,
            dark,
        }) => {
            let pending = Pending {
                generation,
                line,
                dark,
            };
            if RENDER_STATE.with(|cell| cell.borrow().visible) {
                // Refresh in place while the user keeps typing.
                stop_debounce();
                show_prediction(hwnd, pending);
            } else {
                RENDER_STATE.with(|cell| cell.borrow_mut().pending = Some(pending));
                unsafe {
                    let _ = windows::Win32::UI::WindowsAndMessaging::SetTimer(
                        hwnd,
                        TIMER_GHOST_DEBOUNCE,
                        GHOST_PAUSE_MS,
                        None,
                    );
                }
            }
        }
        Some(GhostMsg::Hide) => {
            RENDER_STATE.with(|cell| {
                cell.borrow_mut().pending = None;
            });
            stop_debounce();
            hide_overlay_window(hwnd);
        }
        None => {}
    }
}

extern "system" fn ghost_wnd_proc(
    hwnd: HWND,
    msg: u32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    let handled = std::panic::catch_unwind(|| match msg {
        WM_APP_GHOST_WAKE => {
            drain_messages_and_apply(hwnd);
            Some(LRESULT(0))
        }
        WM_TIMER => {
            if w_param.0 == TIMER_GHOST_DEBOUNCE {
                unsafe {
                    let _ = KillTimer(hwnd, TIMER_GHOST_DEBOUNCE);
                }
                let pending = RENDER_STATE.with(|cell| cell.borrow_mut().pending.take());
                if let Some(pending) = pending {
                    show_prediction(hwnd, pending);
                }
            } else if w_param.0 == TIMER_GHOST_FADE {
                let fade_info = RENDER_STATE.with(|cell| {
                    let mut st = cell.borrow_mut();
                    if !st.visible {
                        return None;
                    }
                    let next = (st.fade_step as usize) + 1;
                    if next < GHOST_FADE_FRACS.len() {
                        st.fade_step = next as u8;
                        Some((
                            st.x,
                            st.y,
                            st.w,
                            st.h,
                            st.text.clone(),
                            st.dark,
                            st.dpi,
                            st.show_bg,
                            st.opacity_pct,
                            next,
                            next + 1 == GHOST_FADE_FRACS.len(),
                        ))
                    } else {
                        None
                    }
                });
                if let Some((x, y, w, h, text, dark, dpi, show_bg, opacity_pct, step, done)) =
                    fade_info
                {
                    render_layered_overlay(
                        hwnd,
                        x,
                        y,
                        w,
                        h,
                        &text,
                        dark,
                        dpi,
                        show_bg,
                        opacity_pct,
                        step,
                    );
                    if done {
                        unsafe {
                            let _ = KillTimer(hwnd, TIMER_GHOST_FADE);
                        }
                    }
                } else {
                    unsafe {
                        let _ = KillTimer(hwnd, TIMER_GHOST_FADE);
                    }
                }
            }
            Some(LRESULT(0))
        }
        WM_APP_GHOST_QUIT => {
            unsafe {
                let _ = DestroyWindow(hwnd);
                windows::Win32::UI::WindowsAndMessaging::PostQuitMessage(0);
            }
            Some(LRESULT(0))
        }
        WM_ERASEBKGND => Some(LRESULT(1)),
        WM_PAINT => {
            paint_overlay(hwnd);
            Some(LRESULT(0))
        }
        WM_DESTROY => {
            unsafe {
                windows::Win32::UI::WindowsAndMessaging::PostQuitMessage(0);
            }
            Some(LRESULT(0))
        }
        _ => None,
    });

    if let Ok(Some(res)) = handled {
        return res;
    }
    unsafe { DefWindowProcW(hwnd, msg, w_param, l_param) }
}

pub fn run_ghost_loop(rx: Receiver<GhostMsg>) {
    let com_ok = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
    let mut init_msg = MSG::default();
    unsafe {
        let _ = PeekMessageW(&mut init_msg, None, 0, 0, PM_NOREMOVE);
    }

    let hinstance = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
    let class_name = to_wide_null(GHOST_CLASS_NAME);
    let wc = WNDCLASSW {
        lpfnWndProc: Some(ghost_wnd_proc),
        hInstance: hinstance.into(),
        lpszClassName: PCWSTR(class_name.as_ptr()),
        ..Default::default()
    };
    unsafe {
        let _ = RegisterClassW(&wc);
    }

    let ex_style =
        WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT;
    let hwnd = match unsafe {
        CreateWindowExW(
            ex_style,
            PCWSTR(class_name.as_ptr()),
            PCWSTR(class_name.as_ptr()),
            WS_POPUP,
            0,
            0,
            100,
            26,
            None,
            None,
            hinstance,
            None,
        )
    } {
        Ok(h) => h,
        Err(_) => return,
    };

    RENDER_STATE.with(|cell| {
        cell.borrow_mut().rx = Some(rx);
    });
    GHOST_HWND.store(hwnd.0 as isize, Ordering::Release);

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

    GHOST_HWND.store(0, Ordering::Release);
    RENDER_STATE.with(|cell| {
        cell.borrow_mut().rx = None;
    });
    if com_ok {
        unsafe { CoUninitialize() };
    }
}
