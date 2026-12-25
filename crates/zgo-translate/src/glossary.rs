//! Glossary term protection (`ZX..Z` placeholders) and post-translation error-fix rules.

use serde::{Deserialize, Serialize};

/// Fixed terminology rule enforced across both traditional and AI translation engines.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GlossaryEntry {
    pub src: String,
    pub dst: String,
    #[serde(default)]
    pub info: String,
    #[serde(default)]
    pub case_sensitive: bool,
    #[serde(default)]
    pub whole_word: bool,
}

/// Post-translation find/replace fix rule.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorFixRule {
    pub find: String,
    pub replace: String,
    #[serde(default)]
    pub case_sensitive: bool,
}

/// Generates opaque ASCII placeholders matching the `ZX<letters>Z` convention (`ZXBZ`, `ZXCZ`, ...).
fn make_placeholder(index: usize) -> String {
    const ALPHA: &[u8] = b"BCDEFGHIJKLMNOPQRSTUVWXYZ"; // 25 letters (avoids 'A' ambiguity)
    let mut n = index;
    let mut body = Vec::new();
    loop {
        body.push(ALPHA[n % ALPHA.len()] as char);
        n /= ALPHA.len();
        if n == 0 {
            break;
        }
        n -= 1;
    }
    body.reverse();
    let code: String = body.into_iter().collect();
    format!("ZX{code}Z")
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn find_match_range(
    haystack: &str,
    needle: &str,
    case_sensitive: bool,
    whole_word: bool,
) -> Option<(usize, usize)> {
    if needle.is_empty() {
        return None;
    }
    let hay_lower;
    let nee_lower;
    let (h, n) = if case_sensitive {
        (haystack, needle)
    } else {
        hay_lower = haystack.to_lowercase();
        nee_lower = needle.to_lowercase();
        (hay_lower.as_str(), nee_lower.as_str())
    };

    // Guard against Unicode lowercase byte-length drift by matching via char indices when needed.
    if h.len() == haystack.len() && n.len() == needle.len() {
        let mut search_from = 0usize;
        while let Some(rel) = h[search_from..].find(n) {
            let start = search_from + rel;
            let end = start + n.len();
            if !whole_word {
                return Some((start, end));
            }
            let left_ok = haystack[..start]
                .chars()
                .next_back()
                .is_none_or(|c| !is_word_char(c));
            let right_ok = haystack[end..]
                .chars()
                .next()
                .is_none_or(|c| !is_word_char(c));
            if left_ok && right_ok {
                return Some((start, end));
            }
            let step = haystack[start..].chars().next().map_or(1, char::len_utf8);
            search_from = start + step;
        }
        return None;
    }

    let hay_chars: Vec<(usize, char)> = haystack.char_indices().collect();
    let nee_chars: Vec<char> = needle.chars().collect();
    if nee_chars.is_empty() || nee_chars.len() > hay_chars.len() {
        return None;
    }
    for i in 0..=(hay_chars.len() - nee_chars.len()) {
        let matched = nee_chars.iter().enumerate().all(|(k, &nc)| {
            let hc = hay_chars[i + k].1;
            if case_sensitive {
                hc == nc
            } else {
                hc.to_lowercase().eq(nc.to_lowercase())
            }
        });
        if !matched {
            continue;
        }
        let start = hay_chars[i].0;
        let end = if i + nee_chars.len() < hay_chars.len() {
            hay_chars[i + nee_chars.len()].0
        } else {
            haystack.len()
        };
        if !whole_word {
            return Some((start, end));
        }
        let left_ok = haystack[..start]
            .chars()
            .next_back()
            .is_none_or(|c| !is_word_char(c));
        let right_ok = haystack[end..]
            .chars()
            .next()
            .is_none_or(|c| !is_word_char(c));
        if left_ok && right_ok {
            return Some((start, end));
        }
    }
    None
}

fn replace_all(
    text: &str,
    needle: &str,
    replacement: &str,
    case_sensitive: bool,
    whole_word: bool,
) -> (String, bool) {
    if needle.is_empty() {
        return (text.to_string(), false);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut replaced = false;
    while let Some((start, end)) = find_match_range(rest, needle, case_sensitive, whole_word) {
        out.push_str(&rest[..start]);
        out.push_str(replacement);
        rest = &rest[end..];
        replaced = true;
    }
    if !replaced {
        return (text.to_string(), false);
    }
    out.push_str(rest);
    (out, true)
}

/// Replaces matching glossary terms with opaque `ZX..Z` placeholders for machine translators
/// and returns `(masked_text, placeholder_to_dst, matched_entries)`.
pub fn protect_terms(
    text: &str,
    glossary: &[GlossaryEntry],
) -> (String, Vec<(String, String)>, Vec<GlossaryEntry>) {
    let mut current = text.to_string();
    let mut placeholders = Vec::new();
    let mut matched = Vec::new();

    // Sort longest source terms first so multi-word phrases win over substrings.
    let mut ordered: Vec<&GlossaryEntry> = glossary
        .iter()
        .filter(|e| !e.src.trim().is_empty())
        .collect();
    ordered.sort_by_key(|b| std::cmp::Reverse(b.src.chars().count()));

    for entry in ordered {
        let src = entry.src.trim();
        let dst = entry.dst.trim();
        if dst.is_empty() {
            // Still record matching note-only entries for AI prompts.
            if find_match_range(&current, src, entry.case_sensitive, entry.whole_word).is_some() {
                matched.push(entry.clone());
            }
            continue;
        }
        let ph = make_placeholder(placeholders.len());
        let (next, did_replace) =
            replace_all(&current, src, &ph, entry.case_sensitive, entry.whole_word);
        if did_replace {
            current = next;
            placeholders.push((ph, dst.to_string()));
            matched.push(entry.clone());
        }
    }

    (current, placeholders, matched)
}

/// Restores `ZX..Z` placeholders case-insensitively inside translated output.
pub fn restore_terms(text: &str, placeholders: &[(String, String)]) -> String {
    let mut current = text.to_string();
    for (ph, dst) in placeholders {
        let (next, _) = replace_all(&current, ph, dst, false, false);
        current = next;
    }
    current
}

/// Applies ordered post-translation error-fix replacement rules.
pub fn apply_error_fixes(text: &str, rules: &[ErrorFixRule]) -> String {
    let mut current = text.to_string();
    for rule in rules {
        if rule.find.is_empty() {
            continue;
        }
        let (next, _) = replace_all(
            &current,
            &rule.find,
            &rule.replace,
            rule.case_sensitive,
            false,
        );
        current = next;
    }
    current
}
