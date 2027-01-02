use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::sync::OnceLock;

use ngosen_bamboo::typing::{BracketMode, Key, Lists, Macros, Settings, Typing, W2uMode};
use serde::{Deserialize, Serialize};

use crate::config::{AppConfig, AppProfile, CaseMode, InputMethod};
use crate::context::InputPolicy;
use crate::convert::convert_clipboard_text;
use crate::lexicon::{GhostSuggestion, is_known_english_word, is_sensitive_text};
use crate::smart::{
    BackspaceAccelerator, BackspaceAction, SmartEnterResult, compute_smart_enter,
    is_auto_space_punct, is_smart_bracket_closer, should_suppress_auto_space, smart_bracket_pair,
};
use crate::syllable::{has_vn_rime, is_valid_vn_syllable};

const ENGLISH_WORDS: &str = include_str!("../../../assets/dictionaries/english-common.txt");
const KEEP_WORDS: &str = include_str!("../../../assets/dictionaries/keep-words.txt");

/// Maximum word buffer length (in Unicode scalar values) before forcing a safe boundary reset.
const MAX_WORD_CHARS: usize = 64;
/// Maximum shadow line buffer length (in Unicode scalar values).
const MAX_LINE_CHARS: usize = 256;
/// Deliberate confirmations required before a Vietnamese override is remembered permanently.
const OVERRIDE_CONFIRMATIONS: u8 = 2;
/// Longest key sequence worth checking for swapped keys (`nghieengs` has nine keys).
const MAX_SWAP_KEYS: usize = 11;

static SHARED_LISTS: OnceLock<Lists> = OnceLock::new();

fn shared_lists() -> &'static Lists {
    SHARED_LISTS.get_or_init(|| Lists::new(ENGLISH_WORDS, KEEP_WORDS))
}

/// Whether `word` is an English word or a name, brand or term of the embedded lists.
fn is_listed_word(word: &str) -> bool {
    is_known_english_word(word) || sorted_lines_contain(KEEP_WORDS, &word.to_ascii_lowercase())
}

/// Whether two neighbouring lowercase keys are a likely slip: two consonants (`gn`, `ht`) or two
/// vowels (`eiu`), or the horn key before its `u` (`thwur`). Other mark and tone keys may come at any
/// place already, and moving them would turn names such as `tmux` or `cron` into Vietnamese.
fn are_often_swapped(a: u8, b: u8, at_start: bool) -> bool {
    let vowel = |k: u8| b"aeiouy".contains(&k);
    let consonant = |k: u8| b"bcdghklmnpqtv".contains(&k);
    a != b
        && (vowel(a) && vowel(b)
            || consonant(a) && consonant(b)
            || !at_start && (a, b) == (b'w', b'u')
            || at_start && (a, b) == (b'r', b't'))
}

/// Key that takes the tone off a word.
fn tone_removal_key(method: InputMethod) -> char {
    match method {
        InputMethod::Telex | InputMethod::SimpleTelex | InputMethod::TelexW => 'z',
        InputMethod::Vni | InputMethod::Viqr => '0',
    }
}

/// Whether the last key of `raw` only took back the tone of the key before it (`terr` shows `ter`).
///
/// The engine gives `terr` back because its own English list has it. Limited to the tone keys that
/// English hardly ever doubles; real words such as `purr` are listed and keep both letters.
fn is_undone_tone(method: InputMethod, raw: &str, shown: &str) -> bool {
    let mut keys = raw.bytes().rev().map(|b| b.to_ascii_lowercase());
    let (last, before) = (keys.next(), keys.next());
    last == before
        && last.is_some_and(|k| b"rxj".contains(&k) && is_tone_key(method, k.into()))
        && raw.is_ascii()
        && shown == &raw[..raw.len() - 1]
        && !is_listed_word(raw)
}

/// Whether `word` is built like one Vietnamese syllable, its tone possibly missing (`viêt`).
fn is_marked_syllable(word: &str) -> bool {
    word.chars().all(char::is_alphabetic) && has_vn_rime(word)
}

/// Binary search for a whole line of `text`, whose lines are in byte order.
fn sorted_lines_contain(text: &str, line: &str) -> bool {
    let bytes = text.as_bytes();
    let (mut low, mut high) = (0, bytes.len());
    while low < high {
        let middle = low + (high - low) / 2;
        let start = bytes[low..middle]
            .iter()
            .rposition(|b| *b == b'\n')
            .map_or(low, |at| low + at + 1);
        let end = bytes[middle..high]
            .iter()
            .position(|b| *b == b'\n')
            .map_or(high, |at| middle + at);
        match bytes[start..end].trim_ascii_end().cmp(line.as_bytes()) {
            Ordering::Equal => return true,
            Ordering::Less => low = end + 1,
            Ordering::Greater => high = start,
        }
    }
    false
}

fn bamboo_settings(config: &AppConfig) -> Settings {
    let w2u = match config.input_method {
        InputMethod::TelexW => W2uMode::Everywhere,
        // Standalone `w` stays `w` in Telex; typing `ww` converts to `ư` inside `TypingSession`.
        InputMethod::SimpleTelex | InputMethod::Telex | InputMethod::Vni | InputMethod::Viqr => {
            W2uMode::Disabled
        }
    };

    let brackets = if config.brackets && !matches!(config.input_method, InputMethod::SimpleTelex) {
        BracketMode::Everywhere
    } else {
        BracketMode::Disabled
    };

    Settings {
        input_method: config.input_method.as_bamboo_name().to_string(),
        modern_tone_place: config.modern_tone,
        teencode: config.teencode,
        short_finals: config.short_finals,
        short_onsets: config.short_onsets,
        w2u,
        brackets,
        raw_after_slash: false,
        restore_non_vietnamese: config.restore_non_vn,
        output_charset: "Unicode".to_string(),
    }
}

fn build_typing(config: &AppConfig) -> Typing {
    let settings = bamboo_settings(config);
    let mut typing = Typing::new(&settings, shared_lists());
    let macro_pairs: Vec<(&str, &str)> = config
        .macros
        .iter()
        .filter(|entry| entry.enabled && !entry.trigger.trim().is_empty())
        .map(|entry| (entry.trigger.as_str(), entry.replacement.as_str()))
        .collect();
    if !macro_pairs.is_empty() {
        let macros = Macros::new(macro_pairs, true);
        typing.set_macros(Some(&macros));
    }
    typing
}

/// Platform-independent keystroke event fed into [`TypingSession`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionKey {
    Char(char),
    Backspace,
    Enter,
    Space,
    Tab,
    Escape,
    Boundary,
}

/// Action returned by [`TypingSession`] telling the host hook how to handle the keystroke.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SessionAction {
    /// Forward the original key event untouched to the target application.
    PassThrough,
    /// Swallow the original key event without emitting replacement text.
    Consume,
    /// Swallow the original key event, delete `backspaces` characters, and insert `text`.
    Replace { backspaces: usize, text: String },
    /// Swallow the original key event, delete `backspaces` characters, insert `text`,
    /// delete `forward_deletes` characters ahead of the caret, then move the caret left/right.
    ReplaceCursor {
        backspaces: usize,
        text: String,
        #[serde(default)]
        move_left: usize,
        #[serde(default)]
        move_right: usize,
        #[serde(default)]
        forward_deletes: usize,
    },
}

impl SessionAction {
    /// Number of UTF-16 code units to delete before the caret for this action.
    ///
    /// For Vietnamese text in the BMP (`U+0000..=U+FFFF`), one Unicode scalar value equals one
    /// UTF-16 code unit, so this matches `backspaces` directly. For non-BMP surrogate pairs, prefer
    /// [`Self::backspaces_utf16_for`] when the prior text is available.
    pub fn backspaces_utf16(&self) -> usize {
        match self {
            Self::Replace { backspaces, .. } | Self::ReplaceCursor { backspaces, .. } => {
                *backspaces
            }
            Self::PassThrough | Self::Consume => 0,
        }
    }

    /// Computes exact UTF-16 code unit deletion count against `previous_text`.
    pub fn backspaces_utf16_for(&self, previous_text: &str) -> usize {
        match self {
            Self::Replace { backspaces, .. } | Self::ReplaceCursor { backspaces, .. } => {
                previous_text
                    .chars()
                    .rev()
                    .take(*backspaces)
                    .map(char::len_utf16)
                    .sum()
            }
            Self::PassThrough | Self::Consume => 0,
        }
    }
}

/// Computes the minimal common-prefix char diff between `old` and `new`, returning
/// `(backspaces, borrowed_suffix)` without allocating.
fn minimal_char_diff_str<'a>(old: &str, new: &'a str) -> (usize, &'a str) {
    let mut old_chars = old.chars();
    let mut new_chars = new.chars();
    let mut byte_prefix = 0usize;

    loop {
        match (old_chars.clone().next(), new_chars.clone().next()) {
            (Some(a), Some(b)) if a == b => {
                old_chars.next();
                new_chars.next();
                byte_prefix += a.len_utf8();
            }
            _ => break,
        }
    }

    (old_chars.count(), &new[byte_prefix..])
}

/// Computes the minimal common-prefix char diff between `old` and `new`.
///
/// Applying `backspaces` deletions to the end of `old` and then appending `text` always yields
/// `new`.
pub fn minimal_char_diff(old: &str, new: &str) -> (usize, String) {
    let (backspaces, suffix) = minimal_char_diff_str(old, new);
    (backspaces, suffix.to_string())
}

fn is_tone_key(method: InputMethod, c: char) -> bool {
    let lc = c.to_ascii_lowercase();
    match method {
        InputMethod::Telex | InputMethod::SimpleTelex | InputMethod::TelexW => {
            matches!(lc, 's' | 'f' | 'r' | 'x' | 'j')
        }
        InputMethod::Vni => matches!(lc, '1'..='5'),
        InputMethod::Viqr => matches!(lc, '\'' | '`' | '?' | '~' | '.'),
    }
}

fn tone_index_for_key(method: InputMethod, c: char) -> Option<usize> {
    let lc = c.to_ascii_lowercase();
    match method {
        InputMethod::Telex | InputMethod::SimpleTelex | InputMethod::TelexW => match lc {
            's' => Some(1), // sắc
            'f' => Some(2), // huyền
            'r' => Some(3), // hỏi
            'x' => Some(4), // ngã
            'j' => Some(5), // nặng
            _ => None,
        },
        InputMethod::Vni => match lc {
            '1' => Some(1),
            '2' => Some(2),
            '3' => Some(3),
            '4' => Some(4),
            '5' => Some(5),
            _ => None,
        },
        InputMethod::Viqr => match lc {
            '\'' => Some(1),
            '`' => Some(2),
            '?' => Some(3),
            '~' => Some(4),
            '.' => Some(5),
            _ => None,
        },
    }
}

/// Applies tone index `1..=5` (sắc, huyền, hỏi, ngã, nặng) to a lowercase Vietnamese vowel.
fn apply_tone_to_vowel(v: char, tone: usize) -> Option<char> {
    const TABLE: &[(char, [char; 5])] = &[
        ('a', ['á', 'à', 'ả', 'ã', 'ạ']),
        ('ă', ['ắ', 'ằ', 'ẳ', 'ẵ', 'ặ']),
        ('â', ['ấ', 'ầ', 'ẩ', 'ẫ', 'ậ']),
        ('e', ['é', 'è', 'ẻ', 'ẽ', 'ẹ']),
        ('ê', ['ế', 'ề', 'ể', 'ễ', 'ệ']),
        ('i', ['í', 'ì', 'ỉ', 'ĩ', 'ị']),
        ('o', ['ó', 'ò', 'ỏ', 'õ', 'ọ']),
        ('ô', ['ố', 'ồ', 'ổ', 'ỗ', 'ộ']),
        ('ơ', ['ớ', 'ờ', 'ở', 'ỡ', 'ợ']),
        ('u', ['ú', 'ù', 'ủ', 'ũ', 'ụ']),
        ('ư', ['ứ', 'ừ', 'ử', 'ữ', 'ự']),
        ('y', ['ý', 'ỳ', 'ỷ', 'ỹ', 'ỵ']),
    ];
    if !(1..=5).contains(&tone) {
        return None;
    }
    let lower = v.to_lowercase().next()?;
    let (_, forms) = TABLE.iter().find(|(base, _)| *base == lower)?;
    let ch = forms[tone - 1];
    if v.is_uppercase() {
        ch.to_uppercase().next()
    } else {
        Some(ch)
    }
}

