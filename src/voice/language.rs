//! The languages voice is told to expect, as the status bar offers them.

/// Codes, and each language's name in itself.
pub const LANGUAGES: [(&str, &str); 10] = [
    ("vi", "Tiếng Việt"),
    ("en", "English"),
    ("ja", "日本語"),
    ("zh", "中文"),
    ("ko", "한국어"),
    ("fr", "Français"),
    ("de", "Deutsch"),
    ("es", "Español"),
    ("pt", "Português"),
    ("ru", "Русский"),
];

/// `language` in a word, for the status bar: any code of the config, not
/// only those above. Unset, the service finds it out from the speech.
pub fn short(language: Option<&str>) -> String {
    language.map_or_else(|| "Auto".into(), str::to_uppercase)
}

/// Whether `code`, "" for none, is the `language` that is set.
pub fn holds(code: &str, language: Option<&str>) -> bool {
    code.eq_ignore_ascii_case(language.unwrap_or(""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_language_is_shown_by_its_code() {
        assert_eq!(short(None), "Auto");
        assert_eq!(short(Some("vi")), "VI");
        assert_eq!(short(Some("pt-br")), "PT-BR");
        assert!(holds("", None) && holds("vi", Some("VI")));
        assert!(!holds("", Some("vi")) && !holds("vi", None) && !holds("pt", Some("pt-br")));
    }
}
