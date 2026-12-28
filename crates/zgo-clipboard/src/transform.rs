//! Pure offline text transformations for Super Clipboard items.

use std::collections::HashSet;
use std::sync::OnceLock;

use regex::Regex;
use zgo_core::{CaseMode, convert_clipboard_text};

use crate::model::ClipboardTransform;

fn url_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"https?://[^\s<>"'\)\]]+"#).expect("valid URL extraction regex"))
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16);
            let lo = (bytes[i + 2] as char).to_digit(16);
            if let (Some(h), Some(l)) = (hi, lo) {
                out.push(((h << 4) | l) as u8);
                i += 3;
                continue;
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Applies a pure offline text transform onto `text`.
pub fn apply_transform(text: &str, op: ClipboardTransform) -> String {
    match op {
        ClipboardTransform::Trim => text
            .lines()
            .map(str::trim)
            .collect::<Vec<_>>()
            .join("\n")
            .trim()
            .to_string(),
        ClipboardTransform::SingleLine => text.split_whitespace().collect::<Vec<_>>().join(" "),
        ClipboardTransform::SortLines => {
            let mut lines: Vec<&str> = text.lines().collect();
            lines.sort_by_key(|a| a.to_lowercase());
            lines.join("\n")
        }
        ClipboardTransform::DedupLines => {
            let mut seen = HashSet::new();
            let mut out = Vec::new();
            for line in text.lines() {
                if seen.insert(line.to_string()) {
                    out.push(line);
                }
            }
            out.join("\n")
        }
        ClipboardTransform::Upper => text.to_uppercase(),
        ClipboardTransform::Lower => text.to_lowercase(),
        ClipboardTransform::Title => {
            convert_clipboard_text(text, "Unicode", "Unicode", CaseMode::Title, false)
                .unwrap_or_else(|_| text.to_string())
        }
        ClipboardTransform::StripAccents => {
            convert_clipboard_text(text, "Unicode", "Unicode", CaseMode::Keep, true)
                .unwrap_or_else(|_| zgo_core::fold_vi(text))
        }
        ClipboardTransform::JsonPretty => serde_json::from_str::<serde_json::Value>(text.trim())
            .ok()
            .and_then(|v| serde_json::to_string_pretty(&v).ok())
            .unwrap_or_else(|| text.to_string()),
        ClipboardTransform::UrlDecode => percent_decode(text),
        ClipboardTransform::ExtractUrls => url_regex()
            .find_iter(text)
            .map(|m| m.as_str())
            .collect::<Vec<_>>()
            .join("\n"),
    }
}