fn is_vn_vowel(c: char) -> bool {
    matches!(
        c.to_lowercase().next(),
        Some('a' | 'ă' | 'â' | 'e' | 'ê' | 'i' | 'o' | 'ô' | 'ơ' | 'u' | 'ư' | 'y')
    )
}

fn has_circumflex_or_breve_or_horn(c: char) -> bool {
    matches!(
        c.to_lowercase().next(),
        Some('ă' | 'â' | 'ê' | 'ô' | 'ơ' | 'ư')
    )
}

/// Applies the letter-case shape of `template` onto `target`.
fn apply_case_template(template: &str, target: &str) -> String {
    if template.chars().count() > 1
        && template.chars().all(|c| !c.is_lowercase())
        && template.chars().any(|c| c.is_uppercase())
    {
        return target.to_uppercase();
    }
    if template.chars().next().is_some_and(char::is_uppercase) {
        let mut chars = target.chars();
        if let Some(first) = chars.next() {
            let mut out = String::with_capacity(target.len());
            out.extend(first.to_uppercase());
            out.push_str(chars.as_str());
            return out;
        }
    }
    target.to_string()
}

/// Strips only the five Vietnamese tone marks while keeping vowel modifiers (`ă â ê ô ơ ư`) and case.
fn strip_tone_only(s: &str) -> Option<String> {
    let mut out = String::with_capacity(s.len());
    let mut changed = false;
    for ch in s.chars() {
        let base = match ch {
            'á' | 'à' | 'ả' | 'ã' | 'ạ' => 'a',
            'Á' | 'À' | 'Ả' | 'Ã' | 'Ạ' => 'A',
            'ắ' | 'ằ' | 'ẳ' | 'ẵ' | 'ặ' => 'ă',
            'Ắ' | 'Ằ' | 'Ẳ' | 'Ẵ' | 'Ặ' => 'Ă',
            'ấ' | 'ầ' | 'ẩ' | 'ẫ' | 'ậ' => 'â',
            'Ấ' | 'Ầ' | 'Ẩ' | 'Ẫ' | 'Ậ' => 'Â',
            'é' | 'è' | 'ẻ' | 'ẽ' | 'ẹ' => 'e',
            'É' | 'È' | 'Ẻ' | 'Ẽ' | 'Ẹ' => 'E',
            'ế' | 'ề' | 'ể' | 'ễ' | 'ệ' => 'ê',
            'Ế' | 'Ề' | 'Ể' | 'Ễ' | 'Ệ' => 'Ê',
            'í' | 'ì' | 'ỉ' | 'ĩ' | 'ị' => 'i',
            'Í' | 'Ì' | 'Ỉ' | 'Ĩ' | 'Ị' => 'I',
            'ó' | 'ò' | 'ỏ' | 'õ' | 'ọ' => 'o',
            'Ó' | 'Ò' | 'Ỏ' | 'Õ' | 'Ọ' => 'O',
            'ố' | 'ồ' | 'ổ' | 'ỗ' | 'ộ' => 'ô',
            'Ố' | 'Ồ' | 'Ổ' | 'Ỗ' | 'Ộ' => 'Ô',
            'ớ' | 'ờ' | 'ở' | 'ỡ' | 'ợ' => 'ơ',
            'Ớ' | 'Ờ' | 'Ở' | 'Ỡ' | 'Ợ' => 'Ơ',
            'ú' | 'ù' | 'ủ' | 'ũ' | 'ụ' => 'u',
            'Ú' | 'Ù' | 'Ủ' | 'Ũ' | 'Ụ' => 'U',
            'ứ' | 'ừ' | 'ử' | 'ữ' | 'ự' => 'ư',
            'Ứ' | 'Ừ' | 'Ử' | 'Ữ' | 'Ự' => 'Ư',
            'ý' | 'ỳ' | 'ỷ' | 'ỹ' | 'ỵ' => 'y',
            'Ý' | 'Ỳ' | 'Ỷ' | 'Ỹ' | 'Ỵ' => 'Y',
            other => {
                out.push(other);
                continue;
            }
        };
        changed = true;
        out.push(base);
    }
    changed.then_some(out)
}

fn onset_chars_match(onset: &[char], pat: &[u8]) -> bool {
    onset.len() == pat.len()
        && onset
            .iter()
            .zip(pat.iter())
            .all(|(c, &p)| c.is_ascii() && (c.to_ascii_lowercase() as u8) == p)
}

fn is_valid_free_onset(onset: &[char], v0_lc: char) -> bool {
    match onset.len() {
        0 => true,
        1 => onset[0].is_ascii_alphabetic(),
        2 => {
            if onset_chars_match(onset, b"ng") {
                return !matches!(v0_lc, 'i' | 'e' | 'ê');
            }
            if onset_chars_match(onset, b"gh") {
                return !matches!(v0_lc, 'a' | 'ă' | 'â' | 'o' | 'ô' | 'ơ' | 'u' | 'ư');
            }
            matches!(
                [
                    onset[0].to_ascii_lowercase() as u8,
                    onset[1].to_ascii_lowercase() as u8
                ],
                [b'c', b'h']
                    | [b'g', b'i']
                    | [b'k', b'h']
                    | [b'n', b'h']
                    | [b'p', b'h']
                    | [b'q', b'u']
                    | [b't', b'h']
                    | [b't', b'r']
            )
        }
        3 if onset_chars_match(onset, b"ngh") => {
            !matches!(v0_lc, 'a' | 'ă' | 'â' | 'o' | 'ô' | 'ơ' | 'u' | 'ư')
        }
        _ => false,
    }
}

fn is_valid_free_coda(coda: &[char]) -> bool {
    match coda.len() {
        0 => true,
        1 => matches!(coda[0].to_ascii_lowercase(), 'c' | 'm' | 'n' | 'p' | 't'),
        2 => matches!(
            [
                coda[0].to_ascii_lowercase() as u8,
                coda[1].to_ascii_lowercase() as u8
            ],
            [b'c', b'h'] | [b'n', b'g'] | [b'n', b'h']
        ),
        _ => false,
    }
}

/// Decodes vowel marks (`aw/aa/ee/oo/ow/uw/dd` or VNI digits `6/7/8/9`) and places a tone key
/// onto the last vowel cluster of a base syllable for free-tone composition (e.g. `Atus` -> `Atú`,
/// `qar` -> `qả`, `qowr` -> `qở`). Zero heap allocation on rejected paths.
fn compose_raw_with_tone(
    method: InputMethod,
    raw: &str,
    modern_tone: bool,
    w2u: bool,
) -> Option<String> {
    let bytes = raw.as_bytes();
    if !(2..=7).contains(&bytes.len()) || !raw.is_ascii() {
        return None;
    }
    let last = *bytes.last()? as char;
    let tone = tone_index_for_key(method, last)?;
    let body = &bytes[..bytes.len() - 1];

    // Reject double-tap tone undo (e.g. `Atuss`).
    if body
        .last()
        .is_some_and(|b| b.eq_ignore_ascii_case(&(last as u8)))
    {
        return None;
    }

    let valid_body = match method {
        InputMethod::Telex | InputMethod::SimpleTelex | InputMethod::TelexW => {
            body.iter().all(|b| b.is_ascii_alphabetic())
        }
        InputMethod::Vni => body
            .iter()
            .all(|b| b.is_ascii_alphabetic() || matches!(*b, b'6'..=b'9')),
        InputMethod::Viqr => false,
    };
    if !valid_body {
        return None;
    }

    let mut out = ['\0'; 7];
    let mut out_len = 0usize;
    let mut i = 0;
    while i < body.len() {
        let c = body[i] as char;
        let lc = c.to_ascii_lowercase();
        let next_lc = body.get(i + 1).map(|&x| (x as char).to_ascii_lowercase());

        match method {
            InputMethod::Telex | InputMethod::SimpleTelex | InputMethod::TelexW => {
                if let Some(nl) = next_lc {
                    let mapped = match (lc, nl) {
                        ('d', 'd') => Some('đ'),
                        ('a', 'a') => Some('â'),
                        ('a', 'w') => Some('ă'),
                        ('e', 'e') => Some('ê'),
                        ('o', 'o') => Some('ô'),
                        ('o', 'w') => Some('ơ'),
                        ('u', 'w') => Some('ư'),
                        _ => None,
                    };
                    if let Some(m) = mapped {
                        out[out_len] = if c.is_uppercase() {
                            m.to_uppercase().next().unwrap_or(m)
                        } else {
                            m
                        };
                        out_len += 1;
                        i += 2;
                        continue;
                    }
                }
                if lc == 'w' && w2u && method == InputMethod::TelexW {
                    out[out_len] = if c.is_uppercase() { 'Ư' } else { 'ư' };
                    out_len += 1;
                    i += 1;
                    continue;
                }
                out[out_len] = c;
                out_len += 1;
                i += 1;
            }
            InputMethod::Vni => {
                if let Some(nl) = next_lc {
                    let mapped = match (lc, nl) {
                        ('d', '9') => Some('đ'),
                        ('a', '6') => Some('â'),
                        ('e', '6') => Some('ê'),
                        ('o', '6') => Some('ô'),
                        ('a', '8') => Some('ă'),
                        ('o', '7') => Some('ơ'),
                        ('u', '7') => Some('ư'),
                        _ => None,
                    };
                    if let Some(m) = mapped {
                        out[out_len] = if c.is_uppercase() {
                            m.to_uppercase().next().unwrap_or(m)
                        } else {
                            m
                        };
                        out_len += 1;
                        i += 2;
                        continue;
                    }
                }
                out[out_len] = c;
                out_len += 1;
                i += 1;
            }
            InputMethod::Viqr => return None,
        }
    }

    let slice = &mut out[..out_len];
    let first_vowel = slice.iter().position(|&ch| is_vn_vowel(ch))?;
    let v0_lc = slice[first_vowel].to_lowercase().next()?;
    if !is_valid_free_onset(&slice[..first_vowel], v0_lc) {
        return None;
    }

    // Locate the last contiguous vowel cluster (e.g. `u` in `Atus`, `ơ` in `qowr`).
    let last_vowel_end = slice.iter().rposition(|&ch| is_vn_vowel(ch))? + 1;
    let mut last_vowel_start = last_vowel_end - 1;
    while last_vowel_start > 0 && is_vn_vowel(slice[last_vowel_start - 1]) {
        last_vowel_start -= 1;
    }

    let coda = &slice[last_vowel_end..];
    if !is_valid_free_coda(coda) {
        return None;
    }

    let has_coda = !coda.is_empty();
    let cluster_len = last_vowel_end - last_vowel_start;
    let target_idx = (last_vowel_start..last_vowel_end)
        .find(|&idx| has_circumflex_or_breve_or_horn(slice[idx]))
        .unwrap_or_else(|| {
            if cluster_len == 1 {
                last_vowel_start
            } else if cluster_len >= 3 {
                last_vowel_start + 1
            } else if has_coda || !modern_tone {
                last_vowel_start
            } else {
                last_vowel_start + 1
            }
        });

    let toned = apply_tone_to_vowel(slice[target_idx], tone)?;
    slice[target_idx] = toned;
    let mut res = String::with_capacity(raw.len() + 2);
    for &ch in slice.iter() {
        res.push(ch);
    }
    Some(res)
}

