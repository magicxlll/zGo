//! Controlled machine-translation system prompts and case-preservation utilities.

use crate::types::{GlossaryEntry, TonePreset};

/// Builds a strict, formatting-preserving system prompt for BYOK LLM providers.
pub fn build_system_prompt(
    source_lang: &str,
    target_lang: &str,
    tone: TonePreset,
    glossary: &[GlossaryEntry],
) -> String {
    let source_desc = if source_lang.eq_ignore_ascii_case("auto") || source_lang.is_empty() {
        "the detected source language"
    } else {
        source_lang
    };
    let tone_instruction = match tone {
        TonePreset::Natural => "Use natural, idiomatic phrasing suitable for everyday writing.",
        TonePreset::TechnicalIt => {
            "Use precise software engineering / IT terminology; keep technical identifiers unchanged."
        }
        TonePreset::FormalEmail => {
            "Use polite, formal business register suitable for professional correspondence."
        }
    };

    let mut prompt = format!(
        "Translate the user text from {source_desc} to {target_lang}. \
         Output ONLY the translated text with no quotes, no preamble, and no explanations. \
         Preserve formatting, line breaks, inline code (`...`), URLs, and placeholders ({{x}}, %s). \
         {tone_instruction}"
    );

    if !glossary.is_empty() {
        prompt.push_str("\nGlossary (apply strictly):");
        for entry in glossary {
            if !entry.source_term.trim().is_empty() && !entry.target_term.trim().is_empty() {
                prompt.push_str(&format!(
                    "\n- {} => {}",
                    entry.source_term.trim(),
                    entry.target_term.trim()
                ));
            }
        }
    }

    prompt
}

/// Preserves ALL CAPS / lowercase / Capitalized casing patterns for short phrases
/// (XKey `TranslationService.preserveCase` parity).
pub fn preserve_case(original: &str, translated: &str) -> String {
    if original.is_empty() || translated.is_empty() {
        return translated.to_string();
    }

    let orig_upper = original.to_uppercase();
    let orig_lower = original.to_lowercase();
    let is_all_upper = original == orig_upper && original != orig_lower;
    let is_all_lower = original == orig_lower && original != orig_upper;

    if is_all_upper {
        return translated.to_uppercase();
    }
    if is_all_lower {
        return translated.to_lowercase();
    }

    let mut chars = original.chars();
    let is_capitalized = chars.next().is_some_and(|c| c.is_uppercase()) && {
        let rest = chars.as_str();
        !rest.is_empty() && rest == rest.to_lowercase() && rest != rest.to_uppercase()
    };

    if is_capitalized {
        let mut t_chars = translated.chars();
        if let Some(first) = t_chars.next() {
            let mut out = String::with_capacity(translated.len());
            for uc in first.to_uppercase() {
                out.push(uc);
            }
            for lc in t_chars.as_str().to_lowercase().chars() {
                out.push(lc);
            }
            return out;
        }
    }

    translated.to_string()
}
