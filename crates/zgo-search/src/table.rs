//! Struct-of-arrays in-memory file & content table with relevance scoring and snippet building.
//!
//! Adapted from the MIT-licensed `anything` search architecture (`prash-p/anything`).

use std::collections::HashSet;
use std::ops::Range;

use serde::{Deserialize, Serialize};

use crate::filetypes::{ContentKind, FileCategory, classify_extension, extension_of};
use crate::query::{Atom, AtomKind, ParsedQuery, Scope, SearchMode, glob_matches};
use crate::text::{
    damerau_levenshtein_is_1, fold_search, fold_search_into, format_size, is_word_char,
};
use crate::usage::UsageTracker;

/// Flag bits on search hits.
pub const HIT_NAME: u8 = 1;
pub const HIT_CONTENT: u8 = 2;

/// Single search result returned to UI callers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SearchHitDto {
    pub path: String,
    pub name: String,
    pub parent: String,
    pub category: String,
    pub category_label: String,
    pub size_bytes: u64,
    pub size_display: String,
    pub modified_secs: i64,
    pub is_dir: bool,
    pub matched_name: bool,
    pub matched_content: bool,
    pub score: f32,
    pub snippet: String,
}

/// Entry metadata stored in flat struct-of-arrays layout.
#[derive(Clone, Debug)]
struct EntryMeta {
    name_range: Range<usize>,
    key_range: Range<usize>,
    dir_idx: u32,
    size: u64,
    modified_secs: i64,
    category: FileCategory,
    ext_lower: String,
    content_kind: Option<ContentKind>,
    content_range: Option<Range<usize>>,
    /// Range of the accent-folded text in `content_keys` (its length differs from the raw text).
    content_key_range: Option<Range<usize>>,
    is_dir: bool,
}

/// Borrowed view of one entry, used by the index cache and incremental rescans.
pub(crate) struct Row<'a> {
    pub dir_idx: u32,
    pub name: &'a str,
    pub size: u64,
    pub modified_secs: i64,
    pub is_dir: bool,
    pub content: Option<&'a str>,
}

#[derive(Clone, Debug)]
struct DirEntry {
    path: String,
    key: String,
}

/// Flat-arena in-memory file & content table.
#[derive(Default)]
pub struct FileTable {
    names: String,
    keys: String,
    contents: String,
    content_keys: String,
    dirs: Vec<DirEntry>,
    entries: Vec<EntryMeta>,
    vocab: HashSet<String>,
    pub indexed_contents_count: usize,
}

impl FileTable {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn clear(&mut self) {
        self.names.clear();
        self.keys.clear();
        self.contents.clear();
        self.content_keys.clear();
        self.dirs.clear();
        self.entries.clear();
        self.vocab.clear();
        self.indexed_contents_count = 0;
    }

    pub fn push_dir(&mut self, path: String) -> u32 {
        let key = fold_search(&path);
        let idx = self.dirs.len() as u32;
        self.dirs.push(DirEntry { path, key });
        idx
    }

    pub fn push_entry(
        &mut self,
        dir_idx: u32,
        name: &str,
        size: u64,
        modified_secs: i64,
        is_dir: bool,
        content_text: Option<&str>,
    ) {
        let name_start = self.names.len();
        self.names.push_str(name);
        let name_range = name_start..self.names.len();

        let folded_name = fold_search(name);
        let key_start = self.keys.len();
        self.keys.push_str(&folded_name);
        let key_range = key_start..self.keys.len();

        // Populate lightweight vocabulary (words len >= 4) for zero-hit fuzzy suggestions.
        if self.vocab.len() < 12_000 {
            for tok in folded_name.split(|c: char| !is_word_char(c)) {
                if tok.len() >= 4 && tok.len() <= 24 && tok.is_ascii() {
                    self.vocab.insert(tok.to_string());
                }
            }
        }

        let (category, ext_lower, content_kind) = if is_dir {
            (FileCategory::Folder, String::new(), None)
        } else {
            let ext = extension_of(name).to_ascii_lowercase();
            let (cat, kind) = classify_extension(&ext);
            (cat, ext, kind)
        };

        let (content_range, content_key_range) = match content_text {
            Some(text) if !text.is_empty() => {
                let start = self.contents.len();
                self.contents.push_str(text);
                let key_start = self.content_keys.len();
                fold_search_into(text, &mut self.content_keys);
                self.indexed_contents_count += 1;
                (
                    Some(start..self.contents.len()),
                    Some(key_start..self.content_keys.len()),
                )
            }
            _ => (None, None),
        };

        self.entries.push(EntryMeta {
            name_range,
            key_range,
            dir_idx,
            size,
            modified_secs,
            category,
            ext_lower,
            content_kind,
            content_range,
            content_key_range,
            is_dir,
        });
    }

