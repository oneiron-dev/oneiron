// PORTED FROM crates/oneiron/src/voice_cascade/heard.rs @ fc850abbb26
//! What the person heard of a reply, kept apart from the text the model
//! wrote (FIX 4899): after a cut the record holds what was played, not what
//! was written (VOICE-I6). The record's forms were the old
//! `oneiron-records/src/voice_cascade/heard.rs` (61 lines).
//!
//! The spine keeps one [`HeardLedger`] for each reply it speaks. Each clause
//! the render takes is one submission, numbered from 0 in the order it was
//! taken. As each submission's sound is queued to the player, the ledger
//! records where it falls in the reply's played stream. When the reply
//! stops or drains, the player's count of played samples, or the queued
//! count when the player reports none, makes the [`HeardPlayback`].
//!
//! A part-played submission's heard text comes only through a valid
//! [`SpeechAlignment`] its render supplied. Without one its text is
//! unknown: it is never cut by a guessed ratio of samples.

use serde::{Deserialize, Serialize};

/// The most clauses one reply's ledger holds. A ceiling set high: the next
/// is refused (`HeardRefusal::TooManyClauses`), and the spine ends the
/// reply's output.
pub const MAX_HEARD_CLAUSES: usize = 65_536;

/// Why the ledger refused a clause.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeardRefusal {
    /// More than [`MAX_HEARD_CLAUSES`] clauses in one reply.
    TooManyClauses,
}

/// Where a submission's text falls in its sound, as a render may report
/// it: `(char_end, sample_end)` pairs, each saying the text's first
/// `char_end` characters were spoken by sample `sample_end`. Both rise
/// through the list (`char_end` strictly), within the text's characters and
/// the sound's samples.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpeechAlignment {
    pub points: Vec<(usize, u64)>,
}

impl SpeechAlignment {
    /// Whether the alignment holds for `text` spoken in `samples` samples.
    fn fits(&self, text: &str, samples: u64) -> bool {
        let characters = text.chars().count();
        let mut last: Option<(usize, u64)> = None;
        !self.points.is_empty()
            && self.points.iter().all(|&(char_end, sample_end)| {
                let rises = last.is_none_or(|(char_before, sample_before)| {
                    char_end > char_before && sample_end >= sample_before
                });
                last = Some((char_end, sample_end));
                rises && (1..=characters).contains(&char_end) && sample_end <= samples
            })
    }

    /// The text spoken by `played` samples: up to the last point at or
    /// before it, empty before the first.
    fn heard(&self, text: &str, played: u64) -> String {
        let spoken = self
            .points
            .iter()
            .take_while(|&&(_, sample_end)| sample_end <= played)
            .last()
            .map_or(0, |&(char_end, _)| char_end);
        text.chars().take(spoken).collect()
    }
}

/// What the person heard of one reply, clause by clause.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeardPlayback {
    /// The reply's epoch.
    pub epoch: u64,
    /// Each clause handed to the render, in the order it took them.
    pub utterances: Vec<HeardUtterance>,
    /// What the played counts rest on.
    pub basis: HeardBasis,
}

impl HeardPlayback {
    /// The words the person heard, for the agent's turn after a cut
    /// (`// CHOICE[VOICE-2]`, new: the old host kept no lasting turn): the
    /// clauses heard in full, in order, then the heard part of the first
    /// part-played clause when an alignment placed one; the rule of
    /// [`heard_note`].
    #[must_use]
    pub fn heard_text(&self) -> String {
        let mut heard: Vec<&str> = self.full_clauses().collect();
        if let Some(part) = self.heard_part() {
            heard.push(part);
        }
        heard.join(" ")
    }

    fn full_clauses(&self) -> impl Iterator<Item = &str> {
        self.utterances
            .iter()
            .filter(|utterance| utterance.coverage == HeardCoverage::Full)
            .map(|utterance| utterance.text.trim())
    }

    fn heard_part(&self) -> Option<&str> {
        self.utterances
            .iter()
            .filter(|utterance| utterance.coverage == HeardCoverage::Partial)
            .find_map(|utterance| utterance.heard_text.as_deref())
            .map(str::trim)
            .filter(|part| !part.is_empty())
    }
}

// PORTED FROM crates/oneiron-server/src/voice_host/brain.rs @ fc850abbb26 (lines 888 to 951)
/// The note for the next reply on what the person heard of a reply (FIX
/// 4899): the clauses heard in full, then the heard part of the next one
/// when an alignment placed it. `written` is what a cut reply wrote: text
/// the render never took was never spoken. `None` when every clause was
/// heard in full and no written word went unspoken.
#[must_use]
pub fn heard_note(playback: &HeardPlayback, written: Option<&str>) -> Option<String> {
    let full: Vec<&str> = playback.full_clauses().collect();
    let submitted: usize = playback.utterances.iter().map(|utterance| visible_chars(&utterance.text)).sum();
    let unspoken = written.is_some_and(|written| visible_chars(written) > submitted);
    if full.len() == playback.utterances.len() && !unspoken {
        return None;
    }
    if playback.utterances.is_empty() {
        return Some("What the person heard of the answer above: nothing; none of it was spoken.".to_owned());
    }
    let basis = match playback.basis {
        HeardBasis::PlayerReport => "as their client reported it",
        HeardBasis::QueuedUpperBound => "at most, as their client reported nothing",
    };
    let mut note = format!(
        "What the person heard of the answer above ({basis}): {} of the {} sentences handed to speech in full",
        full.len(),
        playback.utterances.len()
    );
    if !full.is_empty() {
        note.push_str(": ");
        note.push_str(&full.iter().map(|text| format!("\"{text}\"")).collect::<Vec<_>>().join(" "));
    }
    note.push('.');
    if let Some(part) = playback.heard_part() {
        note.push_str(&format!(" Then part of the next one: \"{part}\"."));
    }
    note.push_str(" They did not hear the rest.");
    Some(note)
}

