//! BAML-style SAP-lite JSON repair, Vietnamese arithmetic/MST/date verifier, entity normalization,
//! evidence grounding, and targeted retry prompts.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{
    chunker::OpenTableState,
    schema::{ExtractionSchema, FieldType},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerifyOutcome {
    pub records: Vec<Value>,
    pub open_table_state: Option<OpenTableState>,
    pub retry_prompt: Option<String>,
    pub issues: Vec<String>,
}

/// Repairs malformed JSON outputs (markdown fences, prose prefix/suffix, trailing commas).
pub fn repair_json_sap_lite(raw: &str) -> Result<Value, String> {
    let trimmed = raw.trim();
    if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
        return Ok(v);
    }

    // Strip markdown code fences if present.
    let unfenced = if let Some(start) = trimmed.find("```") {
        let after = &trimmed[start + 3..];
        let body_start = after.find('\n').map(|i| i + 1).unwrap_or(0);
        let body = &after[body_start..];
        body.rfind("```")
            .map(|end| &body[..end])
            .unwrap_or(body)
            .trim()
    } else {
        trimmed
    };

    if let Ok(v) = serde_json::from_str::<Value>(unfenced) {
        return Ok(v);
    }

    // Extract outermost balanced `{ ... }` or `[ ... ]`.
    let candidate = extract_balanced_json(unfenced).unwrap_or(unfenced);
    if let Ok(v) = serde_json::from_str::<Value>(candidate) {
        return Ok(v);
    }

    // Remove trailing commas before `}` or `]`.
    let mut cleaned = String::with_capacity(candidate.len());
    let chars: Vec<char> = candidate.chars().collect();
    for i in 0..chars.len() {
        if chars[i] == ',' {
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            if j < chars.len() && (chars[j] == '}' || chars[j] == ']') {
                continue;
            }
        }
        cleaned.push(chars[i]);
    }
    serde_json::from_str::<Value>(&cleaned)
        .map_err(|e| format!("Không parse được JSON đầu ra: {e}"))
}

fn extract_balanced_json(s: &str) -> Option<&str> {
    let start = s.find(['{', '['])?;
    let bytes = s.as_bytes();
    let mut stack = Vec::new();
    let mut in_str = false;
    let mut escaped = false;
    for (i, &b) in bytes.iter().enumerate().skip(start) {
        if in_str {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_str = false;
            }
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'{' => stack.push(b'}'),
            b'[' => stack.push(b']'),
            b'}' | b']' if stack.last() == Some(&b) => {
                stack.pop();
                if stack.is_empty() {
                    return Some(&s[start..=i]);
                }
            }
            _ => {}
        }
    }
    None
}

/// Parses Vietnamese/international currency & numeric strings (`1.250.000`, `1,250,000.50`, `12.500.000đ`).
pub fn parse_vn_number(raw: &str) -> Option<f64> {
    let s: String = raw
        .trim()
        .replace(['đ', 'Đ', '₫', ' ', '\u{00A0}'], "")
        .replace("VND", "")
        .replace("vnd", "")
        .replace("USD", "")
        .replace('$', "");
    if s.is_empty() {
        return None;
    }
    let sign = if s.starts_with('-') { -1.0 } else { 1.0 };
    let body = s.trim_start_matches(['+', '-']);
    if body.is_empty()
        || !body
            .chars()
            .all(|c| c.is_ascii_digit() || c == '.' || c == ',')
    {
        return None;
    }

    let dots = body.matches('.').count();
    let commas = body.matches(',').count();
    let normalized = if dots > 0 && commas > 0 {
        let last_dot = body.rfind('.').unwrap_or(0);
        let last_comma = body.rfind(',').unwrap_or(0);
        if last_comma > last_dot {
            body.replace('.', "").replace(',', ".")
        } else {
            body.replace(',', "")
        }
    } else if dots > 1 {
        body.replace('.', "")
    } else if commas > 1 {
        body.replace(',', "")
    } else if dots == 1 {
        let frac_len = body.len() - body.find('.').unwrap_or(0) - 1;
        if frac_len == 3 && body.len() >= 5 {
            body.replace('.', "")
        } else {
            body.to_string()
        }
    } else if commas == 1 {
        let frac_len = body.len() - body.find(',').unwrap_or(0) - 1;
        if frac_len == 3 && body.len() >= 5 {
            body.replace(',', "")
        } else {
            body.replace(',', ".")
        }
    } else {
        body.to_string()
    };

    normalized.parse::<f64>().ok().map(|v| v * sign)
}

/// Validates Vietnamese tax code (`10` digits or `10-3` digits).
pub fn is_valid_vn_mst(raw: &str) -> bool {
    let s = raw.trim();
    if s.len() == 10 {
        return s.bytes().all(|b| b.is_ascii_digit());
    }
    if s.len() == 14 && s.as_bytes()[10] == b'-' {
        return s[..10].bytes().all(|b| b.is_ascii_digit())
            && s[11..].bytes().all(|b| b.is_ascii_digit());
    }
    false
}

