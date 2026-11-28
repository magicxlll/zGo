//! Key transformation handlers, auto-fix, mark positioning, Quick Telex, and early literal guard.

use crate::data::{
    is_double_w_allowed, quick_end_consonant_pair, quick_start_consonant_pair, quick_telex_pair,
};
use crate::dictionary::{contains_word, DictionaryStyle, UserDictionary};
use crate::keys::{keycode::*, KeyCode};
use crate::types::{EngineSettings, HookCodeState, InputMethod, VNTone};
use crate::vowel::{calculate_tone_position, InitialConsonantTag};

use super::VNEngine;

impl VNEngine {
    #[inline]
    pub(crate) fn is_vowel_producing_key(code: KeyCode, method: InputMethod) -> bool {
        match method {
            InputMethod::Vni => matches!(
                code,
                KEY_A | KEY_E | KEY_I | KEY_O | KEY_U | KEY_Y | KEY_6 | KEY_7 | KEY_8
            ),
            InputMethod::SimpleTelex1 => {
                matches!(code, KEY_A | KEY_E | KEY_I | KEY_O | KEY_U | KEY_Y | KEY_W)
            }
            _ => matches!(
                code,
                KEY_A
                    | KEY_E
                    | KEY_I
                    | KEY_O
                    | KEY_U
                    | KEY_Y
                    | KEY_W
                    | KEY_LEFT_BRACKET
                    | KEY_RIGHT_BRACKET
            ),
        }
    }

    pub(crate) fn is_special_key(&self, settings: &EngineSettings, code: KeyCode) -> bool {
        match settings.input_method {
            InputMethod::Telex | InputMethod::Adaptive => matches!(
                code,
                KEY_W
                    | KEY_E
                    | KEY_R
                    | KEY_O
                    | KEY_LEFT_BRACKET
                    | KEY_RIGHT_BRACKET
                    | KEY_A
                    | KEY_S
                    | KEY_D
                    | KEY_F
                    | KEY_J
                    | KEY_Z
                    | KEY_X
            ),
            InputMethod::Vni => matches!(
                code,
                KEY_1 | KEY_2 | KEY_3 | KEY_4 | KEY_5 | KEY_6 | KEY_7 | KEY_8 | KEY_9 | KEY_0
            ),
            InputMethod::SimpleTelex1 => matches!(
                code,
                KEY_W
                    | KEY_E
                    | KEY_R
                    | KEY_O
                    | KEY_A
                    | KEY_S
                    | KEY_D
                    | KEY_F
                    | KEY_J
                    | KEY_Z
                    | KEY_X
            ),
            InputMethod::SimpleTelex2 => matches!(
                code,
                KEY_W
                    | KEY_E
                    | KEY_R
                    | KEY_O
                    | KEY_LEFT_BRACKET
                    | KEY_RIGHT_BRACKET
                    | KEY_A
                    | KEY_S
                    | KEY_D
                    | KEY_F
                    | KEY_J
                    | KEY_Z
                    | KEY_X
            ),
        }
    }

    pub(crate) fn is_mark_key(settings: &EngineSettings, code: KeyCode) -> Option<VNTone> {
        match settings.input_method {
            InputMethod::Vni => match code {
                KEY_1 => Some(VNTone::Acute),
                KEY_2 => Some(VNTone::Grave),
                KEY_3 => Some(VNTone::HookAbove),
                KEY_4 => Some(VNTone::Tilde),
                KEY_5 => Some(VNTone::DotBelow),
                _ => None,
            },
            _ => match code {
                KEY_S => Some(VNTone::Acute),
                KEY_F => Some(VNTone::Grave),
                KEY_R => Some(VNTone::HookAbove),
                KEY_X => Some(VNTone::Tilde),
                KEY_J => Some(VNTone::DotBelow),
                _ => None,
            },
        }
    }

