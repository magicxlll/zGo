//! Heuristic layout & table reconstruction from word/line bounding boxes (Phase 1 pure Rust).

use crate::{
    ir::{BBox, BlockIr, LineIr, OcrPageRaw, PageIr, TableCell, WordIr},
    recipe::OcrLayoutMode,
};

fn is_ignored(bbox: &BBox, ignore_regions: &[BBox]) -> bool {
    let (cx, cy) = bbox.center();
    ignore_regions.iter().any(|r| r.contains_point(cx, cy))
}

fn filter_lines(lines: Vec<LineIr>, ignore_regions: &[BBox]) -> Vec<LineIr> {
    let mut kept = Vec::new();
    for line in lines {
        if !line.words.is_empty() {
            let words: Vec<WordIr> = line
                .words
                .into_iter()
                .filter(|w| !w.text.trim().is_empty() && !is_ignored(&w.bbox, ignore_regions))
                .collect();
            if words.is_empty() {
                continue;
            }
            let bbox = words
                .iter()
                .fold(words[0].bbox, |acc, w| acc.union(&w.bbox));
            let text = words
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            kept.push(LineIr { bbox, text, words });
        } else if !line.text.trim().is_empty() && !is_ignored(&line.bbox, ignore_regions) {
            kept.push(line);
        }
    }
    kept
}

fn sort_lines_reading_order(lines: &mut [LineIr]) {
    lines.sort_by(|a, b| {
        let ay = a.bbox.y + a.bbox.h * 0.5;
        let by = b.bbox.y + b.bbox.h * 0.5;
        let row_tol = a.bbox.h.min(b.bbox.h).max(0.012) * 0.55;
        if (ay - by).abs() <= row_tol {
            a.bbox.x.total_cmp(&b.bbox.x)
        } else {
            ay.total_cmp(&by)
        }
    });
}

/// Clusters lines into horizontal rows by Y-overlap.
fn group_into_rows(mut lines: Vec<LineIr>) -> Vec<Vec<WordIr>> {
    sort_lines_reading_order(&mut lines);
    let mut rows: Vec<(f32, f32, Vec<WordIr>)> = Vec::new();
    for line in lines {
        let words = if line.words.is_empty() {
            vec![WordIr {
                bbox: line.bbox,
                text: line.text,
                confidence: None,
            }]
        } else {
            line.words
        };
        for w in words {
            let cy = w.bbox.y + w.bbox.h * 0.5;
            let tol = w.bbox.h.max(0.012) * 0.6;
            if let Some(last) = rows.iter_mut().find(|r| (cy - r.0).abs() <= tol.max(r.1)) {
                let n = last.2.len() as f32;
                last.0 = (last.0 * n + cy) / (n + 1.0);
                last.1 = last.1.max(tol);
                last.2.push(w);
            } else {
                rows.push((cy, tol, vec![w]));
            }
        }
    }
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter()
        .map(|(_, _, mut ws)| {
            ws.sort_by(|a, b| a.bbox.x.total_cmp(&b.bbox.x));
            ws
        })
        .collect()
}

