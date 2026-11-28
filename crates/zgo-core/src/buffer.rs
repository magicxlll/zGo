//! Fixed-capacity, zero-allocation typing buffer and snapshot history (`TypingBuffer.swift` parity).

use smallvec::SmallVec;

use crate::keys::{keycode::KEY_BACKSPACE, keycode_to_char, KeyCode};
use crate::types::{
    CAPS_MASK, CHAR_IS_SHIFT, CHAR_MASK, MARK_MASK, PURE_CHARACTER_MASK, STANDALONE_MASK,
    TONEW_MASK, TONE_MASK,
};

pub const MAX_BUFFER_SIZE: usize = 32;

/// Represents a single physical keystroke in exact sequence order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawKeystroke {
    pub entry_id: u32,
    pub key_code: KeyCode,
    pub is_caps: bool,
    pub is_shifted: bool,
}

impl RawKeystroke {
    #[inline]
    pub fn as_char(&self) -> Option<char> {
        keycode_to_char(self.key_code, self.is_caps || self.is_shifted)
    }

    #[inline]
    pub fn as_packed_raw(&self) -> u32 {
        (self.key_code as u32)
            | if self.is_caps { CAPS_MASK } else { 0 }
            | if self.is_shifted { CHAR_IS_SHIFT } else { 0 }
            | PURE_CHARACTER_MASK
    }
}

/// One composed character slot in the current syllable buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CharacterEntry {
    pub id: u32,
    pub typed_data: u32,
    pub is_standalone: bool,
}

impl CharacterEntry {
    pub fn new(id: u32, key_code: KeyCode, is_caps: bool, is_shifted: bool) -> Self {
        let typed_data = (key_code as u32)
            | if is_caps { CAPS_MASK } else { 0 }
            | if is_shifted { CHAR_IS_SHIFT } else { 0 };
        Self {
            id,
            typed_data,
            is_standalone: false,
        }
    }

    #[inline]
    pub fn base_key_code(&self) -> KeyCode {
        (self.typed_data & CHAR_MASK) as KeyCode
    }

    #[inline]
    pub fn is_caps(&self) -> bool {
        (self.typed_data & CAPS_MASK) != 0
    }

    #[inline]
    pub fn has_tone(&self) -> bool {
        (self.typed_data & TONE_MASK) != 0
    }

    #[inline]
    pub fn has_tone_w(&self) -> bool {
        (self.typed_data & TONEW_MASK) != 0
    }

    #[inline]
    pub fn mark_mask(&self) -> u32 {
        self.typed_data & MARK_MASK
    }

    #[inline]
    pub fn has_mark(&self) -> bool {
        self.mark_mask() != 0
    }

    #[inline]
    pub fn set_caps(&mut self, caps: bool) {
        if caps {
            self.typed_data |= CAPS_MASK;
        } else {
            self.typed_data &= !CAPS_MASK;
        }
    }

    #[inline]
    pub fn set_tone(&mut self, tone: bool) {
        if tone {
            self.typed_data |= TONE_MASK;
        } else {
            self.typed_data &= !TONE_MASK;
        }
    }

    #[inline]
    pub fn set_tone_w(&mut self, tone_w: bool) {
        if tone_w {
            self.typed_data |= TONEW_MASK;
        } else {
            self.typed_data &= !TONEW_MASK;
        }
    }

    #[inline]
    pub fn set_mark(&mut self, mark: u32) {
        self.typed_data = (self.typed_data & !MARK_MASK) | (mark & MARK_MASK);
    }

    #[inline]
    pub fn set_standalone(&mut self, standalone: bool) {
        self.is_standalone = standalone;
        if standalone {
            self.typed_data |= STANDALONE_MASK;
        } else {
            self.typed_data &= !STANDALONE_MASK;
        }
    }

    #[inline]
    pub fn set_base_key_code(&mut self, code: KeyCode) {
        self.typed_data = (self.typed_data & !CHAR_MASK) | (code as u32);
    }
}

