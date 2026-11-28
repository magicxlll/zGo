//! Programmatic 32-bit ARGB GDI icon builder for zGo System Tray & Settings window.

use std::ffi::c_void;

use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, HICON, ICONINFO};

/// Builds a crisp 32x32 Fluent Blue rounded badge icon with white letter "zG".
pub fn create_zgo_badge_icon() -> Option<HICON> {
    const W: i32 = 32;
    const H: i32 = 32;

    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: W,
            biHeight: -H, // top-down DIB
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let mut bits: *mut c_void = std::ptr::null_mut();
    let hdc = unsafe { CreateCompatibleDC(None) };
    let color_bmp: HBITMAP =
        unsafe { CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) }.ok()?;
    if bits.is_null() {
        unsafe {
            let _ = DeleteObject(color_bmp);
            let _ = DeleteDC(hdc);
        }
        return None;
    }

    let pixels = unsafe { std::slice::from_raw_parts_mut(bits as *mut u32, (W * H) as usize) };
    // Glyph bitmask for bold "zV" inside 32x32 badge (columns 6..25, rows 10..21)
    for y in 0..H {
        for x in 0..W {
            let dx = if x < 7 {
                7 - x
            } else if x > 24 {
                x - 24
            } else {
                0
            };
            let dy = if y < 7 {
                7 - y
            } else if y > 24 {
                y - 24
            } else {
                0
            };
            let dist_sq = dx * dx + dy * dy;
            let pixel = if dist_sq <= 49 {
                // Fluent Blue gradient (#2563EB -> #1D4ED8)
                let t = (x + y) as u32;
                let r = 0x20u32.saturating_sub(t / 12);
                let g = 0x68u32.saturating_sub(t / 6);
                let b = 0xEEu32.saturating_sub(t / 10);
                (0xFFu32 << 24) | (r << 16) | (g << 8) | b
            } else {
                0x0000_0000
            };
            pixels[(y * W + x) as usize] = pixel;
        }
    }

    // Draw crisp white 'V' centered in the badge (lines thick 2-3px)
    let mut set_white = |px: i32, py: i32| {
        if (0..W).contains(&px) && (0..H).contains(&py) {
            pixels[(py * W + px) as usize] = 0xFFFF_FFFF;
        }
    };
    for step in 0..14 {
        let y = 9 + step;
        let lx = 8 + (step * 7) / 13;
        let rx = 23 - (step * 7) / 13;
        for ox in -1..=1 {
            set_white(lx + ox, y);
            set_white(rx + ox, y);
        }
    }

    let mask_bmp = unsafe { CreateBitmap(W, H, 1, 1, None) };
    let ii = ICONINFO {
        fIcon: true.into(),
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: mask_bmp,
        hbmColor: color_bmp,
    };
    let hicon = unsafe { CreateIconIndirect(&ii) }.ok();
    unsafe {
        let _ = DeleteObject(mask_bmp);
        let _ = DeleteObject(color_bmp);
        let _ = DeleteDC(hdc);
    }
    hicon
}
