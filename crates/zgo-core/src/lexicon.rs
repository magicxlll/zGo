use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::compounds::{accented_heads, continuations};
use crate::config::{AppConfig, MacroEntry};
use crate::error::CoreError;

const ENGLISH_COMMON: &str = include_str!("../../../assets/dictionaries/english-common.txt");

const MAX_WORDS: usize = 500;
const MAX_PHRASES: usize = 200;
const MAX_BIGRAM_KEYS: usize = 160;
const MAX_BIGRAM_VALUES: usize = 8;
const MAX_CUSTOM_WORDS: usize = 300;
const MAX_HABIT_LEN: usize = 200;
const MAX_ENGLISH_CANDIDATES: usize = 8;
/// Times a learned entry must be observed before it is ever suggested.
const MIN_CONFIDENCE: u32 = 2;
/// Times a visible suggestion may be typed over before it is muted.
const MAX_IGNORES: u8 = 3;

static ENGLISH_SORTED: OnceLock<Vec<&'static str>> = OnceLock::new();

fn english_sorted() -> &'static [&'static str] {
    ENGLISH_SORTED
        .get_or_init(|| {
            let mut words: Vec<&'static str> = ENGLISH_COMMON
                .lines()
                .map(str::trim)
                .filter(|w| w.len() >= 3 && w.bytes().all(|b| b.is_ascii_lowercase()))
                .collect();
            words.sort_unstable();
            words.dedup();
            words
        })
        .as_slice()
}

/// Returns `true` if `word` exists in the embedded offline English dictionary.
pub fn is_known_english_word(word: &str) -> bool {
    if word.len() < 3 || !word.bytes().all(|b| b.is_ascii_alphabetic()) {
        return false;
    }
    let needle = word.to_ascii_lowercase();
    english_sorted().binary_search(&needle.as_str()).is_ok()
}

/// Returns up to `limit` lowercase English words matching `prefix` using O(log N) binary search.
pub fn english_dict_lookup(prefix: &str, limit: usize) -> Vec<&'static str> {
    if limit == 0 || prefix.is_empty() {
        return Vec::new();
    }
    let needle = prefix.to_ascii_lowercase();
    let dict = english_sorted();
    let start = dict.partition_point(|w| *w < needle.as_str());
    let mut out = Vec::with_capacity(limit.min(MAX_ENGLISH_CANDIDATES));
    for &word in &dict[start..] {
        if !word.starts_with(needle.as_str()) {
            break;
        }
        if word.len() > needle.len() {
            out.push(word);
            if out.len() >= limit {
                break;
            }
        }
    }
    out
}

const VI_COMMON_PHRASES: &[&str] = &[
    "Kiểm tra lỗi và xác minh lại toàn bộ luồng",
    "Triển khai tính năng theo kế hoạch đã thống nhất",
    "Phân tích nguyên nhân gốc rễ trước khi sửa mã",
    "Tối ưu hiệu năng và giảm độ trễ xử lý",
    "Cập nhật tài liệu và ghi chú thay đổi",
    "Chạy kiểm thử đơn vị và kiểm tra các trường hợp biên",
    "Rà soát lại thay đổi trước khi hợp nhất",
    "Phát hành bản cập nhật mới",
    "Đồng bộ cấu hình và dữ liệu cục bộ",
    "Kiểm tra bảo mật và rò rỉ dữ liệu",
    "Xin chào",
    "Cảm ơn",
    "Đồng ý",
    "Tiếp theo",
    "Đọc memory dự án để hiểu rõ ngữ cảnh",
    "Gọi sub-agents ra để cùng thực hiện giải quyết task này",
    "Kiểm tra giao diện trực quan trên cả Dark, Light và Mobile",
    "Xác minh lại bằng build release và kiểm thử tự động",
    "Viết unit test bao phủ các trường hợp biên",
    "Tạo kế hoạch chi tiết trước khi chỉnh sửa mã nguồn",
    "Rà soát lại diff trước khi commit và push lên Git",
    "Tối ưu hiệu năng, giảm độ trễ và dọn mã thừa",
    "dự án",
    "tính năng",
    "giao diện",
    "ngữ cảnh",
    "bảo mật",
    "triển khai",
    "kiểm tra",
    "kiểm định",
    "kiến trúc",
    "phiên làm việc",
    "trình duyệt",
    "tài khoản",
    "hạn mức",
    "đồ thị",
    "phản hồi",
    "cấu hình",
    "sao lưu",
    "tải xuống",
    "đính kèm",
    "tự động",
    "người dùng",
    "thư mục",
    "bộ nhớ",
    "mã nguồn",
    "nguyên nhân",
    "hệ thống",
    "trạng thái",
    "hoàn thành",
    "yêu cầu",
    "phân tích",
    "tối ưu",
    "sửa lỗi",
    "cập nhật",
    "tài liệu",
    "bản thảo",
    "phát hành",
    "gợi ý",
    "từ khóa",
    "hội thoại",
    "kế hoạch",
    "báo cáo",
    "kết quả",
    "giải pháp",
    "vấn đề",
    "hướng dẫn",
    "lưu ý",
    "mục tiêu",
    "tiến độ",
    "hiệu năng",
    "xác minh",
    "xác nhận",
    "đồng bộ",
    "tiếng Việt",
    "bàn phím",
    "gõ chữ",
    "gõ tắt",
    "từ điển",
    "ứng dụng",
    "thiết lập",
    "thông minh",
];

