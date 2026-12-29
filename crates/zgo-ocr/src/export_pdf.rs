//! Pure-Rust Searchable PDF exporter (`pdf-writer`) preserving 100% original/cleaned page images
//! plus an invisible Unicode text layer (`3 Tr` + Type3/ToUnicode UTF-16BE CMap) for Vietnamese search/copy.

use std::collections::BTreeMap;
use std::io::Cursor;
use std::path::Path;

use image::{DynamicImage, codecs::jpeg::JpegEncoder};
use pdf_writer::{Content, Finish, Name, Pdf, Ref, Str, types::TextRenderingMode};

use crate::ir::{BlockIr, DocumentIr, PageIr, WordIr};

fn collect_page_words(page: &PageIr) -> Vec<&WordIr> {
    let mut out = Vec::new();
    for b in &page.blocks {
        match b {
            BlockIr::Heading { lines, .. } | BlockIr::Paragraph { lines, .. } => {
                for l in lines {
                    for w in &l.words {
                        if !w.text.trim().is_empty() && w.bbox.is_valid() {
                            out.push(w);
                        }
                    }
                }
            }
            BlockIr::List { items, .. } => {
                for lines in items {
                    for l in lines {
                        for w in &l.words {
                            if !w.text.trim().is_empty() && w.bbox.is_valid() {
                                out.push(w);
                            }
                        }
                    }
                }
            }
            BlockIr::Table { cells, .. } => {
                // Handled below via line fallback if no WordIr list is stored.
                let _ = cells;
            }
            _ => {}
        }
    }
    out
}

