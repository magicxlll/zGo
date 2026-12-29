//! Pure-Rust skew estimation ported from `jdeskew` (Adaptive Radial Projection on 2D FFT spectrum).

use image::{DynamicImage, Rgba, RgbaImage};
use rustfft::{FftPlanner, num_complex::Complex};

const FFT_SIZE: usize = 256;

/// Estimates document skew angle in degrees within `[-45.0, 45.0]`.
/// Positive angle indicates counter-clockwise tilt needing clockwise rotation to level text lines.
pub fn estimate_skew_deg(rgba: &[u8], width: u32, height: u32) -> f32 {
    if width < 32 || height < 32 || rgba.len() < (width * height * 4) as usize {
        return 0.0;
    }

    // Resample center region into FFT_SIZE x FFT_SIZE grayscale buffer.
    let n = FFT_SIZE;
    let mut buf = vec![Complex::new(0.0f32, 0.0f32); n * n];
    let mut mean = 0.0f32;
    let w_f = width as f32;
    let h_f = height as f32;
    for y in 0..n {
        let sy = ((y as f32 + 0.5) / n as f32 * h_f).min(h_f - 1.0) as usize;
        // Hann window minimizes spectral leakage from frame borders.
        let wy = 0.5 - 0.5 * (2.0 * std::f32::consts::PI * y as f32 / (n - 1) as f32).cos();
        for x in 0..n {
            let sx = ((x as f32 + 0.5) / n as f32 * w_f).min(w_f - 1.0) as usize;
            let idx = (sy * width as usize + sx) * 4;
            let lum = 0.299 * rgba[idx] as f32
                + 0.587 * rgba[idx + 1] as f32
                + 0.114 * rgba[idx + 2] as f32;
            let wx = 0.5 - 0.5 * (2.0 * std::f32::consts::PI * x as f32 / (n - 1) as f32).cos();
            let v = lum * wx * wy;
            buf[y * n + x].re = v;
            mean += v;
        }
    }
    mean /= (n * n) as f32;
    for c in &mut buf {
        c.re -= mean;
    }

    let mut planner = FftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(n);

    // Row FFTs
    for row in buf.chunks_exact_mut(n) {
        fft.process(row);
    }
    // Transpose + column FFTs
    let mut col = vec![Complex::new(0.0f32, 0.0f32); n];
    for x in 0..n {
        for y in 0..n {
            col[y] = buf[y * n + x];
        }
        fft.process(&mut col);
        for y in 0..n {
            buf[y * n + x] = col[y];
        }
    }

    // FFT shift magnitude log-spectrum; dominant text-line angle aligns with perpendicular ridge.
    let half = n / 2;
    let r_min = 6.0f32;
    let r_max = (half - 4) as f32;
    let mut best_angle = 0.0f32;
    let mut best_score = -1.0f32;

    // Scan [-45, +45] degrees at 0.5 deg step.
    let mut step = -90i32;
    while step <= 90 {
        let deg = step as f32 * 0.5;
        // Text lines tilted by `deg` create high-frequency energy at `deg + 90` in 2D FFT.
        let rad = (deg + 90.0).to_radians();
        let dx = rad.cos();
        let dy = rad.sin();
        let mut energy = 0.0f32;
        let mut r = r_min;
        while r <= r_max {
            let fx = (half as f32 + r * dx).round() as isize;
            let fy = (half as f32 + r * dy).round() as isize;
            if fx >= 0 && fx < n as isize && fy >= 0 && fy < n as isize {
                let ox = (fx as usize + half) % n;
                let oy = (fy as usize + half) % n;
                let mag = buf[oy * n + ox].norm();
                energy += (1.0 + mag).ln();
            }
            r += 1.0;
        }
        if energy > best_score {
            best_score = energy;
            best_angle = deg;
        }
        step += 1;
    }

    if best_angle.abs() < 0.35 {
        0.0
    } else {
        best_angle
    }
}

/// Rotates an image smoothly around its center by `angle_deg` degrees (filling margins with white).
pub fn rotate_image_deg(img: &DynamicImage, angle_deg: f32) -> DynamicImage {
    if angle_deg.abs() < 0.1 {
        return img.clone();
    }
    let src = img.to_rgba8();
    let w = src.width();
    let h = src.height();
    if w == 0 || h == 0 {
        return img.clone();
    }
    let rad = (-angle_deg).to_radians() as f64;
    let cos_a = rad.cos();
    let sin_a = rad.sin();
    let cx = (w - 1) as f64 * 0.5;
    let cy = (h - 1) as f64 * 0.5;

    let mut out = RgbaImage::from_pixel(w, h, Rgba([255, 255, 255, 255]));
    for y in 0..h {
        let dy = y as f64 - cy;
        for x in 0..w {
            let dx = x as f64 - cx;
            let sx = dx * cos_a - dy * sin_a + cx;
            let sy = dx * sin_a + dy * cos_a + cy;
            if sx >= 0.0 && sx <= (w - 1) as f64 && sy >= 0.0 && sy <= (h - 1) as f64 {
                let x0 = sx.floor() as u32;
                let y0 = sy.floor() as u32;
                let x1 = (x0 + 1).min(w - 1);
                let y1 = (y0 + 1).min(h - 1);
                let fx = sx - x0 as f64;
                let fy = sy - y0 as f64;
                let p00 = src.get_pixel(x0, y0).0;
                let p10 = src.get_pixel(x1, y0).0;
                let p01 = src.get_pixel(x0, y1).0;
                let p11 = src.get_pixel(x1, y1).0;
                let mut px = [255u8; 4];
                for c in 0..4 {
                    let top = p00[c] as f64 * (1.0 - fx) + p10[c] as f64 * fx;
                    let bot = p01[c] as f64 * (1.0 - fx) + p11[c] as f64 * fx;
                    px[c] = (top * (1.0 - fy) + bot * fy).round().clamp(0.0, 255.0) as u8;
                }
                out.put_pixel(x, y, Rgba(px));
            }
        }
    }
    DynamicImage::ImageRgba8(out)
}
