//! Persistent configuration for `zgo-search`.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

fn default_true() -> bool {
    true
}

fn default_hotkey() -> String {
    "alt_shift_space".to_string()
}

fn default_max_content_kb() -> u32 {
    512
}

fn default_max_files() -> usize {
    60_000
}

fn default_excluded_dirs() -> Vec<String> {
    vec![
        ".git",
        ".svn",
        ".hg",
        "node_modules",
        "target",
        "__pycache__",
        ".venv",
        "venv",
        "$recycle.bin",
        "system volume information",
        "appdata",
        "caches",
        ".cargo",
        ".rustup",
        ".cache",
        "dist",
    ]
    .into_iter()
    .map(String::from)
    .collect()
}

fn default_roots() -> Vec<String> {
    let mut roots = Vec::new();
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from);
    if let Some(base) = home {
        for sub in ["Desktop", "Documents", "Downloads"] {
            let candidate = base.join(sub);
            if candidate.is_dir() {
                roots.push(candidate.display().to_string());
            }
        }
        if roots.is_empty() && base.is_dir() {
            roots.push(base.display().to_string());
        }
    }
    roots
}

/// Supported global hotkey presets for opening the instant search window.
pub const SEARCH_HOTKEYS: &[&str] = &[
    "alt_shift_space",
    "ctrl_shift_f",
    "ctrl_alt_space",
    "alt_space",
    "none",
];

/// Persistent settings stored in `search.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_hotkey")]
    pub hotkey: String,
    #[serde(default = "default_roots")]
    pub roots: Vec<String>,
    #[serde(default = "default_excluded_dirs")]
    pub excluded_dirs: Vec<String>,
    #[serde(default = "default_true")]
    pub index_contents: bool,
    #[serde(default = "default_max_content_kb")]
    pub max_content_kb: u32,
    #[serde(default = "default_max_files")]
    pub max_files: usize,
    #[serde(default)]
    pub recent_queries: Vec<String>,
}

impl Default for SearchConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            hotkey: default_hotkey(),
            roots: default_roots(),
            excluded_dirs: default_excluded_dirs(),
            index_contents: true,
            max_content_kb: default_max_content_kb(),
            max_files: default_max_files(),
            recent_queries: Vec::new(),
        }
    }
}

impl SearchConfig {
    pub fn sanitize(&mut self) {
        let hk = self.hotkey.trim().to_ascii_lowercase();
        self.hotkey = if SEARCH_HOTKEYS.contains(&hk.as_str()) {
            hk
        } else {
            default_hotkey()
        };
        self.max_content_kb = self.max_content_kb.clamp(32, 4096);
        self.max_files = self.max_files.clamp(500, 250_000);
        self.roots.retain(|r| !r.trim().is_empty());
        self.roots.truncate(32);
        self.recent_queries.retain(|q| !q.trim().is_empty());
        self.recent_queries.truncate(20);
    }

    pub fn record_query(&mut self, q: &str) {
        let trimmed = q.trim();
        if trimmed.len() < 2 {
            return;
        }
        self.recent_queries
            .retain(|existing| !existing.eq_ignore_ascii_case(trimmed));
        self.recent_queries.insert(0, trimmed.to_string());
        self.recent_queries.truncate(20);
    }

    pub fn apply_patch(&mut self, patch: &Value) -> Result<(), serde_json::Error> {
        let Some(patch_obj) = patch.as_object() else {
            return Ok(());
        };
        let mut base = serde_json::to_value(&*self)?;
        if let Some(base_obj) = base.as_object_mut() {
            for (k, v) in patch_obj {
                base_obj.insert(k.clone(), v.clone());
            }
        }
        let mut updated: Self = serde_json::from_value(base)?;
        updated.sanitize();
        *self = updated;
        Ok(())
    }

    pub fn config_path() -> PathBuf {
        #[cfg(target_os = "windows")]
        {
            if let Some(base) = std::env::var_os("APPDATA") {
                return PathBuf::from(base).join("zGo").join("search.json");
            }
            PathBuf::from("zGo").join("search.json")
        }
        #[cfg(target_os = "macos")]
        {
            if let Some(home) = std::env::var_os("HOME") {
                return PathBuf::from(home)
                    .join("Library")
                    .join("Application Support")
                    .join("zGo")
                    .join("search.json");
            }
            PathBuf::from("search.json")
        }
        #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
        {
            if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
                return PathBuf::from(xdg).join("zgo").join("search.json");
            }
            if let Some(home) = std::env::var_os("HOME") {
                return PathBuf::from(home)
                    .join(".config")
                    .join("zgo")
                    .join("search.json");
            }
            PathBuf::from("search.json")
        }
    }

    pub fn load() -> Self {
        Self::load_from(&Self::config_path()).unwrap_or_default()
    }

    pub fn load_from(path: &Path) -> std::io::Result<Self> {
        let bytes = fs::read(path)?;
        let mut cfg: Self = serde_json::from_slice(&bytes).map_err(std::io::Error::other)?;
        cfg.sanitize();
        Ok(cfg)
    }

    pub fn save(&self) -> std::io::Result<()> {
        self.save_to(&Self::config_path())
    }

    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent)?;
        let bytes = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        let tmp = parent.join(format!(".search.tmp.{}", std::process::id()));
        let mut f = File::create(&tmp)?;
        f.write_all(&bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, path)
    }
}
