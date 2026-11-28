//! Vietnamese phonetic tables, key-processing masks, and full 5-code-table encodings.

use phf::phf_map;

use crate::keys::{keycode::*, KeyCode};
use crate::types::{
    CodeTable, InputMethod, VNTone, CAPS_MASK, CHAR_IS_SHIFT, CHAR_MASK, MARK1_MASK, MARK2_MASK,
    MARK3_MASK, MARK4_MASK, MARK5_MASK, MARK_MASK, PURE_CHARACTER_MASK, TONEW_MASK, TONE_MASK,
};

pub const MAX_BUFF: usize = 32;

/// Keys treated as word boundaries.
#[inline]
pub fn is_break_code(code: KeyCode, is_shifted: bool) -> bool {
    if is_shifted
        && (is_number_key(code)
            || matches!(
                code,
                KEY_MINUS
                    | KEY_EQUALS
                    | KEY_QUOTE
                    | KEY_BACKQUOTE
                    | KEY_LEFT_BRACKET
                    | KEY_RIGHT_BRACKET
                    | KEY_BACKSLASH
                    | KEY_SEMICOLON
                    | KEY_COMMA
                    | KEY_DOT
                    | KEY_SLASH
            ))
    {
        return true;
    }
    matches!(
        code,
        KEY_ESCAPE
            | KEY_TAB
            | KEY_RETURN
            | KEY_ENTER
            | KEY_SPACE
            | KEY_LEFT
            | KEY_RIGHT
            | KEY_DOWN
            | KEY_UP
            | KEY_COMMA
            | KEY_DOT
            | KEY_SLASH
            | KEY_SEMICOLON
            | KEY_QUOTE
            | KEY_BACKSLASH
            | KEY_MINUS
            | KEY_EQUALS
    )
}

#[inline]
pub fn is_macro_break_code(code: KeyCode, is_shifted: bool) -> bool {
    if is_shifted {
        return true;
    }
    matches!(
        code,
        KEY_ESCAPE
            | KEY_TAB
            | KEY_RETURN
            | KEY_ENTER
            | KEY_SPACE
            | KEY_COMMA
            | KEY_DOT
            | KEY_SLASH
            | KEY_SEMICOLON
            | KEY_QUOTE
            | KEY_BACKSLASH
            | KEY_MINUS
            | KEY_EQUALS
            | KEY_LEFT_BRACKET
            | KEY_RIGHT_BRACKET
            | KEY_BACKQUOTE
    )
}

#[inline]
pub fn is_letter_key(code: KeyCode) -> bool {
    matches!(
        code,
        KEY_A
            | KEY_B
            | KEY_C
            | KEY_D
            | KEY_E
            | KEY_F
            | KEY_G
            | KEY_H
            | KEY_I
            | KEY_J
            | KEY_K
            | KEY_L
            | KEY_M
            | KEY_N
            | KEY_O
            | KEY_P
            | KEY_Q
            | KEY_R
            | KEY_S
            | KEY_T
            | KEY_U
            | KEY_V
            | KEY_W
            | KEY_X
            | KEY_Y
            | KEY_Z
    )
}

#[inline]
pub fn is_number_key(code: KeyCode) -> bool {
    matches!(
        code,
        KEY_1 | KEY_2 | KEY_3 | KEY_4 | KEY_5 | KEY_6 | KEY_7 | KEY_8 | KEY_9 | KEY_0
    )
}

#[inline]
pub fn is_vowel_base_key(code: KeyCode) -> bool {
    matches!(code, KEY_A | KEY_E | KEY_I | KEY_O | KEY_U | KEY_Y)
}

#[inline]
pub fn is_processing_char(method: InputMethod, english_mode: bool, code: KeyCode) -> bool {
    if english_mode {
        return false;
    }
    match method {
        InputMethod::Telex | InputMethod::Adaptive | InputMethod::SimpleTelex2 => {
            is_letter_key(code) || matches!(code, KEY_LEFT_BRACKET | KEY_RIGHT_BRACKET)
        }
        InputMethod::Vni => is_letter_key(code) || is_number_key(code),
        InputMethod::SimpleTelex1 => is_letter_key(code),
    }
}

#[inline]
pub fn is_double_w_allowed(method: InputMethod, code: KeyCode) -> bool {
    match method {
        InputMethod::Telex | InputMethod::Adaptive => {
            matches!(code, KEY_W | KEY_LEFT_BRACKET | KEY_RIGHT_BRACKET)
        }
        InputMethod::Vni => matches!(code, KEY_7 | KEY_8),
        InputMethod::SimpleTelex1 => code == KEY_W,
        InputMethod::SimpleTelex2 => matches!(code, KEY_W | KEY_LEFT_BRACKET | KEY_RIGHT_BRACKET),
    }
}

