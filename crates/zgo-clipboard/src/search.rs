//! Fuzzy (typo-tolerant), Vietnamese diacritic-insensitive, `#tag`, and bounded regex search.

use regex::RegexBuilder;

use crate::model::{ClipEntry, ClipboardQuery};

const MAX_REGEX_BYTES: usize = 256 * 1024;

/// Compiled search matcher for a single `ClipboardQuery`.
pub struct CompiledMatcher {
    tags: Vec<String>,
    text_query: String,
    folded_tokens: Vec<String>,
    regex: Option<regex::Regex>,
    pub regex_error: Option<String>,
}

impl CompiledMatcher {
    pub fn compile(query: &ClipboardQuery) -> Self {
        let mut tags = Vec::new();
        let mut free_parts = Vec::new();

        if !query.tag.trim().is_empty() {
            tags.push(query.tag.trim().trim_start_matches('#').to_lowercase());
        }

        let raw = query.query.trim();
        if query.use_regex {
            if raw.is_empty() {
                return Self {
                    tags,
                    text_query: String::new(),
                    folded_tokens: Vec::new(),
                    regex: None,
                    regex_error: None,
                };
            }
            match RegexBuilder::new(raw)
                .size_limit(MAX_REGEX_BYTES)
                .case_insensitive(true)
                .build()
            {
                Ok(re) => {
                    return Self {
                        tags,
                        text_query: raw.to_string(),
                        folded_tokens: Vec::new(),
                        regex: Some(re),
                        regex_error: None,
                    };
                }
                Err(err) => {
                    return Self {
                        tags,
                        text_query: raw.to_string(),
                        folded_tokens: Vec::new(),
                        regex: None,
                        regex_error: Some(err.to_string()),
                    };
                }
            }
        }

        for part in raw.split_whitespace() {
            if let Some(tag) = part.strip_prefix('#') {
                if !tag.is_empty() {
                    tags.push(tag.to_lowercase());
                }
            } else {
                free_parts.push(part);
            }
        }

        let text_query = free_parts.join(" ");
        let folded_tokens = free_parts
            .into_iter()
            .map(|p| zgo_core::fold_vi(p).to_lowercase())
            .filter(|s| !s.is_empty())
            .collect();

        Self {
            tags,
            text_query,
            folded_tokens,
            regex: None,
            regex_error: None,
        }
    }

    pub fn matches(&self, entry: &ClipEntry, kind_filter: &str, app_filter: &str) -> bool {
        if self.regex_error.is_some() {
            return false;
        }
        match kind_filter {
            "" | "all" => {}
            "pinned" => {
                if !entry.pinned {
                    return false;
                }
            }
            other => {
                let kind_slug = match entry.kind {
                    crate::model::ClipKind::Text => "text",
                    crate::model::ClipKind::Link => "link",
                    crate::model::ClipKind::Code => "code",
                    crate::model::ClipKind::Image => "image",
                };
                if kind_slug != other {
                    return false;
                }
            }
        }

        if !app_filter.is_empty() && !entry.source_app.eq_ignore_ascii_case(app_filter) {
            return false;
        }

        for required_tag in &self.tags {
            if !entry
                .tags
                .iter()
                .any(|t| t.to_lowercase().contains(required_tag))
            {
                return false;
            }
        }

        if let Some(re) = &self.regex {
            return re.is_match(&entry.text)
                || re.is_match(&entry.note)
                || re.is_match(&entry.source_app)
                || entry.tags.iter().any(|t| re.is_match(t));
        }

        if self.folded_tokens.is_empty() {
            return true;
        }

        let _ = &self.text_query;
        let haystack = format!(
            "{} {} {} {}",
            zgo_core::fold_vi(&entry.text).to_lowercase(),
            zgo_core::fold_vi(&entry.note).to_lowercase(),
            zgo_core::fold_vi(&entry.tags.join(" ")).to_lowercase(),
            entry.source_app.to_lowercase(),
        );
        let words: Vec<&str> = haystack
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .collect();

        self.folded_tokens.iter().all(|tok| {
            if haystack.contains(tok) {
                return true;
            }
            // Typo-tolerant: allow edit distance 1 for tokens of length >= 4.
            if tok.chars().count() >= 4
                && words.iter().any(|w| {
                    w.len().abs_diff(tok.len()) <= 1 && is_edit_distance_at_most_one(w, tok)
                })
            {
                return true;
            }
            // Subsequence match for compact abbreviations (length >= 3).
            tok.chars().count() >= 3 && is_subsequence(tok, &haystack)
        })
    }
}

fn is_subsequence(needle: &str, haystack: &str) -> bool {
    let mut n_iter = needle.chars();
    let Some(mut cur) = n_iter.next() else {
        return true;
    };
    for h in haystack.chars() {
        if h == cur {
            if let Some(next) = n_iter.next() {
                cur = next;
            } else {
                return true;
            }
        }
    }
    false
}

fn is_edit_distance_at_most_one(a: &str, b: &str) -> bool {
    let ac: Vec<char> = a.chars().collect();
    let bc: Vec<char> = b.chars().collect();
    if ac.len().abs_diff(bc.len()) > 1 {
        return false;
    }
    let (short, long) = if ac.len() <= bc.len() {
        (&ac, &bc)
    } else {
        (&bc, &ac)
    };
    let mut i = 0;
    let mut j = 0;
    let mut edits = 0;
    while i < short.len() && j < long.len() {
        if short[i] == long[j] {
            i += 1;
            j += 1;
        } else {
            edits += 1;
            if edits > 1 {
                return false;
            }
            // Allow single adjacent transposition (Damerau-Levenshtein distance 1).
            if short.len() == long.len()
                && i + 1 < short.len()
                && short[i] == long[j + 1]
                && short[i + 1] == long[j]
            {
                i += 2;
                j += 2;
                continue;
            }
            if short.len() == long.len() {
                i += 1;
            }
            j += 1;
        }
    }
    edits + (long.len() - j) + (short.len() - i) <= 1
}
