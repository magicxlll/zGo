//! Two-page book spread splitting and dark scanner border trimming.

use image::DynamicImage;

/// Detects a vertical gutter valley in `[0.35, 0.65]` of width for two-page book spreads.
/// Returns normalized split X ratio (`0.35..=0.65`) when a strong spread valley exists.
pub fn detect_spread_split(rgba: &[u8], width: u32, height: u32) -> Option<f32> {
    if width < 200 || height < 100 || rgba.len() < (width * height * 4) as usize {
        return None;
    }
    // Landscape aspect ratio strongly favors two-page spreads.
    if (width as f32 / height as f32) < 1.15 {
        return None;
    }
    let w = width as usize;
    let h = height as usize;
    let x_start = (w as f32 * 0.35) as usize;
    let x_end = (w as f32 * 0.65) as usize;

    let mut ink_profile = vec![0.0f32; w];
    for (x, slot) in ink_profile.iter_mut().enumerate().take(w) {
        let mut dark = 0u32;
        for y in (0..h).step_by(2) {
            let idx = (y * w + x) * 4;
            let lum = 0.299 * rgba[idx] as f32
                + 0.587 * rgba[idx + 1] as f32
                + 0.114 * rgba[idx + 2] as f32;
            if lum < 175.0 {
                dark += 1;
            }
        }
        *slot = dark as f32 / ((h / 2).max(1) as f32);
    }

    let left_mean = ink_profile[(w / 8)..x_start].iter().sum::<f32>()
        / (x_start.saturating_sub(w / 8).max(1) as f32);
    let right_mean = ink_profile[x_end..(w * 7 / 8)].iter().sum::<f32>()
        / ((w * 7 / 8).saturating_sub(x_end).max(1) as f32);
    let body_avg = (left_mean + right_mean) * 0.5;
    if body_avg < 0.04 {
        return None;
    }

    // Smooth with a horizontal window so inter-character gaps are ignored and pick the true gutter center.
    let half_win = (w / 40).clamp(4, 18);
    let mut smoothed = vec![0.0f32; w];
    for (x, slot) in smoothed.iter_mut().enumerate().take(x_end).skip(x_start) {
        let lo = x.saturating_sub(half_win);
        let hi = (x + half_win + 1).min(w);
        let sum: f32 = ink_profile[lo..hi].iter().sum();
        *slot = sum / (hi - lo).max(1) as f32;
    }
    let mut min_ink = f32::MAX;
    for &v in smoothed.iter().take(x_end).skip(x_start) {
        if v < min_ink {
            min_ink = v;
        }
    }
    if min_ink < body_avg * 0.22 {
        let tol = (min_ink + 0.005).max(body_avg * 0.05);
        let mut idx_sum = 0usize;
        let mut idx_n = 0usize;
        for (x, &v) in smoothed.iter().enumerate().take(x_end).skip(x_start) {
            if v <= tol {
                idx_sum += x;
                idx_n += 1;
            }
        }
        let best_x = idx_sum.checked_div(idx_n).unwrap_or(w / 2);
        Some(best_x as f32 / w as f32)
    } else {
        None
    }
}

/// Splits a spread image vertically at normalized `split_x` (`0.25..=0.75`).
pub fn split_spread_image(img: &DynamicImage, split_x: f32) -> (DynamicImage, DynamicImage) {
    let w = img.width().max(2);
    let h = img.height().max(1);
    let sx = ((w as f32 * split_x.clamp(0.25, 0.75)).round() as u32).clamp(1, w - 1);
    let left = img.crop_imm(0, 0, sx, h);
    let right = img.crop_imm(sx, 0, w - sx, h);
    (left, right)
}

/// Trims dark scanner lid margins along all four edges without cutting into document content.
pub fn trim_dark_borders(img: &DynamicImage) -> DynamicImage {
    let rgba = img.to_rgba8();
    let w = rgba.width() as usize;
    let h = rgba.height() as usize;
    if w < 64 || h < 64 {
        return img.clone();
    }
    let is_dark_row = |y: usize| -> bool {
        let mut dark = 0usize;
        let step = (w / 128).max(1);
        let mut total = 0usize;
        for x in (0..w).step_by(step) {
            let p = rgba.get_pixel(x as u32, y as u32).0;
            let lum = 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32;
            if lum < 72.0 {
                dark += 1;
            }
            total += 1;
        }
        dark as f32 / total.max(1) as f32 > 0.72
    };
    let is_dark_col = |x: usize| -> bool {
        let mut dark = 0usize;
        let step = (h / 128).max(1);
        let mut total = 0usize;
        for y in (0..h).step_by(step) {
            let p = rgba.get_pixel(x as u32, y as u32).0;
            let lum = 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32;
            if lum < 72.0 {
                dark += 1;
            }
            total += 1;
        }
        dark as f32 / total.max(1) as f32 > 0.72
    };

    let max_trim_x = w / 8;
    let max_trim_y = h / 8;
    let mut top = 0;
    while top < max_trim_y && is_dark_row(top) {
        top += 1;
    }
    let mut bottom = h;
    while h - bottom < max_trim_y && bottom > top + 16 && is_dark_row(bottom - 1) {
        bottom -= 1;
    }
    let mut left = 0;
    while left < max_trim_x && is_dark_col(left) {
        left += 1;
    }
    let mut right = w;
    while w - right < max_trim_x && right > left + 16 && is_dark_col(right - 1) {
        right -= 1;
    }
    if top == 0 && bottom == h && left == 0 && right == w {
        img.clone()
    } else {
        img.crop_imm(
            left as u32,
            top as u32,
            (right - left) as u32,
            (bottom - top) as u32,
        )
    }
}