/// Stack-allocated, bounded Vietnamese word buffer (max 32 characters).
#[derive(Debug, Clone)]
pub struct TypingBuffer {
    entries: SmallVec<[CharacterEntry; MAX_BUFFER_SIZE]>,
    keystroke_sequence: SmallVec<[RawKeystroke; 64]>,
    next_id: u32,
    overflow_count: usize,
}

impl Default for TypingBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl TypingBuffer {
    pub fn new() -> Self {
        Self {
            entries: SmallVec::new(),
            keystroke_sequence: SmallVec::new(),
            next_id: 1,
            overflow_count: 0,
        }
    }

    #[inline]
    pub fn count(&self) -> usize {
        self.entries.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    #[inline]
    pub fn has_overflow(&self) -> bool {
        self.overflow_count > 0
    }

    #[inline]
    pub fn entries(&self) -> &[CharacterEntry] {
        &self.entries
    }

    #[inline]
    pub fn entry_at(&self, index: usize) -> Option<&CharacterEntry> {
        self.entries.get(index)
    }

    #[inline]
    pub fn entry_mut(&mut self, index: usize) -> Option<&mut CharacterEntry> {
        self.entries.get_mut(index)
    }

    #[inline]
    pub fn last(&self) -> Option<&CharacterEntry> {
        self.entries.last()
    }

    #[inline]
    pub fn keystroke_sequence(&self) -> &[RawKeystroke] {
        &self.keystroke_sequence
    }

    #[inline]
    pub fn keystroke_count(&self) -> usize {
        self.keystroke_sequence.len()
    }

    #[inline]
    pub fn alloc_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        id
    }

    /// Appends a character entry without touching raw keystroke sequence (used by quick consonants/transforms).
    pub fn append_entry(&mut self, key_code: KeyCode, is_caps: bool, is_shifted: bool) -> u32 {
        let id = self.alloc_id();
        let entry = CharacterEntry::new(id, key_code, is_caps, is_shifted);
        if self.entries.len() >= MAX_BUFFER_SIZE {
            self.entries.remove(0);
            self.overflow_count += 1;
        }
        self.entries.push(entry);
        id
    }

    /// Appends a character entry and records the corresponding raw keystroke.
    pub fn append_key(&mut self, key_code: KeyCode, is_caps: bool, is_shifted: bool) {
        let id = self.append_entry(key_code, is_caps, is_shifted);
        self.keystroke_sequence.push(RawKeystroke {
            entry_id: id,
            key_code,
            is_caps,
            is_shifted,
        });
    }

    /// Records a modifier/raw keystroke tied to an existing entry (or 0 if standalone modifier).
    pub fn record_raw_keystroke(
        &mut self,
        entry_id: u32,
        key_code: KeyCode,
        is_caps: bool,
        is_shifted: bool,
    ) {
        self.keystroke_sequence.push(RawKeystroke {
            entry_id,
            key_code,
            is_caps,
            is_shifted,
        });
    }

    /// Replaces the `key_code` of an existing entry and updates its matching primary raw keystroke.
    pub fn replace_entry_key(&mut self, index: usize, new_key_code: KeyCode) {
        if let Some(entry) = self.entries.get_mut(index) {
            let id = entry.id;
            entry.set_base_key_code(new_key_code);
            if let Some(ks) = self
                .keystroke_sequence
                .iter_mut()
                .find(|k| k.entry_id == id)
            {
                ks.key_code = new_key_code;
            }
        }
    }

    /// Inserts an entry at `index` shifting subsequent items right.
    pub fn insert_entry_at(&mut self, index: usize, entry: CharacterEntry) {
        if self.entries.len() >= MAX_BUFFER_SIZE {
            self.entries.remove(0);
            self.overflow_count += 1;
        }
        let pos = index.min(self.entries.len());
        self.entries.insert(pos, entry);
    }

    /// Removes the last composed entry along with its associated raw keystrokes.
    pub fn remove_last(&mut self) -> Option<CharacterEntry> {
        let removed = self.entries.pop()?;
        if self.overflow_count > 0 {
            self.overflow_count -= 1;
        }
        self.keystroke_sequence.retain(|k| k.entry_id != removed.id);
        Some(removed)
    }

