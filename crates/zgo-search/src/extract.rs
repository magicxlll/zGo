//! Lightweight pure-Rust document text extraction for instant content search.
//!
//! Zero C dependencies (`flate2` uses `rust_backend`). Handles:
//! - Plain text & source code (UTF-8, UTF-16 LE/BE)
//! - HTML / XML / SVG markup stripping with entity decoding
//! - ZIP-based office & ebook formats: DOCX, XLSX, PPTX, ODT/ODS/ODP, EPUB
//! - PDF literal text & `FlateDecode` stream extraction (`BT..ET`, `Tj`/`TJ`)
//! - RTF plain-text stripping

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use flate2::read::{DeflateDecoder, ZlibDecoder};

use crate::filetypes::ContentKind;

/// Maximum raw file size read for content indexing (`4 MiB`).
pub const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;
/// Maximum decompressed bytes read from a single ZIP member (`16 MiB`, zip-bomb guard).
const MAX_MEMBER_BYTES: usize = 16 * 1024 * 1024;
/// Maximum extracted characters stored per document.
pub const MAX_TEXT_CHARS: usize = 32_768;

/// Extracts searchable plain text from `path` according to `kind`, bounded to `max_chars`.
pub fn extract_text(path: &Path, kind: ContentKind, max_chars: usize) -> Option<String> {
    let cap = max_chars.min(MAX_TEXT_CHARS);
    if cap == 0 {
        return None;
    }
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_FILE_BYTES {
        return None;
    }
    let raw = match kind {
        ContentKind::Text => {
            let bytes = std::fs::read(path).ok()?;
            if is_probably_binary(&bytes) {
                return None;
            }
            decode_text_bytes(&bytes)
        }
        ContentKind::Html => {
            let bytes = std::fs::read(path).ok()?;
            let s = decode_text_bytes(&bytes);
            strip_markup(&s, true)
        }
        ContentKind::Rtf => {
            let bytes = std::fs::read(path).ok()?;
            strip_rtf(&decode_text_bytes(&bytes))
        }
        ContentKind::Docx => extract_zip_xml(path, &["word/document.xml"], false)?,
        ContentKind::Xlsx => extract_zip_xml(path, &["xl/sharedstrings.xml"], false)?,
        ContentKind::Pptx => extract_zip_matching(path, "ppt/slides/slide", ".xml")?,
        ContentKind::Odf => extract_zip_xml(path, &["content.xml", "styles.xml"], false)?,
        ContentKind::Epub => extract_zip_matching(path, "", ".xhtml")
            .or_else(|| extract_zip_matching(path, "", ".html"))?,
        ContentKind::Pdf => {
            let bytes = std::fs::read(path).ok()?;
            extract_pdf_text(&bytes)
        }
    };

    let normalized = collapse_whitespace(&raw, cap);
    if normalized.is_empty() {
        None
    } else {
        Some(normalized)
    }
}

fn is_probably_binary(bytes: &[u8]) -> bool {
    let sample = &bytes[..bytes.len().min(512)];
    if sample.starts_with(&[0xFF, 0xFE]) || sample.starts_with(&[0xFE, 0xFF]) {
        return false; // UTF-16 BOM
    }
    sample.contains(&0)
}

fn decode_text_bytes(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(&bytes[3..]).into_owned();
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let units: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let units: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_be_bytes(*c))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    String::from_utf8_lossy(bytes).into_owned()
}

