//! Lightweight offline English grammar and spelling checker for zGo.
//!
//! Designed as a zero-dependency, offline-first module (~0 extra binary bloat)
//! inspired by open-source local grammar checkers. Provides both conservative
//! single-word autocorrect while typing and full-text issue reporting for the UI.

use serde::{Deserialize, Serialize};

use crate::config::GrammarEngineMode;
use crate::lexicon::{english_dict_lookup, is_known_english_word};

/// Category of an English writing issue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GrammarCategory {
    Spelling,
    Grammar,
    Repetition,
    Capitalization,
}

/// A single detected issue with UTF-8 byte offsets into the source text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrammarIssue {
    pub start: usize,
    pub end: usize,
    pub original: String,
    pub suggestion: String,
    pub category: GrammarCategory,
    pub message: String,
}

/// Result of analyzing a piece of English text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrammarReport {
    pub issues: Vec<GrammarIssue>,
    pub corrected_text: String,
}

/// Curated high-frequency misspellings and missing-apostrophe contractions (all lowercase keys).
const COMMON_TYPOS: &[(&str, &str)] = &[
    ("accomodate", "accommodate"),
    ("achive", "achieve"),
    ("adress", "address"),
    ("adn", "and"),
    ("alot", "a lot"),
    ("alwasy", "always"),
    ("appliaction", "application"),
    ("architecure", "architecture"),
    ("arent", "aren't"),
    ("arguement", "argument"),
    ("becuase", "because"),
    ("befor", "before"),
    ("begining", "beginning"),
    ("beleive", "believe"),
    ("betwen", "between"),
    ("bussiness", "business"),
    ("calender", "calendar"),
    ("cant", "can't"),
    ("changable", "changeable"),
    ("clinet", "client"),
    ("collegue", "colleague"),
    ("commitee", "committee"),
    ("compatability", "compatibility"),
    ("compuer", "computer"),
    ("comunication", "communication"),
    ("configuraton", "configuration"),
    ("concious", "conscious"),
    ("coudl", "could"),
    ("couldnt", "couldn't"),
    ("currenlty", "currently"),
    ("decison", "decision"),
    ("definately", "definitely"),
    ("defintion", "definition"),
    ("dependancy", "dependency"),
    ("developement", "development"),
    ("didnt", "didn't"),
    ("differnt", "different"),
    ("docuemnt", "document"),
    ("documnet", "document"),
    ("doesnt", "doesn't"),
    ("dont", "don't"),
    ("efficent", "efficient"),
    ("enviroment", "environment"),
    ("excutable", "executable"),
    ("existance", "existence"),
    ("exmaple", "example"),
    ("experiance", "experience"),
    ("explian", "explain"),
    ("feeback", "feedback"),
    ("fomr", "from"),
    ("foriegn", "foreign"),
    ("freind", "friend"),
    ("fucntion", "function"),
    ("funtion", "function"),
    ("goverment", "government"),
    ("grammer", "grammar"),
    ("guarentee", "guarantee"),
    ("hadnt", "hadn't"),
    ("happend", "happened"),
    ("hasnt", "hasn't"),
    ("hav", "have"),
    ("havent", "haven't"),
    ("higth", "height"),
    ("hte", "the"),
    ("im", "I'm"),
    ("immediatly", "immediately"),
    ("implemenation", "implementation"),
    ("importnat", "important"),
    ("independant", "independent"),
    ("infromation", "information"),
    ("intresting", "interesting"),
    ("isnt", "isn't"),
    ("knowlege", "knowledge"),
    ("kyeboard", "keyboard"),
    ("langauge", "language"),
    ("lenght", "length"),
    ("maintainance", "maintenance"),
    ("managment", "management"),
    ("meesage", "message"),
    ("messsage", "message"),
    ("millenium", "millennium"),
    ("mispell", "misspell"),
    ("moduel", "module"),
    ("neccessary", "necessary"),
    ("necesary", "necessary"),
    ("noticable", "noticeable"),
    ("occassion", "occasion"),
    ("occured", "occurred"),
    ("optimizaton", "optimization"),
    ("origional", "original"),
    ("paramter", "parameter"),
    ("performace", "performance"),
    ("perfromance", "performance"),
    ("persistant", "persistent"),
    ("plase", "please"),
    ("plesae", "please"),
    ("posession", "possession"),
    ("posible", "possible"),
    ("prefered", "preferred"),
    ("proccess", "process"),
    ("progam", "program"),
    ("projcet", "project"),
    ("publically", "publicly"),
    ("quesiton", "question"),
    ("realy", "really"),
    ("recieve", "receive"),
    ("recived", "received"),
    ("recomend", "recommend"),
    ("refered", "referred"),
    ("relevent", "relevant"),
    ("rember", "remember"),
    ("repostiory", "repository"),
    ("reqeust", "request"),
    ("responce", "response"),
    ("resposne", "response"),
    ("retunr", "return"),
    ("scedule", "schedule"),
    ("seach", "search"),
    ("sentance", "sentence"),
    ("seperate", "separate"),
    ("serach", "search"),
    ("servcie", "service"),
    ("shoudl", "should"),
    ("shouldnt", "shouldn't"),
    ("similiar", "similar"),
    ("softare", "software"),
    ("specfic", "specific"),
    ("statment", "statement"),
    ("studnet", "student"),
    ("succesful", "successful"),
    ("suprise", "surprise"),
    ("systme", "system"),
    ("taht", "that"),
    ("teh", "the"),
    ("thansk", "thanks"),
    ("thats", "that's"),
    ("theyre", "they're"),
    ("thier", "their"),
    ("thsi", "this"),
    ("tommorow", "tomorrow"),
    ("tounge", "tongue"),
    ("tpye", "type"),
    ("tranlation", "translation"),
    ("tranlsate", "translate"),
    ("truely", "truly"),
    ("udpate", "update"),
    ("untill", "until"),
    ("usally", "usually"),
    ("valdiate", "validate"),
    ("verison", "version"),
    ("vietnamse", "Vietnamese"),
    ("waht", "what"),
    ("wasnt", "wasn't"),
    ("werent", "weren't"),
    ("whats", "what's"),
    ("whos", "who's"),
    ("wich", "which"),
    ("widht", "width"),
    ("wierd", "weird"),
    ("wiht", "with"),
    ("wont", "won't"),
    ("woudl", "would"),
    ("wouldnt", "wouldn't"),
    ("writting", "writing"),
    ("wrok", "work"),
    ("youre", "you're"),
    ("youur", "your"),
    ("yuo", "you"),
    ("yuor", "your"),
];

