//! Search query parser supporting AND/OR, negation, phrases, globs, and metadata filters.
//!
//! Adapted from the MIT-licensed `anything` desktop search query language (`prash-p/anything`):
//! - `budget 2024` (both words)
//! - `"annual report"` (exact phrase)
//! - `invoice | receipt` (either)
//! - `report -draft` / `!draft` / `NOT draft` (exclude)
//! - `*.pdf` / `rep?rt*` (wildcard)
//! - `ext:pdf;docx`, `type:doc;pdf;code;image;audio;video;folder`
//! - `size:>10mb`, `size:1kb..1mb`, `size:empty`
//! - `modified:today`, `modified:7d`, `modified:30d`
//! - `folder:` / `file:` / `in:folder` / `name:` / `path:` / `content:`

use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::filetypes::FileCategory;
use crate::text::fold_search;

/// Which side of the index unqualified terms search against.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchMode {
    #[default]
    All,
    Names,
    Contents,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scope {
    Any,
    Name,
    Path,
    Content,
    Folder,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AtomKind {
    Text {
        text: String,
        scope: Scope,
        quoted: bool,
    },
    Glob {
        pattern: String,
        scope: Scope,
    },
    Ext(Vec<String>),
    Type(Vec<FileCategory>),
    Size {
        min: Option<u64>,
        max: Option<u64>,
    },
    ModifiedAfter(i64),
    IsDir(bool),
    InFolder(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Atom {
    pub negated: bool,
    pub kind: AtomKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Group {
    pub alts: Vec<Atom>,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ParsedQuery {
    pub groups: Vec<Group>,
    pub raw_terms: Vec<String>,
}

impl ParsedQuery {
    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }
}

fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn parse_size_value(raw: &str) -> Option<u64> {
    let s = raw.trim().to_ascii_lowercase();
    if s.is_empty() {
        return None;
    }
    if s == "empty" || s == "0" {
        return Some(0);
    }
    let num_end = s
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(s.len());
    let num: f64 = s[..num_end].parse().ok()?;
    let unit = s[num_end..].trim();
    let mult: f64 = match unit {
        "" | "b" => 1.0,
        "k" | "kb" => 1024.0,
        "m" | "mb" => 1024.0 * 1024.0,
        "g" | "gb" => 1024.0 * 1024.0 * 1024.0,
        "t" | "tb" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    Some((num * mult).max(0.0) as u64)
}

fn parse_size_filter(val: &str) -> Option<AtomKind> {
    let s = val.trim().to_ascii_lowercase();
    if s == "empty" {
        return Some(AtomKind::Size {
            min: Some(0),
            max: Some(0),
        });
    }
    if let Some((a, b)) = s.split_once("..") {
        let min = if a.is_empty() {
            None
        } else {
            Some(parse_size_value(a)?)
        };
        let max = if b.is_empty() {
            None
        } else {
            Some(parse_size_value(b)?)
        };
        return Some(AtomKind::Size { min, max });
    }
    if let Some(rest) = s.strip_prefix(">=") {
        return Some(AtomKind::Size {
            min: Some(parse_size_value(rest)?),
            max: None,
        });
    }
    if let Some(rest) = s.strip_prefix('>') {
        return Some(AtomKind::Size {
            min: Some(parse_size_value(rest)?.saturating_add(1)),
            max: None,
        });
    }
    if let Some(rest) = s.strip_prefix("<=") {
        return Some(AtomKind::Size {
            min: None,
            max: Some(parse_size_value(rest)?),
        });
    }
    if let Some(rest) = s.strip_prefix('<') {
        return Some(AtomKind::Size {
            min: None,
            max: Some(parse_size_value(rest)?.saturating_sub(1)),
        });
    }
    let exact = parse_size_value(&s)?;
    Some(AtomKind::Size {
        min: Some(exact),
        max: Some(exact),
    })
}

fn parse_modified_filter(val: &str, now_secs: i64) -> Option<AtomKind> {
    let s = val.trim().to_ascii_lowercase();
    let secs = match s.as_str() {
        "today" | "1d" => 86_400,
        "yesterday" => 2 * 86_400,
        "week" | "7d" => 7 * 86_400,
        "month" | "30d" => 30 * 86_400,
        "year" | "365d" => 365 * 86_400,
        other => {
            if let Some(d) = other.strip_suffix('d') {
                d.parse::<i64>().ok()?.max(0) * 86_400
            } else {
                let h = other.strip_suffix('h')?;
                h.parse::<i64>().ok()?.max(0) * 3_600
            }
        }
    };
    Some(AtomKind::ModifiedAfter(now_secs.saturating_sub(secs)))
}

fn parse_atom(raw: &str, negated: bool, now_secs: i64) -> Option<Atom> {
    let tok = raw.trim();
    if tok.is_empty() {
        return None;
    }

    if let Some((prefix, val)) = tok.split_once(':') {
        let key = prefix.to_ascii_lowercase();
        let value = val.trim();
        match key.as_str() {
            "ext" => {
                let exts: Vec<String> = value
                    .split([';', ','])
                    .map(|e| e.trim().trim_start_matches('.').to_ascii_lowercase())
                    .filter(|e| !e.is_empty())
                    .collect();
                if !exts.is_empty() {
                    return Some(Atom {
                        negated,
                        kind: AtomKind::Ext(exts),
                    });
                }
            }
            "type" => {
                let cats: Vec<FileCategory> = value
                    .split([';', ','])
                    .filter_map(FileCategory::from_slug)
                    .collect();
                if !cats.is_empty() {
                    return Some(Atom {
                        negated,
                        kind: AtomKind::Type(cats),
                    });
                }
            }
            "size" => {
                if let Some(kind) = parse_size_filter(value) {
                    return Some(Atom { negated, kind });
                }
            }
            "modified" | "date" | "dm" => {
                if let Some(kind) = parse_modified_filter(value, now_secs) {
                    return Some(Atom { negated, kind });
                }
            }
            "folder" => {
                if value.is_empty() {
                    return Some(Atom {
                        negated,
                        kind: AtomKind::IsDir(true),
                    });
                }
                return Some(Atom {
                    negated,
                    kind: AtomKind::Text {
                        text: fold_search(value),
                        scope: Scope::Folder,
                        quoted: false,
                    },
                });
            }
            "file" => {
                if value.is_empty() {
                    return Some(Atom {
                        negated,
                        kind: AtomKind::IsDir(false),
                    });
                }
                return Some(Atom {
                    negated,
                    kind: AtomKind::Text {
                        text: fold_search(value),
                        scope: Scope::Name,
                        quoted: false,
                    },
                });
            }
            "in" => {
                if !value.is_empty() {
                    return Some(Atom {
                        negated,
                        kind: AtomKind::InFolder(fold_search(value)),
                    });
                }
            }
            "name" => {
                if !value.is_empty() {
                    let kind = if value.contains('*') || value.contains('?') {
                        AtomKind::Glob {
                            pattern: fold_search(value),
                            scope: Scope::Name,
                        }
                    } else {
                        AtomKind::Text {
                            text: fold_search(value),
                            scope: Scope::Name,
                            quoted: false,
                        }
                    };
                    return Some(Atom { negated, kind });
                }
            }
            "path" => {
                if !value.is_empty() {
                    return Some(Atom {
                        negated,
                        kind: AtomKind::Text {
                            text: fold_search(value),
                            scope: Scope::Path,
                            quoted: false,
                        },
                    });
                }
            }
            "content" | "body" | "text" if !value.is_empty() => {
                return Some(Atom {
                    negated,
                    kind: AtomKind::Text {
                        text: fold_search(value),
                        scope: Scope::Content,
                        quoted: false,
                    },
                });
            }
            _ => {}
        }
    }

    let scope = if tok.contains('/') || tok.contains('\\') {
        Scope::Path
    } else {
        Scope::Any
    };
    let folded = fold_search(tok);
    if folded.is_empty() {
        return None;
    }
    let kind = if folded.contains('*') || folded.contains('?') {
        AtomKind::Glob {
            pattern: folded,
            scope,
        }
    } else {
        AtomKind::Text {
            text: folded,
            scope,
            quoted: false,
        }
    };
    Some(Atom { negated, kind })
}

#[derive(Debug, Clone)]
enum RawTok {
    Word(String),
    Phrase(String),
    Or,
    Not,
}

fn tokenize(input: &str) -> Vec<RawTok> {
    let mut out = Vec::new();
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        if chars[i] == '|' {
            out.push(RawTok::Or);
            i += 1;
            continue;
        }
        if chars[i] == '"' {
            i += 1;
            let mut phrase = String::new();
            while i < chars.len() && chars[i] != '"' {
                phrase.push(chars[i]);
                i += 1;
            }
            if i < chars.len() {
                i += 1;
            }
            if !phrase.trim().is_empty() {
                out.push(RawTok::Phrase(phrase));
            }
            continue;
        }
        let mut word = String::new();
        while i < chars.len() && !chars[i].is_whitespace() && chars[i] != '|' {
            word.push(chars[i]);
            i += 1;
        }
        match word.as_str() {
            "OR" => out.push(RawTok::Or),
            "AND" => {}
            "NOT" => out.push(RawTok::Not),
            _ => out.push(RawTok::Word(word)),
        }
    }
    out
}

/// Parses a search query string into a conjunction of alternative groups.
pub fn parse_query(input: &str) -> ParsedQuery {
    parse_query_at(input, now_unix_secs())
}

/// Deterministic variant of [`parse_query`] taking an explicit Unix timestamp for `modified:`.
pub fn parse_query_at(input: &str, now_secs: i64) -> ParsedQuery {
    let tokens = tokenize(input);
    let mut groups: Vec<Group> = Vec::new();
    let mut raw_terms: Vec<String> = Vec::new();
    let mut pending_neg = false;
    let mut join_or = false;

    for tok in tokens {
        match tok {
            RawTok::Or => {
                join_or = true;
            }
            RawTok::Not => {
                pending_neg = true;
            }
            RawTok::Phrase(p) => {
                let folded = fold_search(p.trim());
                if !folded.is_empty() {
                    let atom = Atom {
                        negated: pending_neg,
                        kind: AtomKind::Text {
                            text: folded.clone(),
                            scope: Scope::Any,
                            quoted: true,
                        },
                    };
                    if !pending_neg {
                        raw_terms.push(folded);
                    }
                    if join_or && let Some(last) = groups.last_mut() {
                        last.alts.push(atom);
                    } else {
                        groups.push(Group { alts: vec![atom] });
                    }
                }
                pending_neg = false;
                join_or = false;
            }
            RawTok::Word(w) => {
                let (neg, body) = if let Some(rest) = w.strip_prefix('-').filter(|r| !r.is_empty())
                {
                    (true, rest)
                } else if let Some(rest) = w.strip_prefix('!').filter(|r| !r.is_empty()) {
                    (true, rest)
                } else {
                    (pending_neg, w.as_str())
                };
                if let Some(atom) = parse_atom(body, neg, now_secs) {
                    if !neg
                        && let AtomKind::Text { ref text, .. } = atom.kind
                        && text.chars().count() >= 2
                    {
                        raw_terms.push(text.clone());
                    }
                    if join_or && let Some(last) = groups.last_mut() {
                        last.alts.push(atom);
                    } else {
                        groups.push(Group { alts: vec![atom] });
                    }
                }
                pending_neg = false;
                join_or = false;
            }
        }
    }

    ParsedQuery { groups, raw_terms }
}

/// Simple `*` / `?` glob matcher operating on folded Unicode scalar values.
pub fn glob_matches(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star_pi: Option<usize> = None;
    let mut star_ti = 0usize;

    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_pi = Some(pi);
            star_ti = ti;
            pi += 1;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}