    pub(crate) fn dir_paths(&self) -> impl Iterator<Item = &str> {
        self.dirs.iter().map(|d| d.path.as_str())
    }

    pub(crate) fn rows(&self) -> impl Iterator<Item = Row<'_>> {
        self.entries.iter().map(|e| Row {
            dir_idx: e.dir_idx,
            name: &self.names[e.name_range.clone()],
            size: e.size,
            modified_secs: e.modified_secs,
            is_dir: e.is_dir,
            content: self.entry_content(e),
        })
    }

    /// Returns the entry's raw content for snippets.
    fn entry_content(&self, entry: &EntryMeta) -> Option<&str> {
        entry
            .content_range
            .as_ref()
            .and_then(|r| self.contents.get(r.clone()))
    }

    fn full_path(&self, entry: &EntryMeta) -> String {
        let dir = &self.dirs[entry.dir_idx as usize].path;
        let name = &self.names[entry.name_range.clone()];
        if dir.ends_with('/') || dir.ends_with('\\') {
            format!("{dir}{name}")
        } else {
            let sep = if dir.contains('\\') { '\\' } else { '/' };
            format!("{dir}{sep}{name}")
        }
    }

    /// Scores how well a folded term matches a folded file name (matching `anything::matcher`).
    fn name_match_quality(name_key: &str, ext_lower: &str, term: &str) -> f32 {
        if name_key == term {
            return 100.0;
        }
        if !ext_lower.is_empty()
            && let Some(stem) = name_key.strip_suffix(&format!(".{ext_lower}"))
            && stem == term
        {
            return 95.0;
        }
        if name_key.starts_with(term) {
            return 80.0;
        }
        if let Some(pos) = name_key.find(term) {
            let prev_ok = pos == 0
                || !name_key[..pos]
                    .chars()
                    .next_back()
                    .is_some_and(is_word_char);
            if prev_ok {
                return 60.0;
            }
            return 40.0;
        }
        0.0
    }

    fn eval_atom(
        &self,
        entry: &EntryMeta,
        name_key: &str,
        dir_key: &str,
        content_folded: Option<&str>,
        atom: &Atom,
        mode: SearchMode,
    ) -> (bool, u8, f32) {
        let (matched, flags, score) = match &atom.kind {
            AtomKind::Text { text, scope, .. } => match scope {
                Scope::Name => {
                    let q = Self::name_match_quality(name_key, &entry.ext_lower, text);
                    (q > 0.0, if q > 0.0 { HIT_NAME } else { 0 }, q)
                }
                Scope::Folder => {
                    let hit = dir_key.contains(text.as_str());
                    (
                        hit,
                        if hit { HIT_NAME } else { 0 },
                        if hit { 35.0 } else { 0.0 },
                    )
                }
                Scope::Path => {
                    let hit = name_key.contains(text.as_str()) || dir_key.contains(text.as_str());
                    let q = Self::name_match_quality(name_key, &entry.ext_lower, text).max(25.0);
                    (
                        hit,
                        if hit { HIT_NAME } else { 0 },
                        if hit { q } else { 0.0 },
                    )
                }
                Scope::Content => {
                    let hit = content_folded.is_some_and(|c| c.contains(text.as_str()));
                    (
                        hit,
                        if hit { HIT_CONTENT } else { 0 },
                        if hit { 25.0 } else { 0.0 },
                    )
                }
                Scope::Any => match mode {
                    SearchMode::Names => {
                        let q = Self::name_match_quality(name_key, &entry.ext_lower, text);
                        if q > 0.0 {
                            (true, HIT_NAME, q)
                        } else if dir_key.contains(text.as_str()) {
                            (true, HIT_NAME, 20.0)
                        } else {
                            (false, 0, 0.0)
                        }
                    }
                    SearchMode::Contents => {
                        let hit = content_folded.is_some_and(|c| c.contains(text.as_str()));
                        (
                            hit,
                            if hit { HIT_CONTENT } else { 0 },
                            if hit { 30.0 } else { 0.0 },
                        )
                    }
                    SearchMode::All => {
                        let q = Self::name_match_quality(name_key, &entry.ext_lower, text);
                        let c_hit = content_folded.is_some_and(|c| c.contains(text.as_str()));
                        let d_hit = dir_key.contains(text.as_str());
                        if q > 0.0 {
                            let flags = if c_hit {
                                HIT_NAME | HIT_CONTENT
                            } else {
                                HIT_NAME
                            };
                            let bonus = if c_hit { 8.0 } else { 0.0 };
                            (true, flags, q + bonus)
                        } else if c_hit {
                            (true, HIT_CONTENT, 30.0)
                        } else if d_hit {
                            (true, HIT_NAME, 18.0)
                        } else {
                            (false, 0, 0.0)
                        }
                    }
                },
            },
            AtomKind::Glob { pattern, scope } => {
                let hit = match scope {
                    Scope::Path => glob_matches(pattern, &format!("{dir_key}/{name_key}")),
                    _ => {
                        glob_matches(pattern, name_key)
                            || name_key
                                .split(|c: char| !is_word_char(c))
                                .any(|w| glob_matches(pattern, w))
                    }
                };
                (
                    hit,
                    if hit { HIT_NAME } else { 0 },
                    if hit { 65.0 } else { 0.0 },
                )
            }
            AtomKind::Ext(exts) => {
                let hit = !entry.is_dir && exts.iter().any(|e| e == &entry.ext_lower);
                (hit, 0, 0.0)
            }
            AtomKind::Type(cats) => {
                let hit = cats.contains(&entry.category);
                (hit, 0, 0.0)
            }
            AtomKind::Size { min, max } => {
                let ok_min = min.is_none_or(|m| entry.size >= m);
                let ok_max = max.is_none_or(|m| entry.size <= m);
                (ok_min && ok_max, 0, 0.0)
            }
            AtomKind::ModifiedAfter(ts) => (entry.modified_secs >= *ts, 0, 0.0),
            AtomKind::IsDir(want_dir) => (entry.is_dir == *want_dir, 0, 0.0),
            AtomKind::InFolder(frag) => {
                let hit = dir_key.contains(frag.as_str());
                (hit, 0, 0.0)
            }
        };

        if atom.negated {
            (!matched, 0, 0.0)
        } else {
            (matched, flags, score)
        }
    }

    /// Searches the table returning top `limit` ranked hits plus an optional typo correction.
    pub fn search(
        &self,
        parsed: &ParsedQuery,
        mode: SearchMode,
        category_filter: Option<FileCategory>,
        usage: &UsageTracker,
        now_secs: i64,
        limit: usize,
    ) -> (Vec<SearchHitDto>, usize, Option<String>) {
        let (hits, total) =
            self.run_search_pass(parsed, mode, category_filter, usage, now_secs, limit);
        if total > 0 || parsed.raw_terms.is_empty() {
            return (hits, total, None);
        }

        // Zero-hit fuzzy typo suggestion (distance 1 against filename vocabulary).
        for term in &parsed.raw_terms {
            if term.len() < 4 || !term.is_ascii() {
                continue;
            }
            if let Some(suggestion) = self
                .vocab
                .iter()
                .find(|v| damerau_levenshtein_is_1(term, v))
            {
                return (hits, total, Some(suggestion.clone()));
            }
        }
        (hits, total, None)
    }

    fn run_search_pass(
        &self,
        parsed: &ParsedQuery,
        mode: SearchMode,
        category_filter: Option<FileCategory>,
        usage: &UsageTracker,
        now_secs: i64,
        limit: usize,
    ) -> (Vec<SearchHitDto>, usize) {
        let needs_content = !parsed.is_empty() && mode != SearchMode::Names;
        let mut ranked: Vec<(usize, u8, f32)> = Vec::new();

        for (idx, entry) in self.entries.iter().enumerate() {
            if let Some(want_cat) = category_filter
                && entry.category != want_cat
            {
                continue;
            }

            let name_key = &self.keys[entry.key_range.clone()];
            let dir_key = &self.dirs[entry.dir_idx as usize].key;

            if parsed.is_empty() {
                // Empty query: surface recently modified & frequently opened entries first.
                let path = self.full_path(entry);
                let u_boost = usage.boost_for(&path, now_secs);
                let age_bonus = (entry.modified_secs / 86_400) as f32 * 0.001;
                ranked.push((idx, HIT_NAME, u_boost + age_bonus));
                continue;
            }

            let content_folded = entry
                .content_key_range
                .clone()
                .filter(|_| needs_content)
                .map(|range| &self.content_keys[range]);

            let mut all_ok = true;
            let mut total_flags = 0u8;
            let mut total_score = 0.0f32;

            for group in &parsed.groups {
                let mut group_hit = false;
                let mut best_group_score = 0.0f32;
                let mut group_flags = 0u8;
                for atom in &group.alts {
                    let (ok, f, s) =
                        self.eval_atom(entry, name_key, dir_key, content_folded, atom, mode);
                    if ok {
                        group_hit = true;
                        group_flags |= f;
                        if s > best_group_score {
                            best_group_score = s;
                        }
                    }
                }
                if !group_hit {
                    all_ok = false;
                    break;
                }
                total_flags |= group_flags;
                total_score += best_group_score;
            }

            if !all_ok {
                continue;
            }

            // Keep name matches clearly above content-only matches.
            let base = if (total_flags & HIT_NAME) != 0 {
                1000.0
            } else {
                0.0
            };
            let path = self.full_path(entry);
            let u_boost = usage.boost_for(&path, now_secs);
            ranked.push((idx, total_flags, base + total_score + u_boost));
        }

        let total = ranked.len();
        ranked.sort_by(|a, b| {
            b.2.partial_cmp(&a.2)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| {
                    self.entries[b.0]
                        .modified_secs
                        .cmp(&self.entries[a.0].modified_secs)
                })
        });
        ranked.truncate(limit);

        let hits = ranked
            .into_iter()
            .map(|(idx, flags, score)| {
                let entry = &self.entries[idx];
                let name = self.names[entry.name_range.clone()].to_string();
                let parent = self.dirs[entry.dir_idx as usize].path.clone();
                let path = self.full_path(entry);
                let snippet = self
                    .entry_content(entry)
                    .map(|raw| build_snippet(raw, &parsed.raw_terms, 180))
                    .unwrap_or_default();
                SearchHitDto {
                    path,
                    name,
                    parent,
                    category: entry.category.slug().to_string(),
                    category_label: entry.category.label().to_string(),
                    size_bytes: entry.size,
                    size_display: if entry.is_dir {
                        "Thư mục".to_string()
                    } else {
                        format_size(entry.size)
                    },
                    modified_secs: entry.modified_secs,
                    is_dir: entry.is_dir,
                    matched_name: (flags & HIT_NAME) != 0,
                    matched_content: (flags & HIT_CONTENT) != 0,
                    score,
                    snippet,
                }
            })
            .collect();

        (hits, total)
    }

    pub fn preview_for_path(
        &self,
        path: &str,
        terms: &[String],
        max_chars: usize,
    ) -> Option<String> {
        let needle = path.trim();
        for entry in &self.entries {
            if self.full_path(entry).eq_ignore_ascii_case(needle) {
                if let Some(raw) = self.entry_content(entry) {
                    return Some(build_snippet(raw, terms, max_chars));
                }
                if let Some(kind) = entry.content_kind {
                    let extracted = crate::extract::extract_text(
                        std::path::Path::new(needle),
                        kind,
                        max_chars,
                    )?;
                    return Some(build_snippet(&extracted, terms, max_chars));
                }
                return None;
            }
        }
        None
    }
}

/// Extracts a concise readable snippet centered around the first matching term.
pub fn build_snippet(raw: &str, terms: &[String], max_chars: usize) -> String {
    let chars: Vec<char> = raw.chars().collect();
    if chars.is_empty() || max_chars == 0 {
        return String::new();
    }
    let folded_raw = fold_search(raw);
    let mut start_char = 0usize;

    for term in terms {
        if term.is_empty() {
            continue;
        }
        if let Some(byte_pos) = folded_raw.find(term.as_str()) {
            let approx_char = folded_raw[..byte_pos].chars().count();
            start_char = approx_char.saturating_sub(max_chars / 3);
            break;
        }
    }

    if start_char + max_chars > chars.len() {
        start_char = chars.len().saturating_sub(max_chars);
    }
    let end_char = (start_char + max_chars).min(chars.len());
    let mut out = String::with_capacity(max_chars + 8);
    if start_char > 0 {
        out.push('…');
    }
    for &c in &chars[start_char..end_char] {
        out.push(c);
    }
    if end_char < chars.len() {
        out.push('…');
    }
    out
}