const SILENT_H_WORDS: &[&str] = &[
    "hour", "hours", "hourly", "honest", "honesty", "honor", "honour", "heir", "heirs", "herb",
];

const CONSONANT_U_PREFIXES: &[&str] = &[
    "uni", "use", "usu", "eur", "one", "once", "utop", "util", "ukrain",
];

fn lookup_typo(lower: &str) -> Option<&'static str> {
    COMMON_TYPOS
        .iter()
        .find(|(k, _)| *k == lower)
        .map(|(_, v)| *v)
}

/// Applies the capitalization shape of `original` onto `replacement`.
fn match_case(original: &str, replacement: &str) -> String {
    if replacement.starts_with("I'") || replacement == "Vietnamese" {
        return replacement.to_string();
    }
    if original.len() > 1 && original.chars().all(|c| !c.is_ascii_lowercase()) {
        return replacement.to_ascii_uppercase();
    }
    if original
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_uppercase())
    {
        let mut chars = replacement.chars();
        if let Some(first) = chars.next() {
            let mut out = String::with_capacity(replacement.len());
            out.extend(first.to_uppercase());
            out.push_str(chars.as_str());
            return out;
        }
    }
    replacement.to_string()
}

/// Returns a conservative live autocorrect replacement for a single word just typed in English mode.
///
/// Only fixes exact curated typos/contractions so code identifiers, abbreviations, and names are
/// never mangled mid-typing.
pub fn autocorrect_english_word(word: &str) -> Option<String> {
    if word.len() < 2 || word.len() > 32 {
        return None;
    }
    if !word.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    // Preserve ALL-CAPS acronyms (e.g. "ADN", "HTE", "WOK").
    if word.len() >= 2 && word.bytes().all(|b| b.is_ascii_uppercase()) {
        return None;
    }
    let lower = word.to_ascii_lowercase();
    let replacement = lookup_typo(&lower)?;
    let shaped = match_case(word, replacement);
    if shaped == word { None } else { Some(shaped) }
}

