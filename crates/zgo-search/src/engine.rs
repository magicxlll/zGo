//! High-level instant file & content search engine coordinating scanning, ranking, and usage.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::cache;
use crate::config::SearchConfig;
use crate::extract::extract_text;
use crate::filetypes::{FileCategory, classify_extension, extension_of};
use crate::query::{SearchMode, parse_query};
use crate::table::{FileTable, SearchHitDto};
use crate::usage::UsageTracker;

/// Incoming search request from UI or host.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchRequest {
    pub query: String,
    #[serde(default)]
    pub mode: SearchMode,
    #[serde(default)]
    pub category: String,
    #[serde(default = "default_limit")]
    pub limit: usize,
}

fn default_limit() -> usize {
    80
}

/// Outgoing search result payload pushed directly to `search.html`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SearchResponse {
    pub query: String,
    pub total: usize,
    pub elapsed_ms: u64,
    pub did_you_mean: Option<String>,
    pub hits: Vec<SearchHitDto>,
}

/// Snapshot of index & configuration state pushed to UI.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SearchStatus {
    pub indexing: bool,
    pub total_entries: usize,
    pub indexed_contents: usize,
    pub last_scan_ms: u64,
    pub roots: Vec<String>,
    pub index_contents: bool,
    pub hotkey: String,
    pub recent_queries: Vec<String>,
}

fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn mtime_secs(meta: &fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Files whose data lives only in the cloud (iCloud Drive, OneDrive); reading them downloads them.
fn is_cloud_placeholder(meta: &fs::Metadata) -> bool {
    #[cfg(target_os = "macos")]
    {
        use std::os::macos::fs::MetadataExt;
        const SF_DATALESS: u32 = 0x4000_0000;
        meta.st_flags() & SF_DATALESS != 0
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const OFFLINE: u32 = 0x1000;
        const RECALL_ON_OPEN: u32 = 0x4_0000;
        const RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;
        meta.file_attributes() & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = meta;
        false
    }
}

/// Text extracted by the previous scan, keyed by directory then file name.
type KnownContents<'a> = HashMap<&'a str, HashMap<&'a str, (u64, i64, Option<&'a str>)>>;

fn known_contents(table: &FileTable) -> KnownContents<'_> {
    let dirs: Vec<&str> = table.dir_paths().collect();
    let mut known: KnownContents<'_> = HashMap::with_capacity(dirs.len());
    for row in table.rows().filter(|r| !r.is_dir) {
        known
            .entry(dirs[row.dir_idx as usize])
            .or_default()
            .insert(row.name, (row.size, row.modified_secs, row.content));
    }
    known
}

/// Immutable parameters shared by all scan workers.
struct ScanScope<'a> {
    excluded: &'a HashSet<String>,
    index_contents: bool,
    max_content_bytes: u64,
    known: KnownContents<'a>,
}

struct ScannedItem {
    dir_path: String,
    name: String,
    size: u64,
    modified_secs: i64,
    is_dir: bool,
    content: Option<String>,
}

/// Stateful search engine managing configuration, usage history, and in-memory index table.
pub struct SearchEngine {
    pub config: SearchConfig,
    pub table: FileTable,
    pub usage: UsageTracker,
    pub last_scan_ms: u64,
}

impl SearchEngine {
    pub fn load() -> Self {
        Self {
            config: SearchConfig::load(),
            table: FileTable::new(),
            usage: UsageTracker::load(),
            last_scan_ms: 0,
        }
    }

    pub fn with_config(config: SearchConfig) -> Self {
        Self {
            config,
            table: FileTable::new(),
            usage: UsageTracker::new_empty(),
            last_scan_ms: 0,
        }
    }

    pub fn status(&self, indexing: bool) -> SearchStatus {
        SearchStatus {
            indexing,
            total_entries: self.table.len(),
            indexed_contents: self.table.indexed_contents_count,
            last_scan_ms: self.last_scan_ms,
            roots: self.config.roots.clone(),
            index_contents: self.config.index_contents,
            hotkey: self.config.hotkey.clone(),
            recent_queries: self.config.recent_queries.clone(),
        }
    }

    /// Restores the snapshot of a previous run, if it matches the current settings.
    pub fn load_cached_index(&mut self) -> bool {
        match cache::load_table(&cache::cache_path(), &self.config) {
            Some(table) => {
                self.table = table;
                true
            }
            None => false,
        }
    }

    /// Persists the current table for [`Self::load_cached_index`].
    pub fn save_cached_index(&self) -> std::io::Result<()> {
        cache::save_table(&cache::cache_path(), &self.config, &self.table)
    }

    /// Scans all configured roots, reusing the text of unchanged files, and atomically replaces the in-memory `FileTable`.
    /// Returns `(total_entries, indexed_contents, elapsed_ms)`.
    pub fn rebuild_index(&mut self) -> (usize, usize, u64) {
        let start = Instant::now();
        let excluded: HashSet<String> = self
            .config
            .excluded_dirs
            .iter()
            .map(|d| d.trim().to_ascii_lowercase())
            .collect();
        let max_files = self.config.max_files;
        let index_contents = self.config.index_contents;
        let max_content_bytes = (self.config.max_content_kb as u64) * 1024;
        let roots: Vec<PathBuf> = self.config.roots.iter().map(PathBuf::from).collect();

        let new_table = scan_roots_into_table(
            &roots,
            &excluded,
            max_files,
            index_contents,
            max_content_bytes,
            &self.table,
        );
        self.last_scan_ms = start.elapsed().as_millis() as u64;
        let total = new_table.len();
        let contents = new_table.indexed_contents_count;
        self.table = new_table;
        (total, contents, self.last_scan_ms)
    }