#[inline]
pub fn quick_telex_pair(code: KeyCode) -> Option<[KeyCode; 2]> {
    match code {
        KEY_C => Some([KEY_C, KEY_H]),
        KEY_G => Some([KEY_G, KEY_I]),
        KEY_K => Some([KEY_K, KEY_H]),
        KEY_N => Some([KEY_N, KEY_G]),
        KEY_Q => Some([KEY_Q, KEY_U]),
        KEY_P => Some([KEY_P, KEY_H]),
        KEY_T => Some([KEY_T, KEY_H]),
        _ => None,
    }
}

#[inline]
pub fn quick_start_consonant_pair(code: KeyCode) -> Option<[KeyCode; 2]> {
    match code {
        KEY_F => Some([KEY_P, KEY_H]),
        KEY_J => Some([KEY_G, KEY_I]),
        KEY_W => Some([KEY_Q, KEY_U]),
        _ => None,
    }
}

#[inline]
pub fn quick_end_consonant_pair(code: KeyCode) -> Option<[KeyCode; 2]> {
    match code {
        KEY_G => Some([KEY_N, KEY_G]),
        KEY_H => Some([KEY_N, KEY_H]),
        KEY_K => Some([KEY_C, KEY_H]),
        _ => None,
    }
}

/// Allowed initial consonant clusters (matched against XKey `consonantTable`).
pub static CONSONANT_TABLE: &[&[KeyCode]] = &[
    &[KEY_D],
    &[KEY_N, KEY_G, KEY_H],
    &[KEY_N, KEY_H],
    &[KEY_N, KEY_G],
    &[KEY_C, KEY_H],
    &[KEY_G, KEY_H],
    &[KEY_K, KEY_H],
    &[KEY_P, KEY_H],
    &[KEY_T, KEY_H],
    &[KEY_T, KEY_R],
    &[KEY_G, KEY_I],
    &[KEY_Q, KEY_U],
    &[KEY_B],
    &[KEY_C],
    &[KEY_G],
    &[KEY_H],
    &[KEY_K],
    &[KEY_L],
    &[KEY_M],
    &[KEY_N],
    &[KEY_P],
    &[KEY_Q],
    &[KEY_R],
    &[KEY_S],
    &[KEY_T],
    &[KEY_V],
    &[KEY_X],
    &[KEY_Z],
    &[KEY_F],
    &[KEY_W],
    &[KEY_J],
];

/// Valid `D` / `Đ` initial sequences.
pub static CONSONANT_D_TABLE: &[&[KeyCode]] = &[
    &[KEY_D],
    &[KEY_D | TONEW_MASK as u16], // handled cleanly via bitmask match
];

/// Allowed coda / final consonant sequences (matched against XKey `endConsonantTable`).
pub static END_CONSONANT_TABLE: &[&[KeyCode]] = &[
    &[KEY_T],
    &[KEY_P],
    &[KEY_C],
    &[KEY_N],
    &[KEY_M],
    &[KEY_N, KEY_G],
    &[KEY_N, KEY_H],
    &[KEY_C, KEY_H],
];