    pub(crate) fn handle_main_key(
        &mut self,
        settings: &EngineSettings,
        code: KeyCode,
        is_caps: bool,
        is_shifted: bool,
    ) {
        if self.buffer.is_empty()
            && matches!(code, KEY_LEFT_BRACKET | KEY_RIGHT_BRACKET)
            && matches!(
                settings.input_method,
                InputMethod::Telex | InputMethod::SimpleTelex2 | InputMethod::Adaptive
            )
        {
            let target = if code == KEY_LEFT_BRACKET {
                KEY_O
            } else {
                KEY_U
            };
            self.check_for_standalone_char(settings, code, is_caps, target);
            return;
        }

        // Check Quick Telex (`cc`->`ch`, `gg`->`gi`, etc.) before Telex vowel/consonant rules
        if settings.quick_telex
            && settings.input_method.uses_telex_rules()
            && self.handle_quick_telex(code, is_caps)
        {
            return;
        }

        if let Some(tone) = Self::is_mark_key(settings, code) {
            self.handle_mark_key(settings, code, tone, is_caps, is_shifted);
            return;
        }

        let is_z_clear = (settings.input_method.uses_telex_rules() && code == KEY_Z)
            || (settings.input_method == InputMethod::Vni && code == KEY_0);
        if is_z_clear {
            self.remove_mark(settings, code, is_caps, is_shifted);
            return;
        }

        // Circumflex / D-stroke / Horn / Breve / Quick consonants
        match settings.input_method {
            InputMethod::Vni => match code {
                KEY_9 => self.insert_d(settings, code, is_caps),
                KEY_6 => {
                    self.insert_aoe(settings, KEY_A, code, is_caps);
                    if self.hook_state.state == HookCodeState::DoNothing {
                        self.insert_aoe(settings, KEY_E, code, is_caps);
                    }
                    if self.hook_state.state == HookCodeState::DoNothing {
                        self.insert_aoe(settings, KEY_O, code, is_caps);
                    }
                    if self.hook_state.state == HookCodeState::DoNothing {
                        self.insert_key(settings, code, is_caps, is_shifted, true);
                    } else {
                        self.record_modifier_if_needed(code, is_caps, is_shifted);
                    }
                }
                KEY_7 | KEY_8 => self.insert_w(settings, code, is_caps, is_shifted),
                _ => self.insert_key(settings, code, is_caps, is_shifted, true),
            },
            _ => match code {
                KEY_D => self.insert_d(settings, code, is_caps),
                KEY_A | KEY_E | KEY_O => {
                    self.insert_aoe(settings, code, code, is_caps);
                }
                KEY_W => {
                    self.insert_w(settings, code, is_caps, is_shifted);
                }
                KEY_LEFT_BRACKET | KEY_RIGHT_BRACKET
                    if matches!(
                        settings.input_method,
                        InputMethod::Telex | InputMethod::SimpleTelex2 | InputMethod::Adaptive
                    ) =>
                {
                    let target = if code == KEY_LEFT_BRACKET {
                        KEY_O
                    } else {
                        KEY_U
                    };
                    self.check_for_standalone_char(settings, code, is_caps, target);
                }
                _ => self.insert_key(settings, code, is_caps, is_shifted, true),
            },
        }
    }

    fn record_modifier_if_needed(&mut self, code: KeyCode, is_caps: bool, is_shifted: bool) {
        if let Some(last_id) = self.buffer.last().map(|e| e.id) {
            self.buffer
                .record_raw_keystroke(last_id, code, is_caps, is_shifted);
        }
    }

    fn handle_mark_key(
        &mut self,
        settings: &EngineSettings,
        code: KeyCode,
        tone: VNTone,
        is_caps: bool,
        is_shifted: bool,
    ) {
        if self.buffer.is_empty() {
            self.insert_key(settings, code, is_caps, is_shifted, true);
            return;
        }
        self.find_and_calculate_vowel(false);
        if self.vowel_count == 0 {
            self.insert_key(settings, code, is_caps, is_shifted, true);
            return;
        }

        // Check Free Mark setting: when off, mark keys only work within 1 consonant after vowel or at vowel
        if !settings.free_mark && !self.temp_disable_key {
            self.check_spelling(settings, false);
        }
        if self.temp_disable_key {
            self.insert_key(settings, code, is_caps, is_shifted, true);
            return;
        }

        self.insert_mark_internal(settings, tone, code, is_caps, is_shifted, true);
    }

    pub(crate) fn insert_key(
        &mut self,
        settings: &EngineSettings,
        code: KeyCode,
        is_caps: bool,
        is_shifted: bool,
        check_spelling: bool,
    ) {
        self.buffer.append_key(code, is_caps, is_shifted);
        if check_spelling && settings.check_spelling {
            self.check_spelling(settings, false);
        }

        if settings.quick_start_consonant && self.buffer.count() == 1 {
            if let Some([first, second]) = quick_start_consonant_pair(code) {
                let first_caps = is_caps;
                self.buffer.replace_entry_key(0, first);
                self.buffer.append_entry(second, first_caps, false);
                self.emit_replace_tail(
                    settings,
                    0,
                    self.buffer.count(),
                    HookCodeState::WillProcess,
                );
                self.has_handle_quick_consonant = true;
                return;
            }
        }

        if settings.quick_end_consonant && self.buffer.count() >= 2 {
            let prev = self.chr(self.buffer.count() - 2);
            if !Self::is_consonant(prev) {
                if let Some([first, second]) = quick_end_consonant_pair(code) {
                    let idx = self.buffer.count() - 1;
                    self.buffer.replace_entry_key(idx, first);
                    self.buffer.append_entry(second, is_caps, false);
                    self.emit_replace_tail(
                        settings,
                        0,
                        self.buffer.count() - idx,
                        HookCodeState::WillProcess,
                    );
                    self.has_handle_quick_consonant = true;
                    return;
                }
            }
        }

        // Auto-fix "ưo" -> "ươ" and reposition mark if vowel/consonant extends
        if !self.temp_disable_key {
            self.check_vowel_auto_fix(settings, -1);
            if self.hook_state.state == HookCodeState::DoNothing {
                self.check_mark_position(settings, -1);
            }
        }
    }