fn expects_an(next_word: &str) -> Option<bool> {
    let lower = next_word.to_ascii_lowercase();
    let first = lower.chars().next()?;
    if !first.is_ascii_alphabetic() {
        return None;
    }
    // Skip uppercase acronyms like "API", "SQL", "URL".
    if next_word.len() >= 2 && next_word.bytes().all(|b| b.is_ascii_uppercase()) {
        return None;
    }
    if SILENT_H_WORDS.contains(&lower.as_str()) {
        return Some(true);
    }
    if CONSONANT_U_PREFIXES.iter().any(|p| lower.starts_with(p)) {
        return Some(false);
    }
    Some(matches!(first, 'a' | 'e' | 'i' | 'o' | 'u'))
}

fn damerau_levenshtein_is_1(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    let al = ab.len();
    let bl = bb.len();
    if al.abs_diff(bl) > 1 {
        return false;
    }
    if al == bl {
        let mut diffs = Vec::with_capacity(2);
        for i in 0..al {
            if ab[i] != bb[i] {
                diffs.push(i);
                if diffs.len() > 2 {
                    return false;
                }
            }
        }
        return diffs.len() == 1
            || (diffs.len() == 2
                && diffs[1] == diffs[0] + 1
                && ab[diffs[0]] == bb[diffs[1]]
                && ab[diffs[1]] == bb[diffs[0]]);
    }
    let (shorter, longer) = if al < bl { (ab, bb) } else { (bb, ab) };
    let mut i = 0;
    let mut j = 0;
    let mut skipped = false;
    while i < shorter.len() && j < longer.len() {
        if shorter[i] == longer[j] {
            i += 1;
            j += 1;
        } else if !skipped {
            skipped = true;
            j += 1;
        } else {
            return false;
        }
    }
    true
}

fn suggest_edit_distance_1(lower: &str) -> Option<String> {
    if lower.len() < 4 || is_known_english_word(lower) {
        return None;
    }
    // Check prefix candidates sharing first 2 letters for O(log N) speed.
    let prefix = &lower[..2];
    let candidates = english_dict_lookup(prefix, 64);
    candidates
        .into_iter()
        .find(|cand| damerau_levenshtein_is_1(lower, cand))
        .map(String::from)
}

#[derive(Debug, Clone)]
struct WordToken<'a> {
    start: usize,
    end: usize,
    text: &'a str,
    lower: String,
    after_sentence_end: bool,
}

fn tokenize_words(text: &str) -> Vec<WordToken<'_>> {
    let mut tokens = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0usize;
    let mut at_sentence_start = true;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_alphabetic() || b == b'\'' {
            let start = i;
            i += 1;
            while i < bytes.len() && (bytes[i].is_ascii_alphabetic() || bytes[i] == b'\'') {
                i += 1;
            }
            // Skip tokens attached to URLs/paths/identifiers.
            let prev_ok = start == 0
                || !matches!(
                    bytes[start - 1],
                    b'_' | b'/' | b'\\' | b'@' | b':' | b'.' | b'-'
                );
            let next_ok =
                i == bytes.len() || !matches!(bytes[i], b'_' | b'/' | b'\\' | b'@' | b':');
            let slice = &text[start..i];
            if prev_ok && next_ok && slice.bytes().any(|c| c.is_ascii_alphabetic()) {
                tokens.push(WordToken {
                    start,
                    end: i,
                    text: slice,
                    lower: slice.to_ascii_lowercase(),
                    after_sentence_end: at_sentence_start,
                });
            }
            at_sentence_start = false;
        } else {
            if matches!(b, b'.' | b'!' | b'?' | b'\n') {
                at_sentence_start = true;
            }
            i += 1;
        }
    }
    tokens
}

