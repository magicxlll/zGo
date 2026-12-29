//! Pure-Rust document scanning, OCR IR, multi-format export, and AI extraction core for zGo.
//!
//! Guarantees:
//! - Zero C/C++ `-sys` dependencies in Phase 1 (clean `cargo xwin` `+crt-static` builds).
//! - Zero `tokio` / `reqwest` runtime bloat; HTTP calls are prepared as plain request data.
//! - Fail-closed `PrivacyMode::LocalOnly` enforcement inside the core before any outbound action.

pub mod checkpoint;
pub mod chunker;
pub mod cli_bridge;
pub mod export_docx;
pub mod export_md;
pub mod export_pdf;
pub mod export_xlsx;
pub mod filters;
pub mod ir;
pub mod jdeskew;
pub mod pdf_text;
pub mod perspective;
pub mod privacy;
pub mod providers;
pub mod quad_detect;
pub mod recipe;
pub mod schema;
pub mod spread_split;
pub mod table_heuristic;
pub mod verify;

pub use image;
pub use ir::*;
pub use privacy::*;
pub use recipe::*;
