use ngosen_bamboo::typing;
use serde::{Deserialize, Serialize};

use crate::config::CaseMode;
use crate::error::CoreError;
use crate::lexicon::{fold_vi, is_known_english_word};
use crate::syllable::is_valid_vn_syllable;

/// Target unit when triggering smart-case transformation from the typing cursor (without selection).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SmartCaseTarget {
    Word,
    Sentence,
}

impl SmartCaseTarget {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Word => "word",
            Self::Sentence => "sentence",
        }
    }
}

/// Target letter-case transformation mode for smart selection case cycling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SmartCaseMode {
    Upper,
    Lower,
    Title,
}

impl SmartCaseMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Upper => "upper",
            Self::Lower => "lower",
            Self::Title => "title",
        }
    }

    pub fn from_slug(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "upper" => Some(Self::Upper),
            "lower" => Some(Self::Lower),
            "title" => Some(Self::Title),
            _ => None,
        }
    }
}

/// Curated unambiguous technical, file, standard, business, and Vietnamese administrative acronyms.
/// Ambiguous common VN/EN words (e.g. `CO`, `DA`, `DO`, `IT`, `IN`, `IS`, `AN`, `BA`, `LED`, `RAM`,
/// `PIN`, `BAR`, `CAP`, `NET`, `WEB`, `WIN`, `APP`, `DOC`, `ZIP`, `PRO`, `MAX`, `MIN`) are omitted
/// on purpose so they are only kept uppercase when deliberately capitalized in mixed-case text.
const SMART_CASE_ACRONYMS: &[&str] = &[
    // File & media formats
    "PDF", "DOCX", "XLSX", "PPTX", "CSV", "JSON", "XML", "YAML", "HTML", "CSS", "SVG", "PNG", "JPG",
    "JPEG", "WEBP", "GIF", // Software / IT / Hardware
    "API", "SDK", "CLI", "GUI", "UI", "UX", "URL", "URI", "HTTP", "HTTPS", "SSH", "FTP", "TCP",
    "UDP", "IP", "DNS", "VPN", "SSL", "TLS", "SQL", "JWT", "OCR", "TTS", "AI", "ML", "LLM", "GPU",
    "CPU", "ROM", "SSD", "HDD", "USB", "HDMI", "WIFI", "OTA", "IDE", "OS", "VM", "WASM", "EOF",
    "UTF", "ASCII", "RGB", "RGBA", "CMYK", "DPI", "FPS", "CAD", "BIM", "CNC", "PLC", "HVAC", "MEP",
    "OLED", "LCD", "UPS", "PCB", "NFC", "BLE", "GPS", "RFID", "ERP", "CRM", "KPI", "OKR", "SLA",
    "SOP", "ROI", "CEO", "CTO", "CFO", "COO", "SRE",
    // Materials, construction & engineering
    "SUS", "AL", "RC", "PVC", "UPVC", "HDPE", "PPR", "ABS", "PTFE", "FRP", "GRP", "CFRP", "AHU",
    "FCU", "VRF", "VRV", "BMS", "CCTV", "PCCC", "TCVN", "QCVN", "ASTM", "ASME", "ANSI", "DIN",
    "JIS", "IEC", "IEEE", "NFPA", "ASHRAE", "AISC", "ACI", "AASHTO", "OSHA", "FCC", "ROHS", "GMP",
    "HACCP", "BOQ", "BOM", "RFQ", "RFP", "CQ", "NDT", "WPS", "PQR", "NCR", "RFI", "ITP", "HSE",
    "EHS", "QAQC", // Trade, finance & currencies
    "FOB", "CIF", "EXW", "DDP", "LCL", "FCL", "AWB", "VAT", "GTGT", "TNCN", "TNDN", "USD", "VND",
    "EUR", "JPY", "GBP", "CNY", "KRW", "SGD", "AUD", "CHF", "HKD", "ISO",
    // Vietnamese contracts, organizations & administrative codes
    "HĐMB", "HDMB", "HĐLĐ", "HDLD", "HĐKT", "HDKT", "HĐTC", "HDTC", "HĐTV", "HDTV", "HĐQT", "HDQT",
    "HĐND", "HDND", "UBND", "TNHH", "JSC", "LLC", "LTD", "MST", "CCCD", "CMND", "BHXH", "BHYT",
    "BHTN", "KCN", "KCX", "KĐT", "QLDA", "BQLDA", "TVGS", "TVTK", "CĐT", "CDT", "GPMB", "GPXD",
    "CNQSDĐ", "GCN", "GCNQSDĐ", "BBBG", "BBNT", "BBKT", "TKCS", "TKBVTC", "BVTC", "HSMT", "HSDT",
    "TMĐT", "VNĐ", "TPHCM", "BĐS", "CNTT", "XNK", "MKT", "TGĐ", "PTGĐ", "PGĐ", "KTS", "PGS", "CLB",
    "THPT", "THCS", // International bodies
    "ASEAN", "NATO", "USA", "UK", "EU", "WTO", "UNESCO", "UNICEF",
];

