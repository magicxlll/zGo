//! Hardware-normalized key identifiers and QWERTY/QWERTZ/AZERTY Windows ScanCode mapping.

/// Hardware QWERTY key code (matches XKey/OpenKey internal 0x00..0x35 layout).
pub type KeyCode = u16;

/// Canonical QWERTY physical key code constants.
#[allow(dead_code)]
pub mod keycode {
    use super::KeyCode;

    pub const KEY_A: KeyCode = 0x00;
    pub const KEY_S: KeyCode = 0x01;
    pub const KEY_D: KeyCode = 0x02;
    pub const KEY_F: KeyCode = 0x03;
    pub const KEY_H: KeyCode = 0x04;
    pub const KEY_G: KeyCode = 0x05;
    pub const KEY_Z: KeyCode = 0x06;
    pub const KEY_X: KeyCode = 0x07;
    pub const KEY_C: KeyCode = 0x08;
    pub const KEY_V: KeyCode = 0x09;
    pub const KEY_B: KeyCode = 0x0B;
    pub const KEY_Q: KeyCode = 0x0C;
    pub const KEY_W: KeyCode = 0x0D;
    pub const KEY_E: KeyCode = 0x0E;
    pub const KEY_R: KeyCode = 0x0F;
    pub const KEY_Y: KeyCode = 0x10;
    pub const KEY_T: KeyCode = 0x11;
    pub const KEY_1: KeyCode = 0x12;
    pub const KEY_2: KeyCode = 0x13;
    pub const KEY_3: KeyCode = 0x14;
    pub const KEY_4: KeyCode = 0x15;
    pub const KEY_6: KeyCode = 0x16;
    pub const KEY_5: KeyCode = 0x17;
    pub const KEY_EQUALS: KeyCode = 0x18;
    pub const KEY_9: KeyCode = 0x19;
    pub const KEY_7: KeyCode = 0x1A;
    pub const KEY_MINUS: KeyCode = 0x1B;
    pub const KEY_8: KeyCode = 0x1C;
    pub const KEY_0: KeyCode = 0x1D;
    pub const KEY_RIGHT_BRACKET: KeyCode = 0x1E;
    pub const KEY_O: KeyCode = 0x1F;
    pub const KEY_U: KeyCode = 0x20;
    pub const KEY_LEFT_BRACKET: KeyCode = 0x21;
    pub const KEY_I: KeyCode = 0x22;
    pub const KEY_P: KeyCode = 0x23;
    pub const KEY_RETURN: KeyCode = 0x24;
    pub const KEY_L: KeyCode = 0x25;
    pub const KEY_J: KeyCode = 0x26;
    pub const KEY_QUOTE: KeyCode = 0x27;
    pub const KEY_K: KeyCode = 0x28;
    pub const KEY_SEMICOLON: KeyCode = 0x29;
    pub const KEY_BACKSLASH: KeyCode = 0x2A;
    pub const KEY_COMMA: KeyCode = 0x2B;
    pub const KEY_SLASH: KeyCode = 0x2C;
    pub const KEY_N: KeyCode = 0x2D;
    pub const KEY_M: KeyCode = 0x2E;
    pub const KEY_DOT: KeyCode = 0x2F;
    pub const KEY_TAB: KeyCode = 0x30;
    pub const KEY_SPACE: KeyCode = 0x31;
    pub const KEY_BACKQUOTE: KeyCode = 0x32;
    pub const KEY_BACKSPACE: KeyCode = 0x33;
    pub const KEY_ESCAPE: KeyCode = 0x35;
    pub const KEY_ENTER: KeyCode = 0x4C;
    pub const KEY_LEFT: KeyCode = 0x7B;
    pub const KEY_RIGHT: KeyCode = 0x7C;
    pub const KEY_DOWN: KeyCode = 0x7D;
    pub const KEY_UP: KeyCode = 0x7E;
    pub const KEY_HOME: KeyCode = 0x73;
    pub const KEY_END: KeyCode = 0x77;
    pub const KEY_PAGE_UP: KeyCode = 0x74;
    pub const KEY_PAGE_DOWN: KeyCode = 0x79;
}

