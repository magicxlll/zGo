//! Pure-Rust document scan enhancement filters (`Original`, `MagicColor`, `CleanDoc`,
//! `AdaptiveBw` Sauvola/Bradley integral image, and `Grayscale`).

use std::path::Path;

use image::{DynamicImage, Rgba, RgbaImage};

use crate::{
    jdeskew::rotate_image_deg,
    perspective::{is_identity_quad, warp_perspective_dlt},
    recipe::{PageEditRecipe, ScanFilter},
    spread_split::{split_spread_image, trim_dark_borders},
};

/// Computes a fast separable box-blur approximation of the local background luminance.
fn estimate_background_lum(lum: &[f32], w: usize, h: usize, radius: usize) -> Vec<f32> {
    let r = radius.clamp(4, 96);
    let mut horiz = vec![0.0f32; w * h];
    for y in 0..h {
        let row_off = y * w;
        let mut sum = 0.0f32;
        let mut count = 0usize;
        for x in 0..r.min(w) {
            sum += lum[row_off + x];
            count += 1;
        }
        for x in 0..w {
            let add_x = x + r;
            if add_x < w {
                sum += lum[row_off + add_x];
                count += 1;
            }
            if x > r {
                sum -= lum[row_off + x - r - 1];
                count -= 1;
            }
            horiz[row_off + x] = sum / count.max(1) as f32;
        }
    }

    let mut out = vec![0.0f32; w * h];
    for x in 0..w {
        let mut sum = 0.0f32;
        let mut count = 0usize;
        for y in 0..r.min(h) {
            sum += horiz[y * w + x];
            count += 1;
        }
        for y in 0..h {
            let add_y = y + r;
            if add_y < h {
                sum += horiz[add_y * w + x];
                count += 1;
            }
            if y > r {
                sum -= horiz[(y - r - 1) * w + x];
                count -= 1;
            }
            out[y * w + x] = (sum / count.max(1) as f32).max(16.0);
        }
    }
    out
}

/// Applies one of the 5 document scan filters plus contrast/brightness adjustments.
pub fn apply_scan_filter(
    img: &DynamicImage,
    filter: ScanFilter,
    contrast: f32,
    brightness: f32,
) -> DynamicImage {
    let contrast = contrast.clamp(0.5, 2.0);
    let brightness = brightness.clamp(-0.5, 0.5) * 255.0;
    let is_adj_neutral = (contrast - 1.0).abs() < 0.01 && brightness.abs() < 0.5;
    if matches!(filter, ScanFilter::Original) && is_adj_neutral {
        return img.clone();
    }

    let mut rgba = img.to_rgba8();
    let w = rgba.width() as usize;
    let h = rgba.height() as usize;
    if w == 0 || h == 0 {
        return img.clone();
    }

    let apply_cb =
        |v: f32| -> f32 { ((v - 128.0) * contrast + 128.0 + brightness).clamp(0.0, 255.0) };

    match filter {
        ScanFilter::Original => {
            for px in rgba.pixels_mut() {
                px[0] = apply_cb(px[0] as f32) as u8;
                px[1] = apply_cb(px[1] as f32) as u8;
                px[2] = apply_cb(px[2] as f32) as u8;
            }
        }
        ScanFilter::Grayscale => {
            for px in rgba.pixels_mut() {
                let lum = 0.299 * px[0] as f32 + 0.587 * px[1] as f32 + 0.114 * px[2] as f32;
                let adj = apply_cb((lum - 128.0) * 1.15 + 132.0) as u8;
                px[0] = adj;
                px[1] = adj;
                px[2] = adj;
            }
        }
        ScanFilter::MagicColor | ScanFilter::CleanDoc => {
            // Downsampled illumination estimate avoids blurring ink strokes while removing shadows.
            let mut lum = vec![0.0f32; w * h];
            for (i, px) in rgba.pixels().enumerate() {
                lum[i] = 0.299 * px[0] as f32 + 0.587 * px[1] as f32 + 0.114 * px[2] as f32;
            }
            let radius = (w.min(h) / 18).clamp(10, 48);
            let bg = estimate_background_lum(&lum, w, h, radius);
            let is_clean = matches!(filter, ScanFilter::CleanDoc);
            let sat_boost = if is_clean { 1.05 } else { 1.18 };
            let gain = if is_clean { 268.0 } else { 255.0 };

            for (i, px) in rgba.pixels_mut().enumerate() {
                let scale = (gain / bg[i]).min(if is_clean { 3.2 } else { 2.6 });
                let mut r = px[0] as f32 * scale;
                let mut g = px[1] as f32 * scale;
                let mut b = px[2] as f32 * scale;
                let gray = 0.299 * r + 0.587 * g + 0.114 * b;

                if is_clean {
                    // Gently whiten near-paper pixels while keeping red stamps & dark ink crisp.
                    let chroma = r.max(g).max(b) - r.min(g).min(b);
                    if gray > 205.0 && chroma < 24.0 {
                        r = 255.0;
                        g = 255.0;
                        b = 255.0;
                    }
                }
                r = gray + (r - gray) * sat_boost;
                g = gray + (g - gray) * sat_boost;
                b = gray + (b - gray) * sat_boost;

                px[0] = apply_cb(r.clamp(0.0, 255.0)) as u8;
                px[1] = apply_cb(g.clamp(0.0, 255.0)) as u8;
                px[2] = apply_cb(b.clamp(0.0, 255.0)) as u8;
            }
        }
        ScanFilter::AdaptiveBw => {
            // Bradley / Sauvola-like adaptive thresholding using O(1) integral image per pixel.
            let stride = w + 1;
            let mut integral = vec![0.0f64; stride * (h + 1)];
            let mut gray_buf = vec![0.0f32; w * h];
            for y in 0..h {
                let mut row_sum = 0.0f64;
                for x in 0..w {
                    let p = rgba.get_pixel(x as u32, y as u32).0;
                    let lum = 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32;
                    let adj = apply_cb(lum);
                    gray_buf[y * w + x] = adj;
                    row_sum += adj as f64;
                    integral[(y + 1) * stride + x + 1] = integral[y * stride + x + 1] + row_sum;
                }
            }
            let half = (w.min(h) / 36).clamp(8, 28);
            let t_ratio = 0.14f64;
            for y in 0..h {
                let y0 = y.saturating_sub(half);
                let y1 = (y + half + 1).min(h);
                for x in 0..w {
                    let x0 = x.saturating_sub(half);
                    let x1 = (x + half + 1).min(w);
                    let count = ((x1 - x0) * (y1 - y0)).max(1) as f64;
                    let sum = integral[y1 * stride + x1]
                        - integral[y0 * stride + x1]
                        - integral[y1 * stride + x0]
                        + integral[y0 * stride + x0];
                    let local_mean = sum / count;
                    let v = gray_buf[y * w + x] as f64;
                    let ink = if v < local_mean * (1.0 - t_ratio) {
                        18u8
                    } else {
                        255u8
                    };
                    rgba.put_pixel(x as u32, y as u32, Rgba([ink, ink, ink, 255]));
                }
            }
        }
    }

    DynamicImage::ImageRgba8(rgba)
}

