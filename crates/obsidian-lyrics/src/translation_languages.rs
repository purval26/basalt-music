use serde::Serialize;

/// One language the translate button can translate lyrics *into*.
/// Mirrors `TranslationLanguages.kt`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslationLanguage {
    pub code: &'static str,
    pub fallback_name: &'static str,
}

/// Every language Google Translate offers, in the order its own picker lists them.
pub const TRANSLATION_LANGUAGES: &[TranslationLanguage] = &[
    TranslationLanguage { code: "af", fallback_name: "Afrikaans" },
    TranslationLanguage { code: "sq", fallback_name: "Albanian" },
    TranslationLanguage { code: "am", fallback_name: "Amharic" },
    TranslationLanguage { code: "ar", fallback_name: "Arabic" },
    TranslationLanguage { code: "hy", fallback_name: "Armenian" },
    TranslationLanguage { code: "as", fallback_name: "Assamese" },
    TranslationLanguage { code: "ay", fallback_name: "Aymara" },
    TranslationLanguage { code: "az", fallback_name: "Azerbaijani" },
    TranslationLanguage { code: "bm", fallback_name: "Bambara" },
    TranslationLanguage { code: "eu", fallback_name: "Basque" },
    TranslationLanguage { code: "be", fallback_name: "Belarusian" },
    TranslationLanguage { code: "bn", fallback_name: "Bengali" },
    TranslationLanguage { code: "bho", fallback_name: "Bhojpuri" },
    TranslationLanguage { code: "bs", fallback_name: "Bosnian" },
    TranslationLanguage { code: "bg", fallback_name: "Bulgarian" },
    TranslationLanguage { code: "ca", fallback_name: "Catalan" },
    TranslationLanguage { code: "ceb", fallback_name: "Cebuano" },
    TranslationLanguage { code: "ny", fallback_name: "Chichewa" },
    TranslationLanguage { code: "zh-CN", fallback_name: "Chinese (Simplified)" },
    TranslationLanguage { code: "zh-TW", fallback_name: "Chinese (Traditional)" },
    TranslationLanguage { code: "co", fallback_name: "Corsican" },
    TranslationLanguage { code: "hr", fallback_name: "Croatian" },
    TranslationLanguage { code: "cs", fallback_name: "Czech" },
    TranslationLanguage { code: "da", fallback_name: "Danish" },
    TranslationLanguage { code: "dv", fallback_name: "Dhivehi" },
    TranslationLanguage { code: "doi", fallback_name: "Dogri" },
    TranslationLanguage { code: "nl", fallback_name: "Dutch" },
    TranslationLanguage { code: "en", fallback_name: "English" },
    TranslationLanguage { code: "eo", fallback_name: "Esperanto" },
    TranslationLanguage { code: "et", fallback_name: "Estonian" },
    TranslationLanguage { code: "ee", fallback_name: "Ewe" },
    TranslationLanguage { code: "tl", fallback_name: "Filipino" },
    TranslationLanguage { code: "fi", fallback_name: "Finnish" },
    TranslationLanguage { code: "fr", fallback_name: "French" },
    TranslationLanguage { code: "fy", fallback_name: "Frisian" },
    TranslationLanguage { code: "gl", fallback_name: "Galician" },
    TranslationLanguage { code: "ka", fallback_name: "Georgian" },
    TranslationLanguage { code: "de", fallback_name: "German" },
    TranslationLanguage { code: "el", fallback_name: "Greek" },
    TranslationLanguage { code: "gn", fallback_name: "Guarani" },
    TranslationLanguage { code: "gu", fallback_name: "Gujarati" },
    TranslationLanguage { code: "ht", fallback_name: "Haitian Creole" },
    TranslationLanguage { code: "ha", fallback_name: "Hausa" },
    TranslationLanguage { code: "haw", fallback_name: "Hawaiian" },
    TranslationLanguage { code: "iw", fallback_name: "Hebrew" },
    TranslationLanguage { code: "hi", fallback_name: "Hindi" },
    TranslationLanguage { code: "hmn", fallback_name: "Hmong" },
    TranslationLanguage { code: "hu", fallback_name: "Hungarian" },
    TranslationLanguage { code: "is", fallback_name: "Icelandic" },
    TranslationLanguage { code: "ig", fallback_name: "Igbo" },
    TranslationLanguage { code: "ilo", fallback_name: "Ilocano" },
    TranslationLanguage { code: "id", fallback_name: "Indonesian" },
    TranslationLanguage { code: "ga", fallback_name: "Irish" },
    TranslationLanguage { code: "it", fallback_name: "Italian" },
    TranslationLanguage { code: "ja", fallback_name: "Japanese" },
    TranslationLanguage { code: "jw", fallback_name: "Javanese" },
    TranslationLanguage { code: "kn", fallback_name: "Kannada" },
    TranslationLanguage { code: "kk", fallback_name: "Kazakh" },
    TranslationLanguage { code: "km", fallback_name: "Khmer" },
    TranslationLanguage { code: "rw", fallback_name: "Kinyarwanda" },
    TranslationLanguage { code: "gom", fallback_name: "Konkani" },
    TranslationLanguage { code: "ko", fallback_name: "Korean" },
    TranslationLanguage { code: "kri", fallback_name: "Krio" },
    TranslationLanguage { code: "ku", fallback_name: "Kurdish (Kurmanji)" },
    TranslationLanguage { code: "ckb", fallback_name: "Kurdish (Sorani)" },
    TranslationLanguage { code: "ky", fallback_name: "Kyrgyz" },
    TranslationLanguage { code: "lo", fallback_name: "Lao" },
    TranslationLanguage { code: "la", fallback_name: "Latin" },
    TranslationLanguage { code: "lv", fallback_name: "Latvian" },
    TranslationLanguage { code: "ln", fallback_name: "Lingala" },
    TranslationLanguage { code: "lt", fallback_name: "Lithuanian" },
    TranslationLanguage { code: "lg", fallback_name: "Luganda" },
    TranslationLanguage { code: "lb", fallback_name: "Luxembourgish" },
    TranslationLanguage { code: "mk", fallback_name: "Macedonian" },
    TranslationLanguage { code: "mai", fallback_name: "Maithili" },
    TranslationLanguage { code: "mg", fallback_name: "Malagasy" },
    TranslationLanguage { code: "ms", fallback_name: "Malay" },
    TranslationLanguage { code: "ml", fallback_name: "Malayalam" },
    TranslationLanguage { code: "mt", fallback_name: "Maltese" },
    TranslationLanguage { code: "mi", fallback_name: "Maori" },
    TranslationLanguage { code: "mr", fallback_name: "Marathi" },
    TranslationLanguage { code: "mni-Mtei", fallback_name: "Meiteilon (Manipuri)" },
    TranslationLanguage { code: "lus", fallback_name: "Mizo" },
    TranslationLanguage { code: "mn", fallback_name: "Mongolian" },
    TranslationLanguage { code: "my", fallback_name: "Myanmar (Burmese)" },
    TranslationLanguage { code: "ne", fallback_name: "Nepali" },
    TranslationLanguage { code: "no", fallback_name: "Norwegian" },
    TranslationLanguage { code: "or", fallback_name: "Odia (Oriya)" },
    TranslationLanguage { code: "om", fallback_name: "Oromo" },
    TranslationLanguage { code: "ps", fallback_name: "Pashto" },
    TranslationLanguage { code: "fa", fallback_name: "Persian" },
    TranslationLanguage { code: "pl", fallback_name: "Polish" },
    TranslationLanguage { code: "pt", fallback_name: "Portuguese" },
    TranslationLanguage { code: "pa", fallback_name: "Punjabi" },
    TranslationLanguage { code: "qu", fallback_name: "Quechua" },
    TranslationLanguage { code: "ro", fallback_name: "Romanian" },
    TranslationLanguage { code: "ru", fallback_name: "Russian" },
    TranslationLanguage { code: "sm", fallback_name: "Samoan" },
    TranslationLanguage { code: "sa", fallback_name: "Sanskrit" },
    TranslationLanguage { code: "gd", fallback_name: "Scots Gaelic" },
    TranslationLanguage { code: "nso", fallback_name: "Sepedi" },
    TranslationLanguage { code: "sr", fallback_name: "Serbian" },
    TranslationLanguage { code: "st", fallback_name: "Sesotho" },
    TranslationLanguage { code: "sn", fallback_name: "Shona" },
    TranslationLanguage { code: "sd", fallback_name: "Sindhi" },
    TranslationLanguage { code: "si", fallback_name: "Sinhala" },
    TranslationLanguage { code: "sk", fallback_name: "Slovak" },
    TranslationLanguage { code: "sl", fallback_name: "Slovenian" },
    TranslationLanguage { code: "so", fallback_name: "Somali" },
    TranslationLanguage { code: "es", fallback_name: "Spanish" },
    TranslationLanguage { code: "su", fallback_name: "Sundanese" },
    TranslationLanguage { code: "sw", fallback_name: "Swahili" },
    TranslationLanguage { code: "sv", fallback_name: "Swedish" },
    TranslationLanguage { code: "tg", fallback_name: "Tajik" },
    TranslationLanguage { code: "ta", fallback_name: "Tamil" },
    TranslationLanguage { code: "tt", fallback_name: "Tatar" },
    TranslationLanguage { code: "te", fallback_name: "Telugu" },
    TranslationLanguage { code: "th", fallback_name: "Thai" },
    TranslationLanguage { code: "ti", fallback_name: "Tigrinya" },
    TranslationLanguage { code: "ts", fallback_name: "Tsonga" },
    TranslationLanguage { code: "tr", fallback_name: "Turkish" },
    TranslationLanguage { code: "tk", fallback_name: "Turkmen" },
    TranslationLanguage { code: "ak", fallback_name: "Twi" },
    TranslationLanguage { code: "uk", fallback_name: "Ukrainian" },
    TranslationLanguage { code: "ur", fallback_name: "Urdu" },
    TranslationLanguage { code: "ug", fallback_name: "Uyghur" },
    TranslationLanguage { code: "uz", fallback_name: "Uzbek" },
    TranslationLanguage { code: "vi", fallback_name: "Vietnamese" },
    TranslationLanguage { code: "cy", fallback_name: "Welsh" },
    TranslationLanguage { code: "xh", fallback_name: "Xhosa" },
    TranslationLanguage { code: "yi", fallback_name: "Yiddish" },
    TranslationLanguage { code: "yo", fallback_name: "Yoruba" },
    TranslationLanguage { code: "zu", fallback_name: "Zulu" },
];

