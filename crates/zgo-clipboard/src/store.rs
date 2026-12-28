//! Persistent offline clipboard history store with deduplication, image blobs, and paste stack.

use std::collections::{BTreeSet, VecDeque};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::classify::{classify_text, is_sensitive_clip, make_preview, mask_preview};
use crate::model::{
    ClipEntry, ClipKind, ClipViewItem, ClipboardConfig, ClipboardQuery, ClipboardQueryResponse,
    ClipboardTransform,
};
use crate::search::CompiledMatcher;
use crate::transform::apply_transform;

const HISTORY_FILE_NAME: &str = "clipboard_history.json";
const MEDIA_DIR_NAME: &str = "clipboard_media";
const MAX_MEDIA_BYTES: u64 = 50 * 1024 * 1024;
const MAX_TEXT_BYTES: usize = 512 * 1024;
const MS_PER_DAY: u64 = 86_400_000;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct PersistedClipboard {
    #[serde(default)]
    config: ClipboardConfig,
    #[serde(default)]
    entries: Vec<ClipEntry>,
    #[serde(default)]
    paste_stack: VecDeque<String>,
    #[serde(default)]
    next_seq: u64,
}

/// Manages persistent clipboard history, image media files, and the sequential paste stack.
pub struct ClipboardStore {
    base_dir: PathBuf,
    pub config: ClipboardConfig,
    entries: Vec<ClipEntry>,
    paste_stack: VecDeque<String>,
    next_seq: u64,
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

fn normalize_app(app: &str) -> String {
    let t = app.trim();
    t.rsplit(['/', '\\']).next().unwrap_or(t).to_string()
}

impl ClipboardStore {
    /// Returns the default OS-specific directory holding clipboard history and media.
    pub fn default_dir() -> PathBuf {
        zgo_core::AppConfig::config_path()
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("zGo"))
    }

    /// Loads or creates a `ClipboardStore` backed by `base_dir`.
    pub fn load_from_dir(base_dir: PathBuf) -> Self {
        let history_path = base_dir.join(HISTORY_FILE_NAME);
        let persisted = fs::read_to_string(&history_path)
            .ok()
            .and_then(|raw| serde_json::from_str::<PersistedClipboard>(&raw).ok())
            .unwrap_or_default();
        let mut config = persisted.config;
        config.sanitize();
        let mut store = Self {
            base_dir,
            config,
            entries: persisted.entries,
            paste_stack: persisted.paste_stack,
            next_seq: persisted.next_seq.max(1),
        };
        store.sync_stack_refs();
        store
    }

    /// Returns the path of the media folder storing captured PNG images.
    pub fn media_dir(&self) -> PathBuf {
        self.base_dir.join(MEDIA_DIR_NAME)
    }

    /// Returns the path of `clipboard_history.json`.
    pub fn history_path(&self) -> PathBuf {
        self.base_dir.join(HISTORY_FILE_NAME)
    }

    fn alloc_id(&mut self, hash: &str) -> String {
        let seq = self.next_seq;
        self.next_seq += 1;
        let prefix: String = hash.chars().take(8).collect();
        format!("c{seq}_{prefix}")
    }

    fn is_app_excluded(&self, source_app: &str) -> bool {
        let needle = normalize_app(source_app).to_ascii_lowercase();
        if needle.is_empty() {
            return false;
        }
        self.config
            .excluded_apps
            .iter()
            .any(|p| zgo_core::matches_app_pattern(p, &needle))
    }

    /// Records a captured plain-text clip. Returns `Some` if accepted (new or promoted duplicate).
    pub fn record_text(&mut self, text: &str, source_app: &str, now_ms: u64) -> Option<ClipEntry> {
        if !self.config.enabled || self.is_app_excluded(source_app) {
            return None;
        }
        if text.trim().is_empty() || text.len() > MAX_TEXT_BYTES {
            return None;
        }
        let hash = sha256_hex(text.as_bytes());
        let app = normalize_app(source_app);

        if let Some(pos) = self
            .entries
            .iter()
            .position(|e| e.kind != ClipKind::Image && e.content_hash == hash)
        {
            let mut existing = self.entries.remove(pos);
            existing.timestamp_ms = now_ms;
            if !app.is_empty() {
                existing.source_app = app;
            }
            let id = existing.id.clone();
            self.entries.insert(0, existing.clone());
            self.maybe_push_stack(&id);
            return Some(existing);
        }

        let is_sensitive = is_sensitive_clip(text);
        let kind = classify_text(text);
        let id = self.alloc_id(&hash);
        let entry = ClipEntry {
            id: id.clone(),
            content_hash: hash,
            kind,
            text: text.to_string(),
            image_path: None,
            image_width: 0,
            image_height: 0,
            preview: make_preview(text, 140),
            source_app: app,
            timestamp_ms: now_ms,
            pinned: false,
            tags: Vec::new(),
            note: String::new(),
            is_sensitive,
            char_count: text.chars().count(),
        };
        self.entries.insert(0, entry.clone());
        self.maybe_push_stack(&id);
        self.enforce_limits(now_ms);
        Some(entry)
    }

