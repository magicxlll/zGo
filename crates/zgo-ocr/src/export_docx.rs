//! 100% pure-Rust OOXML `.docx` exporter built directly on `flate2` (`rust_backend`).
//! Avoids heavyweight C-dep ZIP/compression crates while preserving headings, paragraphs,
//! lists, bordered tables with `gridSpan`/`vMerge`, headers/footers, and embedded figure PNGs.

use std::io::Write;
use std::path::Path;

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use flate2::{Compression, write::DeflateEncoder};

use crate::ir::{BlockIr, DocumentIr, LineIr};

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\u{0009}' | '\u{000A}' | '\u{000D}' => out.push(ch),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

/// Minimal pure-Rust ZIP writer (Deflate via `flate2` `rust_backend`).
struct MiniZip {
    buf: Vec<u8>,
    entries: Vec<(String, u32, u32, u32, u32)>, // name, crc, comp_size, raw_size, local_offset
}

impl MiniZip {
    fn new() -> Self {
        Self {
            buf: Vec::new(),
            entries: Vec::new(),
        }
    }

    fn add_file(&mut self, name: &str, raw: &[u8]) -> Result<(), String> {
        let crc = crc32(raw);
        let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
        enc.write_all(raw).map_err(|e| e.to_string())?;
        let comp = enc.finish().map_err(|e| e.to_string())?;
        let local_offset = self.buf.len() as u32;
        let name_b = name.as_bytes();

        // Local file header
        self.buf.extend_from_slice(&0x0403_4B50u32.to_le_bytes());
        self.buf.extend_from_slice(&20u16.to_le_bytes()); // version needed
        self.buf.extend_from_slice(&0u16.to_le_bytes()); // flags
        self.buf.extend_from_slice(&8u16.to_le_bytes()); // deflate
        self.buf.extend_from_slice(&0u16.to_le_bytes()); // mod time
        self.buf.extend_from_slice(&0u16.to_le_bytes()); // mod date
        self.buf.extend_from_slice(&crc.to_le_bytes());
        self.buf
            .extend_from_slice(&(comp.len() as u32).to_le_bytes());
        self.buf
            .extend_from_slice(&(raw.len() as u32).to_le_bytes());
        self.buf
            .extend_from_slice(&(name_b.len() as u16).to_le_bytes());
        self.buf.extend_from_slice(&0u16.to_le_bytes()); // extra len
        self.buf.extend_from_slice(name_b);
        self.buf.extend_from_slice(&comp);

        self.entries.push((
            name.to_string(),
            crc,
            comp.len() as u32,
            raw.len() as u32,
            local_offset,
        ));
        Ok(())
    }

    fn finish(mut self) -> Vec<u8> {
        let cd_offset = self.buf.len() as u32;
        for (name, crc, comp_sz, raw_sz, local_off) in &self.entries {
            let nb = name.as_bytes();
            self.buf.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
            self.buf.extend_from_slice(&20u16.to_le_bytes());
            self.buf.extend_from_slice(&20u16.to_le_bytes());
            self.buf.extend_from_slice(&0u16.to_le_bytes());
            self.buf.extend_from_slice(&8u16.to_le_bytes());
            self.buf.extend_from_slice(&0u16.to_le_bytes());
            self.buf.extend_from_slice(&0u16.to_le_bytes());
            self.buf.extend_from_slice(&crc.to_le_bytes());
            self.buf.extend_from_slice(&comp_sz.to_le_bytes());
            self.buf.extend_from_slice(&raw_sz.to_le_bytes());
            self.buf.extend_from_slice(&(nb.len() as u16).to_le_bytes());
            self.buf.extend_from_slice(&0u16.to_le_bytes());
            self.buf.extend_from_slice(&0u16.to_le_bytes());
            self.buf.extend_from_slice(&0u16.to_le_bytes());
            self.buf.extend_from_slice(&0u16.to_le_bytes());
            self.buf.extend_from_slice(&0u32.to_le_bytes());
            self.buf.extend_from_slice(&local_off.to_le_bytes());
            self.buf.extend_from_slice(nb);
        }
        let cd_size = self.buf.len() as u32 - cd_offset;
        self.buf.extend_from_slice(&0x0605_4B50u32.to_le_bytes());
        self.buf.extend_from_slice(&0u16.to_le_bytes());
        self.buf.extend_from_slice(&0u16.to_le_bytes());
        self.buf
            .extend_from_slice(&(self.entries.len() as u16).to_le_bytes());
        self.buf
            .extend_from_slice(&(self.entries.len() as u16).to_le_bytes());
        self.buf.extend_from_slice(&cd_size.to_le_bytes());
        self.buf.extend_from_slice(&cd_offset.to_le_bytes());
        self.buf.extend_from_slice(&0u16.to_le_bytes());
        self.buf
    }
}

