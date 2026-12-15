// PORTED FROM crates/oneiron/src/code_run/replay/cursor.rs @ fc850abbb26
// PORTED FROM crates/oneiron/src/code_run/replay/bridge.rs @ fc850abbb26
// PORTED FROM crates/oneiron/src/code_run/replay/position.rs @ fc850abbb26
//! The journal of a run's settled calls and its strict replay (CMODE-I2, CMODE-I3). Each call meets the entry at its
//! own number, by number and verb, and is answered with the stored answer, never a live effect. An entry keeps no
//! digest of the call's args: one a reader of the run can compute again confirms a guessed secret in them (the
//! lead's ruling 4 of the third mend). The check of the args waits on CODEH-N9 (a salt the run's erase takes).
//! A call that differs stops the replay with `codemode.diverged`. The key of an entry is the run and the call's
//! number (a18); the number and the moment are the bridge's, never the program's (ONE-1686).

use serde::{Deserialize, Serialize};

/// The word a replay stops with when a call differs from its entry.
pub const DIVERGED: &str = "codemode.diverged";

/// The most entries one run's journal holds: a ceiling on a count the program chooses.
pub const MAX_JOURNAL_ENTRIES: u64 = 1 << 20;

/// What a settled call was answered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CallAnswer {
    /// The verb's answer, inline.
    Inline(Vec<u8>),
    /// An answer longer than the inline bytes: kept as a result of the run, the program holds its handle.
    Kept { handle: String, len: u64 },
    /// The called verb refused with a typed refusal the program could handle: replayed as that refusal.
    VerbRefused { word: String },
    /// The Gate refused the call: replayed as the stop it was.
    GateRefused { word: String },
    /// The call failed: replayed as a stop, or as the failure where the cursor answers failed calls.
    Failed { word: String },
    /// The call's answer was erased: its effect ran, so it is always a stop.
    Erased,
    /// The inner act is done and its answer is not at hand (not kept, or withheld from this reader, #9225), with the
    /// runner's word: replayed as that same answer, never as a refusal or an empty output.
    NotAtHand { word: String },
    /// The verb answered, and the row keeps only this marker: neither the answer's bytes nor any digest of them (a
    /// reader of the run could test a guess against a digest). The bytes were handed to the guest in the act that
    /// asked and are not at hand to a replay (the lead's ruling until G100). Added at the end, so the stored forms
    /// above stay.
    AnswerWithheld,
    /// Still with the Gate. The act's identity is never journalled.
    Held,
}

/// One settled call of a run (`codemode.call`): its number, its verb, its moments and its answer; nothing the args
/// decide.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalEntry {
    pub number: u64,
    pub verb: String,
    pub started_at_ms: u64,
    pub finished_at_ms: u64,
    pub answer: CallAnswer,
}

/// Why an entry or a journal is not one fact.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JournalFault {
    FinishedBeforeStarted,
    NoVerb,
    NumbersNotContiguous,
    TooManyEntries,
    PositionPastTheJournal,
    SkipOutsideTheJournal,
}

impl JournalEntry {
    /// An entry for the call at `number`, checked as one fact: it cannot finish before it started, and it names
    /// a verb.
    pub fn record(
        number: u64,
        verb: &str,
        started_at_ms: u64,
        finished_at_ms: u64,
        answer: CallAnswer,
    ) -> Result<Self, JournalFault> {
        let entry = JournalEntry { number, verb: verb.to_owned(), started_at_ms, finished_at_ms, answer };
        entry.check()?;
        Ok(entry)
    }

    fn check(&self) -> Result<(), JournalFault> {
        if self.finished_at_ms < self.started_at_ms {
            return Err(JournalFault::FinishedBeforeStarted);
        }
        if self.verb.trim().is_empty() {
            return Err(JournalFault::NoVerb);
        }
        Ok(())
    }
}

/// A journal read back as one fact: each entry checked, numbered from 0 with no gap, under the ceiling.
pub fn check_journal(entries: &[JournalEntry]) -> Result<(), JournalFault> {
    if entries.len() as u64 > MAX_JOURNAL_ENTRIES {
        return Err(JournalFault::TooManyEntries);
    }
    for (expected, entry) in entries.iter().enumerate() {
        if entry.number != expected as u64 {
            return Err(JournalFault::NumbersNotContiguous);
        }
        entry.check()?;
    }
    Ok(())
}