/// Legal Vietnamese vowel combinations keyed by first vowel (plain base `KeyCode`),
/// exact port of `VietnameseData.vowelCombineData` (`first -> Vec<[KeyCode; ...]>`,
/// using encoded bitmasks for circumflex/horn/breve requirements where specified).
pub static VOWEL_COMBINE_DATA: &[(KeyCode, &[&[u32]])] = &[
    (
        KEY_A,
        &[
            &[KEY_A as u32, KEY_I as u32],
            &[KEY_A as u32, KEY_O as u32],
            &[KEY_A as u32, KEY_U as u32],
            &[KEY_A as u32, KEY_Y as u32],
            &[KEY_A as u32 | TONE_MASK, KEY_U as u32],
            &[KEY_A as u32 | TONE_MASK, KEY_Y as u32],
        ],
    ),
    (
        KEY_E,
        &[
            &[KEY_E as u32, KEY_O as u32],
            &[KEY_E as u32 | TONE_MASK, KEY_U as u32],
        ],
    ),
    (
        KEY_I,
        &[
            &[KEY_I as u32, KEY_A as u32],
            &[KEY_I as u32, KEY_E as u32 | TONE_MASK],
            &[KEY_I as u32, KEY_E as u32 | TONE_MASK, KEY_U as u32],
            &[KEY_I as u32, KEY_U as u32],
        ],
    ),
    (
        KEY_O,
        &[
            &[KEY_O as u32, KEY_A as u32],
            &[KEY_O as u32, KEY_A as u32, KEY_I as u32],
            &[KEY_O as u32, KEY_A as u32, KEY_O as u32],
            &[KEY_O as u32, KEY_A as u32, KEY_Y as u32],
            &[KEY_O as u32, KEY_A as u32 | TONEW_MASK],
            &[KEY_O as u32, KEY_E as u32],
            &[KEY_O as u32, KEY_E as u32, KEY_O as u32],
            &[KEY_O as u32, KEY_I as u32],
            &[KEY_O as u32 | TONE_MASK, KEY_I as u32],
            &[KEY_O as u32 | TONEW_MASK, KEY_I as u32],
            &[KEY_O as u32, KEY_O as u32],
        ],
    ),
    (
        KEY_U,
        &[
            &[KEY_U as u32, KEY_A as u32],
            &[KEY_U as u32, KEY_A as u32 | TONE_MASK],
            &[KEY_U as u32, KEY_A as u32 | TONE_MASK, KEY_Y as u32],
            &[KEY_U as u32, KEY_E as u32 | TONE_MASK],
            &[KEY_U as u32, KEY_I as u32],
            &[KEY_U as u32, KEY_O as u32 | TONE_MASK],
            &[KEY_U as u32, KEY_O as u32 | TONEW_MASK],
            &[KEY_U as u32 | TONEW_MASK, KEY_A as u32],
            &[KEY_U as u32 | TONEW_MASK, KEY_I as u32],
            &[KEY_U as u32 | TONEW_MASK, KEY_O as u32 | TONEW_MASK],
            &[
                KEY_U as u32 | TONEW_MASK,
                KEY_O as u32 | TONEW_MASK,
                KEY_I as u32,
            ],
            &[
                KEY_U as u32 | TONEW_MASK,
                KEY_O as u32 | TONEW_MASK,
                KEY_U as u32,
            ],
            &[KEY_U as u32 | TONEW_MASK, KEY_U as u32],
            &[KEY_U as u32, KEY_Y as u32],
            &[KEY_U as u32, KEY_Y as u32, KEY_A as u32],
            &[KEY_U as u32, KEY_Y as u32, KEY_E as u32 | TONE_MASK],
            &[KEY_U as u32, KEY_Y as u32, KEY_U as u32],
        ],
    ),
    (
        KEY_Y,
        &[
            &[KEY_Y as u32, KEY_E as u32 | TONE_MASK],
            &[KEY_Y as u32, KEY_E as u32 | TONE_MASK, KEY_U as u32],
        ],
    ),
];

/// Precomposed Unicode vowel matrix `[base][tone_idx]` where `tone_idx` is `0..=5`
/// (`None, Acute, Grave, HookAbove, Tilde, DotBelow`).
/// Each `UnicodeVowelEntry` stores lowercase `(lower, upper)`.
#[derive(Clone, Copy)]
pub struct CharPair {
    pub lower: char,
    pub upper: char,
}

const fn cp(lower: char, upper: char) -> CharPair {
    CharPair { lower, upper }
}