/// Validates `DD/MM/YYYY` calendar dates.
pub fn is_valid_vn_date(raw: &str) -> bool {
    let parts: Vec<&str> = raw.trim().split('/').collect();
    if parts.len() != 3 {
        return false;
    }
    let (Ok(d), Ok(m), Ok(y)) = (
        parts[0].parse::<u32>(),
        parts[1].parse::<u32>(),
        parts[2].parse::<u32>(),
    ) else {
        return false;
    };
    if !(1900..=2100).contains(&y) || !(1..=12).contains(&m) || d == 0 {
        return false;
    }
    let max_d = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (y.is_multiple_of(4) && !y.is_multiple_of(100)) || y.is_multiple_of(400) {
                29
            } else {
                28
            }
        }
        _ => return false,
    };
    d <= max_d
}

fn num_from(obj: &Map<String, Value>, keys: &[&str]) -> Option<f64> {
    for k in keys {
        if let Some(v) = obj.get(*k) {
            if let Some(n) = v.as_f64() {
                return Some(n);
            }
            if let Some(s) = v.as_str()
                && let Some(n) = parse_vn_number(s)
            {
                return Some(n);
            }
        }
    }
    None
}

/// Verifies extracted records deterministically (arithmetic, MST, date, grounding, dedup).
pub fn verify_extraction_output(
    raw_text: &str,
    schema: &ExtractionSchema,
    source_file: &str,
    evidence_corpus: Option<&str>,
) -> VerifyOutcome {
    let parsed = match repair_json_sap_lite(raw_text) {
        Ok(v) => v,
        Err(err) => {
            return VerifyOutcome {
                records: Vec::new(),
                open_table_state: None,
                retry_prompt: Some(format!(
                    "Kết quả trước bị lỗi JSON ({err}). Hãy chỉ trả về duy nhất JSON hợp lệ theo schema."
                )),
                issues: vec![err],
            };
        }
    };

    let open_table_state = parsed
        .get("open_table_state")
        .and_then(|v| serde_json::from_value::<OpenTableState>(v.clone()).ok());

    let raw_records = if let Some(arr) = parsed.get("records").and_then(Value::as_array) {
        arr.clone()
    } else if let Some(arr) = parsed.as_array() {
        arr.clone()
    } else if parsed.is_object() {
        vec![parsed]
    } else {
        Vec::new()
    };

    let evidence_lower = evidence_corpus.map(|s| s.to_lowercase());
    let mut verified = Vec::with_capacity(raw_records.len());
    let mut all_issues = Vec::new();
    let mut seen_keys = HashSet::new();
    let mut critical_error = false;

    for mut rec in raw_records {
        let Some(obj) = rec.as_object_mut() else {
            continue;
        };
        obj.entry("_source_file".to_string())
            .or_insert_with(|| Value::String(source_file.to_string()));
        let mut notes = Vec::new();
        let mut conf = obj
            .get("_confidence")
            .and_then(Value::as_f64)
            .unwrap_or(0.85)
            .clamp(0.0, 1.0);

        // Normalize currency/number strings in summary fields.
        for f in &schema.summary_fields {
            if matches!(
                f.field_type,
                FieldType::Currency | FieldType::Number | FieldType::Percent
            ) && let Some(Value::String(s)) = obj.get(&f.key)
                && let Some(n) = parse_vn_number(s)
            {
                obj.insert(f.key.clone(), Value::from(n));
            }
            if f.required && obj.get(&f.key).is_none_or(Value::is_null) {
                notes.push(format!("Thiếu trường bắt buộc: {}", f.label));
                conf = conf.min(0.6);
            }
            if f.key.contains("mst")
                && let Some(Value::String(mst)) = obj.get(&f.key)
                && !mst.trim().is_empty()
                && !is_valid_vn_mst(mst)
            {
                notes.push(format!("MST không đúng định dạng VN: {mst}"));
                conf = conf.min(0.65);
            }
            if f.field_type == FieldType::Date
                && let Some(Value::String(d)) = obj.get(&f.key)
                && !d.trim().is_empty()
                && d.contains('/')
                && !is_valid_vn_date(d)
            {
                notes.push(format!("Ngày không hợp lệ: {d}"));
                conf = conf.min(0.7);
            }
        }

        // Arithmetic verification on invoices (`tien_hang + tien_thue == tong_tien`).
        let tien_hang = num_from(obj, &["tien_hang"]);
        let tien_thue = num_from(obj, &["tien_thue"]);
        let tong_tien = num_from(obj, &["tong_tien"]);
        if let (Some(th), Some(tt), Some(tc)) = (tien_hang, tien_thue, tong_tien)
            && ((th + tt) - tc).abs() > 2.0
        {
            notes.push(format!("Lệch tổng hóa đơn: {th:.0} + {tt:.0} ≠ {tc:.0}"));
            conf = conf.min(0.6);
            critical_error = true;
        }

        // Line-items verification (`so_luong * don_gia == thanh_tien` & sum vs `tien_hang`).
        if let Some(Value::Array(items)) = obj.get_mut("line_items") {
            let mut sum_items = 0.0f64;
            let mut has_item_amt = false;
            for item in items.iter_mut() {
                if let Some(io) = item.as_object_mut() {
                    let sl = num_from(io, &["so_luong", "sl", "qty"]);
                    let dg = num_from(io, &["don_gia", "price"]);
                    let tt = num_from(io, &["thanh_tien", "amount"]);
                    if let (Some(q), Some(p), Some(a)) = (sl, dg, tt)
                        && (q * p - a).abs() > 2.0
                    {
                        notes.push(format!("Lệch dòng hàng: {q} × {p:.0} ≠ {a:.0}"));
                        conf = conf.min(0.65);
                    }
                    if let Some(a) = tt {
                        sum_items += a;
                        has_item_amt = true;
                    }
                }
            }
            if has_item_amt
                && let Some(th) = tien_hang
                && (sum_items - th).abs() > 2.0
            {
                notes.push(format!(
                    "Lệch tổng chi tiết ({sum_items:.0}) ≠ Tiền hàng ({th:.0})"
                ));
                conf = conf.min(0.6);
                critical_error = true;
            }
        }

        // Grounding check against OCR/PDF text corpus (`langextract` principle).
        if let (Some(corpus), Some(ev)) = (
            evidence_lower.as_deref(),
            obj.get("_evidence").and_then(Value::as_str),
        ) {
            let needle = ev.trim().to_lowercase();
            if needle.chars().count() >= 6 && !corpus.contains(&needle) {
                notes.push("Trích dẫn _evidence không khớp trực tiếp văn bản gốc".to_string());
                conf = conf.min(0.68);
            }
        }

        // Deduplicate identical invoice records across chunk boundaries.
        let dedup_key = format!(
            "{}|{}|{}|{}",
            obj.get("so_hd").and_then(Value::as_str).unwrap_or(""),
            obj.get("mst_ncc").and_then(Value::as_str).unwrap_or(""),
            obj.get("ngay_hd").and_then(Value::as_str).unwrap_or(""),
            tong_tien.map(|v| format!("{v:.0}")).unwrap_or_default()
        );
        if dedup_key != "|||" && !seen_keys.insert(dedup_key) {
            continue;
        }

        let needs_review = !notes.is_empty() || conf < 0.80;
        let note_str = notes.join("; ");
        if !note_str.is_empty() {
            all_issues.push(note_str.clone());
        }
        obj.insert("_confidence".to_string(), Value::from(conf));
        obj.insert("_needs_review".to_string(), Value::Bool(needs_review));
        obj.insert("_review_note".to_string(), Value::String(note_str));
        verified.push(rec);
    }

    // Light entity resolution: unify `ten_ncc` for records sharing the same valid `mst_ncc`.
    let mut mst_names: HashMap<String, HashMap<String, usize>> = HashMap::new();
    for rec in &verified {
        if let (Some(mst), Some(name)) = (
            rec.get("mst_ncc").and_then(Value::as_str),
            rec.get("ten_ncc").and_then(Value::as_str),
        ) && !mst.trim().is_empty()
            && !name.trim().is_empty()
        {
            *mst_names
                .entry(mst.trim().to_string())
                .or_default()
                .entry(name.trim().to_string())
                .or_insert(0) += 1;
        }
    }
    let canonical_names: HashMap<String, String> = mst_names
        .into_iter()
        .filter_map(|(mst, counts)| {
            counts
                .into_iter()
                .max_by_key(|(_, c)| *c)
                .map(|(best, _)| (mst, best))
        })
        .collect();
    for rec in &mut verified {
        if let Some(obj) = rec.as_object_mut()
            && let Some(mst) = obj.get("mst_ncc").and_then(Value::as_str)
            && let Some(canon) = canonical_names.get(mst.trim())
        {
            obj.insert("ten_ncc".to_string(), Value::String(canon.clone()));
        }
    }

    let retry_prompt = critical_error.then(|| {
        format!(
            "Phát hiện sai lệch số học khi kiểm toán: {}. Hãy đọc kỹ lại tài liệu và sửa chính xác JSON.",
            all_issues.join(" | ")
        )
    });

    VerifyOutcome {
        records: verified,
        open_table_state,
        retry_prompt,
        issues: all_issues,
    }
}