/// How the call a replay meets differs from its entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Divergence {
    /// The entry sits at another number than the call.
    NumberDrift,
    /// The call names another verb.
    OtherVerb,
}

/// Why a replay stops at a call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplayStop {
    /// The call differs from its entry: `codemode.diverged`.
    Diverged { number: u64, why: Divergence },
    /// The journal holds no entry at this number.
    JournalEnded { number: u64 },
    /// The entry's call was refused by the Gate: replayed as that stop.
    GateRefused { number: u64, word: String },
    /// The entry's call failed: replayed as that stop.
    Failed { number: u64, word: String },
    /// The entry's answer was erased; its effect ran.
    Erased { number: u64 },
}

/// The stored answer of `entry` for the call of `verb` made at `number`, by the strict match: the entry sits at that
/// number and names that verb. A miss is a divergence, never a live call (FIX 7447 as the old cursor's spawn miss; FIX 7703 for a resumed step).
pub fn strict_replay_answer<'a>(
    entry: &'a JournalEntry,
    number: u64,
    verb: &str,
) -> Result<&'a CallAnswer, ReplayStop> {
    let diverged = |why| ReplayStop::Diverged { number, why };
    if entry.number != number {
        return Err(diverged(Divergence::NumberDrift));
    }
    if entry.verb != verb {
        return Err(diverged(Divergence::OtherVerb));
    }
    Ok(&entry.answer)
}

/// A cursor that replays a journal's entries in order. Positions are absolute: an entry is met at its own number,
/// as from the start, whatever position the cursor started at (PR-S1).
#[derive(Debug, Clone)]
pub struct JournalCursor<'a> {
    entries: &'a [JournalEntry],
    next: usize,
    answers_failed: bool,
}

impl<'a> JournalCursor<'a> {
    pub fn new(entries: &'a [JournalEntry]) -> Self {
        JournalCursor { entries, next: 0, answers_failed: false }
    }

    /// A cursor whose next call is the one at `start`. A position at the journal's end leaves no call; one past
    /// it is refused.
    pub fn from_position(entries: &'a [JournalEntry], start: u64) -> Result<Self, JournalFault> {
        let index = usize::try_from(start).map_err(|_| JournalFault::PositionPastTheJournal)?;
        if index > entries.len() {
            return Err(JournalFault::PositionPastTheJournal);
        }
        Ok(JournalCursor { entries, next: index, answers_failed: false })
    }

    /// This cursor, each entry whose call failed answering that failure as its first making did, never the stop
    /// (FIX ACTION-REPLAY-FAILED-ANSWERS-TRAP): an act made again under its own key. An erased answer still stops.
    pub fn answering_failed_calls(mut self) -> Self {
        self.answers_failed = true;
        self
    }

    /// Moves on to `position`, past entries no call of this replay meets (FIX 3608: a callable branch that left its
    /// load absent). Never backwards, never past the journal's end.
    pub fn skip_to(&mut self, position: u64) -> Result<(), JournalFault> {
        let index = usize::try_from(position).map_err(|_| JournalFault::SkipOutsideTheJournal)?;
        if index < self.next || index > self.entries.len() {
            return Err(JournalFault::SkipOutsideTheJournal);
        }
        self.next = index;
        Ok(())
    }

    pub fn consumed(&self) -> u64 {
        self.next as u64
    }

    pub fn is_complete(&self) -> bool {
        self.next == self.entries.len()
    }