/// `text`'s characters other than whitespace: the clauses cut the written
/// text without changing it, so what the render took measures the same way.
fn visible_chars(text: &str) -> usize {
    text.chars().filter(|ch| !ch.is_whitespace()).count()
}

/// One clause of a reply: its text, its sound and how much of it played.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeardUtterance {
    /// The clause's number in its reply, from 0.
    pub submission: u64,
    /// The text handed to the render, whole.
    pub text: String,
    /// The sound's rate; 0 when no sound came back for it.
    pub sample_rate: u32,
    /// The sound's length in samples; 0 when no sound came back for it.
    pub samples: u64,
    /// How many of those samples played.
    pub played_samples: u64,
    pub coverage: HeardCoverage,
    /// What the person heard of `text`: all of it when the coverage is
    /// full, nothing when unplayed, and for a part-played clause the prefix
    /// its valid alignment places at the played count, or `None` when it
    /// has no alignment.
    pub heard_text: Option<String>,
}

/// How much of a clause's sound played.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HeardCoverage {
    Full,
    Partial,
    Unplayed,
}

/// What a record's played counts rest on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HeardBasis {
    /// The player named the samples it played.
    PlayerReport,
    /// The player named none: the counts are the samples queued to it, an
    /// upper bound on what played.
    QueuedUpperBound,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Submission {
    text: String,
    /// Where its sound starts in the reply's played stream, its rate, its
    /// length and its valid alignment, once its sound was queued.
    audio: Option<QueuedAudio>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct QueuedAudio {
    first_sample: u64,
    sample_rate: u32,
    samples: u64,
    alignment: Option<SpeechAlignment>,
}

/// What one reply queued to the player, clause by clause. A plain value
/// the spine carries between parts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeardLedger {
    epoch: u64,
    submissions: Vec<Submission>,
    /// Samples queued to the player so far.
    queued: u64,
}

impl HeardLedger {
    #[must_use]
    pub fn new(epoch: u64) -> Self {
        Self { epoch, submissions: Vec::new(), queued: 0 }
    }

    #[must_use]
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// A clause the render took: the reply's next submission.
    ///
    /// # Errors
    /// [`HeardRefusal::TooManyClauses`] past [`MAX_HEARD_CLAUSES`].
    pub fn clause(&mut self, text: String) -> Result<u64, HeardRefusal> {
        if self.submissions.len() >= MAX_HEARD_CLAUSES {
            return Err(HeardRefusal::TooManyClauses);
        }
        self.submissions.push(Submission { text, audio: None });
        Ok(self.submissions.len() as u64 - 1)
    }

    /// `submission`'s sound, queued to the player after all sound queued
    /// before it. An alignment that does not fit the text and the sound is
    /// dropped (`false`). A submission the ledger does not hold, or whose
    /// sound it already has, changes nothing.
    pub fn queued(
        &mut self,
        submission: u64,
        sample_rate: u32,
        samples: u64,
        alignment: Option<SpeechAlignment>,
    ) -> bool {
        let Some(entry) = usize::try_from(submission)
            .ok()
            .and_then(|at| self.submissions.get_mut(at))
            .filter(|entry| entry.audio.is_none())
        else {
            return false;
        };
        let offered = alignment.is_some();
        let alignment = alignment.filter(|alignment| alignment.fits(&entry.text, samples));
        let kept = !offered || alignment.is_some();
        entry.audio = Some(QueuedAudio { first_sample: self.queued, sample_rate, samples, alignment });
        self.queued = self.queued.saturating_add(samples);
        kept
    }

