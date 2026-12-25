//! Language catalog (24 languages) and provider-specific code mapping.

use serde::Serialize;

use crate::config::TranslateProviderKind;

/// Metadata for a supported source/target language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct LanguageInfo {
    /// Canonical internal code (e.g. `"auto"`, `"vi"`, `"en"`, `"zh"`, `"cht"`).
    pub code: &'static str,
    /// Vietnamese UI display label.
    pub vi_name: &'static str,
    /// English name used inside AI system prompts.
    pub en_name: &'static str,
    /// Native script display name.
    pub native_name: &'static str,
    /// Whether this script separates words with ASCII spaces.
    pub uses_space: bool,
}

/// Complete catalog of 24 supported languages (plus `"auto"` source detection).
pub const LANGUAGES: &[LanguageInfo] = &[
    LanguageInfo {
        code: "auto",
        vi_name: "Tự nhận diện",
        en_name: "auto-detected language",
        native_name: "Auto",
        uses_space: true,
    },
    LanguageInfo {
        code: "vi",
        vi_name: "Tiếng Việt",
        en_name: "Vietnamese",
        native_name: "Tiếng Việt",
        uses_space: true,
    },
    LanguageInfo {
        code: "en",
        vi_name: "Tiếng Anh",
        en_name: "English",
        native_name: "English",
        uses_space: true,
    },
    LanguageInfo {
        code: "zh",
        vi_name: "Tiếng Trung (Giản thể)",
        en_name: "Simplified Chinese",
        native_name: "简体中文",
        uses_space: false,
    },
    LanguageInfo {
        code: "cht",
        vi_name: "Tiếng Trung (Phồn thể)",
        en_name: "Traditional Chinese",
        native_name: "繁體中文",
        uses_space: false,
    },
    LanguageInfo {
        code: "ja",
        vi_name: "Tiếng Nhật",
        en_name: "Japanese",
        native_name: "日本語",
        uses_space: false,
    },
    LanguageInfo {
        code: "ko",
        vi_name: "Tiếng Hàn",
        en_name: "Korean",
        native_name: "한국어",
        uses_space: true,
    },
    LanguageInfo {
        code: "fr",
        vi_name: "Tiếng Pháp",
        en_name: "French",
        native_name: "Français",
        uses_space: true,
    },
    LanguageInfo {
        code: "de",
        vi_name: "Tiếng Đức",
        en_name: "German",
        native_name: "Deutsch",
        uses_space: true,
    },
    LanguageInfo {
        code: "es",
        vi_name: "Tiếng Tây Ban Nha",
        en_name: "Spanish",
        native_name: "Español",
        uses_space: true,
    },
    LanguageInfo {
        code: "ru",
        vi_name: "Tiếng Nga",
        en_name: "Russian",
        native_name: "Русский",
        uses_space: true,
    },
    LanguageInfo {
        code: "th",
        vi_name: "Tiếng Thái",
        en_name: "Thai",
        native_name: "ภาษาไทย",
        uses_space: false,
    },
    LanguageInfo {
        code: "pt",
        vi_name: "Tiếng Bồ Đào Nha",
        en_name: "Portuguese",
        native_name: "Português",
        uses_space: true,
    },
    LanguageInfo {
        code: "pt-br",
        vi_name: "Tiếng Bồ Đào Nha (Brazil)",
        en_name: "Brazilian Portuguese",
        native_name: "Português (Brasil)",
        uses_space: true,
    },
    LanguageInfo {
        code: "it",
        vi_name: "Tiếng Ý",
        en_name: "Italian",
        native_name: "Italiano",
        uses_space: true,
    },
    LanguageInfo {
        code: "ar",
        vi_name: "Tiếng Ả Rập",
        en_name: "Arabic",
        native_name: "العربية",
        uses_space: true,
    },
    LanguageInfo {
        code: "tr",
        vi_name: "Tiếng Thổ Nhĩ Kỳ",
        en_name: "Turkish",
        native_name: "Türkçe",
        uses_space: true,
    },
    LanguageInfo {
        code: "pl",
        vi_name: "Tiếng Ba Lan",
        en_name: "Polish",
        native_name: "Polski",
        uses_space: true,
    },
    LanguageInfo {
        code: "uk",
        vi_name: "Tiếng Ukraina",
        en_name: "Ukrainian",
        native_name: "Українська",
        uses_space: true,
    },
    LanguageInfo {
        code: "nl",
        vi_name: "Tiếng Hà Lan",
        en_name: "Dutch",
        native_name: "Nederlands",
        uses_space: true,
    },
    LanguageInfo {
        code: "cs",
        vi_name: "Tiếng Séc",
        en_name: "Czech",
        native_name: "Čeština",
        uses_space: true,
    },
    LanguageInfo {
        code: "sv",
        vi_name: "Tiếng Thụy Điển",
        en_name: "Swedish",
        native_name: "Svenska",
        uses_space: true,
    },
    LanguageInfo {
        code: "hu",
        vi_name: "Tiếng Hungary",
        en_name: "Hungarian",
        native_name: "Magyar",
        uses_space: true,
    },
    LanguageInfo {
        code: "la",
        vi_name: "Tiếng Latin",
        en_name: "Latin",
        native_name: "Latina",
        uses_space: true,
    },
];

