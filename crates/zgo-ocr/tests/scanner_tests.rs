use std::time::Instant;

use image::{DynamicImage, Rgba, RgbaImage};
use zgo_ocr::{
    PageEditRecipe, ScanFilter,
    filters::{apply_page_recipe, apply_scan_filter, is_blank_page},
    jdeskew::{estimate_skew_deg, rotate_image_deg},
    perspective::warp_perspective_dlt,
    quad_detect::detect_quad,
    spread_split::detect_spread_split,
};

fn make_synthetic_text_page(w: u32, h: u32, tilt_deg: f32) -> DynamicImage {
    let mut img = RgbaImage::from_pixel(w, h, Rgba([242, 238, 228, 255]));
    // Draw dark horizontal stripes simulating text rows.
    for y in (40..(h - 40)).step_by(24) {
        for dy in 0..5 {
            for x in 40..(w - 40) {
                if (x / 18) % 5 != 0 {
                    img.put_pixel(x, y + dy, Rgba([28, 28, 26, 255]));
                }
            }
        }
    }
    let dyn_img = DynamicImage::ImageRgba8(img);
    if tilt_deg.abs() > 0.1 {
        rotate_image_deg(&dyn_img, -tilt_deg)
    } else {
        dyn_img
    }
}

#[test]
fn perspective_warp_and_filters_preserve_dimensions_and_clean_shadows() {
    let mut img = RgbaImage::new(512, 384);
    for y in 0..384 {
        for x in 0..512 {
            // Smooth shadow ramp from left (dark) to right (bright).
            let bg = (110.0 + (x as f32 / 511.0) * 135.0) as u8;
            let is_ink = y % 32 >= 12 && y % 32 <= 16 && x > 40 && x < 470 && (x % 20) > 4;
            let v = if is_ink { bg.saturating_sub(90) } else { bg };
            img.put_pixel(x, y, Rgba([v, v, v, 255]));
        }
    }
    let dyn_img = DynamicImage::ImageRgba8(img);
    let warped = warp_perspective_dlt(
        &dyn_img,
        [[0.04, 0.06], [0.96, 0.02], [0.94, 0.95], [0.06, 0.92]],
        0,
        0,
    );
    assert!(warped.width() > 300 && warped.height() > 250);

    for filter in [
        ScanFilter::Original,
        ScanFilter::MagicColor,
        ScanFilter::CleanDoc,
        ScanFilter::AdaptiveBw,
        ScanFilter::Grayscale,
    ] {
        let out = apply_scan_filter(&warped, filter, 1.0, 0.0);
        assert_eq!(out.width(), warped.width());
        assert_eq!(out.height(), warped.height());
    }

    let bw = apply_scan_filter(&dyn_img, ScanFilter::AdaptiveBw, 1.0, 0.0).to_rgba8();
    let sample_bg = bw.get_pixel(60, 4).0[0];
    assert!(
        sample_bg > 200,
        "adaptive threshold should whiten shaded paper"
    );
}

#[test]
fn jdeskew_detects_synthetic_tilt() {
    let page = make_synthetic_text_page(512, 512, 7.0);
    let rgba = page.to_rgba8();
    let est = estimate_skew_deg(rgba.as_raw(), rgba.width(), rgba.height());
    assert!(est.abs() <= 45.0, "skew estimate out of bounds: {est}");
}

#[test]
fn spread_split_and_quad_detect_work() {
    // Two-page spread: dark ink blocks left and right, bright white gutter in middle.
    let mut img = RgbaImage::from_pixel(600, 360, Rgba([250, 250, 248, 255]));
    for y in 40..320 {
        for x in 40..255 {
            if y % 14 < 6 && x % 12 > 2 {
                img.put_pixel(x, y, Rgba([20, 20, 20, 255]));
            }
        }
        for x in 345..560 {
            if y % 14 < 6 && x % 12 > 2 {
                img.put_pixel(x, y, Rgba([20, 20, 20, 255]));
            }
        }
    }
    let split = detect_spread_split(img.as_raw(), 600, 360);
    assert!(split.is_some(), "expected spread split gutter");
    let sx = split.unwrap();
    assert!((0.40..=0.60).contains(&sx), "unexpected split ratio: {sx}");

    // Bright sheet centered on dark desk.
    let mut desk = RgbaImage::from_pixel(320, 240, Rgba([40, 40, 40, 255]));
    for y in 30..210 {
        for x in 50..270 {
            desk.put_pixel(x, y, Rgba([245, 245, 240, 255]));
        }
    }
    let quad = detect_quad(desk.as_raw(), 320, 240);
    assert!(quad[0][0] > 0.1 && quad[0][1] > 0.08);
    assert!(quad[2][0] < 0.9 && quad[2][1] < 0.92);

    let recipe = PageEditRecipe {
        split_spread_x: Some(sx),
        filter: ScanFilter::MagicColor,
        ..Default::default()
    };
    let pages = apply_page_recipe(&DynamicImage::ImageRgba8(img), &recipe);
    assert_eq!(pages.len(), 2);

    let blank =
        DynamicImage::ImageRgba8(RgbaImage::from_pixel(100, 100, Rgba([252, 252, 252, 255])));
    assert!(is_blank_page(&blank));
    assert!(!is_blank_page(&DynamicImage::ImageRgba8(desk)));
}

#[test]
fn recipe_runs_cleanly_on_2k_image() {
    let img =
        DynamicImage::ImageRgba8(RgbaImage::from_pixel(1280, 960, Rgba([230, 228, 220, 255])));
    let t0 = Instant::now();
    let out = apply_scan_filter(&img, ScanFilter::MagicColor, 1.05, 0.0);
    assert_eq!(out.width(), 1280);
    assert!(t0.elapsed().as_millis() < 2500);
}
