//! Vietnamese encoding converter across all 5 code tables (`Unicode`, `UnicodeCompound`,
//! `Tcvn3`, `VniWindows`, `Cp1258`) and text case / mark stripping utilities.

use crate::data::{
    cp1258_combining_tone, unicode_combining_tone, TCVN3_VOWELS, UNICODE_TO_VOWEL_INFO,
    UNICODE_VOWELS, VNI_WINDOWS_VOWELS,
};
use crate::types::{CodeTable, VNTone};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Token {
    Vowel {
        slot: usize,
        tone: VNTone,
        upper: bool,
    },
    DStroke {
        upper: bool,
    },
    Plain(char),
}

fn tone_from_index(idx: u8) -> VNTone {
    match idx {
        1 => VNTone::Acute,
        2 => VNTone::Grave,
        3 => VNTone::HookAbove,
        4 => VNTone::Tilde,
        5 => VNTone::DotBelow,
        _ => VNTone::None,
    }
}

fn tone_from_combining(ch: char) -> Option<VNTone> {
    match ch {
        '\u{0301}' => Some(VNTone::Acute),
        '\u{0300}' => Some(VNTone::Grave),
        '\u{0309}' => Some(VNTone::HookAbove),
        '\u{0303}' => Some(VNTone::Tilde),
        '\u{0323}' => Some(VNTone::DotBelow),
        _ => None,
    }
}

