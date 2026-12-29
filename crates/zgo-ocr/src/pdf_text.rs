//! Digital PDF probing (page count, signature detection, text vs scan classification)
//! and pure-Rust Unicode text/bbox/image extraction via `pdf_oxide`.

use std::path::Path;

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use lopdf::{Document as LoDocument, Object};
use pdf_oxide::PdfDocument;
use sha2::{Digest, Sha256};

use crate::ir::{BBox, BlockIr, LineIr, OcrPageRaw, PdfProbeResult, SourceKind, WordIr};

/// Checks if a `lopdf::Document` contains digital signature dictionaries (`/Sig` or `/ByteRange`).
pub fn detect_digital_signature(doc: &LoDocument) -> bool {
    for obj in doc.objects.values() {
        if let Object::Dictionary(dict) = obj {
            if let Ok(Object::Name(type_name)) = dict.get(b"Type")
                && type_name == b"Sig"
            {
                return true;
            }
            if dict.has(b"ByteRange") && dict.has(b"Contents") {
                return true;
            }
        }
    }
    false
}

/// Computes SHA-256 hex digest of a file on disk.
pub fn sha256_file_hex(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Không đọc được tệp: {e}"))?;
    Ok(sha256_bytes_hex(&bytes))
}

pub fn sha256_bytes_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn is_text_layer_usable(text: &str) -> bool {
    let mut alpha_num = 0usize;
    let mut bad = 0usize;
    for ch in text.chars() {
        if ch == '\u{FFFD}' {
            bad += 1;
        } else if ch.is_alphanumeric() {
            alpha_num += 1;
        }
    }
    alpha_num >= 24 && (bad == 0 || (bad * 20) < alpha_num)
}

/// Probes a PDF file for page count, encryption, digital signature, and per-page digital/scan routing.
pub fn probe_pdf(path: &Path) -> Result<PdfProbeResult, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Không đọc được PDF: {e}"))?;
    let file_size_bytes = bytes.len() as u64;
    let sha256 = sha256_bytes_hex(&bytes);

    let (page_count, has_sig, is_encrypted) = match LoDocument::load_mem(&bytes) {
        Ok(lo_doc) => {
            let count = lo_doc.get_pages().len() as u32;
            let sig = detect_digital_signature(&lo_doc);
            let enc = lo_doc.is_encrypted();
            (count, sig, enc)
        }
        Err(_) => (0, false, false),
    };

    let mut digital_pages = Vec::new();
    let mut scan_pages = Vec::new();
    let mut resolved_pages = page_count;

    if !is_encrypted && let Ok(doc) = PdfDocument::from_bytes(bytes) {
        let n = doc.page_count().unwrap_or(page_count as usize);
        resolved_pages = n as u32;
        for i in 0..n {
            let txt = doc.extract_text(i).unwrap_or_default();
            if is_text_layer_usable(&txt) {
                digital_pages.push(i as u32);
            } else {
                scan_pages.push(i as u32);
            }
        }
    } else if resolved_pages > 0 {
        scan_pages.extend(0..resolved_pages);
    }

    let source_kind = match (digital_pages.is_empty(), scan_pages.is_empty()) {
        (false, true) => SourceKind::DigitalPdf,
        (true, false) => SourceKind::ScannedPdf,
        (false, false) => SourceKind::MixedPdf,
        (true, true) => SourceKind::ScannedPdf,
    };

    Ok(PdfProbeResult {
        path: path.to_string_lossy().to_string(),
        page_count: resolved_pages,
        has_digital_signature: has_sig,
        is_encrypted,
        source_kind,
        digital_pages,
        scan_pages,
        file_size_bytes,
        sha256,
    })
}