// 12 Vietnamese base vowels:
// 0: a, 1: â, 2: ă, 3: e, 4: ê, 5: i, 6: o, 7: ô, 8: ơ, 9: u, 10: ư, 11: y
pub static UNICODE_VOWELS: [[CharPair; 6]; 12] = [
    // a
    [
        cp('a', 'A'),
        cp('á', 'Á'),
        cp('à', 'À'),
        cp('ả', 'Ả'),
        cp('ã', 'Ã'),
        cp('ạ', 'Ạ'),
    ],
    // â
    [
        cp('â', 'Â'),
        cp('ấ', 'Ấ'),
        cp('ầ', 'Ầ'),
        cp('ẩ', 'Ẩ'),
        cp('ẫ', 'Ẫ'),
        cp('ậ', 'Ậ'),
    ],
    // ă
    [
        cp('ă', 'Ă'),
        cp('ắ', 'Ắ'),
        cp('ằ', 'Ằ'),
        cp('ẳ', 'Ẳ'),
        cp('ẵ', 'Ẵ'),
        cp('ặ', 'Ặ'),
    ],
    // e
    [
        cp('e', 'E'),
        cp('é', 'É'),
        cp('è', 'È'),
        cp('ẻ', 'Ẻ'),
        cp('ẽ', 'Ẽ'),
        cp('ẹ', 'Ẹ'),
    ],
    // ê
    [
        cp('ê', 'Ê'),
        cp('ế', 'Ế'),
        cp('ề', 'Ề'),
        cp('ể', 'Ể'),
        cp('ễ', 'Ễ'),
        cp('ệ', 'Ệ'),
    ],
    // i
    [
        cp('i', 'I'),
        cp('í', 'Í'),
        cp('ì', 'Ì'),
        cp('ỉ', 'Ỉ'),
        cp('ĩ', 'Ĩ'),
        cp('ị', 'Ị'),
    ],
    // o
    [
        cp('o', 'O'),
        cp('ó', 'Ó'),
        cp('ò', 'Ò'),
        cp('ỏ', 'Ỏ'),
        cp('õ', 'Õ'),
        cp('ọ', 'Ọ'),
    ],
    // ô
    [
        cp('ô', 'Ô'),
        cp('ố', 'Ố'),
        cp('ồ', 'Ồ'),
        cp('ổ', 'Ổ'),
        cp('ỗ', 'Ỗ'),
        cp('ộ', 'Ộ'),
    ],
    // ơ
    [
        cp('ơ', 'Ơ'),
        cp('ớ', 'Ớ'),
        cp('ờ', 'Ờ'),
        cp('ở', 'Ở'),
        cp('ỡ', 'Ỡ'),
        cp('ợ', 'Ợ'),
    ],
    // u
    [
        cp('u', 'U'),
        cp('ú', 'Ú'),
        cp('ù', 'Ù'),
        cp('ủ', 'Ủ'),
        cp('ũ', 'Ũ'),
        cp('ụ', 'Ụ'),
    ],
    // ư
    [
        cp('ư', 'Ư'),
        cp('ứ', 'Ứ'),
        cp('ừ', 'Ừ'),
        cp('ử', 'Ử'),
        cp('ữ', 'Ữ'),
        cp('ự', 'Ự'),
    ],
    // y
    [
        cp('y', 'Y'),
        cp('ý', 'Ý'),
        cp('ỳ', 'Ỳ'),
        cp('ỷ', 'Ỷ'),
        cp('ỹ', 'Ỹ'),
        cp('ỵ', 'Ỵ'),
    ],
];

/// Base vowel index `0..12` for `(keycode, has_tone, has_tonew)`.
#[inline]
pub const fn vowel_slot(code: KeyCode, has_tone: bool, has_tonew: bool) -> Option<usize> {
    match (code, has_tone, has_tonew) {
        (KEY_A, false, false) => Some(0),
        (KEY_A, true, false) => Some(1),
        (KEY_A, false, true) => Some(2),
        (KEY_E, false, false) => Some(3),
        (KEY_E, true, false) => Some(4),
        (KEY_I, false, false) => Some(5),
        (KEY_O, false, false) => Some(6),
        (KEY_O, true, false) => Some(7),
        (KEY_O, false, true) => Some(8),
        (KEY_U, false, false) => Some(9),
        (KEY_U, false, true) => Some(10),
        (KEY_Y, false, false) => Some(11),
        _ => None,
    }
}

/// Combining tone mark Unicode codepoints (`None, Acute, Grave, HookAbove, Tilde, DotBelow`).
#[inline]
pub const fn unicode_combining_tone(tone: VNTone) -> Option<char> {
    match tone {
        VNTone::None => None,
        VNTone::Acute => Some('\u{0301}'),
        VNTone::Grave => Some('\u{0300}'),
        VNTone::HookAbove => Some('\u{0309}'),
        VNTone::Tilde => Some('\u{0303}'),
        VNTone::DotBelow => Some('\u{0323}'),
    }
}

/// CP1258 combining tone mark codepoints (`U+0301`, `U+0300`, `U+0309`, `U+0303`, `U+0323`).
/// Note: in CP1258, `â/ă/ê/ô/ơ/ư/đ` are precomposed base letters, while tones combine after them.
#[inline]
pub const fn cp1258_combining_tone(tone: VNTone) -> Option<char> {
    unicode_combining_tone(tone)
}