/// Detects table column boundaries via vertical gap projection across row word spans.
fn build_table_from_words(lines: Vec<LineIr>, reading_order: u32) -> Option<BlockIr> {
    let rows = group_into_rows(lines);
    if rows.len() < 2 {
        return None;
    }

    // Build cell segments inside each row by splitting on large horizontal gaps.
    type RowCell = (f32, f32, String, BBox, Option<f32>);
    let mut row_cells: Vec<Vec<RowCell>> = Vec::with_capacity(rows.len());
    let mut all_bbox: Option<BBox> = None;
    let bins = 200usize;
    let mut occupancy = vec![0u32; bins];

    for row in &rows {
        let mut cells = Vec::new();
        let median_h = row
            .iter()
            .map(|w| w.bbox.h)
            .fold(0.0f32, f32::max)
            .max(0.012);
        let gap_thresh = (median_h * 1.45).clamp(0.018, 0.065);

        let mut cur_text = String::new();
        let mut cur_bbox = BBox::default();
        let mut cur_conf_sum = 0.0f32;
        let mut cur_conf_n = 0usize;
        let mut started = false;

        for w in row {
            all_bbox = Some(match all_bbox {
                Some(b) => b.union(&w.bbox),
                None => w.bbox,
            });
            if started && (w.bbox.x - (cur_bbox.x + cur_bbox.w)) > gap_thresh {
                cells.push((
                    cur_bbox.x,
                    cur_bbox.x + cur_bbox.w,
                    cur_text.trim().to_string(),
                    cur_bbox,
                    (cur_conf_n > 0).then_some(cur_conf_sum / cur_conf_n as f32),
                ));
                cur_text.clear();
                cur_conf_sum = 0.0;
                cur_conf_n = 0;
                started = false;
            }
            if !started {
                cur_bbox = w.bbox;
                cur_text.push_str(&w.text);
                started = true;
            } else {
                cur_bbox = cur_bbox.union(&w.bbox);
                cur_text.push(' ');
                cur_text.push_str(&w.text);
            }
            if let Some(c) = w.confidence {
                cur_conf_sum += c;
                cur_conf_n += 1;
            }
        }
        if started {
            cells.push((
                cur_bbox.x,
                cur_bbox.x + cur_bbox.w,
                cur_text.trim().to_string(),
                cur_bbox,
                (cur_conf_n > 0).then_some(cur_conf_sum / cur_conf_n as f32),
            ));
        }

        for &(x0, x1, _, _, _) in &cells {
            let b0 = ((x0 * bins as f32).floor() as usize).min(bins - 1);
            let b1 = ((x1 * bins as f32).ceil() as usize).min(bins);
            for slot in occupancy.iter_mut().take(b1.max(b0 + 1)).skip(b0) {
                *slot += 1;
            }
        }
        row_cells.push(cells);
    }

    // Derive column bands from contiguous occupied bins.
    let mut col_ranges: Vec<(f32, f32)> = Vec::new();
    let mut in_band = false;
    let mut start = 0usize;
    for (i, &count) in occupancy.iter().enumerate() {
        if count > 0 && !in_band {
            in_band = true;
            start = i;
        } else if count == 0 && in_band {
            in_band = false;
            col_ranges.push((start as f32 / bins as f32, i as f32 / bins as f32));
        }
    }
    if in_band {
        col_ranges.push((start as f32 / bins as f32, 1.0));
    }
    if col_ranges.len() < 2 {
        return None;
    }

    let mut cells = Vec::new();
    let mut occupied = vec![vec![false; col_ranges.len()]; row_cells.len()];
    for (r_idx, r) in row_cells.into_iter().enumerate() {
        for (x0, x1, text, bbox, conf) in r {
            let first_col = col_ranges
                .iter()
                .position(|&(c0, c1)| x0 <= c1 && x1 >= c0)
                .unwrap_or(0);
            let last_col = col_ranges
                .iter()
                .rposition(|&(c0, c1)| x0 <= c1 && x1 >= c0)
                .unwrap_or(first_col);
            let colspan = (last_col.saturating_sub(first_col) + 1) as u32;
            if !occupied[r_idx][first_col] {
                let end_c = last_col.min(col_ranges.len() - 1) + 1;
                for slot in occupied[r_idx].iter_mut().take(end_c).skip(first_col) {
                    *slot = true;
                }
                cells.push(TableCell {
                    row: r_idx as u32,
                    col: first_col as u32,
                    rowspan: 1,
                    colspan,
                    text,
                    bbox: Some(bbox),
                    confidence: conf,
                });
            }
        }
    }

    Some(BlockIr::Table {
        reading_order,
        bbox: all_bbox.unwrap_or_default(),
        rows: rows.len() as u32,
        cols: col_ranges.len() as u32,
        cells,
    })
}

