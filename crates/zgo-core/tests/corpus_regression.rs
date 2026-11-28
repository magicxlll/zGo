use std::collections::HashMap;
use std::path::PathBuf;

use zgo_core::{CodeTable, EngineSettings, InputMethod, MacroManager, UserDictionary, VNEngine};

struct CorpusCase {
    input: String,
    expected: String,
    bucket: String,
}

fn parse_csv(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if in_quotes {
            if c == '"' {
                if i + 1 < chars.len() && chars[i + 1] == '"' {
                    field.push('"');
                    i += 2;
                    continue;
                }
                in_quotes = false;
                i += 1;
                continue;
            }
            field.push(c);
            i += 1;
            continue;
        }
        match c {
            '"' => in_quotes = true,
            ',' => {
                row.push(std::mem::take(&mut field));
            }
            '\r' => {}
            '\n' => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            other => field.push(other),
        }
        i += 1;
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

fn load_cases() -> Vec<CorpusCase> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/telex_test_suite.csv");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
    let rows = parse_csv(&text);
    let header = rows.first().expect("CSV header missing");
    let input_idx = header
        .iter()
        .position(|c| c == "input")
        .expect("missing input column");
    let expected_idx = header
        .iter()
        .position(|c| c == "expected_output")
        .expect("missing expected_output column");
    let behavior_idx = header
        .iter()
        .position(|c| c == "expected_behavior")
        .expect("missing expected_behavior column");

    rows.into_iter()
        .skip(1)
        .filter_map(|fields| {
            let max_i = input_idx.max(expected_idx).max(behavior_idx);
            if fields.len() <= max_i {
                return None;
            }
            let bucket = &fields[behavior_idx];
            if !matches!(
                bucket.as_str(),
                "transform" | "restore_raw" | "keep_as_typed" | "cancel_keep_composed"
            ) {
                return None;
            }
            Some(CorpusCase {
                input: fields[input_idx].clone(),
                expected: fields[expected_idx].clone(),
                bucket: bucket.clone(),
            })
        })
        .collect()
}

fn commit_word(
    engine: &mut VNEngine,
    settings: &EngineSettings,
    macros: &MacroManager,
    user_dict: &UserDictionary,
    boundary: char,
) -> String {
    let word_before = engine.get_current_word(CodeTable::Unicode);
    let res = engine.process_word_break(settings, macros, Some(user_dict), boundary);
    if res.output_chars.is_empty() {
        return word_before;
    }
    let emitted = zgo_core::data::encode_word(&res.output_chars, CodeTable::Unicode);
    emitted
        .strip_suffix(boundary)
        .map(str::to_string)
        .unwrap_or(emitted)
}

fn replay(
    input: &str,
    engine: &mut VNEngine,
    settings: &EngineSettings,
    macros: &MacroManager,
    user_dict: &UserDictionary,
) -> String {
    engine.reset();
    let mut out = String::new();
    for ch in input.chars() {
        if let Some((kc, is_shifted)) = zgo_core::char_to_keycode(ch) {
            if !VNEngine::is_word_break(ch, InputMethod::Telex) {
                let is_upper = ch.is_ascii_uppercase();
                let _ = engine.process_key(settings, Some(user_dict), kc, is_upper, is_shifted);
                continue;
            }
        }
        out.push_str(&commit_word(engine, settings, macros, user_dict, ch));
        out.push(ch);
    }
    out.push_str(&commit_word(engine, settings, macros, user_dict, ' '));
    out
}

fn matches_expected(output: &str, expected: &str) -> bool {
    output == expected || expected.split(" / ").any(|alt| alt == output)
}

#[test]
fn corpus_regression_meets_xkey_floors() {
    let cases = load_cases();
    assert!(
        cases.len() >= 8000,
        "unexpected corpus size: {}",
        cases.len()
    );

    let settings = EngineSettings::default();
    let macros = MacroManager::new();
    let user_dict = UserDictionary::new();
    let mut engine = VNEngine::new();

    let floors: [(&str, usize); 4] = [
        ("transform", 400),
        ("keep_as_typed", 355),
        ("restore_raw", 3776),
        ("cancel_keep_composed", 66),
    ];

    let mut pass: HashMap<&str, usize> = HashMap::new();
    let mut total: HashMap<&str, usize> = HashMap::new();
    let mut samples: HashMap<&str, Vec<String>> = HashMap::new();

    for c in &cases {
        let bucket_key = match c.bucket.as_str() {
            "transform" => "transform",
            "keep_as_typed" => "keep_as_typed",
            "restore_raw" => "restore_raw",
            "cancel_keep_composed" => "cancel_keep_composed",
            _ => continue,
        };
        *total.entry(bucket_key).or_default() += 1;
        let out = replay(&c.input, &mut engine, &settings, &macros, &user_dict);
        if matches_expected(&out, &c.expected) {
            *pass.entry(bucket_key).or_default() += 1;
        } else {
            let list = samples.entry(bucket_key).or_default();
            if list.len() < 8 {
                list.push(format!(
                    "in={:?} got={:?} want={:?}",
                    c.input, out, c.expected
                ));
            }
        }
    }

    let mut failed_buckets = Vec::new();
    for &(bucket, floor) in &floors {
        let p = pass.get(bucket).copied().unwrap_or(0);
        let t = total.get(bucket).copied().unwrap_or(0);
        println!("CORPUS {bucket}: {p}/{t} (floor={floor})");
        if let Some(errs) = samples.get(bucket) {
            for e in errs {
                println!("  sample miss [{bucket}]: {e}");
            }
        }
        if p < floor {
            failed_buckets.push(format!("{bucket} passed {p}/{t}, below floor {floor}"));
        }
    }
    assert!(
        failed_buckets.is_empty(),
        "Regressions:\n{}",
        failed_buckets.join("\n")
    );
}