/// Free-tone fallback for non-standard/nonsense words (e.g. `Atus` -> `Atú`, `qar` -> `qả`,
/// `qowr` -> `qở`) while preserving listed English/keep words and camelCase identifiers.
fn try_free_tone_compose(
    method: InputMethod,
    raw: &str,
    modern_tone: bool,
    w2u: bool,
) -> Option<String> {
    // Fast O(1) byte guard before phonology & dictionary checks.
    let last_b = *raw.as_bytes().last()?;
    if !(2..=7).contains(&raw.len())
        || !raw.is_ascii()
        || tone_index_for_key(method, last_b as char).is_none()
        || has_camel_case(raw)
    {
        return None;
    }
    let result = compose_raw_with_tone(method, raw, modern_tone, w2u)?;
    if result.eq_ignore_ascii_case(raw) || is_listed_word(raw) {
        None
    } else {
        Some(result)
    }
}

fn encode_for_charset(text: &str, output_charset: &str) -> String {
    if output_charset.eq_ignore_ascii_case("Unicode") || text.is_empty() {
        return text.to_string();
    }
    convert_clipboard_text(text, "Unicode", output_charset, CaseMode::Keep, false)
        .unwrap_or_else(|_| text.to_string())
}

fn is_word_separator(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '.' | ',' | ';' | ':' | '!' | '?' | ')' | ']' | '}' | '"' | '/' | '\\'
        )
}

fn is_en_word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '\'' | '-' | '[' | ']')
}

fn split_trailing_char(s: &str, expected: char) -> (&str, Option<char>) {
    if let Some(stripped) = s.strip_suffix(expected) {
        (stripped, Some(expected))
    } else {
        (s, None)
    }
}

fn is_code_prefix(c: char) -> bool {
    matches!(
        c,
        '/' | '\\' | '-' | '.' | '@' | '$' | '#' | ':' | '~' | '`'
    )
}

fn has_camel_case(s: &str) -> bool {
    let mut prev_lower = false;
    for c in s.chars() {
        if prev_lower && c.is_ascii_uppercase() {
            return true;
        }
        prev_lower = c.is_ascii_lowercase();
    }
    false
}

fn triggers_code_token_guard(candidate: &str) -> bool {
    candidate.contains('_')
        || candidate.contains("::")
        || candidate.contains("->")
        || candidate.contains("=>")
        || candidate.contains("://")
        || has_camel_case(candidate)
}

fn trim_line_front(line: &mut String) {
    // Fast O(1) path: UTF-8 byte length is always >= Unicode scalar count.
    if line.len() <= MAX_LINE_CHARS {
        return;
    }
    let count = line.chars().count();
    if count > MAX_LINE_CHARS {
        let drop_n = count - MAX_LINE_CHARS;
        if let Some((byte_idx, _)) = line.char_indices().nth(drop_n) {
            line.drain(..byte_idx);
        }
    }
}

fn pop_chars(target: &mut String, count: usize) {
    for _ in 0..count {
        if target.pop().is_none() {
            break;
        }
    }
}

/// Stateful per-context typing session wrapping `ngosen_bamboo::typing::Typing`.
pub struct TypingSession {
    typing: Typing,
    config: AppConfig,
    profile: AppProfile,
    /// Unicode text currently displayed in the active word before the caret.
    displayed: String,
    /// Raw ASCII keys typed for the active word.
    raw_keys: String,
    /// Shadow buffer tracking up to `MAX_LINE_CHARS` characters on the current line before the caret.
    current_line: String,
    /// Line captured on the most recent `Enter` press, awaiting host learning.
    completed_line: Option<String>,
    /// True when the active token is bypassed verbatim by the Code Token Guard.
    code_token_bypass: bool,
    /// Tracks consecutive Backspace streaks for accelerated deletion.
    backspace_accel: BackspaceAccelerator,
    /// Last committed (or currently typed when disabled) raw ASCII word.
    last_committed_raw: String,
    /// Last committed Unicode form corresponding to `last_committed_raw`.
    last_committed_displayed: String,
    /// Trailing separator (e.g. `" "`) that ended the last committed word, if any.
    last_committed_suffix: String,
    /// Whether `last_committed_raw` already ended with a separator while VN mode was disabled.
    en_word_closed: bool,
    /// Active output charset name (defaults to `"Unicode"`).
    output_charset: String,
    /// Encoded text currently on screen when `output_charset != "Unicode"`.
    displayed_encoded: String,
    /// Last word restored to raw ASCII English (e.g. `("her", "her")`) for Backspace override learning.
    last_en_restored: Option<(String, String)>,
    /// Newly learned `(raw_lower, vn_lower)` pair awaiting persistence by the host.
    pending_learned_override: Option<(String, String)>,
    /// True when the active word's displayed output came from a learned override or free-tone rule.
    last_vn_override_applied: bool,
    /// Tracks whether `toggle_raw_composed` is currently displaying the raw form.
    toggled_raw: bool,
    /// What the focused field allows (composition, ghost, learning, accent stripping).
    policy: InputPolicy,
    /// Raw word whose trailing tone key was just deleted; retyping that key forces Vietnamese.
    tone_retry: Option<String>,
    /// `(raw_lower, vn_lower)` override applied to the current word only.
    forced_word: Option<(String, String)>,
    /// How many times each raw word was forced to Vietnamese during this session.
    force_counts: BTreeMap<String, u8>,
    /// Vietnamese form that Space has just turned back into raw keys; Backspace brings it back.
    undone_by_space: Option<String>,
    /// True right after Backspace deleted the separator behind the last committed word.
    separator_deleted: bool,
    /// Pending closing brackets/quotes awaiting overtype or Tab quick-exit (max 16).
    bracket_stack: Vec<char>,
    /// Tracks an immediately inserted empty bracket/quote pair so Backspace deletes both chars.
    just_inserted_pair: Option<(char, char)>,
    /// Tracks an automatically inserted space immediately after a punctuation character.
    auto_space_punct: Option<char>,
    /// Tracks a closing bracket/quote just jumped over by Tab or overtype to keep `current_line` synced.
    last_jumped_closer: Option<char>,
    /// Tracks `(orig_raw, stripped)` right after pressing `z` (Telex) / `0` (VNI) to strip a tone mark.
    /// Pressing the tone-removal key a second time restores `orig_raw` and locks raw mode.
    tone_stripped_state: Option<(String, String)>,
    /// Locks the current word in literal raw ASCII mode after a double-`z` / double-`0` restore.
    raw_locked: bool,
}

impl TypingSession {
    /// Creates a new typing session using `config` and the process-wide shared offline word lists.
    pub fn new(config: &AppConfig) -> Self {
        let mut clean = config.clone();
        clean.sanitize();
        let typing = build_typing(&clean);
        let speed = clean.accel_backspace_speed;
        Self {
            typing,
            config: clean,
            profile: AppProfile::Normal,
            displayed: String::new(),
            raw_keys: String::new(),
            current_line: String::new(),
            completed_line: None,
            code_token_bypass: false,
            backspace_accel: BackspaceAccelerator::new(speed),
            last_committed_raw: String::new(),
            last_committed_displayed: String::new(),
            last_committed_suffix: String::new(),
            en_word_closed: false,
            output_charset: "Unicode".to_string(),
            displayed_encoded: String::new(),
            last_en_restored: None,
            pending_learned_override: None,
            last_vn_override_applied: false,
            toggled_raw: false,
            policy: InputPolicy::default(),
            tone_retry: None,
            forced_word: None,
            force_counts: BTreeMap::new(),
            undone_by_space: None,
            separator_deleted: false,
            bracket_stack: Vec::new(),
            just_inserted_pair: None,
            auto_space_punct: None,
            last_jumped_closer: None,
            tone_stripped_state: None,
            raw_locked: false,
        }
    }

    /// Applies the policy of the newly focused field, dropping all state of the previous one.
    pub fn set_policy(&mut self, policy: InputPolicy) {
        if self.policy != policy {
            if self.policy.compose != policy.compose
                || self.policy.strip_accents != policy.strip_accents
            {
                self.reset();
            }
            self.policy = policy;
        }
    }

    /// Returns the policy of the focused field.
    pub fn policy(&self) -> InputPolicy {
        self.policy
    }

    /// Whether on-screen text differs from the Unicode text tracked in `displayed`.
    fn needs_encoding(&self) -> bool {
        self.policy.strip_accents || !self.output_charset.eq_ignore_ascii_case("Unicode")
    }

    fn encode_for_screen(&self, text: &str) -> String {
        if self.policy.strip_accents {
            return convert_clipboard_text(text, "Unicode", "Unicode", CaseMode::Keep, true)
                .unwrap_or_else(|_| text.to_string());
        }
        encode_for_charset(text, &self.output_charset)
    }

    /// Returns the Vietnamese form of a raw word kept as English, if it is a real syllable.
    fn forced_vietnamese(&self, raw: &str) -> Option<String> {
        let last = raw.chars().last()?;
        if raw.chars().count() < 2 || !is_tone_key(self.config.input_method, last) {
            return None;
        }
        compose_raw_with_tone(
            self.config.input_method,
            raw,
            self.config.modern_tone,
            self.config.w2u,
        )
        .filter(|vn| !vn.eq_ignore_ascii_case(raw) && is_valid_vn_syllable(vn))
    }

    /// Forces `raw` to Vietnamese for the current word and remembers it once confirmed enough.
    fn confirm_forced_word(&mut self, raw: &str, vn: &str) {
        let pair = (raw.to_ascii_lowercase(), vn.to_lowercase());
        let count = self.force_counts.entry(pair.0.clone()).or_insert(0);
        *count = count.saturating_add(1);
        if *count >= OVERRIDE_CONFIRMATIONS {
            self.config
                .vn_word_overrides
                .insert(pair.0.clone(), pair.1.clone());
            self.pending_learned_override = Some(pair.clone());
        }
        self.forced_word = Some(pair);
    }

    /// Sets the active output charset (`"Unicode"`, `"TCVN3 (ABC)"`, `"VNI Windows"`, etc.).
    pub fn set_output_charset(&mut self, charset: &str) {
        let trimmed = charset.trim();
        let next = if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("Unicode") {
            "Unicode"
        } else if ngosen_bamboo::typing::is_charset(trimmed) {
            trimmed
        } else {
            "Unicode"
        };
        if self.output_charset != next {
            self.output_charset = next.to_string();
            self.displayed_encoded.clear();
        }
    }

    /// Returns the active output charset name.
    pub fn output_charset(&self) -> &str {
        &self.output_charset
    }

    /// Takes a newly learned Vietnamese word override `(raw_lower, vn_lower)` if one was created.
    pub fn take_learned_vn_override(&mut self) -> Option<(String, String)> {
        self.pending_learned_override.take()
    }

    /// Converts a Unicode action into the active `output_charset` when non-Unicode.
    fn encode_action_if_needed(
        &mut self,
        unicode_word: &str,
        action: SessionAction,
    ) -> SessionAction {
        if !self.needs_encoding() {
            return action;
        }
        match action {
            SessionAction::Replace { backspaces, text } => {
                // Separate any trailing separator char that isn't part of the word.
                let prev_enc = std::mem::take(&mut self.displayed_encoded);
                let new_enc = self.encode_for_screen(unicode_word);
                let next_display =
                    if let Some(sep) = text.chars().last().filter(|c| is_word_separator(*c)) {
                        let mut with_sep = new_enc.clone();
                        if !new_enc.ends_with(sep) {
                            with_sep.push(sep);
                        }
                        self.displayed_encoded.clear();
                        with_sep
                    } else {
                        self.displayed_encoded = new_enc.clone();
                        new_enc
                    };
                if prev_enc.is_empty() && backspaces > 0 {
                    let enc_text = self.encode_for_screen(&text);
                    SessionAction::Replace {
                        backspaces,
                        text: enc_text,
                    }
                } else {
                    let (bs, suffix) = minimal_char_diff(&prev_enc, &next_display);
                    if bs == 0 && suffix.is_empty() {
                        SessionAction::Consume
                    } else {
                        SessionAction::Replace {
                            backspaces: bs,
                            text: suffix,
                        }
                    }
                }
            }
            other => {
                if !unicode_word.is_empty() {
                    self.displayed_encoded = self.encode_for_screen(unicode_word);
                } else {
                    self.displayed_encoded.clear();
                }
                other
            }
        }
    }