use keycode::*;

/// Hardware-normalized key identity (QWERTY-aligned across QWERTY/QWERTZ/AZERTY).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LogicalKey {
    Char(char),
    Backspace,
    Space,
    Enter,
    Tab,
    Escape,
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    ArrowDown,
    Home,
    End,
    PageUp,
    PageDown,
    Unknown(u16),
}

impl LogicalKey {
    /// Converts a Windows PS/2 Set 1 hardware scan code (from TSF `LPARAM >> 16`)
    /// into a QWERTY-aligned `LogicalKey`, ensuring physical-key consistency on
    /// QWERTZ and AZERTY keyboard layouts.
    pub fn from_windows_scancode(scancode: u16, extended: bool, shift: bool) -> Self {
        if extended {
            return match scancode {
                0x1C => Self::Enter,
                0x48 => Self::ArrowUp,
                0x50 => Self::ArrowDown,
                0x4B => Self::ArrowLeft,
                0x4D => Self::ArrowRight,
                0x47 => Self::Home,
                0x4F => Self::End,
                0x49 => Self::PageUp,
                0x51 => Self::PageDown,
                _ => Self::Unknown(scancode | 0xE000),
            };
        }

        let kc = match scancode {
            0x01 => return Self::Escape,
            0x02 => KEY_1,
            0x03 => KEY_2,
            0x04 => KEY_3,
            0x05 => KEY_4,
            0x06 => KEY_5,
            0x07 => KEY_6,
            0x08 => KEY_7,
            0x09 => KEY_8,
            0x0A => KEY_9,
            0x0B => KEY_0,
            0x0C => KEY_MINUS,
            0x0D => KEY_EQUALS,
            0x0E => return Self::Backspace,
            0x0F => return Self::Tab,
            0x10 => KEY_Q,
            0x11 => KEY_W,
            0x12 => KEY_E,
            0x13 => KEY_R,
            0x14 => KEY_T,
            0x15 => KEY_Y,
            0x16 => KEY_U,
            0x17 => KEY_I,
            0x18 => KEY_O,
            0x19 => KEY_P,
            0x1A => KEY_LEFT_BRACKET,
            0x1B => KEY_RIGHT_BRACKET,
            0x1C => return Self::Enter,
            0x1E => KEY_A,
            0x1F => KEY_S,
            0x20 => KEY_D,
            0x21 => KEY_F,
            0x22 => KEY_G,
            0x23 => KEY_H,
            0x24 => KEY_J,
            0x25 => KEY_K,
            0x26 => KEY_L,
            0x27 => KEY_SEMICOLON,
            0x28 => KEY_QUOTE,
            0x29 => KEY_BACKQUOTE,
            0x2B => KEY_BACKSLASH,
            0x2C => KEY_Z,
            0x2D => KEY_X,
            0x2E => KEY_C,
            0x2F => KEY_V,
            0x30 => KEY_B,
            0x31 => KEY_N,
            0x32 => KEY_M,
            0x33 => KEY_COMMA,
            0x34 => KEY_DOT,
            0x35 => KEY_SLASH,
            0x39 => return Self::Space,
            _ => return Self::Unknown(scancode),
        };
        Self::from_keycode(kc, shift)
    }