    fn insert_d(&mut self, settings: &EngineSettings, code: KeyCode, is_caps: bool) {
        let len = self.buffer.count();
        if len == 0 {
            self.insert_key(settings, code, is_caps, false, true);
            return;
        }

        // Find 'd' at index 0 (normal) or index <= 2 if free_mark
        let search_limit = if settings.free_mark { len } else { 1.min(len) };
        let mut target_idx = None;
        for i in (0..search_limit).rev() {
            if self.chr(i) == KEY_D {
                target_idx = Some(i);
                break;
            }
        }

        let Some(idx) = target_idx else {
            self.insert_key(settings, code, is_caps, false, true);
            return;
        };

        let entry = self.buffer.entry_at(idx).copied().unwrap();
        if entry.has_tone_w() {
            // Double 'd' toggle ("đ" + 'd' -> "dd"): undo đ stroke and insert literal 'd'
            let entry_id = entry.id;
            if let Some(e) = self.buffer.entry_mut(idx) {
                e.set_tone_w(false);
            }
            self.buffer.append_key(code, is_caps, false);
            self.buffer.remove_modifier_keystroke(entry_id, code);
            let bs = len - idx;
            self.emit_replace_tail(settings, bs, len - idx + 1, HookCodeState::Restore);
            self.temp_disable_key = true;
        } else {
            if !self.check_spelling_for_transform(settings) {
                self.insert_key(settings, code, is_caps, false, true);
                return;
            }
            let entry_id = entry.id;
            if let Some(e) = self.buffer.entry_mut(idx) {
                e.set_tone_w(true);
            }
            self.buffer
                .record_raw_keystroke(entry_id, code, is_caps, false);
            let bs = len - idx;
            self.emit_replace_tail(settings, bs, len - idx, HookCodeState::WillProcess);
        }
    }

    fn check_spelling_for_transform(&mut self, settings: &EngineSettings) -> bool {
        if settings.check_spelling {
            self.check_spelling(settings, false);
            !self.temp_disable_key
        } else {
            !self.temp_disable_key
        }
    }

    fn insert_aoe(
        &mut self,
        settings: &EngineSettings,
        target_key: KeyCode,
        raw_code: KeyCode,
        is_caps: bool,
    ) {
        let len = self.buffer.count();
        self.find_and_calculate_vowel(false);

        let mut target_idx = None;
        if self.vowel_count > 0 {
            for i in (self.vowel_start_index..self.vowel_end_index).rev() {
                if self.chr(i) == target_key {
                    target_idx = Some(i);
                    break;
                }
            }
        }
        // Fallback scan if free_mark
        if target_idx.is_none() && settings.free_mark {
            for i in (0..len).rev() {
                if self.chr(i) == target_key {
                    target_idx = Some(i);
                    break;
                }
            }
        }

        let Some(idx) = target_idx else {
            if settings.input_method != InputMethod::Vni {
                self.insert_key(settings, raw_code, is_caps, false, true);
            }
            return;
        };

        let entry = self.buffer.entry_at(idx).copied().unwrap();
        if entry.has_tone() {
            // Undo circumflex: `â` + `a` -> `aa` (`â` -> `a` + append `a`)
            if settings.input_method == InputMethod::Vni {
                return;
            }
            let entry_id = entry.id;
            if let Some(e) = self.buffer.entry_mut(idx) {
                e.set_tone(false);
            }
            self.buffer.append_key(raw_code, is_caps, false);
            self.buffer.remove_modifier_keystroke(entry_id, raw_code);
            let bs = len - idx;
            self.emit_replace_tail(settings, bs, len - idx + 1, HookCodeState::Restore);
            self.temp_disable_key = true;
            return;
        }

        // Prevent applying circumflex on top of breve/horn (`ă` + `a` shouldn't silently turn into `â`)
        if entry.has_tone_w() {
            if settings.input_method != InputMethod::Vni {
                self.insert_key(settings, raw_code, is_caps, false, true);
            }
            return;
        }

        if let Some(e) = self.buffer.entry_mut(idx) {
            e.set_tone(true);
        }
        // Clear circumflex from other vowels in cluster (e.g. only 1 vowel gets circumflex)
        for i in 0..len {
            if i != idx {
                if let Some(e) = self.buffer.entry_mut(i) {
                    if e.has_tone() {
                        e.set_tone(false);
                    }
                }
            }
        }
        if settings.input_method != InputMethod::Vni {
            self.buffer
                .record_raw_keystroke(entry.id, raw_code, is_caps, false);
        }

        let bs = len - idx;
        self.emit_replace_tail(settings, bs, len - idx, HookCodeState::WillProcess);
        self.check_mark_position(settings, 0);
    }