    /// Looks up a user-learned Vietnamese override matching `raw` (case-insensitive).
    fn lookup_vn_override(&self, raw: &str) -> Option<String> {
        if raw.is_empty()
            || (self.forced_word.is_none() && self.config.vn_word_overrides.is_empty())
        {
            return None;
        }
        let key = raw.to_ascii_lowercase();
        if let Some((forced_raw, vn)) = &self.forced_word
            && *forced_raw == key
        {
            return Some(apply_case_template(raw, vn));
        }
        self.config
            .vn_word_overrides
            .get(&key)
            .map(|vn| apply_case_template(raw, vn))
    }

    /// Rebuilds the underlying engine with updated settings and enabled macros.
    pub fn apply_config(&mut self, config: &AppConfig) {
        let mut clean = config.clone();
        clean.sanitize();
        self.config = clean;
        self.typing = build_typing(&self.config);
        self.backspace_accel
            .set_speed(self.config.accel_backspace_speed);
        self.backspace_accel.reset();
        self.displayed.clear();
        self.displayed_encoded.clear();
        self.raw_keys.clear();
        self.last_en_restored = None;
        self.last_vn_override_applied = false;
        self.code_token_bypass = false;
        self.toggled_raw = false;
        self.tone_stripped_state = None;
        self.raw_locked = false;
    }

    /// Sets the active application profile (normal, browser omnibox, or code/terminal).
    pub fn set_profile(&mut self, profile: AppProfile) {
        if self.profile != profile {
            self.profile = profile;
            self.code_token_bypass = false;
        }
    }

    /// Returns the currently active application profile.
    pub fn profile(&self) -> AppProfile {
        self.profile
    }

    /// Returns whether the Code Token Guard is currently bypassing Vietnamese composition.
    pub fn is_code_token_guard_active(&self) -> bool {
        self.profile == AppProfile::CodeTerminal && self.config.code_mode && self.code_token_bypass
    }

    /// Returns the shadow buffer text accumulated on the current line before the caret.
    pub fn current_line(&self) -> &str {
        &self.current_line
    }

    /// Takes the most recently completed line (captured on `Enter`) for optional habit learning.
    ///
    /// Sensitive content (tokens, keys, emails, long URLs) and slash/bang commands are already
    /// filtered out before capture.
    pub fn take_completed_line(&mut self) -> Option<String> {
        self.completed_line.take()
    }

    /// Applies an accepted ghost-text autocomplete suggestion and updates the shadow line buffer.
    pub fn accept_ghost(&mut self, suggestion: &GhostSuggestion) -> SessionAction {
        self.typing.reset();
        self.displayed.clear();
        self.raw_keys.clear();
        self.code_token_bypass = false;
        self.toggled_raw = false;
        self.tone_stripped_state = None;
        self.raw_locked = false;
        self.backspace_accel.reset();

        pop_chars(&mut self.current_line, suggestion.replace_len);
        self.current_line.push_str(&suggestion.replacement);
        trim_line_front(&mut self.current_line);

        if suggestion.replace_len == 0 && suggestion.replacement.is_empty() {
            SessionAction::Consume
        } else {
            SessionAction::Replace {
                backspaces: suggestion.replace_len,
                text: suggestion.replacement.clone(),
            }
        }
    }

    /// Updates the shadow line buffer after an external suffix replacement (e.g. smart case cycle)
    /// and resets the active composition state so subsequent typing stays clean.
    pub fn replace_line_suffix(&mut self, backspaces: usize, text: &str) {
        self.typing.reset();
        self.displayed.clear();
        self.raw_keys.clear();
        self.code_token_bypass = false;
        self.toggled_raw = false;
        self.backspace_accel.reset();
        self.bracket_stack.clear();
        self.just_inserted_pair = None;
        self.last_jumped_closer = None;
        self.tone_stripped_state = None;
        self.raw_locked = false;
        pop_chars(&mut self.current_line, backspaces);
        self.current_line.push_str(text);
        trim_line_front(&mut self.current_line);
    }

    /// Computes a smart-enter continuation/outdent action for the current shadow line.
    pub fn smart_enter(&self) -> SmartEnterResult {
        if !self.config.smart_enter_enabled {
            return SmartEnterResult::None;
        }
        compute_smart_enter(&self.current_line)
    }

    /// Computes an accelerated backspace action for the current shadow line and streak timing.
    pub fn accelerated_backspace(&mut self, now_ms: u64, is_repeat: bool) -> BackspaceAction {
        if !self.config.accel_backspace_enabled {
            return BackspaceAction::Normal;
        }
        self.backspace_accel
            .on_backspace(&self.current_line, now_ms, is_repeat)
    }

    /// Enables or disables Vietnamese composition.
    ///
    /// Preserves `last_committed_raw` so *Rescue Last Word* works immediately after toggling modes.
    pub fn set_enabled(&mut self, enabled: bool) {
        if self.config.enabled == enabled {
            return;
        }
        if !self.displayed.is_empty() || !self.raw_keys.is_empty() {
            self.last_committed_raw = self.raw_keys.clone();
            self.last_committed_displayed = self.displayed.clone();
            self.last_committed_suffix.clear();
            self.en_word_closed = false;
        }
        self.config.enabled = enabled;
        self.typing.reset();
        self.displayed.clear();
        self.raw_keys.clear();
        self.code_token_bypass = false;
        self.toggled_raw = false;
        self.backspace_accel.reset();
    }

    /// Returns whether Vietnamese composition is currently enabled.
    pub fn is_enabled(&self) -> bool {
        self.config.enabled
    }

    /// Clears the active word buffer (e.g., on focus change, mouse click, or password field).
    pub fn reset(&mut self) {
        self.typing.reset();
        self.displayed.clear();
        self.displayed_encoded.clear();
        self.raw_keys.clear();
        self.current_line.clear();
        self.completed_line = None;
        self.code_token_bypass = false;
        self.backspace_accel.reset();
        self.last_committed_raw.clear();
        self.last_committed_displayed.clear();
        self.last_committed_suffix.clear();
        self.last_en_restored = None;
        self.last_vn_override_applied = false;
        self.en_word_closed = false;
        self.toggled_raw = false;
        self.tone_retry = None;
        self.forced_word = None;
        self.undone_by_space = None;
        self.separator_deleted = false;
        self.bracket_stack.clear();
        self.just_inserted_pair = None;
        self.auto_space_punct = None;
        self.last_jumped_closer = None;
        self.tone_stripped_state = None;
        self.raw_locked = false;
    }

    /// Returns the currently displayed active preedit text tracked by this session.
    pub fn displayed(&self) -> &str {
        &self.displayed
    }

    /// Returns the raw ASCII keys tracked for the active word.
    pub fn raw_keys(&self) -> &str {
        &self.raw_keys
    }

    /// Processes a single keystroke and returns the action to perform in the host application.
    pub fn process_key(&mut self, key: SessionKey) -> SessionAction {
        if !self.policy.compose {
            // Secure field: neither transform nor keep any trace of the keystroke.
            return SessionAction::PassThrough;
        }
        if key != SessionKey::Backspace {
            self.backspace_accel.reset();
        }
        let undone_by_space = self.undone_by_space.take();
        let separator_deleted = std::mem::take(&mut self.separator_deleted);

        if !self.config.enabled {
            if key == SessionKey::Boundary || key == SessionKey::Escape || key == SessionKey::Enter
            {
                self.bracket_stack.clear();
                self.just_inserted_pair = None;
                self.auto_space_punct = None;
                self.record_disabled_key(key);
                self.update_current_line(key, &SessionAction::PassThrough);
                return SessionAction::PassThrough;
            }
            if let Some(smart_action) = self.try_smart_edit_key(key, false) {
                self.record_disabled_key(SessionKey::Boundary);
                self.update_current_line(key, &smart_action);
                return smart_action;
            }
            self.record_disabled_key(key);
            self.update_current_line(key, &SessionAction::PassThrough);
            return SessionAction::PassThrough;
        }

        let action = match key {
            SessionKey::Boundary => {
                self.reset();
                return SessionAction::PassThrough;
            }
            SessionKey::Escape => {
                self.typing.reset();
                self.displayed.clear();
                self.raw_keys.clear();
                self.code_token_bypass = false;
                self.toggled_raw = false;
                self.current_line.clear();
                self.bracket_stack.clear();
                self.just_inserted_pair = None;
                self.auto_space_punct = None;
                return SessionAction::PassThrough;
            }
            _ => {
                if let Some(smart_action) = self.try_smart_edit_key(key, true) {
                    smart_action
                } else {
                    match key {
                        SessionKey::Space => self.process_space(),
                        SessionKey::Char(c) => separator_deleted
                            .then(|| self.reopen_with(c))
                            .flatten()
                            .unwrap_or_else(|| self.process_char(c)),
                        SessionKey::Backspace => undone_by_space
                            .and_then(|vn| self.bring_back(vn))
                            .unwrap_or_else(|| self.process_backspace()),
                        SessionKey::Enter => {
                            self.bracket_stack.clear();
                            self.just_inserted_pair = None;
                            self.auto_space_punct = None;
                            self.process_enter()
                        }
                        SessionKey::Tab => self.process_tab(),
                        SessionKey::Boundary | SessionKey::Escape => SessionAction::PassThrough,
                    }
                }
            }
        };

        let action = match action {
            // Paths that bypass the encoder (Tab, macros) still must not leak accents.
            SessionAction::Replace { backspaces, text } if self.policy.strip_accents => {
                SessionAction::Replace {
                    backspaces,
                    text: self.encode_for_screen(&text),
                }
            }
            other => other,
        };
        self.update_current_line(key, &action);
        action
    }

    fn capture_completed_line(&mut self) {
        let trimmed = self.current_line.trim();
        if self.policy.learn
            && !trimmed.is_empty()
            && !trimmed.starts_with('/')
            && !trimmed.starts_with('!')
            && !is_sensitive_text(trimmed)
        {
            self.completed_line = Some(trimmed.to_string());
        } else {
            self.completed_line = None;
        }
        self.current_line.clear();
    }

    fn update_current_line(&mut self, key: SessionKey, action: &SessionAction) {
        match action {
            SessionAction::Consume => {}
            SessionAction::PassThrough => match key {
                SessionKey::Char(c) => {
                    self.current_line.push(c);
                    trim_line_front(&mut self.current_line);
                }
                SessionKey::Space => {
                    self.current_line.push(' ');
                    trim_line_front(&mut self.current_line);
                }
                SessionKey::Tab => {
                    self.current_line.push('\t');
                    trim_line_front(&mut self.current_line);
                }
                SessionKey::Backspace => {
                    self.current_line.pop();
                }
                SessionKey::Enter => {
                    self.capture_completed_line();
                }
                SessionKey::Escape | SessionKey::Boundary => {
                    self.current_line.clear();
                }
            },
            SessionAction::Replace { backspaces, text } => {
                pop_chars(&mut self.current_line, *backspaces);
                if key == SessionKey::Enter {
                    if let Some(before_nl) = text.strip_suffix('\n') {
                        self.current_line.push_str(before_nl);
                        self.capture_completed_line();
                    } else {
                        self.current_line.push_str(text);
                        trim_line_front(&mut self.current_line);
                    }
                } else {
                    self.current_line.push_str(text);
                    trim_line_front(&mut self.current_line);
                }
            }
            SessionAction::ReplaceCursor {
                backspaces,
                text,
                move_left,
                move_right,
                forward_deletes: _,
            } => {
                pop_chars(&mut self.current_line, *backspaces);
                if *move_left > 0 {
                    let total = text.chars().count();
                    let keep = total.saturating_sub(*move_left);
                    self.current_line.extend(text.chars().take(keep));
                } else {
                    self.current_line.push_str(text);
                    if *move_right > 0
                        && let Some(closer) = self.last_jumped_closer.take()
                    {
                        self.current_line.push(closer);
                    }
                }
                trim_line_front(&mut self.current_line);
            }
        }
    }