/// Display name for `code` (case-insensitive lookup), mirroring `translationLanguageName`.
pub fn translation_language_name(code: &str) -> String {
    let trimmed = code.trim();
    if trimmed.is_empty() {
        return "Follows app language".to_owned();
    }
    let lower = trimmed.to_ascii_lowercase();
    let name = TRANSLATION_LANGUAGES
        .iter()
        .find(|entry| entry.code.to_ascii_lowercase() == lower)
        .map(|entry| entry.fallback_name)
        .unwrap_or(trimmed);
    capitalize_first(name)
}

fn capitalize_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        None => String::new(),
        Some(first) => {
            let mut out = String::with_capacity(s.len());
            for upper in first.to_uppercase() {
                out.push(upper);
            }
            out.push_str(chars.as_str());
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contains_all_133_languages() {
        assert_eq!(TRANSLATION_LANGUAGES.len(), 133);
    }

    #[test]
    fn translation_language_name_resolves_known_blank_and_unknown() {
        assert_eq!(translation_language_name(""), "Follows app language");
        assert_eq!(translation_language_name("   "), "Follows app language");
        assert_eq!(translation_language_name("hi"), "Hindi");
        assert_eq!(translation_language_name("zh-CN"), "Chinese (Simplified)");
        assert_eq!(translation_language_name("zh-cn"), "Chinese (Simplified)");
        assert_eq!(translation_language_name("mni-Mtei"), "Meiteilon (Manipuri)");
        assert_eq!(translation_language_name("iw"), "Hebrew");
        assert_eq!(translation_language_name("jw"), "Javanese");
        assert_eq!(translation_language_name("tl"), "Filipino");
        assert_eq!(translation_language_name("xx-unknown"), "Xx-unknown");
    }
}