    fn insert_w(
        &mut self,
        settings: &EngineSettings,
        code: KeyCode,
        is_caps: bool,
        is_shifted: bool,
    ) {
        let len = self.buffer.count();
        self.find_and_calculate_vowel(false);

        let allow_breve = match settings.input_method {
            InputMethod::Vni => code == KEY_8,
            _ => true,
        };
        let allow_horn = match settings.input_method {
            InputMethod::Vni => code == KEY_7,
            _ => true,
        };

        // Case 1: toggle off if last applicable vowel already has TONEW_MASK
        let mut modified = false;
        if self.vowel_count > 0 {
            let slice_start = self.vowel_start_index;
            let slice_end = self.vowel_end_index;

            // Check special "uo" -> "ươ" combined horn!
            if allow_horn && slice_end - slice_start >= 2 {
                for i in slice_start..slice_end - 1 {
                    if self.chr(i) == KEY_U && self.chr(i + 1) == KEY_O {
                        let e0 = self.buffer.entry_at(i).copied().unwrap();
                        let e1 = self.buffer.entry_at(i + 1).copied().unwrap();
                        if !e0.has_tone() && !e1.has_tone() {
                            if e0.has_tone_w() && e1.has_tone_w() {
                                // Undo both horns if toggling off
                                if !is_double_w_allowed(settings.input_method, code) {
                                    break;
                                }
                                let id0 = e0.id;
                                let id1 = e1.id;
                                self.buffer.entry_mut(i).unwrap().set_tone_w(false);
                                self.buffer.entry_mut(i + 1).unwrap().set_tone_w(false);
                                self.buffer.append_key(code, is_caps, is_shifted);
                                self.buffer.remove_modifier_keystroke(id0, code);
                                self.buffer.remove_modifier_keystroke(id1, code);
                                let bs = len - i;
                                self.emit_replace_tail(
                                    settings,
                                    bs,
                                    len - i + 1,
                                    HookCodeState::Restore,
                                );
                                self.temp_disable_key = true;
                                return;
                            }
                            if !e0.has_tone_w() || !e1.has_tone_w() {
                                self.buffer.entry_mut(i).unwrap().set_tone_w(true);
                                self.buffer.entry_mut(i + 1).unwrap().set_tone_w(true);
                                self.buffer
                                    .record_raw_keystroke(e1.id, code, is_caps, is_shifted);
                                let bs = len - i;
                                self.emit_replace_tail(
                                    settings,
                                    bs,
                                    len - i,
                                    HookCodeState::WillProcess,
                                );
                                self.check_mark_position(settings, 0);
                                return;
                            }
                        }
                    }
                }
            }

            // General single vowel (`a`->`ă`, `o`->`ơ`, `u`->`ư`, skipping `u` in `qu` unless `qua`?)
            for i in (slice_start..slice_end).rev() {
                let kc = self.chr(i);
                let eligible = match kc {
                    KEY_A => allow_breve,
                    KEY_O | KEY_U => allow_horn,
                    _ => false,
                };
                if !eligible {
                    continue;
                }
                let entry = self.buffer.entry_at(i).copied().unwrap();
                if entry.has_tone_w() {
                    if !is_double_w_allowed(settings.input_method, code) {
                        continue;
                    }
                    // Undo horn/breve: if standalone `ư`, let check_for_standalone handle
                    if entry.is_standalone {
                        self.check_for_standalone_char(settings, code, is_caps, KEY_U);
                        return;
                    }
                    let eid = entry.id;
                    self.buffer.entry_mut(i).unwrap().set_tone_w(false);
                    self.buffer.append_key(code, is_caps, is_shifted);
                    self.buffer.remove_modifier_keystroke(eid, code);
                    let bs = len - i;
                    self.emit_replace_tail(settings, bs, len - i + 1, HookCodeState::Restore);
                    self.temp_disable_key = true;
                    return;
                }
                if !entry.has_tone() {
                    self.buffer.entry_mut(i).unwrap().set_tone_w(true);
                    self.buffer
                        .record_raw_keystroke(entry.id, code, is_caps, is_shifted);
                    let bs = len - i;
                    self.emit_replace_tail(settings, bs, len - i, HookCodeState::WillProcess);
                    modified = true;
                    break;
                }
            }
        }

        if modified {
            self.check_mark_position(settings, 0);
            return;
        }

        // Case 2: Telex / SimpleTelex2 standalone `w` -> `ư`
        if matches!(
            settings.input_method,
            InputMethod::Telex | InputMethod::SimpleTelex2 | InputMethod::Adaptive
        ) && code == KEY_W
        {
            self.check_for_standalone_char(settings, code, is_caps, KEY_U);
            return;
        }

        self.insert_key(settings, code, is_caps, is_shifted, true);
    }