    /// Commits any active Vietnamese word buffer before a smart-bracket or auto-space edit.
    /// Returns `(backspaces, replacement_text)` in screen encoding and clears active word buffers.
    fn commit_active_word_for_smart(&mut self, vn_mode: bool) -> (usize, String) {
        if !vn_mode || (self.raw_keys.is_empty() && self.displayed.is_empty()) {
            self.typing.reset();
            self.displayed.clear();
            self.displayed_encoded.clear();
            self.raw_keys.clear();
            self.last_vn_override_applied = false;
            return (0, String::new());
        }
        let prev_displayed = self.displayed.clone();
        let prev_enc = std::mem::take(&mut self.displayed_encoded);
        let prev_raw = self.raw_keys.clone();
        self.typing.key(Key::Char(' '));
        let commit = self.typing.take_commit();
        self.typing.reset();
        let (word, _) = split_trailing_char(&commit, ' ');
        let effective = if !word.is_empty() {
            self.finished_word(&prev_raw, &prev_displayed, word)
        } else {
            prev_displayed.clone()
        };
        let old_screen = if self.needs_encoding() && !prev_enc.is_empty() {
            prev_enc
        } else {
            prev_displayed
        };
        let new_screen = self.encode_for_screen(&effective);
        self.displayed.clear();
        self.raw_keys.clear();
        self.last_committed_raw = prev_raw;
        self.last_committed_displayed = effective;
        self.last_committed_suffix.clear();
        self.en_word_closed = true;
        self.last_vn_override_applied = false;
        self.tone_stripped_state = None;
        self.raw_locked = false;
        self.toggled_raw = false;
        self.last_en_restored = None;
        minimal_char_diff(&old_screen, &new_screen)
    }

    /// Handles Smart Brackets (Sublime-style auto-pair, overtype, Tab exit, empty-pair Backspace)
    /// and Auto-Space Punctuation across both Vietnamese and English modes.
    fn try_smart_edit_key(&mut self, key: SessionKey, vn_mode: bool) -> Option<SessionAction> {
        let brackets_on = self.config.smart_brackets_enabled
            && self.policy.compose
            && self.profile != AppProfile::CodeTerminal;
        let auto_space_on = self.config.auto_space_punctuation
            && self.policy.compose
            && !matches!(
                self.profile,
                AppProfile::CodeTerminal | AppProfile::CadClipboard
            )
            && !(vn_mode && self.config.input_method == crate::config::InputMethod::Viqr);

        if !brackets_on && !auto_space_on {
            self.bracket_stack.clear();
            self.just_inserted_pair = None;
            self.auto_space_punct = None;
            return None;
        }

        // Handle follow-up keys right after an auto-inserted punctuation space.
        if let Some(prev_p) = self.auto_space_punct {
            match key {
                SessionKey::Space => {
                    self.auto_space_punct = None;
                    return Some(SessionAction::Consume);
                }
                SessionKey::Char('.') if prev_p == '.' => {
                    self.auto_space_punct = None;
                    return Some(SessionAction::Replace {
                        backspaces: 1,
                        text: ".".to_string(),
                    });
                }
                SessionKey::Char(c) if matches!(c, '!' | '?') => {
                    self.auto_space_punct = None;
                    return Some(SessionAction::Replace {
                        backspaces: 1,
                        text: c.to_string(),
                    });
                }
                SessionKey::Char(c) if is_smart_bracket_closer(c) => {
                    if brackets_on && self.bracket_stack.last() == Some(&c) {
                        self.auto_space_punct = None;
                        self.bracket_stack.pop();
                        self.just_inserted_pair = None;
                        self.last_jumped_closer = Some(c);
                        return Some(SessionAction::ReplaceCursor {
                            backspaces: 1,
                            text: String::new(),
                            move_left: 0,
                            move_right: 1,
                            forward_deletes: 0,
                        });
                    }
                    self.auto_space_punct = None;
                    return Some(SessionAction::Replace {
                        backspaces: 1,
                        text: c.to_string(),
                    });
                }
                SessionKey::Backspace => {
                    self.auto_space_punct = None;
                    return None;
                }
                _ => {
                    self.auto_space_punct = None;
                }
            }
        }

        // Smart Brackets: immediate Backspace inside an empty pair deletes both chars (`(|)` -> ``).
        if key == SessionKey::Backspace
            && brackets_on
            && self.just_inserted_pair.is_some()
            && self.raw_keys.is_empty()
            && self.displayed.is_empty()
        {
            self.just_inserted_pair = None;
            if self.bracket_stack.pop().is_some() {
                return Some(SessionAction::ReplaceCursor {
                    backspaces: 1,
                    text: String::new(),
                    move_left: 0,
                    move_right: 0,
                    forward_deletes: 1,
                });
            }
        }

        // Smart Brackets: Tab quick-exit past the innermost pending closer.
        if key == SessionKey::Tab && brackets_on && !self.bracket_stack.is_empty() {
            let (bs, text) = self.commit_active_word_for_smart(vn_mode);
            let closer = self.bracket_stack.pop()?;
            self.just_inserted_pair = None;
            self.last_jumped_closer = Some(closer);
            return Some(SessionAction::ReplaceCursor {
                backspaces: bs,
                text,
                move_left: 0,
                move_right: 1,
                forward_deletes: 0,
            });
        }

        let SessionKey::Char(c) = key else {
            if key == SessionKey::Space {
                self.just_inserted_pair = None;
            }
            return None;
        };

        // Any char other than immediate closer/backspace clears empty-pair backspace deletion.
        let was_empty_pair = self.just_inserted_pair.take();

        if brackets_on {
            // Overtype closing bracket/quote if it matches the top of stack.
            if is_smart_bracket_closer(c) && self.bracket_stack.last() == Some(&c) {
                let (bs, text) = self.commit_active_word_for_smart(vn_mode);
                self.bracket_stack.pop();
                self.last_jumped_closer = Some(c);
                return Some(SessionAction::ReplaceCursor {
                    backspaces: bs,
                    text,
                    move_left: 0,
                    move_right: 1,
                    forward_deletes: 0,
                });
            }

            // Auto-close opening bracket or quote.
            if let Some(close) = smart_bracket_pair(c) {
                // Respect Vietnamese `[` -> `ơ`, `]` -> `ư` when `brackets` mode is active.
                if vn_mode && self.config.brackets && c == '[' {
                    self.just_inserted_pair = was_empty_pair;
                    return None;
                }
                // In VIQR mode, `'` is the acute tone key (dấu sắc), not a quote opener.
                if vn_mode
                    && self.config.input_method == crate::config::InputMethod::Viqr
                    && c == '\''
                {
                    self.just_inserted_pair = was_empty_pair;
                    return None;
                }
                // Suppress apostrophe auto-close inside English contractions (`don't`, `it's`).
                if c == '\''
                    && self
                        .current_line
                        .chars()
                        .next_back()
                        .is_some_and(char::is_alphanumeric)
                {
                    return None;
                }
                if self.bracket_stack.len() < 16 {
                    let (bs, mut text) = self.commit_active_word_for_smart(vn_mode);
                    text.push(c);
                    text.push(close);
                    self.bracket_stack.push(close);
                    self.just_inserted_pair = Some((c, close));
                    return Some(SessionAction::ReplaceCursor {
                        backspaces: bs,
                        text,
                        move_left: 1,
                        move_right: 0,
                        forward_deletes: 0,
                    });
                }
            }
        }

        // Auto-space after punctuation (`.`, `,`, `;`, `:`, `!`, `?`).
        if auto_space_on && is_auto_space_punct(c) {
            let mut effective_line = self.current_line.clone();
            let suppress = should_suppress_auto_space(
                c,
                &effective_line,
                self.profile == AppProfile::BrowserOmnibox,
                self.code_token_bypass,
            );
            if !suppress {
                let (bs, mut text) = self.commit_active_word_for_smart(vn_mode);
                pop_chars(&mut effective_line, bs);
                effective_line.push_str(&text);
                // Re-check after committing the word (rare case where committed word differs).
                if !should_suppress_auto_space(
                    c,
                    &effective_line,
                    self.profile == AppProfile::BrowserOmnibox,
                    false,
                ) {
                    text.push(c);
                    text.push(' ');
                    self.auto_space_punct = Some(c);
                    return Some(SessionAction::Replace {
                        backspaces: bs,
                        text,
                    });
                }
            }
        }

        None
    }

    /// Replays the last English/raw word (or active buffer) through Vietnamese rules and replaces
    /// the text on screen if it transforms.
    pub fn rescue_last_word(&mut self) -> SessionAction {
        let (target_raw, target_displayed, suffix, was_active) = if !self.raw_keys.is_empty() {
            (
                self.raw_keys.clone(),
                self.displayed.clone(),
                String::new(),
                true,
            )
        } else if !self.last_committed_raw.is_empty() {
            (
                self.last_committed_raw.clone(),
                self.last_committed_displayed.clone(),
                self.last_committed_suffix.clone(),
                false,
            )
        } else {
            return SessionAction::PassThrough;
        };

        let mut vn_config = self.config.clone();
        vn_config.enabled = true;
        let rescued_core = if suffix.is_empty() {
            preview_with_config(&vn_config, &target_raw)
        } else {
            let full = preview_with_config(&vn_config, &format!("{target_raw}{suffix}"));
            full.strip_suffix(&suffix).unwrap_or(&full).to_string()
        };

        // An English word asked for on purpose: compose it without the English check (`tét`).
        let rescued_core = if rescued_core == target_raw && target_displayed == target_raw {
            vn_config.restore_non_vn = false;
            Some(preview_with_config(&vn_config, &target_raw))
                .filter(|vn| !vn.is_ascii() && is_valid_vn_syllable(vn))
                .unwrap_or(rescued_core)
        } else {
            rescued_core
        };

        let old_text = format!("{target_displayed}{suffix}");
        let new_text = format!("{rescued_core}{suffix}");
        if old_text == new_text {
            return SessionAction::PassThrough;
        }

        let (backspaces, text) = minimal_char_diff(&old_text, &new_text);

        if was_active {
            self.forced_word = Some((target_raw.to_ascii_lowercase(), rescued_core.to_lowercase()));
            self.displayed = rescued_core.clone();
            self.last_committed_raw = target_raw;
            self.last_committed_displayed = rescued_core;
            self.last_committed_suffix.clear();
        } else {
            self.last_committed_raw = target_raw;
            self.last_committed_displayed = rescued_core;
            self.last_committed_suffix = suffix;
        }
        self.toggled_raw = false;

        if backspaces == 0 && text.is_empty() {
            SessionAction::Consume
        } else {
            SessionAction::Replace { backspaces, text }
        }
    }

    /// Toggles the active or most recently committed word between its raw ASCII keys and composed
    /// Vietnamese form.
    pub fn toggle_raw_composed(&mut self) -> SessionAction {
        let (raw, composed, suffix, is_active) = if !self.raw_keys.is_empty() {
            (
                self.raw_keys.clone(),
                self.displayed.clone(),
                String::new(),
                true,
            )
        } else if !self.last_committed_raw.is_empty() {
            (
                self.last_committed_raw.clone(),
                self.last_committed_displayed.clone(),
                self.last_committed_suffix.clone(),
                false,
            )
        } else {
            return SessionAction::PassThrough;
        };

        if raw == composed {
            return SessionAction::PassThrough;
        }

        let (from_core, to_core, next_toggled) = if self.toggled_raw {
            (&raw, &composed, false)
        } else {
            (&composed, &raw, true)
        };

        let from_full = format!("{from_core}{suffix}");
        let to_full = format!("{to_core}{suffix}");
        let (backspaces, text) = minimal_char_diff(&from_full, &to_full);

        self.toggled_raw = next_toggled;
        if is_active {
            // Leave underlying raw_keys/displayed intact only when toggling back,
            // and keep displayed in sync with screen text if further typing occurs.
            self.last_committed_raw = raw;
            self.last_committed_displayed = composed;
            self.last_committed_suffix.clear();
        }

        if backspaces == 0 && text.is_empty() {
            SessionAction::Consume
        } else {
            SessionAction::Replace { backspaces, text }
        }
    }