/// TCVN3 (ABC) strings for the 12 vowels x 6 tones (lower, upper).
/// Note: In standard TCVN3, lowercase uses single bytes from Latin-1/Windows-1252 extensions
/// (or mapped Unicode codepoints in UTF-8 representation matching XKey `tcvn3CodeTable`).
pub static TCVN3_VOWELS: [[(&str, &str); 6]; 12] = [
    // a
    [
        ("a", "A"),
        ("\u{00B8}", "\u{00B8}"),
        ("\u{00B5}", "\u{00B5}"),
        ("\u{00B6}", "\u{00B6}"),
        ("\u{00B7}", "\u{00B7}"),
        ("\u{00B9}", "\u{00B9}"),
    ],
    // â
    [
        ("\u{00A9}", "\u{00A2}"),
        ("\u{00CA}", "\u{00CA}"),
        ("\u{00C7}", "\u{00C7}"),
        ("\u{00C8}", "\u{00C8}"),
        ("\u{00C9}", "\u{00C9}"),
        ("\u{00CB}", "\u{00CB}"),
    ],
    // ă
    [
        ("\u{00A8}", "\u{00A1}"),
        ("\u{00BE}", "\u{00BE}"),
        ("\u{00BB}", "\u{00BB}"),
        ("\u{00BC}", "\u{00BC}"),
        ("\u{00BD}", "\u{00BD}"),
        ("\u{00C6}", "\u{00C6}"),
    ],
    // e
    [
        ("e", "E"),
        ("\u{00D0}", "\u{00D0}"),
        ("\u{00CC}", "\u{00CC}"),
        ("\u{00CE}", "\u{00CE}"),
        ("\u{00CF}", "\u{00CF}"),
        ("\u{00D1}", "\u{00D1}"),
    ],
    // ê
    [
        ("\u{00AA}", "\u{00A3}"),
        ("\u{00D5}", "\u{00D5}"),
        ("\u{00D2}", "\u{00D2}"),
        ("\u{00D3}", "\u{00D3}"),
        ("\u{00D4}", "\u{00D4}"),
        ("\u{00D6}", "\u{00D6}"),
    ],
    // i
    [
        ("i", "I"),
        ("\u{00DD}", "\u{00DD}"),
        ("\u{00D7}", "\u{00D7}"),
        ("\u{00D8}", "\u{00D8}"),
        ("\u{00DC}", "\u{00DC}"),
        ("\u{00DE}", "\u{00DE}"),
    ],
    // o
    [
        ("o", "O"),
        ("\u{00E3}", "\u{00E3}"),
        ("\u{00DF}", "\u{00DF}"),
        ("\u{00E1}", "\u{00E1}"),
        ("\u{00E2}", "\u{00E2}"),
        ("\u{00E4}", "\u{00E4}"),
    ],
    // ô
    [
        ("\u{00AB}", "\u{00A4}"),
        ("\u{00E8}", "\u{00E8}"),
        ("\u{00E5}", "\u{00E5}"),
        ("\u{00E6}", "\u{00E6}"),
        ("\u{00E7}", "\u{00E7}"),
        ("\u{00E9}", "\u{00E9}"),
    ],
    // ơ
    [
        ("\u{00AC}", "\u{00A5}"),
        ("\u{00ED}", "\u{00ED}"),
        ("\u{00EA}", "\u{00EA}"),
        ("\u{00EB}", "\u{00EB}"),
        ("\u{00EC}", "\u{00EC}"),
        ("\u{00EE}", "\u{00EE}"),
    ],
    // u
    [
        ("u", "U"),
        ("\u{00F3}", "\u{00F3}"),
        ("\u{00EF}", "\u{00EF}"),
        ("\u{00F1}", "\u{00F1}"),
        ("\u{00F2}", "\u{00F2}"),
        ("\u{00F4}", "\u{00F4}"),
    ],
    // ư
    [
        ("\u{00AD}", "\u{00A6}"),
        ("\u{00F8}", "\u{00F8}"),
        ("\u{00F5}", "\u{00F5}"),
        ("\u{00F6}", "\u{00F6}"),
        ("\u{00F7}", "\u{00F7}"),
        ("\u{00F9}", "\u{00F9}"),
    ],
    // y
    [
        ("y", "Y"),
        ("\u{00FD}", "\u{00FD}"),
        ("\u{00FA}", "\u{00FA}"),
        ("\u{00FB}", "\u{00FB}"),
        ("\u{00FC}", "\u{00FC}"),
        ("\u{00FE}", "\u{00FE}"),
    ],
];

