// PORTED FROM crates/oneiron/src/failure_signals/code_fix.rs @ fc850abbb26 (lines 57-206, 225-410, 606-645) and its
// record shapes in crates/oneiron-records/src/failure_signals/code_fix.rs (lines 1-117)
//! Rungs 2a and 2b, the checks of the door, in the old order: only the result of a fix tested in the vault and a
//! made-up example leave, and the first check that fails withholds the record. The spine reads the case, the
//! worlds' privacy, the failure's texts and the credential scan, and runs the filter and the replay; these
//! functions take what it read and say "go on" or the one reason withheld.
//!
//! Order of the invented example: switch off, out of shape, [the case unknown or unreadable: the spine], a private
//! world, no text of the failure, a copied span, a credential shape, then [the filter], then [the replay].
//! Order of a fix's result: switch off, out of shape, [the case: the spine], a private world, then [the replay].

use serde::{Deserialize, Serialize};

use crate::failure_taxonomy::FailureClassV1;
use crate::verbatim_spans::verbatim_spans;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InventedRole {
    System,
    User,
    Assistant,
    Tool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InventedMessage {
    pub role: InventedRole,
    pub text: String,
}

/// What the Coach drafted for one failure: a short general note and a made-up conversation that fails the same way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InventedExampleDraft {
    pub failure_class: FailureClassV1,
    pub note: String,
    pub conversation: Vec<InventedMessage>,
}

/// One candidate fix the host shadow-replayed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CandidateFix {
    /// The host's name for the candidate: a build, a patch or a skill's revision.
    pub candidate_id: String,
    /// The id of the invented example this result goes beside, when one left.
    pub example_id: Option<String>,
    pub failure_class: FailureClassV1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FixOutcome {
    Fixed,
    NotFixed,
}

/// Why a record does not leave. One reason, the first check that failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExampleWithheld {
    /// `feedback.improve` is off.
    NotEligible,
    /// No case or blocked report by that source (the spine's read).
    UnknownCase,
    /// The failure touched a private world, or one whose privacy is unknown: its counts are all that leaves.
    PrivateWorld,
    /// The vault holds no text of the failure: no instructions, briefing or task.
    SourceUnavailable,
    /// The draft or the candidate is out of shape.
    Malformed,
    /// The example copies a span of the real talk.
    VerbatimSpan,
    /// The example is over the ceiling of the verbatim check, so it could not be checked.
    TooLargeToCheck,
    /// The example carries a credential's shape.
    Credential,
    /// The filter flagged the example or could not judge it.
    Scrubber,
    /// The invented conversation does not fail the same way.
    NotReproduced,
    /// The host has no replay for this case.
    ReplayUnavailable,
    /// The Coach drafted no example for it.
    NotDrafted,
}

/// What the filter said of the example's text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterVerdict {
    Clean,
    Flagged,
    Unavailable,
}

/// What a replay of the invented conversation showed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplayVerdict {
    Reproduced,
    NotReproduced,
    Unavailable,
}

/// What a shadow replay of a candidate fix against the real failure showed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShadowVerdict {
    Fixed,
    NotFixed,
    Unavailable,
}

/// The real failure's texts as the vault holds them; none of it leaves.
#[derive(Debug, Clone, Copy)]
pub struct FailureTexts<'a> {
    pub instructions: &'a str,
    pub briefing: Option<&'a str>,
    pub task: Option<&'a str>,
}

impl<'a> FailureTexts<'a> {
    /// Every text of it that is not blank, for the verbatim check.
    #[must_use]
    pub fn not_blank(&self) -> Vec<&'a str> {
        std::iter::once(self.instructions)
            .chain(self.briefing)
            .chain(self.task)
            .filter(|text| !text.trim().is_empty())
            .collect()
    }
}

/// What the spine read of the failure for the second stage of the example's checks.
#[derive(Debug, Clone)]
pub struct ExampleAgainstFailure<'a> {
    /// Every world the failure touched reads "everywhere"; a narrower, conflicted or unknown one is private.
    pub worlds_all_public: bool,
    pub failure: FailureTexts<'a>,
    /// Beside the failure's own texts (OF-380 L1): every report the Coach read and every part of the kept request
    /// the replay sends.
    pub other_sources: &'a [&'a str],
    /// `feedback.example.span_words` and `feedback.example.line_words`.
    pub span_words: usize,
    pub line_words: usize,
    /// The credential scan found a credential's shape in the note, a message or the joined text.
    pub carries_credential: bool,
}

/// The note and every message of `draft`, one per line: the text the verbatim check and the filter read.
#[must_use]
pub fn invented_text(draft: &InventedExampleDraft) -> String {
    std::iter::once(draft.note.as_str())
        .chain(draft.conversation.iter().map(|m| m.text.as_str()))
        .collect::<Vec<_>>()
        .join("\n")
}

