// PORTED FROM crates/oneiron/src/campaign/enrollment/program.rs @ fc850abbb26
//! The rules of a campaign's program and its steps as an owner writes them: values in, a refusal or nothing out.
//!
//! A program has a name, steps in order, and at most one audience (a saved query and the step a member enters at).
//! A step names its channel, the sender that stays with the person on it, the evidence it cites as its basis, an
//! optional outward send (the send verb of the pack that carries the channel, and a subject on `email` only) and an
//! optional copy arm. The bounds of a channel, an arm and a subject are Settings (`crm.step.channel_max_bytes`,
//! `crm.step.arm_max_bytes`, `crm.step.subject_max_bytes`); today's numbers are [`StepBounds::default`].
//!
//! The old file refused no program for its size or its step count; the ceilings here only keep the process alive.

use std::collections::BTreeSet;

use core_pack_api::base::Id;

use crate::member_fold::normalize_token;

/// The channel whose outward send carries a subject (FIX 11641).
pub const EMAIL_CHANNEL: &str = "email";
/// Most steps one program may hold: a ceiling that keeps the process alive, no policy.
pub const PROGRAM_STEPS_CEILING: usize = 65_536;
/// Longest program name or outward verb name, in bytes: a ceiling that keeps the process alive, no policy.
pub const NAME_CEILING_BYTES: usize = 65_536;

/// A campaign's or a program's life.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lifecycle {
    Draft,
    Active,
    Paused,
    Archived,
}

/// The bounds of a step's fields, in bytes: the values of the three `crm.step.*_max_bytes` Settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StepBounds {
    /// A step's channel, which every enrolment at the step copies.
    pub channel_max_bytes: usize,
    /// A step's copy arm label (`model`, `human`).
    pub arm_max_bytes: usize,
    /// An email step's subject.
    pub subject_max_bytes: usize,
}

impl Default for StepBounds {
    /// No bound: what holds while none of the three is set.
    fn default() -> Self {
        StepBounds {
            channel_max_bytes: usize::MAX,
            arm_max_bytes: usize::MAX,
            subject_max_bytes: usize::MAX,
        }
    }
}

/// The outward half of a step: which send verb carries it, and the subject of an email.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepOutbound {
    pub verb: String,
    pub subject: Option<String>,
}

/// One step as an owner writes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepDraft {
    /// Unique within the program; the caller picks it so an audience can name its entry step in the same write.
    pub step_ref: Id,
    /// A normalized channel token.
    pub channel: String,
    /// The sender that stays with the person on this channel.
    pub sender_ref: Id,
    /// The evidence the step cites as its basis for contact.
    pub basis_evidence: Id,
    /// `None`: enrol, send nothing.
    pub outbound: Option<StepOutbound>,
    /// The copy arm this step's sends carry; `None` tags no arm.
    pub arm: Option<String>,
}

/// A whole program as an owner writes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgramDraft {
    pub name: String,
    pub steps: Vec<StepDraft>,
    /// The step an audience's members enter at, when the program binds a saved query.
    pub audience_entry_step: Option<Id>,
}

/// Why a program or a step is refused. [`StepRefusal::reason`] gives the old file's words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepRefusal {
    NameBlank,
    NameControl,
    NameOverCeiling,
    StepsOverCeiling,
    StepRefTwice,
    EntryStepNotInProgram,
    ChannelOutOfBounds,
    ChannelNotNormalized,
    ArmOutOfBounds,
    OutboundVerbBlank,
    SubjectOutOfBounds,
    SubjectMissingOnEmail,
    SubjectOffEmail,
    EditsClosed,
    VersionNotCurrent,
    VersionOverflow,
}