    /// Runs a temporary typing session over `raw` (supporting `\b` for Backspace and `\n` for Enter)
    /// for live sandbox previews in UI settings.
    pub fn preview_sequence(config: &AppConfig, raw: &str) -> String {
        let mut session = Self::new(config);
        let mut buf: Vec<char> = Vec::with_capacity(raw.len());
        let mut caret = 0usize;
        for c in raw.chars() {
            let key = match c {
                '\x08' => SessionKey::Backspace,
                '\n' | '\r' => SessionKey::Enter,
                '\t' => SessionKey::Tab,
                ' ' => SessionKey::Space,
                other => SessionKey::Char(other),
            };
            match session.process_key(key) {
                SessionAction::PassThrough => match key {
                    SessionKey::Backspace => {
                        if caret > 0 {
                            caret -= 1;
                            buf.remove(caret);
                        }
                    }
                    SessionKey::Enter => {
                        buf.insert(caret, '\n');
                        caret += 1;
                    }
                    SessionKey::Tab => {
                        buf.insert(caret, '\t');
                        caret += 1;
                    }
                    SessionKey::Space => {
                        buf.insert(caret, ' ');
                        caret += 1;
                    }
                    SessionKey::Char(ch) => {
                        buf.insert(caret, ch);
                        caret += 1;
                    }
                    SessionKey::Escape | SessionKey::Boundary => {}
                },
                SessionAction::Consume => {}
                SessionAction::Replace { backspaces, text } => {
                    let del_start = caret.saturating_sub(backspaces);
                    buf.drain(del_start..caret);
                    caret = del_start;
                    for ch in text.chars() {
                        buf.insert(caret, ch);
                        caret += 1;
                    }
                }
                SessionAction::ReplaceCursor {
                    backspaces,
                    text,
                    move_left,
                    move_right,
                    forward_deletes,
                } => {
                    let del_start = caret.saturating_sub(backspaces);
                    buf.drain(del_start..caret);
                    caret = del_start;
                    for ch in text.chars() {
                        buf.insert(caret, ch);
                        caret += 1;
                    }
                    let fd_end = (caret + forward_deletes).min(buf.len());
                    buf.drain(caret..fd_end);
                    caret = caret.saturating_sub(move_left);
                    caret = (caret + move_right).min(buf.len());
                }
            }
        }
        buf.into_iter().collect()
    }

    fn record_disabled_key(&mut self, key: SessionKey) {
        match key {
            SessionKey::Char(c) if is_en_word_char(c) => {
                if self.en_word_closed {
                    self.last_committed_raw.clear();
                    self.last_committed_displayed.clear();
                    self.last_committed_suffix.clear();
                    self.en_word_closed = false;
                }
                if self.last_committed_raw.chars().count() < MAX_WORD_CHARS {
                    self.last_committed_raw.push(c);
                    self.last_committed_displayed = self.last_committed_raw.clone();
                } else {
                    self.last_committed_raw.clear();
                    self.last_committed_displayed.clear();
                }
                self.toggled_raw = false;
            }
            SessionKey::Space => {
                if !self.last_committed_raw.is_empty() && !self.en_word_closed {
                    self.last_committed_suffix.push(' ');
                    self.en_word_closed = true;
                } else {
                    self.last_committed_raw.clear();
                    self.last_committed_displayed.clear();
                    self.last_committed_suffix.clear();
                    self.en_word_closed = false;
                }
            }
            SessionKey::Char(c) if is_word_separator(c) => {
                if !self.last_committed_raw.is_empty() && !self.en_word_closed {
                    self.last_committed_suffix.push(c);
                    self.en_word_closed = true;
                } else {
                    self.last_committed_raw.clear();
                    self.last_committed_displayed.clear();
                    self.last_committed_suffix.clear();
                    self.en_word_closed = false;
                }
            }
            SessionKey::Backspace => {
                if !self.last_committed_suffix.is_empty() {
                    self.last_committed_suffix.pop();
                    if self.last_committed_suffix.is_empty() {
                        self.en_word_closed = false;
                    }
                } else {
                    self.last_committed_raw.pop();
                    self.last_committed_displayed = self.last_committed_raw.clone();
                }
            }
            SessionKey::Char(_)
            | SessionKey::Enter
            | SessionKey::Tab
            | SessionKey::Escape
            | SessionKey::Boundary => {
                self.last_committed_raw.clear();
                self.last_committed_displayed.clear();
                self.last_committed_suffix.clear();
                self.en_word_closed = false;
                self.toggled_raw = false;
            }
        }
    }

    fn enforce_length_limit(&mut self) {
        if self.raw_keys.chars().count() >= MAX_WORD_CHARS
            || self.displayed.chars().count() >= MAX_WORD_CHARS
        {
            self.typing.reset();
            self.displayed.clear();
            self.raw_keys.clear();
            self.toggled_raw = false;
        }
    }

    /// Handles a tone key retyped right after it was deleted from a word kept as English.
    fn retry_tone_key(&mut self, c: char) -> Option<SessionAction> {
        let raw = self.tone_retry.take()?;
        if !raw.ends_with(c) {
            return None;
        }
        let vn = self.forced_vietnamese(&raw)?;
        if !self.raw_keys.is_empty() {
            // Active word: the regular override path renders `forced_word`.
            if format!("{}{c}", self.raw_keys) == raw {
                self.confirm_forced_word(&raw, &vn);
            }
            return None;
        }
        if !self.last_committed_suffix.is_empty()
            || format!("{}{c}", self.last_committed_raw) != raw
        {
            return None;
        }
        self.confirm_forced_word(&raw, &vn);
        self.displayed_encoded.clear();
        let (backspaces, text) = minimal_char_diff(&self.last_committed_displayed, &vn);
        self.last_committed_raw = raw;
        self.last_committed_displayed = vn;
        Some(SessionAction::Replace {
            backspaces,
            text: self.encode_for_screen(&text),
        })
    }

    /// Ends the word, noting a Vietnamese form that was on screen but went back to its keys
    /// (`ká` -> `kas `), so that Backspace can bring it back.
    fn process_space(&mut self) -> SessionAction {
        let shown = self.displayed.clone();
        let action = self.process_char(' ');
        let raw = &self.last_committed_raw;
        if !shown.is_empty()
            && shown != *raw
            && self.last_committed_displayed == *raw
            && !self.policy.strip_accents
            && has_vn_rime(&shown)
            && !is_listed_word(raw)
        {
            self.undone_by_space = Some(shown);
        }
        action
    }

    /// Deletes the space after a word kept as raw keys and makes its Vietnamese form the active
    /// word again, for good: ending the word once more keeps it.
    fn bring_back(&mut self, vn: String) -> Option<SessionAction> {
        let raw = std::mem::take(&mut self.last_committed_raw);
        let on_screen = format!("{raw} ");
        if !self.current_line.ends_with(&on_screen) {
            self.last_committed_raw = raw;
            return None;
        }
        self.compose(&raw);
        self.forced_word = Some((raw.to_ascii_lowercase(), vn.to_lowercase()));
        Some(self.make_active(raw, vn, &on_screen))
    }

    /// Goes on with the last word after its separator was deleted, when `c` still fits into the same
    /// syllable (`việt` + `s` -> `viết`). Other keys start a new word, so words can be joined.
    fn reopen_with(&mut self, c: char) -> Option<SessionAction> {
        let word = self.last_committed_displayed.clone();
        if word.is_empty()
            || !c.is_ascii_alphanumeric()
            || !self.raw_keys.is_empty()
            || !self.last_committed_suffix.is_empty()
            || self.policy.strip_accents
            || (word.is_ascii() && is_listed_word(&word))
        {
            return None;
        }
        let on_screen = self.encode_for_screen(&word);
        if !self.current_line.ends_with(&on_screen) {
            return None;
        }
        let raw = self.last_committed_raw.clone();
        if self.compose(&raw) != word {
            // The word did not come straight from its keys (`nawgn`): go on from its text.
            self.typing.rebuild(&word);
        }
        let reopened = self.typing.preedit() == word;
        self.typing.key(Key::Char(c));
        let shown = self.typing.preedit().to_string();
        let fits = if shown == format!("{word}{c}") {
            is_valid_vn_syllable(&shown)
        } else {
            is_marked_syllable(&shown)
        };
        if !reopened || !fits {
            self.typing.reset();
            return None;
        }
        let raw = self.typing.raw_text();
        Some(self.make_active(raw, shown, &on_screen))
    }

    /// Makes `shown`, already composed by the engine from `raw`, the active word in place of
    /// `on_screen`.
    fn make_active(&mut self, raw: String, shown: String, on_screen: &str) -> SessionAction {
        self.raw_keys = raw;
        self.last_committed_raw.clear();
        self.last_committed_displayed.clear();
        self.last_committed_suffix.clear();
        self.last_en_restored = None;
        self.tone_retry = None;
        self.en_word_closed = false;
        self.toggled_raw = false;

        let target = self.encode_for_screen(&shown);
        let (backspaces, text) = minimal_char_diff(on_screen, &target);
        if self.needs_encoding() {
            self.displayed_encoded = target;
        }
        self.displayed = shown;
        SessionAction::Replace { backspaces, text }
    }

    /// Replays `raw` as the active word of the engine and returns what it shows.
    fn compose(&mut self, raw: &str) -> &str {
        self.typing.reset();
        for c in raw.chars() {
            self.typing.key(Key::Char(c));
        }
        self.typing.preedit()
    }

    /// Final form of the word typed as `raw` and last shown as `shown`, which the engine finished
    /// as `word`.
    fn finished_word(&mut self, raw: &str, shown: &str, word: &str) -> String {
        if self.raw_locked {
            return shown.to_string();
        }
        if let Some((_, stripped)) = &self.tone_stripped_state
            && shown == stripped
        {
            return stripped.clone();
        }
        if self.last_vn_override_applied && !shown.is_empty() {
            return shown.to_string();
        }
        if is_undone_tone(self.config.input_method, raw, shown) {
            return shown.to_string();
        }
        // The tone was removed on purpose (`vieetjz`): a missing tone is not a sign of English.
        let tone_removed = word == raw
            && raw.ends_with(tone_removal_key(self.config.input_method))
            && shown.chars().count() < raw.len()
            && is_marked_syllable(shown)
            && !is_listed_word(raw);
        self.lookup_vn_override(raw)
            .or_else(|| tone_removed.then(|| shown.to_string()))
            .or_else(|| self.fix_swapped_keys(raw, word))
            .unwrap_or_else(|| word.to_string())
    }

    /// Fixes one pair of neighbouring keys typed in the wrong order (`nawgn` -> `năng`).
    ///
    /// Only a word that is neither Vietnamese nor a listed word is changed, and only when exactly
    /// one accented syllable comes out, so unaccented text such as `gti` always stays as typed.
    fn fix_swapped_keys(&mut self, raw: &str, word: &str) -> Option<String> {
        if !self.config.fix_swapped_keys
            || !(4..=MAX_SWAP_KEYS).contains(&raw.len())
            || !raw.bytes().all(|b| b.is_ascii_alphanumeric())
            || is_valid_vn_syllable(word)
            || is_listed_word(raw)
            || raw
                .chars()
                .skip(1)
                .filter(|c| is_tone_key(self.config.input_method, *c))
                .count()
                > 1
            || self
                .config
                .macros
                .iter()
                .any(|m| m.enabled && m.trigger.trim().eq_ignore_ascii_case(raw))
        {
            return None;
        }
        let mut keys = raw.to_ascii_lowercase().into_bytes();
        let mut fixed: Option<String> = None;
        for i in 1..keys.len() {
            if !are_often_swapped(keys[i - 1], keys[i], i == 1) {
                continue;
            }
            keys.swap(i - 1, i);
            let attempt = String::from_utf8_lossy(&keys).into_owned();
            keys.swap(i - 1, i);
            let shown = self.compose(&attempt);
            if shown.is_ascii() || !is_valid_vn_syllable(shown) {
                continue;
            }
            if fixed.as_deref().is_some_and(|other| other != shown) {
                fixed = None;
                break;
            }
            fixed = Some(shown.to_string());
        }
        self.typing.reset();
        fixed.map(|vn| apply_case_template(raw, &vn))
    }

