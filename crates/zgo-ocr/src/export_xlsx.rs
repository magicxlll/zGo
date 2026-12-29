//! Pure-Rust Excel (`.xlsx`) exporters using `rust_xlsxwriter`:
//! 1. `export_table_xlsx`: exports tables detected in `DocumentIr` with merge ranges & autofit.
//! 2. `export_extraction_xlsx_3sheet`: accounting-grade 3-sheet workbook (`Tong_Hop`, `Chi_Tiet`,
//!    `Nhat_Ky_Kiem_Tra`) with dynamic `SUMIF`/`SUM` formulas and Conditional Formatting highlights.

use std::path::Path;

use rust_xlsxwriter::{
    Color, ConditionalFormatCell, ConditionalFormatCellRule, ConditionalFormatFormula, Format,
    FormatAlign, FormatBorder, Formula, Workbook,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    ir::{BlockIr, DocumentIr},
    schema::{ExtractionSchema, FieldType},
    verify::parse_vn_number,
};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AuditLogEntry {
    pub file: String,
    pub pages: String,
    pub status: String,
    pub engine: String,
    pub elapsed_ms: u64,
    pub tokens_est: u64,
    pub note: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ExtractionJobResult {
    pub job_id: String,
    pub records: Vec<Value>,
    pub audit_logs: Vec<AuditLogEntry>,
}

fn col_letter(idx: u16) -> String {
    let mut n = idx as u32 + 1;
    let mut s = String::new();
    while n > 0 {
        let rem = (n - 1) % 26;
        s.insert(0, (b'A' + rem as u8) as char);
        n = (n - 1) / 26;
    }
    s
}

/// Exports detected tables (or fallback text rows) from `DocumentIr` into `.xlsx`.
pub fn export_table_xlsx(doc_ir: &DocumentIr, out_path: &Path) -> Result<(), String> {
    let mut wb = Workbook::new();
    let header_fmt = Format::new()
        .set_bold()
        .set_background_color(Color::RGB(0xE5F2EE))
        .set_font_color(Color::RGB(0x161614))
        .set_border(FormatBorder::Thin)
        .set_align(FormatAlign::VerticalCenter);
    let cell_fmt = Format::new()
        .set_border(FormatBorder::Thin)
        .set_align(FormatAlign::VerticalCenter)
        .set_text_wrap();
    let num_fmt = Format::new()
        .set_border(FormatBorder::Thin)
        .set_num_format("#,##0.##");

    let mut table_count = 0usize;
    for page in &doc_ir.pages {
        for block in &page.blocks {
            if let BlockIr::Table {
                rows, cols, cells, ..
            } = block
            {
                table_count += 1;
                let ws = wb.add_worksheet();
                ws.set_name(format!("Bang_{table_count}"))
                    .map_err(|e| e.to_string())?;
                for c in cells {
                    let r = c.row;
                    let col = c.col as u16;
                    let cs = c.colspan.max(1) as u16;
                    let rs = c.rowspan.max(1);
                    let fmt = if r == 0 { &header_fmt } else { &cell_fmt };
                    if rs > 1 || cs > 1 {
                        ws.merge_range(r, col, r + rs - 1, col + cs - 1, &c.text, fmt)
                            .map_err(|e| e.to_string())?;
                    } else if r > 0
                        && let Some(num) = parse_vn_number(&c.text)
                    {
                        ws.write_number_with_format(r, col, num, &num_fmt)
                            .map_err(|e| e.to_string())?;
                    } else {
                        ws.write_string_with_format(r, col, &c.text, fmt)
                            .map_err(|e| e.to_string())?;
                    }
                }
                if *rows > 0 && *cols > 0 {
                    let _ = ws.autofilter(0, 0, rows - 1, (*cols as u16).saturating_sub(1));
                }
                ws.set_freeze_panes(1, 0).map_err(|e| e.to_string())?;
                ws.autofit();
            }
        }
    }

    if table_count == 0 {
        let ws = wb.add_worksheet();
        ws.set_name("Noi_Dung").map_err(|e| e.to_string())?;
        ws.write_string_with_format(0, 0, "Trang", &header_fmt)
            .map_err(|e| e.to_string())?;
        ws.write_string_with_format(0, 1, "Noi_Dung", &header_fmt)
            .map_err(|e| e.to_string())?;
        let mut r = 1u32;
        for page in &doc_ir.pages {
            for line in page.plain_text().lines() {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                ws.write_number_with_format(r, 0, (page.page_index + 1) as f64, &cell_fmt)
                    .map_err(|e| e.to_string())?;
                ws.write_string_with_format(r, 1, trimmed, &cell_fmt)
                    .map_err(|e| e.to_string())?;
                r += 1;
            }
        }
        ws.autofit();
    }

    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    wb.save(out_path)
        .map_err(|e| format!("Không lưu được tệp Excel: {e}"))
}

/// Exports structured AI extraction results to a 3-sheet workbook:
/// `Tong_Hop` (with `SUMIF`/`Chenh_Lech`/`SUM` + Conditional Formatting), `Chi_Tiet`, and `Nhat_Ky_Kiem_Tra`.
pub fn export_extraction_xlsx_3sheet(
    result: &ExtractionJobResult,
    schema: &ExtractionSchema,
    out_path: &Path,
) -> Result<(), String> {
    let mut wb = Workbook::new();

    let header_fmt = Format::new()
        .set_bold()
        .set_background_color(Color::RGB(0x1B6B5A))
        .set_font_color(Color::RGB(0xFFFFFF))
        .set_border(FormatBorder::Thin)
        .set_align(FormatAlign::VerticalCenter);
    let text_fmt = Format::new()
        .set_border(FormatBorder::Thin)
        .set_align(FormatAlign::VerticalCenter)
        .set_text_wrap();
    let num_fmt = Format::new()
        .set_border(FormatBorder::Thin)
        .set_num_format("#,##0.##");
    let cur_fmt = Format::new()
        .set_border(FormatBorder::Thin)
        .set_num_format("#,##0");
    let pct_fmt = Format::new()
        .set_border(FormatBorder::Thin)
        .set_num_format("0.0%");
    let total_label_fmt = Format::new()
        .set_bold()
        .set_background_color(Color::RGB(0xEFEDE8))
        .set_border(FormatBorder::Thin);
    let total_cur_fmt = Format::new()
        .set_bold()
        .set_background_color(Color::RGB(0xEFEDE8))
        .set_border(FormatBorder::Thin)
        .set_num_format("#,##0");

    let warn_fmt = Format::new().set_background_color(Color::RGB(0xFEF3C7));
    let err_fmt = Format::new()
        .set_background_color(Color::RGB(0xFEE2E2))
        .set_font_color(Color::RGB(0xB8322E));

    let has_line_items = schema
        .line_items
        .as_ref()
        .is_some_and(|items| !items.is_empty());

    // Sheet 1: Tong_Hop
    let ws_sum = wb.add_worksheet();
    ws_sum.set_name("Tong_Hop").map_err(|e| e.to_string())?;

    let mut sum_headers = vec!["Ma_Dong".to_string()];
    for f in &schema.summary_fields {
        sum_headers.push(f.label.clone());
    }
    let recon_col = if has_line_items {
        let c = sum_headers.len() as u16;
        sum_headers.push("Doi_Chieu_CT".to_string());
        sum_headers.push("Chenh_Lech".to_string());
        Some(c)
    } else {
        None
    };
    let audit_start_col = sum_headers.len() as u16;
    sum_headers.extend([
        "Nguon_File".to_string(),
        "Trang".to_string(),
        "Do_Tin_Cay".to_string(),
        "Can_Kiem_Tra".to_string(),
        "Ghi_Chu_Kiem_Tra".to_string(),
    ]);

    for (c, h) in sum_headers.iter().enumerate() {
        ws_sum
            .write_string_with_format(0, c as u16, h, &header_fmt)
            .map_err(|e| e.to_string())?;
    }

    // Detect total field index and line-item amount column for reconciliation formulas.
    let total_field_col = schema
        .summary_fields
        .iter()
        .position(|f| {
            let k = f.key.to_ascii_lowercase();
            k.contains("tong_tien") || k.contains("tong_cong") || k == "total" || k == "gia_tri"
        })
        .map(|pos| pos as u16 + 1);

    let line_item_fields = schema.line_items.clone().unwrap_or_default();
    let ct_amount_col_idx = line_item_fields.iter().position(|f| {
        let k = f.key.to_ascii_lowercase();
        k.contains("thanh_tien") || k.contains("amount") || k.contains("tong")
    });
    let ct_qty_col_idx = line_item_fields.iter().position(|f| {
        let k = f.key.to_ascii_lowercase();
        k.contains("so_luong") || k == "qty" || k == "sl"
    });
    let ct_price_col_idx = line_item_fields.iter().position(|f| {
        let k = f.key.to_ascii_lowercase();
        k.contains("don_gia") || k.contains("price")
    });
    // Prefix cols in Chi_Tiet: Ma_Dong, Ref_Key
    let ct_prefix = 2u16;
    let ct_amount_letter = ct_amount_col_idx.map(|i| col_letter(ct_prefix + i as u16));

    let mut detail_rows: Vec<(String, String, Value)> = Vec::new();
    for (idx, rec) in result.records.iter().enumerate() {
        let row = (idx + 1) as u32;
        let code = format!("CT-{:03}", idx + 1);
        ws_sum
            .write_string_with_format(row, 0, &code, &text_fmt)
            .map_err(|e| e.to_string())?;

        for (fi, f) in schema.summary_fields.iter().enumerate() {
            let col = fi as u16 + 1;
            let val = rec.get(&f.key);
            write_typed_cell(
                ws_sum,
                row,
                col,
                val,
                f.field_type,
                &text_fmt,
                &num_fmt,
                &cur_fmt,
            )?;
        }

        if let Some(rc) = recon_col {
            if let Some(ref amt_l) = ct_amount_letter {
                let sumif = format!(
                    "=SUMIF(Chi_Tiet!$A:$A,A{},Chi_Tiet!${amt_l}:${amt_l})",
                    row + 1
                );
                ws_sum
                    .write_formula_with_format(row, rc, Formula::new(sumif), &cur_fmt)
                    .map_err(|e| e.to_string())?;
                if let Some(tc) = total_field_col {
                    let tl = col_letter(tc);
                    let rl = col_letter(rc);
                    let diff = format!("={tl}{}-{rl}{}", row + 1, row + 1);
                    ws_sum
                        .write_formula_with_format(row, rc + 1, Formula::new(diff), &cur_fmt)
                        .map_err(|e| e.to_string())?;
                } else {
                    ws_sum
                        .write_number_with_format(row, rc + 1, 0.0, &cur_fmt)
                        .map_err(|e| e.to_string())?;
                }
            } else {
                ws_sum
                    .write_number_with_format(row, rc, 0.0, &cur_fmt)
                    .map_err(|e| e.to_string())?;
                ws_sum
                    .write_number_with_format(row, rc + 1, 0.0, &cur_fmt)
                    .map_err(|e| e.to_string())?;
            }
        }

        let src_file = rec
            .get("_source_file")
            .and_then(Value::as_str)
            .unwrap_or("");
        let page_str = rec
            .get("_page")
            .map(|v| v.to_string().trim_matches('"').to_string())
            .unwrap_or_default();
        let conf = rec
            .get("_confidence")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let needs_review = rec
            .get("_needs_review")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let note = rec
            .get("_review_note")
            .and_then(Value::as_str)
            .unwrap_or("");

        ws_sum
            .write_string_with_format(row, audit_start_col, src_file, &text_fmt)
            .map_err(|e| e.to_string())?;
        ws_sum
            .write_string_with_format(row, audit_start_col + 1, &page_str, &text_fmt)
            .map_err(|e| e.to_string())?;
        ws_sum
            .write_number_with_format(row, audit_start_col + 2, conf, &pct_fmt)
            .map_err(|e| e.to_string())?;
        ws_sum
            .write_boolean_with_format(row, audit_start_col + 3, needs_review, &text_fmt)
            .map_err(|e| e.to_string())?;
        ws_sum
            .write_string_with_format(row, audit_start_col + 4, note, &text_fmt)
            .map_err(|e| e.to_string())?;

        if has_line_items && let Some(items) = rec.get("line_items").and_then(Value::as_array) {
            let ref_key = schema
                .summary_fields
                .first()
                .and_then(|f| rec.get(&f.key))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            for item in items {
                detail_rows.push((code.clone(), ref_key.clone(), item.clone()));
            }
        }
    }

    // Total row at bottom of Tong_Hop.
    if !result.records.is_empty() {
        let last_data_row = result.records.len() as u32;
        let tot_row = last_data_row + 1;
        ws_sum
            .write_string_with_format(tot_row, 0, "TONG", &total_label_fmt)
            .map_err(|e| e.to_string())?;
        for (fi, f) in schema.summary_fields.iter().enumerate() {
            let col = fi as u16 + 1;
            if matches!(f.field_type, FieldType::Currency | FieldType::Number) {
                let l = col_letter(col);
                let formula = format!("=SUM({l}2:{l}{})", last_data_row + 1);
                ws_sum
                    .write_formula_with_format(tot_row, col, Formula::new(formula), &total_cur_fmt)
                    .map_err(|e| e.to_string())?;
            } else {
                ws_sum
                    .write_string_with_format(tot_row, col, "", &total_label_fmt)
                    .map_err(|e| e.to_string())?;
            }
        }
        if let Some(rc) = recon_col {
            for c in [rc, rc + 1] {
                let l = col_letter(c);
                let formula = format!("=SUM({l}2:{l}{})", last_data_row + 1);
                ws_sum
                    .write_formula_with_format(tot_row, c, Formula::new(formula), &total_cur_fmt)
                    .map_err(|e| e.to_string())?;
            }
        }

        // Conditional Formatting: Amber for needs_review == TRUE or confidence < 0.80.
        let last_col = (sum_headers.len() as u16).saturating_sub(1);
        let review_col_letter = col_letter(audit_start_col + 3);
        let conf_col_letter = col_letter(audit_start_col + 2);
        let cf_formula = format!("=OR(${review_col_letter}2=TRUE, ${conf_col_letter}2<0.8)");
        let cf_warn = ConditionalFormatFormula::new()
            .set_rule(Formula::new(cf_formula))
            .set_format(&warn_fmt);
        ws_sum
            .add_conditional_format(1, 0, last_data_row, last_col, &cf_warn)
            .map_err(|e| e.to_string())?;

        // Conditional Formatting: Red on Chenh_Lech != 0.
        if let Some(rc) = recon_col {
            let cf_err = ConditionalFormatCell::new()
                .set_rule(ConditionalFormatCellRule::NotEqualTo(0.0))
                .set_format(&err_fmt);
            ws_sum
                .add_conditional_format(1, rc + 1, last_data_row, rc + 1, &cf_err)
                .map_err(|e| e.to_string())?;
        }

        let _ = ws_sum.autofilter(0, 0, last_data_row, last_col);
    }

    ws_sum.set_freeze_panes(1, 0).map_err(|e| e.to_string())?;
    ws_sum.autofit();

    // Sheet 2: Chi_Tiet (when schema includes line items)
    if has_line_items {
        let ws_ct = wb.add_worksheet();
        ws_ct.set_name("Chi_Tiet").map_err(|e| e.to_string())?;
        let mut ct_headers = vec!["Ma_Dong".to_string(), "Chung_Tu".to_string()];
        for f in &line_item_fields {
            ct_headers.push(f.label.clone());
        }
        ct_headers.extend(["Nguon_File".to_string(), "Trang".to_string()]);
        for (c, h) in ct_headers.iter().enumerate() {
            ws_ct
                .write_string_with_format(0, c as u16, h, &header_fmt)
                .map_err(|e| e.to_string())?;
        }
        for (i, (code, ref_key, item)) in detail_rows.iter().enumerate() {
            let row = (i + 1) as u32;
            ws_ct
                .write_string_with_format(row, 0, code, &text_fmt)
                .map_err(|e| e.to_string())?;
            ws_ct
                .write_string_with_format(row, 1, ref_key, &text_fmt)
                .map_err(|e| e.to_string())?;
            for (fi, f) in line_item_fields.iter().enumerate() {
                let col = ct_prefix + fi as u16;
                if Some(fi) == ct_amount_col_idx
                    && item.get(&f.key).is_none()
                    && let (Some(qi), Some(pi)) = (ct_qty_col_idx, ct_price_col_idx)
                {
                    let ql = col_letter(ct_prefix + qi as u16);
                    let pl = col_letter(ct_prefix + pi as u16);
                    let formula = format!("={ql}{}*{pl}{}", row + 1, row + 1);
                    ws_ct
                        .write_formula_with_format(row, col, Formula::new(formula), &cur_fmt)
                        .map_err(|e| e.to_string())?;
                } else {
                    write_typed_cell(
                        ws_ct,
                        row,
                        col,
                        item.get(&f.key),
                        f.field_type,
                        &text_fmt,
                        &num_fmt,
                        &cur_fmt,
                    )?;
                }
            }
            let src = item
                .get("_source_file")
                .and_then(Value::as_str)
                .unwrap_or("");
            let pg = item
                .get("_page")
                .map(|v| v.to_string().trim_matches('"').to_string())
                .unwrap_or_default();
            let base = ct_prefix + line_item_fields.len() as u16;
            ws_ct
                .write_string_with_format(row, base, src, &text_fmt)
                .map_err(|e| e.to_string())?;
            ws_ct
                .write_string_with_format(row, base + 1, &pg, &text_fmt)
                .map_err(|e| e.to_string())?;
        }
        ws_ct.set_freeze_panes(1, 0).map_err(|e| e.to_string())?;
        ws_ct.autofit();
    }

    // Sheet 3: Nhat_Ky_Kiem_Tra
    let ws_log = wb.add_worksheet();
    ws_log
        .set_name("Nhat_Ky_Kiem_Tra")
        .map_err(|e| e.to_string())?;
    let log_headers = [
        "Tep_Nguon",
        "Trang",
        "Trang_Thai",
        "Dong_Co",
        "Thoi_Gian_ms",
        "Token_Uoc_Tinh",
        "Ghi_Chu",
    ];
    for (c, h) in log_headers.iter().enumerate() {
        ws_log
            .write_string_with_format(0, c as u16, *h, &header_fmt)
            .map_err(|e| e.to_string())?;
    }
    for (i, entry) in result.audit_logs.iter().enumerate() {
        let r = (i + 1) as u32;
        ws_log
            .write_string_with_format(r, 0, &entry.file, &text_fmt)
            .map_err(|e| e.to_string())?;
        ws_log
            .write_string_with_format(r, 1, &entry.pages, &text_fmt)
            .map_err(|e| e.to_string())?;
        ws_log
            .write_string_with_format(r, 2, &entry.status, &text_fmt)
            .map_err(|e| e.to_string())?;
        ws_log
            .write_string_with_format(r, 3, &entry.engine, &text_fmt)
            .map_err(|e| e.to_string())?;
        ws_log
            .write_number_with_format(r, 4, entry.elapsed_ms as f64, &num_fmt)
            .map_err(|e| e.to_string())?;
        ws_log
            .write_number_with_format(r, 5, entry.tokens_est as f64, &num_fmt)
            .map_err(|e| e.to_string())?;
        ws_log
            .write_string_with_format(r, 6, &entry.note, &text_fmt)
            .map_err(|e| e.to_string())?;
    }
    ws_log.set_freeze_panes(1, 0).map_err(|e| e.to_string())?;
    ws_log.autofit();

    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    wb.save(out_path)
        .map_err(|e| format!("Không lưu được tệp Excel 3 sheet: {e}"))
}

#[allow(clippy::too_many_arguments)]
fn write_typed_cell(
    ws: &mut rust_xlsxwriter::Worksheet,
    row: u32,
    col: u16,
    val: Option<&Value>,
    ftype: FieldType,
    text_fmt: &Format,
    num_fmt: &Format,
    cur_fmt: &Format,
) -> Result<(), String> {
    let Some(v) = val else {
        ws.write_string_with_format(row, col, "", text_fmt)
            .map_err(|e| e.to_string())?;
        return Ok(());
    };
    if v.is_null() {
        ws.write_string_with_format(row, col, "", text_fmt)
            .map_err(|e| e.to_string())?;
        return Ok(());
    }
    match ftype {
        FieldType::Currency => {
            if let Some(n) = v.as_f64().or_else(|| v.as_str().and_then(parse_vn_number)) {
                ws.write_number_with_format(row, col, n, cur_fmt)
                    .map_err(|e| e.to_string())?;
            } else {
                ws.write_string_with_format(row, col, value_to_plain(v), text_fmt)
                    .map_err(|e| e.to_string())?;
            }
        }
        FieldType::Number | FieldType::Percent => {
            if let Some(n) = v.as_f64().or_else(|| v.as_str().and_then(parse_vn_number)) {
                ws.write_number_with_format(row, col, n, num_fmt)
                    .map_err(|e| e.to_string())?;
            } else {
                ws.write_string_with_format(row, col, value_to_plain(v), text_fmt)
                    .map_err(|e| e.to_string())?;
            }
        }
        FieldType::Bool => {
            if let Some(b) = v.as_bool() {
                ws.write_boolean_with_format(row, col, b, text_fmt)
                    .map_err(|e| e.to_string())?;
            } else {
                ws.write_string_with_format(row, col, value_to_plain(v), text_fmt)
                    .map_err(|e| e.to_string())?;
            }
        }
        FieldType::Text | FieldType::Date => {
            ws.write_string_with_format(row, col, value_to_plain(v), text_fmt)
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn value_to_plain(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}