/// Converts raw OCR/PDF pages into structured `PageIr` blocks honoring `mode` and `ignore_regions`.
pub fn build_page_ir(raw: OcrPageRaw, mode: OcrLayoutMode, ignore_regions: &[BBox]) -> PageIr {
    let mut lines = filter_lines(raw.lines, ignore_regions);
    sort_lines_reading_order(&mut lines);

    let mut conf_sum = 0.0f32;
    let mut conf_n = 0usize;
    for l in &lines {
        for w in &l.words {
            if let Some(c) = w.confidence {
                conf_sum += c;
                conf_n += 1;
            }
        }
    }
    let confidence = if conf_n > 0 {
        conf_sum / conf_n as f32
    } else if !lines.is_empty() {
        0.85
    } else {
        0.0
    };

    let mut blocks: Vec<BlockIr> = Vec::new();
    let mut order = 0u32;

    match mode {
        OcrLayoutMode::SingleLine => {
            if !lines.is_empty() {
                let bbox = lines
                    .iter()
                    .fold(lines[0].bbox, |acc, l| acc.union(&l.bbox));
                let text = lines
                    .iter()
                    .map(|l| l.text.trim())
                    .collect::<Vec<_>>()
                    .join(" ");
                blocks.push(BlockIr::Paragraph {
                    reading_order: order,
                    bbox,
                    lines: vec![LineIr {
                        bbox,
                        text,
                        words: Vec::new(),
                    }],
                });
                order += 1;
            }
        }
        OcrLayoutMode::Code => {
            if !lines.is_empty() {
                let bbox = lines
                    .iter()
                    .fold(lines[0].bbox, |acc, l| acc.union(&l.bbox));
                blocks.push(BlockIr::Paragraph {
                    reading_order: order,
                    bbox,
                    lines,
                });
                order += 1;
            }
        }
        OcrLayoutMode::Table => {
            if let Some(table) = build_table_from_words(lines.clone(), order) {
                blocks.push(table);
                order += 1;
            } else if !lines.is_empty() {
                let bbox = lines
                    .iter()
                    .fold(lines[0].bbox, |acc, l| acc.union(&l.bbox));
                blocks.push(BlockIr::Paragraph {
                    reading_order: order,
                    bbox,
                    lines,
                });
                order += 1;
            }
        }
        OcrLayoutMode::Natural => {
            // Preserve native tables/figures from macOS 26+ Vision or pdf_oxide.
            let mut has_native_table = false;
            for nb in raw.native_tables {
                if matches!(nb, BlockIr::Table { .. }) {
                    has_native_table = true;
                }
                blocks.push(nb);
            }

            if !has_native_table
                && lines.len() >= 3
                && looks_like_table(&lines)
                && let Some(tbl) = build_table_from_words(lines.clone(), order)
            {
                blocks.push(tbl);
                order += 1;
            } else {
                // Gap-tree paragraph grouping based on vertical spacing and height jumps (headings).
                let avg_h = if lines.is_empty() {
                    0.02
                } else {
                    lines.iter().map(|l| l.bbox.h).sum::<f32>() / lines.len() as f32
                }
                .max(0.01);

                let mut cur_group: Vec<LineIr> = Vec::new();
                for line in lines {
                    if let Some(prev) = cur_group.last() {
                        let gap = line.bbox.y - (prev.bbox.y + prev.bbox.h);
                        let is_list_item = line.text.trim_start().starts_with("- ")
                            || line.text.trim_start().starts_with("• ");
                        if gap > avg_h * 0.9 || is_list_item {
                            blocks.push(finalize_text_group(cur_group, avg_h, order));
                            order += 1;
                            cur_group = Vec::new();
                        }
                    }
                    cur_group.push(line);
                }
                if !cur_group.is_empty() {
                    blocks.push(finalize_text_group(cur_group, avg_h, order));
                    order += 1;
                }
            }
        }
    }
    let _ = order;

    PageIr {
        page_index: raw.page_index,
        width_px: raw.width_px,
        height_px: raw.height_px,
        rotation_deg: raw.rotation_deg,
        engine_used: raw.engine_used,
        confidence,
        warnings: raw.warnings,
        blocks,
    }
}

fn looks_like_table(lines: &[LineIr]) -> bool {
    let mut multi_col_lines = 0usize;
    for l in lines {
        if l.words.len() < 2 {
            continue;
        }
        let h = l.bbox.h.max(0.012);
        let mut gaps = 0usize;
        for pair in l.words.windows(2) {
            if pair[1].bbox.x - (pair[0].bbox.x + pair[0].bbox.w) > h * 1.8 {
                gaps += 1;
            }
        }
        if gaps >= 1 {
            multi_col_lines += 1;
        }
    }
    multi_col_lines * 2 >= lines.len()
}

fn finalize_text_group(lines: Vec<LineIr>, avg_h: f32, reading_order: u32) -> BlockIr {
    let bbox = lines
        .iter()
        .fold(lines[0].bbox, |acc, l| acc.union(&l.bbox));
    let max_h = lines.iter().map(|l| l.bbox.h).fold(0.0f32, f32::max);
    if lines.len() <= 2 && max_h > avg_h * 1.32 && lines[0].text.chars().count() <= 120 {
        return BlockIr::Heading {
            level: if max_h > avg_h * 1.65 { 1 } else { 2 },
            reading_order,
            bbox,
            lines,
        };
    }
    BlockIr::Paragraph {
        reading_order,
        bbox,
        lines,
    }
}