impl StepRefusal {
    pub fn reason(self) -> &'static str {
        match self {
            StepRefusal::NameBlank => "a campaign or program name must not be blank",
            StepRefusal::NameControl => "a campaign or program name must not contain control characters",
            StepRefusal::NameOverCeiling => "a campaign or program name is over the ceiling of 65536 bytes",
            StepRefusal::StepsOverCeiling => "campaign program holds over the ceiling of 65536 steps",
            StepRefusal::StepRefTwice => "campaign program step_refs must be unique",
            StepRefusal::EntryStepNotInProgram => "the audience's entry step is not a step of this program",
            StepRefusal::ChannelOutOfBounds => "a step's channel must be a non-empty token within the maximum length",
            StepRefusal::ChannelNotNormalized => "a step's channel must be normalized",
            StepRefusal::ArmOutOfBounds => "a step's arm must be a non-empty label within the maximum length",
            StepRefusal::OutboundVerbBlank => "a step's outbound verb must be a non-empty name",
            StepRefusal::SubjectOutOfBounds => "a step's email subject must be within its bound without control characters",
            StepRefusal::SubjectMissingOnEmail => "a step's email outbound requires a subject",
            StepRefusal::SubjectOffEmail => "only a step's email outbound carries a subject",
            StepRefusal::EditsClosed => "a campaign's programs are read-only after archive",
            StepRefusal::VersionNotCurrent => "the campaign or program definition version is not current",
            StepRefusal::VersionOverflow => "the campaign or program definition version overflows",
        }
    }
}

fn has_control(text: &str) -> bool {
    text.chars().any(char::is_control)
}

/// The rules of a draft that need no stored row, in the old order: the name, unique step refs with each step's
/// own rules, then an entry step that is one of the draft's own steps.
pub fn check_program_draft(draft: &ProgramDraft, bounds: StepBounds) -> Result<(), StepRefusal> {
    check_name(&draft.name)?;
    if draft.steps.len() > PROGRAM_STEPS_CEILING {
        return Err(StepRefusal::StepsOverCeiling);
    }
    let mut seen = BTreeSet::new();
    for step in &draft.steps {
        if !seen.insert(step.step_ref) {
            return Err(StepRefusal::StepRefTwice);
        }
        check_step_draft(step, bounds)?;
    }
    match draft.audience_entry_step {
        Some(entry) if !seen.contains(&entry) => Err(StepRefusal::EntryStepNotInProgram),
        _ => Ok(()),
    }
}

/// A campaign's or a program's name: not blank, no control character (old `surface/campaign.rs` lines 476-487 hold
/// the same rule for a campaign).
pub fn check_name(name: &str) -> Result<(), StepRefusal> {
    if name.len() > NAME_CEILING_BYTES {
        return Err(StepRefusal::NameOverCeiling);
    }
    if name.trim().is_empty() {
        return Err(StepRefusal::NameBlank);
    }
    if has_control(name) {
        return Err(StepRefusal::NameControl);
    }
    Ok(())
}

/// One step's rules: its channel (bounded, no control character, already normalized), its arm, then its outward
/// verb and subject.
pub fn check_step_draft(step: &StepDraft, bounds: StepBounds) -> Result<(), StepRefusal> {
    let channel = &step.channel;
    if channel.is_empty() || channel.len() > bounds.channel_max_bytes || has_control(channel) {
        return Err(StepRefusal::ChannelOutOfBounds);
    }
    if *channel != normalize_token(channel) {
        return Err(StepRefusal::ChannelNotNormalized);
    }
    if let Some(arm) = &step.arm
        && (arm.trim().is_empty() || arm.len() > bounds.arm_max_bytes || has_control(arm))
    {
        return Err(StepRefusal::ArmOutOfBounds);
    }
    if let Some(outbound) = &step.outbound {
        let verb = &outbound.verb;
        if verb.len() > NAME_CEILING_BYTES {
            return Err(StepRefusal::NameOverCeiling);
        }
        if verb.trim().is_empty() || has_control(verb) {
            return Err(StepRefusal::OutboundVerbBlank);
        }
        check_outbound_subject(channel, outbound.subject.as_deref(), bounds)?;
    }
    Ok(())
}

/// The subject rule (FIX 11641): channel `email` carries one, any other channel carries none. The channel is
/// normalized by now, so the email check is exact.
pub fn check_outbound_subject(channel: &str, subject: Option<&str>, bounds: StepBounds) -> Result<(), StepRefusal> {
    match (channel == EMAIL_CHANNEL, subject) {
        (true, Some(subject)) => {
            if subject.is_empty() || subject.len() > bounds.subject_max_bytes || has_control(subject) {
                return Err(StepRefusal::SubjectOutOfBounds);
            }
            Ok(())
        }
        (true, None) => Err(StepRefusal::SubjectMissingOnEmail),
        (false, None) => Ok(()),
        (false, Some(_)) => Err(StepRefusal::SubjectOffEmail),
    }
}

