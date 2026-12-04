// PORTED FROM crates/oneiron-contracts/src/temporal.rs @ fc850abbb26
//! The phrase reader over running text, step by step: lines 656 to 848 of the old file.

use serde::{Deserialize, Serialize};

use super::grammar::{Tokens, hint_at, is_numeral, number_word, quantity_at, temporal_tokens};
use super::{TEMPORAL_MAX_PHRASES, TEMPORAL_MAX_TEXT_BYTES, TemporalRefusal, TemporalUnit};

/// One temporal phrase found in running text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemporalPhraseSpan {
    /// Byte offset of the phrase's first character.
    pub start: usize,
    /// Byte offset just past its last character.
    pub end: usize,
    /// `false` for a phrase that reads as a time the reader cannot resolve (`last several weeks`). `true` says the
    /// grammar resolves it; a reference may still refuse it (`60 years ago` is `BeforeEpoch` in 2024).
    pub resolved: bool,
}

/// Every temporal phrase [`super::temporal_hints_from_query`] would read in `text`, with its byte range, in reading
/// order. Refuses a text over [`TEMPORAL_MAX_TEXT_BYTES`] or with more than [`TEMPORAL_MAX_PHRASES`] phrases.
pub fn temporal_phrase_spans(text: &str) -> Result<Vec<TemporalPhraseSpan>, TemporalRefusal> {
    let spans: Vec<TemporalPhraseSpan> =
        temporal_phrase_steps(text, 0, usize::MAX, OpenPhrase::default(), true)?
            .into_iter()
            .filter_map(|step| {
                step.phrase.map(|resolved| TemporalPhraseSpan {
                    start: step.start,
                    end: step.end,
                    resolved,
                })
            })
            .collect();
    if spans.len() > TEMPORAL_MAX_PHRASES {
        return Err(TemporalRefusal::TooManyPhrases);
    }
    Ok(spans)
}

/// One step the reader takes through running text: a phrase, a count it reads past, one token it skips, or a part
/// of a phrase longer than a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemporalPhraseStep {
    /// Byte offset of the step's first character.
    pub start: usize,
    /// Byte offset just past its last character.
    pub end: usize,
    /// For a phrase, whether the reader resolves it; `None` for a count, a token or a part of a longer phrase.
    pub phrase: Option<bool>,
    /// The phrase the step leaves open: one that runs on past it.
    pub open: OpenPhrase,
}

/// A phrase the reader is inside when a step ends, because it runs past the bytes one step reads. It holds the
/// words read of it so far, as few as the grammar reads the same way: each by a word in `HELD_WORDS`, and the
/// number words of a count as one. A phrase that runs past a step is longer than any phrase the bounded reading
/// reports, so it reports none of it; the reader holds it only to go on past it where a reading of the whole text
/// does, and never restart inside it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenPhrase([u8; OPEN_WORDS]);

/// The most words an open phrase holds: an anchor, an article, `half`, `of`, an article.
const OPEN_WORDS: usize = 6;

/// The words an open phrase is held by. Each stands for every word the grammar reads the same way where it stands:
/// `a` for `an`, `couple` for `few` and `dozen`, `several` for `many`, `one` for a count's number words, `5` for a
/// numeral and `day` for a unit.
const HELD_WORDS: [&str; 13] = [
    "last", "past", "this", "next", "a", "couple", "several", "half", "of", "one", "and", "5",
    "day",
];

impl OpenPhrase {
    fn words(self) -> Vec<String> {
        self.0
            .iter()
            .take_while(|&&code| code != 0)
            .filter_map(|&code| Some((*HELD_WORDS.get(usize::from(code) - 1)?).to_owned()))
            .collect()
    }