const SHORT_ONOMATOPOEIA: &[&str] = &["hmm", "shh", "brr", "psst", "nth"];
const SLASH_AMP_PAIRS: &[&str] = &["co/cq", "c/o", "r&d", "q&a"];

/// Returns all charset names supported by the underlying converter (`"Unicode"` first).
pub fn charset_names() -> Vec<String> {
    typing::charset_names()
}

/// Converts text between two charsets, optionally changing letter case or stripping diacritics.
pub fn convert_clipboard_text(
    text: &str,
    from: &str,
    to: &str,
    case_mode: CaseMode,
    strip_diacritics: bool,
) -> Result<String, CoreError> {
    typing::convert_text(text, from, to, case_mode.as_bamboo_case(), strip_diacritics).ok_or_else(
        || {
            CoreError::ConvertFailed(format!(
                "unsupported charset conversion: from={from:?}, to={to:?}"
            ))
        },
    )
}

fn is_ascii_vowel(c: char) -> bool {
    matches!(c, 'a' | 'e' | 'i' | 'o' | 'u' | 'y')
}

fn has_accented_vn_vowel(lower: &str) -> bool {
    lower.chars().any(|c| {
        matches!(
            c,
            'à' | 'á'
                | 'ả'
                | 'ã'
                | 'ạ'
                | 'ă'
                | 'ằ'
                | 'ắ'
                | 'ẳ'
                | 'ẵ'
                | 'ặ'
                | 'â'
                | 'ầ'
                | 'ấ'
                | 'ẩ'
                | 'ẫ'
                | 'ậ'
                | 'è'
                | 'é'
                | 'ẻ'
                | 'ẽ'
                | 'ẹ'
                | 'ê'
                | 'ề'
                | 'ế'
                | 'ể'
                | 'ễ'
                | 'ệ'
                | 'ì'
                | 'í'
                | 'ỉ'
                | 'ĩ'
                | 'ị'
                | 'ò'
                | 'ó'
                | 'ỏ'
                | 'õ'
                | 'ọ'
                | 'ô'
                | 'ồ'
                | 'ố'
                | 'ổ'
                | 'ỗ'
                | 'ộ'
                | 'ơ'
                | 'ờ'
                | 'ớ'
                | 'ở'
                | 'ỡ'
                | 'ợ'
                | 'ù'
                | 'ú'
                | 'ủ'
                | 'ũ'
                | 'ụ'
                | 'ư'
                | 'ừ'
                | 'ứ'
                | 'ử'
                | 'ữ'
                | 'ự'
                | 'ỳ'
                | 'ý'
                | 'ỷ'
                | 'ỹ'
                | 'ỵ'
        )
    })
}

fn is_token_all_upper(token: &str) -> bool {
    let mut has_alpha = false;
    for ch in token.chars() {
        if ch.is_alphabetic() {
            has_alpha = true;
            if ch.is_lowercase() {
                return false;
            }
        }
    }
    has_alpha
}

fn should_keep_upper(token: &str, text_is_all_upper: bool) -> bool {
    let mut has_alpha = false;
    let mut has_digit = false;
    let mut char_len = 0usize;
    for ch in token.chars() {
        char_len += 1;
        if ch.is_alphabetic() {
            has_alpha = true;
        } else if ch.is_ascii_digit() {
            has_digit = true;
        }
    }
    if !has_alpha {
        return false;
    }

    // Rule A: Alphanumeric code (e.g. SUS304, SS400, B25, M10, A4, 3D, CO2, DN50, CB300V).
    if has_digit {
        return true;
    }

    let upper = token.to_uppercase();
    // Rule B: Curated unambiguous acronym whitelist.
    if SMART_CASE_ACRONYMS.contains(&upper.as_str()) {
        return true;
    }

    let lower = token.to_lowercase();
    let folded = fold_vi(&lower);
    let vowel_count = folded.chars().filter(|&c| is_ascii_vowel(c)).count();

    // Rule C: Pure-letter consonant-only / zero-vowel abbreviation (e.g. PDF, HĐMB, RC, PVC, TNHH).
    if (2..=10).contains(&char_len)
        && vowel_count == 0
        && !SHORT_ONOMATOPOEIA.contains(&lower.as_str())
    {
        return true;
    }

    // Rule D: Unknown non-Vietnamese, non-English abbreviation.
    let is_vn = is_valid_vn_syllable(&lower);
    let is_en = is_known_english_word(&lower);
    let has_accent_vowel = has_accented_vn_vowel(&lower);
    if !is_vn && !is_en && !has_accent_vowel {
        if (2..=3).contains(&char_len) {
            return true;
        }
        if (4..=6).contains(&char_len) && vowel_count <= 1 {
            return true;
        }
    }

    // Rule E: Preserve deliberate unaccented uppercase acronyms in mixed-case sentences (e.g. LED, RAM, IT, CO).
    !text_is_all_upper
        && (2..=6).contains(&char_len)
        && is_token_all_upper(token)
        && !has_accent_vowel
}