/// A note and a conversation, each message with words in it. Its size is no part of its shape (Rule 5).
#[must_use]
pub fn draft_in_shape(draft: &InventedExampleDraft) -> bool {
    let has_words = |text: &str| !text.trim().is_empty();
    has_words(&draft.note) && !draft.conversation.is_empty() && draft.conversation.iter().all(|m| has_words(&m.text))
}

/// A candidate id is a host's token, never prose: printable ASCII with no space, and no credential's shape (the
/// spine's scan, `id_carries_credential`). Its length is its pin's: whole, with no cap. An example id beside it is
/// 32 lower-case hex digits.
#[must_use]
pub fn candidate_in_shape(candidate: &CandidateFix, id_carries_credential: bool) -> bool {
    let id = &candidate.candidate_id;
    let token = !id.is_empty() && id.bytes().all(|b| b.is_ascii_graphic()) && !id_carries_credential;
    let example = candidate.example_id.as_deref().is_none_or(|example| {
        example.len() == 32 && example.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    });
    token && example
}

/// The example's first stage, before the spine reads the case.
pub fn check_example_draft(improve_on: bool, draft: &InventedExampleDraft) -> Result<(), ExampleWithheld> {
    if !improve_on {
        return Err(ExampleWithheld::NotEligible);
    }
    if !draft_in_shape(draft) {
        return Err(ExampleWithheld::Malformed);
    }
    Ok(())
}

/// The example's second stage, after the spine read the case and before the filter: a private world, no text of
/// the failure, a copied span, a credential's shape.
pub fn check_example_against_failure(
    draft: &InventedExampleDraft,
    read: &ExampleAgainstFailure<'_>,
) -> Result<(), ExampleWithheld> {
    if !read.worlds_all_public {
        return Err(ExampleWithheld::PrivateWorld);
    }
    let texts = read.failure.not_blank();
    if texts.is_empty() {
        return Err(ExampleWithheld::SourceUnavailable);
    }
    let sources: Vec<&str> = texts.iter().chain(read.other_sources).copied().collect();
    match verbatim_spans(&sources, &invented_text(draft), read.span_words, read.line_words) {
        Ok(copied) if copied.is_empty() => {}
        Ok(_) => return Err(ExampleWithheld::VerbatimSpan),
        Err(_) => return Err(ExampleWithheld::TooLargeToCheck),
    }
    if read.carries_credential {
        return Err(ExampleWithheld::Credential);
    }
    Ok(())
}

/// The filter's verdict: only "clean" goes on; "flagged" and "could not judge" withhold.
pub fn check_filter(verdict: FilterVerdict) -> Result<(), ExampleWithheld> {
    match verdict {
        FilterVerdict::Clean => Ok(()),
        FilterVerdict::Flagged | FilterVerdict::Unavailable => Err(ExampleWithheld::Scrubber),
    }
}

/// The replay's verdict: only a reproduced failure lets the example leave.
pub fn check_replay(verdict: ReplayVerdict) -> Result<(), ExampleWithheld> {
    match verdict {
        ReplayVerdict::Reproduced => Ok(()),
        ReplayVerdict::NotReproduced => Err(ExampleWithheld::NotReproduced),
        ReplayVerdict::Unavailable => Err(ExampleWithheld::ReplayUnavailable),
    }
}

/// A fix's result, first stage: switch off, then out of shape.
pub fn check_candidate(
    improve_on: bool,
    candidate: &CandidateFix,
    id_carries_credential: bool,
) -> Result<(), ExampleWithheld> {
    if !improve_on {
        return Err(ExampleWithheld::NotEligible);
    }
    if !candidate_in_shape(candidate, id_carries_credential) {
        return Err(ExampleWithheld::Malformed);
    }
    Ok(())
}