fn tokenize(input: &str, from: CodeTable) -> Vec<Token> {
    match from {
        CodeTable::Unicode => {
            let mut tokens = Vec::with_capacity(input.chars().count());
            for ch in input.chars() {
                if ch == 'đ' {
                    tokens.push(Token::DStroke { upper: false });
                } else if ch == 'Đ' {
                    tokens.push(Token::DStroke { upper: true });
                } else if let Some(&(slot, tone, upper)) = UNICODE_TO_VOWEL_INFO.get(&ch) {
                    tokens.push(Token::Vowel {
                        slot: slot as usize,
                        tone: tone_from_index(tone),
                        upper,
                    });
                } else {
                    tokens.push(Token::Plain(ch));
                }
            }
            tokens
        }
        CodeTable::UnicodeCompound | CodeTable::Cp1258 => {
            let chars: Vec<char> = input.chars().collect();
            let mut tokens = Vec::with_capacity(chars.len());
            let mut i = 0;
            while i < chars.len() {
                let ch = chars[i];
                if ch == 'đ' {
                    tokens.push(Token::DStroke { upper: false });
                    i += 1;
                    continue;
                }
                if ch == 'Đ' {
                    tokens.push(Token::DStroke { upper: true });
                    i += 1;
                    continue;
                }
                if let Some(&(slot, base_tone, upper)) = UNICODE_TO_VOWEL_INFO.get(&ch) {
                    let mut tone = tone_from_index(base_tone);
                    if i + 1 < chars.len() {
                        if let Some(comb_tone) = tone_from_combining(chars[i + 1]) {
                            tone = comb_tone;
                            i += 1;
                        }
                    }
                    tokens.push(Token::Vowel {
                        slot: slot as usize,
                        tone,
                        upper,
                    });
                    i += 1;
                    continue;
                }
                tokens.push(Token::Plain(ch));
                i += 1;
            }
            tokens
        }
        CodeTable::Tcvn3 => {
            let mut tokens = Vec::with_capacity(input.chars().count());
            for ch in input.chars() {
                if ch == '\u{00AE}' {
                    tokens.push(Token::DStroke { upper: false });
                    continue;
                }
                if ch == '\u{00A7}' {
                    tokens.push(Token::DStroke { upper: true });
                    continue;
                }
                let mut found = None;
                for (slot, row) in TCVN3_VOWELS.iter().enumerate() {
                    for (t_idx, &(lo, hi)) in row.iter().enumerate() {
                        if lo.chars().count() == 1 && lo.starts_with(ch) && t_idx > 0 {
                            found = Some(Token::Vowel {
                                slot,
                                tone: tone_from_index(t_idx as u8),
                                upper: false,
                            });
                            break;
                        }
                        if t_idx == 0 {
                            if lo.starts_with(ch) {
                                found = Some(Token::Vowel {
                                    slot,
                                    tone: VNTone::None,
                                    upper: false,
                                });
                                break;
                            }
                            if hi.starts_with(ch) {
                                found = Some(Token::Vowel {
                                    slot,
                                    tone: VNTone::None,
                                    upper: true,
                                });
                                break;
                            }
                        }
                    }
                    if found.is_some() {
                        break;
                    }
                }
                tokens.push(found.unwrap_or(Token::Plain(ch)));
            }
            tokens
        }
        CodeTable::VniWindows => {
            let chars: Vec<char> = input.chars().collect();
            let mut tokens = Vec::with_capacity(chars.len());
            let mut i = 0;
            'outer: while i < chars.len() {
                let ch = chars[i];
                if ch == '\u{00F1}' {
                    tokens.push(Token::DStroke { upper: false });
                    i += 1;
                    continue;
                }
                if ch == '\u{00D1}' {
                    tokens.push(Token::DStroke { upper: true });
                    i += 1;
                    continue;
                }
                // Check 2-char sequences first (longest match)
                if i + 1 < chars.len() {
                    let mut pair_buf = [0u8; 8];
                    let s1 = ch.encode_utf8(&mut pair_buf[..4]).len();
                    let s2 = chars[i + 1].encode_utf8(&mut pair_buf[s1..]).len();
                    let pair = std::str::from_utf8(&pair_buf[..s1 + s2]).unwrap_or("");
                    for (slot, row) in VNI_WINDOWS_VOWELS.iter().enumerate() {
                        for (t_idx, &(lo, hi)) in row.iter().enumerate() {
                            if lo == pair {
                                tokens.push(Token::Vowel {
                                    slot,
                                    tone: tone_from_index(t_idx as u8),
                                    upper: false,
                                });
                                i += 2;
                                continue 'outer;
                            }
                            if hi == pair {
                                tokens.push(Token::Vowel {
                                    slot,
                                    tone: tone_from_index(t_idx as u8),
                                    upper: true,
                                });
                                i += 2;
                                continue 'outer;
                            }
                        }
                    }
                }
                // Check 1-char VNI sequences (`ô`='\u{00F4}', `ư`='\u{00F6}', plain ASCII vowels)
                let mut single_buf = [0u8; 4];
                let single = ch.encode_utf8(&mut single_buf);
                for (slot, row) in VNI_WINDOWS_VOWELS.iter().enumerate() {
                    let &(lo, hi) = &row[0];
                    if lo == single {
                        tokens.push(Token::Vowel {
                            slot,
                            tone: VNTone::None,
                            upper: false,
                        });
                        i += 1;
                        continue 'outer;
                    }
                    if hi == single {
                        tokens.push(Token::Vowel {
                            slot,
                            tone: VNTone::None,
                            upper: true,
                        });
                        i += 1;
                        continue 'outer;
                    }
                }
                tokens.push(Token::Plain(ch));
                i += 1;
            }
            tokens
        }
    }
}