    fn process_char(&mut self, c: char) -> SessionAction {
        if let Some(action) = self.retry_tone_key(c) {
            return action;
        }
        if self.raw_keys.is_empty() {
            self.forced_word = None;
        }
        if self.toggled_raw {
            // User manually switched to raw text; treat subsequent typing cleanly from scratch.
            self.typing.reset();
            self.displayed.clear();
            self.raw_keys.clear();
            self.toggled_raw = false;
            self.tone_stripped_state = None;
            self.raw_locked = false;
        }

        // Literal raw lock activated by double-`z` / double-`0` after tone stripping.
        if self.raw_locked {
            if !is_word_separator(c) && c.is_ascii_alphanumeric() {
                if self.raw_keys.chars().count() < MAX_WORD_CHARS {
                    self.displayed.push(c);
                    self.raw_keys.push(c);
                }
                return SessionAction::PassThrough;
            }
            let committed = std::mem::take(&mut self.displayed);
            let raw_word = std::mem::take(&mut self.raw_keys);
            self.displayed_encoded.clear();
            self.raw_locked = false;
            self.tone_stripped_state = None;
            self.last_vn_override_applied = false;
            self.last_en_restored = None;
            self.last_committed_raw = raw_word;
            self.last_committed_displayed = committed;
            self.last_committed_suffix.clear();
            self.last_committed_suffix.push(c);
            self.en_word_closed = true;
            return SessionAction::PassThrough;
        }

        // Code Token Guard for terminal and IDE profiles.
        if self.profile == AppProfile::CodeTerminal && self.config.code_mode {
            if self.code_token_bypass {
                if c.is_whitespace() {
                    self.code_token_bypass = false;
                }
                return SessionAction::PassThrough;
            }
            if self.raw_keys.is_empty() && self.displayed.is_empty() && is_code_prefix(c) {
                self.code_token_bypass = true;
                return SessionAction::PassThrough;
            }
            if !c.is_whitespace() && !self.raw_keys.is_empty() {
                let mut candidate = String::with_capacity(self.raw_keys.len() + c.len_utf8());
                candidate.push_str(&self.raw_keys);
                candidate.push(c);
                if triggers_code_token_guard(&candidate) {
                    let prev_displayed = std::mem::take(&mut self.displayed);
                    let prev_raw = std::mem::take(&mut self.raw_keys);
                    self.typing.reset();
                    self.code_token_bypass = true;
                    if prev_displayed != prev_raw {
                        let (backspaces, text) = minimal_char_diff(&prev_displayed, &candidate);
                        return SessionAction::Replace { backspaces, text };
                    }
                    return SessionAction::PassThrough;
                }
            }
        } else {
            self.code_token_bypass = false;
        }

        self.enforce_length_limit();

        // Explicit 1st/2nd tone-removal key (`z` in Telex, `0` in VNI/VIQR):
        // - 1st press strips only the tone mark (`Atú` -> `Atu`, `việt` -> `viêt`).
        // - 2nd press restores the original raw ASCII keystrokes (`Atu` -> `Atus`, `viêt` -> `vieetj`)
        //   and locks the word in raw mode so separators keep it literal.
        let remove_key = tone_removal_key(self.config.input_method);
        if c.to_ascii_lowercase() == remove_key {
            if let Some((orig_raw, stripped)) = self.tone_stripped_state.take()
                && self.displayed == stripped
            {
                let (backspaces, insert_text) = minimal_char_diff(&self.displayed, &orig_raw);
                self.typing.reset();
                self.displayed = orig_raw.clone();
                self.raw_keys = orig_raw.clone();
                self.raw_locked = true;
                self.last_vn_override_applied = false;
                self.last_en_restored = None;
                let raw_action = if backspaces == 0 && insert_text.is_empty() {
                    SessionAction::Consume
                } else if backspaces == 0
                    && insert_text.len() == c.len_utf8()
                    && insert_text.starts_with(c)
                {
                    SessionAction::PassThrough
                } else {
                    SessionAction::Replace {
                        backspaces,
                        text: insert_text,
                    }
                };
                return self.encode_action_if_needed(&orig_raw, raw_action);
            }
            if !self.displayed.is_empty()
                && let Some(stripped) = strip_tone_only(&self.displayed)
            {
                let orig_raw = self.raw_keys.clone();
                let (backspaces, insert_text) = minimal_char_diff(&self.displayed, &stripped);
                self.tone_stripped_state = Some((orig_raw, stripped.clone()));
                self.typing.rebuild(&stripped);
                self.displayed = stripped.clone();
                if self.raw_keys.chars().count() < MAX_WORD_CHARS {
                    self.raw_keys.push(c);
                }
                self.last_vn_override_applied = false;
                self.last_en_restored = None;
                let raw_action = if backspaces == 0 && insert_text.is_empty() {
                    SessionAction::Consume
                } else if backspaces == 0
                    && insert_text.len() == c.len_utf8()
                    && insert_text.starts_with(c)
                {
                    SessionAction::PassThrough
                } else {
                    SessionAction::Replace {
                        backspaces,
                        text: insert_text,
                    }
                };
                return self.encode_action_if_needed(&stripped, raw_action);
            }
        } else if !is_word_separator(c) {
            self.tone_stripped_state = None;
        }

        // Standard Telex double-w: single `w` stays `w`, `ww` becomes `ư`, `www` restores `ww`.
        if self.config.input_method == InputMethod::Telex
            && self.config.w2u
            && matches!(c, 'w' | 'W')
        {
            if (self.raw_keys == "w" || self.raw_keys == "W") && self.displayed == self.raw_keys {
                let is_upper = self.raw_keys.starts_with('W');
                let u_str = if is_upper { "Ư" } else { "ư" };
                // Feed native `u`+`w` into the engine so follow-up tones (`wws` -> `ứ`) work.
                self.typing.reset();
                self.typing.key(Key::Char(if is_upper { 'U' } else { 'u' }));
                self.typing.key(Key::Char('w'));
                self.displayed = u_str.to_string();
                self.raw_keys.push(c);
                self.last_en_restored = None;
                self.last_vn_override_applied = false;
                return self.encode_action_if_needed(
                    u_str,
                    SessionAction::Replace {
                        backspaces: 1,
                        text: u_str.to_string(),
                    },
                );
            }
            if self.raw_keys.eq_ignore_ascii_case("ww")
                && (self.displayed == "ư" || self.displayed == "Ư")
            {
                let restored = self.raw_keys.clone();
                self.typing.rebuild(&restored);
                self.displayed = restored.clone();
                self.raw_keys.push(c);
                self.last_en_restored = None;
                self.last_vn_override_applied = false;
                return self.encode_action_if_needed(
                    &restored,
                    SessionAction::Replace {
                        backspaces: 1,
                        text: restored.clone(),
                    },
                );
            }
        }

        let took = self.typing.key(Key::Char(c));
        let commit = self.typing.take_commit();
        let preedit = self.typing.preedit();

        if !took {
            // Engine left the character to the app (e.g., punctuation or non-composing char).
            if !commit.is_empty() {
                let (word, sep) = split_trailing_char(&commit, c);
                let raw_word = if self.raw_keys.is_empty() {
                    word.to_string()
                } else {
                    self.raw_keys.clone()
                };
                // Check learned overrides / free-tone before letting engine restore to raw ASCII.
                let effective_word = self.finished_word(&raw_word, &self.displayed.clone(), word);
                if effective_word.eq_ignore_ascii_case(&raw_word)
                    && raw_word.chars().count() >= 2
                    && raw_word
                        .chars()
                        .last()
                        .is_some_and(|ch| is_tone_key(self.config.input_method, ch))
                {
                    self.last_en_restored = Some((raw_word.clone(), effective_word.clone()));
                } else {
                    self.last_en_restored = None;
                }
                let action = if effective_word != self.displayed {
                    let (backspaces, suffix) =
                        minimal_char_diff_str(&self.displayed, &effective_word);
                    let mut text = String::with_capacity(suffix.len() + c.len_utf8());
                    text.push_str(suffix);
                    text.push(c);
                    SessionAction::Replace { backspaces, text }
                } else {
                    SessionAction::PassThrough
                };
                let action = self.encode_action_if_needed(&effective_word, action);
                self.last_committed_raw = raw_word;
                self.last_committed_displayed = effective_word;
                self.last_committed_suffix.clear();
                self.last_committed_suffix.push(sep.unwrap_or(c));
                self.raw_keys.clear();
                self.displayed.clear();
                self.displayed_encoded.clear();
                self.last_vn_override_applied = false;
                self.tone_stripped_state = None;
                self.raw_locked = false;
                self.en_word_closed = true;
                return action;
            }
            if !self.raw_keys.is_empty() {
                let raw_word = std::mem::take(&mut self.raw_keys);
                let prev_disp = std::mem::take(&mut self.displayed);
                let effective_word = self.finished_word(&raw_word, &prev_disp, &prev_disp);
                let action = if effective_word != prev_disp {
                    let (backspaces, suffix) = minimal_char_diff_str(&prev_disp, &effective_word);
                    let mut text = String::with_capacity(suffix.len() + c.len_utf8());
                    text.push_str(suffix);
                    text.push(c);
                    SessionAction::Replace { backspaces, text }
                } else {
                    SessionAction::PassThrough
                };
                let action = self.encode_action_if_needed(&effective_word, action);
                if effective_word.eq_ignore_ascii_case(&raw_word)
                    && raw_word.chars().count() >= 2
                    && raw_word
                        .chars()
                        .last()
                        .is_some_and(|ch| is_tone_key(self.config.input_method, ch))
                {
                    self.last_en_restored = Some((raw_word.clone(), effective_word.clone()));
                } else {
                    self.last_en_restored = None;
                }
                self.last_committed_raw = raw_word;
                self.last_committed_displayed = effective_word;
                self.last_committed_suffix.clear();
                self.last_committed_suffix.push(c);
                self.displayed_encoded.clear();
                self.last_vn_override_applied = false;
                self.tone_stripped_state = None;
                self.raw_locked = false;
                self.en_word_closed = true;
                return action;
            } else {
                self.displayed.clear();
                self.displayed_encoded.clear();
                self.last_vn_override_applied = false;
                self.tone_stripped_state = None;
                self.raw_locked = false;
            }
            return SessionAction::PassThrough;
        }

        // Compute candidate raw keys for this active word.
        let candidate_raw = if commit.is_empty() {
            let mut r = self.raw_keys.clone();
            if r.chars().count() < MAX_WORD_CHARS {
                r.push(c);
            }
            r
        } else {
            self.typing.raw_text()
        };

        // Handle active word override (e.g. learned "her" -> "hẻ") and free-tone (e.g. "qar" -> "qả").
        if preedit.is_empty() && !commit.is_empty() {
            let (word, sep) = split_trailing_char(&commit, c);
            let raw_word = if self.raw_keys.is_empty() {
                word.to_string()
            } else {
                self.raw_keys.clone()
            };
            let effective_word = self.finished_word(&raw_word, &self.displayed.clone(), word);
            let mut target = effective_word.clone();
            if let Some(ch) = sep {
                target.push(ch);
            }
            let (backspaces, insert_slice) = minimal_char_diff_str(&self.displayed, &target);
            let raw_action = if backspaces == 0 && insert_slice.is_empty() {
                SessionAction::Consume
            } else if backspaces == 0
                && insert_slice.len() == c.len_utf8()
                && insert_slice.starts_with(c)
            {
                SessionAction::PassThrough
            } else {
                SessionAction::Replace {
                    backspaces,
                    text: insert_slice.to_string(),
                }
            };
            let action = self.encode_action_if_needed(&effective_word, raw_action);
            if effective_word.eq_ignore_ascii_case(&raw_word)
                && raw_word.chars().count() >= 2
                && raw_word
                    .chars()
                    .last()
                    .is_some_and(|ch| is_tone_key(self.config.input_method, ch))
            {
                self.last_en_restored = Some((raw_word.clone(), effective_word.clone()));
            } else {
                self.last_en_restored = None;
            }
            self.last_committed_raw = raw_word;
            self.last_committed_displayed = effective_word;
            self.last_committed_suffix.clear();
            if let Some(ch) = sep {
                self.last_committed_suffix.push(ch);
            }
            self.raw_keys.clear();
            self.displayed.clear();
            self.displayed_encoded.clear();
            self.last_vn_override_applied = false;
            self.tone_stripped_state = None;
            self.raw_locked = false;
            self.en_word_closed = !self.last_committed_suffix.is_empty();
            return action;
        }

        // Priority: (1) explicit learned override always wins; (2) free-tone fallback runs only
        // when the underlying Vietnamese engine left the word uncomposed (e.g. `Atus`, `qar`).
        let learned_override = self.lookup_vn_override(&candidate_raw);
        let free_tone_word = if learned_override.is_none()
            && self.config.free_tone
            && commit.is_empty()
            && preedit.eq_ignore_ascii_case(&candidate_raw)
        {
            try_free_tone_compose(
                self.config.input_method,
                &candidate_raw,
                self.config.modern_tone,
                self.config.w2u,
            )
        } else {
            None
        };
        let (backspaces, insert_slice, combined);
        let active_target: String;
        if let Some(ov) = learned_override.as_deref() {
            active_target = ov.to_string();
            (backspaces, insert_slice) = minimal_char_diff_str(&self.displayed, &active_target);
            self.last_vn_override_applied = true;
        } else if let Some(ft) = free_tone_word {
            active_target = ft;
            // Keep `self.typing` untouched so typing past a temporary tone key
            // (`wor` -> `world`, `is` -> `issue`) still lets the engine restore raw ASCII.
            (backspaces, insert_slice) = minimal_char_diff_str(&self.displayed, &active_target);
            self.last_vn_override_applied = true;
        } else if commit.is_empty() {
            (backspaces, insert_slice) = minimal_char_diff_str(&self.displayed, preedit);
            active_target = preedit.to_string();
            self.last_vn_override_applied = false;
        } else {
            combined = format!("{commit}{preedit}");
            (backspaces, insert_slice) = minimal_char_diff_str(&self.displayed, &combined);
            active_target = preedit.to_string();
            self.last_vn_override_applied = false;
        }

        let raw_action = if backspaces == 0 && insert_slice.is_empty() {
            SessionAction::Consume
        } else if backspaces == 0
            && insert_slice.len() == c.len_utf8()
            && insert_slice.starts_with(c)
        {
            SessionAction::PassThrough
        } else {
            SessionAction::Replace {
                backspaces,
                text: insert_slice.to_string(),
            }
        };

        let action = self.encode_action_if_needed(&active_target, raw_action);
        self.displayed = active_target;
        if commit.is_empty() {
            if self.raw_keys.chars().count() < MAX_WORD_CHARS {
                self.raw_keys.push(c);
            }
        } else {
            self.raw_keys.clear();
            if candidate_raw.chars().count() <= MAX_WORD_CHARS {
                self.raw_keys.push_str(&candidate_raw);
            } else {
                self.raw_keys
                    .extend(candidate_raw.chars().take(MAX_WORD_CHARS));
            }
        }

        if self.displayed.eq_ignore_ascii_case(&self.raw_keys)
            && self.raw_keys.chars().count() >= 2
            && self
                .raw_keys
                .chars()
                .last()
                .is_some_and(|ch| is_tone_key(self.config.input_method, ch))
        {
            self.last_en_restored = Some((self.raw_keys.clone(), self.displayed.clone()));
        } else {
            self.last_en_restored = None;
        }

        action
    }