    pub(crate) fn remove_mark(
        &mut self,
        settings: &EngineSettings,
        code: KeyCode,
        is_caps: bool,
        is_shifted: bool,
    ) {
        self.find_and_calculate_vowel(false);
        if self.vowel_count == 0 {
            self.insert_key(settings, code, is_caps, is_shifted, true);
            return;
        }

        let len = self.buffer.count();
        let mut removed_idx = None;
        for i in self.vowel_start_index..self.vowel_end_index {
            if let Some(e) = self.buffer.entry_mut(i) {
                if e.has_mark() {
                    e.set_mark(0);
                    removed_idx = Some(i);
                }
            }
        }

        if let Some(first_changed) = removed_idx {
            let bs = len - first_changed;
            self.emit_replace_tail(
                settings,
                bs,
                len - first_changed,
                HookCodeState::WillProcess,
            );
            // Record 'z'/'0' raw keystroke so Restore can reproduce what was typed
            if let Some(last_id) = self.buffer.last().map(|e| e.id) {
                self.buffer
                    .record_raw_keystroke(last_id, code, is_caps, is_shifted);
            }
        } else {
            self.insert_key(settings, code, is_caps, is_shifted, true);
        }
    }

    pub(crate) fn insert_mark_internal(
        &mut self,
        settings: &EngineSettings,
        tone: VNTone,
        raw_code: KeyCode,
        is_caps: bool,
        is_shifted: bool,
        allow_toggle_undo: bool,
    ) {
        self.find_and_calculate_vowel(true);
        if self.vowel_count == 0 {
            if allow_toggle_undo {
                self.insert_key(settings, raw_code, is_caps, is_shifted, true);
            }
            return;
        }

        let seq = self.get_current_vowel_sequence();
        if seq.is_empty() {
            if allow_toggle_undo {
                self.insert_key(settings, raw_code, is_caps, is_shifted, true);
            }
            return;
        }

        let first_consonant = self.detect_initial_consonant_tag();
        let pos_in_seq = calculate_tone_position(
            &seq,
            self.has_end_consonant,
            settings.use_modern_orthography,
            first_consonant,
            false,
        );
        let abs_idx = (self.vowel_start_index + pos_in_seq).min(self.buffer.count() - 1);
        let target_mask = tone.mark_mask();

        let len = self.buffer.count();
        // Find if any vowel currently carries a mark
        let mut prev_mark_idx = None;
        let mut prev_mark_mask = 0u32;
        for i in self.vowel_start_index..self.vowel_end_index {
            if let Some(e) = self.buffer.entry_at(i) {
                if e.has_mark() {
                    prev_mark_idx = Some(i);
                    prev_mark_mask = e.mark_mask();
                    break;
                }
            }
        }

        if allow_toggle_undo && prev_mark_mask == target_mask {
            // Double mark key ("nhâm" + "ff" -> "nhâmf"): clear mark and emit raw literal key
            if let Some(pidx) = prev_mark_idx {
                let eid = self.buffer.entry_at(pidx).unwrap().id;
                self.buffer.entry_mut(pidx).unwrap().set_mark(0);
                self.buffer.append_key(raw_code, is_caps, is_shifted);
                self.buffer.remove_modifier_keystroke(eid, raw_code);
                let bs = len - pidx;
                self.emit_replace_tail(settings, bs, len - pidx + 1, HookCodeState::Restore);
                self.temp_disable_key = true;
                return;
            }
        }

        // Clear any mark on other vowels, then set on `abs_idx`
        for i in self.vowel_start_index..self.vowel_end_index {
            if i != abs_idx {
                if let Some(e) = self.buffer.entry_mut(i) {
                    e.set_mark(0);
                }
            }
        }
        let target_id = self.buffer.entry_at(abs_idx).unwrap().id;
        self.buffer
            .entry_mut(abs_idx)
            .unwrap()
            .set_mark(target_mask);

        if allow_toggle_undo {
            self.buffer
                .record_raw_keystroke(target_id, raw_code, is_caps, is_shifted);
        }

        // Verify stop-final validity (`ch/t/c/p/k` only takes sắc/nặng)
        if settings.check_spelling {
            self.check_spelling(settings, false);
            if self.temp_disable_key && allow_toggle_undo {
                // Undo the mark we just applied and treat key as literal if stop-final conflict
                self.buffer
                    .entry_mut(abs_idx)
                    .unwrap()
                    .set_mark(prev_mark_mask);
                if let Some(pidx) = prev_mark_idx {
                    if pidx != abs_idx {
                        self.buffer
                            .entry_mut(pidx)
                            .unwrap()
                            .set_mark(prev_mark_mask);
                        self.buffer.entry_mut(abs_idx).unwrap().set_mark(0);
                    }
                }
                self.buffer.pop_raw_keystrokes(1);
                self.insert_key(settings, raw_code, is_caps, is_shifted, true);
                return;
            }
        }

        let start_redraw = prev_mark_idx.map_or(abs_idx, |p| p.min(abs_idx));
        let bs = len - start_redraw;
        self.emit_replace_tail(settings, bs, len - start_redraw, HookCodeState::WillProcess);
    }