/// Applies the full non-destructive `PageEditRecipe` pipeline at full resolution.
/// Returns 2 images when `split_spread_x` is set, otherwise 1 image.
pub fn apply_page_recipe(src: &DynamicImage, recipe: &PageEditRecipe) -> Vec<DynamicImage> {
    let r = recipe.sanitized();
    let mut img = match r.rotation_deg {
        90 => src.rotate90(),
        180 => src.rotate180(),
        270 => src.rotate270(),
        _ => src.clone(),
    };
    if let Some(quad) = r.quad
        && !is_identity_quad(quad)
    {
        img = warp_perspective_dlt(&img, quad, 0, 0);
    }
    if r.skew_deg.abs() >= 0.15 {
        img = rotate_image_deg(&img, r.skew_deg);
    }
    if r.trim_dark_borders {
        img = trim_dark_borders(&img);
    }
    let pages = if let Some(split_x) = r.split_spread_x {
        let (left, right) = split_spread_image(&img, split_x);
        vec![left, right]
    } else {
        vec![img]
    };

    pages
        .into_iter()
        .map(|p| apply_scan_filter(&p, r.filter, r.contrast, r.brightness))
        .collect()
}

/// Loads `src_path`, applies `recipe`, and saves the processed primary page image to `dst_path`.
pub fn apply_page_recipe_file(
    src_path: &Path,
    dst_path: &Path,
    recipe: &PageEditRecipe,
) -> Result<(u32, u32, usize), String> {
    let img = image::open(src_path).map_err(|e| format!("Không mở được ảnh: {e}"))?;
    let pages = apply_page_recipe(&img, recipe);
    let primary = pages
        .first()
        .ok_or_else(|| "Không có trang đầu ra.".to_string())?;
    if let Some(parent) = dst_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    primary
        .save(dst_path)
        .map_err(|e| format!("Không lưu được ảnh đã xử lý: {e}"))?;
    Ok((primary.width(), primary.height(), pages.len()))
}

/// Checks if a page image is effectively blank (high white ratio and near-zero variance).
pub fn is_blank_page(img: &DynamicImage) -> bool {
    let rgba: RgbaImage = img.to_rgba8();
    let total = (rgba.width() as usize).saturating_mul(rgba.height() as usize);
    if total == 0 {
        return true;
    }
    let step = (total / 8_192).max(1);
    let mut white_count = 0usize;
    let mut sampled = 0usize;
    let mut sum = 0.0f64;
    let mut sum_sq = 0.0f64;
    for (i, px) in rgba.pixels().enumerate() {
        if !i.is_multiple_of(step) {
            continue;
        }
        let lum = 0.299 * px[0] as f64 + 0.587 * px[1] as f64 + 0.114 * px[2] as f64;
        if lum >= 242.0 {
            white_count += 1;
        }
        sum += lum;
        sum_sq += lum * lum;
        sampled += 1;
    }
    if sampled == 0 {
        return true;
    }
    let mean = sum / sampled as f64;
    let variance = (sum_sq / sampled as f64 - mean * mean).max(0.0);
    (white_count as f64 / sampled as f64) > 0.993 && variance < 45.0
}
