//! Content classification and sensitive-secret detection for captured clipboard items.

use std::sync::OnceLock;

use regex::Regex;

use crate::model::ClipKind;

/// Classifies plain clipboard text into `Link`, `Code`, or `Text`.
pub fn classify_text(text: &str) -> ClipKind {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return ClipKind::Text;
    }

    // Single-line URL check.
    if !trimmed.contains('\n')
        && !trimmed.contains(' ')
        && (trimmed.starts_with("http://")
            || trimmed.starts_with("https://")
            || trimmed.starts_with("www."))
        && trimmed.len() >= 10
    {
        return ClipKind::Link;
    }

    // Lightweight code heuristic (zero allocations).
    let lower = trimmed.to_ascii_lowercase();
    let code_markers = [
        "fn ",
        "pub fn ",
        "def ",
        "class ",
        "function ",
        "const ",
        "let ",
        "import ",
        "from ",
        "#include",
        "select ",
        "insert into ",
        "update ",
        "delete from ",
        "package ",
        "func ",
        "struct ",
        "impl ",
        "export default",
        "module.exports",
        "#!/",
        "<?php",
    ];
    let has_marker = code_markers.iter().any(|m| lower.starts_with(m))
        || lower.contains("\nfn ")
        || lower.contains("\ndef ")
        || lower.contains("\nimport ")
        || lower.contains("\nconst ")
        || lower.contains("=> {")
        || lower.contains(") {")
        || lower.contains("::");
    let brace_score = trimmed
        .chars()
        .filter(|&c| matches!(c, '{' | '}' | ';' | '<' | '>'))
        .count();
    let lines = trimmed.lines().count();
    let indented_lines = trimmed
        .lines()
        .filter(|l| l.starts_with("  ") || l.starts_with('\t'))
        .count();

    if (has_marker && (brace_score >= 1 || lines >= 2 || trimmed.contains('(')))
        || (lines >= 3 && indented_lines >= 2 && brace_score >= 2)
    {
        return ClipKind::Code;
    }

    ClipKind::Text
}

fn secret_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(concat!(
            r"(?i)(",
            r"sk-[a-z0-9_\-]{16,}|",
            r"gh[pousr]_[a-z0-9]{20,}|",
            r"github_pat_[a-z0-9_]{22,}|",
            r"akia[0-9a-z]{16}|",
            r"xox[baprs]-[a-z0-9\-]{16,}|",
            r"bearer\s+[a-z0-9\-_\.=]{20,}|",
            r"eyj[a-z0-9_\-]{10,}\.[a-z0-9_\-]{10,}\.[a-z0-9_\-]{10,}|",
            r"-----begin\s+(?:rsa\s+|ec\s+|openssh\s+)?private\s+key-----|",
            r"(?:postgres|mysql|mongodb|redis)(?:\+\w+)?://[^:\s]+:[^@\s]+@",
            r")",
        ))
        .expect("valid secret detection regex")
    })
}

/// Returns `true` when `text` looks like an API key, token, private key, password, or secret URL.
pub fn is_sensitive_clip(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }
    if secret_regex().is_match(trimmed) {
        return true;
    }
    if zgo_core::is_sensitive_text(trimmed) {
        return true;
    }
    // Single contiguous long hex/base64-like secret token without spaces.
    if !trimmed.contains(char::is_whitespace) && trimmed.len() >= 36 && trimmed.len() <= 256 {
        let is_hex = trimmed.bytes().all(|b| b.is_ascii_hexdigit());
        if is_hex {
            return true;
        }
        let has_upper = trimmed.bytes().any(|b| b.is_ascii_uppercase());
        let has_lower = trimmed.bytes().any(|b| b.is_ascii_lowercase());
        let has_digit = trimmed.bytes().any(|b| b.is_ascii_digit());
        let all_tok = trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'+' | b'/' | b'='));
        if all_tok && has_upper && has_lower && has_digit && !trimmed.contains('/') {
            return true;
        }
    }
    false
}

/// Builds a concise single-line preview (max `max_chars` Unicode scalars).
pub fn make_preview(text: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut prev_ws = true;
    let mut count = 0usize;
    for ch in text.chars() {
        if ch.is_whitespace() {
            if !prev_ws {
                out.push(' ');
                count += 1;
                prev_ws = true;
            }
        } else {
            out.push(ch);
            count += 1;
            prev_ws = false;
        }
        if count >= max_chars {
            out.push('…');
            break;
        }
    }
    out.trim().to_string()
}

/// Returns a redacted preview keeping only the last 4 visible characters.
pub fn mask_preview(text: &str) -> String {
    let trimmed = text.trim();
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 4 {
        return "••••••".to_string();
    }
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("••••••••{tail}")
}