    /// The stored answer for the next call, of `verb`. A call that differs stops the replay and
    /// does not move the cursor; a stored stop (a Gate's refusal, a failure, an erased answer) moves it, as the
    /// call it stands for was settled. A verb's typed refusal is handed back as the program first saw it.
    pub fn replay_next(&mut self, verb: &str) -> Result<&'a CallAnswer, ReplayStop> {
        let number = self.next as u64;
        let entry = self.entries.get(self.next).ok_or(ReplayStop::JournalEnded { number })?;
        let answer = strict_replay_answer(entry, number, verb)?;
        self.next += 1;
        match answer {
            CallAnswer::GateRefused { word } => Err(ReplayStop::GateRefused { number, word: word.clone() }),
            CallAnswer::Failed { word } if !self.answers_failed => Err(ReplayStop::Failed { number, word: word.clone() }),
            CallAnswer::Erased => Err(ReplayStop::Erased { number }),
            answer => Ok(answer),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn entry(number: u64, verb: &str, answer: CallAnswer) -> JournalEntry {
        JournalEntry::record(number, verb, 10, 20, answer).unwrap()
    }

    fn journal() -> Vec<JournalEntry> {
        vec![
            entry(0, "notes.read", CallAnswer::Inline(b"first".to_vec())),
            entry(1, "notes.write", CallAnswer::Kept { handle: "r0".into(), len: 900_000 }),
            entry(2, "notes.read", CallAnswer::VerbRefused { word: "notes.not_found".into() }),
        ]
    }

    #[test]
    fn an_entry_cannot_finish_before_it_started() {
        assert_eq!(JournalEntry::record(0, "v.x", 20, 10, CallAnswer::Erased), Err(JournalFault::FinishedBeforeStarted));
        assert_eq!(JournalEntry::record(0, " ", 1, 1, CallAnswer::Erased), Err(JournalFault::NoVerb));
    }

    #[test]
    fn a_journal_is_numbered_from_zero_with_no_gap() {
        let mut entries = journal();
        assert_eq!(check_journal(&entries), Ok(()));
        entries.remove(1);
        assert_eq!(check_journal(&entries), Err(JournalFault::NumbersNotContiguous));
    }

    #[test]
    fn a_replay_answers_each_call_from_its_entry_and_hands_back_a_verbs_refusal() {
        let entries = journal();
        let mut cursor = JournalCursor::new(&entries);
        assert_eq!(cursor.replay_next("notes.read"), Ok(&CallAnswer::Inline(b"first".to_vec())));
        assert!(matches!(cursor.replay_next("notes.write"), Ok(CallAnswer::Kept { .. })));
        assert!(matches!(cursor.replay_next("notes.read"), Ok(CallAnswer::VerbRefused { .. })));
        assert!(cursor.is_complete());
        assert_eq!(cursor.replay_next("notes.read"), Err(ReplayStop::JournalEnded { number: 3 }));
    }

    #[test]
    fn a_changed_second_call_stops_with_diverged_and_does_not_move_the_cursor() {
        let entries = journal();
        let mut cursor = JournalCursor::new(&entries);
        cursor.replay_next("notes.read").unwrap();
        let verb = cursor.replay_next("notes.read");
        assert_eq!(verb, Err(ReplayStop::Diverged { number: 1, why: Divergence::OtherVerb }));
        assert_eq!(cursor.consumed(), 1);
    }

    /// Ruling 4 of the third mend: the stored form of an entry is the same bytes whatever the args of its call were,
    /// so no byte of it is a function of the args a reader could compute again.
    #[test]
    fn an_entrys_stored_bytes_hold_no_function_of_the_args() {
        let stored = postcard::to_allocvec(&entry(0, "notes.read", CallAnswer::AnswerWithheld)).expect("plain data");
        let read: JournalEntry = postcard::from_bytes(&stored).expect("reads back");
        assert_eq!((read.number, read.verb.as_str()), (0, "notes.read"));
        assert_eq!(stored.len(), 1 + 1 + "notes.read".len() + 1 + 1 + 1, "number, verb, two moments, the marker: nothing else");
    }

    /// TODAY'S LIMIT (the reading of code-mode-4 on `strict_replay_answer`): a replay matches the verb and the
    /// number only. An entry keeps no args (ruling 4 of the third mend) and the cursor is handed none, so the same
    /// verb called again with other args answers from the journal and is not `codemode.diverged`. Harmless while the
    /// pack's Grant is empty; once a Grant is carried (c-carried-1b) the same verb with other args may be a
    /// different write. THIS TEST MUST TURN RED the day a Grant is carried: the run after c-carried-1b mends the
    /// match and turns this pin into the door that the changed args stop with `codemode.diverged`.
    #[test]
    fn todays_limit_replay_matches_verb_and_number_only_so_other_args_answer_from_the_journal() {
        // The first making called `notes.write` with the args `first-args`; the entry keeps the verb and the number.
        let entries = vec![entry(0, "notes.write", CallAnswer::Inline(b"wrote first-args".to_vec()))];
        // The re-run calls `notes.write` with the args `other-args`: the replay is handed the verb alone.
        let mut cursor = JournalCursor::new(&entries);
        assert_eq!(cursor.replay_next("notes.write"), Ok(&CallAnswer::Inline(b"wrote first-args".to_vec())), "answered from the journal");
        assert!(cursor.is_complete(), "the call with other args consumed the entry: no divergence, no live call");
        assert_eq!(strict_replay_answer(&entries[0], 0, "notes.write"), Ok(&entries[0].answer), "the strict match reads verb and number only");
    }

    #[test]
    fn an_entry_at_another_number_is_a_drift() {
        let entries = journal();
        let got = strict_replay_answer(&entries[1], 0, "notes.write");
        assert_eq!(got, Err(ReplayStop::Diverged { number: 0, why: Divergence::NumberDrift }));
    }

    #[test]
    fn a_gate_refusal_replays_as_a_stop_and_a_failure_only_where_failures_are_answered() {
        let entries = vec![
            entry(0, "mail.send", CallAnswer::GateRefused { word: "gate.refused".into() }),
            entry(1, "notes.read", CallAnswer::Failed { word: "notes.broken".into() }),
            entry(2, "notes.read", CallAnswer::Erased),
        ];
        let mut plain = JournalCursor::new(&entries);
        assert!(matches!(plain.replay_next("mail.send"), Err(ReplayStop::GateRefused { number: 0, .. })));
        assert!(matches!(plain.replay_next("notes.read"), Err(ReplayStop::Failed { number: 1, .. })));
        // FIX ACTION-REPLAY-FAILED-ANSWERS-TRAP: answered as the failure; an erased answer still stops.
        let mut again = JournalCursor::from_position(&entries, 1).unwrap().answering_failed_calls();
        assert!(matches!(again.replay_next("notes.read"), Ok(CallAnswer::Failed { .. })));
        assert_eq!(again.replay_next("notes.read"), Err(ReplayStop::Erased { number: 2 }));
    }

    #[test]
    fn positions_are_absolute_and_a_skip_never_goes_back_fix_3608() {
        let entries = journal();
        assert_eq!(JournalCursor::from_position(&entries, 4).err(), Some(JournalFault::PositionPastTheJournal));
        let mut cursor = JournalCursor::from_position(&entries, 3).unwrap();
        assert!(cursor.is_complete());
        let mut cursor2 = JournalCursor::from_position(&entries, 1).unwrap();
        assert_eq!(cursor2.skip_to(0), Err(JournalFault::SkipOutsideTheJournal));
        assert_eq!(cursor2.skip_to(4), Err(JournalFault::SkipOutsideTheJournal));
        cursor2.skip_to(2).unwrap();
        assert!(matches!(cursor2.replay_next("notes.read"), Ok(CallAnswer::VerbRefused { .. })));
        assert_eq!(cursor.skip_to(3), Ok(()));
    }

    proptest! {
        // CMODE-I3: a replay of the same calls answers every call from the journal, in order, and completes.
        #[test]
        fn the_same_calls_replay_whole(args in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 0..6), 0..12)) {
            let entries: Vec<_> = args.iter().enumerate()
                .map(|(n, a)| entry(n as u64, "v.read", CallAnswer::Inline(a.clone()))).collect();
            prop_assert_eq!(check_journal(&entries), Ok(()));
            let mut cursor = JournalCursor::new(&entries);
            for a in &args {
                prop_assert_eq!(cursor.replay_next("v.read"), Ok(&CallAnswer::Inline(a.clone())));
            }
            prop_assert!(cursor.is_complete());
        }
    }
}
