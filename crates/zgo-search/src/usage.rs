//! Frequency and recency ranking for files opened from search results.
//!
//! Matches `prash-p/anything`: exponential 30-day half-life decay with logarithmic boost.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// Half-life of a single file open: 30 days.
pub const HALF_LIFE_SECS: i64 = 30 * 86_400;
/// Maximum relevance boost added by prior opens.
pub const MAX_BOOST: f32 = 60.0;
const BOOST_PER_DOUBLING: f32 = 20.0;
const MAX_ENTRIES: usize = 1000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct UsedEntry {
    path: String,
    weight: f32,
    at_secs: i64,
}

impl UsedEntry {
    fn weight_at(&self, now_secs: i64) -> f32 {
        let age = now_secs.saturating_sub(self.at_secs).max(0);
        self.weight * 0.5_f32.powf(age as f32 / HALF_LIFE_SECS as f32)
    }
}

#[derive(Default, Serialize, Deserialize)]
struct StoredUsage {
    opened: Vec<UsedEntry>,
}

/// Persistent tracker remembering which paths the user opens most often/recently.
#[derive(Default)]
pub struct UsageTracker {
    entries: HashMap<String, UsedEntry>,
    path: Option<PathBuf>,
}

pub fn boost_for_weight(weight: f32) -> f32 {
    if weight <= 0.0 || !weight.is_finite() {
        return 0.0;
    }
    (BOOST_PER_DOUBLING * (1.0 + weight).log2()).min(MAX_BOOST)
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

impl UsageTracker {
    pub fn new_empty() -> Self {
        Self::default()
    }

    pub fn default_path() -> PathBuf {
        crate::config::SearchConfig::config_path()
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| p.join("search_usage.json"))
            .unwrap_or_else(|| PathBuf::from("search_usage.json"))
    }

    pub fn load() -> Self {
        let path = Self::default_path();
        Self::load_from(&path)
    }

    pub fn load_from(path: &Path) -> Self {
        let mut tracker = Self {
            entries: HashMap::new(),
            path: Some(path.to_path_buf()),
        };
        if let Ok(bytes) = fs::read(path)
            && let Ok(stored) = serde_json::from_slice::<StoredUsage>(&bytes)
        {
            for entry in stored.opened {
                if !entry.path.is_empty() && entry.weight.is_finite() && entry.weight > 0.0 {
                    tracker.entries.insert(entry.path.clone(), entry);
                }
            }
        }
        tracker
    }

    pub fn record_open(&mut self, file_path: &str) {
        self.record_open_at(file_path, now_secs());
    }

    pub fn record_open_at(&mut self, file_path: &str, now: i64) {
        let key = file_path.trim().to_string();
        if key.is_empty() {
            return;
        }
        let next_weight = self
            .entries
            .get(&key)
            .map(|e| e.weight_at(now) + 1.0)
            .unwrap_or(1.0);
        self.entries.insert(
            key.clone(),
            UsedEntry {
                path: key,
                weight: next_weight,
                at_secs: now,
            },
        );
        if self.entries.len() > MAX_ENTRIES {
            let mut ranked: Vec<(String, f32)> = self
                .entries
                .iter()
                .map(|(k, v)| (k.clone(), v.weight_at(now)))
                .collect();
            ranked.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
            for (k, _) in ranked.into_iter().skip(MAX_ENTRIES * 3 / 4) {
                self.entries.remove(&k);
            }
        }
    }

    pub fn boost_for(&self, file_path: &str, now: i64) -> f32 {
        self.entries
            .get(file_path)
            .map(|e| boost_for_weight(e.weight_at(now)))
            .unwrap_or(0.0)
    }

    pub fn save(&self) -> std::io::Result<()> {
        let target = self.path.clone().unwrap_or_else(Self::default_path);
        self.save_to(&target)
    }

    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent)?;
        let stored = StoredUsage {
            opened: self.entries.values().cloned().collect(),
        };
        let bytes = serde_json::to_vec_pretty(&stored).map_err(std::io::Error::other)?;
        let tmp = parent.join(format!(".search_usage.tmp.{}", std::process::id()));
        let mut f = File::create(&tmp)?;
        f.write_all(&bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, path)
    }
}