    pub(crate) fn check_vowel_auto_fix(&mut self, settings: &EngineSettings, delta_bs: isize) {
        let len = self.buffer.count();
        if len <= 1 || len >= 32 {
            return;
        }
        self.find_and_calculate_vowel(true);
        if self.vowel_count == 0 {
            return;
        }

        let mut is_fixed = false;
        if len >= 3 {
            for i in (2..len).rev() {
                let k = self.chr(i);
                if matches!(k, KEY_N | KEY_C | KEY_I | KEY_M | KEY_P | KEY_T)
                    && self.chr(i - 1) == KEY_O
                    && self.chr(i - 2) == KEY_U
                {
                    let e2 = self.buffer.entry_at(i - 2).unwrap();
                    let e1 = self.buffer.entry_at(i - 1).unwrap();
                    if e1.has_tone_w() != e2.has_tone_w() && !e1.has_tone() && !e2.has_tone() {
                        self.buffer.entry_mut(i - 2).unwrap().set_tone_w(true);
                        self.buffer.entry_mut(i - 1).unwrap().set_tone_w(true);
                        is_fixed = true;
                        break;
                    }
                }
            }
        }

        if is_fixed {
            let tail_len = len - self.vowel_start_index;
            let bs = (tail_len as isize + delta_bs).max(0) as usize;
            self.emit_replace_tail(settings, bs, tail_len, HookCodeState::WillProcess);
        }
    }

    pub(crate) fn check_mark_position(&mut self, settings: &EngineSettings, delta_bs: isize) {
        let len = self.buffer.count();
        if len <= 1 || len >= 32 {
            return;
        }
        self.find_and_calculate_vowel(true);
        if self.vowel_count == 0 {
            return;
        }
        let has_glide_mark = self.vowel_start_index == 2
            && matches!((self.chr(0), self.chr(1)), (KEY_G, KEY_I) | (KEY_Q, KEY_U))
            && self.buffer.entry_at(1).is_some_and(|e| e.has_mark());
        if self.vowel_count < 2 && !has_glide_mark {
            return;
        }

        let seq = self.get_current_vowel_sequence();
        if !crate::vowel::is_valid_vowel_sequence(&seq) {
            return;
        }

        // Find current mark inside vowel cluster (or on 'i'/'u' of 'gi'/'qu' when a nucleus vowel follows)
        let scan_start = if has_glide_mark {
            1
        } else {
            self.vowel_start_index
        };
        let mut old_mark_abs = None;
        let mut old_mark_mask = 0u32;
        for i in scan_start..self.vowel_end_index {
            if let Some(e) = self.buffer.entry_at(i) {
                if e.has_mark() {
                    old_mark_abs = Some(i);
                    old_mark_mask = e.mark_mask();
                    break;
                }
            }
        }
        let Some(old_abs) = old_mark_abs else {
            return;
        };

        let first_cons = self.detect_initial_consonant_tag();
        let new_pos = calculate_tone_position(
            &seq,
            self.has_end_consonant,
            settings.use_modern_orthography,
            first_cons,
            false,
        );
        let new_abs = (self.vowel_start_index + new_pos).min(len - 1);
        if new_abs == old_abs {
            return;
        }

        self.buffer.entry_mut(old_abs).unwrap().set_mark(0);
        self.buffer
            .entry_mut(new_abs)
            .unwrap()
            .set_mark(old_mark_mask);

        let min_changed = old_abs.min(new_abs);
        let tail_len = len - min_changed;
        let bs = (tail_len as isize + delta_bs).max(0) as usize;
        self.emit_replace_tail(settings, bs, tail_len, HookCodeState::WillProcess);
    }