    /// Converts an internal `KeyCode` + uppercase state into `LogicalKey`.
    pub fn from_keycode(code: KeyCode, shift: bool) -> Self {
        match code {
            KEY_BACKSPACE => Self::Backspace,
            KEY_SPACE => Self::Space,
            KEY_RETURN | KEY_ENTER => Self::Enter,
            KEY_TAB => Self::Tab,
            KEY_ESCAPE => Self::Escape,
            KEY_LEFT => Self::ArrowLeft,
            KEY_RIGHT => Self::ArrowRight,
            KEY_UP => Self::ArrowUp,
            KEY_DOWN => Self::ArrowDown,
            KEY_HOME => Self::Home,
            KEY_END => Self::End,
            KEY_PAGE_UP => Self::PageUp,
            KEY_PAGE_DOWN => Self::PageDown,
            _ => match keycode_to_char(code, shift) {
                Some(ch) => Self::Char(ch),
                None => Self::Unknown(code),
            },
        }
    }

    /// Maps `LogicalKey` to an internal `KeyCode` and optional `is_shifted` flag.
    pub fn to_keycode(&self, event_uppercase: bool) -> Option<(KeyCode, bool)> {
        match *self {
            Self::Backspace => Some((KEY_BACKSPACE, false)),
            Self::Space => Some((KEY_SPACE, false)),
            Self::Enter => Some((KEY_RETURN, false)),
            Self::Tab => Some((KEY_TAB, false)),
            Self::Escape => Some((KEY_ESCAPE, false)),
            Self::ArrowLeft => Some((KEY_LEFT, false)),
            Self::ArrowRight => Some((KEY_RIGHT, false)),
            Self::ArrowUp => Some((KEY_UP, false)),
            Self::ArrowDown => Some((KEY_DOWN, false)),
            Self::Home => Some((KEY_HOME, false)),
            Self::End => Some((KEY_END, false)),
            Self::PageUp => Some((KEY_PAGE_UP, false)),
            Self::PageDown => Some((KEY_PAGE_DOWN, false)),
            Self::Char(ch) => char_to_keycode(ch).map(|(kc, shifted)| {
                let is_upper = if ch.is_ascii_alphabetic() {
                    ch.is_ascii_uppercase() || event_uppercase
                } else {
                    shifted
                };
                (kc, is_upper)
            }),
            Self::Unknown(_) => None,
        }
    }

    /// Whether this key represents a navigation or non-text reset key.
    pub fn is_navigation_key(&self) -> bool {
        matches!(
            self,
            Self::Escape
                | Self::ArrowLeft
                | Self::ArrowRight
                | Self::ArrowUp
                | Self::ArrowDown
                | Self::Home
                | Self::End
                | Self::PageUp
                | Self::PageDown
        )
    }
}

