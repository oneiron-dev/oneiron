//! The fixed words of a notice (PORT of lines 12 to 54 of old
//! `crates/oneiron/src/outbound/served_sink/content.rs`): one line for each language, picked by the first part of
//! the contact's language tag, and the English line for any other language or none (FIX 4435). The lines are
//! files of the pack (`words/<subtag>.txt`), so no Setting holds free text for a notice.

use crate::declaration::{WORDS_EN, WORDS_JA};

/// The lines by primary subtag; the first is the line every other language reads.
const LINES: [(&str, &[u8]); 2] = [("en", WORDS_EN), ("ja", WORDS_JA)];

/// The line in `language` (a BCP 47 tag; `ja-JP` and `ja_JP` read `ja`, case apart), else the English line.
pub fn line_for(language: Option<&str>) -> &'static str {
    let primary = language.and_then(|tag| tag.split(['-', '_']).next()).map(str::to_ascii_lowercase);
    let bytes = LINES.iter().find(|(subtag, _)| primary.as_deref() == Some(*subtag)).unwrap_or(&LINES[0]).1;
    std::str::from_utf8(bytes).expect("the fixed words are UTF-8 files of the pack")
}