/// VNI Windows 2-byte/1-byte strings for 12 vowels x 6 tones (lower, upper).
/// Matches standard VNI-Windows (from XKey `VietnameseData.vniWindowsCodeTable`).
pub static VNI_WINDOWS_VOWELS: [[(&str, &str); 6]; 12] = [
    // a
    [
        ("a", "A"),
        ("a\u{00F9}", "A\u{00D9}"),
        ("a\u{00F8}", "A\u{00D8}"),
        ("a\u{00FB}", "A\u{00DB}"),
        ("a\u{00F5}", "A\u{00D5}"),
        ("a\u{00EF}", "A\u{00CF}"),
    ],
    // â
    [
        ("a\u{00E2}", "A\u{00C2}"),
        ("a\u{00E1}", "A\u{00C1}"),
        ("a\u{00E0}", "A\u{00C0}"),
        ("a\u{00E5}", "A\u{00C5}"),
        ("a\u{00E3}", "A\u{00C3}"),
        ("a\u{00E4}", "A\u{00C4}"),
    ],
    // ă
    [
        ("a\u{00EA}", "A\u{00CA}"),
        ("a\u{00E9}", "A\u{00C9}"),
        ("a\u{00E8}", "A\u{00C8}"),
        ("a\u{00FA}", "A\u{00DA}"),
        ("a\u{00FC}", "A\u{00DC}"),
        ("a\u{00EB}", "A\u{00CB}"),
    ],
    // e
    [
        ("e", "E"),
        ("e\u{00F9}", "E\u{00D9}"),
        ("e\u{00F8}", "E\u{00D8}"),
        ("e\u{00FB}", "E\u{00DB}"),
        ("e\u{00F5}", "E\u{00D5}"),
        ("e\u{00EF}", "E\u{00CF}"),
    ],
    // ê
    [
        ("e\u{00E2}", "E\u{00C2}"),
        ("e\u{00E1}", "E\u{00C1}"),
        ("e\u{00E0}", "E\u{00C0}"),
        ("e\u{00E5}", "E\u{00C5}"),
        ("e\u{00E3}", "E\u{00C3}"),
        ("e\u{00E4}", "E\u{00C4}"),
    ],
    // i
    [
        ("i", "I"),
        ("i\u{00ED}", "I\u{00CD}"),
        ("i\u{00EC}", "I\u{00CC}"),
        ("i\u{00E6}", "I\u{00C6}"),
        ("i\u{00F3}", "I\u{00D3}"),
        ("i\u{00F2}", "I\u{00D2}"),
    ],
    // o
    [
        ("o", "O"),
        ("o\u{00F9}", "O\u{00D9}"),
        ("o\u{00F8}", "O\u{00D8}"),
        ("o\u{00FB}", "O\u{00DB}"),
        ("o\u{00F5}", "O\u{00D5}"),
        ("o\u{00EF}", "O\u{00CF}"),
    ],
    // ô
    [
        ("o\u{00E2}", "O\u{00C2}"),
        ("o\u{00E1}", "O\u{00C1}"),
        ("o\u{00E0}", "O\u{00C0}"),
        ("o\u{00E5}", "O\u{00C5}"),
        ("o\u{00E3}", "O\u{00C3}"),
        ("o\u{00E4}", "O\u{00C4}"),
    ],
    // ơ
    [
        ("\u{00F4}", "\u{00D4}"),
        ("\u{00F4}\u{00F9}", "\u{00D4}\u{00D9}"),
        ("\u{00F4}\u{00F8}", "\u{00D4}\u{00D8}"),
        ("\u{00F4}\u{00FB}", "\u{00D4}\u{00DB}"),
        ("\u{00F4}\u{00F5}", "\u{00D4}\u{00D5}"),
        ("\u{00F4}\u{00EF}", "\u{00D4}\u{00CF}"),
    ],
    // u
    [
        ("u", "U"),
        ("u\u{00F9}", "U\u{00D9}"),
        ("u\u{00F8}", "U\u{00D8}"),
        ("u\u{00FB}", "U\u{00DB}"),
        ("u\u{00F5}", "U\u{00D5}"),
        ("u\u{00EF}", "U\u{00CF}"),
    ],
    // ư
    [
        ("\u{00F6}", "\u{00D6}"),
        ("\u{00F6}\u{00F9}", "\u{00D6}\u{00D9}"),
        ("\u{00F6}\u{00F8}", "\u{00D6}\u{00D8}"),
        ("\u{00F6}\u{00FB}", "\u{00D6}\u{00DB}"),
        ("\u{00F6}\u{00F5}", "\u{00D6}\u{00D5}"),
        ("\u{00F6}\u{00EF}", "\u{00D6}\u{00CF}"),
    ],
    // y
    [
        ("y", "Y"),
        ("y\u{00F9}", "Y\u{00D9}"),
        ("y\u{00F8}", "Y\u{00D8}"),
        ("y\u{00FB}", "Y\u{00DB}"),
        ("y\u{00F5}", "Y\u{00D5}"),
        ("y\u{00EF}", "Y\u{00CF}"),
    ],
];