    fn detect_initial_consonant_tag(&self) -> Option<InitialConsonantTag> {
        if self.vowel_start_index == 0 {
            return None;
        }
        if self.vowel_start_index >= 2 && self.chr(0) == KEY_Q && self.chr(1) == KEY_U {
            return Some(InitialConsonantTag::Qu);
        }
        if self.vowel_start_index >= 2 && self.chr(0) == KEY_G && self.chr(1) == KEY_I {
            return Some(InitialConsonantTag::Gi);
        }
        Some(InitialConsonantTag::Other)
    }

    fn check_for_standalone_char(
        &mut self,
        settings: &EngineSettings,
        code: KeyCode,
        is_caps: bool,
        target_key: KeyCode,
    ) {
        let len = self.buffer.count();
        if len > 0 {
            let last_entry = self.buffer.entry_at(len - 1).copied().unwrap();
            if last_entry.base_key_code() == target_key && last_entry.has_tone_w() {
                // Reverse standalone: `ư` + `w` -> `w` (or `]` / `[`)
                let eid = last_entry.id;
                let e = self.buffer.entry_mut(len - 1).unwrap();
                e.set_base_key_code(code);
                e.set_tone_w(false);
                e.set_standalone(false);
                e.set_caps(is_caps);
                self.buffer.remove_modifier_keystroke(eid, code);
                self.buffer.record_raw_keystroke(eid, code, is_caps, false);
                self.emit_replace_tail(settings, 1, 1, HookCodeState::WillProcess);
                self.temp_disable_key = true;
                return;
            }
            if last_entry.base_key_code() == KEY_U && target_key == KEY_O {
                self.insert_key(settings, target_key, is_caps, false, false);
                let new_len = self.buffer.count();
                let e = self.buffer.entry_mut(new_len - 1).unwrap();
                e.set_tone_w(true);
                e.set_standalone(true);
                self.emit_replace_tail(settings, 0, 1, HookCodeState::WillProcess);
                return;
            }
        }

        let allowed = match len {
            0 => true,
            1 => {
                let prev = self.chr(0);
                !matches!(prev, KEY_A | KEY_E | KEY_I | KEY_O | KEY_Y | KEY_U)
                    && (settings.allow_consonant_zfwj
                        || !matches!(prev, KEY_Z | KEY_F | KEY_W | KEY_J))
            }
            2 => {
                let c0 = self.chr(0);
                let c1 = self.chr(1);
                matches!(
                    (c0, c1),
                    (KEY_K, KEY_H)
                        | (KEY_T, KEY_H)
                        | (KEY_T, KEY_R)
                        | (KEY_C, KEY_H)
                        | (KEY_N, KEY_H)
                        | (KEY_N, KEY_G)
                        | (KEY_G, KEY_H)
                        | (KEY_G, KEY_I)
                        | (KEY_P, KEY_H)
                )
            }
            _ => false,
        };

        if !allowed {
            self.insert_key(settings, code, is_caps, false, true);
            return;
        }

        let eid = self.buffer.append_entry(target_key, is_caps, false);
        self.buffer.record_raw_keystroke(eid, code, is_caps, false);
        let new_len = self.buffer.count();
        self.buffer
            .entry_mut(new_len - 1)
            .unwrap()
            .set_standalone(true);
        self.buffer.entry_mut(new_len - 1).unwrap().set_tone_w(true);
        self.emit_replace_tail(settings, 0, 1, HookCodeState::WillProcess);
    }

    pub(crate) fn handle_quick_telex(&mut self, code: KeyCode, is_caps: bool) -> bool {
        let len = self.buffer.count();
        if len == 0 {
            return false;
        }
        let prev = self.buffer.entry_at(len - 1).copied().unwrap();
        if prev.base_key_code() != code {
            return false;
        }
        let Some([first, second]) = quick_telex_pair(code) else {
            return false;
        };
        // Only apply at word start (len == 1) when vowel hasn't started yet
        if len > 1 {
            return false;
        }
        let prev_caps = prev.is_caps();
        self.buffer
            .entry_mut(len - 1)
            .unwrap()
            .set_base_key_code(first);
        let eid2 = self
            .buffer
            .append_entry(second, is_caps && prev_caps, false);
        let _ = eid2;
        self.buffer.record_raw_keystroke(eid2, code, is_caps, false);
        // Caller needs 1 backspace (the first 'c') and sends "ch" (2 chars)
        let mut output = smallvec::SmallVec::new();
        output.push(self.buffer.entry_at(0).unwrap().typed_data);
        output.push(self.buffer.entry_at(1).unwrap().typed_data);
        self.hook_state.state = HookCodeState::WillProcess;
        self.hook_state.backspace_count = 1;
        self.hook_state.new_char_count = 2;
        self.hook_state.output_chars = output;
        true
    }

