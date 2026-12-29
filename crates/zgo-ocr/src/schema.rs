//! Extraction schemas, 5 Vietnamese accounting/office presets, and local rule-based compiler.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldType {
    #[default]
    Text,
    Number,
    Currency,
    Date,
    Percent,
    Bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FieldDef {
    pub key: String,
    pub label: String,
    #[serde(default)]
    pub field_type: FieldType,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtractionSchema {
    pub id: String,
    pub name: String,
    pub summary_fields: Vec<FieldDef>,
    #[serde(default)]
    pub line_items: Option<Vec<FieldDef>>,
}

impl ExtractionSchema {
    /// Deterministic short hash used in checkpoint keys so schema edits invalidate stale rows.
    pub fn hash_hex(&self) -> String {
        let json = serde_json::to_vec(self).unwrap_or_default();
        let mut h = Sha256::new();
        h.update(&json);
        let d = h.finalize();
        format!(
            "{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
            d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]
        )
    }

    /// Converts this schema into a strict JSON Schema document for constrained decoding.
    pub fn to_json_schema(&self) -> Value {
        let field_schema = |f: &FieldDef| -> Value {
            let ty = match f.field_type {
                FieldType::Text | FieldType::Date => "string",
                FieldType::Number | FieldType::Currency | FieldType::Percent => "number",
                FieldType::Bool => "boolean",
            };
            json!({
                "type": [ty, "null"],
                "description": if f.description.is_empty() { f.label.clone() } else { f.description.clone() },
            })
        };

        let mut props = serde_json::Map::new();
        let mut req = Vec::new();
        for f in &self.summary_fields {
            props.insert(f.key.clone(), field_schema(f));
            if f.required {
                req.push(Value::String(f.key.clone()));
            }
        }
        // Automatic grounding metadata fields (langextract pattern).
        props.insert(
            "_page".to_string(),
            json!({ "type": ["string", "number", "null"], "description": "Trang nguồn" }),
        );
        props.insert(
            "_confidence".to_string(),
            json!({ "type": ["number", "null"], "description": "Độ tin cậy 0.0..1.0" }),
        );
        props.insert(
            "_evidence".to_string(),
            json!({ "type": ["string", "null"], "description": "Trích dẫn nguyên văn ngắn để đối chiếu" }),
        );

        if let Some(items) = &self.line_items
            && !items.is_empty()
        {
            let mut item_props = serde_json::Map::new();
            for f in items {
                item_props.insert(f.key.clone(), field_schema(f));
            }
            props.insert(
                "line_items".to_string(),
                json!({
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": Value::Object(item_props),
                        "additionalProperties": false
                    }
                }),
            );
        }

        json!({
            "type": "object",
            "properties": {
                "records": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": Value::Object(props),
                        "required": req,
                        "additionalProperties": false
                    }
                },
                "open_table_state": {
                    "type": ["object", "null"],
                    "properties": {
                        "headers": { "type": "array", "items": { "type": "string" } },
                        "tail_rows": { "type": "array", "items": { "type": "string" } }
                    },
                    "additionalProperties": false
                }
            },
            "required": ["records"],
            "additionalProperties": false
        })
    }
}

fn f(key: &str, label: &str, field_type: FieldType, required: bool) -> FieldDef {
    FieldDef {
        key: key.to_string(),
        label: label.to_string(),
        field_type,
        required,
        description: String::new(),
    }
}