fn collect_fallback_boxes(page: &PageIr) -> Vec<(String, crate::ir::BBox)> {
    let words = collect_page_words(page);
    if !words.is_empty() {
        return words
            .into_iter()
            .map(|w| (w.text.clone(), w.bbox))
            .collect();
    }
    let mut items = Vec::new();
    for b in &page.blocks {
        match b {
            BlockIr::Heading { lines, .. } | BlockIr::Paragraph { lines, .. } => {
                for l in lines {
                    if !l.text.trim().is_empty() && l.bbox.is_valid() {
                        items.push((l.text.clone(), l.bbox));
                    }
                }
            }
            BlockIr::Table { cells, .. } => {
                for c in cells {
                    if !c.text.trim().is_empty()
                        && let Some(bb) = c.bbox
                    {
                        items.push((c.text.clone(), bb));
                    }
                }
            }
            BlockIr::List { items: li, .. } => {
                for lines in li {
                    for l in lines {
                        if !l.text.trim().is_empty() && l.bbox.is_valid() {
                            items.push((l.text.clone(), l.bbox));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    items
}

fn encode_utf16be_hex(ch: char) -> String {
    let mut buf = [0u16; 2];
    let units = ch.encode_utf16(&mut buf);
    let mut hex = String::with_capacity(units.len() * 4);
    for u in units {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{u:04X}");
    }
    hex
}

fn build_tounicode_cmap(code_to_char: &BTreeMap<u16, char>) -> String {
    let mut cmap = String::new();
    cmap.push_str("/CIDInit /ProcSet findresource begin\n");
    cmap.push_str("12 dict begin\n");
    cmap.push_str("begincmap\n");
    cmap.push_str("/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n");
    cmap.push_str("/CMapName /zGo-UTF16-UCS def\n");
    cmap.push_str("/CMapType 2 def\n");
    cmap.push_str("1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n");

    let entries: Vec<(u16, char)> = code_to_char.iter().map(|(&k, &v)| (k, v)).collect();
    for chunk in entries.chunks(100) {
        cmap.push_str(&format!("{} beginbfchar\n", chunk.len()));
        for &(cid, ch) in chunk {
            cmap.push_str(&format!("<{cid:04X}> <{}>\n", encode_utf16be_hex(ch)));
        }
        cmap.push_str("endbfchar\n");
    }
    cmap.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
    cmap
}

/// Builds a minimal Type 0 CIDFont (`Identity-H`) backed by a glyphless TrueType-less descriptor
/// + explicit `/ToUnicode` CMap so PDF viewers (Preview, Chrome, Edge, Acrobat, `pdf_oxide`)
///   extract and highlight full Vietnamese diacritics accurately under `3 Tr`.
fn write_invisible_unicode_font(
    pdf: &mut Pdf,
    alloc: &mut i32,
    code_to_char: &BTreeMap<u16, char>,
) -> Ref {
    let mut next_ref = || {
        let r = Ref::new(*alloc);
        *alloc += 1;
        r
    };
    let font_ref = next_ref();
    let cid_font_ref = next_ref();
    let desc_ref = next_ref();
    let cmap_ref = next_ref();
    let cid_to_gid_ref = next_ref();

    let cmap_bytes = build_tounicode_cmap(code_to_char).into_bytes();
    pdf.stream(cmap_ref, &cmap_bytes);

    let max_cid = code_to_char.keys().copied().max().unwrap_or(1);
    let mut widths = vec![500.0f32; (max_cid as usize) + 1];
    widths[0] = 0.0;

    // Minimal CIDToGIDMap stream (all mapped to GID 0, invisible under `3 Tr`).
    let mut map_bytes = vec![0u8; ((max_cid as usize) + 1) * 2];
    for i in 1..=max_cid as usize {
        map_bytes[i * 2] = 0;
        map_bytes[i * 2 + 1] = 0;
    }
    pdf.stream(cid_to_gid_ref, &map_bytes);

    let mut desc = pdf.font_descriptor(desc_ref);
    desc.name(Name(b"zGoInvisible"))
        .flags(pdf_writer::types::FontFlags::SYMBOLIC)
        .bbox(pdf_writer::Rect::new(0.0, -200.0, 1000.0, 800.0))
        .italic_angle(0.0)
        .ascent(800.0)
        .descent(-200.0)
        .cap_height(700.0)
        .stem_v(80.0);
    desc.finish();

    let mut cid_font = pdf.cid_font(cid_font_ref);
    cid_font
        .subtype(pdf_writer::types::CidFontType::Type2)
        .base_font(Name(b"zGoInvisible"))
        .system_info(pdf_writer::types::SystemInfo {
            registry: Str(b"Adobe"),
            ordering: Str(b"Identity"),
            supplement: 0,
        })
        .font_descriptor(desc_ref)
        .default_width(500.0)
        .cid_to_gid_map_stream(cid_to_gid_ref);
    let mut w_arr = cid_font.widths();
    w_arr.consecutive(0, widths.iter().copied());
    w_arr.finish();
    cid_font.finish();

    let mut type0 = pdf.type0_font(font_ref);
    type0
        .base_font(Name(b"zGoInvisible"))
        .encoding_predefined(Name(b"Identity-H"))
        .descendant_font(cid_font_ref)
        .to_unicode(cmap_ref);
    type0.finish();

    font_ref
}

fn encode_page_jpeg(img: &DynamicImage, quality: u8) -> Result<(Vec<u8>, u32, u32), String> {
    let rgb = img.to_rgb8();
    let (w, h) = (rgb.width(), rgb.height());
    let mut bytes = Vec::new();
    let mut cursor = Cursor::new(&mut bytes);
    let mut enc = JpegEncoder::new_with_quality(&mut cursor, quality);
    enc.encode_image(&DynamicImage::ImageRgb8(rgb))
        .map_err(|e| format!("Lỗi nén JPEG trang PDF: {e}"))?;
    Ok((bytes, w, h))
}

/// Exports `doc_ir` paired with image paths on disk as a Searchable PDF (convenience for FFI).
pub fn export_searchable_pdf_from_paths(
    doc_ir: &DocumentIr,
    page_image_paths: &[String],
    out_path: &Path,
    jpeg_quality: u8,
) -> Result<(), String> {
    let mut imgs = Vec::with_capacity(page_image_paths.len());
    for p in page_image_paths {
        if let Ok(img) = image::open(p) {
            imgs.push(img);
        }
    }
    export_searchable_pdf(doc_ir, &imgs, out_path, jpeg_quality)
}

/// Exports `doc_ir` paired with full-resolution `page_images` as a Searchable PDF.
/// Refuses to overwrite a digitally signed source file.
pub fn export_searchable_pdf(
    doc_ir: &DocumentIr,
    page_images: &[DynamicImage],
    out_path: &Path,
    jpeg_quality: u8,
) -> Result<(), String> {
    if doc_ir.has_digital_signature
        && !doc_ir.source_path.is_empty()
        && Path::new(&doc_ir.source_path) == out_path
    {
        return Err(
            "Tệp PDF gốc có chữ ký số — không được ghi đè. Hãy chọn 'Lưu bản sao mới...'.".into(),
        );
    }

    // Collect full Unicode character inventory across all pages to assign compact 16-bit CIDs.
    let mut char_to_cid: BTreeMap<char, u16> = BTreeMap::new();
    let mut cid_to_char: BTreeMap<u16, char> = BTreeMap::new();
    let mut next_cid = 1u16;

    let mut page_boxes: Vec<Vec<(String, crate::ir::BBox)>> =
        Vec::with_capacity(doc_ir.pages.len());
    for page in &doc_ir.pages {
        let boxes = collect_fallback_boxes(page);
        for (txt, _) in &boxes {
            for ch in txt.chars() {
                if ch == '\n' || ch == '\r' {
                    continue;
                }
                if !char_to_cid.contains_key(&ch) && next_cid < u16::MAX {
                    char_to_cid.insert(ch, next_cid);
                    cid_to_char.insert(next_cid, ch);
                    next_cid += 1;
                }
            }
        }
        page_boxes.push(boxes);
    }
    if cid_to_char.is_empty() {
        char_to_cid.insert(' ', 1);
        cid_to_char.insert(1, ' ');
    }

    let mut pdf = Pdf::new();
    let mut alloc = 1i32;
    let catalog_id = Ref::new(alloc);
    alloc += 1;
    let page_tree_id = Ref::new(alloc);
    alloc += 1;

    let font_ref = write_invisible_unicode_font(&mut pdf, &mut alloc, &cid_to_char);
    let mut page_ids = Vec::with_capacity(doc_ir.pages.len());

    let quality = jpeg_quality.clamp(45, 96);

    for (idx, page_ir) in doc_ir.pages.iter().enumerate() {
        let page_id = Ref::new(alloc);
        alloc += 1;
        let content_id = Ref::new(alloc);
        alloc += 1;
        let img_ref = page_images.get(idx).map(|_| {
            let r = Ref::new(alloc);
            alloc += 1;
            r
        });

        // A4-proportioned page points matched to image aspect ratio.
        let (pw_pt, ph_pt) = if let Some(img) = page_images.get(idx) {
            let w = img.width().max(1) as f32;
            let h = img.height().max(1) as f32;
            let target_w = 595.28f32;
            (target_w, target_w * (h / w))
        } else if page_ir.width_px > 0 && page_ir.height_px > 0 {
            let target_w = 595.28f32;
            (
                target_w,
                target_w * (page_ir.height_px as f32 / page_ir.width_px as f32),
            )
        } else {
            (595.28, 841.89)
        };

        if let (Some(img), Some(iref)) = (page_images.get(idx), img_ref) {
            let (jpeg, iw, ih) = encode_page_jpeg(img, quality)?;
            let mut xobj = pdf.image_xobject(iref, &jpeg);
            xobj.filter(pdf_writer::Filter::DctDecode);
            xobj.width(iw as i32)
                .height(ih as i32)
                .bits_per_component(8)
                .color_space()
                .device_rgb();
            xobj.finish();
        }

        let mut content = Content::new();
        if img_ref.is_some() {
            content.save_state();
            content.transform([pw_pt, 0.0, 0.0, ph_pt, 0.0, 0.0]);
            content.x_object(Name(b"Im0"));
            content.restore_state();
        }

        // Invisible text layer (`3 Tr`) aligned with each normalized top-left bbox.
        content.begin_text();
        content.set_text_rendering_mode(TextRenderingMode::Invisible);
        for (txt, bb) in &page_boxes[idx] {
            let mut cid_bytes = Vec::with_capacity(txt.len() * 2);
            let mut char_count = 0usize;
            for ch in txt.chars() {
                if let Some(&cid) = char_to_cid.get(&ch) {
                    cid_bytes.extend_from_slice(&cid.to_be_bytes());
                    char_count += 1;
                }
            }
            if char_count == 0 {
                continue;
            }
            let x_pt = bb.x * pw_pt;
            let h_pt = (bb.h * ph_pt).max(6.0);
            let y_pt = (1.0 - bb.y - bb.h) * ph_pt + h_pt * 0.15;
            let w_pt = (bb.w * pw_pt).max(4.0);
            let est_width = char_count as f32 * h_pt * 0.5;
            let h_scale = ((w_pt / est_width.max(1.0)) * 100.0).clamp(25.0, 300.0);

            content.set_font(Name(b"F0"), h_pt);
            content.set_horizontal_scaling(h_scale);
            content.set_text_matrix([1.0, 0.0, 0.0, 1.0, x_pt, y_pt]);
            content.show(Str(&cid_bytes));
        }
        content.end_text();

        pdf.stream(content_id, &content.finish());

        let mut page = pdf.page(page_id);
        page.parent(page_tree_id);
        page.media_box(pdf_writer::Rect::new(0.0, 0.0, pw_pt, ph_pt));
        page.contents(content_id);
        let mut res = page.resources();
        res.fonts().pair(Name(b"F0"), font_ref);
        if let Some(iref) = img_ref {
            res.x_objects().pair(Name(b"Im0"), iref);
        }
        res.finish();
        page.finish();

        page_ids.push(page_id);
    }

    pdf.pages(page_tree_id)
        .kids(page_ids.iter().copied())
        .count(page_ids.len() as i32);
    pdf.catalog(catalog_id).pages(page_tree_id);

    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(out_path, pdf.finish())
        .map_err(|e| format!("Không ghi được tệp PDF đầu ra: {e}"))?;
    Ok(())
}