    fn process_backspace(&mut self) -> SessionAction {
        self.tone_stripped_state = None;
        self.raw_locked = false;
        if self.toggled_raw {
            self.typing.reset();
            self.displayed.clear();
            self.displayed_encoded.clear();
            self.raw_keys.clear();
            self.last_vn_override_applied = false;
            self.toggled_raw = false;
            return SessionAction::PassThrough;
        }

        // Backspace after a free-tone/override word (`Atú` -> `At`): pop one displayed char and
        // resync bamboo with the remaining text so subsequent typing stays clean.
        if self.last_vn_override_applied && !self.displayed.is_empty() {
            let mut new_displayed = self.displayed.clone();
            new_displayed.pop();
            if new_displayed.is_empty() {
                self.typing.reset();
            } else {
                self.typing.rebuild(&new_displayed);
            }
            self.displayed = new_displayed.clone();
            self.raw_keys = self.typing.raw_text();
            self.last_vn_override_applied = false;
            return self.encode_action_if_needed(&new_displayed, SessionAction::PassThrough);
        }

        // Remember which tone key is being deleted from a word kept as English: typing the same key
        // again right away means the Vietnamese reading was intended (`her` <BS> `r` -> `hẻ`).
        self.forced_word = None;
        self.tone_retry = if !self.raw_keys.is_empty() {
            (self.displayed == self.raw_keys).then(|| self.raw_keys.clone())
        } else if self.last_committed_suffix.is_empty() {
            self.last_en_restored
                .take()
                .filter(|(raw, _)| *raw == self.last_committed_raw)
                .map(|(raw, _)| raw)
        } else {
            None
        }
        .filter(|raw| self.forced_vietnamese(raw).is_some());

        let prev_displayed = self.displayed.clone();
        let took = self.typing.key(Key::Backspace);
        let commit = self.typing.take_commit();
        let preedit = self.typing.preedit().to_string();

        if !took {
            self.displayed.clear();
            self.displayed_encoded.clear();
            self.raw_keys.clear();
            self.last_vn_override_applied = false;
            if !self.last_committed_suffix.is_empty() {
                self.last_committed_suffix.pop();
                if self.last_committed_suffix.is_empty() {
                    self.en_word_closed = false;
                    self.separator_deleted = true;
                }
            } else if !self.last_committed_raw.is_empty() {
                self.last_committed_raw.pop();
                self.last_committed_displayed.pop();
            }
            return SessionAction::PassThrough;
        }

        let new_displayed = if commit.is_empty() {
            preedit.clone()
        } else {
            format!("{commit}{preedit}")
        };

        let (backspaces, insert_text) = minimal_char_diff(&prev_displayed, &new_displayed);

        self.displayed = preedit.clone();
        self.raw_keys = self.typing.raw_text();
        self.last_vn_override_applied = false;

        let raw_action = if backspaces == 1 && insert_text.is_empty() {
            SessionAction::PassThrough
        } else if backspaces == 0 && insert_text.is_empty() {
            SessionAction::Consume
        } else {
            SessionAction::Replace {
                backspaces,
                text: insert_text,
            }
        };
        self.encode_action_if_needed(&preedit, raw_action)
    }

    fn process_enter(&mut self) -> SessionAction {
        self.toggled_raw = false;
        self.code_token_bypass = false;
        let prev_displayed = self.displayed.clone();
        let prev_raw = self.raw_keys.clone();

        // Never expand macros on Enter inside terminal/code profiles.
        let has_enabled_macro = self
            .config
            .macros
            .iter()
            .any(|m| m.enabled && !m.trigger.trim().is_empty());
        let commit = if self.profile == AppProfile::CodeTerminal
            && has_enabled_macro
            && !prev_raw.is_empty()
        {
            let mut no_macro = Typing::new(&bamboo_settings(&self.config), shared_lists());
            for ch in prev_raw.chars() {
                let _ = no_macro.key(Key::Char(ch));
            }
            let _ = no_macro.key(Key::Enter);
            self.typing.reset();
            no_macro.take_commit()
        } else {
            let _took = self.typing.key(Key::Enter);
            self.typing.take_commit()
        };

        self.displayed.clear();
        self.displayed_encoded.clear();
        self.raw_keys.clear();
        self.last_vn_override_applied = false;
        self.last_en_restored = None;

        if !commit.is_empty() {
            let effective = self.finished_word(&prev_raw, &prev_displayed, &commit);
            self.tone_stripped_state = None;
            self.raw_locked = false;
            self.last_committed_raw = if prev_raw.is_empty() {
                effective.clone()
            } else {
                prev_raw
            };
            self.last_committed_displayed = effective.clone();
            self.last_committed_suffix = "\n".to_string();
            self.en_word_closed = true;

            if effective != prev_displayed {
                let (backspaces, mut text) = minimal_char_diff(&prev_displayed, &effective);
                text.push('\n');
                return self.encode_action_if_needed(
                    &effective,
                    SessionAction::Replace { backspaces, text },
                );
            }
        } else if !prev_raw.is_empty() {
            self.tone_stripped_state = None;
            self.raw_locked = false;
            self.last_committed_raw = prev_raw;
            self.last_committed_displayed = prev_displayed;
            self.last_committed_suffix = "\n".to_string();
            self.en_word_closed = true;
        } else {
            self.tone_stripped_state = None;
            self.raw_locked = false;
        }

        SessionAction::PassThrough
    }

    fn process_tab(&mut self) -> SessionAction {
        self.toggled_raw = false;
        self.code_token_bypass = false;
        self.tone_stripped_state = None;
        self.raw_locked = false;
        let prev_displayed = self.displayed.clone();
        let prev_raw = self.raw_keys.clone();
        let took = self.typing.key(Key::Char('\t'));
        let commit = self.typing.take_commit();
        let preedit = self.typing.preedit().to_string();

        if !took {
            self.displayed.clear();
            self.raw_keys.clear();
            if !commit.is_empty() && commit != prev_displayed {
                let (word, _) = split_trailing_char(&commit, '\t');
                self.last_committed_raw = if prev_raw.is_empty() {
                    word.to_string()
                } else {
                    prev_raw
                };
                self.last_committed_displayed = word.to_string();
                self.last_committed_suffix = "\t".to_string();
                self.en_word_closed = true;
                let (backspaces, mut text) = minimal_char_diff(&prev_displayed, word);
                text.push('\t');
                return SessionAction::Replace { backspaces, text };
            }
            return SessionAction::PassThrough;
        }

        let new_displayed = if commit.is_empty() {
            preedit.clone()
        } else {
            format!("{commit}{preedit}")
        };
        let (backspaces, insert_text) = minimal_char_diff(&prev_displayed, &new_displayed);
        self.displayed = preedit;
        self.raw_keys = self.typing.raw_text();

        if backspaces == 0 && insert_text == "\t" {
            SessionAction::PassThrough
        } else if backspaces == 0 && insert_text.is_empty() {
            SessionAction::Consume
        } else {
            SessionAction::Replace {
                backspaces,
                text: insert_text,
            }
        }
    }
}

fn preview_with_config(config: &AppConfig, raw: &str) -> String {
    TypingSession::preview_sequence(config, raw)
}

#[cfg(test)]
mod tests {
    use super::{KEEP_WORDS, is_listed_word, sorted_lines_contain};

    #[test]
    fn every_kept_word_is_found_in_the_embedded_list() {
        assert!(KEEP_WORDS.lines().is_sorted());
        assert!(
            KEEP_WORDS
                .lines()
                .all(|w| sorted_lines_contain(KEEP_WORDS, w))
        );
        for word in ["", "kas", "nawgn", "zzzzzzzz", "\u{1}"] {
            assert!(!sorted_lines_contain(KEEP_WORDS, word), "{word}");
        }
        // A Windows checkout may end the lines with CRLF.
        for word in ["github", "vim", "zalo"] {
            assert!(
                sorted_lines_contain("github\r\nvim\r\nzalo\r\n", word),
                "{word}"
            );
        }
        assert!(is_listed_word("GitHub") && is_listed_word("windows"));
    }
}
