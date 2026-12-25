use std::fs;
use std::io::Write;
use std::time::{SystemTime, UNIX_EPOCH};

use zgo_search::{
    ContentKind, FileCategory, SearchConfig, SearchEngine, SearchMode, SearchRequest, UsageTracker,
    classify_extension, extract_pdf_text, extract_text, fold_search, glob_matches, parse_query_at,
    strip_markup, strip_rtf,
};

#[test]
fn query_parser_supports_filters_phrases_and_negation() {
    let now = 1_700_000_000;
    let q = parse_query_at(
        r#""báo cáo" ext:pdf;docx type:doc -draft size:>10kb modified:7d"#,
        now,
    );
    assert_eq!(q.groups.len(), 6);
    assert!(q.raw_terms.contains(&"bao cao".to_string()));
    assert!(glob_matches("rep?rt*.pdf", "report_2026.pdf"));
    assert!(!glob_matches("rep?rt*.pdf", "report.txt"));
}

#[test]
fn vietnamese_folding_and_file_classification() {
    assert_eq!(fold_search("Báo Cáo Định Kỳ.DOCX"), "bao cao dinh ky.docx");
    assert_eq!(fold_search("Đường dẫn"), "duong dan");
    assert_eq!(
        classify_extension("docx"),
        (FileCategory::Document, Some(ContentKind::Docx))
    );
    assert_eq!(
        classify_extension("pdf"),
        (FileCategory::Pdf, Some(ContentKind::Pdf))
    );
    assert_eq!(
        classify_extension("rs"),
        (FileCategory::Code, Some(ContentKind::Text))
    );
}

#[test]
fn markup_rtf_and_pdf_extractors() {
    let html = "<html><head><style>.a{color:red}</style></head><body><h1>Xin &amp; Chào</h1><script>alert(1)</script><p>Rust Search</p></body></html>";
    let plain = strip_markup(html, true);
    assert!(plain.contains("Xin & Chào"));
    assert!(plain.contains("Rust Search"));
    assert!(!plain.contains("alert"));
    assert!(!plain.contains("color:red"));

    let rtf = r"{\rtf1\ansi{\fonttbl{\f0 Arial;}}Hello \par Vietnamese}";
    let rtf_out = strip_rtf(rtf);
    assert!(rtf_out.contains("Hello") && rtf_out.contains("Vietnamese"));
    assert!(!rtf_out.contains("Arial"));

    let pdf_like = b"%PDF-1.4\nBT /F1 12 Tf (Hello AutoCAD Report) Tj ET\n%%EOF";
    assert!(extract_pdf_text(pdf_like).contains("Hello AutoCAD Report"));
}

#[test]
fn search_engine_scans_indexes_ranks_and_suggests_typos() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("zgo_search_test_{}_{nonce}", std::process::id()));
    fs::create_dir_all(dir.join("sub")).unwrap();

    fs::write(
        dir.join("bao_cao_du_an.md"),
        "Kế hoạch triển khai tính năng tìm kiếm tức thì cho zGo.",
    )
    .unwrap();
    fs::write(
        dir.join("sub").join("architecture.txt"),
        "rust search engine design",
    )
    .unwrap();
    fs::write(dir.join("draft_report.txt"), "ignore this draft").unwrap();

    // Create a minimal STORE-method ZIP file mimicking a DOCX (`word/document.xml`).
    let xml = br#"<w:document><w:body><w:p><w:t>Hop dong thiet ke 2026</w:t></w:p></w:body></w:document>"#;
    let docx_path = dir.join("contract.docx");
    write_store_zip(&docx_path, "word/document.xml", xml);
    let extracted_docx = extract_text(&docx_path, ContentKind::Docx, 1000).unwrap();
    assert!(extracted_docx.contains("Hop dong thiet ke 2026"));

    let cfg = SearchConfig {
        roots: vec![dir.display().to_string()],
        index_contents: true,
        ..SearchConfig::default()
    };
    let mut engine = SearchEngine::with_config(cfg);
    let (total, contents, _ms) = engine.rebuild_index();
    assert!(total >= 4);
    assert!(contents >= 4);

    // 1. Accent-insensitive content search
    let r1 = engine.search(&SearchRequest {
        query: "tim kiem tuc thi".into(),
        mode: SearchMode::All,
        category: "all".into(),
        limit: 20,
    });
    assert_eq!(r1.total, 1);
    assert_eq!(r1.hits[0].name, "bao_cao_du_an.md");
    assert!(r1.hits[0].matched_content);

    // 2. DOCX content search
    let r2 = engine.search(&SearchRequest {
        query: "hop dong thiet ke".into(),
        mode: SearchMode::Contents,
        category: "document".into(),
        limit: 20,
    });
    assert_eq!(r2.total, 1);
    assert_eq!(r2.hits[0].name, "contract.docx");

    // 3. Exclusion filter
    let r3 = engine.search(&SearchRequest {
        query: "report -draft".into(),
        mode: SearchMode::All,
        category: "all".into(),
        limit: 20,
    });
    assert_eq!(r3.total, 0);

    // 4. Zero-hit fuzzy typo suggestion
    let r4 = engine.search(&SearchRequest {
        query: "architectre".into(),
        mode: SearchMode::Names,
        category: "all".into(),
        limit: 20,
    });
    assert_eq!(r4.total, 0);
    assert_eq!(r4.did_you_mean.as_deref(), Some("architecture"));

    // 5. Usage boost favors opened files
    let mut usage = UsageTracker::new_empty();
    let arch_path = dir
        .join("sub")
        .join("architecture.txt")
        .display()
        .to_string();
    usage.record_open_at(&arch_path, 1_700_000_000);
    assert!(usage.boost_for(&arch_path, 1_700_000_000) > 15.0);
    assert!(
        usage.boost_for(&arch_path, 1_700_000_000 + 30 * 86_400)
            < usage.boost_for(&arch_path, 1_700_000_000)
    );

    let _ = fs::remove_dir_all(&dir);
}