const EN_TECH_TERMS: &[&str] = &[
    "Rust",
    "Cargo",
    "Clippy",
    "Git",
    "GitHub",
    "Docker",
    "SQLite",
    "WebSocket",
    "TypeScript",
    "JavaScript",
    "React",
    "Python",
    "HTML",
    "CSS",
    "CLI",
    "OTA",
    "Serde",
    "Tokio",
    "WASM",
    "PowerShell",
    "architecture",
    "authentication",
    "authorization",
    "autocomplete",
    "background",
    "benchmark",
    "bootstrap",
    "branch",
    "breakpoint",
    "build",
    "cache",
    "callback",
    "channel",
    "checkpoint",
    "clipboard",
    "commit",
    "component",
    "compression",
    "concurrency",
    "configuration",
    "connection",
    "constraint",
    "container",
    "context",
    "controller",
    "dashboard",
    "database",
    "debounce",
    "debug",
    "debugger",
    "default",
    "dependency",
    "deploy",
    "deployment",
    "deprecated",
    "description",
    "diagnostics",
    "dictionary",
    "directory",
    "dispatch",
    "documentation",
    "download",
    "endpoint",
    "environment",
    "exception",
    "execution",
    "extension",
    "fallback",
    "feedback",
    "filesystem",
    "formatter",
    "framework",
    "frontend",
    "function",
    "handler",
    "identifier",
    "implementation",
    "indicator",
    "inference",
    "infrastructure",
    "injection",
    "installation",
    "integration",
    "interface",
    "interrupt",
    "iteration",
    "latency",
    "lifecycle",
    "listener",
    "localhost",
    "markdown",
    "mechanism",
    "merge",
    "middleware",
    "migration",
    "module",
    "monitoring",
    "namespace",
    "navigation",
    "notification",
    "observability",
    "optimization",
    "package",
    "parameter",
    "parser",
    "patch",
    "payload",
    "permission",
    "persistence",
    "pipeline",
    "placeholder",
    "platform",
    "preference",
    "preview",
    "priority",
    "procedure",
    "process",
    "production",
    "profile",
    "progress",
    "protocol",
    "prototype",
    "provider",
    "query",
    "rebase",
    "recovery",
    "redirect",
    "refactor",
    "reference",
    "refresh",
    "regression",
    "registry",
    "release",
    "reliability",
    "remote",
    "render",
    "repository",
    "request",
    "requirement",
    "resolution",
    "resource",
    "response",
    "restore",
    "rollback",
    "router",
    "runtime",
    "rustfmt",
    "sandbox",
    "scheduler",
    "schema",
    "screenshot",
    "security",
    "selector",
    "semantic",
    "semver",
    "sequence",
    "serialization",
    "server",
    "session",
    "settings",
    "shortcut",
    "signature",
    "snapshot",
    "socket",
    "solution",
    "source",
    "specification",
    "stability",
    "staging",
    "standalone",
    "standard",
    "statement",
    "status",
    "storage",
    "strategy",
    "streaming",
    "structure",
    "summary",
    "surface",
    "symbol",
    "syntax",
    "system",
    "telemetry",
    "template",
    "terminal",
    "throttle",
    "threshold",
    "timeout",
    "timestamp",
    "toggle",
    "toolchain",
    "tooltip",
    "transaction",
    "transfer",
    "transform",
    "transition",
    "translation",
    "transport",
    "trigger",
    "troubleshooting",
    "truncate",
    "typography",
    "unicode",
    "uninstall",
    "update",
    "upload",
    "upstream",
    "username",
    "utility",
    "validation",
    "variable",
    "vector",
    "verification",
    "version",
    "viewport",
    "virtual",
    "visibility",
    "vulnerability",
    "warning",
    "watcher",
    "webview",
    "whitespace",
    "widget",
    "window",
    "workflow",
    "workspace",
    "worktree",
    "wrapper",
];

const CURATED_BIGRAMS: &[(&str, &[&str])] = &[
    (
        "git",
        &[
            "status", "diff", "commit", "push", "pull", "log", "branch", "worktree",
        ],
    ),
    ("cargo", &["test", "clippy", "build", "fmt", "check", "run"]),
    ("trien", &["khai"]),
    ("doc", &["tài liệu", "kỹ"]),
    ("phan", &["tích"]),
    ("toi", &["ưu"]),
    ("sua", &["lỗi", "mã"]),
    ("cap", &["nhật"]),
    ("chay", &["test", "clippy", "build", "lại"]),
    ("dong", &["bộ"]),
    ("phat", &["hành"]),
    ("giao", &["diện"]),
    ("bao", &["mật"]),
    ("ngu", &["cảnh"]),
    ("du", &["án"]),
    ("tinh", &["năng"]),
    ("bo", &["nhớ"]),
    ("ma", &["nguồn"]),
    ("nguyen", &["nhân"]),
    ("tai", &["liệu", "khoản", "xuống"]),
    ("xac", &["minh", "nhận"]),
    ("hoan", &["thành", "tác"]),
    ("unit", &["test"]),
    ("build", &["release"]),
    ("npm", &["run", "test", "install"]),
    ("docker", &["compose", "build", "ps"]),
    ("rust", &["fmt", "test", "clippy"]),
    ("xin", &["chào"]),
    ("cam", &["ơn"]),
    ("goi", &["sub-agents"]),
    ("mo", &["trình duyệt", "tab", "tệp"]),
    ("chup", &["màn hình"]),
    ("dich", &["nhanh", "văn bản", "sang"]),
    ("tim", &["kiếm", "tệp", "trong"]),
    ("ket", &["quả", "nối"]),
    ("kiem", &["tra", "định", "chứng", "thử"]),
];

/// Inline ghost-text autocomplete suggestion relative to the current line before the caret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GhostSuggestion {
    /// Text rendered faded right after the caret.
    pub suffix: String,
    /// Number of Unicode scalar values before the caret to remove before inserting `replacement`.
    pub replace_len: usize,
    /// Text inserted after deleting `replace_len` characters.
    pub replacement: String,
}

/// Frequency and recency record for a learned bigram target word.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WordCount {
    pub word: String,
    pub count: u32,
    #[serde(default)]
    pub last_used_ms: u64,
}

/// Frequency and recency record for a learned full-line phrase.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhraseCount {
    pub text: String,
    pub count: u32,
    #[serde(default)]
    pub last_used_ms: u64,
}

/// Locally learned typing habits combined with offline Vietnamese and English dictionaries.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HabitStore {
    pub words: BTreeMap<String, u32>,
    pub bigrams: BTreeMap<String, Vec<WordCount>>,
    pub phrases: Vec<PhraseCount>,
    pub custom_words: Vec<String>,
    pub last_updated_ms: u64,
    /// Suggestions shown but typed over during this run, keyed by replacement text.
    #[serde(skip)]
    ignored: BTreeMap<String, u8>,
    #[serde(skip)]
    path: Option<PathBuf>,
}

