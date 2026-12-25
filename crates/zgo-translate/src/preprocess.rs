//! Pre-translation text cleanup, OCR noise deduplication, and markup stripping.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

fn default_true() -> bool {
    true
}

/// Pre-processing toggles applied before sending text to translation engines.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreprocessConfig {
    #[serde(default = "default_true")]
    pub skip_only_punctuation: bool,
    #[serde(default = "default_true")]
    pub strip_markup_tags: bool,
    #[serde(default)]
    pub dedup_repeated_chars: bool,
    #[serde(default)]
    pub dedup_repeated_phrases: bool,
    #[serde(default = "default_true")]
    pub normalize_whitespace: bool,
}

impl Default for PreprocessConfig {
    fn default() -> Self {
        Self {
            skip_only_punctuation: true,
            strip_markup_tags: true,
            dedup_repeated_chars: false,
            dedup_repeated_phrases: false,
            normalize_whitespace: true,
        }
    }
}

/// Applies configured cleanup steps. Returns `None` if nothing meaningful remains to translate.
pub fn preprocess_text(raw: &str, cfg: &PreprocessConfig) -> Option<String> {
    let mut text = raw.replace("\r\n", "\n").replace('\r', "\n");
    if text.trim().is_empty() {
        return None;
    }

    if cfg.strip_markup_tags {
        text = strip_angle_tags(&text);
        text = strip_brace_tags(&text);
    }

    let mut lines = Vec::new();
    for line in text.lines() {
        let mut s = line.to_string();
        if cfg.dedup_repeated_chars && !s.is_empty() {
            s = collapse_repeated_chars(&s);
        }
        if cfg.dedup_repeated_phrases && !s.is_empty() {
            s = collapse_repeated_phrases(&s);
        }
        if cfg.normalize_whitespace {
            s = collapse_horizontal_whitespace(&s);
        } else {
            s = s.trim().to_string();
        }
        if !s.is_empty() {
            lines.push(s);
        }
    }

    if lines.is_empty() {
        return None;
    }

    let joined = lines.join("\n");
    if cfg.skip_only_punctuation && is_only_punctuation_or_space(&joined) {
        return None;
    }
    Some(joined)
}

fn is_only_punctuation_or_space(s: &str) -> bool {
    !s.chars().any(|c| c.is_alphanumeric())
}

fn collapse_horizontal_whitespace(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = false;
    for ch in s.trim().chars() {
        if ch.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    out
}

/// Removes `<tag ...>` markup fragments cleanly while preserving math/code comparisons like `x < 10 and y > 2`.
fn strip_angle_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '<' {
            let looks_like_tag = chars
                .peek()
                .is_some_and(|next| next.is_ascii_alphabetic() || matches!(next, '/' | '!'));
            if !looks_like_tag {
                out.push(ch);
                continue;
            }
            let mut inner = String::new();
            let mut closed = false;
            for next in chars.by_ref() {
                if next == '>' {
                    closed = true;
                    break;
                }
                if next == '\n' {
                    break;
                }
                inner.push(next);
            }
            if !closed {
                out.push('<');
                out.push_str(&inner);
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// Removes `{...}` control tags while keeping inner text for `{tag}...{/tag}` or `{text:ruby}`.
fn strip_brace_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '{' {
            let mut inner = String::new();
            let mut closed = false;
            for next in chars.by_ref() {
                if next == '}' {
                    closed = true;
                    break;
                }
                inner.push(next);
            }
            if !closed {
                out.push('{');
                out.push_str(&inner);
            } else if !inner.starts_with('/') {
                if let Some((left, _)) = inner.split_once(':') {
                    // Keep ruby base text in `{base:reading}` style tags.
                    if !left.trim().is_empty() && !left.contains(' ') && !left.contains('=') {
                        out.push_str(left);
                    }
                } else if let Some((left, _)) = inner.split_once('/')
                    && !left.trim().is_empty()
                    && !left.contains(' ')
                    && !left.contains('=')
                {
                    out.push_str(left);
                }
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// Collapses uniform character duplication noise (e.g. `"HHeeelllloo"` / `"HHeelloo"` -> `"Hello"`
/// / `"Helo"`), mirroring LunaTranslator's `_2_f` auto-detection mode.
fn collapse_repeated_chars(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    if chars.len() < 4 {
        return line.to_string();
    }

    let mut run_counts: HashMap<usize, usize> = HashMap::new();
    let mut cur = chars[0];
    let mut run_len = 1usize;
    for &ch in &chars[1..] {
        if ch == cur {
            run_len += 1;
        } else {
            *run_counts.entry(run_len).or_insert(0) += 1;
            cur = ch;
            run_len = 1;
        }
    }
    *run_counts.entry(run_len).or_insert(0) += 1;

    let Some(&max_freq) = run_counts.values().max() else {
        return line.to_string();
    };
    let mut modal: Vec<usize> = run_counts
        .into_iter()
        .filter_map(|(len, freq)| (freq == max_freq).then_some(len))
        .collect();
    modal.sort_unstable();
    let repeat_times = if modal[0] == 1 && modal.len() > 1 {
        modal[1]
    } else {
        modal[0]
    };
    if repeat_times < 2 {
        return line.to_string();
    }

    let mut out = String::with_capacity(line.len());
    let mut i = 0usize;
    while i < chars.len() {
        out.push(chars[i]);
        let end = i + repeat_times;
        if end <= chars.len() && chars[i..end].iter().all(|&c| c == chars[i]) {
            i = end;
        } else {
            i += 1;
        }
    }
    out
}

/// Collapses exact whole-line repetitions (e.g. `"abcabc"` -> `"abc"`) and adjacent repeated
/// substrings (length >= 2), mirroring LunaTranslator's `_3_f` and `_3_2`.
fn collapse_repeated_phrases(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let len = chars.len();
    if len < 4 {
        return line.to_string();
    }

    // Whole-line periodic repetition check.
    for times in (2..=len).rev() {
        if len.is_multiple_of(times) {
            let period = len / times;
            if period >= 2
                && (1..times).all(|t| chars[0..period] == chars[t * period..(t + 1) * period])
            {
                return chars[0..period].iter().collect();
            }
        }
    }

    // Adjacent repeated phrase check (`_3_2` simplified).
    let mut out = String::with_capacity(line.len());
    let mut idx = 0usize;
    let mut last_chunk: Option<&[char]> = None;
    while idx < len {
        let remaining = len - idx;
        let mut matched_period = None;
        let max_p = remaining / 2;
        for p in (2..=max_p).rev() {
            if chars[idx..idx + p] == chars[idx + p..idx + 2 * p] {
                matched_period = Some(p);
                break;
            }
        }
        if let Some(p) = matched_period {
            let chunk = &chars[idx..idx + p];
            if last_chunk != Some(chunk) {
                for &c in chunk {
                    out.push(c);
                }
                last_chunk = Some(chunk);
            }
            idx += p;
        } else {
            out.push(chars[idx]);
            last_chunk = None;
            idx += 1;
        }
    }
    out
}