/// Extracts digital text lines, word bboxes, and embedded figures from the requested PDF pages.
/// Coordinates are normalized to `[0.0, 1.0]` with top-left origin.
pub fn extract_digital_pdf_pages(
    path: &Path,
    page_indices: Option<&[u32]>,
) -> Result<Vec<OcrPageRaw>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Không đọc được PDF: {e}"))?;
    let doc =
        PdfDocument::from_bytes(bytes).map_err(|e| format!("Không phân tích được PDF: {e}"))?;
    if doc.is_encrypted() {
        return Err("Tệp PDF có mật khẩu bảo vệ.".into());
    }
    let total = doc
        .page_count()
        .map_err(|e| format!("Không đọc được số trang PDF: {e}"))?;

    let targets: Vec<usize> = match page_indices {
        Some(list) => list
            .iter()
            .map(|&p| p as usize)
            .filter(|&p| p < total)
            .collect(),
        None => (0..total).collect(),
    };

    let mut out = Vec::with_capacity(targets.len());
    for idx in targets {
        let (mx0, my0, mx1, my1) = doc
            .get_page_media_box(idx)
            .unwrap_or((0.0, 0.0, 595.0, 842.0));
        let pw = (mx1 - mx0).abs().max(1.0);
        let ph = (my1 - my0).abs().max(1.0);

        let text_lines = doc.extract_text_lines(idx).unwrap_or_default();
        let mut lines = Vec::with_capacity(text_lines.len());
        let mut joined = String::new();
        for tl in text_lines {
            if tl.text.trim().is_empty() {
                continue;
            }
            joined.push_str(&tl.text);
            joined.push('\n');
            let lb = BBox::from_bottom_left(
                (tl.bbox.x - mx0) / pw,
                (tl.bbox.y - my0) / ph,
                tl.bbox.width / pw,
                tl.bbox.height / ph,
            );
            let words = tl
                .words
                .into_iter()
                .filter(|w| !w.text.trim().is_empty())
                .map(|w| WordIr {
                    bbox: BBox::from_bottom_left(
                        (w.bbox.x - mx0) / pw,
                        (w.bbox.y - my0) / ph,
                        w.bbox.width / pw,
                        w.bbox.height / ph,
                    ),
                    text: w.text,
                    confidence: Some(1.0),
                })
                .collect();
            lines.push(LineIr {
                bbox: lb,
                text: tl.text,
                words,
            });
        }

        let mut warnings = Vec::new();
        if !is_text_layer_usable(&joined) {
            warnings.push("needs_ocr".to_string());
        }

        // Preserve embedded figures with valid bboxes from digital PDFs.
        let mut native_figures = Vec::new();
        if let Ok(imgs) = doc.extract_images(idx) {
            for (fig_i, pdf_img) in imgs.into_iter().take(12).enumerate() {
                if pdf_img.width() < 24 || pdf_img.height() < 24 {
                    continue;
                }
                let fb = if let Some(rect) = pdf_img.bbox() {
                    BBox::from_bottom_left(
                        (rect.x - mx0) / pw,
                        (rect.y - my0) / ph,
                        rect.width / pw,
                        rect.height / ph,
                    )
                } else {
                    BBox::new(0.05, 0.05, 0.5, 0.3)
                };
                if let Ok(png_bytes) = pdf_img.to_png_bytes()
                    && png_bytes.len() <= 4 * 1024 * 1024
                {
                    native_figures.push(BlockIr::Figure {
                        reading_order: 1000 + fig_i as u32,
                        bbox: fb,
                        caption: None,
                        crop_asset_id: Some(format!("p{idx}_fig{fig_i}")),
                        png_base64: Some(BASE64.encode(&png_bytes)),
                    });
                }
            }
        }

        out.push(OcrPageRaw {
            page_index: idx as u32,
            width_px: pw.round() as u32,
            height_px: ph.round() as u32,
            rotation_deg: 0,
            engine_used: "pdf_oxide".to_string(),
            angle_deg: 0.0,
            warnings,
            lines,
            native_tables: native_figures,
        });
    }

    Ok(out)
}