    /// Executes an instant search query against the active table.
    pub fn search(&mut self, req: &SearchRequest) -> SearchResponse {
        let start = Instant::now();
        let parsed = parse_query(&req.query);
        let category_filter = if req.category.trim().is_empty() || req.category == "all" {
            None
        } else {
            FileCategory::from_slug(&req.category)
        };
        let limit = req.limit.clamp(1, 200);
        let (hits, total, did_you_mean) = self.table.search(
            &parsed,
            req.mode,
            category_filter,
            &self.usage,
            now_unix_secs(),
            limit,
        );
        SearchResponse {
            query: req.query.clone(),
            total,
            elapsed_ms: start.elapsed().as_millis() as u64,
            did_you_mean,
            hits,
        }
    }

    /// Returns a text snippet preview for `path`, highlighting context around `query` terms.
    pub fn preview_file(&self, path: &str, query: &str) -> String {
        let parsed = parse_query(query);
        self.table
            .preview_for_path(path, &parsed.raw_terms, 900)
            .unwrap_or_default()
    }

    /// Records a file open event and persists `search_usage.json`.
    pub fn record_open(&mut self, path: &str) {
        self.usage.record_open(path);
        let _ = self.usage.save();
    }
}

/// Scans configured directories concurrently (up to 1 worker per root, capped at 4).
///
/// Text of files whose size and modification time match `previous` is reused without disk reads.
pub fn scan_roots_into_table(
    roots: &[PathBuf],
    excluded_dirs_lower: &HashSet<String>,
    max_files: usize,
    index_contents: bool,
    max_content_bytes: u64,
    previous: &FileTable,
) -> FileTable {
    let scope = ScanScope {
        excluded: excluded_dirs_lower,
        index_contents,
        max_content_bytes,
        known: known_contents(previous),
    };
    let per_root_cap = (max_files / roots.len().max(1)).max(500);
    let chunk_size = roots.len().div_ceil(4).max(1);

    let all_items: Vec<ScannedItem> = std::thread::scope(|threads| {
        let handles: Vec<_> = roots
            .chunks(chunk_size)
            .map(|slice| {
                let scope = &scope;
                threads.spawn(move || {
                    let mut items = Vec::new();
                    for root in slice {
                        let cap = items.len() + per_root_cap;
                        walk_dir_bounded(root, scope, cap, 0, &mut items);
                    }
                    items
                })
            })
            .collect();
        handles
            .into_iter()
            .filter_map(|h| h.join().ok())
            .flatten()
            .collect()
    });

    let mut table = FileTable::new();
    let mut dir_map: HashMap<String, u32> = HashMap::new();
    for item in all_items.into_iter().take(max_files) {
        let dir_idx = match dir_map.get(&item.dir_path) {
            Some(idx) => *idx,
            None => {
                let idx = table.push_dir(item.dir_path.clone());
                dir_map.insert(item.dir_path, idx);
                idx
            }
        };
        table.push_entry(
            dir_idx,
            &item.name,
            item.size,
            item.modified_secs,
            item.is_dir,
            item.content.as_deref(),
        );
    }
    table
}

fn walk_dir_bounded(
    dir: &Path,
    scope: &ScanScope<'_>,
    cap: usize,
    depth: usize,
    out: &mut Vec<ScannedItem>,
) {
    if depth > 14 || out.len() >= cap {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    let dir_str = dir.display().to_string();
    let known_dir = scope.known.get(dir_str.as_str());

    for entry in rd.flatten() {
        if out.len() >= cap {
            break;
        }
        let file_name = entry.file_name();
        let name = file_name.to_string_lossy().into_owned();
        if name.is_empty() || name.starts_with('.') {
            continue;
        }
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        // Never follow symlinks to avoid infinite loops.
        if file_type.is_symlink() {
            continue;
        }
        let is_dir = file_type.is_dir();
        if is_dir && scope.excluded.contains(&name.to_ascii_lowercase()) {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let size = if is_dir { 0 } else { meta.len() };
        let modified_secs = mtime_secs(&meta);
        let in_cloud = is_cloud_placeholder(&meta);

        let wants_content = scope.index_contents
            && !is_dir
            && !in_cloud
            && size > 0
            && size <= scope.max_content_bytes;
        let content = if !wants_content {
            None
        } else if let Some((old_size, old_mtime, text)) =
            known_dir.and_then(|files| files.get(name.as_str()))
            && (*old_size, *old_mtime) == (size, modified_secs)
        {
            text.map(str::to_string)
        } else {
            let ext = extension_of(&name).to_ascii_lowercase();
            let (_, kind) = classify_extension(&ext);
            kind.and_then(|k| extract_text(&entry.path(), k, 12_000))
        };

        out.push(ScannedItem {
            dir_path: dir_str.clone(),
            name,
            size,
            modified_secs,
            is_dir,
            content,
        });

        // Listing a dataless folder would make the cloud provider materialize it.
        if is_dir && !in_cloud {
            walk_dir_bounded(&entry.path(), scope, cap, depth + 1, out);
        }
    }
}