/// Looks up a language entry by its canonical code (case-insensitive).
pub fn find_language(code: &str) -> Option<&'static LanguageInfo> {
    let lower = code.trim().to_ascii_lowercase();
    let normalized = match lower.as_str() {
        "zh-cn" | "zh-hans" => "zh",
        "zh-tw" | "zh-hk" | "zh-hant" => "cht",
        "auto-detect" => "auto",
        other => other,
    };
    LANGUAGES.iter().find(|l| l.code == normalized)
}

/// Maps an internal language code to the format expected by a specific provider.
pub fn provider_lang_code(provider: TranslateProviderKind, code: &str) -> &'static str {
    let canonical = find_language(code).map(|l| l.code).unwrap_or("auto");
    match provider {
        TranslateProviderKind::FreeGoogleGtx | TranslateProviderKind::FreeGoogleWeb => {
            match canonical {
                "zh" => "zh-CN",
                "cht" => "zh-TW",
                other => find_language(other).map(|l| l.code).unwrap_or("auto"),
            }
        }
        TranslateProviderKind::FreeMicrosoft => match canonical {
            "zh" => "zh-Hans",
            "cht" => "zh-Hant",
            "auto" => "auto-detect",
            other => find_language(other)
                .map(|l| l.code)
                .unwrap_or("auto-detect"),
        },
        TranslateProviderKind::AiOpenAiCompat
        | TranslateProviderKind::AiGemini
        | TranslateProviderKind::AiClaude => find_language(canonical)
            .map(|l| l.en_name)
            .unwrap_or("auto-detected language"),
    }
}

/// Returns a BCP-47 tag suitable for OS OCR/TTS engines (e.g. `"zh-Hans-CN"`, `"en-US"`, `"vi-VN"`).
pub fn os_bcp47_tag(code: &str) -> Option<&'static str> {
    match find_language(code)?.code {
        "auto" => None,
        "vi" => Some("vi-VN"),
        "en" => Some("en-US"),
        "zh" => Some("zh-Hans-CN"),
        "cht" => Some("zh-Hant-TW"),
        "ja" => Some("ja-JP"),
        "ko" => Some("ko-KR"),
        "fr" => Some("fr-FR"),
        "de" => Some("de-DE"),
        "es" => Some("es-ES"),
        "ru" => Some("ru-RU"),
        "th" => Some("th-TH"),
        "pt" => Some("pt-PT"),
        "pt-br" => Some("pt-BR"),
        "it" => Some("it-IT"),
        "ar" => Some("ar-SA"),
        "tr" => Some("tr-TR"),
        "pl" => Some("pl-PL"),
        "uk" => Some("uk-UA"),
        "nl" => Some("nl-NL"),
        "cs" => Some("cs-CZ"),
        "sv" => Some("sv-SE"),
        "hu" => Some("hu-HU"),
        "la" => Some("la"),
        _ => None,
    }
}

/// Returns `true` if at least a third of the words carry letters only Vietnamese uses.
pub fn looks_vietnamese(text: &str) -> bool {
    let is_vietnamese_letter = |c: char| {
        matches!(
            c,
            'đ' | 'Đ' | 'ă' | 'Ă' | 'ơ' | 'Ơ' | 'ư' | 'Ư' | '\u{1EA0}'..='\u{1EF9}'
        )
    };
    let (mut words, mut hits) = (0usize, 0usize);
    for word in text
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty())
        .take(400)
    {
        words += 1;
        hits += usize::from(word.chars().any(is_vietnamese_letter));
    }
    hits > 0 && hits * 3 >= words
}
