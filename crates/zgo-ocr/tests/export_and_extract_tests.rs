use std::path::PathBuf;

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use image::{DynamicImage, Rgba, RgbaImage};
use zgo_ocr::{
    BBox, BlockIr, DocumentIr, LineIr, OcrLayoutMode, OcrPageRaw, PageIr, SourceKind, TableCell,
    WordIr,
    checkpoint::{CheckpointEntry, JobCheckpoint},
    export_docx::export_docx,
    export_md::export_markdown,
    export_pdf::export_searchable_pdf,
    export_xlsx::{
        AuditLogEntry, ExtractionJobResult, export_extraction_xlsx_3sheet, export_table_xlsx,
    },
    pdf_text::{extract_digital_pdf_pages, probe_pdf},
    privacy::{PrivacyMode, TransportTarget, assert_transport_allowed},
    providers::{ProviderConfig, plan_extract_request},
    schema::{compile_schema_offline, preset_schemas},
    table_heuristic::build_page_ir,
    verify::{
        is_valid_vn_date, is_valid_vn_mst, parse_vn_number, repair_json_sap_lite,
        verify_extraction_output,
    },
};

fn tmp_path(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("zgo_ocr_test_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    dir.join(name)
}

#[test]
fn searchable_pdf_vietnamese_roundtrip_and_signed_guard() {
    let viet_text = "Cộng hòa Xã hội Chủ nghĩa Việt Nam — 12.500.000đ";
    let doc = DocumentIr {
        doc_id: "d1".into(),
        source_path: String::new(),
        source_sha256: String::new(),
        source_kind: SourceKind::Image,
        has_digital_signature: false,
        pages: vec![PageIr {
            page_index: 0,
            width_px: 800,
            height_px: 1000,
            rotation_deg: 0,
            engine_used: "test".into(),
            confidence: 0.99,
            warnings: vec![],
            blocks: vec![BlockIr::Paragraph {
                reading_order: 0,
                bbox: BBox::new(0.1, 0.1, 0.8, 0.05),
                lines: vec![LineIr {
                    bbox: BBox::new(0.1, 0.1, 0.8, 0.05),
                    text: viet_text.into(),
                    words: vec![WordIr {
                        bbox: BBox::new(0.1, 0.1, 0.8, 0.05),
                        text: viet_text.into(),
                        confidence: Some(0.99),
                    }],
                }],
            }],
        }],
    };
    let img = DynamicImage::ImageRgba8(RgbaImage::from_pixel(400, 500, Rgba([255, 255, 255, 255])));
    let out = tmp_path("searchable_vi.pdf");
    export_searchable_pdf(&doc, std::slice::from_ref(&img), &out, 80)
        .expect("export searchable pdf");
    let probe = probe_pdf(&out).expect("probe pdf");
    assert_eq!(probe.page_count, 1);
    assert_eq!(probe.source_kind, SourceKind::DigitalPdf);
    let pages = extract_digital_pdf_pages(&out, None).expect("extract digital pdf");
    assert_eq!(pages.len(), 1);
    let extracted = pages[0]
        .lines
        .iter()
        .map(|l| l.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        extracted.contains("Việt") && extracted.contains("12.500.000"),
        "expected Vietnamese text layer, got: {extracted}"
    );

    // Refuse overwriting digitally signed source.
    let mut signed = doc.clone();
    signed.has_digital_signature = true;
    signed.source_path = out.to_string_lossy().to_string();
    assert!(export_searchable_pdf(&signed, &[img], &out, 80).is_err());
    let _ = std::fs::remove_file(&out);
}

#[test]
fn docx_markdown_and_3sheet_excel_export_correctly() {
    let tiny_img =
        DynamicImage::ImageRgba8(RgbaImage::from_pixel(48, 32, Rgba([27, 107, 90, 255])));
    let mut png_bytes = Vec::new();
    tiny_img
        .write_to(
            &mut std::io::Cursor::new(&mut png_bytes),
            image::ImageFormat::Png,
        )
        .unwrap();

    let doc = DocumentIr {
        doc_id: "d2".into(),
        source_path: "sample.pdf".into(),
        source_sha256: "abc".into(),
        source_kind: SourceKind::DigitalPdf,
        has_digital_signature: false,
        pages: vec![PageIr {
            page_index: 0,
            width_px: 800,
            height_px: 1000,
            rotation_deg: 0,
            engine_used: "pdf_oxide".into(),
            confidence: 1.0,
            warnings: vec![],
            blocks: vec![
                BlockIr::Heading {
                    level: 1,
                    reading_order: 0,
                    bbox: BBox::new(0.1, 0.05, 0.5, 0.05),
                    lines: vec![LineIr {
                        bbox: BBox::new(0.1, 0.05, 0.5, 0.05),
                        text: "Báo cáo Kiểm toán".into(),
                        words: vec![],
                    }],
                },
                BlockIr::Table {
                    reading_order: 1,
                    bbox: BBox::new(0.1, 0.2, 0.8, 0.2),
                    rows: 2,
                    cols: 2,
                    cells: vec![
                        TableCell {
                            row: 0,
                            col: 0,
                            rowspan: 1,
                            colspan: 1,
                            text: "Hạng mục".into(),
                            bbox: None,
                            confidence: None,
                        },
                        TableCell {
                            row: 0,
                            col: 1,
                            rowspan: 1,
                            colspan: 1,
                            text: "Thành tiền".into(),
                            bbox: None,
                            confidence: None,
                        },
                        TableCell {
                            row: 1,
                            col: 0,
                            rowspan: 1,
                            colspan: 1,
                            text: "Vật tư".into(),
                            bbox: None,
                            confidence: None,
                        },
                        TableCell {
                            row: 1,
                            col: 1,
                            rowspan: 1,
                            colspan: 1,
                            text: "1.250.000".into(),
                            bbox: None,
                            confidence: None,
                        },
                    ],
                },
                BlockIr::Figure {
                    reading_order: 2,
                    bbox: BBox::new(0.1, 0.5, 0.4, 0.2),
                    caption: Some("Hình minh họa 1".into()),
                    crop_asset_id: Some("fig1".into()),
                    png_base64: Some(BASE64.encode(&png_bytes)),
                },
            ],
        }],
    };

    let docx_path = tmp_path("out.docx");
    export_docx(&doc, &docx_path).expect("export docx");
    let docx_bytes = std::fs::read(&docx_path).unwrap();
    assert_eq!(&docx_bytes[0..4], b"PK\x03\x04");
    assert!(docx_bytes.len() > 800);

    let md_path = tmp_path("out.md");
    export_markdown(&doc, &md_path).expect("export md");
    let md_text = std::fs::read_to_string(&md_path).unwrap();
    assert!(md_text.contains("# Báo cáo Kiểm toán"));
    assert!(md_text.contains("| Hạng mục | Thành tiền |"));
    assert!(md_text.contains("out_assets/fig_1.png"));

    let tbl_xlsx = tmp_path("table.xlsx");
    export_table_xlsx(&doc, &tbl_xlsx).expect("export table xlsx");
    assert_eq!(&std::fs::read(&tbl_xlsx).unwrap()[0..4], b"PK\x03\x04");

    // 3-sheet AI extraction Excel.
    let schema = preset_schemas().into_iter().next().unwrap(); // invoice_vat
    let raw_llm = r#"```json
    {
      "records": [
        {
          "so_hd": "000123",
          "ngay_hd": "29/12/2026",
          "ten_ncc": "Cty TNHH ABC",
          "mst_ncc": "0312345678",
          "tien_hang": "1.000.000đ",
          "tien_thue": "100.000đ",
          "tong_tien": "1.150.000đ",
          "_page": "1",
          "_confidence": 0.92,
          "_evidence": "Tổng cộng thanh toán 1.150.000đ",
          "line_items": [
            { "ten_hang": "Giấy A4", "dvt": "Ram", "so_luong": 10, "don_gia": 100000, "thanh_tien": 1000000 }
          ]
        }
      ]
    }
    ```"#;
    let outcome = verify_extraction_output(
        raw_llm,
        &schema,
        "hd01.pdf",
        Some("Tổng cộng thanh toán 1.150.000đ"),
    );
    assert_eq!(outcome.records.len(), 1);
    assert_eq!(
        outcome.records[0]["_needs_review"], true,
        "arithmetic mismatch must flag review"
    );
    assert!(outcome.retry_prompt.is_some());

    let job_res = ExtractionJobResult {
        job_id: "job1".into(),
        records: outcome.records,
        audit_logs: vec![AuditLogEntry {
            file: "hd01.pdf".into(),
            pages: "1".into(),
            status: "Cần kiểm tra".into(),
            engine: "test".into(),
            elapsed_ms: 120,
            tokens_est: 320,
            note: "Lệch tổng".into(),
        }],
    };
    let xlsx3 = tmp_path("extract3.xlsx");
    export_extraction_xlsx_3sheet(&job_res, &schema, &xlsx3).expect("export 3-sheet xlsx");
    let xbytes = std::fs::read(&xlsx3).unwrap();
    assert_eq!(&xbytes[0..4], b"PK\x03\x04");
    assert!(xbytes.len() > 2500);

    let _ = std::fs::remove_file(&docx_path);
    let _ = std::fs::remove_file(&md_path);
    let _ = std::fs::remove_file(&tbl_xlsx);
    let _ = std::fs::remove_file(&xlsx3);
}

#[test]
fn heuristic_table_ignore_regions_verifier_and_privacy_gate() {
    let raw_page = OcrPageRaw {
        page_index: 0,
        width_px: 1000,
        height_px: 1000,
        engine_used: "test".into(),
        lines: vec![
            LineIr {
                bbox: BBox::new(0.05, 0.02, 0.9, 0.03),
                text: "HEADER CAN LOAI".into(),
                words: vec![WordIr {
                    bbox: BBox::new(0.05, 0.02, 0.3, 0.03),
                    text: "HEADER".into(),
                    confidence: Some(0.9),
                }],
            },
            LineIr {
                bbox: BBox::new(0.05, 0.2, 0.8, 0.04),
                text: "Ten Gia".into(),
                words: vec![
                    WordIr {
                        bbox: BBox::new(0.05, 0.2, 0.15, 0.04),
                        text: "Ten".into(),
                        confidence: Some(0.95),
                    },
                    WordIr {
                        bbox: BBox::new(0.65, 0.2, 0.15, 0.04),
                        text: "Gia".into(),
                        confidence: Some(0.95),
                    },
                ],
            },
            LineIr {
                bbox: BBox::new(0.05, 0.3, 0.8, 0.04),
                text: "But 15000".into(),
                words: vec![
                    WordIr {
                        bbox: BBox::new(0.05, 0.3, 0.15, 0.04),
                        text: "But".into(),
                        confidence: Some(0.95),
                    },
                    WordIr {
                        bbox: BBox::new(0.65, 0.3, 0.15, 0.04),
                        text: "15000".into(),
                        confidence: Some(0.95),
                    },
                ],
            },
        ],
        ..Default::default()
    };
    let page = build_page_ir(
        raw_page,
        OcrLayoutMode::Table,
        &[BBox::new(0.0, 0.0, 1.0, 0.08)],
    );
    let txt = page.plain_text();
    assert!(!txt.contains("HEADER"));
    assert!(matches!(
        page.blocks[0],
        BlockIr::Table {
            rows: 2,
            cols: 2,
            ..
        }
    ));

    assert_eq!(parse_vn_number("12.500.000đ"), Some(12_500_000.0));
    assert_eq!(parse_vn_number("1,250,000.50"), Some(1_250_000.5));
    assert!(is_valid_vn_mst("0312345678"));
    assert!(is_valid_vn_mst("0312345678-001"));
    assert!(!is_valid_vn_mst("12345"));
    assert!(is_valid_vn_date("29/12/2026"));
    assert!(!is_valid_vn_date("31/02/2026"));
    assert!(repair_json_sap_lite("Kết quả: {\"a\": 1,}").is_ok());

    let schema = compile_schema_offline("Trích xuất hóa đơn GTGT");
    assert_eq!(schema.id, "invoice_vat");

    // PrivacyMode::LocalOnly must reject cloud provider requests fail-closed.
    let cloud_provider = ProviderConfig {
        provider_id: "ai_gemini".into(),
        endpoint: String::new(),
        model: "gemini-2.5-flash".into(),
        api_key: "placeholder-not-a-key".into(),
        max_tokens: 8192,
    };
    assert!(
        plan_extract_request(
            PrivacyMode::LocalOnly,
            "test",
            &schema,
            &[],
            None,
            &cloud_provider
        )
        .is_err()
    );
    assert!(
        plan_extract_request(
            PrivacyMode::CloudAllowed,
            "test",
            &schema,
            &[],
            None,
            &cloud_provider
        )
        .is_ok()
    );
    assert!(
        assert_transport_allowed(PrivacyMode::LocalOnly, TransportTarget::CliAgent("gemini"))
            .is_err()
    );

    // Checkpoint round-trip.
    let jobs_root = tmp_path("jobs");
    let mut cp = JobCheckpoint::open(&jobs_root, "j_test").unwrap();
    cp.record(CheckpointEntry {
        file_sha256: "deadbeef".into(),
        page_range: "0-5".into(),
        schema_hash: schema.hash_hex(),
        records: vec![serde_json::json!({"so_hd": "001"})],
    })
    .unwrap();
    let cp2 = JobCheckpoint::open(&jobs_root, "j_test").unwrap();
    assert!(cp2.get("deadbeef", "0-5", &schema.hash_hex()).is_some());
    assert_eq!(cp2.all_records().len(), 1);
    JobCheckpoint::clear_job(&jobs_root, "j_test").unwrap();
}