    /// `words`, read so far of a phrase the grammar has not settled, held by the few that tell it the same.
    /// `None` for words no open phrase holds.
    fn hold(words: &[&str]) -> Option<Self> {
        let mut held = Vec::with_capacity(OPEN_WORDS);
        // While in a count's number words: whether the last is `and`, still waiting on the word after it.
        let mut count: Option<bool> = None;
        for &word in words {
            let counting = count.is_some() && matches!(word, "hundred" | "thousand" | "and");
            if number_word(word).is_some() || counting {
                if count.is_none() {
                    held.push("one");
                }
                count = Some(word == "and");
                continue;
            }
            if count.take() == Some(true) {
                held.push("and");
            }
            held.push(match word {
                "an" => "a",
                "few" | "dozen" => "couple",
                "many" => "several",
                word if TemporalUnit::from_token(word).is_some() => "day",
                word if is_numeral(word) => "5",
                word => word,
            });
            if held.len() > OPEN_WORDS {
                return None;
            }
        }
        if count == Some(true) {
            held.push("and");
        }
        let mut codes = [0; OPEN_WORDS];
        for (slot, word) in held.into_iter().enumerate() {
            let code = HELD_WORDS.iter().position(|&known| known == word)?;
            *codes.get_mut(slot)? = u8::try_from(code + 1).ok()?;
        }
        Some(Self(codes))
    }
}

/// The steps [`temporal_phrase_spans`] takes through `text`, from its first token that starts at or after `from`,
/// inside `open` when a step before left it open. Each step reads only the tokens that end within `max_bytes` of
/// its own start (one token at least), so it never runs longer unless it is one longer token. A phrase that runs
/// past what a step reads (one whose grammar would look at a token past them) stays open across as many steps as
/// it takes, reported as no phrase, and the reading goes on past it where a reading of the whole text does. `ends`
/// says `text` ends the text: where it does not, a token past it is as unread as one past a step's bound. A reading
/// that starts where a step ends, inside the phrase it leaves open, reads on as one from the start would. Refuses a
/// text over [`TEMPORAL_MAX_TEXT_BYTES`].
pub fn temporal_phrase_steps(
    text: &str,
    from: usize,
    max_bytes: usize,
    open: OpenPhrase,
    ends: bool,
) -> Result<Vec<TemporalPhraseStep>, TemporalRefusal> {
    if text.len() > TEMPORAL_MAX_TEXT_BYTES {
        return Err(TemporalRefusal::TextTooLong);
    }
    let (tokens, ranges) = temporal_tokens(text);
    let mut steps = Vec::new();
    let mut index = ranges.partition_point(|&(start, _)| start < from);
    let mut held = open.words();
    let mut reach = index;
    while index < tokens.len() {
        let start = ranges[index].0;
        reach = reach.max(index);
        while reach < tokens.len() && ranges[reach].1 - start <= max_bytes {
            reach += 1;
        }
        let last = reach.max(index + 1);
        let read = Tokens::after(&held, &tokens[index..last]);
        let found = hint_at(&read, 0);
        let step = |end: usize, phrase, open| TemporalPhraseStep {
            start,
            end: ranges[end - 1].1,
            phrase,
            open,
        };
        let unread = last < tokens.len() || !ends;
        if read.looked() > read.len()
            && unread
            && let Some(open) = OpenPhrase::hold(&read.words())
        {
            steps.push(step(last, None, open));
            held = open.words();
            index = last;
            continue;
        }
        if held.is_empty() {
            let (end, phrase) = match found {
                Some((end, expression)) => (end, Some(expression.is_some())),
                None => (
                    quantity_at(&read, 0).map_or(1, |(_, after)| after.max(1)),
                    None,
                ),
            };
            steps.push(step(index + end, phrase, OpenPhrase::default()));
            index += end;
        } else {
            // The open phrase ends after its last word, or, where it reads as no phrase, at the word that told:
            // the reading of the whole text restarts there too, with no phrase in between.
            let end = found
                .map_or(read.looked().saturating_sub(1), |(end, _)| end)
                .saturating_sub(held.len());
            if end > 0 {
                steps.push(step(index + end, None, OpenPhrase::default()));
            }
            index += end;
            held.clear();
        }
    }
    Ok(steps)
}