/// Reverse PHF map from every precomposed Vietnamese Unicode char to `(vowel_slot, tone_idx, is_upper)`.
pub static UNICODE_TO_VOWEL_INFO: phf::Map<char, (u8, u8, bool)> = phf_map! {
    // a
    'a' => (0, 0, false), 'A' => (0, 0, true),
    'á' => (0, 1, false), 'Á' => (0, 1, true),
    'à' => (0, 2, false), 'À' => (0, 2, true),
    'ả' => (0, 3, false), 'Ả' => (0, 3, true),
    'ã' => (0, 4, false), 'Ã' => (0, 4, true),
    'ạ' => (0, 5, false), 'Ạ' => (0, 5, true),
    // â
    'â' => (1, 0, false), 'Â' => (1, 0, true),
    'ấ' => (1, 1, false), 'Ấ' => (1, 1, true),
    'ầ' => (1, 2, false), 'Ầ' => (1, 2, true),
    'ẩ' => (1, 3, false), 'Ẩ' => (1, 3, true),
    'ẫ' => (1, 4, false), 'Ẫ' => (1, 4, true),
    'ậ' => (1, 5, false), 'Ậ' => (1, 5, true),
    // ă
    'ă' => (2, 0, false), 'Ă' => (2, 0, true),
    'ắ' => (2, 1, false), 'Ắ' => (2, 1, true),
    'ằ' => (2, 2, false), 'Ằ' => (2, 2, true),
    'ẳ' => (2, 3, false), 'Ẳ' => (2, 3, true),
    'ẵ' => (2, 4, false), 'Ẵ' => (2, 4, true),
    'ặ' => (2, 5, false), 'Ặ' => (2, 5, true),
    // e
    'e' => (3, 0, false), 'E' => (3, 0, true),
    'é' => (3, 1, false), 'É' => (3, 1, true),
    'è' => (3, 2, false), 'È' => (3, 2, true),
    'ẻ' => (3, 3, false), 'Ẻ' => (3, 3, true),
    'ẽ' => (3, 4, false), 'Ẽ' => (3, 4, true),
    'ẹ' => (3, 5, false), 'Ẹ' => (3, 5, true),
    // ê
    'ê' => (4, 0, false), 'Ê' => (4, 0, true),
    'ế' => (4, 1, false), 'Ế' => (4, 1, true),
    'ề' => (4, 2, false), 'Ề' => (4, 2, true),
    'ể' => (4, 3, false), 'Ể' => (4, 3, true),
    'ễ' => (4, 4, false), 'Ễ' => (4, 4, true),
    'ệ' => (4, 5, false), 'Ệ' => (4, 5, true),
    // i
    'i' => (5, 0, false), 'I' => (5, 0, true),
    'í' => (5, 1, false), 'Í' => (5, 1, true),
    'ì' => (5, 2, false), 'Ì' => (5, 2, true),
    'ỉ' => (5, 3, false), 'Ỉ' => (5, 3, true),
    'ĩ' => (5, 4, false), 'Ĩ' => (5, 4, true),
    'ị' => (5, 5, false), 'Ị' => (5, 5, true),
    // o
    'o' => (6, 0, false), 'O' => (6, 0, true),
    'ó' => (6, 1, false), 'Ó' => (6, 1, true),
    'ò' => (6, 2, false), 'Ò' => (6, 2, true),
    'ỏ' => (6, 3, false), 'Ỏ' => (6, 3, true),
    'õ' => (6, 4, false), 'Õ' => (6, 4, true),
    'ọ' => (6, 5, false), 'Ọ' => (6, 5, true),
    // ô
    'ô' => (7, 0, false), 'Ô' => (7, 0, true),
    'ố' => (7, 1, false), 'Ố' => (7, 1, true),
    'ồ' => (7, 2, false), 'Ồ' => (7, 2, true),
    'ổ' => (7, 3, false), 'Ổ' => (7, 3, true),
    'ỗ' => (7, 4, false), 'Ỗ' => (7, 4, true),
    'ộ' => (7, 5, false), 'Ộ' => (7, 5, true),
    // ơ
    'ơ' => (8, 0, false), 'Ơ' => (8, 0, true),
    'ớ' => (8, 1, false), 'Ớ' => (8, 1, true),
    'ờ' => (8, 2, false), 'Ờ' => (8, 2, true),
    'ở' => (8, 3, false), 'Ở' => (8, 3, true),
    'ỡ' => (8, 4, false), 'Ỡ' => (8, 4, true),
    'ợ' => (8, 5, false), 'Ợ' => (8, 5, true),
    // u
    'u' => (9, 0, false), 'U' => (9, 0, true),
    'ú' => (9, 1, false), 'Ú' => (9, 1, true),
    'ù' => (9, 2, false), 'Ù' => (9, 2, true),
    'ủ' => (9, 3, false), 'Ủ' => (9, 3, true),
    'ũ' => (9, 4, false), 'Ũ' => (9, 4, true),
    'ụ' => (9, 5, false), 'Ụ' => (9, 5, true),
    // ư
    'ư' => (10, 0, false), 'Ư' => (10, 0, true),
    'ứ' => (10, 1, false), 'Ứ' => (10, 1, true),
    'ừ' => (10, 2, false), 'Ừ' => (10, 2, true),
    'ử' => (10, 3, false), 'Ử' => (10, 3, true),
    'ữ' => (10, 4, false), 'Ữ' => (10, 4, true),
    'ự' => (10, 5, false), 'Ự' => (10, 5, true),
    // y
    'y' => (11, 0, false), 'Y' => (11, 0, true),
    'ý' => (11, 1, false), 'Ý' => (11, 1, true),
    'ỳ' => (11, 2, false), 'Ỳ' => (11, 2, true),
    'ỷ' => (11, 3, false), 'Ỷ' => (11, 3, true),
    'ỹ' => (11, 4, false), 'Ỹ' => (11, 4, true),
    'ỵ' => (11, 5, false), 'Ỵ' => (11, 5, true),
};