    /// Records a captured PNG image into `clipboard_media/` and history.
    pub fn record_image_png(
        &mut self,
        png_bytes: &[u8],
        width: u32,
        height: u32,
        source_app: &str,
        now_ms: u64,
    ) -> Option<ClipEntry> {
        if !self.config.enabled
            || !self.config.auto_capture_images
            || self.is_app_excluded(source_app)
            || png_bytes.is_empty()
            || png_bytes.len() as u64 > MAX_MEDIA_BYTES / 2
        {
            return None;
        }
        let hash = sha256_hex(png_bytes);
        let app = normalize_app(source_app);

        if let Some(pos) = self
            .entries
            .iter()
            .position(|e| e.kind == ClipKind::Image && e.content_hash == hash)
        {
            let mut existing = self.entries.remove(pos);
            existing.timestamp_ms = now_ms;
            if !app.is_empty() {
                existing.source_app = app;
            }
            let id = existing.id.clone();
            self.entries.insert(0, existing.clone());
            self.maybe_push_stack(&id);
            return Some(existing);
        }

        let media_dir = self.media_dir();
        fs::create_dir_all(&media_dir).ok()?;
        let file_name = format!("{hash}.png");
        let file_path = media_dir.join(&file_name);
        if !file_path.exists() {
            fs::write(&file_path, png_bytes).ok()?;
        }

        let id = self.alloc_id(&hash);
        let entry = ClipEntry {
            id: id.clone(),
            content_hash: hash,
            kind: ClipKind::Image,
            text: String::new(),
            image_path: Some(file_path.to_string_lossy().into_owned()),
            image_width: width,
            image_height: height,
            preview: format!("Hình ảnh {width}×{height}"),
            source_app: app,
            timestamp_ms: now_ms,
            pinned: false,
            tags: Vec::new(),
            note: String::new(),
            is_sensitive: false,
            char_count: 0,
        };
        self.entries.insert(0, entry.clone());
        self.maybe_push_stack(&id);
        self.enforce_limits(now_ms);
        Some(entry)
    }

    fn maybe_push_stack(&mut self, id: &str) {
        if !self.config.paste_stack_mode {
            return;
        }
        if !self.paste_stack.iter().any(|x| x == id) {
            self.paste_stack.push_back(id.to_string());
        }
    }

    fn sync_stack_refs(&mut self) {
        let valid: BTreeSet<&str> = self.entries.iter().map(|e| e.id.as_str()).collect();
        self.paste_stack.retain(|id| valid.contains(id.as_str()));
    }

    fn remove_image_if_unreferenced(&self, path: &Option<String>) {
        let Some(p) = path.as_deref() else {
            return;
        };
        let still_used = self
            .entries
            .iter()
            .any(|e| e.image_path.as_deref() == Some(p));
        if !still_used {
            let _ = fs::remove_file(Path::new(p));
        }
    }

    /// Removes expired unpinned items and trims to `max_items` + media disk cap.
    pub fn enforce_limits(&mut self, now_ms: u64) {
        if self.config.retention_days > 0 && now_ms > 0 {
            let cutoff = now_ms.saturating_sub(u64::from(self.config.retention_days) * MS_PER_DAY);
            let mut removed_paths = Vec::new();
            self.entries.retain(|e| {
                let keep = e.pinned || e.timestamp_ms >= cutoff;
                if !keep {
                    removed_paths.push(e.image_path.clone());
                }
                keep
            });
            for p in removed_paths {
                self.remove_image_if_unreferenced(&p);
            }
        }

        let max = self.config.max_items.max(20);
        if self.entries.len() > max {
            let mut removed_paths = Vec::new();
            let mut i = self.entries.len();
            while self.entries.len() > max && i > 0 {
                i -= 1;
                if !self.entries[i].pinned {
                    let removed = self.entries.remove(i);
                    removed_paths.push(removed.image_path);
                }
            }
            for p in removed_paths {
                self.remove_image_if_unreferenced(&p);
            }
        }

        self.enforce_media_cap();
        self.sync_stack_refs();
    }