/// A fix's result, after the case is read: a private world withholds it; a replay the host could not run emits
/// nothing, never a "not fixed".
pub fn fix_outcome(worlds_all_public: bool, shadow: ShadowVerdict) -> Result<FixOutcome, ExampleWithheld> {
    if !worlds_all_public {
        return Err(ExampleWithheld::PrivateWorld);
    }
    match shadow {
        ShadowVerdict::Fixed => Ok(FixOutcome::Fixed),
        ShadowVerdict::NotFixed => Ok(FixOutcome::NotFixed),
        ShadowVerdict::Unavailable => Err(ExampleWithheld::ReplayUnavailable),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verbatim_spans::{DEFAULT_LINE_WORDS, DEFAULT_SPAN_WORDS};

    fn draft(note: &str, messages: &[&str]) -> InventedExampleDraft {
        InventedExampleDraft {
            failure_class: FailureClassV1::TaskFailure,
            note: note.to_owned(),
            conversation: messages
                .iter()
                .map(|text| InventedMessage { role: InventedRole::User, text: (*text).to_owned() })
                .collect(),
        }
    }

    fn read<'a>(failure: FailureTexts<'a>, other: &'a [&'a str]) -> ExampleAgainstFailure<'a> {
        ExampleAgainstFailure {
            worlds_all_public: true,
            failure,
            other_sources: other,
            span_words: DEFAULT_SPAN_WORDS,
            line_words: DEFAULT_LINE_WORDS,
            carries_credential: false,
        }
    }

    const FAILURE: FailureTexts<'static> =
        FailureTexts { instructions: "Book the dentist for Tuesday morning at nine", briefing: None, task: None };

    #[test]
    fn the_switch_comes_before_the_shape() {
        let empty = draft("", &[]);
        assert_eq!(check_example_draft(false, &empty), Err(ExampleWithheld::NotEligible));
        assert_eq!(check_example_draft(true, &empty), Err(ExampleWithheld::Malformed));
        assert_eq!(check_example_draft(true, &draft("note", &["  "])), Err(ExampleWithheld::Malformed));
        assert_eq!(check_example_draft(true, &draft("note", &["a made-up turn"])), Ok(()));
    }

    #[test]
    fn a_private_world_comes_before_every_text_check() {
        let copied = draft("n", &["Book the dentist for Tuesday morning at nine"]);
        let mut private = read(FAILURE, &[]);
        private.worlds_all_public = false;
        private.carries_credential = true;
        assert_eq!(check_example_against_failure(&copied, &private), Err(ExampleWithheld::PrivateWorld));
    }

    #[test]
    fn a_failure_with_only_blank_texts_withholds() {
        let blank = FailureTexts { instructions: "  ", briefing: Some(""), task: None };
        assert_eq!(
            check_example_against_failure(&draft("n", &["m"]), &read(blank, &[])),
            Err(ExampleWithheld::SourceUnavailable)
        );
    }

    #[test]
    fn a_copied_span_of_the_failure_or_of_a_read_report_withholds_before_the_credential() {
        let mut both = read(FAILURE, &[]);
        both.carries_credential = true;
        let copied = draft("n", &["please book the dentist for tuesday soon"]);
        assert_eq!(check_example_against_failure(&copied, &both), Err(ExampleWithheld::VerbatimSpan));
        let report = ["the coach read this exact line of a report"];
        let from_report = draft("n", &["so the coach read this exact line"]);
        assert_eq!(check_example_against_failure(&from_report, &read(FAILURE, &report)), Err(ExampleWithheld::VerbatimSpan));
    }

    #[test]
    fn a_credential_shape_withholds_a_clean_example() {
        let mut flagged = read(FAILURE, &[]);
        flagged.carries_credential = true;
        let fresh = draft("an invented case", &["schedule a haircut on friday"]);
        assert_eq!(check_example_against_failure(&fresh, &flagged), Err(ExampleWithheld::Credential));
        assert_eq!(check_example_against_failure(&fresh, &read(FAILURE, &[])), Ok(()));
    }

    #[test]
    fn only_a_clean_filter_and_a_reproduced_replay_let_an_example_leave() {
        assert_eq!(check_filter(FilterVerdict::Clean), Ok(()));
        assert_eq!(check_filter(FilterVerdict::Unavailable), Err(ExampleWithheld::Scrubber));
        assert_eq!(check_replay(ReplayVerdict::Reproduced), Ok(()));
        assert_eq!(check_replay(ReplayVerdict::NotReproduced), Err(ExampleWithheld::NotReproduced));
        assert_eq!(check_replay(ReplayVerdict::Unavailable), Err(ExampleWithheld::ReplayUnavailable));
    }

    #[test]
    fn a_candidate_is_a_token_and_its_example_id_is_hex() {
        let candidate = |id: &str, example: Option<&str>| CandidateFix {
            candidate_id: id.to_owned(),
            example_id: example.map(str::to_owned),
            failure_class: FailureClassV1::Other,
        };
        assert_eq!(check_candidate(false, &candidate("", None), false), Err(ExampleWithheld::NotEligible));
        assert!(candidate_in_shape(&candidate("build-42:sha256:ab", None), false));
        assert!(!candidate_in_shape(&candidate("has space", None), false));
        assert!(!candidate_in_shape(&candidate("", None), false));
        assert!(!candidate_in_shape(&candidate("token", None), true));
        assert!(candidate_in_shape(&candidate("t", Some(&"a1".repeat(16))), false));
        assert!(!candidate_in_shape(&candidate("t", Some(&"A1".repeat(16))), false));
        assert!(!candidate_in_shape(&candidate("t", Some("abc")), false));
        let long = "x".repeat(100_000);
        assert!(candidate_in_shape(&candidate(&long, None), false), "its length is its pin's, with no cap");
    }

    #[test]
    fn an_unrun_shadow_replay_is_never_a_not_fixed() {
        assert_eq!(fix_outcome(true, ShadowVerdict::Unavailable), Err(ExampleWithheld::ReplayUnavailable));
        assert_eq!(fix_outcome(true, ShadowVerdict::NotFixed), Ok(FixOutcome::NotFixed));
        assert_eq!(fix_outcome(false, ShadowVerdict::Fixed), Err(ExampleWithheld::PrivateWorld));
    }
}