fn to_title_token(token: &str) -> String {
    let mut chars = token.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out = String::with_capacity(token.len());
    out.extend(first.to_uppercase());
    for ch in chars {
        out.extend(ch.to_lowercase());
    }
    out
}

fn split_tokens(text: &str) -> Vec<(bool, &str)> {
    let mut parts = Vec::new();
    let mut start = 0usize;
    let mut current_is_word: Option<bool> = None;
    for (idx, ch) in text.char_indices() {
        let is_word = ch.is_alphanumeric();
        match current_is_word {
            None => {
                start = idx;
                current_is_word = Some(is_word);
            }
            Some(prev) if prev != is_word => {
                parts.push((prev, &text[start..idx]));
                start = idx;
                current_is_word = Some(is_word);
            }
            _ => {}
        }
    }
    if let Some(is_word) = current_is_word {
        parts.push((is_word, &text[start..]));
    }
    parts
}

fn is_slash_amp_pair(a: &str, sep: &str, b: &str) -> bool {
    if sep != "/" && sep != "&" {
        return false;
    }
    let mut combined = String::with_capacity(a.len() + sep.len() + b.len());
    combined.push_str(&a.to_lowercase());
    combined.push_str(sep);
    combined.push_str(&b.to_lowercase());
    SLASH_AMP_PAIRS.contains(&combined.as_str())
}

fn is_text_all_upper(text: &str) -> bool {
    let mut has_alpha = false;
    for ch in text.chars() {
        if ch.is_alphabetic() {
            has_alpha = true;
            if ch.is_lowercase() {
                return false;
            }
        }
    }
    has_alpha
}

/// Converts `text` to the requested [`SmartCaseMode`], preserving technical acronyms,
/// consonant-only abbreviations, and alphanumeric codes in UPPERCASE for `Lower` and `Title`.
pub fn convert_smart_case(text: &str, mode: SmartCaseMode) -> String {
    if text.is_empty() {
        return String::new();
    }
    let text_all_upper = is_text_all_upper(text);
    let tokens = split_tokens(text);
    let mut out = String::with_capacity(text.len());
    let mut i = 0;

    while i < tokens.len() {
        if i + 2 < tokens.len()
            && tokens[i].0
            && !tokens[i + 1].0
            && tokens[i + 2].0
            && is_slash_amp_pair(tokens[i].1, tokens[i + 1].1, tokens[i + 2].1)
        {
            out.push_str(&tokens[i].1.to_uppercase());
            out.push_str(tokens[i + 1].1);
            out.push_str(&tokens[i + 2].1.to_uppercase());
            i += 3;
            continue;
        }

        let (is_word, slice) = tokens[i];
        if !is_word {
            out.push_str(slice);
        } else {
            match mode {
                SmartCaseMode::Upper => out.push_str(&slice.to_uppercase()),
                SmartCaseMode::Lower => {
                    if should_keep_upper(slice, text_all_upper) {
                        out.push_str(&slice.to_uppercase());
                    } else {
                        out.push_str(&slice.to_lowercase());
                    }
                }
                SmartCaseMode::Title => {
                    if should_keep_upper(slice, text_all_upper) {
                        out.push_str(&slice.to_uppercase());
                    } else {
                        out.push_str(&to_title_token(slice));
                    }
                }
            }
        }
        i += 1;
    }

    out
}

