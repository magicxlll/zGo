//! Lightweight pure-Rust 4-corner document quad detector (Phase 1 heuristic).
//! Falls back gracefully to full-frame `[0,0],[1,0],[1,1],[0,1]` when contrast is ambiguous.

/// Detects `[TL, TR, BR, BL]` normalized `[0..1]` document corners from RGBA pixels.
pub fn detect_quad(rgba: &[u8], width: u32, height: u32) -> [[f32; 2]; 4] {
    let identity = [[0.0f32, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    if width < 64 || height < 64 || rgba.len() < (width * height * 4) as usize {
        return identity;
    }

    // Downsample so long side is at most 256 px.
    let scale = (256.0 / width.max(height) as f32).min(1.0);
    let dw = ((width as f32 * scale).round() as usize).max(32);
    let dh = ((height as f32 * scale).round() as usize).max(32);
    let mut gray = vec![0.0f32; dw * dh];
    for y in 0..dh {
        let sy = (y * height as usize / dh).min(height as usize - 1);
        for x in 0..dw {
            let sx = (x * width as usize / dw).min(width as usize - 1);
            let idx = (sy * width as usize + sx) * 4;
            gray[y * dw + x] = 0.299 * rgba[idx] as f32
                + 0.587 * rgba[idx + 1] as f32
                + 0.114 * rgba[idx + 2] as f32;
        }
    }

    // Estimate background luminance from outer border pixels (top/bottom/left/right 3px ring).
    let mut border_sum = 0.0f32;
    let mut border_n = 0usize;
    for y in 0..dh {
        for x in 0..dw {
            if x < 3 || y < 3 || x >= dw - 3 || y >= dh - 3 {
                border_sum += gray[y * dw + x];
                border_n += 1;
            }
        }
    }
    let bg_lum = border_sum / border_n.max(1) as f32;

    // Sample interior luminance; paper must be notably brighter (or strongly contrasting) vs border.
    let mut bright_pts = Vec::<(f32, f32)>::new();
    let thresh = (bg_lum + 34.0).clamp(110.0, 220.0);
    for y in 1..(dh - 1) {
        for x in 1..(dw - 1) {
            let v = gray[y * dw + x];
            if v >= thresh {
                // Only record boundary points (cheap contour approximation).
                let is_edge = gray[y * dw + x - 1] < thresh
                    || gray[y * dw + x + 1] < thresh
                    || gray[(y - 1) * dw + x] < thresh
                    || gray[(y + 1) * dw + x] < thresh;
                if is_edge {
                    bright_pts.push((x as f32 / (dw - 1) as f32, y as f32 / (dh - 1) as f32));
                }
            }
        }
    }

    if bright_pts.len() < 40 {
        return identity;
    }

    // Extreme-value corner fit: TL minimizes x+y, BR maximizes x+y, TR maximizes x-y, BL minimizes x-y.
    let mut tl = bright_pts[0];
    let mut tr = bright_pts[0];
    let mut br = bright_pts[0];
    let mut bl = bright_pts[0];
    let mut min_sum = f32::MAX;
    let mut max_sum = f32::MIN;
    let mut max_diff = f32::MIN;
    let mut min_diff = f32::MAX;

    for &(x, y) in &bright_pts {
        let s = x + y;
        let d = x - y;
        if s < min_sum {
            min_sum = s;
            tl = (x, y);
        }
        if s > max_sum {
            max_sum = s;
            br = (x, y);
        }
        if d > max_diff {
            max_diff = d;
            tr = (x, y);
        }
        if d < min_diff {
            min_diff = d;
            bl = (x, y);
        }
    }

    // Reject degenerate quads covering < 15% area.
    let area = 0.5
        * ((tl.0 * tr.1 - tr.0 * tl.1)
            + (tr.0 * br.1 - br.0 * tr.1)
            + (br.0 * bl.1 - bl.0 * br.1)
            + (bl.0 * tl.1 - tl.0 * bl.1))
            .abs();
    if !(0.15..=0.985).contains(&area) {
        return identity;
    }
    [[tl.0, tl.1], [tr.0, tr.1], [br.0, br.1], [bl.0, bl.1]]
}
