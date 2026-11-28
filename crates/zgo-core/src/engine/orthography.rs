//! Vietnamese phonotactics, vowel detection, early literal dead-state detection, and spelling validation.

use smallvec::SmallVec;

use crate::data::{is_vowel_base_key, CONSONANT_TABLE, END_CONSONANT_TABLE};
use crate::dictionary::{
    contains_word, is_default_d_stroke_abbreviation, is_uppercase_vietnamese_marked_abbreviation,
    DictionaryStyle, UserDictionary,
};
use crate::english::is_custom_or_impossible_char;
use crate::keys::{keycode::*, keycode_to_char, KeyCode};
use crate::types::{EngineSettings, MARK1_MASK, MARK5_MASK, MARK_MASK, TONE_MASK};
use crate::vowel::{is_extendable_or_valid, is_valid_vowel_sequence, VowelKind};

use super::VNEngine;

const LOANWORD_VOWEL_GROUPS: &[&[VowelKind]] = &[
    &[VowelKind::O, VowelKind::O],
    &[VowelKind::O, VowelKind::A, VowelKind::O],
    &[VowelKind::A, VowelKind::ABreve],
];

impl VNEngine {
    #[inline]
    pub(crate) fn is_consonant(code: KeyCode) -> bool {
        !is_vowel_base_key(code)
    }

    #[inline]
    pub(crate) fn chr(&self, idx: usize) -> KeyCode {
        self.buffer.entry_at(idx).map_or(0, |e| e.base_key_code())
    }

    /// Scans the current buffer to locate the continuous vowel cluster `[vowel_start_index..vowel_end_index]`
    /// cleanly handling `"qu"` and `"gi"` glides.
    pub(crate) fn find_and_calculate_vowel(&mut self, for_grammar: bool) {
        self.vowel_count = 0;
        self.vowel_start_index = 0;
        self.vowel_end_index = 0;
        self.has_end_consonant = false;

        let len = self.buffer.count();
        if len == 0 {
            return;
        }

        let mut i = len;
        let mut saw_trailing_consonant = false;
        while i > 0 {
            i -= 1;
            let k = self.chr(i);
            if !Self::is_consonant(k) {
                if self.vowel_count == 0 {
                    self.vowel_end_index = i;
                }
                self.vowel_start_index = i;
                self.vowel_count += 1;

                // Stop at "qu" glide (`q` + `u` followed by another vowel)
                if k == KEY_U && i > 0 && self.chr(i - 1) == KEY_Q {
                    if (self.vowel_count > 1 && i < self.vowel_end_index)
                        || (for_grammar && i + 1 < len && !Self::is_consonant(self.chr(i + 1)))
                    {
                        self.vowel_start_index = i + 1;
                        self.vowel_count -= 1;
                    }
                    break;
                }

                // Stop at "gi" initial when followed by another vowel ("giá", "giường")
                if k == KEY_I && i == 1 && self.chr(0) == KEY_G && self.vowel_count > 1 {
                    self.vowel_start_index = 2;
                    self.vowel_count -= 1;
                    break;
                }
            } else if self.vowel_count == 0 {
                saw_trailing_consonant = true;
            } else {
                break;
            }
        }

        self.has_end_consonant = saw_trailing_consonant && self.vowel_count > 0;
        if self.vowel_count > 0 {
            self.vowel_end_index += 1; // exclusive upper bound
        }
    }

    pub(crate) fn get_current_vowel_sequence(&self) -> SmallVec<[VowelKind; 4]> {
        let mut seq = SmallVec::new();
        let end = self.vowel_end_index.min(self.buffer.count());
        if self.vowel_start_index >= end {
            return seq;
        }
        for i in self.vowel_start_index..end {
            if let Some(e) = self.buffer.entry_at(i) {
                if let Some(vk) = VowelKind::from_typed_data(e.typed_data) {
                    seq.push(vk);
                }
            }
        }
        seq
    }