/// Picks the next [`SmartCaseMode`] when cycling on a selection (`Upper -> Lower -> Title -> Upper`).
pub fn next_smart_case_mode(text: &str, prev: Option<SmartCaseMode>) -> SmartCaseMode {
    match prev {
        Some(SmartCaseMode::Upper) => SmartCaseMode::Lower,
        Some(SmartCaseMode::Lower) => SmartCaseMode::Title,
        Some(SmartCaseMode::Title) => SmartCaseMode::Upper,
        None => {
            let text_all_upper = is_text_all_upper(text);
            let tokens = split_tokens(text);
            let mut saw_normal_alpha = false;
            let mut all_normal_upper = true;
            let mut i = 0;

            while i < tokens.len() {
                if i + 2 < tokens.len()
                    && tokens[i].0
                    && !tokens[i + 1].0
                    && tokens[i + 2].0
                    && is_slash_amp_pair(tokens[i].1, tokens[i + 1].1, tokens[i + 2].1)
                {
                    i += 3;
                    continue;
                }
                let (is_word, slice) = tokens[i];
                if is_word
                    && slice.chars().any(char::is_alphabetic)
                    && !should_keep_upper(slice, text_all_upper)
                {
                    saw_normal_alpha = true;
                    if !is_token_all_upper(slice) {
                        all_normal_upper = false;
                        break;
                    }
                }
                i += 1;
            }

            if saw_normal_alpha && all_normal_upper {
                SmartCaseMode::Lower
            } else {
                SmartCaseMode::Upper
            }
        }
    }
}

/// Computes the next smart-case transformation and returns `(converted_text, applied_mode)`.
pub fn cycle_smart_case(text: &str, prev: Option<SmartCaseMode>) -> (String, SmartCaseMode) {
    let mode = next_smart_case_mode(text, prev);
    (convert_smart_case(text, mode), mode)
}

fn is_horizontal_ws(ch: char) -> bool {
    matches!(ch, ' ' | '\t')
}

fn is_sentence_terminator(ch: char) -> bool {
    matches!(ch, '.' | '!' | '?' | '\n' | '\r')
}

/// Finds the word or sentence range immediately before the caret for typing-time smart case.
///
/// - When `before_cursor` ends with horizontal whitespace (`' '` / `'\t'`), targets **only the
///   current sentence** before that whitespace (stopping at `.`, `!`, `?` followed by whitespace,
///   or at a line break — decimals like `3.5` and versions like `v0.0.19` stay inside the sentence).
///   Returns `None` right after a sentence terminator (`"Hôm nay. "`) or empty line so normal
///   capital `'A'` typing at the start of a new sentence is never interrupted.
/// - Otherwise (caret immediately at the end of a word), targets that word.
///
/// Returns `(start_byte, end_byte, kind)` inside `before_cursor`, excluding trailing whitespace.
pub fn find_smart_case_range(before_cursor: &str) -> Option<(usize, usize, SmartCaseTarget)> {
    if before_cursor.is_empty() {
        return None;
    }

    let trimmed = before_cursor.trim_end_matches(is_horizontal_ws);
    if trimmed.is_empty() {
        return None;
    }

    let had_trailing_ws = trimmed.len() < before_cursor.len();
    if had_trailing_ws {
        let last_ch = trimmed.chars().next_back()?;
        if is_sentence_terminator(last_ch) {
            return None;
        }

        // Scan backwards to find the boundary of the current sentence only.
        let mut sentence_start = 0usize;
        let mut prev_ws = false;
        for (idx, ch) in trimmed.char_indices().rev() {
            if matches!(ch, '\n' | '\r') {
                sentence_start = idx + ch.len_utf8();
                break;
            }
            if matches!(ch, '.' | '!' | '?') && prev_ws {
                sentence_start = idx + ch.len_utf8();
                break;
            }
            prev_ws = is_horizontal_ws(ch);
        }

        while sentence_start < trimmed.len() {
            let Some(ch) = trimmed[sentence_start..].chars().next() else {
                break;
            };
            if is_horizontal_ws(ch) {
                sentence_start += ch.len_utf8();
            } else {
                break;
            }
        }

        let candidate = &trimmed[sentence_start..];
        if candidate.chars().any(char::is_alphabetic) {
            Some((sentence_start, trimmed.len(), SmartCaseTarget::Sentence))
        } else {
            None
        }
    } else {
        let last_ch = trimmed.chars().next_back()?;
        if !(last_ch.is_alphanumeric() || last_ch == '_') {
            return None;
        }
        let mut word_start = trimmed.len();
        for (idx, ch) in trimmed.char_indices().rev() {
            if ch.is_alphanumeric() || ch == '_' {
                word_start = idx;
            } else {
                break;
            }
        }
        let candidate = &trimmed[word_start..];
        if candidate.chars().any(char::is_alphabetic) {
            Some((word_start, trimmed.len(), SmartCaseTarget::Word))
        } else {
            None
        }
    }
}