fn collapse_whitespace(s: &str, max_chars: usize) -> String {
    let mut out = String::with_capacity(s.len().min(max_chars));
    let mut prev_ws = true;
    let mut count = 0usize;
    for ch in s.chars() {
        if count >= max_chars {
            break;
        }
        if ch.is_whitespace() || ch.is_control() {
            if !prev_ws {
                out.push(' ');
                prev_ws = true;
                count += 1;
            }
        } else {
            out.push(ch);
            prev_ws = false;
            count += 1;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

fn decode_html_entity(entity: &str) -> Option<char> {
    match entity {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "nbsp" => Some(' '),
        _ => {
            if let Some(hex) = entity
                .strip_prefix("#x")
                .or_else(|| entity.strip_prefix("#X"))
            {
                u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
            } else if let Some(dec) = entity.strip_prefix('#') {
                dec.parse::<u32>().ok().and_then(char::from_u32)
            } else {
                None
            }
        }
    }
}

/// Strips XML/HTML tags (and `<script>`/`<style>` blocks when `skip_scripts` is true).
pub fn strip_markup(src: &str, skip_scripts: bool) -> String {
    let mut out = String::with_capacity(src.len() / 2);
    let bytes = src.as_bytes();
    let mut i = 0usize;
    let mut in_skip: Option<&str> = None;

    while i < bytes.len() {
        if bytes[i] == b'<' {
            let tag_start = i + 1;
            let mut j = tag_start;
            while j < bytes.len() && bytes[j] != b'>' {
                j += 1;
            }
            let tag_raw = &src[tag_start..j.min(src.len())];
            let tag_lower = tag_raw
                .trim_start_matches('/')
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            let is_close = tag_raw.trim_start().starts_with('/');

            if skip_scripts {
                if let Some(skip_tag) = in_skip {
                    if is_close && tag_lower == skip_tag {
                        in_skip = None;
                    }
                    i = (j + 1).min(bytes.len());
                    continue;
                }
                if !is_close && (tag_lower == "script" || tag_lower == "style") {
                    in_skip = Some(if tag_lower == "script" {
                        "script"
                    } else {
                        "style"
                    });
                    i = (j + 1).min(bytes.len());
                    continue;
                }
            }
            if !out.ends_with(' ') {
                out.push(' ');
            }
            i = (j + 1).min(bytes.len());
            continue;
        }

        if in_skip.is_some() {
            i += 1;
            continue;
        }

        if bytes[i] == b'&'
            && let Some(semi_rel) = src[i..src.len().min(i + 12)].find(';')
        {
            let entity = &src[i + 1..i + semi_rel];
            if let Some(ch) = decode_html_entity(entity) {
                out.push(ch);
                i += semi_rel + 1;
                continue;
            }
        }

        if let Some(ch) = src[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

/// Minimal RTF plain-text extractor.
pub fn strip_rtf(src: &str) -> String {
    let mut out = String::with_capacity(src.len() / 2);
    let bytes = src.as_bytes();
    let mut i = 0usize;
    let mut skip_depth = 0usize;
    let mut depth = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => {
                depth += 1;
                i += 1;
            }
            b'}' => {
                if skip_depth == depth {
                    skip_depth = 0;
                }
                depth = depth.saturating_sub(1);
                i += 1;
            }
            b'\\' => {
                i += 1;
                if i >= bytes.len() {
                    break;
                }
                let next = bytes[i];
                if matches!(next, b'\\' | b'{' | b'}') {
                    if skip_depth == 0 {
                        out.push(next as char);
                    }
                    i += 1;
                } else if next == b'\'' && i + 2 < bytes.len() {
                    if skip_depth == 0
                        && let Ok(val) = u8::from_str_radix(&src[i + 1..i + 3], 16)
                    {
                        out.push(val as char);
                    }
                    i += 3;
                } else if next.is_ascii_alphabetic() {
                    let start = i;
                    while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                        i += 1;
                    }
                    let word = &src[start..i];
                    // Consume optional numeric parameter.
                    if i < bytes.len() && bytes[i] == b'-' {
                        i += 1;
                    }
                    while i < bytes.len() && bytes[i].is_ascii_digit() {
                        i += 1;
                    }
                    if i < bytes.len() && bytes[i] == b' ' {
                        i += 1;
                    }
                    if matches!(
                        word,
                        "fonttbl" | "colortbl" | "stylesheet" | "info" | "pict"
                    ) && skip_depth == 0
                    {
                        skip_depth = depth;
                    } else if matches!(word, "par" | "line" | "tab") && skip_depth == 0 {
                        out.push(' ');
                    }
                } else {
                    i += 1;
                }
            }
            b => {
                if skip_depth == 0 && b >= 0x20 {
                    out.push(b as char);
                }
                i += 1;
            }
        }
    }
    out
}

struct ZipEntryMeta {
    name: String,
    method: u16,
    comp_size: usize,
    uncomp_size: usize,
    local_header_offset: u64,
}

fn read_u16_le(b: &[u8], off: usize) -> Option<u16> {
    Some(u16::from_le_bytes([*b.get(off)?, *b.get(off + 1)?]))
}

fn read_u32_le(b: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes([
        *b.get(off)?,
        *b.get(off + 1)?,
        *b.get(off + 2)?,
        *b.get(off + 3)?,
    ]))
}

/// Minimal pure-Rust ZIP central-directory parser (zero external ZIP crate).
fn list_zip_entries(file: &mut File) -> Option<Vec<ZipEntryMeta>> {
    let file_len = file.metadata().ok()?.len();
    if file_len < 22 {
        return None;
    }
    let tail_len = file_len.min(65_557) as usize;
    file.seek(SeekFrom::End(-(tail_len as i64))).ok()?;
    let mut tail = vec![0u8; tail_len];
    file.read_exact(&mut tail).ok()?;

    // Find End of Central Directory signature 0x06054b50 from the end.
    let eocd_pos = (0..=tail.len().saturating_sub(22))
        .rev()
        .find(|&pos| &tail[pos..pos + 4] == b"PK\x05\x06")?;
    let cd_size = read_u32_le(&tail, eocd_pos + 12)? as usize;
    let cd_offset = read_u32_le(&tail, eocd_pos + 16)? as u64;
    if cd_size > MAX_MEMBER_BYTES || cd_offset + cd_size as u64 > file_len {
        return None;
    }

    file.seek(SeekFrom::Start(cd_offset)).ok()?;
    let mut cd = vec![0u8; cd_size];
    file.read_exact(&mut cd).ok()?;

    let mut entries = Vec::new();
    let mut pos = 0usize;
    while pos + 46 <= cd.len() && &cd[pos..pos + 4] == b"PK\x01\x02" {
        let method = read_u16_le(&cd, pos + 10)?;
        let comp_size = read_u32_le(&cd, pos + 20)? as usize;
        let uncomp_size = read_u32_le(&cd, pos + 24)? as usize;
        let name_len = read_u16_le(&cd, pos + 28)? as usize;
        let extra_len = read_u16_le(&cd, pos + 30)? as usize;
        let comment_len = read_u16_le(&cd, pos + 32)? as usize;
        let local_off = read_u32_le(&cd, pos + 42)? as u64;
        let name_start = pos + 46;
        let name_end = name_start + name_len;
        if name_end > cd.len() {
            break;
        }
        let name = String::from_utf8_lossy(&cd[name_start..name_end]).into_owned();
        entries.push(ZipEntryMeta {
            name,
            method,
            comp_size,
            uncomp_size,
            local_header_offset: local_off,
        });
        pos = name_end + extra_len + comment_len;
    }
    Some(entries)
}

fn read_zip_member(file: &mut File, entry: &ZipEntryMeta) -> Option<String> {
    if entry.uncomp_size > MAX_MEMBER_BYTES || entry.comp_size > MAX_MEMBER_BYTES {
        return None;
    }
    file.seek(SeekFrom::Start(entry.local_header_offset)).ok()?;
    let mut lh = [0u8; 30];
    file.read_exact(&mut lh).ok()?;
    if &lh[0..4] != b"PK\x03\x04" {
        return None;
    }
    let name_len = read_u16_le(&lh, 26)? as u64;
    let extra_len = read_u16_le(&lh, 28)? as u64;
    let data_off = entry.local_header_offset + 30 + name_len + extra_len;
    file.seek(SeekFrom::Start(data_off)).ok()?;

    let mut comp = vec![0u8; entry.comp_size];
    file.read_exact(&mut comp).ok()?;

    let decompressed = match entry.method {
        0 => comp, // Store
        8 => {
            // Deflate
            let mut dec = DeflateDecoder::new(&comp[..]).take(MAX_MEMBER_BYTES as u64);
            let mut out = Vec::with_capacity(entry.uncomp_size.min(64 * 1024));
            dec.read_to_end(&mut out).ok()?;
            out
        }
        _ => return None,
    };
    Some(decode_text_bytes(&decompressed))
}

fn extract_zip_xml(path: &Path, exact_names_lower: &[&str], skip_scripts: bool) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let entries = list_zip_entries(&mut file)?;
    let mut combined = String::new();
    for entry in &entries {
        let lower = entry.name.to_ascii_lowercase();
        if exact_names_lower.iter().any(|target| lower == *target)
            && let Some(xml) = read_zip_member(&mut file, entry)
        {
            combined.push(' ');
            combined.push_str(&strip_markup(&xml, skip_scripts));
        }
    }
    if combined.is_empty() {
        None
    } else {
        Some(combined)
    }
}

fn extract_zip_matching(path: &Path, prefix_lower: &str, suffix_lower: &str) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let entries = list_zip_entries(&mut file)?;
    let mut combined = String::new();
    let mut count = 0usize;
    for entry in &entries {
        if count >= 64 || combined.len() >= MAX_TEXT_CHARS * 2 {
            break;
        }
        let lower = entry.name.to_ascii_lowercase();
        if lower.starts_with(prefix_lower)
            && lower.ends_with(suffix_lower)
            && let Some(xml) = read_zip_member(&mut file, entry)
        {
            combined.push(' ');
            combined.push_str(&strip_markup(&xml, true));
            count += 1;
        }
    }
    if combined.is_empty() {
        None
    } else {
        Some(combined)
    }
}

