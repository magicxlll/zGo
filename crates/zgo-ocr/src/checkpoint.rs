//! Incremental JSONL job checkpointing & resume keyed by `(file_sha256, page_range, schema_hash)`.

use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckpointEntry {
    pub file_sha256: String,
    pub page_range: String,
    pub schema_hash: String,
    pub records: Vec<Value>,
}

impl CheckpointEntry {
    pub fn key(&self) -> String {
        format!(
            "{}|{}|{}",
            self.file_sha256, self.page_range, self.schema_hash
        )
    }
}

pub struct JobCheckpoint {
    dir: PathBuf,
    file_path: PathBuf,
    entries: HashMap<String, CheckpointEntry>,
}

impl JobCheckpoint {
    pub fn open(jobs_root: &Path, job_id: &str) -> Result<Self, String> {
        let safe_id: String = job_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        if safe_id.is_empty() {
            return Err("Mã công việc không hợp lệ.".into());
        }
        let dir = jobs_root.join(safe_id);
        fs::create_dir_all(&dir).map_err(|e| format!("Không tạo được thư mục job: {e}"))?;
        let file_path = dir.join("checkpoint.jsonl");
        let mut entries = HashMap::new();
        if let Ok(file) = fs::File::open(&file_path) {
            for line in BufReader::new(file).lines().map_while(Result::ok) {
                if let Ok(entry) = serde_json::from_str::<CheckpointEntry>(&line) {
                    entries.insert(entry.key(), entry);
                }
            }
        }
        Ok(Self {
            dir,
            file_path,
            entries,
        })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn get(
        &self,
        file_sha256: &str,
        page_range: &str,
        schema_hash: &str,
    ) -> Option<&CheckpointEntry> {
        let key = format!("{file_sha256}|{page_range}|{schema_hash}");
        self.entries.get(&key)
    }

    pub fn record(&mut self, entry: CheckpointEntry) -> Result<(), String> {
        let mut line = serde_json::to_string(&entry).map_err(|e| e.to_string())?;
        line.push('\n');
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.file_path)
            .map_err(|e| format!("Không ghi được checkpoint: {e}"))?;
        file.write_all(line.as_bytes())
            .map_err(|e| format!("Không lưu được checkpoint: {e}"))?;
        file.sync_all().map_err(|e| e.to_string())?;
        self.entries.insert(entry.key(), entry);
        Ok(())
    }

    pub fn all_records(&self) -> Vec<Value> {
        let mut out = Vec::new();
        for entry in self.entries.values() {
            out.extend(entry.records.clone());
        }
        out
    }

    pub fn clear_job(jobs_root: &Path, job_id: &str) -> Result<(), String> {
        let safe_id: String = job_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        if safe_id.is_empty() {
            return Ok(());
        }
        let dir = jobs_root.join(safe_id);
        if dir.exists() {
            fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}