    pub(crate) fn upper_case_first_character(&mut self) {
        let len = self.buffer.count();
        if len == 0 {
            return;
        }
        let first = self.buffer.entry_at(0).copied().unwrap();
        if !crate::data::is_letter_key(first.base_key_code()) || first.is_caps() {
            return;
        }
        let char_already_on_screen = self.hook_state.state != HookCodeState::DoNothing;
        self.buffer.entry_mut(0).unwrap().set_caps(true);
        self.hook_state.state = HookCodeState::WillProcess;
        self.hook_state.backspace_count = if char_already_on_screen { len } else { 0 };
        self.hook_state.new_char_count = len;
        self.hook_state.output_chars.clear();
        for e in self.buffer.entries() {
            self.hook_state.output_chars.push(e.typed_data);
        }
    }

    pub(crate) fn apply_early_literal_guard(
        &mut self,
        settings: &EngineSettings,
        user_dict: Option<&UserDictionary>,
        code: KeyCode,
        is_caps: bool,
        is_shifted: bool,
        displayed_before: usize,
    ) -> bool {
        if code == KEY_BACKSPACE
            || self.hook_state.state == HookCodeState::Restore
            || self.cursor_moved_since_reset
            || self.focus_changed_during_typing
            || self.buffer_desync_detected
        {
            return false;
        }
        if self.temp_disable_key && !self.has_vietnamese_processing() {
            return false;
        }
        if Self::is_vowel_producing_key(code, settings.input_method) {
            return false;
        }

        let Some(_reason) = self.dead_state_reason(settings) else {
            return false;
        };

        self.get_current_word_into_scratch(settings);
        if self
            .word_scratch
            .chars()
            .filter(|c| c.is_alphabetic())
            .count()
            < 2
        {
            return false;
        }
        let style = if settings.use_modern_orthography {
            DictionaryStyle::DauMoi
        } else {
            DictionaryStyle::DauCu
        };
        if contains_word(
            &self.word_scratch,
            style,
            user_dict,
            &mut self.spell_scratch,
        ) {
            return false;
        }

        let raw_slice = self.buffer.keystroke_sequence();
        if raw_slice.is_empty() || self.buffer.has_overflow() || raw_slice.len() > 32 {
            return false;
        }
        let mut raw: smallvec::SmallVec<[crate::buffer::RawKeystroke; 64]> =
            smallvec::SmallVec::from_slice(raw_slice);
        if raw.last().is_none_or(|k| k.key_code != code) {
            raw.push(crate::buffer::RawKeystroke {
                entry_id: 0,
                key_code: code,
                is_caps,
                is_shifted,
            });
        }

        self.hook_state.state = HookCodeState::Restore;
        self.hook_state.backspace_count = displayed_before;
        self.hook_state.new_char_count = raw.len();
        self.hook_state.output_chars.clear();
        for ks in &raw {
            self.hook_state.output_chars.push(ks.as_packed_raw());
        }

        self.buffer.clear();
        for ks in &raw {
            self.buffer
                .append_key(ks.key_code, ks.is_caps, ks.is_shifted);
        }
        self.force_literal_word = true;
        true
    }

    pub(crate) fn check_restore_if_wrong_spelling(
        &mut self,
        state: HookCodeState,
        settings: &EngineSettings,
    ) -> bool {
        if !self.temp_disable_key || self.buffer.is_empty() {
            return false;
        }
        if self.should_skip_restore_for_special_pattern(settings) {
            return false;
        }
        let raw = self.buffer.keystroke_sequence();
        if raw.is_empty() {
            return false;
        }
        self.hook_state.state = state;
        self.hook_state.backspace_count = self.buffer.count();
        self.hook_state.new_char_count = raw.len();
        self.hook_state.output_chars.clear();
        for ks in raw {
            self.hook_state.output_chars.push(ks.as_packed_raw());
        }
        true
    }

    fn should_skip_restore_for_special_pattern(&self, settings: &EngineSettings) -> bool {
        if settings.allow_consonant_zfwj {
            for e in self.buffer.entries() {
                if matches!(e.base_key_code(), KEY_Z | KEY_F | KEY_W | KEY_J) {
                    return true;
                }
            }
        }
        false
    }

    pub(crate) fn emit_replace_tail(
        &mut self,
        _settings: &EngineSettings,
        backspaces: usize,
        tail_count: usize,
        state: HookCodeState,
    ) {
        let len = self.buffer.count();
        let count = tail_count.min(len);
        let start = len - count;
        self.hook_state.state = state;
        self.hook_state.backspace_count = backspaces;
        self.hook_state.new_char_count = count;
        self.hook_state.output_chars.clear();
        for e in &self.buffer.entries()[start..len] {
            self.hook_state.output_chars.push(e.typed_data);
        }
    }
}
