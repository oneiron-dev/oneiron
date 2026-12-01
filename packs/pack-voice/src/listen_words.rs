// PORTED FROM crates/oneiron/src/voice_cascade/backchannel.rs @ fc850abbb26
//! A listener's sound while the agent holds the floor (FIX 4899): "mm-hmm",
//! "yeah", "うん", "なるほど". It keeps the agent talking; it does not take the
//! floor or start a reply (VOICE-I5). Only the listening side is here.
//!
//! The list is the Setting `voice.listen.words` (a Map: language to its
//! words); [`SHIPPED_LISTEN_WORDS`] is its default, the old lexicon. The
//! spine builds one [`ListenWords`] from the Setting's values and asks it.

/// The shipped list for each language: the old `BACKCHANNEL_LEXICON` (CALLS,
/// FIX 4899), split by language. Matched whole, after the text is
/// normalised as [`ListenWords::is_listener_sound`] says; a text that is
/// several of them in a row ("oh, I see", "うんうん、なるほど") is one too.
pub const SHIPPED_LISTEN_WORDS: &[(&str, &[&str])] = &[
    (
        "en",
        &[
            "mm", "mhm", "mm-hmm", "uh-huh", "uh", "yeah", "yep", "yes", "right", "okay", "ok", "sure",
            "exactly", "i see", "got it", "oh", "ah", "hmm", "wow",
        ],
    ),
    (
        "ja",
        &[
            "うん", "うんうん", "はい", "はいはい", "はーい", "ええ", "そう", "そうそう", "そっか", "そうか",
            "そうですね", "そうなんだ", "なるほど", "なるほどね", "たしかに", "確かに", "へえ", "へぇ", "へー",
            "ふーん", "ほう", "ほー", "あー", "ああ",
        ],
    ),
];

/// The most words a list may hold, and the longest text it is asked about,
/// in characters. Ceilings set high: a list or a text past them is refused
/// (`ListenWordsRefusal`) or is no listener's sound.
pub const MAX_LISTEN_WORDS: usize = 4_096;
/// See [`MAX_LISTEN_WORDS`]. A text longer than this is never only a
/// listener's sound, whatever it holds.
pub const MAX_HEARD_TEXT_CHARS: usize = 16_384;

/// Why a list from `voice.listen.words` was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListenWordsRefusal {
    /// More than [`MAX_LISTEN_WORDS`] words across the languages.
    TooManyWords,
}

/// The listener's sounds, normalised once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListenWords {
    entries: Vec<Vec<char>>,
}

