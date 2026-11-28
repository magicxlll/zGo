use std::collections::BTreeSet;
use std::env;
use std::fs::{self, File};
use std::io::BufWriter;
use std::path::{Path, PathBuf};

fn compile_dic_to_fst(dic_path: &Path, fst_path: &Path) {
    let raw = fs::read_to_string(dic_path)
        .unwrap_or_else(|e| panic!("failed to read dictionary {}: {e}", dic_path.display()));

    let mut words = BTreeSet::new();
    for line in raw.lines().skip(1) {
        let trimmed = line.trim().trim_start_matches('\u{feff}');
        if trimmed.is_empty() {
            continue;
        }
        let word = trimmed.split('/').next().unwrap_or("").trim();
        if word.is_empty() {
            continue;
        }
        words.insert(word.to_lowercase());
    }

    let file = File::create(fst_path)
        .unwrap_or_else(|e| panic!("failed to create FST {}: {e}", fst_path.display()));
    let mut builder = fst::SetBuilder::new(BufWriter::new(file))
        .unwrap_or_else(|e| panic!("failed to create FST builder: {e}"));
    for word in &words {
        builder
            .insert(word.as_bytes())
            .unwrap_or_else(|e| panic!("failed to insert word '{word}' into FST: {e}"));
    }
    builder
        .finish()
        .unwrap_or_else(|e| panic!("failed to finish FST {}: {e}", fst_path.display()));
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let dict_dir = manifest_dir.join("../../assets/dictionaries");

    let daumoi_dic = dict_dir.join("vi-DauMoi.dic");
    let daucu_dic = dict_dir.join("vi-DauCu.dic");

    println!("cargo:rerun-if-changed={}", daumoi_dic.display());
    println!("cargo:rerun-if-changed={}", daucu_dic.display());

    compile_dic_to_fst(&daumoi_dic, &out_dir.join("vi_daumoi.fst"));
    compile_dic_to_fst(&daucu_dic, &out_dir.join("vi_daucu.fst"));
}