    /// Removes entry at `index` along with its raw keystrokes.
    pub fn remove_at(&mut self, index: usize) -> Option<CharacterEntry> {
        if index >= self.entries.len() {
            return None;
        }
        let removed = self.entries.remove(index);
        self.keystroke_sequence.retain(|k| k.entry_id != removed.id);
        Some(removed)
    }

    /// Removes the most recent raw modifier keystroke matching `key_code` (or associated with `entry_id`).
    pub fn remove_modifier_keystroke(&mut self, entry_id: u32, key_code: KeyCode) {
        if let Some(pos) = self
            .keystroke_sequence
            .iter()
            .rposition(|k| k.entry_id == entry_id && k.key_code == key_code)
        {
            self.keystroke_sequence.remove(pos);
            return;
        }
        if let Some(pos) = self
            .keystroke_sequence
            .iter()
            .rposition(|k| k.key_code == key_code && k.entry_id != 0)
        {
            self.keystroke_sequence.remove(pos);
        }
    }

    /// Removes `count` raw keystrokes from the tail (used when restoring or undoing).
    pub fn pop_raw_keystrokes(&mut self, count: usize) {
        let new_len = self.keystroke_sequence.len().saturating_sub(count);
        self.keystroke_sequence.truncate(new_len);
    }

    /// Reconstructs raw typed ASCII string without Vietnamese transforms (e.g., `"truowngf"`).
    pub fn raw_string_into(&self, out: &mut String) {
        out.clear();
        for ks in &self.keystroke_sequence {
            if ks.key_code == KEY_BACKSPACE {
                out.pop();
            } else if let Some(ch) = ks.as_char() {
                out.push(ch);
            }
        }
    }

    pub fn raw_string(&self) -> String {
        let mut s = String::with_capacity(self.keystroke_sequence.len());
        self.raw_string_into(&mut s);
        s
    }

    /// Reconstructs pure ASCII lowercase sequence of base letters currently in composed entries.
    pub fn base_lowercase_string_into(&self, out: &mut String) {
        out.clear();
        for e in &self.entries {
            if let Some(ch) = keycode_to_char(e.base_key_code(), false) {
                out.push(ch);
            }
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.keystroke_sequence.clear();
        self.overflow_count = 0;
    }

    pub fn set_entries(&mut self, new_entries: &[CharacterEntry]) {
        self.entries.clear();
        self.overflow_count = 0;
        for &e in new_entries.iter().take(MAX_BUFFER_SIZE) {
            self.entries.push(e);
        }
    }

    pub fn replace_raw_sequence(&mut self, seq: &[RawKeystroke]) {
        self.keystroke_sequence.clear();
        self.keystroke_sequence.extend_from_slice(seq);
    }
}

/// Snapshot of a completed word saved before a word break so Backspace-into-word can restore it.
#[derive(Debug, Clone)]
pub struct BufferSnapshot {
    pub buffer: TypingBuffer,
    pub last_is_special: bool,
    pub temp_disable_key: bool,
    pub space_count: usize,
    pub temp_off_engine: bool,
}

/// Bounded undo/word history (max 10 snapshots, matching `TypingHistory`).
#[derive(Debug, Clone, Default)]
pub struct TypingHistory {
    snapshots: SmallVec<[BufferSnapshot; 10]>,
}

impl TypingHistory {
    pub const MAX_SNAPSHOTS: usize = 10;

    pub fn push(&mut self, snapshot: BufferSnapshot) {
        if self.snapshots.len() >= Self::MAX_SNAPSHOTS {
            self.snapshots.remove(0);
        }
        self.snapshots.push(snapshot);
    }

    pub fn pop(&mut self) -> Option<BufferSnapshot> {
        self.snapshots.pop()
    }

    pub fn is_empty(&self) -> bool {
        self.snapshots.is_empty()
    }

    pub fn clear(&mut self) {
        self.snapshots.clear();
    }
}
