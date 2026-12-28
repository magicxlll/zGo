//! Pure-Rust Super Clipboard engine for zGo (persistent history, fuzzy/regex search,
//! secret masking, offline transforms, multi-clip merge, image storage, and paste stack).

pub mod classify;
pub mod model;
pub mod search;
pub mod store;
pub mod transform;

pub use classify::{classify_text, is_sensitive_clip, make_preview, mask_preview};
pub use model::{
    ClipEntry, ClipKind, ClipViewItem, ClipboardConfig, ClipboardQuery, ClipboardQueryResponse,
    ClipboardTransform,
};
pub use store::ClipboardStore;
pub use transform::apply_transform;