    fn enforce_media_cap(&mut self) {
        let mut total_bytes = 0u64;
        for entry in &self.entries {
            if let Some(p) = entry.image_path.as_deref()
                && let Ok(meta) = fs::metadata(p)
            {
                total_bytes += meta.len();
            }
        }
        if total_bytes <= MAX_MEDIA_BYTES {
            return;
        }
        let mut i = self.entries.len();
        while total_bytes > MAX_MEDIA_BYTES && i > 0 {
            i -= 1;
            if self.entries[i].kind == ClipKind::Image && !self.entries[i].pinned {
                let removed = self.entries.remove(i);
                if let Some(p) = removed.image_path.as_deref() {
                    if let Ok(meta) = fs::metadata(p) {
                        total_bytes = total_bytes.saturating_sub(meta.len());
                    }
                    let _ = fs::remove_file(p);
                }
            }
        }
    }

    /// Queries entries with fuzzy/regex search, `#tag`, kind, and source app filters.
    pub fn query(&self, req: &ClipboardQuery) -> ClipboardQueryResponse {
        let matcher = CompiledMatcher::compile(req);
        let kind_filter = req.kind.trim().to_ascii_lowercase();
        let app_filter = req.source_app.trim();
        let limit = if req.limit == 0 {
            150
        } else {
            req.limit.clamp(1, 500)
        };

        let mut source_apps_set = BTreeSet::new();
        let mut tags_set = BTreeSet::new();
        let mut matched = Vec::new();

        for entry in &self.entries {
            if !entry.source_app.is_empty() {
                source_apps_set.insert(entry.source_app.clone());
            }
            for t in &entry.tags {
                if !t.is_empty() {
                    tags_set.insert(t.clone());
                }
            }
            if matcher.matches(entry, &kind_filter, app_filter) {
                let stack_pos = self.paste_stack.iter().position(|id| id == &entry.id);
                let masked_preview = if self.config.mask_secrets && entry.is_sensitive {
                    mask_preview(&entry.text)
                } else {
                    entry.preview.clone()
                };
                matched.push(ClipViewItem {
                    id: entry.id.clone(),
                    kind: entry.kind,
                    text: entry.text.clone(),
                    preview: entry.preview.clone(),
                    masked_preview,
                    image_path: entry.image_path.clone(),
                    image_width: entry.image_width,
                    image_height: entry.image_height,
                    source_app: entry.source_app.clone(),
                    timestamp_ms: entry.timestamp_ms,
                    pinned: entry.pinned,
                    tags: entry.tags.clone(),
                    note: entry.note.clone(),
                    is_sensitive: entry.is_sensitive,
                    char_count: entry.char_count,
                    in_stack: stack_pos.is_some(),
                    stack_index: stack_pos.map(|idx| idx + 1),
                });
            }
        }

        // Pinned items float to top while preserving recency within each group.
        matched.sort_by(|a, b| {
            b.pinned
                .cmp(&a.pinned)
                .then_with(|| b.timestamp_ms.cmp(&a.timestamp_ms))
        });
        let matched_count = matched.len();
        matched.truncate(limit);

        ClipboardQueryResponse {
            items: matched,
            total_count: self.entries.len(),
            matched_count,
            source_apps: source_apps_set.into_iter().collect(),
            tags: tags_set.into_iter().collect(),
            stack_ids: self.paste_stack.iter().cloned().collect(),
            paste_stack_mode: self.config.paste_stack_mode,
            stack_fifo: self.config.stack_fifo,
            mask_secrets: self.config.mask_secrets,
            regex_error: matcher.regex_error,
        }
    }

    pub fn get(&self, id: &str) -> Option<&ClipEntry> {
        self.entries.iter().find(|e| e.id == id)
    }

    pub fn toggle_pin(&mut self, id: &str) -> Option<bool> {
        let entry = self.entries.iter_mut().find(|e| e.id == id)?;
        entry.pinned = !entry.pinned;
        Some(entry.pinned)
    }

    pub fn set_note(&mut self, id: &str, note: &str) -> bool {
        let Some(entry) = self.entries.iter_mut().find(|e| e.id == id) else {
            return false;
        };
        entry.note = note.trim().chars().take(1000).collect();
        true
    }

