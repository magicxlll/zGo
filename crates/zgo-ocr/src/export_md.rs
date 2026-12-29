//! Markdown exporter (GFM tables for flat tables; HTML `<table>` when `rowspan`/`colspan` is used).

use std::path::Path;

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};

use crate::ir::{BlockIr, DocumentIr};

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn md_escape_cell(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', "<br>")
}

pub fn render_markdown(doc_ir: &DocumentIr, asset_dir_name: Option<&str>) -> String {
    let mut out = String::new();
    let mut fig_idx = 0usize;

    for (p_idx, page) in doc_ir.pages.iter().enumerate() {
        if p_idx > 0 {
            out.push_str("\n---\n\n");
        }
        let mut blocks: Vec<&BlockIr> = page.blocks.iter().collect();
        blocks.sort_by_key(|b| b.reading_order());

        for block in blocks {
            match block {
                BlockIr::Heading { level, lines, .. } => {
                    let hashes = "#".repeat((*level).clamp(1, 6) as usize);
                    let txt = lines
                        .iter()
                        .map(|l| l.text.trim())
                        .collect::<Vec<_>>()
                        .join(" ");
                    out.push_str(&format!("{hashes} {txt}\n\n"));
                }
                BlockIr::Paragraph { lines, .. } => {
                    for l in lines {
                        out.push_str(l.text.trim());
                        out.push('\n');
                    }
                    out.push('\n');
                }
                BlockIr::List { ordered, items, .. } => {
                    for (i, lines) in items.iter().enumerate() {
                        let body = lines
                            .iter()
                            .map(|l| l.text.trim())
                            .collect::<Vec<_>>()
                            .join(" ");
                        if *ordered {
                            out.push_str(&format!("{}. {body}\n", i + 1));
                        } else {
                            out.push_str(&format!("- {body}\n"));
                        }
                    }
                    out.push('\n');
                }
                BlockIr::Table {
                    rows, cols, cells, ..
                } => {
                    let has_merge = cells.iter().any(|c| c.rowspan > 1 || c.colspan > 1);
                    let rows = (*rows).max(1) as usize;
                    let cols = (*cols).max(1) as usize;
                    if has_merge {
                        out.push_str("<table>\n");
                        for r in 0..rows {
                            out.push_str("  <tr>");
                            for c in 0..cols {
                                if let Some(cell) = cells
                                    .iter()
                                    .find(|cell| cell.row as usize == r && cell.col as usize == c)
                                {
                                    let tag = if r == 0 { "th" } else { "td" };
                                    let mut attrs = String::new();
                                    if cell.colspan > 1 {
                                        attrs.push_str(&format!(" colspan=\"{}\"", cell.colspan));
                                    }
                                    if cell.rowspan > 1 {
                                        attrs.push_str(&format!(" rowspan=\"{}\"", cell.rowspan));
                                    }
                                    out.push_str(&format!(
                                        "<{tag}{attrs}>{}</{tag}>",
                                        html_escape(&cell.text)
                                    ));
                                }
                            }
                            out.push_str("</tr>\n");
                        }
                        out.push_str("</table>\n\n");
                    } else {
                        let mut grid = vec![vec![String::new(); cols]; rows];
                        for cell in cells {
                            if (cell.row as usize) < rows && (cell.col as usize) < cols {
                                grid[cell.row as usize][cell.col as usize] =
                                    md_escape_cell(&cell.text);
                            }
                        }
                        for (r_idx, row) in grid.iter().enumerate() {
                            out.push_str("| ");
                            out.push_str(&row.join(" | "));
                            out.push_str(" |\n");
                            if r_idx == 0 {
                                out.push('|');
                                for _ in 0..cols {
                                    out.push_str(" --- |");
                                }
                                out.push('\n');
                            }
                        }
                        out.push('\n');
                    }
                }
                BlockIr::Figure {
                    caption,
                    png_base64,
                    ..
                } => {
                    fig_idx += 1;
                    let alt = caption.as_deref().unwrap_or("Hình minh họa");
                    if png_base64.is_some()
                        && let Some(dir) = asset_dir_name
                    {
                        out.push_str(&format!("![{alt}]({dir}/fig_{fig_idx}.png)\n\n"));
                    } else if let Some(cap) = caption {
                        out.push_str(&format!("*[{cap}]*\n\n"));
                    }
                }
                BlockIr::Header { text, .. } | BlockIr::Footer { text, .. } => {
                    let _ = text;
                }
            }
        }
    }
    out
}

pub fn export_markdown(doc_ir: &DocumentIr, out_path: &Path) -> Result<(), String> {
    let stem = out_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("document");
    let assets_dir_name = format!("{stem}_assets");
    let assets_dir = out_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .join(&assets_dir_name);

    let mut fig_idx = 0usize;
    let mut wrote_any_asset = false;
    for page in &doc_ir.pages {
        for block in &page.blocks {
            if let BlockIr::Figure {
                png_base64: Some(b64),
                ..
            } = block
                && let Ok(bytes) = BASE64.decode(b64.trim())
            {
                fig_idx += 1;
                std::fs::create_dir_all(&assets_dir).map_err(|e| e.to_string())?;
                std::fs::write(assets_dir.join(format!("fig_{fig_idx}.png")), bytes)
                    .map_err(|e| e.to_string())?;
                wrote_any_asset = true;
            }
        }
    }

    let md = render_markdown(doc_ir, wrote_any_asset.then_some(assets_dir_name.as_str()));
    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(out_path, md).map_err(|e| format!("Không ghi được tệp Markdown: {e}"))
}
