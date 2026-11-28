//! Vietnamese text-expansion Macro engine (`MacroManager.swift` + `VNEngineMacro.swift` parity).

use std::collections::HashMap;

use crate::convert_tool::{convert_code_table, to_capitalize};
use crate::types::CodeTable;

/// Text-expansion macro entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacroEntry {
    pub trigger: String,
    pub content: String,
}

/// Result of resolving a macro trigger against typed casing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacroMatch {
    pub trigger_len: usize,
    pub expanded: String,
}

/// Macro store with case-insensitive lookup and `auto_caps_macro` case adaptation.
#[derive(Debug, Clone, Default)]
pub struct MacroManager {
    /// Keyed by lowercased trigger -> `(original_trigger, expansion_unicode)`.
    macros: HashMap<String, MacroEntry>,
}

impl MacroManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_macro(&mut self, trigger: &str, content: &str) -> bool {
        let key = trigger.to_lowercase();
        if key.is_empty() {
            return false;
        }
        self.macros.insert(
            key,
            MacroEntry {
                trigger: trigger.to_string(),
                content: content.to_string(),
            },
        );
        true
    }

    pub fn remove_macro(&mut self, trigger: &str) -> bool {
        self.macros.remove(&trigger.to_lowercase()).is_some()
    }

    pub fn clear(&mut self) {
        self.macros.clear();
    }

    pub fn len(&self) -> usize {
        self.macros.len()
    }

    pub fn is_empty(&self) -> bool {
        self.macros.is_empty()
    }

    /// Looks up a typed buffer string against stored macros and adapts case + code table.
    pub fn find_macro(
        &self,
        typed_trigger: &str,
        auto_caps: bool,
        code_table: CodeTable,
    ) -> Option<MacroMatch> {
        if typed_trigger.is_empty() || self.macros.is_empty() {
            return None;
        }
        let lower_key = typed_trigger.to_lowercase();
        let entry = self.macros.get(&lower_key)?;

        let mut text = entry.content.clone();
        if auto_caps {
            let mut chars = typed_trigger.chars();
            let first = chars.next();
            let second = chars.next();
            let first_upper = first.is_some_and(|c| c.is_uppercase());
            let second_upper = second.is_some_and(|c| c.is_uppercase());

            if first_upper
                && (second_upper || second.is_none() && typed_trigger.chars().count() > 1)
            {
                text = text.to_uppercase();
            } else if first_upper && second.is_none() {
                // Single uppercase char trigger (e.g. "A" -> Title Case vs ALL CAPS: follow title case for safety)
                text = capitalize_first_char(&text);
            } else if first_upper {
                text = to_capitalize_first_or_preserve(&text);
            }
        }

        if code_table != CodeTable::Unicode {
            text = convert_code_table(&text, CodeTable::Unicode, code_table);
        }

        Some(MacroMatch {
            trigger_len: typed_trigger.chars().count(),
            expanded: text,
        })
    }

    /// Exports all macros in OpenKey/XKey-compatible `;Compatible OpenKey Macro Data` format.
    pub fn export_txt(&self) -> String {
        let mut out =
            String::from(";Compatible OpenKey Macro Data file for UniKey*** version=1 ***\n");
        let mut items: Vec<&MacroEntry> = self.macros.values().collect();
        items.sort_by(|a, b| a.trigger.cmp(&b.trigger));
        for item in items {
            out.push_str(&item.trigger);
            out.push(':');
            out.push_str(&item.content);
            out.push('\n');
        }
        out
    }

    /// Imports macros from OpenKey/XKey text format (`trigger:expansion` lines).
    pub fn import_txt(&mut self, data: &str, append: bool) -> usize {
        if !append {
            self.macros.clear();
        }
        let mut imported = 0;
        for line in data.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with(';') {
                continue;
            }
            if let Some((trigger, content)) = trimmed.split_once(':') {
                let t = trigger.trim();
                if !t.is_empty() && self.add_macro(t, content) {
                    imported += 1;
                }
            }
        }
        imported
    }
}

fn capitalize_first_char(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => {
            let mut out = String::with_capacity(s.len());
            for uc in first.to_uppercase() {
                out.push(uc);
            }
            out.push_str(chars.as_str());
            out
        }
        None => String::new(),
    }
}

fn to_capitalize_first_or_preserve(s: &str) -> String {
    let _ = to_capitalize;
    capitalize_first_char(s)
}
