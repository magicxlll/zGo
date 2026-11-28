//! Static compile-time FST Vietnamese dictionaries (`vi-DauMoi`, `vi-DauCu`) and spell-check helpers.

use std::collections::HashSet;
use std::sync::OnceLock;

use fst::Set;

static VI_DAUMOI_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/vi_daumoi.fst"));
static VI_DAUCU_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/vi_daucu.fst"));

static VI_DAUMOI_FST: OnceLock<Set<&'static [u8]>> = OnceLock::new();
static VI_DAUCU_FST: OnceLock<Set<&'static [u8]>> = OnceLock::new();

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DictionaryStyle {
    #[default]
    DauMoi,
    DauCu,
}

#[inline]
fn daumoi_set() -> &'static Set<&'static [u8]> {
    VI_DAUMOI_FST.get_or_init(|| Set::new(VI_DAUMOI_BYTES).expect("embedded vi_daumoi.fst valid"))
}

#[inline]
fn daucu_set() -> &'static Set<&'static [u8]> {
    VI_DAUCU_FST.get_or_init(|| Set::new(VI_DAUCU_BYTES).expect("embedded vi_daucu.fst valid"))
}

/// Optional mutable per-user dictionary words (never persisted by `zgo-core` itself).
#[derive(Debug, Clone, Default)]
pub struct UserDictionary {
    words: HashSet<String>,
}

impl UserDictionary {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, word: &str) {
        let lower = word.trim().to_lowercase();
        if !lower.is_empty() {
            self.words.insert(lower);
        }
    }

    pub fn contains_lowercase(&self, lower: &str) -> bool {
        self.words.contains(lower)
    }

    pub fn len(&self) -> usize {
        self.words.len()
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }
}

/// Checks if a word exists in the embedded Hunspell FST dictionary for `style`,
/// or in the optional `user_dict`, using a reusable scratch buffer to avoid heap allocations.
pub fn contains_word(
    word: &str,
    style: DictionaryStyle,
    user_dict: Option<&UserDictionary>,
    scratch: &mut String,
) -> bool {
    scratch.clear();
    for ch in word.trim().chars() {
        for lc in ch.to_lowercase() {
            scratch.push(lc);
        }
    }
    if scratch.is_empty() {
        return false;
    }
    if let Some(ud) = user_dict {
        if ud.contains_lowercase(scratch) {
            return true;
        }
    }
    let set = match style {
        DictionaryStyle::DauMoi => daumoi_set(),
        DictionaryStyle::DauCu => daucu_set(),
    };
    set.contains(scratch.as_bytes())
}

/// Convenience allocation-free helper (for cold/test paths).
pub fn contains_word_alloc(word: &str, style: DictionaryStyle) -> bool {
    let mut scratch = String::with_capacity(word.len());
    contains_word(word, style, None, &mut scratch)
}

/// Number of words in the selected embedded dictionary.
pub fn dictionary_len(style: DictionaryStyle) -> usize {
    match style {
        DictionaryStyle::DauMoi => daumoi_set().len(),
        DictionaryStyle::DauCu => daucu_set().len(),
    }
}

/// Checks whether an all-uppercase abbreviation contains `'Đ'` (e.g., `ĐH`, `BĐVN`).
pub fn is_default_d_stroke_abbreviation(word: &str) -> bool {
    let mut count = 0usize;
    let mut has_d_stroke = false;
    for ch in word.chars() {
        count += 1;
        if !ch.is_alphabetic() || !ch.is_uppercase() {
            return false;
        }
        if ch == 'Đ' {
            has_d_stroke = true;
        }
    }
    count >= 2 && has_d_stroke
}

/// Checks whether an all-uppercase abbreviation starts with any marked Vietnamese uppercase letter (e.g., `ƯC`, `ÔT`, `ĐK`, `ÁB`).
pub fn is_uppercase_vietnamese_marked_abbreviation(word: &str) -> bool {
    let mut chars = word.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    let is_first_marked = first == 'Đ' || !first.is_ascii();
    if !is_first_marked || !first.is_alphabetic() || !first.is_uppercase() {
        return false;
    }
    let mut count = 1usize;
    for ch in chars {
        count += 1;
        if !ch.is_alphabetic() || !ch.is_uppercase() {
            return false;
        }
    }
    count >= 2
}
