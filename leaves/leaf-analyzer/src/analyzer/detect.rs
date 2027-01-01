// COPIED FROM crates/oneiron-retrieval/src/analyzer/detect.rs @ fc850abbb26
//! Language detection for one script run. A hint from a neighboring script must
//! never influence the choice of stemmer.

use whichlang::{Lang, detect_language as whichlang_detect};

use super::script::ScriptClass;
use super::token::LanguageHint;

pub const DETECT_WINDOW_BYTES: usize = 512;

// whichlang 0.1.1 guesses Italian for "running", German for "runs" and French
// for repeated "apple". Keep index and query stemming consistent on short or
// repetitive ASCII. Callers can supply an explicit language to override this.
const MIN_WHICHLANG_ASCII_BYTES: usize = 64;
const MIN_WHICHLANG_ASCII_UNIQUE_WORDS: usize = 3;

/// Detect a language from at most [`DETECT_WINDOW_BYTES`] bytes of text.
pub fn detect_with_whichlang(text: &str) -> Option<LanguageHint> {
    if text.is_empty() {
        return None;
    }
    let window = &text[..text.floor_char_boundary(DETECT_WINDOW_BYTES)];
    if window.is_ascii()
        && window.bytes().any(|b| b.is_ascii_alphabetic())
        && (window.len() < MIN_WHICHLANG_ASCII_BYTES || !has_enough_words(window))
    {
        return Some(LanguageHint::En);
    }
    map_whichlang_lang(whichlang_detect(window))
}

fn has_enough_words(text: &str) -> bool {
    let mut seen = [""; MIN_WHICHLANG_ASCII_UNIQUE_WORDS];
    let mut count = 0;
    for word in text.split(|ch: char| !ch.is_ascii_alphabetic()) {
        if word.is_empty() || seen[..count].iter().any(|w| w.eq_ignore_ascii_case(word)) {
            continue;
        }
        seen[count] = word;
        count += 1;
        if count == seen.len() {
            return true;
        }
    }
    false
}

pub fn map_whichlang_lang(lang: Lang) -> Option<LanguageHint> {
    match lang {
        Lang::Ara => Some(LanguageHint::Ar),
        Lang::Cmn => Some(LanguageHint::Zh),
        Lang::Deu => Some(LanguageHint::De),
        Lang::Eng => Some(LanguageHint::En),
        Lang::Fra => Some(LanguageHint::Fr),
        Lang::Hin => None,
        Lang::Ita => Some(LanguageHint::It),
        Lang::Jpn => Some(LanguageHint::Ja),
        Lang::Kor => Some(LanguageHint::Ko),
        Lang::Nld => Some(LanguageHint::Nl),
        Lang::Por => Some(LanguageHint::Pt),
        Lang::Rus => Some(LanguageHint::Ru),
        Lang::Spa => Some(LanguageHint::Es),
        Lang::Swe => Some(LanguageHint::Sv),
        Lang::Tur => Some(LanguageHint::Tr),
        Lang::Vie => Some(LanguageHint::Vi),
    }
}

pub fn infer_from_script(class: ScriptClass) -> Option<LanguageHint> {
    match class {
        ScriptClass::Greek => Some(LanguageHint::El),
        ScriptClass::Hiragana | ScriptClass::Katakana => Some(LanguageHint::Ja),
        ScriptClass::Hangul => Some(LanguageHint::Ko),
        ScriptClass::Hebrew => Some(LanguageHint::He),
        ScriptClass::Thai => Some(LanguageHint::Th),
        ScriptClass::Lao => Some(LanguageHint::Lo),
        ScriptClass::Khmer => Some(LanguageHint::Km),
        ScriptClass::Myanmar => Some(LanguageHint::My),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pure_ascii_latin_defaults_to_english() {
        assert_eq!(detect_with_whichlang("running"), Some(LanguageHint::En));
        assert_eq!(detect_with_whichlang("runs"), Some(LanguageHint::En));
        assert_eq!(
            detect_with_whichlang(&"apple ".repeat(20)),
            Some(LanguageHint::En)
        );
        let prose = "she runs every morning before work near the riverbank";
        assert_eq!(detect_with_whichlang(prose), Some(LanguageHint::En));
    }
}