/// Whether a step's review stands on over a put: only when what leaves is what was read, the same words under the
/// same subject, byte for byte. (The kept rule of the dropped held asks: a reviewed step sends exactly the copy
/// that was approved.)
pub fn copy_unchanged(words_before: &str, subject_before: &Option<String>, words: &str, subject: &Option<String>) -> bool {
    words_before == words && subject_before == subject
}

/// Whether a campaign in `lifecycle` takes edits of its programs: Draft, Active and Paused do; Archived does not.
pub fn program_edits_open(lifecycle: Lifecycle) -> Result<(), StepRefusal> {
    match lifecycle {
        Lifecycle::Draft | Lifecycle::Active | Lifecycle::Paused => Ok(()),
        Lifecycle::Archived => Err(StepRefusal::EditsClosed),
    }
}

/// Whether a program enrols from its audience now: the campaign and the program are Active and the saved query is
/// active and not judged by hand. `query` is `None` when the query is absent.
pub fn intake_open(campaign: Lifecycle, program: Lifecycle, query: Option<SavedQueryIntake>) -> bool {
    campaign == Lifecycle::Active
        && program == Lifecycle::Active
        && query.is_some_and(|query| query.active && !query.judged_by_hand)
}

/// What [`intake_open`] reads of a saved query.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SavedQueryIntake {
    pub active: bool,
    pub judged_by_hand: bool,
}

/// Whether `other`, a program bound to the same saved query, takes that audience from `program`: it is another
/// program of the same campaign. One campaign holds one membership per person and one epoch sequence per query,
/// so two of its programs on one query would race for the same head. Programs of different campaigns never
/// conflict.
pub fn audience_taken_by(other_program: Id, other_campaign: Id, program: Id, campaign: Id) -> bool {
    other_program != program && other_campaign == campaign
}

/// A write of a campaign or a program names the version it read; any other is refused as a concurrent write.
pub fn require_current_version(stored: u64, expected: u64) -> Result<(), StepRefusal> {
    if stored == expected { Ok(()) } else { Err(StepRefusal::VersionNotCurrent) }
}