    pub fn set_tags(&mut self, id: &str, tags: Vec<String>) -> bool {
        let Some(entry) = self.entries.iter_mut().find(|e| e.id == id) else {
            return false;
        };
        let mut clean = Vec::new();
        for t in tags {
            let norm = t.trim().trim_start_matches('#').to_lowercase();
            if !norm.is_empty() && norm.len() <= 32 && !clean.contains(&norm) {
                clean.push(norm);
                if clean.len() >= 16 {
                    break;
                }
            }
        }
        entry.tags = clean;
        true
    }

    pub fn set_image_caption(&mut self, id: &str, text: &str) -> bool {
        let Some(entry) = self.entries.iter_mut().find(|e| e.id == id) else {
            return false;
        };
        entry.text = text.to_string();
        entry.char_count = text.chars().count();
        if entry.kind == ClipKind::Image && !text.trim().is_empty() {
            entry.preview = make_preview(text, 140);
        }
        true
    }

    pub fn delete_item(&mut self, id: &str) -> bool {
        let Some(pos) = self.entries.iter().position(|e| e.id == id) else {
            return false;
        };
        let removed = self.entries.remove(pos);
        self.remove_image_if_unreferenced(&removed.image_path);
        self.paste_stack.retain(|x| x != id);
        true
    }

    pub fn clear_unpinned(&mut self) -> usize {
        let mut removed_paths = Vec::new();
        let before = self.entries.len();
        self.entries.retain(|e| {
            if e.pinned {
                true
            } else {
                removed_paths.push(e.image_path.clone());
                false
            }
        });
        for p in removed_paths {
            self.remove_image_if_unreferenced(&p);
        }
        self.sync_stack_refs();
        before - self.entries.len()
    }

    pub fn apply_transform_to_item(&mut self, id: &str, op: ClipboardTransform) -> Option<String> {
        let entry = self.entries.iter_mut().find(|e| e.id == id)?;
        if entry.text.is_empty() {
            return None;
        }
        let transformed = apply_transform(&entry.text, op);
        entry.text = transformed.clone();
        entry.content_hash = sha256_hex(transformed.as_bytes());
        entry.preview = make_preview(&transformed, 140);
        entry.char_count = transformed.chars().count();
        if entry.kind != ClipKind::Image {
            entry.kind = classify_text(&transformed);
        }
        entry.is_sensitive = is_sensitive_clip(&transformed);
        Some(transformed)
    }

    /// Joins selected clips in the order given by `ids` using `separator`.
    pub fn merge_clips(&self, ids: &[String], separator: &str) -> String {
        let mut parts = Vec::with_capacity(ids.len());
        for id in ids {
            if let Some(entry) = self.get(id)
                && !entry.text.is_empty()
            {
                parts.push(entry.text.as_str());
            }
        }
        parts.join(separator)
    }

    pub fn enqueue_paste_stack(&mut self, ids: &[String]) {
        for id in ids {
            if self.entries.iter().any(|e| e.id == *id) && !self.paste_stack.contains(id) {
                self.paste_stack.push_back(id.clone());
            }
        }
    }

    pub fn pop_paste_stack(&mut self) -> Option<ClipEntry> {
        loop {
            let id = if self.config.stack_fifo {
                self.paste_stack.pop_front()?
            } else {
                self.paste_stack.pop_back()?
            };
            if let Some(entry) = self.get(&id) {
                return Some(entry.clone());
            }
        }
    }

    pub fn clear_paste_stack(&mut self) {
        self.paste_stack.clear();
    }

    pub fn paste_stack_ids(&self) -> Vec<String> {
        self.paste_stack.iter().cloned().collect()
    }

    pub fn save(&self) -> Result<(), String> {
        fs::create_dir_all(&self.base_dir).map_err(|e| e.to_string())?;
        let payload = PersistedClipboard {
            config: self.config.clone(),
            entries: self.entries.clone(),
            paste_stack: self.paste_stack.clone(),
            next_seq: self.next_seq,
        };
        let bytes = serde_json::to_vec(&payload).map_err(|e| e.to_string())?;
        let target = self.history_path();
        let tmp = target.with_extension("json.tmp");
        let mut file = File::create(&tmp).map_err(|e| e.to_string())?;
        file.write_all(&bytes).map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
        drop(file);
        fs::rename(&tmp, &target).map_err(|e| e.to_string())?;
        Ok(())
    }
}