/// Splits off the next word of a suggestion so hosts can accept it piece by piece.
///
/// Returns the suggestion to apply now, or `None` when its text differs from what gets
/// inserted, as with macros.
pub fn split_first_word(current: &GhostSuggestion) -> Option<GhostSuggestion> {
    // Macro previews show text that differs from what gets inserted.
    let tail: String = current
        .replacement
        .chars()
        .skip(current.replace_len)
        .collect();
    if tail != current.suffix {
        return None;
    }
    let mut seen_word = false;
    let take = current
        .suffix
        .chars()
        .position(|c| {
            let stop = seen_word && c.is_whitespace();
            seen_word |= !c.is_whitespace();
            stop
        })
        .unwrap_or_else(|| current.suffix.chars().count());
    if !seen_word {
        return None;
    }
    Some(GhostSuggestion {
        suffix: current.suffix.chars().take(take).collect(),
        replace_len: current.replace_len,
        replacement: current
            .replacement
            .chars()
            .take(current.replace_len + take)
            .collect(),
    })
}

/// Shrinks an active ghost suggestion in place when the user types ahead matching letters
/// (accent/case-tolerant via [`fold_vi`]), matching zDr's zero-flicker inline completion.
pub fn shrink_suggestion(current: &GhostSuggestion, typed_delta: &str) -> Option<GhostSuggestion> {
    if typed_delta.is_empty() || typed_delta.contains('\n') {
        return None;
    }
    let delta_chars = typed_delta.chars().count();
    let suffix_chars = current.suffix.chars().count();
    if delta_chars >= suffix_chars {
        return None;
    }
    let delta_fold = fold_vi(typed_delta);
    let suffix_fold = fold_vi(&current.suffix);
    if !suffix_fold.starts_with(&delta_fold) {
        return None;
    }
    let shrunk_suffix: String = current.suffix.chars().skip(delta_chars).collect();
    if shrunk_suffix.is_empty() {
        return None;
    }
    let matched_prefix: String = current.suffix.chars().take(delta_chars).collect();
    if current.replace_len > 0 {
        Some(GhostSuggestion {
            suffix: shrunk_suffix,
            replace_len: current.replace_len.saturating_add(delta_chars),
            replacement: current.replacement.clone(),
        })
    } else if typed_delta.to_lowercase() != matched_prefix.to_lowercase() {
        Some(GhostSuggestion {
            suffix: shrunk_suffix,
            replace_len: delta_chars,
            replacement: current.suffix.clone(),
        })
    } else {
        Some(GhostSuggestion {
            replacement: shrunk_suffix.clone(),
            suffix: shrunk_suffix,
            replace_len: 0,
        })
    }
}

/// Folds Vietnamese diacritics and letter case into plain ASCII-comparable lowercase characters.
pub fn fold_vi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for c in input.chars() {
        if ('\u{0300}'..='\u{036F}').contains(&c) {
            continue;
        }
        let folded = match c {
            'à' | 'á' | 'ả' | 'ã' | 'ạ' | 'ă' | 'ằ' | 'ắ' | 'ẳ' | 'ẵ' | 'ặ' | 'â' | 'ầ' | 'ấ'
            | 'ẩ' | 'ẫ' | 'ậ' | 'À' | 'Á' | 'Ả' | 'Ã' | 'Ạ' | 'Ă' | 'Ằ' | 'Ắ' | 'Ẳ' | 'Ẵ' | 'Ặ'
            | 'Â' | 'Ầ' | 'Ấ' | 'Ẩ' | 'Ẫ' | 'Ậ' => 'a',
            'è' | 'é' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ề' | 'ế' | 'ể' | 'ễ' | 'ệ' | 'È' | 'É' | 'Ẻ'
            | 'Ẽ' | 'Ẹ' | 'Ê' | 'Ề' | 'Ế' | 'Ể' | 'Ễ' | 'Ệ' => 'e',
            'ì' | 'í' | 'ỉ' | 'ĩ' | 'ị' | 'Ì' | 'Í' | 'Ỉ' | 'Ĩ' | 'Ị' => 'i',
            'ò' | 'ó' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ồ' | 'ố' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ờ' | 'ớ'
            | 'ở' | 'ỡ' | 'ợ' | 'Ò' | 'Ó' | 'Ỏ' | 'Õ' | 'Ọ' | 'Ô' | 'Ồ' | 'Ố' | 'Ổ' | 'Ỗ' | 'Ộ'
            | 'Ơ' | 'Ờ' | 'Ớ' | 'Ở' | 'Ỡ' | 'Ợ' => 'o',
            'ù' | 'ú' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ừ' | 'ứ' | 'ử' | 'ữ' | 'ự' | 'Ù' | 'Ú' | 'Ủ'
            | 'Ũ' | 'Ụ' | 'Ư' | 'Ừ' | 'Ứ' | 'Ử' | 'Ữ' | 'Ự' => 'u',
            'ỳ' | 'ý' | 'ỷ' | 'ỹ' | 'ỵ' | 'Ỳ' | 'Ý' | 'Ỷ' | 'Ỹ' | 'Ỵ' => 'y',
            'đ' | 'Đ' => 'd',
            other => {
                for lc in other.to_lowercase() {
                    out.push(lc);
                }
                continue;
            }
        };
        out.push(folded);
    }
    out
}

fn diacritic_count(s: &str) -> usize {
    s.chars().filter(|c| !c.is_ascii()).count()
}

fn has_prefixed_token(s: &str, prefix: &str, min_tail: usize) -> bool {
    let mut start = 0usize;
    while let Some(rel) = s[start..].find(prefix) {
        let idx = start + rel;
        let boundary_ok = idx == 0
            || s[..idx]
                .chars()
                .next_back()
                .is_none_or(|c| !(c.is_alphanumeric() || c == '_'));
        if boundary_ok {
            let tail_start = idx + prefix.len();
            let tail_len = s[tail_start..]
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '-')
                .count();
            if tail_len >= min_tail {
                return true;
            }
        }
        start = idx + prefix.len();
    }
    false
}

fn has_long_hex_run(s: &str, min_len: usize) -> bool {
    let mut run = 0usize;
    for b in s.bytes() {
        if b.is_ascii_hexdigit() {
            run += 1;
            if run >= min_len {
                return true;
            }
        } else {
            run = 0;
        }
    }
    false
}

fn has_email(s: &str) -> bool {
    for tok in s.split_whitespace() {
        let trimmed =
            tok.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '@' && c != '.');
        if let Some((local, domain)) = trimmed.split_once('@')
            && !local.is_empty()
            && domain.contains('.')
            && !domain.starts_with('.')
            && !domain.ends_with('.')
        {
            return true;
        }
    }
    false
}