fn has_separator_only(text: &str, from: usize, to: usize) -> bool {
    text[from..to]
        .bytes()
        .all(|b| b == b' ' || b == b'\t' || b == b'\r')
}

/// Checks English text offline for spelling, repetition, capitalization, and common grammar issues.
pub fn check_english_text(text: &str) -> GrammarReport {
    let tokens = tokenize_words(text);
    let mut issues: Vec<GrammarIssue> = Vec::new();
    let mut skip_token_indices = vec![false; tokens.len()];

    for idx in 0..tokens.len() {
        if skip_token_indices[idx] {
            continue;
        }
        let tok = &tokens[idx];

        // 1. Duplicate consecutive words ("the the").
        if idx > 0
            && has_separator_only(text, tokens[idx - 1].end, tok.start)
            && tokens[idx - 1].lower == tok.lower
            && !tok.lower.is_empty()
        {
            issues.push(GrammarIssue {
                start: tokens[idx - 1].start,
                end: tok.end,
                original: text[tokens[idx - 1].start..tok.end].to_string(),
                suggestion: tokens[idx - 1].text.to_string(),
                category: GrammarCategory::Repetition,
                message: format!("Lặp từ \"{}\"", tok.text),
            });
            continue;
        }

        // 2. Two-word grammar rules ("could of" -> "could have", "a apple" -> "an apple", S-V).
        if idx + 1 < tokens.len() && has_separator_only(text, tok.end, tokens[idx + 1].start) {
            let next = &tokens[idx + 1];

            if matches!(tok.lower.as_str(), "could" | "should" | "would" | "must")
                && next.lower == "of"
            {
                issues.push(GrammarIssue {
                    start: next.start,
                    end: next.end,
                    original: next.text.to_string(),
                    suggestion: match_case(next.text, "have"),
                    category: GrammarCategory::Grammar,
                    message: format!("Dùng \"{} have\" thay vì \"{} of\"", tok.text, tok.text),
                });
                skip_token_indices[idx + 1] = true;
            } else if matches!(tok.lower.as_str(), "a" | "an")
                && let Some(need_an) = expects_an(next.text)
            {
                if tok.lower == "a" && need_an {
                    issues.push(GrammarIssue {
                        start: tok.start,
                        end: tok.end,
                        original: tok.text.to_string(),
                        suggestion: match_case(tok.text, "an"),
                        category: GrammarCategory::Grammar,
                        message: format!("Dùng \"an {}\" trước âm nguyên âm", next.text),
                    });
                    continue;
                }
                if tok.lower == "an" && !need_an {
                    issues.push(GrammarIssue {
                        start: tok.start,
                        end: tok.end,
                        original: tok.text.to_string(),
                        suggestion: match_case(tok.text, "a"),
                        category: GrammarCategory::Grammar,
                        message: format!("Dùng \"a {}\" trước âm phụ âm", next.text),
                    });
                    continue;
                }
            } else if matches!(tok.lower.as_str(), "he" | "she" | "it") {
                let fix = match next.lower.as_str() {
                    "are" => Some("is"),
                    "were" => Some("was"),
                    "have" => Some("has"),
                    "do" => Some("does"),
                    "dont" | "don't" => Some("doesn't"),
                    _ => None,
                };
                if let Some(sug) = fix {
                    issues.push(GrammarIssue {
                        start: next.start,
                        end: next.end,
                        original: next.text.to_string(),
                        suggestion: match_case(next.text, sug),
                        category: GrammarCategory::Grammar,
                        message: format!("Chủ ngữ \"{}\" đi với \"{}\"", tok.text, sug),
                    });
                    skip_token_indices[idx + 1] = true;
                }
            } else if matches!(tok.lower.as_str(), "they" | "we" | "you") {
                let fix = match next.lower.as_str() {
                    "is" => Some("are"),
                    "was" => Some("were"),
                    "has" => Some("have"),
                    "does" => Some("do"),
                    _ => None,
                };
                if let Some(sug) = fix {
                    issues.push(GrammarIssue {
                        start: next.start,
                        end: next.end,
                        original: next.text.to_string(),
                        suggestion: match_case(next.text, sug),
                        category: GrammarCategory::Grammar,
                        message: format!("Chủ ngữ \"{}\" đi với \"{}\"", tok.text, sug),
                    });
                    skip_token_indices[idx + 1] = true;
                }
            } else if tok.lower == "i" && matches!(next.lower.as_str(), "is" | "are") {
                issues.push(GrammarIssue {
                    start: next.start,
                    end: next.end,
                    original: next.text.to_string(),
                    suggestion: "am".to_string(),
                    category: GrammarCategory::Grammar,
                    message: "Chủ ngữ \"I\" đi với \"am\"".to_string(),
                });
                skip_token_indices[idx + 1] = true;
            }
        }

        // 3. Curated spelling / contraction check.
        if let Some(fixed) = lookup_typo(&tok.lower) {
            let mut sug = match_case(tok.text, fixed);
            if tok.after_sentence_end && sug.chars().next().is_some_and(|c| c.is_ascii_lowercase())
            {
                let mut chars = sug.chars();
                if let Some(first) = chars.next() {
                    let mut cap = String::with_capacity(sug.len());
                    cap.extend(first.to_uppercase());
                    cap.push_str(chars.as_str());
                    sug = cap;
                }
            }
            if sug != tok.text {
                issues.push(GrammarIssue {
                    start: tok.start,
                    end: tok.end,
                    original: tok.text.to_string(),
                    suggestion: sug,
                    category: GrammarCategory::Spelling,
                    message: format!("Chính tả: gợi ý \"{}\"", fixed),
                });
                continue;
            }
        }

        // 4. Standalone lowercase pronoun "i".
        if tok.text == "i" {
            issues.push(GrammarIssue {
                start: tok.start,
                end: tok.end,
                original: "i".to_string(),
                suggestion: "I".to_string(),
                category: GrammarCategory::Capitalization,
                message: "Viết hoa đại từ \"I\"".to_string(),
            });
            continue;
        }

        // 5. Sentence-initial capitalization (skip short acronyms or mixed-case code names).
        if tok.after_sentence_end
            && tok.text.bytes().all(|b| b.is_ascii_lowercase())
            && tok.text.len() >= 2
        {
            let mut chars = tok.text.chars();
            if let Some(first) = chars.next() {
                let mut cap = String::with_capacity(tok.text.len());
                cap.extend(first.to_uppercase());
                cap.push_str(chars.as_str());
                issues.push(GrammarIssue {
                    start: tok.start,
                    end: tok.end,
                    original: tok.text.to_string(),
                    suggestion: cap,
                    category: GrammarCategory::Capitalization,
                    message: "Viết hoa chữ cái đầu câu".to_string(),
                });
                continue;
            }
        }

        // 6. Lightweight edit-distance-1 suggestion for unknown lowercase words.
        if tok.text.bytes().all(|b| b.is_ascii_lowercase())
            && let Some(sug) = suggest_edit_distance_1(&tok.lower)
        {
            issues.push(GrammarIssue {
                start: tok.start,
                end: tok.end,
                original: tok.text.to_string(),
                suggestion: sug.clone(),
                category: GrammarCategory::Spelling,
                message: format!("Từ có thể sai chính tả: gợi ý \"{sug}\""),
            });
        }
    }

    // Apply non-overlapping fixes from left to right.
    issues.sort_by_key(|i| (i.start, i.end));
    let mut corrected = String::with_capacity(text.len());
    let mut cursor = 0usize;
    let mut filtered = Vec::with_capacity(issues.len());
    for issue in issues {
        if issue.start < cursor || issue.end > text.len() {
            continue;
        }
        corrected.push_str(&text[cursor..issue.start]);
        corrected.push_str(&issue.suggestion);
        cursor = issue.end;
        filtered.push(issue);
    }
    corrected.push_str(&text[cursor..]);

    GrammarReport {
        issues: filtered,
        corrected_text: corrected,
    }
}