/// Returns the 5 built-in Vietnamese office/accounting templates.
pub fn preset_schemas() -> Vec<ExtractionSchema> {
    vec![
        ExtractionSchema {
            id: "invoice_vat".to_string(),
            name: "Hóa đơn GTGT".to_string(),
            summary_fields: vec![
                f("so_hd", "So_HD", FieldType::Text, true),
                f("ky_hieu", "Ky_Hieu", FieldType::Text, false),
                f("ngay_hd", "Ngay_HD", FieldType::Date, true),
                f("ten_ncc", "Ten_NCC", FieldType::Text, true),
                f("mst_ncc", "MST_NCC", FieldType::Text, false),
                f("tien_hang", "Tien_Hang", FieldType::Currency, false),
                f("thue_suat", "Thue_Suat", FieldType::Percent, false),
                f("tien_thue", "Tien_Thue", FieldType::Currency, false),
                f("tong_tien", "Tong_Tien", FieldType::Currency, true),
            ],
            line_items: Some(vec![
                f("ten_hang", "Ten_Hang", FieldType::Text, true),
                f("dvt", "DVT", FieldType::Text, false),
                f("so_luong", "So_Luong", FieldType::Number, false),
                f("don_gia", "Don_Gia", FieldType::Currency, false),
                f("thanh_tien", "Thanh_Tien", FieldType::Currency, false),
            ]),
        },
        ExtractionSchema {
            id: "bank_statement".to_string(),
            name: "Bảng kê / Sao kê".to_string(),
            summary_fields: vec![
                f("ngay_gd", "Ngay_GD", FieldType::Date, true),
                f("so_tham_chieu", "So_Tham_Chieu", FieldType::Text, false),
                f("dien_giai", "Dien_Giai", FieldType::Text, true),
                f("ghi_no", "Ghi_No", FieldType::Currency, false),
                f("ghi_co", "Ghi_Co", FieldType::Currency, false),
                f("so_du", "So_Du", FieldType::Currency, false),
            ],
            line_items: None,
        },
        ExtractionSchema {
            id: "contract".to_string(),
            name: "Hợp đồng".to_string(),
            summary_fields: vec![
                f("so_hop_dong", "So_Hop_Dong", FieldType::Text, true),
                f("ngay_ky", "Ngay_Ky", FieldType::Date, false),
                f("ben_a", "Ben_A", FieldType::Text, true),
                f("ben_b", "Ben_B", FieldType::Text, true),
                f("gia_tri", "Gia_Tri", FieldType::Currency, false),
                f("thoi_han", "Thoi_Han", FieldType::Text, false),
                f(
                    "dieu_khoan_chinh",
                    "Dieu_Khoan_Chinh",
                    FieldType::Text,
                    false,
                ),
            ],
            line_items: None,
        },
        ExtractionSchema {
            id: "cv_hr".to_string(),
            name: "Hồ sơ nhân sự / CV".to_string(),
            summary_fields: vec![
                f("ho_ten", "Ho_Ten", FieldType::Text, true),
                f("sdt", "SDT", FieldType::Text, false),
                f("email", "Email", FieldType::Text, false),
                f("vi_tri", "Vi_Tri", FieldType::Text, false),
                f(
                    "kinh_nghiem_nam",
                    "Kinh_Nghiem_Nam",
                    FieldType::Number,
                    false,
                ),
                f("hoc_van", "Hoc_Van", FieldType::Text, false),
                f("ky_nang", "Ky_Nang", FieldType::Text, false),
            ],
            line_items: None,
        },
        ExtractionSchema {
            id: "handwritten_receipt".to_string(),
            name: "Phiếu thu – chi / Viết tay".to_string(),
            summary_fields: vec![
                f("loai_phieu", "Loai_Phieu", FieldType::Text, false),
                f("so_phieu", "So_Phieu", FieldType::Text, false),
                f("ngay", "Ngay", FieldType::Date, false),
                f("nguoi_giao_nhan", "Nguoi_Giao_Nhan", FieldType::Text, false),
                f("ly_do", "Ly_Do", FieldType::Text, true),
                f("so_tien", "So_Tien", FieldType::Currency, true),
                f("ghi_chu", "Ghi_Chu", FieldType::Text, false),
            ],
            line_items: None,
        },
    ]
}

/// Offline rule-based schema compiler fallback when running in `LocalOnly` without an LLM.
pub fn compile_schema_offline(prompt: &str) -> ExtractionSchema {
    let lower = prompt.to_ascii_lowercase();
    let presets = preset_schemas();
    if lower.contains("hóa đơn")
        || lower.contains("hoa don")
        || lower.contains("vat")
        || lower.contains("mst")
    {
        return presets[0].clone();
    }
    if lower.contains("sao kê") || lower.contains("sao ke") || lower.contains("bảng kê") {
        return presets[1].clone();
    }
    if lower.contains("hợp đồng") || lower.contains("hop dong") {
        return presets[2].clone();
    }
    if lower.contains("cv") || lower.contains("ứng viên") || lower.contains("nhân sự") {
        return presets[3].clone();
    }
    if lower.contains("phiếu") || lower.contains("phieu") || lower.contains("viết tay") {
        return presets[4].clone();
    }

    // Parse comma-separated field hints from free-form Vietnamese prompts.
    let mut fields = Vec::new();
    for raw in prompt.split([',', ';', '\n']) {
        let label = raw.trim().trim_start_matches(['-', '*', '•']).trim();
        if label.is_empty() || label.chars().count() > 48 {
            continue;
        }
        let key = label
            .to_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect::<String>();
        let key = key.trim_matches('_').to_string();
        if key.is_empty() {
            continue;
        }
        let l = label.to_lowercase();
        let ft =
            if l.contains("tiền") || l.contains("giá") || l.contains("tổng") || l.contains("cost")
            {
                FieldType::Currency
            } else if l.contains("ngày") || l.contains("date") {
                FieldType::Date
            } else if l.contains("số lượng") || l.contains("sl") || l.contains("năm") {
                FieldType::Number
            } else if l.contains("thuế suất") || l.contains("%") {
                FieldType::Percent
            } else {
                FieldType::Text
            };
        fields.push(f(&key, label, ft, fields.is_empty()));
        if fields.len() >= 18 {
            break;
        }
    }
    if fields.is_empty() {
        fields.push(f("tieu_de", "Tieu_De", FieldType::Text, true));
        fields.push(f("noi_dung", "Noi_Dung", FieldType::Text, false));
        fields.push(f("so_tien", "So_Tien", FieldType::Currency, false));
    }
    ExtractionSchema {
        id: "custom".to_string(),
        name: "Mẫu tùy chỉnh".to_string(),
        summary_fields: fields,
        line_items: None,
    }
}
