// PORTED FROM crates/oneiron/src/engine_executor/repl/speech.rs @ fc850abbb26
// PORTED FROM crates/oneiron/src/engine_executor/host/say_result.rs @ fc850abbb26 (the refusals of `say(result)`)
//! What a completed run says last, and when it has said it already.
//!
//! A completed run's trailing words become its last word: the healed speech after its program when the reply had
//! one, else its console. Explicit speech is canonical about the TEXT: the last word is skipped only when a speech
//! the run already posted carries exactly these words (trimmed), over the whole run, not one step. A speech that
//! was not posted (parked, refused) hides nothing. A console past [`SPOKEN_TEXT_BYTES_MAX`] is said as a typed
//! result, never as prose. The post itself, its id (made from the run and the step), the reader child and the
//! witness question are the spine's.

/// The most bytes of a console said as prose; past it the console is said as a typed result (FIX 365).
pub const SPOKEN_TEXT_BYTES_MAX: u64 = 256 * 1024;

/// Where a completed run's last word comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LastWordSource {
    /// The run's `say(result)` already said the console's bytes: nothing more.
    AlreadySaid,
    /// The healed speech after the program.
    TrailingSpeech,
    /// The console, read up to [`SPOKEN_TEXT_BYTES_MAX`] bytes.
    ConsoleText,
    /// The console as a typed result: a bounded preview and the reads of the rest.
    ConsoleAsResult,
}

/// Where the last word comes from, in the old order: a console already said by `say(result)` (by its bytes, and only
/// when the reply had no speech of its own) says nothing more; then the speech; then the console as prose within
/// its bound, else as a result.
#[must_use]
pub const fn last_word_source(has_trailing_speech: bool, console_said_as_result: bool, console_bytes: u64) -> LastWordSource {
    if has_trailing_speech {
        LastWordSource::TrailingSpeech
    } else if console_said_as_result {
        LastWordSource::AlreadySaid
    } else if console_bytes > SPOKEN_TEXT_BYTES_MAX {
        LastWordSource::ConsoleAsResult
    } else {
        LastWordSource::ConsoleText
    }
}

/// The last word to post, from its text (the speech, or the console read within its bound): trimmed; `None` when
/// it is empty or a speech the run posted already said exactly it.
#[must_use]
pub fn last_word<'a, 's>(text: &'a str, posted_speech: impl IntoIterator<Item = &'s str>) -> Option<&'a str> {
    let text = text.trim();
    if text.is_empty() || posted_speech.into_iter().any(|spoken| spoken.trim() == text) {
        return None;
    }
    Some(text)
}

/// The moment the last word is dated: the step's frozen moment in milliseconds plus its order, in seconds.
#[must_use]
pub const fn last_word_moment_seconds(frozen_unix_ms: u64, order: u32) -> u64 {
    frozen_unix_ms.saturating_add(order as u64) / 1000
}

/// Why a `say(result)` says nothing: a range of a result (a speech says a whole result), or a reference to no result
/// of the run. `None` when it names a whole result the run holds.
#[must_use]
pub const fn say_result_refusal(names_a_range: bool, resolves: bool) -> Option<&'static str> {
    if names_a_range {
        Some("say_result_range")
    } else if !resolves {
        Some("unknown_handle")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_speech_comes_first_then_a_said_console_then_the_bound() {
        assert_eq!(last_word_source(true, true, u64::MAX), LastWordSource::TrailingSpeech);
        assert_eq!(last_word_source(false, true, 1), LastWordSource::AlreadySaid);
        assert_eq!(last_word_source(false, false, SPOKEN_TEXT_BYTES_MAX), LastWordSource::ConsoleText);
        assert_eq!(last_word_source(false, false, SPOKEN_TEXT_BYTES_MAX + 1), LastWordSource::ConsoleAsResult);
    }

    #[test]
    fn the_same_words_said_earlier_in_the_run_are_not_said_twice_but_other_words_are() {
        let posted = ["hello", "  the answer is 42  "];
        assert_eq!(last_word(" the answer is 42\n", posted), None);
        assert_eq!(last_word("the answer is 43", posted), Some("the answer is 43"));
        assert_eq!(last_word("  \n", []), None);
    }

    #[test]
    fn the_last_word_is_dated_from_the_frozen_moment_and_its_order() {
        assert_eq!(last_word_moment_seconds(1_700_000_000_999, 1), 1_700_000_001);
        assert_eq!(last_word_moment_seconds(u64::MAX, 5), u64::MAX / 1000);
    }

    #[test]
    fn say_result_refuses_a_range_before_an_unknown_handle() {
        assert_eq!(say_result_refusal(true, false), Some("say_result_range"));
        assert_eq!(say_result_refusal(false, false), Some("unknown_handle"));
        assert_eq!(say_result_refusal(false, true), None);
    }
}
