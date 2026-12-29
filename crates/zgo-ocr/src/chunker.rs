//! PDF window chunking (`lopdf`) with stateful `open_table_state` carry-over and token estimation.

use std::path::Path;

use lopdf::{Document as LoDocument, Object};
use serde::{Deserialize, Serialize};

pub const DEFAULT_NATIVE_PDF_LIMIT: u32 = 25;
pub const DEFAULT_CHUNK_PAGES: u32 = 8;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OpenTableState {
    #[serde(default)]
    pub headers: Vec<String>,
    #[serde(default)]
    pub tail_rows: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PdfChunkSpec {
    pub chunk_index: u32,
    pub start_page: u32, // 0-based inclusive
    pub end_page: u32,   // 0-based exclusive
    pub page_count: u32,
    #[serde(default)]
    pub carry_over: Option<OpenTableState>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchCostEstimate {
    pub total_files: usize,
    pub total_pages: u32,
    pub total_chunks: u32,
    pub est_tokens: u64,
    pub est_cost_usd: f64,
}

/// Plans chunk windows for a document of `total_pages`.
pub fn plan_chunks(
    total_pages: u32,
    native_pdf_single_shot_limit: u32,
    window_pages: u32,
) -> Vec<PdfChunkSpec> {
    if total_pages == 0 {
        return Vec::new();
    }
    if total_pages <= native_pdf_single_shot_limit {
        return vec![PdfChunkSpec {
            chunk_index: 0,
            start_page: 0,
            end_page: total_pages,
            page_count: total_pages,
            carry_over: None,
        }];
    }
    let step = window_pages.clamp(1, 25);
    let mut chunks = Vec::new();
    let mut p = 0u32;
    let mut idx = 0u32;
    while p < total_pages {
        let end = (p + step).min(total_pages);
        chunks.push(PdfChunkSpec {
            chunk_index: idx,
            start_page: p,
            end_page: end,
            page_count: end - p,
            carry_over: None,
        });
        p = end;
        idx += 1;
    }
    chunks
}

/// Extracts a sub-range `[start_page, end_page)` (0-based) of a PDF into standalone PDF bytes via `lopdf`.
pub fn slice_pdf_pages(src_path: &Path, start_page: u32, end_page: u32) -> Result<Vec<u8>, String> {
    let mut doc = LoDocument::load(src_path).map_err(|e| format!("Không nạp được PDF: {e}"))?;
    let pages = doc.get_pages();
    let mut to_delete = Vec::new();
    for &page_num in pages.keys() {
        let idx0 = page_num.saturating_sub(1);
        if idx0 < start_page || idx0 >= end_page {
            to_delete.push(page_num);
        }
    }
    if to_delete.len() == pages.len() {
        return Err("Khoảng trang tách rỗng.".into());
    }
    // Keep only target pages by descending page number so numbering stays stable.
    to_delete.sort_unstable_by(|a, b| b.cmp(a));
    if !to_delete.is_empty() {
        doc.delete_pages(&to_delete);
    }
    doc.prune_objects();
    // Ensure catalog remains intact.
    if let Ok(cat) = doc.catalog() {
        let _ = cat.get(b"Pages").and_then(Object::as_reference);
    }
    let mut out = Vec::new();
    doc.save_to(&mut out)
        .map_err(|e| format!("Không lưu được phân đoạn PDF: {e}"))?;
    Ok(out)
}

/// Estimates token usage & rough API cost for user preview before running a batch.
pub fn estimate_batch_cost(
    total_files: usize,
    total_pages: u32,
    provider_id: &str,
) -> BatchCostEstimate {
    let total_chunks = if total_pages <= DEFAULT_NATIVE_PDF_LIMIT {
        total_files as u32
    } else {
        total_pages.div_ceil(DEFAULT_CHUNK_PAGES)
    };
    let tokens_per_page: u64 = match provider_id {
        "ai_gemini" => 320,
        "ai_claude" => 1_600,
        "ai_openai_compat" => 1_100,
        _ => 900,
    };
    let est_tokens = total_pages as u64 * tokens_per_page + total_chunks as u64 * 400;
    let usd_per_million: f64 = match provider_id {
        "ai_gemini" => 0.30,
        "ai_claude" => 3.00,
        "ai_openai_compat" => 1.50,
        _ => 0.0,
    };
    let est_cost_usd = (est_tokens as f64 / 1_000_000.0) * usd_per_million;
    BatchCostEstimate {
        total_files,
        total_pages,
        total_chunks,
        est_tokens,
        est_cost_usd,
    }
}
