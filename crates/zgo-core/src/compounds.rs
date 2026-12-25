//! Offline index of common Vietnamese compounds used for ghost suggestions.

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::lexicon::fold_vi;

const VI_COMPOUNDS: &str = include_str!("../../../assets/dictionaries/vi-compounds.txt");

struct Index {
    /// Lowercase accented head -> continuations, most useful first.
    exact: HashMap<&'static str, Vec<&'static str>>,
    /// Unaccented head -> accented heads sharing that spelling.
    folded: HashMap<String, Vec<&'static str>>,
}

fn index() -> &'static Index {
    static INDEX: OnceLock<Index> = OnceLock::new();
    INDEX.get_or_init(|| {
        let mut exact = HashMap::new();
        let mut folded: HashMap<String, Vec<&'static str>> = HashMap::new();
        for line in VI_COMPOUNDS.lines() {
            let Some((head, tails)) = line.split_once(':') else {
                continue;
            };
            let head = head.trim();
            let tails: Vec<&'static str> = tails
                .split(',')
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .collect();
            if head.is_empty() || tails.is_empty() {
                continue;
            }
            folded.entry(fold_vi(head)).or_default().push(head);
            exact.insert(head, tails);
        }
        Index { exact, folded }
    })
}

/// Continuations of an exactly spelled head such as `"công"` or `"công ty"`.
pub(crate) fn continuations(head: &str) -> &'static [&'static str] {
    index()
        .exact
        .get(head.to_lowercase().as_str())
        .map_or(&[], Vec::as_slice)
}

/// Accented heads that an unaccented spelling may stand for (`"trien"` -> `["triển"]`).
pub(crate) fn accented_heads(unaccented: &str) -> &'static [&'static str] {
    index()
        .folded
        .get(fold_vi(unaccented).as_str())
        .map_or(&[], Vec::as_slice)
}

/// Builds the index ahead of the first keystroke.
pub fn warm_up_compounds() {
    let _ = index();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_entry_is_well_formed_and_unique() {
        let mut heads = std::collections::BTreeSet::new();
        for line in VI_COMPOUNDS.lines() {
            let (head, tails) = line.split_once(':').expect(line);
            assert!(heads.insert(head), "duplicate head {head}");
            for word in head.split(' ') {
                assert!(
                    crate::is_valid_vn_syllable(word),
                    "misspelled head {word:?} in {line:?}"
                );
            }
            let mut seen = std::collections::BTreeSet::new();
            for tail in tails.split(',').map(str::trim) {
                assert!(!tail.is_empty() && seen.insert(tail), "{line}");
                for word in tail.split(' ').filter(|w| !w.is_ascii()) {
                    assert!(
                        crate::is_valid_vn_syllable(word),
                        "misspelled {word:?} in {line:?}"
                    );
                }
            }
        }
        assert!(heads.len() > 700);
    }
}
