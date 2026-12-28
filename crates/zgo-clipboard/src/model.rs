//! Data types for zGo Super Clipboard history, filtering, paste stack, and transforms.

use serde::{Deserialize, Serialize};

/// Category assigned to a captured clipboard item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ClipKind {
    #[default]
    Text,
    Link,
    Code,
    Image,
}

/// Persistent clipboard history entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipEntry {
    pub id: String,
    pub content_hash: String,
    pub kind: ClipKind,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub image_path: Option<String>,
    #[serde(default)]
    pub image_width: u32,
    #[serde(default)]
    pub image_height: u32,
    #[serde(default)]
    pub preview: String,
    #[serde(default)]
    pub source_app: String,
    #[serde(default)]
    pub timestamp_ms: u64,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub is_sensitive: bool,
    #[serde(default)]
    pub char_count: usize,
}

/// View item returned by `ClipboardStore::query` with secret masking applied to preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipViewItem {
    pub id: String,
    pub kind: ClipKind,
    pub text: String,
    pub preview: String,
    pub masked_preview: String,
    pub image_path: Option<String>,
    pub image_width: u32,
    pub image_height: u32,
    pub source_app: String,
    pub timestamp_ms: u64,
    pub pinned: bool,
    pub tags: Vec<String>,
    pub note: String,
    pub is_sensitive: bool,
    pub char_count: usize,
    pub in_stack: bool,
    pub stack_index: Option<usize>,
}

fn default_true() -> bool {
    true
}

fn default_max_items() -> usize {
    500
}

fn default_retention_days() -> u32 {
    30
}

/// Persistent configuration for Super Clipboard.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipboardConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_max_items")]
    pub max_items: usize,
    #[serde(default = "default_retention_days")]
    pub retention_days: u32,
    #[serde(default = "default_true")]
    pub mask_secrets: bool,
    #[serde(default = "default_true")]
    pub auto_capture_images: bool,
    #[serde(default)]
    pub paste_stack_mode: bool,
    #[serde(default = "default_true")]
    pub stack_fifo: bool,
    #[serde(default)]
    pub excluded_apps: Vec<String>,
}

impl Default for ClipboardConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_items: default_max_items(),
            retention_days: default_retention_days(),
            mask_secrets: true,
            auto_capture_images: true,
            paste_stack_mode: false,
            stack_fifo: true,
            excluded_apps: Vec::new(),
        }
    }
}

impl ClipboardConfig {
    pub fn sanitize(&mut self) {
        self.max_items = self.max_items.clamp(20, 2000);
        self.retention_days = self.retention_days.min(3650);
    }
}

/// Filter/search parameters accepted by `ClipboardStore::query`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ClipboardQuery {
    pub query: String,
    pub use_regex: bool,
    pub kind: String,
    pub source_app: String,
    pub tag: String,
    pub limit: usize,
}

/// Response returned to the Super Clipboard UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipboardQueryResponse {
    pub items: Vec<ClipViewItem>,
    pub total_count: usize,
    pub matched_count: usize,
    pub source_apps: Vec<String>,
    pub tags: Vec<String>,
    pub stack_ids: Vec<String>,
    pub paste_stack_mode: bool,
    pub stack_fifo: bool,
    pub mask_secrets: bool,
    pub regex_error: Option<String>,
}

/// Supported offline text transforms.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClipboardTransform {
    Trim,
    SingleLine,
    SortLines,
    DedupLines,
    Upper,
    Lower,
    Title,
    StripAccents,
    JsonPretty,
    UrlDecode,
    ExtractUrls,
}