    /// The reply's record. `played` is the player's count of samples it
    /// played; a count past what was queued counts as what was queued.
    /// Without one, the record counts what was queued, an upper bound.
    #[must_use]
    pub fn playback(self, played: Option<u64>) -> HeardPlayback {
        let (played, basis) = match played {
            Some(played) => (played.min(self.queued), HeardBasis::PlayerReport),
            None => (self.queued, HeardBasis::QueuedUpperBound),
        };
        let utterances = (0_u64..)
            .zip(self.submissions)
            .map(|(submission, Submission { text, audio })| {
                let Some(audio) = audio else {
                    return HeardUtterance {
                        submission,
                        text,
                        sample_rate: 0,
                        samples: 0,
                        played_samples: 0,
                        coverage: HeardCoverage::Unplayed,
                        heard_text: None,
                    };
                };
                let played_samples = played.saturating_sub(audio.first_sample).min(audio.samples);
                let (coverage, heard_text) = if played_samples == 0 {
                    (HeardCoverage::Unplayed, None)
                } else if played_samples == audio.samples {
                    (HeardCoverage::Full, Some(text.clone()))
                } else {
                    let heard = audio.alignment.as_ref().map(|alignment| alignment.heard(&text, played_samples));
                    (HeardCoverage::Partial, heard)
                };
                HeardUtterance {
                    submission,
                    text,
                    sample_rate: audio.sample_rate,
                    samples: audio.samples,
                    played_samples,
                    coverage,
                    heard_text,
                }
            })
            .collect();
        HeardPlayback { epoch: self.epoch, utterances, basis }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ledger() -> HeardLedger {
        let mut ledger = HeardLedger::new(4);
        assert_eq!(ledger.clause("Hello there. ".to_owned()), Ok(0));
        assert_eq!(ledger.clause("How are you?".to_owned()), Ok(1));
        assert_eq!(ledger.clause("Never rendered.".to_owned()), Ok(2));
        assert!(ledger.queued(0, 24_000, 1_000, None));
        let alignment = SpeechAlignment { points: vec![(4, 300), (8, 600), (12, 1_000)] };
        assert!(ledger.queued(1, 24_000, 1_000, Some(alignment)));
        ledger
    }

    #[test]
    fn fix_4899_after_a_cut_the_record_holds_what_was_played_voice_i6() {
        let playback = ledger().playback(Some(1_650));
        assert_eq!(playback.basis, HeardBasis::PlayerReport);
        let coverage: Vec<_> = playback.utterances.iter().map(|u| u.coverage).collect();
        assert_eq!(coverage, vec![HeardCoverage::Full, HeardCoverage::Partial, HeardCoverage::Unplayed]);
        assert_eq!(playback.utterances[1].played_samples, 650);
        assert_eq!(playback.utterances[1].heard_text.as_deref(), Some("How are "));
        assert_eq!(playback.heard_text(), "Hello there. How are");
        assert_eq!(
            heard_note(&playback, None).as_deref(),
            Some(
                "What the person heard of the answer above (as their client reported it): 1 of the 3 \
                 sentences handed to speech in full: \"Hello there.\". Then part of the next one: \"How are\". \
                 They did not hear the rest."
            )
        );
    }

    #[test]
    fn fix_4899_the_note_is_none_when_all_was_heard_and_nothing_written_went_unspoken() {
        let mut ledger = HeardLedger::new(2);
        ledger.clause("All of it.".to_owned()).expect("taken");
        ledger.queued(0, 16_000, 10, None);
        let playback = ledger.playback(Some(10));
        assert_eq!(heard_note(&playback, None), None);
        assert_eq!(heard_note(&playback, Some("All of it.")), None);
        assert!(heard_note(&playback, Some("All of it. And more.")).is_some_and(|note| note.contains("1 of the 1")));
        let empty = HeardLedger::new(3).playback(None);
        assert_eq!(
            heard_note(&empty, Some("Never taken.")).as_deref(),
            Some("What the person heard of the answer above: nothing; none of it was spoken.")
        );
    }

    #[test]
    fn a_part_played_clause_with_no_alignment_has_no_guessed_text() {
        let mut ledger = HeardLedger::new(1);
        ledger.clause("Something long.".to_owned()).expect("taken");
        ledger.queued(0, 16_000, 1_000, None);
        let playback = ledger.playback(Some(500));
        assert_eq!(playback.utterances[0].coverage, HeardCoverage::Partial);
        assert_eq!(playback.utterances[0].heard_text, None);
        assert_eq!(playback.heard_text(), "");
    }

    #[test]
    fn an_alignment_that_does_not_fit_is_dropped() {
        let mut ledger = HeardLedger::new(1);
        ledger.clause("abc".to_owned()).expect("taken");
        ledger.clause("def".to_owned()).expect("taken");
        assert!(!ledger.queued(0, 16_000, 100, Some(SpeechAlignment { points: vec![(2, 50), (2, 60)] })));
        assert!(!ledger.queued(1, 16_000, 100, Some(SpeechAlignment { points: vec![(4, 50)] })));
        assert!(!ledger.queued(1, 16_000, 100, None), "sound already queued changes nothing");
        assert!(!ledger.queued(9, 16_000, 100, None), "no such clause changes nothing");
        let playback = ledger.playback(Some(150));
        assert_eq!(playback.utterances[1].heard_text, None);
    }

    #[test]
    fn with_no_report_the_queued_count_is_the_upper_bound_and_a_report_past_it_is_capped() {
        let playback = ledger().playback(None);
        assert_eq!(playback.basis, HeardBasis::QueuedUpperBound);
        assert_eq!(playback.utterances[1].coverage, HeardCoverage::Full);
        assert_eq!(ledger().playback(Some(u64::MAX)).utterances[1].played_samples, 1_000);
    }
}
