//! Vietnamese vowel sequence validation and tone placement (`VowelSequenceValidator.swift` parity).

use crate::keys::{keycode::*, KeyCode};
use crate::types::{TONEW_MASK, TONE_MASK};

/// Compact enum representing base + vowel diacritic (no tone mark) for stack matching.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum VowelKind {
    A,
    ACircumflex,
    ABreve,
    E,
    ECircumflex,
    I,
    O,
    OCircumflex,
    OHorn,
    U,
    UHorn,
    Y,
}

impl VowelKind {
    #[inline]
    pub const fn from_typed_data(typed_data: u32) -> Option<Self> {
        let base = (typed_data & 0xFFFF) as KeyCode;
        let has_tone = (typed_data & TONE_MASK) != 0;
        let has_tone_w = (typed_data & TONEW_MASK) != 0;
        match (base, has_tone, has_tone_w) {
            (KEY_A, false, false) => Some(Self::A),
            (KEY_A, true, false) => Some(Self::ACircumflex),
            (KEY_A, false, true) => Some(Self::ABreve),
            (KEY_E, false, false) => Some(Self::E),
            (KEY_E, true, false) => Some(Self::ECircumflex),
            (KEY_I, false, false) => Some(Self::I),
            (KEY_O, false, false) => Some(Self::O),
            (KEY_O, true, false) => Some(Self::OCircumflex),
            (KEY_O, false, true) => Some(Self::OHorn),
            (KEY_U, false, false) => Some(Self::U),
            (KEY_U, false, true) => Some(Self::UHorn),
            (KEY_Y, false, false) => Some(Self::Y),
            _ => None,
        }
    }

    #[inline]
    pub const fn has_circumflex(self) -> bool {
        matches!(
            self,
            Self::ACircumflex | Self::ECircumflex | Self::OCircumflex
        )
    }

    #[inline]
    pub const fn has_horn(self) -> bool {
        matches!(self, Self::OHorn | Self::UHorn)
    }
}

/// Simplified initial consonant identity used in tone placement rules (`gi`, `qu`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InitialConsonantTag {
    Gi,
    Qu,
    Other,
}

use VowelKind::*;

const COMPLETE_2: &[[VowelKind; 2]] = &[
    [A, I],
    [A, O],
    [A, U],
    [A, Y],
    [E, O],
    [I, A],
    [I, U],
    [O, I],
    [U, A],
    [U, I],
    [Y, A],
    [Y, U],
    [O, ABreve],
    [ACircumflex, U],
    [ACircumflex, Y],
    [ECircumflex, U],
    [I, ECircumflex],
    [OCircumflex, I],
    [U, ACircumflex],
    [U, ECircumflex],
    [U, OCircumflex],
    [Y, ECircumflex],
    [OHorn, I],
    [U, OHorn],
    [U, Y],
    [UHorn, A],
    [UHorn, I],
    [UHorn, U],
    [UHorn, OHorn],
];

const INCOMPLETE_2: &[[VowelKind; 2]] =
    &[[E, U], [I, E], [U, E], [U, O], [U, U], [Y, E], [UHorn, O]];

const WITH_CONSONANT_SUFFIX_2: &[[VowelKind; 2]] = &[
    [O, A],
    [O, ABreve],
    [O, E],
    [U, A],
    [U, ACircumflex],
    [U, E],
    [U, ECircumflex],
    [U, O],
    [U, OCircumflex],
    [U, OHorn],
    [U, Y],
    [I, E],
    [I, ECircumflex],
    [Y, E],
    [Y, ECircumflex],
    [UHorn, O],
    [UHorn, OHorn],
];

const WITH_CONSONANT_SUFFIX_3: &[[VowelKind; 3]] = &[[U, Y, E], [U, Y, ECircumflex]];

const VALID_2: &[[VowelKind; 2]] = &[
    [A, I],
    [A, O],
    [A, U],
    [A, Y],
    [E, O],
    [E, U],
    [I, A],
    [I, E],
    [I, U],
    [O, A],
    [O, E],
    [O, I],
    [U, A],
    [U, E],
    [U, I],
    [U, O],
    [U, U],
    [U, Y],
    [Y, A],
    [Y, E],
    [Y, U],
    [O, ABreve],
    [ACircumflex, U],
    [ACircumflex, Y],
    [ECircumflex, U],
    [I, ECircumflex],
    [OCircumflex, I],
    [U, ACircumflex],
    [U, ECircumflex],
    [U, OCircumflex],
    [Y, ECircumflex],
    [OHorn, I],
    [U, OHorn],
    [UHorn, A],
    [UHorn, I],
    [UHorn, O],
    [UHorn, U],
    [UHorn, OHorn],
];