fn has_long_url(s: &str) -> bool {
    for tok in s.split_whitespace() {
        let lower = tok.to_ascii_lowercase();
        if (lower.starts_with("http://") || lower.starts_with("https://"))
            && (tok.len() > 40 || tok.contains('?'))
        {
            return true;
        }
    }
    false
}

fn passes_luhn(digits: &[u8]) -> bool {
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(i, d)| {
            let d = u32::from(*d);
            match (i % 2, d) {
                (0, _) => d,
                (_, d) if d > 4 => d * 2 - 9,
                (_, d) => d * 2,
            }
        })
        .sum();
    sum.is_multiple_of(10)
}

/// Detects payment card numbers, optionally grouped by spaces or dashes.
fn has_card_number(s: &str) -> bool {
    let mut digits: Vec<u8> = Vec::new();
    for b in s.bytes().chain(std::iter::once(b'\n')) {
        match b {
            b'0'..=b'9' => digits.push(b - b'0'),
            b' ' | b'-' if !digits.is_empty() => {}
            _ => {
                if (13..=19).contains(&digits.len()) && passes_luhn(&digits) {
                    return true;
                }
                digits.clear();
            }
        }
    }
    false
}

/// Heuristic for password-shaped tokens: mixed character classes or interleaved letters/digits.
fn is_password_like(token: &str) -> bool {
    let len = token.chars().count();
    if len < 8 || token.contains('/') || token.contains('\\') {
        return false;
    }
    let lower = token.chars().any(char::is_lowercase);
    let upper = token.chars().any(char::is_uppercase);
    let digit = token.chars().any(|c| c.is_ascii_digit());
    let symbol = token
        .chars()
        .any(|c| matches!(c, '@' | '#' | '$' | '%' | '^' | '&' | '*' | '!' | '?' | '='));
    if !digit || !(lower || upper) {
        return false;
    }
    if symbol || (lower && upper && len >= 10) {
        return true;
    }
    let kinds: Vec<bool> = token
        .chars()
        .filter(|c| c.is_alphanumeric())
        .map(|c| c.is_ascii_digit())
        .collect();
    len >= 10 && kinds.windows(2).filter(|w| w[0] != w[1]).count() >= 3
}

/// Detects one-time codes, PINs, card numbers, and password-shaped tokens.
fn has_credential_shape(s: &str) -> bool {
    if has_card_number(s) {
        return true;
    }
    let mut has_digit_token = false;
    for tok in s.split_whitespace() {
        let core = clean_token(tok);
        if core.len() >= 6 && is_all_digits(core) {
            return true;
        }
        has_digit_token |= core.bytes().filter(u8::is_ascii_digit).count() >= 3;
        if is_password_like(tok) {
            return true;
        }
    }
    if !has_digit_token {
        return false;
    }
    let folded = fold_vi(s);
    folded.contains("mat khau")
        || folded.contains("password")
        || folded
            .split(|c: char| !c.is_alphanumeric())
            .any(|w| matches!(w, "otp" | "pin" | "cvv" | "cvc" | "pass" | "passcode"))
}

/// Returns `true` if `raw` contains secrets, tokens, keys, emails, long hex runs, or long URLs
/// that must never be learned locally.
pub fn is_sensitive_text(raw: &str) -> bool {
    let s = raw.trim();
    if s.is_empty() || s.chars().count() > MAX_HABIT_LEN {
        return true;
    }

    if has_prefixed_token(s, "sk-", 3)
        || has_prefixed_token(s, "ghp_", 3)
        || has_prefixed_token(s, "gho_", 3)
        || has_prefixed_token(s, "ghu_", 3)
        || has_prefixed_token(s, "ghs_", 3)
        || has_prefixed_token(s, "github_pat_", 3)
        || s.contains("AIza")
        || s.contains("AKIA")
        || s.contains("eyJ")
        || s.contains("-----BEGIN ")
    {
        return true;
    }

    let lower = s.to_ascii_lowercase();
    if lower.contains("bearer ")
        || lower.contains("token=")
        || lower.contains("password=")
        || lower.contains("api_key=")
        || lower.contains("secret=")
        || lower.contains("authorization:")
    {
        return true;
    }

    has_long_hex_run(s, 32) || has_email(s) || has_long_url(s) || has_credential_shape(s)
}

fn recency_decay(last_used_ms: u64, now_ms: u64) -> f64 {
    if last_used_ms == 0 || now_ms == 0 {
        return 0.55;
    }
    let age_days = now_ms.saturating_sub(last_used_ms) as f64 / 86_400_000.0;
    1.0 / (1.0 + age_days * 0.12)
}

fn exact_case_bonus(raw: &str, candidate: &str) -> f64 {
    if raw.is_empty() {
        return 0.0;
    }
    if candidate.starts_with(raw) {
        6.0
    } else if candidate.to_lowercase().starts_with(&raw.to_lowercase()) {
        3.0
    } else {
        0.0
    }
}

fn adjust_mid_sentence_case(candidate: &str, raw_match: &str) -> String {
    let mut raw_chars = raw_match.chars();
    let mut cand_chars = candidate.chars();
    let (Some(first_raw), Some(first_cand)) = (raw_chars.next(), cand_chars.next()) else {
        return candidate.to_string();
    };
    let second_upper = cand_chars.clone().next().is_some_and(char::is_uppercase);
    if first_raw.is_lowercase() && first_cand.is_uppercase() && !second_upper {
        let mut out = String::with_capacity(candidate.len());
        for lc in first_cand.to_lowercase() {
            out.push(lc);
        }
        out.push_str(cand_chars.as_str());
        out
    } else {
        candidate.to_string()
    }
}

fn make_suggestion(raw_match: &str, candidate: &str) -> Option<GhostSuggestion> {
    let raw_char_len = raw_match.chars().count();
    let cand_char_len = candidate.chars().count();
    if cand_char_len <= raw_char_len {
        return None;
    }
    let raw_fold = fold_vi(raw_match);
    let cand_fold = fold_vi(candidate);
    if !cand_fold.starts_with(&raw_fold) {
        return None;
    }
    let suffix: String = candidate.chars().skip(raw_char_len).collect();
    if suffix.is_empty() {
        return None;
    }
    let exact_diacritic = candidate
        .to_lowercase()
        .starts_with(&raw_match.to_lowercase());
    if exact_diacritic {
        Some(GhostSuggestion {
            replacement: suffix.clone(),
            suffix,
            replace_len: 0,
        })
    } else {
        Some(GhostSuggestion {
            suffix,
            replace_len: raw_char_len,
            replacement: candidate.to_string(),
        })
    }
}