    /// Phonotactic spelling check for the current buffer (initial + vowel + coda + stop-tone rules).
    pub(crate) fn check_spelling(&mut self, settings: &EngineSettings, force_check_vowel: bool) {
        let len = self.buffer.count();
        if len == 0 {
            self.temp_disable_key = false;
            return;
        }

        // Handle "gi" / "qu" / initial consonant run up to `spelling_end`
        let spelling_end = len;
        let mut j = 0usize;

        if Self::is_consonant(self.chr(0)) {
            let mut found_match = false;
            for &pattern in CONSONANT_TABLE {
                if pattern.len() <= len
                    && pattern
                        .iter()
                        .enumerate()
                        .all(|(pi, &pk)| self.chr(pi) == pk)
                {
                    // Custom consonants only allowed if allow_consonant_zfwj
                    let first = self.chr(0);
                    if !settings.allow_consonant_zfwj
                        && matches!(first, KEY_Z | KEY_F | KEY_W | KEY_J)
                    {
                        continue;
                    }
                    // Prefer longest initial consonant match (e.g. `ngh` > `ng` > `n`, `tr` > `t`)
                    if !found_match || pattern.len() > j {
                        j = pattern.len();
                        found_match = true;
                    }
                }
            }

            if !found_match {
                self.temp_disable_key = true;
                return;
            }
        }

        let mut spelling_ok = j == spelling_end;
        let mut spelling_vowel_ok = false;

        let mut k = j;
        // "qu" glide: u after q is part of initial glide if followed by vowel
        if j >= 2 && self.chr(j - 2) == KEY_Q && self.chr(j - 1) == KEY_U && k < spelling_end {
            // Already consumed as `qu` initial in CONSONANT_TABLE
        } else if k < spelling_end.saturating_sub(1)
            && self.chr(k) == KEY_U
            && k > 0
            && self.chr(k - 1) == KEY_Q
        {
            k += 1;
            j = k;
        }

        // Count up to 3 vowels
        for _ in 0..3 {
            if k < spelling_end && !Self::is_consonant(self.chr(k)) {
                k += 1;
            }
        }

        // Reject >= 3 identical consecutive vowel keystrokes in raw sequence ("ooo", "aaa")
        let raw = self.buffer.keystroke_sequence();
        if raw.len() >= 3 {
            let mut run = 1usize;
            for ri in 1..raw.len() {
                let prev = raw[ri - 1].key_code;
                let cur = raw[ri].key_code;
                if cur == prev && !Self::is_consonant(cur) {
                    run += 1;
                    if run >= 3 {
                        self.temp_disable_key = true;
                        return;
                    }
                } else {
                    run = 1;
                }
            }
        }

        if k > j {
            let vowel_len = k - j;
            if vowel_len > 1 && force_check_vowel {
                let mut seq: SmallVec<[VowelKind; 4]> = SmallVec::new();
                for idx in j..k {
                    if let Some(e) = self.buffer.entry_at(idx) {
                        if let Some(vk) = VowelKind::from_typed_data(e.typed_data) {
                            seq.push(vk);
                        }
                    }
                }
                spelling_vowel_ok = !seq.is_empty()
                    && (is_valid_vowel_sequence(&seq)
                        || LOANWORD_VOWEL_GROUPS.contains(&seq.as_slice()));
            } else if !Self::is_consonant(self.chr(j)) {
                spelling_vowel_ok = true;
            }

            if k == spelling_end {
                spelling_ok = true;
            } else {
                for &end_pat in END_CONSONANT_TABLE {
                    if k + end_pat.len() == spelling_end
                        && end_pat
                            .iter()
                            .enumerate()
                            .all(|(pi, &pk)| self.chr(k + pi) == pk)
                    {
                        spelling_ok = true;
                        break;
                    }
                }
            }

            // Stop finals `c`, `ch`, `t`, `p`, `k` may only bear sắc (MARK1) or nặng (MARK5) or none
            if spelling_ok {
                if len >= 3 && self.chr(len - 1) == KEY_H && self.chr(len - 2) == KEY_C {
                    if let Some(v) = self.buffer.entry_at(len - 3) {
                        let m = v.typed_data & MARK_MASK;
                        if m != 0 && m != MARK1_MASK && m != MARK5_MASK {
                            spelling_ok = false;
                        }
                    }
                } else if len >= 2 && matches!(self.chr(len - 1), KEY_T | KEY_K | KEY_C | KEY_P) {
                    if let Some(v) = self.buffer.entry_at(len - 2) {
                        let m = v.typed_data & MARK_MASK;
                        if m != 0 && m != MARK1_MASK && m != MARK5_MASK {
                            spelling_ok = false;
                        }
                    }
                }
            }

            // Ethnic-minority final `k` only pairs with plain or breve vowels (not circumflex â/ê/ô)
            if spelling_ok && len >= 2 && self.chr(len - 1) == KEY_K {
                if let Some(v) = self.buffer.entry_at(len - 2) {
                    if (v.typed_data & TONE_MASK) != 0 {
                        spelling_ok = false;
                    }
                }
            }
        } else {
            spelling_ok = true;
            spelling_vowel_ok = true;
        }

        self.temp_disable_key = !(spelling_ok && spelling_vowel_ok);
    }

    /// Returns a human-readable reason if the buffer has entered a structurally unrecoverable state.
    pub(crate) fn dead_state_reason(&mut self, settings: &EngineSettings) -> Option<&'static str> {
        if let Some(r) = self.dead_initial_cluster_reason(settings) {
            return Some(r);
        }
        self.find_and_calculate_vowel(false);
        if self.vowel_count == 0 {
            return None;
        }

