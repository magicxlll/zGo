//! Vietnamese syllable structure validation (onset + rime + tone), allocation-light and offline.

/// Onsets ordered longest-first so greedy matching picks `ngh` before `ng` before `n`.
const ONSETS: &[&str] = &[
    "ngh", "ch", "gh", "gi", "kh", "ng", "nh", "ph", "qu", "th", "tr", "b", "c", "d", "đ", "g",
    "h", "k", "l", "m", "n", "p", "q", "r", "s", "t", "v", "x", "",
];

/// Toneless rimes accepted by standard Vietnamese orthography.
const RIMES: &[&str] = &[
    "a", "ac", "ach", "ai", "am", "an", "ang", "anh", "ao", "ap", "at", "au", "ay", "ăc", "ăm",
    "ăn", "ăng", "ăp", "ăt", "âc", "âm", "ân", "âng", "âp", "ât", "âu", "ây", "e", "ec", "em",
    "en", "eng", "eo", "ep", "et", "ê", "êch", "êm", "ên", "ênh", "êp", "êt", "êu", "i", "ia",
    "ich", "im", "in", "inh", "ip", "it", "iu", "iêc", "iêm", "iên", "iêng", "iêp", "iêt", "iêu",
    "o", "oa", "oac", "oach", "oai", "oam", "oan", "oang", "oanh", "oao", "oap", "oat", "oay",
    "oăc", "oăm", "oăn", "oăng", "oăt", "oc", "oe", "oen", "oeo", "oet", "oi", "om", "on", "ong",
    "ooc", "oong", "op", "ot", "ô", "ôc", "ôi", "ôm", "ôn", "ông", "ôp", "ôt", "ơ", "ơi", "ơm",
    "ơn", "ơp", "ơt", "u", "ua", "uân", "uâng", "uât", "uây", "uc", "uê", "uêch", "uênh", "ui",
    "um", "un", "ung", "uơ", "uôc", "uôi", "uôm", "uôn", "uông", "uôt", "up", "ut", "uy", "uya",
    "uych", "uyên", "uyêt", "uyn", "uynh", "uyt", "uyu", "ư", "ưa", "ưc", "ưi", "ưm", "ưng", "ươc",
    "ươi", "ươm", "ươn", "ương", "ươp", "ươt", "ươu", "ưt", "ưu", "y", "yêm", "yên", "yêng", "yêt",
    "yêu", "ynh", "yt",
];

/// Splits a lowercase vowel into its toneless form and tone index (`0` = no tone mark).
fn split_tone(c: char) -> (char, u8) {
    const ROWS: &[(char, &str)] = &[
        ('a', "áàảãạ"),
        ('ă', "ắằẳẵặ"),
        ('â', "ấầẩẫậ"),
        ('e', "éèẻẽẹ"),
        ('ê', "ếềểễệ"),
        ('i', "íìỉĩị"),
        ('o', "óòỏõọ"),
        ('ô', "ốồổỗộ"),
        ('ơ', "ớờởỡợ"),
        ('u', "úùủũụ"),
        ('ư', "ứừửữự"),
        ('y', "ýỳỷỹỵ"),
    ];
    if c.is_ascii() {
        return (c, 0);
    }
    for (base, toned) in ROWS {
        if let Some(pos) = toned.chars().position(|t| t == c) {
            return (*base, pos as u8 + 1);
        }
    }
    (c, 0)
}

/// Returns `true` if `word` is a single well-formed Vietnamese syllable (case-insensitive, NFC).
///
/// `hẻ` and `nghiêng` pass; `filé`, `clás`, `ứindơ`, and `nghành` do not.
pub fn is_valid_vn_syllable(word: &str) -> bool {
    let mut toneless = String::with_capacity(word.len());
    let mut tone = 0u8;
    let mut chars = 0usize;
    for c in word.chars().flat_map(char::to_lowercase) {
        chars += 1;
        if chars > 7 || !c.is_alphabetic() {
            return false;
        }
        let (base, t) = split_tone(c);
        if t != 0 {
            if tone != 0 {
                return false;
            }
            tone = t;
        }
        toneless.push(base);
    }
    if toneless.is_empty() {
        return false;
    }

    ONSETS.iter().any(|onset| {
        let Some(rime) = toneless.strip_prefix(onset) else {
            return false;
        };
        if !RIMES.contains(&rime) {
            return false;
        }
        let first = rime.chars().next().unwrap_or(' ');
        let front = matches!(first, 'e' | 'ê' | 'i' | 'y');
        let spelling_ok = match *onset {
            "ngh" | "gh" => front,
            "ng" | "g" => !front || (*onset == "g" && matches!(rime, "i" | "in")),
            "k" => front,
            "c" => !front,
            // A bare `q` is tolerated for informal spellings such as `qả` / `qở`.
            "qu" => !matches!(first, 'u' | 'ư' | 'o'),
            _ => true,
        };
        // Stop codas only carry sắc or nặng.
        let stop = rime.ends_with(['c', 'p', 't']) || rime.ends_with("ch");
        spelling_ok && (!stop || matches!(tone, 0 | 1 | 5))
    })
}

/// Returns `true` if `word` is at most three consonants and a Vietnamese rime, or the beginning of
/// one, whatever the spelling rules say: `ká`, `zớ`, and `việ` pass, `kubernêts` does not.
pub fn has_vn_rime(word: &str) -> bool {
    let toneless: String = word
        .chars()
        .flat_map(char::to_lowercase)
        .map(|c| split_tone(c).0)
        .collect();
    let is_vowel = |c: char| "aăâeêioôơuưy".contains(c);
    let Some(start) = toneless.find(is_vowel) else {
        return false;
    };
    toneless[..start].chars().count() <= 3
        && RIMES
            .iter()
            .any(|rime| rime.starts_with(&toneless[start..]))
}

#[cfg(test)]
mod tests {
    use super::{has_vn_rime, is_valid_vn_syllable};

    #[test]
    fn loose_rime_check() {
        for w in ["ká", "KÁ", "zớ", "fỏ", "năng", "việ"] {
            assert!(has_vn_rime(w), "{w}");
        }
        for w in ["kubernêts", "năgn", "ng", ""] {
            assert!(!has_vn_rime(w), "{w}");
        }
    }

    #[test]
    fn accepts_real_syllables() {
        for w in [
            "hẻ",
            "tiếng",
            "Việt",
            "NGHIÊNG",
            "quốc",
            "quyển",
            "gì",
            "giữa",
            "gìn",
            "ở",
            "yêu",
            "khuỷu",
            "rượu",
            "thuở",
            "ngoằn",
            "quả",
            "qả",
            "xoong",
            "đường",
            "huýt",
            "quýnh",
        ] {
            assert!(is_valid_vn_syllable(w), "{w}");
        }
    }

    #[test]
    fn rejects_mangled_english_and_misspellings() {
        for w in [
            "filé",
            "clás",
            "ứindơ",
            "statú",
            "fỏ",
            "nghành",
            "cể",
            "kà",
            "tèt",
            "",
            "a1",
            "wá",
            "zô",
            "đượcc",
        ] {
            assert!(!is_valid_vn_syllable(w), "{w}");
        }
    }
}
