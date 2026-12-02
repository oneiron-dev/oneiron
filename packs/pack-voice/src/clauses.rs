// PORTED FROM crates/oneiron-model/src/llm/subscribers.rs @ fc850abbb26 (lines 50 to 125, the voice chunker)
//! A reply's text is sent on to speech as clauses: a clause ends at a mark of the cadence's punctuation, or at
//! white space once it holds enough words, and the rest is the last clause when the text is done. The old
//! chunker's third rule, a clause sent after a wait with no new text, was a timer of the host: time is no part
//! of this module, and a caller with a clock asks [`ClauseCutter::done`] when its wait is over.

/// The cadence: the marks that end a clause, and how many words end one at white space.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cadence {
    punctuation: String,
    min_words: usize,
}

/// The old default marks.
pub const DEFAULT_PUNCTUATION: &str = ".!?;:,\n";
/// The old default count of words.
pub const DEFAULT_MIN_WORDS: usize = 6;

impl Cadence {
    /// `None` for a cadence of no words: it would send every character alone.
    #[must_use]
    pub fn new(punctuation: &str, min_words: usize) -> Option<Self> {
        (min_words > 0).then(|| Self { punctuation: punctuation.to_owned(), min_words })
    }
}

/// The byte length of the first SENTENCE of `text`: it ends after `.`, `!` or `?` where white space follows, or
/// after `。`, `！` or `？`; a text with no such end is one sentence. A line break alone ends none, and the white
/// space after a sentence starts the next, as it starts a clause. A sentence is what is judged before speech: its
/// ends are a few of the cadence's marks, so every sentence end of the default cadence is a clause end too.
#[must_use]
pub fn first_sentence(text: &str) -> usize {
    let mut previous = None;
    for (at, ch) in text.char_indices() {
        if ch.is_whitespace() && matches!(previous, Some('.' | '!' | '?')) {
            return at;
        }
        if matches!(ch, '。' | '！' | '？') {
            return at + ch.len_utf8();
        }
        previous = Some(ch);
    }
    text.len()
}

/// The text of one reply that has not been sent on yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClauseCutter {
    pending: String,
    cadence: Cadence,
}

impl ClauseCutter {
    #[must_use]
    pub fn new(cadence: Cadence) -> Self {
        Self { pending: String::new(), cadence }
    }

    /// A part of the reply's text: the clauses it completes, in order. A clause that is only white space says
    /// nothing and is dropped.
    pub fn text(&mut self, text: &str) -> Vec<String> {
        let mut clauses = Vec::new();
        // The words of the pending text are counted as they arrive, so a long text is read once.
        let mut words = self.pending.split_whitespace().count();
        let mut in_word = self.pending.chars().next_back().is_some_and(|last| !last.is_whitespace());
        for ch in text.chars() {
            self.pending.push(ch);
            if ch.is_whitespace() {
                in_word = false;
            } else if !in_word {
                in_word = true;
                words += 1;
            }
            if self.cadence.punctuation.contains(ch) || (ch.is_whitespace() && words >= self.cadence.min_words) {
                clauses.extend(self.done());
                (words, in_word) = (0, false);
            }
        }
        clauses
    }

    /// The text is done (or the caller's wait is over): what is pending is the last clause.
    pub fn done(&mut self) -> Option<String> {
        let text = std::mem::take(&mut self.pending);
        (!text.trim().is_empty()).then_some(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn cut(text: &str, min_words: usize) -> Vec<String> {
        let mut cutter = ClauseCutter::new(Cadence::new(DEFAULT_PUNCTUATION, min_words).unwrap());
        let mut clauses = cutter.text(text);
        clauses.extend(cutter.done());
        clauses
    }

    #[test]
    fn a_clause_ends_at_a_mark_or_at_white_space_after_enough_words_and_the_rest_is_the_last() {
        assert_eq!(cut("Yes, it is. One two three four five six seven eight", 6), ["Yes,", " it is.", " One two three four five six ", "seven eight"]);
        assert_eq!(cut("  \n ", 6), Vec::<String>::new(), "white space says nothing");
        assert_eq!(Cadence::new(DEFAULT_PUNCTUATION, 0), None, "a cadence of no words is refused");
    }

    fn sentences(mut text: &str) -> Vec<&str> {
        let mut sentences = Vec::new();
        while !text.is_empty() {
            let (sentence, rest) = text.split_at(first_sentence(text));
            sentences.push(sentence);
            text = rest;
        }
        sentences
    }

    #[test]
    fn a_sentence_ends_after_its_mark_where_white_space_follows_and_a_comma_a_number_or_a_line_break_ends_none() {
        assert_eq!(sentences("Yes, it is 3.14 now. Is it?\nA line\nbreak! 一つ。二つ"), ["Yes, it is 3.14 now.", " Is it?", "\nA line\nbreak!", " 一つ。", "二つ"]);
        assert_eq!(sentences("no end at all, none"), ["no end at all, none"]);
    }

    proptest! {
        // The sentences of a text are the text, in order, and none is empty: no byte is judged twice or never.
        #[test]
        fn the_sentences_are_the_text_in_order(text in "[a-c .,!?\n。]{0,60}") {
            let cut = sentences(&text);
            prop_assert_eq!(&cut.concat(), &text);
            prop_assert!(cut.iter().all(|sentence| !sentence.is_empty()));
        }

        // Nothing of the text is lost or said twice, however it arrives: the clauses of a text handed in whole
        // are the clauses of the same text handed in in two parts, and they are the text without the stretches
        // that are only white space.
        #[test]
        fn the_clauses_are_the_text_in_order_however_it_arrives(text in "[a-c .,!\n]{0,60}", at in 0_usize..60, min_words in 1_usize..5) {
            let whole = cut(&text, min_words);
            let split = at.min(text.len());
            let mut cutter = ClauseCutter::new(Cadence::new(DEFAULT_PUNCTUATION, min_words).unwrap());
            let mut parted = cutter.text(&text[..split]);
            parted.extend(cutter.text(&text[split..]));
            parted.extend(cutter.done());
            prop_assert_eq!(&whole, &parted);
            prop_assert!(whole.iter().all(|clause| !clause.trim().is_empty()));
            let kept: String = whole.concat().split_whitespace().collect();
            let said: String = text.split_whitespace().collect();
            prop_assert_eq!(kept, said);
            // Every clause but the last ends at a mark, or at white space with enough words.
            for clause in whole.iter().rev().skip(1) {
                let last = clause.chars().next_back().unwrap();
                prop_assert!(DEFAULT_PUNCTUATION.contains(last) || (last.is_whitespace() && clause.split_whitespace().count() >= min_words), "{clause:?}");
            }
        }
    }
}
