use std::time::{SystemTime, UNIX_EPOCH};

use zgo_clipboard::{
    ClipKind, ClipboardQuery, ClipboardStore, ClipboardTransform, apply_transform, classify_text,
    is_sensitive_clip,
};

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir =
        std::env::temp_dir().join(format!("zgo_cb_test_{tag}_{}_{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn record_dedup_pin_preserve_and_roundtrip() {
    let dir = temp_dir("dedup");
    let mut store = ClipboardStore::load_from_dir(dir.clone());
    let e1 = store
        .record_text("Xin chào thế giới", "Code.exe", 1000)
        .unwrap();
    store.toggle_pin(&e1.id);
    store.set_note(&e1.id, "Lời chào");
    store.set_tags(&e1.id, vec!["#Work".into(), "greeting".into()]);

    store
        .record_text("https://example.com/docs", "chrome.exe", 2000)
        .unwrap();
    let promoted = store
        .record_text("Xin chào thế giới", "notepad.exe", 3000)
        .unwrap();
    assert_eq!(promoted.id, e1.id);
    assert!(promoted.pinned);
    assert_eq!(promoted.note, "Lời chào");
    assert_eq!(promoted.tags, vec!["work", "greeting"]);
    assert_eq!(promoted.timestamp_ms, 3000);

    store.save().unwrap();
    let reloaded = ClipboardStore::load_from_dir(dir.clone());
    let resp = reloaded.query(&ClipboardQuery::default());
    assert_eq!(resp.total_count, 2);
    assert_eq!(resp.items[0].id, e1.id);
    assert_eq!(resp.items[1].kind, ClipKind::Link);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn secret_masking_and_classification() {
    assert_eq!(classify_text("https://rust-lang.org/learn"), ClipKind::Link);
    assert_eq!(
        classify_text("pub fn main() {\n    println!(\"hi\");\n}"),
        ClipKind::Code
    );
    assert_eq!(classify_text("ghi chú họp chiều nay"), ClipKind::Text);
    assert!(is_sensitive_clip("sk-proj-1234567890abcdefghijklmnop"));
    assert!(is_sensitive_clip("ghp_1234567890abcdefghijklmnopqrstuv"));
    assert!(!is_sensitive_clip("họp lúc 14h30 ngày mai"));

    let dir = temp_dir("mask");
    let mut store = ClipboardStore::load_from_dir(dir.clone());
    store
        .record_text("sk-proj-1234567890abcdefghijWXYZ", "chrome.exe", 100)
        .unwrap();
    let resp = store.query(&ClipboardQuery::default());
    assert!(resp.items[0].is_sensitive);
    assert!(resp.items[0].masked_preview.starts_with("••••"));
    assert!(resp.items[0].masked_preview.ends_with("WXYZ"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn fuzzy_tag_and_regex_search() {
    let dir = temp_dir("search");
    let mut store = ClipboardStore::load_from_dir(dir.clone());
    let a = store
        .record_text("Báo cáo tài chính quý 4", "excel.exe", 100)
        .unwrap();
    store.set_tags(&a.id, vec!["finance".into()]);
    store
        .record_text("invoice-2026-0042.pdf", "chrome.exe", 200)
        .unwrap();

    // Diacritic-insensitive + #tag filter
    let q1 = ClipboardQuery {
        query: "#finance tai chinh".into(),
        ..Default::default()
    };
    assert_eq!(store.query(&q1).matched_count, 1);

    // Typo-tolerant (edit distance 1)
    let q2 = ClipboardQuery {
        query: "invocie".into(),
        ..Default::default()
    };
    assert_eq!(store.query(&q2).matched_count, 1);

    // Regex search
    let q3 = ClipboardQuery {
        query: r"invoice-\d{4}-\d+".into(),
        use_regex: true,
        ..Default::default()
    };
    assert_eq!(store.query(&q3).matched_count, 1);

    // Invalid regex reports error safely
    let q4 = ClipboardQuery {
        query: "[unclosed".into(),
        use_regex: true,
        ..Default::default()
    };
    assert!(store.query(&q4).regex_error.is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn transforms_merge_stack_and_image_persistence() {
    assert_eq!(
        apply_transform("  a \n b  ", ClipboardTransform::Trim),
        "a\nb"
    );
    assert_eq!(
        apply_transform("a\n  b\tc", ClipboardTransform::SingleLine),
        "a b c"
    );
    assert_eq!(
        apply_transform("c\na\nb", ClipboardTransform::SortLines),
        "a\nb\nc"
    );
    assert_eq!(
        apply_transform("a\nb\na\nc", ClipboardTransform::DedupLines),
        "a\nb\nc"
    );
    assert_eq!(
        apply_transform("xin chào", ClipboardTransform::Upper),
        "XIN CHÀO"
    );
    assert_eq!(
        apply_transform("XIN CHÀO", ClipboardTransform::Lower),
        "xin chào"
    );
    assert_eq!(
        apply_transform("xin chào việt nam", ClipboardTransform::StripAccents),
        "xin chao viet nam"
    );
    assert_eq!(
        apply_transform(r#"{"a":1}"#, ClipboardTransform::JsonPretty),
        "{\n  \"a\": 1\n}"
    );
    assert_eq!(
        apply_transform("hello%20world+1", ClipboardTransform::UrlDecode),
        "hello world 1"
    );
    assert_eq!(
        apply_transform(
            "see https://a.test/x and https://b.test/y.",
            ClipboardTransform::ExtractUrls
        ),
        "https://a.test/x\nhttps://b.test/y."
    );

    let dir = temp_dir("stack");
    let mut store = ClipboardStore::load_from_dir(dir.clone());
    store.config.paste_stack_mode = true;
    store.config.stack_fifo = true;
    let first = store.record_text("one", "app.exe", 1).unwrap();
    let second = store.record_text("two", "app.exe", 2).unwrap();
    assert_eq!(
        store.merge_clips(&[first.id.clone(), second.id.clone()], "\n"),
        "one\ntwo"
    );
    assert_eq!(store.pop_paste_stack().unwrap().text, "one");
    assert_eq!(store.pop_paste_stack().unwrap().text, "two");
    assert!(store.pop_paste_stack().is_none());

    // Image persistence & deletion cleanup
    let img = store
        .record_image_png(b"\x89PNG\r\n\x1a\ndummy", 10, 10, "zgo.exe", 3)
        .unwrap();
    let img_path = std::path::PathBuf::from(img.image_path.clone().unwrap());
    assert!(img_path.exists());
    assert!(store.delete_item(&img.id));
    assert!(!img_path.exists());
    let _ = std::fs::remove_dir_all(&dir);
}
