//! Pure-Rust CamScanner 8x8 DLT homography perspective warp and bilinear sampling.

use image::{DynamicImage, Rgba, RgbaImage};

/// Solves an `8x8` linear system `A x = b` via Gaussian elimination with partial pivoting.
fn solve_8x8(mut a: [[f64; 8]; 8], mut b: [f64; 8]) -> Option<[f64; 8]> {
    for col in 0..8 {
        let mut pivot_row = col;
        let mut pivot_val = a[col][col].abs();
        for (r, row) in a.iter().enumerate().skip(col + 1) {
            let v = row[col].abs();
            if v > pivot_val {
                pivot_val = v;
                pivot_row = r;
            }
        }
        if pivot_val < 1e-12 {
            return None;
        }
        if pivot_row != col {
            a.swap(col, pivot_row);
            b.swap(col, pivot_row);
        }
        let diag = a[col][col];
        for r in (col + 1)..8 {
            let factor = a[r][col] / diag;
            if factor.abs() < 1e-15 {
                continue;
            }
            for c in col..8 {
                a[r][c] -= factor * a[col][c];
            }
            b[r] -= factor * b[col];
        }
    }

    let mut x = [0.0f64; 8];
    for r in (0..8).rev() {
        let mut sum = b[r];
        for c in (r + 1)..8 {
            sum -= a[r][c] * x[c];
        }
        x[r] = sum / a[r][r];
    }
    Some(x)
}

/// Computes inverse homography matrix mapping destination pixel `(u, v)` back to source pixel `(x, y)`.
/// `dst` is `[(0,0), (w,0), (w,h), (0,h)]`; `src` is `[TL, TR, BR, BL]` in pixel coordinates.
fn compute_homography(src: [[f64; 2]; 4], dst: [[f64; 2]; 4]) -> Option<[f64; 9]> {
    let mut a = [[0.0f64; 8]; 8];
    let mut b = [0.0f64; 8];
    for i in 0..4 {
        let (x, y) = (dst[i][0], dst[i][1]);
        let (u, v) = (src[i][0], src[i][1]);
        let r0 = i * 2;
        let r1 = r0 + 1;
        a[r0] = [x, y, 1.0, 0.0, 0.0, 0.0, -u * x, -u * y];
        b[r0] = u;
        a[r1] = [0.0, 0.0, 0.0, x, y, 1.0, -v * x, -v * y];
        b[r1] = v;
    }
    let h = solve_8x8(a, b)?;
    Some([h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7], 1.0])
}

fn sample_bilinear(img: &RgbaImage, sx: f64, sy: f64) -> Rgba<u8> {
    let w = img.width() as i64;
    let h = img.height() as i64;
    let x = sx.clamp(0.0, (w - 1).max(0) as f64);
    let y = sy.clamp(0.0, (h - 1).max(0) as f64);
    let x0 = x.floor() as i64;
    let y0 = y.floor() as i64;
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let fx = x - x0 as f64;
    let fy = y - y0 as f64;

    let p00 = img.get_pixel(x0 as u32, y0 as u32).0;
    let p10 = img.get_pixel(x1 as u32, y0 as u32).0;
    let p01 = img.get_pixel(x0 as u32, y1 as u32).0;
    let p11 = img.get_pixel(x1 as u32, y1 as u32).0;

    let mut out = [0u8; 4];
    for c in 0..4 {
        let top = p00[c] as f64 * (1.0 - fx) + p10[c] as f64 * fx;
        let bot = p01[c] as f64 * (1.0 - fx) + p11[c] as f64 * fx;
        out[c] = (top * (1.0 - fy) + bot * fy).round().clamp(0.0, 255.0) as u8;
    }
    Rgba(out)
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

/// Returns `true` if `quad` is effectively the full frame `[0,0],[1,0],[1,1],[0,1]`.
pub fn is_identity_quad(quad: [[f32; 2]; 4]) -> bool {
    let id = [[0.0f32, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    quad.iter()
        .zip(id.iter())
        .all(|(a, b)| (a[0] - b[0]).abs() < 0.004 && (a[1] - b[1]).abs() < 0.004)
}

/// Applies an `8x8` DLT homography warp to `img` using normalized quad `[TL, TR, BR, BL]`.
/// When `dst_w` or `dst_h` is `0`, output dimensions follow the longest opposing edges.
pub fn warp_perspective_dlt(
    img: &DynamicImage,
    quad_norm: [[f32; 2]; 4],
    dst_w: u32,
    dst_h: u32,
) -> DynamicImage {
    if is_identity_quad(quad_norm) && (dst_w == 0 || dst_h == 0) {
        return img.clone();
    }
    let src_rgba = img.to_rgba8();
    let sw = src_rgba.width().max(1) as f64;
    let sh = src_rgba.height().max(1) as f64;
    let src_pts = [
        [
            quad_norm[0][0] as f64 * (sw - 1.0),
            quad_norm[0][1] as f64 * (sh - 1.0),
        ],
        [
            quad_norm[1][0] as f64 * (sw - 1.0),
            quad_norm[1][1] as f64 * (sh - 1.0),
        ],
        [
            quad_norm[2][0] as f64 * (sw - 1.0),
            quad_norm[2][1] as f64 * (sh - 1.0),
        ],
        [
            quad_norm[3][0] as f64 * (sw - 1.0),
            quad_norm[3][1] as f64 * (sh - 1.0),
        ],
    ];

    let auto_w = dist(src_pts[0], src_pts[1])
        .max(dist(src_pts[3], src_pts[2]))
        .round()
        .max(16.0) as u32;
    let auto_h = dist(src_pts[0], src_pts[3])
        .max(dist(src_pts[1], src_pts[2]))
        .round()
        .max(16.0) as u32;

    let out_w = if dst_w == 0 {
        auto_w.min(6000)
    } else {
        dst_w.clamp(16, 6000)
    };
    let out_h = if dst_h == 0 {
        auto_h.min(6000)
    } else {
        dst_h.clamp(16, 6000)
    };

    let dst_pts = [
        [0.0, 0.0],
        [(out_w - 1) as f64, 0.0],
        [(out_w - 1) as f64, (out_h - 1) as f64],
        [0.0, (out_h - 1) as f64],
    ];
    let Some(h) = compute_homography(src_pts, dst_pts) else {
        return img.clone();
    };

    let mut out = RgbaImage::new(out_w, out_h);
    for y in 0..out_h {
        let yf = y as f64;
        for x in 0..out_w {
            let xf = x as f64;
            let denom = h[6] * xf + h[7] * yf + h[8];
            if denom.abs() < 1e-10 {
                continue;
            }
            let sx = (h[0] * xf + h[1] * yf + h[2]) / denom;
            let sy = (h[3] * xf + h[4] * yf + h[5]) / denom;
            out.put_pixel(x, y, sample_bilinear(&src_rgba, sx, sy));
        }
    }
    DynamicImage::ImageRgba8(out)
}