fn curated_next(prev: &str) -> &'static [&'static str] {
    let fold = fold_vi(prev);
    CURATED_BIGRAMS
        .iter()
        .find(|(k, _)| *k == fold)
        .map_or(&[], |(_, next)| *next)
}

/// Compound continuations after `prev `, preferring a two-word head such as `"công ty"`.
fn compound_next(raw: &str, prev: &str) -> &'static [&'static str] {
    let words: Vec<&str> = raw.split_whitespace().rev().take(2).collect();
    if let [last, before] = words.as_slice() {
        let pair = continuations(&format!("{before} {last}"));
        if !pair.is_empty() {
            return pair;
        }
    }
    let exact = continuations(prev);
    if !exact.is_empty() || !prev.is_ascii() || is_known_english_word(prev) {
        return exact;
    }
    // Unaccented typing: only follow through when the spelling is unambiguous.
    match accented_heads(prev) {
        [only] => continuations(only),
        _ => &[],
    }
}

fn apply_first_case(typed: &str, candidate: &str) -> String {
    let mut chars = candidate.chars();
    match (typed.chars().next(), chars.next()) {
        (Some(t), Some(c)) if t.is_uppercase() => c.to_uppercase().chain(chars).collect(),
        _ => candidate.to_string(),
    }
}

fn clean_token(raw: &str) -> &str {
    raw.trim_matches(|c: char| {
        matches!(
            c,
            '.' | ','
                | ';'
                | ':'
                | '!'
                | '?'
                | '('
                | ')'
                | '['
                | ']'
                | '{'
                | '}'
                | '"'
                | '\''
                | '`'
                | '<'
                | '>'
        )
    })
    .trim()
}

fn is_all_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn is_prediction_word_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '+' | '#' | '.' | '/' | '-')
}

fn trailing_word(raw: &str) -> Option<&str> {
    let trimmed_end = raw;
    let start = trimmed_end
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_prediction_word_char(*c))
        .last()
        .map(|(idx, _)| idx)?;
    let word = &trimmed_end[start..];
    if word.chars().count() >= 2 {
        Some(word)
    } else {
        None
    }
}

/// Splits a line with trailing whitespace into `(previous_word)` if it ends in `<word><space>`.
fn bigram_after_space(raw: &str) -> Option<&str> {
    let last_char = raw.chars().last()?;
    if !last_char.is_whitespace() {
        return None;
    }
    let without_space = &raw[..raw.len() - last_char.len_utf8()];
    if without_space.ends_with(char::is_whitespace) {
        return None;
    }
    trailing_word(without_space)
}

/// Splits a line ending in `<prev_word><ws+><current_word>`.
fn bigram_partial(raw: &str) -> Option<(&str, &str)> {
    let cur = trailing_word(raw)?;
    let cur_start = raw.len() - cur.len();
    let before_cur = &raw[..cur_start];
    if !before_cur.ends_with(char::is_whitespace) {
        return None;
    }
    let trimmed = before_cur.trim_end_matches(char::is_whitespace);
    let prev = trailing_word(trimmed)?;
    Some((prev, cur))
}

/// Returns up to `max_words` trailing whitespace-separated words (preserving spacing).
fn tail_slice(raw: &str, max_words: usize) -> Option<&str> {
    let trimmed_start = raw.trim_start();
    let mut words = 0usize;
    let mut in_word = false;
    let mut start_idx = raw.len();
    for (idx, c) in raw.char_indices().rev() {
        if c.is_whitespace() {
            if in_word {
                words += 1;
                if words == max_words {
                    start_idx = idx + c.len_utf8();
                    break;
                }
                in_word = false;
            }
        } else {
            in_word = true;
            start_idx = idx;
        }
    }
    let tail = &raw[start_idx..];
    if tail.is_empty() || tail == trimmed_start {
        None
    } else {
        Some(tail)
    }
}

impl HabitStore {
    /// Creates an empty, unbacked habit store.
    pub fn new_empty() -> Self {
        Self::default()
    }