        let seq = self.get_current_vowel_sequence();
        if !seq.is_empty()
            && !is_extendable_or_valid(&seq)
            && !LOANWORD_VOWEL_GROUPS.contains(&seq.as_slice())
        {
            return Some("vowels");
        }

        let len = self.buffer.count();
        if self.vowel_end_index >= len {
            return None;
        }

        let mut final_buf = [0u8; 32];
        let mut final_len = 0usize;
        for i in self.vowel_end_index..len {
            let ch = keycode_to_char(self.chr(i), false).unwrap_or('?');
            if !ch.is_ascii() || final_len >= final_buf.len() {
                return Some("final");
            }
            final_buf[final_len] = ch as u8;
            final_len += 1;
        }
        if final_len == 0 {
            return None;
        }
        if final_len == 1 && final_buf[0] == b'l' {
            return None;
        }
        let final_str = std::str::from_utf8(&final_buf[..final_len]).unwrap_or("");
        let valid_final = matches!(final_str, "t" | "p" | "c" | "n" | "m" | "ng" | "nh" | "ch");
        if valid_final {
            None
        } else {
            Some("final")
        }
    }

    fn dead_initial_cluster_reason(&self, settings: &EngineSettings) -> Option<&'static str> {
        if !settings.allow_consonant_zfwj || self.buffer.count() < 2 {
            return None;
        }
        let mut run: SmallVec<[KeyCode; 4]> = SmallVec::new();
        for i in 0..self.buffer.count() {
            let key = self.chr(i);
            if !Self::is_consonant(key) {
                break;
            }
            if keycode_to_char(key, false).is_none_or(|c| !c.is_ascii_alphabetic()) {
                break;
            }
            run.push(key);
            if run.len() >= 4 {
                return Some("initial");
            }
        }
        if run.len() < 2 {
            return None;
        }
        let first_is_zfwj = matches!(run[0], KEY_Z | KEY_F | KEY_W | KEY_J);
        if !first_is_zfwj {
            return None;
        }
        let valid_prefix = CONSONANT_TABLE.iter().any(|pat| {
            pat.len() >= run.len()
                && pat[..run.len()] == run[..]
                && matches!(run[0], KEY_Z | KEY_F | KEY_W | KEY_J)
        });
        if valid_prefix {
            None
        } else {
            Some("initial")
        }
    }

    /// Validates composed word spelling against custom consonants, abbreviations, and static FST dictionary.
    pub(crate) fn check_word_spelling(
        &mut self,
        settings: &EngineSettings,
        user_dict: Option<&UserDictionary>,
    ) -> bool {
        if !settings.check_spelling {
            return true;
        }
        // Single-character Vietnamese outputs (đ, â, ẽ, ẻ, ...) are omitted from Hunspell .dic
        if self.buffer.count() == 1 && self.has_vietnamese_processing() {
            return true;
        }

        // Valid open CV syllables with Vietnamese-specific diacritics (bừ, dệ, dồ, hứ, ...)
        // or Vietnamese-only initial clusters (kh, ng, ngh, nh, ph, qu, gi, đ).
        self.find_and_calculate_vowel(true);
        if !self.has_end_consonant
            && self.vowel_count == 1
            && self.buffer.count() >= 2
            && !self.temp_disable_key
        {
            let v_entry = self.buffer.entry_at(self.vowel_start_index);
            let vowel_has_diacritic = v_entry.is_some_and(|e| e.has_tone() || e.has_tone_w());
            let vi_initial = match self.vowel_start_index {
                1 => self
                    .buffer
                    .entry_at(0)
                    .is_some_and(|e| e.base_key_code() == KEY_D && e.has_tone_w()),
                2 => matches!(
                    (self.chr(0), self.chr(1)),
                    (KEY_K, KEY_H)
                        | (KEY_N, KEY_G)
                        | (KEY_N, KEY_H)
                        | (KEY_P, KEY_H)
                        | (KEY_Q, KEY_U)
                        | (KEY_G, KEY_I)
                ),
                3 => matches!(
                    (self.chr(0), self.chr(1), self.chr(2)),
                    (KEY_N, KEY_G, KEY_H)
                ),
                _ => false,
            };
            if vowel_has_diacritic || vi_initial {
                return true;
            }
        }

        self.get_current_word_into_scratch(settings);
        if self.word_scratch.is_empty() {
            return true;
        }

        if settings.allow_consonant_zfwj {
            for ch in self.word_scratch.chars() {
                if is_custom_or_impossible_char(ch) {
                    return true;
                }
            }
        }

        if is_default_d_stroke_abbreviation(&self.word_scratch) {
            return true;
        }
        let _ = is_uppercase_vietnamese_marked_abbreviation;

        let style = if settings.use_modern_orthography {
            DictionaryStyle::DauMoi
        } else {
            DictionaryStyle::DauCu
        };

        contains_word(
            &self.word_scratch,
            style,
            user_dict,
            &mut self.spell_scratch,
        )
    }
}