#[cfg(feature = "harper")]
fn check_english_with_harper(text: &str) -> GrammarReport {
    use std::cell::RefCell;
    use std::sync::Arc;

    use harper_core::linting::{LintGroup, LintKind, Linter, Suggestion};
    use harper_core::parsers::PlainEnglish;
    use harper_core::spell::FstDictionary;
    use harper_core::{Dialect, Document};

    thread_local! {
        static HARPER_LINTER: RefCell<Option<(Arc<FstDictionary>, LintGroup)>> = const { RefCell::new(None) };
    }

    if text.trim().is_empty() {
        return GrammarReport {
            issues: Vec::new(),
            corrected_text: text.to_string(),
        };
    }

    let char_to_byte: Vec<usize> = text
        .char_indices()
        .map(|(idx, _)| idx)
        .chain(std::iter::once(text.len()))
        .collect();
    let max_char = char_to_byte.len().saturating_sub(1);

    let mut issues: Vec<GrammarIssue> = Vec::new();
    HARPER_LINTER.with(|cell| {
        let mut slot = cell.borrow_mut();
        let (dict, linter) = slot.get_or_insert_with(|| {
            let d = FstDictionary::curated();
            let l = LintGroup::new_curated(Arc::clone(&d), Dialect::American);
            (d, l)
        });

        let parser = PlainEnglish;
        let doc = Document::new(text, &parser, dict.as_ref());
        let mut lints = linter.lint(&doc);
        lints.sort_by_key(|l| (l.span.start, l.span.end));

        for lint in lints {
            if lint.span.start > max_char
                || lint.span.end > max_char
                || lint.span.start > lint.span.end
            {
                continue;
            }
            let Some(first_sug) = lint.suggestions.first() else {
                continue;
            };
            let byte_start = char_to_byte[lint.span.start];
            let byte_end = char_to_byte[lint.span.end];
            let original = text[byte_start..byte_end].to_string();
            let suggestion = match first_sug {
                Suggestion::ReplaceWith(chars) => chars.iter().collect::<String>(),
                Suggestion::Remove => String::new(),
                Suggestion::InsertAfter(chars) => {
                    let mut out = original.clone();
                    out.extend(chars.iter());
                    out
                }
            };
            if suggestion == original {
                continue;
            }
            let category = match lint.lint_kind {
                LintKind::Spelling | LintKind::Typo => GrammarCategory::Spelling,
                LintKind::Repetition => GrammarCategory::Repetition,
                LintKind::Capitalization => GrammarCategory::Capitalization,
                _ => GrammarCategory::Grammar,
            };
            issues.push(GrammarIssue {
                start: byte_start,
                end: byte_end,
                original,
                suggestion,
                category,
                message: lint.message.clone(),
            });
        }
    });

    issues.sort_by_key(|i| (i.start, i.end));
    let mut corrected = String::with_capacity(text.len());
    let mut cursor = 0usize;
    let mut filtered = Vec::with_capacity(issues.len());
    for issue in issues {
        if issue.start < cursor || issue.end > text.len() {
            continue;
        }
        corrected.push_str(&text[cursor..issue.start]);
        corrected.push_str(&issue.suggestion);
        cursor = issue.end;
        filtered.push(issue);
    }
    corrected.push_str(&text[cursor..]);

    GrammarReport {
        issues: filtered,
        corrected_text: corrected,
    }
}

/// Checks English text using either the zero-dependency `Basic` checker or `harper-core`.
pub fn check_english_text_with_mode(text: &str, mode: GrammarEngineMode) -> GrammarReport {
    match mode {
        GrammarEngineMode::Basic => check_english_text(text),
        GrammarEngineMode::Harper => {
            #[cfg(feature = "harper")]
            {
                check_english_with_harper(text)
            }
            #[cfg(not(feature = "harper"))]
            {
                check_english_text(text)
            }
        }
    }
}