fn render_lines_text(lines: &[LineIr]) -> String {
    lines
        .iter()
        .map(|l| l.text.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Exports `doc_ir` to an OOXML `.docx` file preserving structure, tables, merge cells, and figures.
pub fn export_docx(doc_ir: &DocumentIr, out_path: &Path) -> Result<(), String> {
    let mut zip = MiniZip::new();
    let mut body = String::new();
    let mut rels = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rIdStyles" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>"#,
    );
    let mut img_counter = 0usize;

    for (p_idx, page) in doc_ir.pages.iter().enumerate() {
        if p_idx > 0 {
            body.push_str(r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#);
        }
        let mut blocks: Vec<&BlockIr> = page.blocks.iter().collect();
        blocks.sort_by_key(|b| b.reading_order());

        for block in blocks {
            match block {
                BlockIr::Heading { level, lines, .. } => {
                    let style = match level {
                        1 => "Heading1",
                        2 => "Heading2",
                        _ => "Heading3",
                    };
                    let txt = xml_escape(&render_lines_text(lines));
                    body.push_str(&format!(
                        r#"<w:p><w:pPr><w:pStyle w:val="{style}"/></w:pPr><w:r><w:t xml:space="preserve">{txt}</w:t></w:r></w:p>"#
                    ));
                }
                BlockIr::Paragraph { lines, .. } => {
                    let txt = xml_escape(&render_lines_text(lines));
                    body.push_str(&format!(
                        r#"<w:p><w:r><w:t xml:space="preserve">{txt}</w:t></w:r></w:p>"#
                    ));
                }
                BlockIr::List { ordered, items, .. } => {
                    for (idx, lines) in items.iter().enumerate() {
                        let prefix = if *ordered {
                            format!("{}. ", idx + 1)
                        } else {
                            "• ".to_string()
                        };
                        let txt = xml_escape(&format!("{prefix}{}", render_lines_text(lines)));
                        body.push_str(&format!(
                            r#"<w:p><w:pPr><w:ind w:left="420"/></w:pPr><w:r><w:t xml:space="preserve">{txt}</w:t></w:r></w:p>"#
                        ));
                    }
                }
                BlockIr::Table {
                    rows, cols, cells, ..
                } => {
                    let rows = (*rows).max(1) as usize;
                    let cols = (*cols).max(1) as usize;
                    body.push_str(
                        r#"<w:tbl><w:tblPr><w:tblBorders><w:top w:val="single" w:sz="4" w:color="C8C5BA"/><w:left w:val="single" w:sz="4" w:color="C8C5BA"/><w:bottom w:val="single" w:sz="4" w:color="C8C5BA"/><w:right w:val="single" w:sz="4" w:color="C8C5BA"/><w:insideH w:val="single" w:sz="4" w:color="E0DDD3"/><w:insideV w:val="single" w:sz="4" w:color="E0DDD3"/></w:tblBorders><w:tblW w:w="9360" w:type="dxa"/></w:tblPr>"#,
                    );
                    let mut vmerge_active = vec![false; cols];
                    for r in 0..rows {
                        body.push_str("<w:tr>");
                        let mut c = 0usize;
                        while c < cols {
                            if let Some(cell) = cells
                                .iter()
                                .find(|cell| cell.row as usize == r && cell.col as usize == c)
                            {
                                let cs = cell.colspan.max(1) as usize;
                                let rs = cell.rowspan.max(1) as usize;
                                let mut tc_pr = String::new();
                                if cs > 1 {
                                    tc_pr.push_str(&format!(r#"<w:gridSpan w:val="{cs}"/>"#));
                                }
                                if rs > 1 {
                                    tc_pr.push_str(r#"<w:vMerge w:val="restart"/>"#);
                                    for slot in
                                        vmerge_active.iter_mut().take((c + cs).min(cols)).skip(c)
                                    {
                                        *slot = true;
                                    }
                                }
                                let bold_open = if r == 0 { "<w:rPr><w:b/></w:rPr>" } else { "" };
                                let txt = xml_escape(&cell.text);
                                body.push_str(&format!(
                                    r#"<w:tc><w:tcPr>{tc_pr}</w:tcPr><w:p><w:r>{bold_open}<w:t xml:space="preserve">{txt}</w:t></w:r></w:p></w:tc>"#
                                ));
                                c += cs;
                            } else if vmerge_active[c] {
                                body.push_str(r#"<w:tc><w:tcPr><w:vMerge/></w:tcPr><w:p/></w:tc>"#);
                                c += 1;
                            } else {
                                body.push_str("<w:tc><w:p/></w:tc>");
                                c += 1;
                            }
                        }
                        body.push_str("</w:tr>");
                    }
                    body.push_str("</w:tbl><w:p/>");
                }
                BlockIr::Figure {
                    caption,
                    png_base64,
                    ..
                } => {
                    if let Some(b64) = png_base64
                        && let Ok(bytes) = BASE64.decode(b64.trim())
                        && let Ok(img) = image::load_from_memory(&bytes)
                    {
                        img_counter += 1;
                        let media_name = format!("media/image{img_counter}.png");
                        let rid = format!("rIdImg{img_counter}");
                        zip.add_file(&format!("word/{media_name}"), &bytes)?;
                        rels.push_str(&format!(
                            r#"<Relationship Id="{rid}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="{media_name}"/>"#
                        ));
                        // Fit width to ~5.6 inches (5_120_640 EMU) preserving aspect ratio.
                        let cx = 5_120_640u64;
                        let cy = (cx * img.height().max(1) as u64 / img.width().max(1) as u64)
                            .clamp(400_000, 7_500_000);
                        body.push_str(&format!(
                            r#"<w:p><w:r><w:drawing><wp:inline xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"><wp:extent cx="{cx}" cy="{cy}"/><wp:docPr id="{img_counter}" name="Figure {img_counter}"/><a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:nvPicPr><pic:cNvPr id="{img_counter}" name="image{img_counter}.png"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="{rid}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#
                        ));
                    }
                    if let Some(cap) = caption
                        && !cap.trim().is_empty()
                    {
                        body.push_str(&format!(
                            r#"<w:p><w:r><w:rPr><w:i/><w:color w:val="5F5E58"/></w:rPr><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
                            xml_escape(cap)
                        ));
                    }
                }
                BlockIr::Header { text, .. } | BlockIr::Footer { text, .. } => {
                    body.push_str(&format!(
                        r#"<w:p><w:r><w:rPr><w:color w:val="5F5E58"/><w:sz w:val="18"/></w:rPr><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
                        xml_escape(text)
                    ));
                }
            }
        }
    }
    rels.push_str("</Relationships>");

    let content_types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Default Extension="png" ContentType="image/png"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
  <Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>
</Types>"#;

    let root_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#;

    let styles = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:rPr><w:rFonts w:ascii="Segoe UI" w:hAnsi="Segoe UI" w:cs="Segoe UI"/><w:sz w:val="22"/></w:rPr></w:style>
  <w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:rPr><w:b/><w:sz w:val="34"/></w:rPr></w:style>
  <w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/><w:rPr><w:b/><w:sz w:val="28"/></w:rPr></w:style>
  <w:style w:type="paragraph" w:styleId="Heading3"><w:name w:val="heading 3"/><w:rPr><w:b/><w:sz w:val="24"/></w:rPr></w:style>
</w:styles>"#;

    let document_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><w:body>{body}<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1080" w:right="1080" w:bottom="1080" w:left="1080"/></w:sectPr></w:body></w:document>"#
    );

    zip.add_file("[Content_Types].xml", content_types.as_bytes())?;
    zip.add_file("_rels/.rels", root_rels.as_bytes())?;
    zip.add_file("word/document.xml", document_xml.as_bytes())?;
    zip.add_file("word/styles.xml", styles.as_bytes())?;
    zip.add_file("word/_rels/document.xml.rels", rels.as_bytes())?;

    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(out_path, zip.finish()).map_err(|e| format!("Không ghi được tệp DOCX: {e}"))
}