/// The version of a campaign or a program after an accepted write.
pub fn next_version(current: u64) -> Result<u64, StepRefusal> {
    current.checked_add(1).ok_or(StepRefusal::VersionOverflow)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::Purpose;
    use proptest::prelude::*;

    const TEST: Purpose = Purpose::new("crm.test");

    fn id(n: u8) -> Id {
        Id::of(TEST, &[&[n]])
    }

    fn step(n: u8, channel: &str) -> StepDraft {
        let outbound = (channel == EMAIL_CHANNEL)
            .then(|| StepOutbound { verb: "mail.send".into(), subject: Some("Hello".into()) });
        StepDraft { step_ref: id(n), channel: channel.into(), sender_ref: id(100), basis_evidence: id(101), outbound, arm: None }
    }

    /// The old code's numbers, as an Owner may set them.
    const SET: StepBounds = StepBounds {
        channel_max_bytes: 512,
        arm_max_bytes: 64,
        subject_max_bytes: 600,
    };

    fn program(steps: Vec<StepDraft>, entry: Option<Id>) -> ProgramDraft {
        ProgramDraft { name: "Spring".into(), steps, audience_entry_step: entry }
    }

    #[test]
    fn a_program_names_and_steps_follow_the_old_rules_in_order() {
        let b = StepBounds::default();
        assert_eq!(check_program_draft(&program(vec![step(1, "email"), step(2, "slack")], Some(id(2))), b), Ok(()));
        let mut blank = program(vec![], None);
        blank.name = "  ".into();
        assert_eq!(check_program_draft(&blank, b), Err(StepRefusal::NameBlank));
        blank.name = "a\u{7}".into();
        assert_eq!(check_program_draft(&blank, b), Err(StepRefusal::NameControl));
        assert_eq!(check_program_draft(&program(vec![step(1, "email"), step(1, "slack")], None), b), Err(StepRefusal::StepRefTwice));
        assert_eq!(check_program_draft(&program(vec![step(1, "email")], Some(id(9))), b), Err(StepRefusal::EntryStepNotInProgram));
        // A step's own rules are judged before the entry step: the old order.
        assert_eq!(check_program_draft(&program(vec![step(1, "Email"), step(1, "slack")], Some(id(9))), b), Err(StepRefusal::ChannelNotNormalized));
    }

    #[test]
    fn a_step_channel_and_arm_keep_their_bounds() {
        let b = SET;
        assert_eq!(check_step_draft(&step(1, ""), b), Err(StepRefusal::ChannelOutOfBounds));
        assert_eq!(check_step_draft(&step(1, &"x".repeat(512)), b), Ok(()));
        assert_eq!(check_step_draft(&step(1, &"x".repeat(513)), b), Err(StepRefusal::ChannelOutOfBounds));
        assert_eq!(check_step_draft(&step(1, "sl\u{0}ck"), b), Err(StepRefusal::ChannelOutOfBounds));
        assert_eq!(check_step_draft(&step(1, " slack"), b), Err(StepRefusal::ChannelNotNormalized));
        let mut armed = step(1, "slack");
        armed.arm = Some(" ".into());
        assert_eq!(check_step_draft(&armed, b), Err(StepRefusal::ArmOutOfBounds));
        armed.arm = None;
        armed.outbound = Some(StepOutbound { verb: " ".into(), subject: None });
        assert_eq!(check_step_draft(&armed, b), Err(StepRefusal::OutboundVerbBlank));
    }

    #[test]
    fn the_subject_rides_email_only_fix_11641() {
        let b = SET;
        assert_eq!(check_outbound_subject("email", None, b), Err(StepRefusal::SubjectMissingOnEmail));
        assert_eq!(check_outbound_subject("slack", Some("x"), b), Err(StepRefusal::SubjectOffEmail));
        assert_eq!(check_outbound_subject("slack", None, b), Ok(()));
        assert_eq!(check_outbound_subject("email", Some(""), b), Err(StepRefusal::SubjectOutOfBounds));
        assert_eq!(check_outbound_subject("email", Some(&"s".repeat(600)), b), Ok(()));
        assert_eq!(check_outbound_subject("email", Some(&"s".repeat(601)), b), Err(StepRefusal::SubjectOutOfBounds));
        assert_eq!(check_outbound_subject("email", Some("a\nb"), b), Err(StepRefusal::SubjectOutOfBounds));
    }

    #[test]
    fn intake_needs_every_part_active_and_a_query_not_judged_by_hand() {
        let live = Some(SavedQueryIntake { active: true, judged_by_hand: false });
        assert!(intake_open(Lifecycle::Active, Lifecycle::Active, live));
        assert!(!intake_open(Lifecycle::Paused, Lifecycle::Active, live));
        assert!(!intake_open(Lifecycle::Active, Lifecycle::Draft, live));
        assert!(!intake_open(Lifecycle::Active, Lifecycle::Active, None));
        assert!(!intake_open(Lifecycle::Active, Lifecycle::Active, Some(SavedQueryIntake { active: true, judged_by_hand: true })));
        assert_eq!(program_edits_open(Lifecycle::Archived), Err(StepRefusal::EditsClosed));
        assert!(audience_taken_by(id(2), id(7), id(1), id(7)));
        assert!(!audience_taken_by(id(1), id(7), id(1), id(7)));
        assert!(!audience_taken_by(id(2), id(8), id(1), id(7)));
        assert_eq!(next_version(u64::MAX), Err(StepRefusal::VersionOverflow));
        assert_eq!(require_current_version(3, 2), Err(StepRefusal::VersionNotCurrent));
    }

    proptest! {
        #[test]
        fn a_channel_is_taken_exactly_when_within_its_bound_and_normalized(channel in "[ -~]{0,40}", max in 1usize..40) {
            let b = StepBounds { channel_max_bytes: max, ..StepBounds::default() };
            let mut s = step(1, &channel);
            s.outbound = None;
            let taken = check_step_draft(&s, b).is_ok();
            let expected = !channel.is_empty() && channel.len() <= max && channel == normalize_token(&channel);
            prop_assert_eq!(taken, expected);
        }

        #[test]
        fn an_arm_is_taken_exactly_when_not_blank_and_within_its_bound(arm in "[ -~]{0,80}") {
            let mut s = step(1, "slack");
            s.arm = Some(arm.clone());
            let taken = check_step_draft(&s, SET).is_ok();
            prop_assert_eq!(taken, !arm.trim().is_empty() && arm.len() <= 64);
        }
    }
}