/// Lightweight PDF text extractor scanning literal strings inside `BT..ET` blocks
/// (including `FlateDecode` zlib-compressed content streams).
pub fn extract_pdf_text(bytes: &[u8]) -> String {
    let mut out = String::new();
    extract_pdf_bt_blocks(bytes, &mut out);

    // Also inflate up to 32 zlib-compressed `stream\r?\n...endstream` blocks.
    let mut pos = 0usize;
    let mut streams = 0usize;
    while pos < bytes.len() && streams < 32 && out.len() < MAX_TEXT_CHARS * 2 {
        let Some(rel) = find_bytes(&bytes[pos..], b"stream") else {
            break;
        };
        let mut s_start = pos + rel + 6;
        if s_start < bytes.len() && bytes[s_start] == b'\r' {
            s_start += 1;
        }
        if s_start < bytes.len() && bytes[s_start] == b'\n' {
            s_start += 1;
        } else {
            pos = s_start;
            continue;
        }
        let Some(end_rel) = find_bytes(&bytes[s_start..], b"endstream") else {
            break;
        };
        let s_end = s_start + end_rel;
        let slice = &bytes[s_start..s_end];
        let trimmed = slice
            .strip_suffix(b"\r\n")
            .or_else(|| slice.strip_suffix(b"\n"))
            .unwrap_or(slice);
        // Quick zlib header check (`0x78`).
        if trimmed.len() > 2 && trimmed[0] == 0x78 {
            let mut dec = ZlibDecoder::new(trimmed).take(512 * 1024);
            let mut inflated = Vec::new();
            if dec.read_to_end(&mut inflated).is_ok() {
                extract_pdf_bt_blocks(&inflated, &mut out);
                streams += 1;
            }
        }
        pos = s_end + 9;
    }
    out
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn extract_pdf_bt_blocks(data: &[u8], out: &mut String) {
    let mut i = 0usize;
    while i < data.len() && out.len() < MAX_TEXT_CHARS * 2 {
        let Some(bt_rel) = find_bytes(&data[i..], b"BT") else {
            break;
        };
        let bt = i + bt_rel + 2;
        let Some(et_rel) = find_bytes(&data[bt..], b"ET") else {
            break;
        };
        let block = &data[bt..bt + et_rel];
        let mut j = 0usize;
        while j < block.len() {
            if block[j] == b'(' {
                j += 1;
                let mut depth = 1usize;
                while j < block.len() && depth > 0 {
                    match block[j] {
                        b'\\' if j + 1 < block.len() => {
                            let esc = block[j + 1];
                            match esc {
                                b'n' | b'r' | b't' => out.push(' '),
                                b'(' | b')' | b'\\' => out.push(esc as char),
                                _ => {}
                            }
                            j += 2;
                        }
                        b'(' => {
                            depth += 1;
                            out.push('(');
                            j += 1;
                        }
                        b')' => {
                            depth -= 1;
                            if depth > 0 {
                                out.push(')');
                            }
                            j += 1;
                        }
                        b if (0x20..=0x7E).contains(&b) => {
                            out.push(b as char);
                            j += 1;
                        }
                        _ => {
                            j += 1;
                        }
                    }
                }
                if !out.ends_with(' ') {
                    out.push(' ');
                }
            } else {
                j += 1;
            }
        }
        i = bt + et_rel + 2;
    }
}