/// Maps a US QWERTY `KeyCode` + shift state to its printable ASCII character.
#[inline]
pub const fn keycode_to_char(code: KeyCode, shift: bool) -> Option<char> {
    let ch = match (code, shift) {
        (KEY_A, false) => 'a',
        (KEY_A, true) => 'A',
        (KEY_B, false) => 'b',
        (KEY_B, true) => 'B',
        (KEY_C, false) => 'c',
        (KEY_C, true) => 'C',
        (KEY_D, false) => 'd',
        (KEY_D, true) => 'D',
        (KEY_E, false) => 'e',
        (KEY_E, true) => 'E',
        (KEY_F, false) => 'f',
        (KEY_F, true) => 'F',
        (KEY_G, false) => 'g',
        (KEY_G, true) => 'G',
        (KEY_H, false) => 'h',
        (KEY_H, true) => 'H',
        (KEY_I, false) => 'i',
        (KEY_I, true) => 'I',
        (KEY_J, false) => 'j',
        (KEY_J, true) => 'J',
        (KEY_K, false) => 'k',
        (KEY_K, true) => 'K',
        (KEY_L, false) => 'l',
        (KEY_L, true) => 'L',
        (KEY_M, false) => 'm',
        (KEY_M, true) => 'M',
        (KEY_N, false) => 'n',
        (KEY_N, true) => 'N',
        (KEY_O, false) => 'o',
        (KEY_O, true) => 'O',
        (KEY_P, false) => 'p',
        (KEY_P, true) => 'P',
        (KEY_Q, false) => 'q',
        (KEY_Q, true) => 'Q',
        (KEY_R, false) => 'r',
        (KEY_R, true) => 'R',
        (KEY_S, false) => 's',
        (KEY_S, true) => 'S',
        (KEY_T, false) => 't',
        (KEY_T, true) => 'T',
        (KEY_U, false) => 'u',
        (KEY_U, true) => 'U',
        (KEY_V, false) => 'v',
        (KEY_V, true) => 'V',
        (KEY_W, false) => 'w',
        (KEY_W, true) => 'W',
        (KEY_X, false) => 'x',
        (KEY_X, true) => 'X',
        (KEY_Y, false) => 'y',
        (KEY_Y, true) => 'Y',
        (KEY_Z, false) => 'z',
        (KEY_Z, true) => 'Z',
        (KEY_0, false) => '0',
        (KEY_0, true) => ')',
        (KEY_1, false) => '1',
        (KEY_1, true) => '!',
        (KEY_2, false) => '2',
        (KEY_2, true) => '@',
        (KEY_3, false) => '3',
        (KEY_3, true) => '#',
        (KEY_4, false) => '4',
        (KEY_4, true) => '$',
        (KEY_5, false) => '5',
        (KEY_5, true) => '%',
        (KEY_6, false) => '6',
        (KEY_6, true) => '^',
        (KEY_7, false) => '7',
        (KEY_7, true) => '&',
        (KEY_8, false) => '8',
        (KEY_8, true) => '*',
        (KEY_9, false) => '9',
        (KEY_9, true) => '(',
        (KEY_SPACE, _) => ' ',
        (KEY_TAB, _) => '\t',
        (KEY_RETURN, _) => '\r',
        (KEY_MINUS, false) => '-',
        (KEY_MINUS, true) => '_',
        (KEY_EQUALS, false) => '=',
        (KEY_EQUALS, true) => '+',
        (KEY_LEFT_BRACKET, false) => '[',
        (KEY_LEFT_BRACKET, true) => '{',
        (KEY_RIGHT_BRACKET, false) => ']',
        (KEY_RIGHT_BRACKET, true) => '}',
        (KEY_BACKSLASH, false) => '\\',
        (KEY_BACKSLASH, true) => '|',
        (KEY_SEMICOLON, false) => ';',
        (KEY_SEMICOLON, true) => ':',
        (KEY_QUOTE, false) => '\'',
        (KEY_QUOTE, true) => '"',
        (KEY_COMMA, false) => ',',
        (KEY_COMMA, true) => '<',
        (KEY_DOT, false) => '.',
        (KEY_DOT, true) => '>',
        (KEY_SLASH, false) => '/',
        (KEY_SLASH, true) => '?',
        (KEY_BACKQUOTE, false) => '`',
        (KEY_BACKQUOTE, true) => '~',
        _ => return None,
    };
    Some(ch)
}