fn encode_tokens(tokens: &[Token], to: CodeTable) -> String {
    let mut out = String::with_capacity(tokens.len() * 2);
    for &tok in tokens {
        match tok {
            Token::Plain(ch) => out.push(ch),
            Token::DStroke { upper } => match to {
                CodeTable::Unicode | CodeTable::UnicodeCompound | CodeTable::Cp1258 => {
                    out.push(if upper { 'Đ' } else { 'đ' });
                }
                CodeTable::Tcvn3 => out.push(if upper { '\u{00A7}' } else { '\u{00AE}' }),
                CodeTable::VniWindows => out.push(if upper { '\u{00D1}' } else { '\u{00F1}' }),
            },
            Token::Vowel { slot, tone, upper } => match to {
                CodeTable::Unicode => {
                    let pair = UNICODE_VOWELS[slot][tone.index()];
                    out.push(if upper { pair.upper } else { pair.lower });
                }
                CodeTable::UnicodeCompound => {
                    let pair = UNICODE_VOWELS[slot][0];
                    out.push(if upper { pair.upper } else { pair.lower });
                    if let Some(c) = unicode_combining_tone(tone) {
                        out.push(c);
                    }
                }
                CodeTable::Cp1258 => {
                    let pair = UNICODE_VOWELS[slot][0];
                    out.push(if upper { pair.upper } else { pair.lower });
                    if let Some(c) = cp1258_combining_tone(tone) {
                        out.push(c);
                    }
                }
                CodeTable::Tcvn3 => {
                    let (lo, hi) = TCVN3_VOWELS[slot][tone.index()];
                    out.push_str(if upper { hi } else { lo });
                }
                CodeTable::VniWindows => {
                    let (lo, hi) = VNI_WINDOWS_VOWELS[slot][tone.index()];
                    out.push_str(if upper { hi } else { lo });
                }
            },
        }
    }
    out
}

/// Converts text between any two supported Vietnamese code tables (`Unicode`, `UnicodeCompound`,
/// `Tcvn3`, `VniWindows`, `Cp1258`).
pub fn convert_code_table(input: &str, from: CodeTable, to: CodeTable) -> String {
    if from == to || input.is_empty() {
        return input.to_string();
    }
    let tokens = tokenize(input, from);
    encode_tokens(&tokens, to)
}

/// Strips all Vietnamese diacritics and tone marks (preserving case), e.g., `"Tiếng Việt"` -> `"Tieng Viet"`.
pub fn remove_marks(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        if ch == 'đ' {
            out.push('d');
        } else if ch == 'Đ' {
            out.push('D');
        } else if let Some(&(slot, _tone, upper)) = UNICODE_TO_VOWEL_INFO.get(&ch) {
            let base = match slot {
                0..=2 => {
                    if upper {
                        'A'
                    } else {
                        'a'
                    }
                }
                3..=4 => {
                    if upper {
                        'E'
                    } else {
                        'e'
                    }
                }
                5 => {
                    if upper {
                        'I'
                    } else {
                        'i'
                    }
                }
                6..=8 => {
                    if upper {
                        'O'
                    } else {
                        'o'
                    }
                }
                9..=10 => {
                    if upper {
                        'U'
                    } else {
                        'u'
                    }
                }
                11 => {
                    if upper {
                        'Y'
                    } else {
                        'y'
                    }
                }
                _ => ch,
            };
            out.push(base);
        } else if tone_from_combining(ch).is_none() {
            out.push(ch);
        }
    }
    out
}

/// Converts all characters to uppercase (Vietnamese-aware).
pub fn to_uppercase(input: &str) -> String {
    input.to_uppercase()
}

/// Converts all characters to lowercase (Vietnamese-aware).
pub fn to_lowercase(input: &str) -> String {
    input.to_lowercase()
}

/// Capitalizes the first character of every whitespace/punctuation-delimited word.
pub fn to_capitalize(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut new_word = true;
    for ch in input.chars() {
        if ch.is_alphanumeric() {
            if new_word {
                for uc in ch.to_uppercase() {
                    out.push(uc);
                }
                new_word = false;
            } else {
                for lc in ch.to_lowercase() {
                    out.push(lc);
                }
            }
        } else {
            out.push(ch);
            new_word = true;
        }
    }
    out
}

/// Capitalizes the first character of each sentence (separated by `.`, `!`, `?`).
pub fn to_sentence_case(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut new_sentence = true;
    for ch in input.chars() {
        if new_sentence && ch.is_alphabetic() {
            for uc in ch.to_uppercase() {
                out.push(uc);
            }
            new_sentence = false;
        } else {
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
            if matches!(ch, '.' | '!' | '?' | '\n') {
                new_sentence = true;
            }
        }
    }
    out
}
