//! Pure-Rust instant file & document-content search engine for zGo.
//!
//! Architecture adapted from the MIT-licensed `anything` desktop search engine
//! (`prash-p/anything`, v0.12.0), stripped down to zero C dependencies and zero OpenGL
//! runtime overhead so it integrates cleanly into zGo's lightweight portable binaries.

pub mod cache;
pub mod config;
pub mod engine;
pub mod extract;
pub mod filetypes;
pub mod query;
pub mod table;
pub mod text;
pub mod usage;

pub use config::{SEARCH_HOTKEYS, SearchConfig};
pub use engine::{
    SearchEngine, SearchRequest, SearchResponse, SearchStatus, scan_roots_into_table,
};
pub use extract::{
    MAX_FILE_BYTES, MAX_TEXT_CHARS, extract_pdf_text, extract_text, strip_markup, strip_rtf,
};
pub use filetypes::{ContentKind, FileCategory, classify_extension, extension_of};
pub use query::{
    Atom, AtomKind, Group, ParsedQuery, Scope, SearchMode, glob_matches, parse_query,
    parse_query_at,
};
pub use table::{FileTable, HIT_CONTENT, HIT_NAME, SearchHitDto, build_snippet};
pub use text::{damerau_levenshtein_is_1, fold_search, format_count, format_size};
pub use usage::{HALF_LIFE_SECS, MAX_BOOST, UsageTracker, boost_for_weight};