/// Maps an ASCII character (normal or shifted US QWERTY) to `(KeyCode, is_shifted)`.
#[inline]
pub const fn char_to_keycode(ch: char) -> Option<(KeyCode, bool)> {
    match ch {
        'a' => Some((KEY_A, false)),
        'A' => Some((KEY_A, true)),
        'b' => Some((KEY_B, false)),
        'B' => Some((KEY_B, true)),
        'c' => Some((KEY_C, false)),
        'C' => Some((KEY_C, true)),
        'd' => Some((KEY_D, false)),
        'D' => Some((KEY_D, true)),
        'e' => Some((KEY_E, false)),
        'E' => Some((KEY_E, true)),
        'f' => Some((KEY_F, false)),
        'F' => Some((KEY_F, true)),
        'g' => Some((KEY_G, false)),
        'G' => Some((KEY_G, true)),
        'h' => Some((KEY_H, false)),
        'H' => Some((KEY_H, true)),
        'i' => Some((KEY_I, false)),
        'I' => Some((KEY_I, true)),
        'j' => Some((KEY_J, false)),
        'J' => Some((KEY_J, true)),
        'k' => Some((KEY_K, false)),
        'K' => Some((KEY_K, true)),
        'l' => Some((KEY_L, false)),
        'L' => Some((KEY_L, true)),
        'm' => Some((KEY_M, false)),
        'M' => Some((KEY_M, true)),
        'n' => Some((KEY_N, false)),
        'N' => Some((KEY_N, true)),
        'o' => Some((KEY_O, false)),
        'O' => Some((KEY_O, true)),
        'p' => Some((KEY_P, false)),
        'P' => Some((KEY_P, true)),
        'q' => Some((KEY_Q, false)),
        'Q' => Some((KEY_Q, true)),
        'r' => Some((KEY_R, false)),
        'R' => Some((KEY_R, true)),
        's' => Some((KEY_S, false)),
        'S' => Some((KEY_S, true)),
        't' => Some((KEY_T, false)),
        'T' => Some((KEY_T, true)),
        'u' => Some((KEY_U, false)),
        'U' => Some((KEY_U, true)),
        'v' => Some((KEY_V, false)),
        'V' => Some((KEY_V, true)),
        'w' => Some((KEY_W, false)),
        'W' => Some((KEY_W, true)),
        'x' => Some((KEY_X, false)),
        'X' => Some((KEY_X, true)),
        'y' => Some((KEY_Y, false)),
        'Y' => Some((KEY_Y, true)),
        'z' => Some((KEY_Z, false)),
        'Z' => Some((KEY_Z, true)),
        '0' => Some((KEY_0, false)),
        ')' => Some((KEY_0, true)),
        '1' => Some((KEY_1, false)),
        '!' => Some((KEY_1, true)),
        '2' => Some((KEY_2, false)),
        '@' => Some((KEY_2, true)),
        '3' => Some((KEY_3, false)),
        '#' => Some((KEY_3, true)),
        '4' => Some((KEY_4, false)),
        '$' => Some((KEY_4, true)),
        '5' => Some((KEY_5, false)),
        '%' => Some((KEY_5, true)),
        '6' => Some((KEY_6, false)),
        '^' => Some((KEY_6, true)),
        '7' => Some((KEY_7, false)),
        '&' => Some((KEY_7, true)),
        '8' => Some((KEY_8, false)),
        '*' => Some((KEY_8, true)),
        '9' => Some((KEY_9, false)),
        '(' => Some((KEY_9, true)),
        ' ' => Some((KEY_SPACE, false)),
        '\t' => Some((KEY_TAB, false)),
        '\r' | '\n' => Some((KEY_RETURN, false)),
        '-' => Some((KEY_MINUS, false)),
        '_' => Some((KEY_MINUS, true)),
        '=' => Some((KEY_EQUALS, false)),
        '+' => Some((KEY_EQUALS, true)),
        '[' => Some((KEY_LEFT_BRACKET, false)),
        '{' => Some((KEY_LEFT_BRACKET, true)),
        ']' => Some((KEY_RIGHT_BRACKET, false)),
        '}' => Some((KEY_RIGHT_BRACKET, true)),
        '\\' => Some((KEY_BACKSLASH, false)),
        '|' => Some((KEY_BACKSLASH, true)),
        ';' => Some((KEY_SEMICOLON, false)),
        ':' => Some((KEY_SEMICOLON, true)),
        '\'' => Some((KEY_QUOTE, false)),
        '"' => Some((KEY_QUOTE, true)),
        ',' => Some((KEY_COMMA, false)),
        '<' => Some((KEY_COMMA, true)),
        '.' => Some((KEY_DOT, false)),
        '>' => Some((KEY_DOT, true)),
        '/' => Some((KEY_SLASH, false)),
        '?' => Some((KEY_SLASH, true)),
        '`' => Some((KEY_BACKQUOTE, false)),
        '~' => Some((KEY_BACKQUOTE, true)),
        _ => None,
    }
}