fn write_store_zip(path: &std::path::Path, member_name: &str, data: &[u8]) {
    let name_b = member_name.as_bytes();
    let mut out = Vec::new();
    // Local file header
    out.extend_from_slice(b"PK\x03\x04");
    out.extend_from_slice(&20u16.to_le_bytes()); // version
    out.extend_from_slice(&0u16.to_le_bytes()); // flags
    out.extend_from_slice(&0u16.to_le_bytes()); // STORE
    out.extend_from_slice(&0u16.to_le_bytes()); // mod time
    out.extend_from_slice(&0u16.to_le_bytes()); // mod date
    out.extend_from_slice(&0u32.to_le_bytes()); // crc (ignored by reader)
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&(name_b.len() as u16).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // extra len
    out.extend_from_slice(name_b);
    out.extend_from_slice(data);

    let cd_offset = out.len() as u32;
    // Central directory entry
    out.extend_from_slice(b"PK\x01\x02");
    out.extend_from_slice(&20u16.to_le_bytes());
    out.extend_from_slice(&20u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&(name_b.len() as u16).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // local header offset
    out.extend_from_slice(name_b);
    let cd_size = (out.len() as u32) - cd_offset;

    // EOCD
    out.extend_from_slice(b"PK\x05\x06");
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());

    let mut f = fs::File::create(path).unwrap();
    f.write_all(&out).unwrap();
}

#[test]
fn rescans_reuse_unchanged_text_and_snapshots_survive_restarts() {
    let dir = std::env::temp_dir().join(format!("zgo_search_cache_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let docs = dir.join("docs");
    fs::create_dir_all(&docs).unwrap();
    fs::write(docs.join("a.txt"), "Báo cáo quý một").unwrap();
    fs::write(docs.join("b.txt"), "Đề xuất ngân sách").unwrap();

    let cfg = SearchConfig {
        roots: vec![docs.display().to_string()],
        ..SearchConfig::default()
    };
    let find = |engine: &mut SearchEngine, query: &str| {
        engine
            .search(&SearchRequest {
                query: query.into(),
                mode: SearchMode::Contents,
                category: "all".into(),
                limit: 10,
            })
            .total
    };
    let mut engine = SearchEngine::with_config(cfg.clone());
    engine.rebuild_index();
    assert_eq!(find(&mut engine, "bao cao quy"), 1);

    // Same size and mtime: the stored text is reused, proving the file was not read again.
    let a = docs.join("a.txt");
    let mtime = fs::metadata(&a).unwrap().modified().unwrap();
    let size = fs::metadata(&a).unwrap().len() as usize;
    fs::write(&a, "x".repeat(size)).unwrap();
    let file = fs::File::options().write(true).open(&a).unwrap();
    file.set_modified(mtime).unwrap();
    // Changed file and new file are picked up; removed files disappear.
    fs::write(docs.join("b.txt"), "Kế hoạch tuyển dụng nhân sự").unwrap();
    fs::write(docs.join("c.txt"), "Hợp đồng thuê nhà").unwrap();
    engine.rebuild_index();
    assert_eq!(find(&mut engine, "bao cao quy"), 1);
    assert_eq!(find(&mut engine, "ngan sach"), 0);
    assert_eq!(find(&mut engine, "tuyen dung"), 1);
    assert_eq!(find(&mut engine, "thue nha"), 1);

    let snapshot = dir.join("index.bin");
    zgo_search::cache::save_table(&snapshot, &cfg, &engine.table).unwrap();
    let mut restored = SearchEngine::with_config(cfg.clone());
    restored.table = zgo_search::cache::load_table(&snapshot, &cfg).unwrap();
    assert_eq!(restored.table.len(), engine.table.len());
    assert_eq!(find(&mut restored, "hop dong"), 1);

    // Other settings or damaged files never load.
    let other = SearchConfig {
        index_contents: false,
        ..cfg.clone()
    };
    assert!(zgo_search::cache::load_table(&snapshot, &other).is_none());
    let bytes = fs::read(&snapshot).unwrap();
    fs::write(&snapshot, &bytes[..bytes.len() / 2]).unwrap();
    assert!(zgo_search::cache::load_table(&snapshot, &cfg).is_none());
    let _ = fs::remove_dir_all(&dir);
}