/// Encodes a packed 32-bit character entry into the target `CodeTable`, writing directly into `out`.
pub fn push_encoded_char(out: &mut String, entry: u32, code_table: CodeTable) {
    let base = (entry & CHAR_MASK) as KeyCode;
    let is_caps = (entry & CAPS_MASK) != 0;
    let is_shifted = (entry & CHAR_IS_SHIFT) != 0;

    if (entry & PURE_CHARACTER_MASK) != 0 {
        if let Some(ch) = crate::keys::keycode_to_char(base, is_shifted || is_caps) {
            out.push(ch);
        }
        return;
    }

    // Check Đ / đ
    if base == KEY_D && (entry & TONEW_MASK) != 0 {
        match code_table {
            CodeTable::Unicode | CodeTable::UnicodeCompound | CodeTable::Cp1258 => {
                out.push(if is_caps { 'Đ' } else { 'đ' });
            }
            CodeTable::Tcvn3 => {
                out.push(if is_caps { '\u{00A7}' } else { '\u{00AE}' });
            }
            CodeTable::VniWindows => {
                out.push(if is_caps { '\u{00D1}' } else { '\u{00F1}' });
            }
        }
        return;
    }

    let has_tone = (entry & TONE_MASK) != 0;
    let has_tonew = (entry & TONEW_MASK) != 0;
    let tone = VNTone::from_mark_mask(entry);
    let tone_idx = tone.index();

    if let Some(slot) = vowel_slot(base, has_tone, has_tonew) {
        match code_table {
            CodeTable::Unicode => {
                let pair = UNICODE_VOWELS[slot][tone_idx];
                out.push(if is_caps { pair.upper } else { pair.lower });
            }
            CodeTable::UnicodeCompound => {
                // Base vowel with circumflex/horn/breve (tone 0), followed by combining tone mark.
                let pair = UNICODE_VOWELS[slot][0];
                out.push(if is_caps { pair.upper } else { pair.lower });
                if let Some(comb) = unicode_combining_tone(tone) {
                    out.push(comb);
                }
            }
            CodeTable::Tcvn3 => {
                let (lo, hi) = TCVN3_VOWELS[slot][tone_idx];
                out.push_str(if is_caps { hi } else { lo });
            }
            CodeTable::VniWindows => {
                let (lo, hi) = VNI_WINDOWS_VOWELS[slot][tone_idx];
                out.push_str(if is_caps { hi } else { lo });
            }
            CodeTable::Cp1258 => {
                // Precomposed base vowel (â/ă/ê/ô/ơ/ư), followed by combining tone mark.
                let pair = UNICODE_VOWELS[slot][0];
                out.push(if is_caps { pair.upper } else { pair.lower });
                if let Some(comb) = cp1258_combining_tone(tone) {
                    out.push(comb);
                }
            }
        }
        return;
    }

    // Fallback: plain ASCII character
    if let Some(ch) = crate::keys::keycode_to_char(base, is_shifted || is_caps) {
        out.push(ch);
    }
}

/// Converts a sequence of packed `u32` entries to a UTF-8 `String` in `code_table`.
pub fn encode_word(entries: &[u32], code_table: CodeTable) -> String {
    let mut out = String::with_capacity(entries.len() * 2);
    for &e in entries {
        push_encoded_char(&mut out, e, code_table);
    }
    out
}

/// Strips tone mark bits from an entry.
#[inline]
pub const fn without_mark(entry: u32) -> u32 {
    entry & !MARK_MASK
}

/// Masks a base keyCode + caps from an entry.
#[inline]
pub const fn base_keycode(entry: u32) -> KeyCode {
    (entry & CHAR_MASK) as KeyCode
}

#[inline]
pub const fn tone_from_mark_index(mark_mask: u32) -> VNTone {
    match mark_mask {
        MARK1_MASK => VNTone::Acute,
        MARK2_MASK => VNTone::Grave,
        MARK3_MASK => VNTone::HookAbove,
        MARK4_MASK => VNTone::Tilde,
        MARK5_MASK => VNTone::DotBelow,
        _ => VNTone::None,
    }
}