const VALID_3: &[[VowelKind; 3]] = &[
    [Y, E, U],
    [I, E, U],
    [I, ECircumflex, U],
    [Y, ECircumflex, U],
    [I, A, U],
    [O, A, I],
    [O, A, Y],
    [O, E, O],
    [U, A, I],
    [U, A, Y],
    [U, ACircumflex, Y],
    [U, E, I],
    [U, O, I],
    [U, O, U],
    [U, OCircumflex, I],
    [U, OHorn, I],
    [U, OHorn, U],
    [U, Y, A],
    [U, Y, E],
    [U, Y, ECircumflex],
    [U, Y, U],
    [UHorn, O, I],
    [UHorn, O, U],
    [UHorn, OHorn, I],
    [UHorn, OHorn, U],
];

#[inline]
pub fn is_valid_vowel_sequence(vowels: &[VowelKind]) -> bool {
    match vowels.len() {
        1 => true,
        2 => {
            let pair = [vowels[0], vowels[1]];
            VALID_2.contains(&pair)
        }
        3 => {
            let tri = [vowels[0], vowels[1], vowels[2]];
            VALID_3.contains(&tri)
        }
        _ => false,
    }
}

/// True when `vowels` is a valid Vietnamese vowel sequence OR a proper prefix of a valid
/// 2- or 3-vowel sequence (used by `apply_early_literal_guard` with zero allocations).
#[inline]
pub fn is_extendable_or_valid(vowels: &[VowelKind]) -> bool {
    if is_valid_vowel_sequence(vowels) {
        return true;
    }
    match vowels.len() {
        1 => VALID_2.iter().any(|p| p[0] == vowels[0]) || VALID_3.iter().any(|t| t[0] == vowels[0]),
        2 => VALID_3
            .iter()
            .any(|t| t[0] == vowels[0] && t[1] == vowels[1]),
        _ => false,
    }
}

/// Calculates 0-based index within `vowels` where tone mark should sit (Unikey/XKey algorithm).
pub fn calculate_tone_position(
    vowels: &[VowelKind],
    has_ending_consonant: bool,
    modern_style: bool,
    first_consonant: Option<InitialConsonantTag>,
    has_pass_through_after_vowels: bool,
) -> usize {
    let count = vowels.len();
    if count <= 1 {
        return 0;
    }

    // Circumflex takes priority
    for (idx, &v) in vowels.iter().enumerate() {
        if v.has_circumflex() {
            return idx;
        }
    }

    // Horn takes priority (special ươ handling -> tone on ơ)
    for (idx, &v) in vowels.iter().enumerate() {
        if v.has_horn() {
            if count >= 2 && idx == 0 && v == UHorn && vowels[1] == OHorn {
                return 1;
            }
            return idx;
        }
    }

    if count >= 3 {
        // Check triple with consonant suffix edge case if needed, else middle vowel (1)
        let _ = WITH_CONSONANT_SUFFIX_3;
        return 1;
    }

    // Count == 2
    let pair = [vowels[0], vowels[1]];
    if matches!(pair, [O, I] | [A, I] | [U, I]) {
        return 0;
    }

    if pair == [A, Y] && !has_ending_consonant {
        return 0;
    }

    if pair == [O, O] {
        return 1;
    }

    if pair == [UHorn, U] {
        return 0;
    }

    if pair == [U, A] && !has_ending_consonant {
        return 0;
    }

    if matches!(pair[0], I | Y) && matches!(pair[1], A | U | O) {
        return if first_consonant == Some(InitialConsonantTag::Gi) {
            1
        } else {
            0
        };
    }

    if WITH_CONSONANT_SUFFIX_2.contains(&pair) {
        if modern_style && (pair == [O, A] || pair == [O, E] || pair == [U, Y]) {
            return 1;
        }
        let terminated = !has_ending_consonant && !has_pass_through_after_vowels;
        return if terminated { 0 } else { 1 };
    }

    if COMPLETE_2.contains(&pair) || INCOMPLETE_2.contains(&pair) {
        return if has_ending_consonant { 1 } else { 0 };
    }

    0
}