impl ListenWords {
    /// The list from the words of every language the Setting holds. A word
    /// with no letter or digit is dropped, as the old lexicon's filter did.
    ///
    /// # Errors
    /// [`ListenWordsRefusal::TooManyWords`] past [`MAX_LISTEN_WORDS`].
    pub fn from_words<'a>(words: impl IntoIterator<Item = &'a str>) -> Result<Self, ListenWordsRefusal> {
        let mut entries = Vec::new();
        for word in words {
            if entries.len() == MAX_LISTEN_WORDS {
                return Err(ListenWordsRefusal::TooManyWords);
            }
            let entry = normalised(word);
            if !entry.is_empty() {
                entries.push(entry);
            }
        }
        Ok(Self { entries })
    }

    /// The shipped list, every language.
    #[must_use]
    pub fn shipped() -> Self {
        let words = SHIPPED_LISTEN_WORDS.iter().flat_map(|(_, words)| words.iter().copied());
        Self::from_words(words).unwrap_or(Self { entries: Vec::new() })
    }

    /// Whether `text` is only a listener's sound: normalised (lowercase,
    /// every mark that is not a letter or a digit dropped with the
    /// whitespace, and each run of one repeated character folded to one),
    /// it is one or more entries, normalised the same way, in a row.
    /// Folding makes "mmm" and "mm" one word, and "mm-hmm" and "mhm"; a
    /// repeated entry ("yeah yeah", "はいはい") is entries in a row. A text
    /// with no letters or digits is none.
    #[must_use]
    pub fn is_listener_sound(&self, text: &str) -> bool {
        self.entries_in_row(text, false)
    }

    /// Whether `text` can still become a listener's sound as the person
    /// goes on (FIX 4899): entries in a row, then nothing or the start of
    /// one more entry. The start is matched by character, so an entry's
    /// first words ("i" of "i see") and an entry not yet finished ("yea"
    /// of "yeah", "なる" of "なるほど") both count. Such a partial is
    /// undecided: it does not take the floor.
    #[must_use]
    pub fn may_become_listener_sound(&self, text: &str) -> bool {
        self.entries_in_row(text, true)
    }

    /// Whether `text`, normalised, is entries in a row, and, when
    /// `open_end`, then the start of one more entry. Each place is reached
    /// once, so the walk is linear in the text times the list.
    fn entries_in_row(&self, text: &str, open_end: bool) -> bool {
        if text.chars().nth(MAX_HEARD_TEXT_CHARS).is_some() {
            return false;
        }
        let words = normalised(text);
        if words.is_empty() {
            return false;
        }
        let mut reached = vec![false; words.len() + 1];
        let mut places = vec![0];
        while let Some(at) = places.pop() {
            let rest = &words[at..];
            if rest.is_empty() || (open_end && self.entries.iter().any(|entry| entry.starts_with(rest))) {
                return true;
            }
            for entry in &self.entries {
                let next = at + entry.len();
                if rest.starts_with(entry) && !reached[next] {
                    reached[next] = true;
                    places.push(next);
                }
            }
        }
        false
    }
}

/// Whether `text` holds any letter or digit: words, not only marks.
#[must_use]
pub fn has_words(text: &str) -> bool {
    text.chars().any(char::is_alphanumeric)
}

/// `text` lowercased, with only its letters and digits, each run of one
/// repeated character folded to one.
fn normalised(text: &str) -> Vec<char> {
    let mut folded: Vec<char> = Vec::with_capacity(text.len());
    for character in text.chars().flat_map(char::to_lowercase) {
        if character.is_alphanumeric() && folded.last() != Some(&character) {
            folded.push(character);
        }
    }
    folded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fix_4899_listener_sounds_in_a_row_fold_and_ignore_marks() {
        let words = ListenWords::shipped();
        for text in ["mm-hmm", "Mmm.", "mhm", "yeah yeah", "Oh, I see!", "うんうん、なるほど", "はいはい"] {
            assert!(words.is_listener_sound(text), "{text}");
        }
        for text in ["", "...", "wait", "yeah but no", "なるほど、でも"] {
            assert!(!words.is_listener_sound(text), "{text}");
        }
    }

    #[test]
    fn fix_4899_an_unfinished_listener_sound_is_undecided() {
        let words = ListenWords::shipped();
        for text in ["i", "yea", "なる", "oh, i"] {
            assert!(words.may_become_listener_sound(text), "{text}");
            assert!(!words.is_listener_sound(text), "{text}");
        }
        assert!(!words.may_become_listener_sound("stop"));
    }

    #[test]
    fn the_list_is_the_settings_and_has_a_ceiling() {
        let words = ListenWords::from_words(["ja wohl"]).expect("one word");
        assert!(words.is_listener_sound("Ja wohl"));
        assert!(!words.is_listener_sound("yeah"));
        let many = vec!["x"; MAX_LISTEN_WORDS + 1];
        assert_eq!(ListenWords::from_words(many), Err(ListenWordsRefusal::TooManyWords));
        assert!(!words.is_listener_sound(&"ja wohl ".repeat(MAX_HEARD_TEXT_CHARS)));
    }

    #[test]
    fn has_words_needs_a_letter_or_a_digit() {
        assert!(has_words("a."));
        assert!(!has_words("?! …"));
    }
}