    /// Returns the default OS-specific path for `habits.json` beside `config.json`.
    pub fn habits_path() -> PathBuf {
        let cfg = AppConfig::config_path();
        cfg.parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| p.join("habits.json"))
            .unwrap_or_else(|| PathBuf::from("habits.json"))
    }

    /// Loads habits from [`Self::habits_path`], falling back to an empty store on error.
    pub fn load() -> Self {
        let path = Self::habits_path();
        let Ok(bytes) = fs::read(&path) else {
            return Self {
                path: Some(path),
                ..Self::default()
            };
        };
        let raw: Self = serde_json::from_slice(&bytes).unwrap_or_default();
        let mut clean = raw.clone();
        clean.sanitize();
        clean.path = Some(path);
        // Entries the current filter considers sensitive must also disappear from disk.
        if clean.words.len() != raw.words.len()
            || clean.phrases.len() != raw.phrases.len()
            || clean.custom_words.len() != raw.custom_words.len()
            || clean.bigrams != raw.bigrams
        {
            let _ = clean.save();
        }
        clean
    }

    /// Loads habits from an explicit path and remembers it for [`Self::save`].
    pub fn load_from(path: &Path) -> Result<Self, CoreError> {
        let bytes = fs::read(path)?;
        let mut store: Self = serde_json::from_slice(&bytes)?;
        store.path = Some(path.to_path_buf());
        store.sanitize();
        Ok(store)
    }

    /// Overrides the backing path used by [`Self::save`].
    pub fn set_path(&mut self, path: impl Into<PathBuf>) {
        self.path = Some(path.into());
    }

    /// Atomically saves habits to the remembered path or [`Self::habits_path`].
    pub fn save(&self) -> Result<(), CoreError> {
        let target = self.path.clone().unwrap_or_else(Self::habits_path);
        self.save_to(&target)
    }

    /// Atomically writes habits to `path` via a sibling temp file, `sync_all`, and `rename`.
    pub fn save_to(&self, path: &Path) -> Result<(), CoreError> {
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent)?;

        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("habits.json");
        let tmp_path = parent.join(format!(".{file_name}.tmp.{}", std::process::id()));

        let json = serde_json::to_vec_pretty(self)?;
        let write_result = (|| -> Result<(), CoreError> {
            let mut file = File::create(&tmp_path)?;
            file.write_all(&json)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&tmp_path, path)?;
            Ok(())
        })();

        if write_result.is_err() {
            let _ = fs::remove_file(&tmp_path);
        }
        write_result
    }

    /// Learns words, bigrams, and phrases from `text`, skipping secrets and code fences.
    pub fn learn_text(&mut self, text: &str, now_ms: u64) {
        let trimmed = text.trim();
        if trimmed.is_empty() || trimmed.starts_with('!') || trimmed.starts_with("/login") {
            return;
        }
        let mut in_fence = false;
        let mut learned_lines = 0usize;

        for raw_line in trimmed.lines() {
            let line = raw_line.trim();
            if line.starts_with("```") || line.starts_with("~~~") {
                in_fence = !in_fence;
                continue;
            }
            if in_fence || line.is_empty() || line.starts_with('!') || line.starts_with('/') {
                continue;
            }
            if is_sensitive_text(line) {
                continue;
            }

            if learned_lines < 8 && line.chars().count() >= 6 {
                learned_lines += 1;
                let key = fold_vi(line);
                if let Some(hit) = self.phrases.iter_mut().find(|p| fold_vi(&p.text) == key) {
                    if diacritic_count(line) > diacritic_count(&hit.text) {
                        hit.text = line.to_string();
                    }
                    hit.count = hit.count.saturating_add(1).min(10_000);
                    hit.last_used_ms = now_ms;
                } else {
                    self.phrases.insert(
                        0,
                        PhraseCount {
                            text: line.to_string(),
                            count: 1,
                            last_used_ms: now_ms,
                        },
                    );
                }
            }

            let mut tokens: Vec<&str> = Vec::new();
            for raw_tok in line.split_whitespace() {
                let w = clean_token(raw_tok);
                let char_len = w.chars().count();
                if !(2..=40).contains(&char_len) || is_all_digits(w) || is_sensitive_text(w) {
                    continue;
                }
                tokens.push(w);
                if char_len >= 3 {
                    self.upsert_word(w);
                }
            }
            for pair in tokens.windows(2) {
                self.upsert_bigram(pair[0], pair[1], now_ms);
            }
        }

        self.last_updated_ms = now_ms;
        self.prune(now_ms);
    }

    /// Adds a custom user word (case-preserved) if valid and non-sensitive.
    pub fn add_word(&mut self, word: &str) {
        let clean = word.trim();
        let len = clean.chars().count();
        if !(2..=64).contains(&len) || is_sensitive_text(clean) {
            return;
        }
        let lower = clean.to_lowercase();
        if !self.custom_words.iter().any(|w| w.to_lowercase() == lower) {
            self.custom_words.insert(0, clean.to_string());
            if self.custom_words.len() > MAX_CUSTOM_WORDS {
                self.custom_words.truncate(MAX_CUSTOM_WORDS);
            }
        }
    }

    /// Removes `word` from custom words and learned words (case-insensitive).
    pub fn remove_word(&mut self, word: &str) -> bool {
        let target = word.trim().to_lowercase();
        if target.is_empty() {
            return false;
        }
        let prev_custom = self.custom_words.len();
        self.custom_words.retain(|w| w.to_lowercase() != target);
        let mut removed = self.custom_words.len() < prev_custom;

        let keys_to_remove: Vec<String> = self
            .words
            .keys()
            .filter(|k| k.to_lowercase() == target)
            .cloned()
            .collect();
        for k in keys_to_remove {
            self.words.remove(&k);
            removed = true;
        }
        removed
    }

    /// Clears all learned words, bigrams, phrases, and custom words.
    pub fn clear(&mut self) {
        self.words.clear();
        self.bigrams.clear();
        self.phrases.clear();
        self.custom_words.clear();
        self.last_updated_ms = 0;
        self.ignored.clear();
    }

    /// Returns up to `limit` top words, prioritizing `custom_words` then highest-frequency `words`.
    pub fn top_words(&self, limit: usize) -> Vec<String> {
        if limit == 0 {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(limit.min(self.custom_words.len() + self.words.len()));
        for w in &self.custom_words {
            if out.len() >= limit {
                return out;
            }
            out.push(w.clone());
        }
        let mut ranked: Vec<(&str, u32)> =
            self.words.iter().map(|(w, c)| (w.as_str(), *c)).collect();
        ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        for (w, _) in ranked {
            if out.len() >= limit {
                break;
            }
            if !out.iter().any(|existing| existing.eq_ignore_ascii_case(w)) {
                out.push(w.to_string());
            }
        }
        out
    }

    /// Learns a single word and optional preceding bigram immediately as the user types.
    pub fn learn_word_pair(&mut self, prev: Option<&str>, word: &str, now_ms: u64) {
        let w = clean_token(word);
        let char_len = w.chars().count();
        if !(2..=40).contains(&char_len) || is_all_digits(w) || is_sensitive_text(w) {
            return;
        }
        if char_len >= 3 {
            self.upsert_word(w);
        }
        if let Some(p_raw) = prev {
            let p = clean_token(p_raw);
            let p_len = p.chars().count();
            if (2..=40).contains(&p_len) && !is_all_digits(p) && !is_sensitive_text(p) {
                self.upsert_bigram(p, w, now_ms);
            }
        }
        self.last_updated_ms = now_ms;
        self.prune(now_ms);
    }

    /// Predicts an inline ghost completion checking enabled macro triggers first (Tier-0),
    /// then falling through to [`Self::predict`].
    pub fn predict_with_macros(
        &self,
        line_before_cursor: &str,
        macros: &[MacroEntry],
        now_ms: u64,
    ) -> Option<GhostSuggestion> {
        if !macros.is_empty() {
            let last_tok = line_before_cursor
                .rsplit(char::is_whitespace)
                .next()
                .unwrap_or("");
            if !last_tok.is_empty()
                && last_tok.chars().count() <= 32
                && let Some(hit) = macros
                    .iter()
                    .find(|m| m.enabled && !m.trigger.is_empty() && m.trigger == last_tok)
                && !hit.replacement.is_empty()
            {
                let one_line = hit.replacement.replace(['\r', '\n'], " ");
                let preview: String = if one_line.chars().count() > 64 {
                    let s: String = one_line.chars().take(61).collect();
                    format!(" → {s}...")
                } else {
                    format!(" → {one_line}")
                };
                return Some(GhostSuggestion {
                    suffix: preview,
                    replace_len: last_tok.chars().count(),
                    replacement: hit.replacement.clone(),
                });
            }
        }
        self.predict(line_before_cursor, now_ms)
    }

    /// Records whether a suggestion the user actually saw was accepted or typed over.
    ///
    /// Suggestions ignored [`MAX_IGNORES`] times stop appearing until zGo restarts.
    pub fn note_ghost_outcome(&mut self, suggestion: &GhostSuggestion, accepted: bool) {
        let key = suggestion.replacement.trim().to_lowercase();
        if accepted {
            self.ignored.remove(&key);
        } else if self.ignored.len() < MAX_WORDS || self.ignored.contains_key(&key) {
            let count = self.ignored.entry(key).or_insert(0);
            *count = count.saturating_add(1);
        }
    }

    fn is_ignored(&self, suggestion: &GhostSuggestion) -> bool {
        !self.ignored.is_empty()
            && self
                .ignored
                .get(&suggestion.replacement.trim().to_lowercase())
                .is_some_and(|n| *n >= MAX_IGNORES)
    }

    /// Predicts an inline ghost completion for `line_before_cursor`.
    ///
    /// Only confident completions are returned: learned entries must have been seen twice, single
    /// words need three typed characters, and English dictionaries stay out of Vietnamese lines.
    pub fn predict(&self, line_before_cursor: &str, now_ms: u64) -> Option<GhostSuggestion> {
        let raw = line_before_cursor;
        let trimmed_left = raw.trim_start();
        let prefix_chars = trimmed_left.chars().count();
        if prefix_chars < 2 || trimmed_left.starts_with('/') || trimmed_left.starts_with('!') {
            return None;
        }

        let mut best_sug: Option<GhostSuggestion> = None;
        let mut best_score = -1.0_f64;

        let mut consider = |raw_match: &str, candidate: &str, score: f64| {
            if score <= best_score {
                return;
            }
            if let Some(sug) = make_suggestion(raw_match, candidate)
                && !self.is_ignored(&sug)
            {
                best_score = score;
                best_sug = Some(sug);
            }
        };

        let confident_phrases = || self.phrases.iter().filter(|p| p.count >= MIN_CONFIDENCE);
        let starts_second_word = trimmed_left.trim_end() != trimmed_left
            || trimmed_left.split_whitespace().nth(1).is_some();

        // 1) Whole-line phrases, only once the user is clearly past the first word.
        if starts_second_word && prefix_chars >= 6 {
            for p in confident_phrases() {
                let bonus = if p.text.len() < 80 { 18.0 } else { 15.0 };
                let score = (p.count as f64) * recency_decay(p.last_used_ms, now_ms) * 18.0
                    + exact_case_bonus(trimmed_left, &p.text)
                    + bonus;
                consider(trimmed_left, &p.text, score);
            }
            for &phrase in VI_COMMON_PHRASES {
                let adjusted = adjust_mid_sentence_case(phrase, trimmed_left);
                let score = 12.0 + exact_case_bonus(trimmed_left, &adjusted);
                consider(trimmed_left, &adjusted, score);
            }
        }

        // 2) Mid-sentence tail match (last 3 words, then last 2 words).
        for (n_words, tail_bonus) in [(3usize, 7.0_f64), (2usize, 5.0_f64)] {
            let Some(tail) = tail_slice(raw, n_words) else {
                continue;
            };
            let tail_chars = tail.chars().count();
            if tail_chars < 5 {
                continue;
            }
            for p in confident_phrases().filter(|p| p.text.chars().count() > tail_chars) {
                let score = (p.count as f64) * recency_decay(p.last_used_ms, now_ms) * 9.0
                    + exact_case_bonus(tail, &p.text)
                    + tail_bonus;
                consider(tail, &p.text, score);
            }
            for &phrase in VI_COMMON_PHRASES {
                if phrase.chars().count() <= tail_chars {
                    continue;
                }
                let adjusted = adjust_mid_sentence_case(phrase, tail);
                let score = 9.0 + exact_case_bonus(tail, &adjusted) + tail_bonus;
                consider(tail, &adjusted, score);
            }
        }

        // 3) Next word after a trailing space (`"git "`, `"cargo "`, `"kiểm "`).
        if let Some(prev) = bigram_after_space(raw) {
            for item in self.learned_next(prev) {
                let score = (item.count as f64) * recency_decay(item.last_used_ms, now_ms) * 16.0;
                consider("", &item.word, score);
            }
            for (idx, &word) in curated_next(prev).iter().enumerate() {
                consider("", word, 14.0 - (idx as f64) * 0.4);
            }
            for (idx, &word) in compound_next(raw, prev).iter().take(3).enumerate() {
                consider("", word, 15.0 - (idx as f64) * 0.4);
            }
            return best_sug;
        }

        // 4) Partially typed second word (`"git st"`, `"trien kh"`, `"công vi"`).
        if let Some((prev, cur)) = bigram_partial(raw) {
            for item in self.learned_next(prev) {
                let score = (item.count as f64) * recency_decay(item.last_used_ms, now_ms) * 16.0
                    + exact_case_bonus(cur, &item.word)
                    + 12.0;
                consider(cur, &item.word, score);
            }
            for (idx, &word) in curated_next(prev).iter().enumerate() {
                let score = 15.0 - (idx as f64) * 0.4 + exact_case_bonus(cur, word);
                consider(cur, word, score);
            }
            for (idx, &word) in continuations(prev).iter().enumerate() {
                let score = 16.0 - (idx as f64) * 0.3 + exact_case_bonus(cur, word);
                consider(cur, word, score);
            }
            // Fully unaccented typing: restore the accents of both words at once.
            if prev.is_ascii() && cur.is_ascii() && !is_known_english_word(prev) {
                let pair = &raw[raw.len() - cur.len() - prev.len() - 1..];
                for head in accented_heads(prev) {
                    for (idx, tail) in continuations(head).iter().enumerate() {
                        let full = apply_first_case(prev, &format!("{head} {tail}"));
                        consider(pair, &full, 22.0 - (idx as f64) * 0.3);
                    }
                }
            }
        }

        // 5) Single trailing word.
        let Some(word) = trailing_word(raw).filter(|w| w.chars().count() >= 3) else {
            return best_sug;
        };
        let before = &raw[..raw.len() - word.len()];
        let vietnamese = !word.is_ascii() || !before.is_ascii();

        for custom in &self.custom_words {
            consider(word, custom, 30.0 + exact_case_bonus(word, custom));
        }
        for (w, &cnt) in self.words.iter().filter(|(_, c)| **c >= MIN_CONFIDENCE) {
            let score = (cnt.min(200) as f64) * 1.2 + exact_case_bonus(word, w) + 6.0;
            consider(word, w, score);
        }
        if vietnamese {
            // `công` -> ` việc`: offer the most common compound of a fully accented syllable.
            if !word.is_ascii()
                && let Some(first) = continuations(word).first()
            {
                consider(word, &format!("{word} {first}"), 9.0);
            }
        } else if word.len() >= 4 {
            for &term in EN_TECH_TERMS {
                consider(word, term, 9.0 + exact_case_bonus(word, term));
            }
            if word.bytes().all(|b| b.is_ascii_alphabetic()) && !is_known_english_word(word) {
                let candidates = english_dict_lookup(word, MAX_ENGLISH_CANDIDATES);
                for (idx, cand) in candidates.into_iter().enumerate() {
                    let len_penalty = (cand.len().saturating_sub(word.len()) as f64) * 0.05;
                    let score =
                        7.0 - (idx as f64) * 0.02 - len_penalty + exact_case_bonus(word, cand);
                    consider(word, cand, score);
                }
            }
        }

        best_sug
    }

    fn learned_next(&self, prev: &str) -> impl Iterator<Item = &WordCount> {
        self.bigrams
            .get(&fold_vi(prev))
            .into_iter()
            .flatten()
            .filter(|item| item.count >= MIN_CONFIDENCE)
    }

    fn upsert_word(&mut self, word: &str) {
        let lower = word.to_lowercase();
        let existing = self
            .words
            .keys()
            .find(|k| k.to_lowercase() == lower)
            .cloned();
        match existing {
            None => {
                self.words.insert(word.to_string(), 1);
            }
            Some(key) => {
                let next_count = self
                    .words
                    .get(&key)
                    .copied()
                    .unwrap_or(1)
                    .saturating_add(1)
                    .min(10_000);
                if key == lower && word != lower && diacritic_count(word) > 0 {
                    self.words.remove(&key);
                    self.words.insert(word.to_string(), next_count);
                } else {
                    self.words.insert(key, next_count);
                }
            }
        }
    }

    fn upsert_bigram(&mut self, prev_word: &str, next_word: &str, now_ms: u64) {
        let prev_fold = fold_vi(prev_word);
        let p_len = prev_fold.chars().count();
        let n_len = next_word.chars().count();
        if !(2..=40).contains(&p_len) || is_all_digits(&prev_fold) {
            return;
        }
        if !(2..=48).contains(&n_len) || is_all_digits(next_word) {
            return;
        }
        let list = self.bigrams.entry(prev_fold).or_default();
        let next_fold = fold_vi(next_word);
        if let Some(hit) = list
            .iter_mut()
            .find(|item| fold_vi(&item.word) == next_fold)
        {
            if diacritic_count(next_word) > diacritic_count(&hit.word) {
                hit.word = next_word.to_string();
            }
            hit.count = hit.count.saturating_add(1).min(10_000);
            hit.last_used_ms = now_ms;
        } else {
            list.push(WordCount {
                word: next_word.to_string(),
                count: 1,
                last_used_ms: now_ms,
            });
        }
        list.sort_by(|a, b| {
            let sa = (a.count as f64) * recency_decay(a.last_used_ms, now_ms);
            let sb = (b.count as f64) * recency_decay(b.last_used_ms, now_ms);
            sb.partial_cmp(&sa).unwrap_or(std::cmp::Ordering::Equal)
        });
        list.truncate(MAX_BIGRAM_VALUES);
    }

    fn sanitize(&mut self) {
        let now_ms = self.last_updated_ms;
        self.custom_words
            .retain(|w| !w.trim().is_empty() && !is_sensitive_text(w));
        self.custom_words.truncate(MAX_CUSTOM_WORDS);
        self.phrases
            .retain(|p| p.text.chars().count() >= 6 && !is_sensitive_text(&p.text));
        self.words
            .retain(|k, _| k.chars().count() >= 3 && !is_sensitive_text(k));
        self.bigrams.retain(|k, v| {
            if k.chars().count() < 2 || is_sensitive_text(k) {
                return false;
            }
            v.retain(|item| item.word.chars().count() >= 2 && !is_sensitive_text(&item.word));
            v.truncate(MAX_BIGRAM_VALUES);
            !v.is_empty()
        });
        self.prune(now_ms);
    }

    fn prune(&mut self, now_ms: u64) {
        self.phrases.sort_by(|a, b| {
            let sa = (a.count as f64) * recency_decay(a.last_used_ms, now_ms);
            let sb = (b.count as f64) * recency_decay(b.last_used_ms, now_ms);
            sb.partial_cmp(&sa).unwrap_or(std::cmp::Ordering::Equal)
        });
        self.phrases.truncate(MAX_PHRASES);

        if self.words.len() > MAX_WORDS {
            let mut entries: Vec<(String, u32)> = self.words.clone().into_iter().collect();
            entries.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            entries.truncate(MAX_WORDS);
            self.words = entries.into_iter().collect();
        }

        if self.bigrams.len() > MAX_BIGRAM_KEYS {
            let mut entries: Vec<(String, Vec<WordCount>, u32)> = self
                .bigrams
                .clone()
                .into_iter()
                .map(|(k, v)| {
                    let rank: u32 = v.iter().map(|i| i.count).sum();
                    (k, v, rank)
                })
                .collect();
            entries.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
            entries.truncate(MAX_BIGRAM_KEYS);
            self.bigrams = entries.into_iter().map(|(k, v, _)| (k, v)).collect();
        }
    }
}
