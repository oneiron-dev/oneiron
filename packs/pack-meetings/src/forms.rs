//! The pack's forms: every verb's input and output (postcard, inside the core's frame, fields in the order
//! written), the value of an outcome claim (one string), and the rows of its own tables (the stored form by name).
//! An enum's variants are numbered in the order written, from 0.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the declaration lists them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const EVENT_REF: Name = Name::new("meetings.form.event_ref");
    pub const MEETING_SEEN: Name = Name::new("meetings.form.meeting_seen");
    pub const BRIEF_SEEN: Name = Name::new("meetings.form.brief_seen");
    pub const BRIEF_DELIVERED: Name = Name::new("meetings.form.brief_delivered");
    pub const OUTCOME_EVIDENCE: Name = Name::new("meetings.form.outcome_evidence");
    pub const OUTCOME_ANSWER: Name = Name::new("meetings.form.outcome_answer");
    pub const OUTCOME_STATED: Name = Name::new("meetings.form.outcome_stated");
    pub const OUTCOME_SEEN: Name = Name::new("meetings.form.outcome_seen");
    pub const OPT_IN: Name = Name::new("meetings.form.opt_in");
    pub const OPT_IN_STATED: Name = Name::new("meetings.form.opt_in_stated");
    pub const WATCHED: Name = Name::new("meetings.form.watched");
    pub const ASK_DONE: Name = Name::new("meetings.form.ask_done");
    pub const DRAFT_ARGS: Name = Name::new("meetings.form.draft_args");
    pub const DRAFTED: Name = Name::new("meetings.form.drafted");
    pub const FOLLOW_UP_REF: Name = Name::new("meetings.form.follow_up_ref");
    pub const FOLLOW_UP_MOVED: Name = Name::new("meetings.form.follow_up_moved");
    pub const APPROVE_ARGS: Name = Name::new("meetings.form.approve_args");
    pub const APPROVED: Name = Name::new("meetings.form.approved");
    /// The input of a job's firing and of the entry that hears: the core's frame.
    pub const CORE_FRAME: Name = Name::new("meetings.form.core_frame");
    /// The output of the entry that hears: how many rows it wrote.
    pub const COUNT: Name = Name::new("meetings.form.count");
}

/// One event of `calendar`, by its entity id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventRef {
    pub event: Id,
}

/// Why an event is a meeting (the old `MeetingClassSignals`, one word for each signal that holds).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum MeetingReason {
    /// A believed `calendar.attendee` claim names someone.
    Attendee,
    /// A believed claim of `campaign` is about the event.
    Campaign,
    /// A believed claim of `commitments` is about the event.
    Commitment,
    /// The owner opted it in (`meetings.opt_in` = `on`).
    OptedIn,
}

/// The answer of `meetings.is_meeting`. `meeting` is false with no reason for an event that is not one, and for a
/// cancelled event, an all-day or floating one, or one with no end after its start.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeetingSeen {
    pub event: Id,
    pub meeting: bool,
    pub reasons: Vec<MeetingReason>,
}

/// The answer of `meetings.brief.render` (a read: its answer is not kept). `text` is empty when there is nothing
/// to say; `cites` counts the rows it rests on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BriefSeen {
    pub event: Id,
    pub text: String,
    pub words: u32,
    pub cites: u32,
}

/// What one firing of `meetings.brief.deliver` did: the brief's record (none when it lapsed or was blank).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BriefDelivered {
    pub event: Id,
    pub brief: Option<Id>,
    pub words: u32,
}

/// What happened at a meeting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Outcome {
    Held,
    NoShow,
    CancelledPreStart,
    Unknown,
}

/// On what an outcome rests.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Basis {
    /// Evidence a machine cited.
    Machine,
    /// The owner's answer.
    OwnerAttested,
}

/// One piece of machine evidence about an event (the old `MachineOutcomeEvidence`, its anchor the cited rows).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Evidence {
    /// An explicit cancellation (an imported cancel, the organiser's word): `cancelled_pre_start` before the start.
    CancelReceived,
    /// A transcript of the meeting landed: `held`.
    Transcript,
    /// Join telemetry that counts as attendance: `held`.
    JoinTelemetry,
    /// A provider said nobody joined: `no_show`.
    ExplicitNoShow,
}

/// The input of `meetings.outcome.record`: the evidence and the rows it rests on (at least one, at most
/// [`crate::ladder::SOURCES_AT_MOST`]). The moment is the act's own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutcomeEvidence {
    pub event: Id,
    pub evidence: Evidence,
    pub sources: Vec<RowKey>,
}

/// The input of `meetings.outcome.answer`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutcomeAnswer {
    pub event: Id,
    pub outcome: Outcome,
}

/// The answer of a write of an outcome: the claim written, whether Memory believes it at once (`false`: it landed
/// PROPOSED and waits for a person's accept; it settles nothing and stops no ask), and the head as it reads after
/// the write (a proposed claim is not in it).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutcomeStated {
    pub event: Id,
    pub claim: Id,
    pub head: Outcome,
    pub believed: bool,
}

/// One believed outcome claim as `meetings.outcome.read` shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutcomeClaimSeen {
    pub claim: Id,
    pub value: OutcomeValue,
}

/// The answer of `meetings.outcome.read`: the head (`Unknown` with no claim: silence is never held) and every
/// believed machine claim that disagrees with an owner's answer at the head.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutcomeSeen {
    pub event: Id,
    pub head: Outcome,
    pub head_claim: Option<OutcomeClaimSeen>,
    pub disputing: Vec<OutcomeClaimSeen>,
}

/// The input of `meetings.opt_in.set`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OptIn {
    pub event: Id,
    pub wanted: bool,
}

/// The answer of `meetings.opt_in.set`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OptInStated {
    pub event: Id,
    pub claim: Id,
}

/// The bytes of one `meetings.reconcile` work: the event, the place of the heard row about it, and the heard status
/// claims about it (the hearing's own reconciliation of it, handed on).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reconcile {
    pub event: Id,
    pub place: Place,
    pub cancels: Vec<RowKey>,
}

/// The answer of `meetings.watch` and of the entry that hears: whether it is a meeting and the two due moments
/// armed (UNIX milliseconds), none when nothing is armed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Watched {
    pub event: Id,
    pub meeting: bool,
    pub brief_at: Option<u64>,
    pub ask_at: Option<u64>,
}

/// What one firing of `meetings.outcome.ask` did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskDone {
    pub event: Id,
    /// The question was raised in this firing.
    pub asked: bool,
    /// No answer came and no ask is left: the outcome rests `unknown`.
    pub rested: bool,
}

/// The input of `meetings.follow_up.draft`: the event and the landed session of `source-import` it rests on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftArgs {
    pub event: Id,
    pub session: Id,
}

/// The answer of `meetings.follow_up.draft`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Drafted {
    pub follow_up: Id,
}

/// One follow-up, by its record's id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FollowUpRef {
    pub follow_up: Id,
}

/// Where a follow-up stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FollowUpState {
    Drafted,
    Discarded,
    Approved,
}

/// The answer of `meetings.follow_up.discard`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FollowUpMoved {
    pub follow_up: Id,
    pub state: FollowUpState,
}

/// The input of `meetings.follow_up.approve`; the recipients are the frame's (`ActInput::recipients`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApproveArgs {
    pub follow_up: Id,
    pub mail_account: Id,
}

/// The answer of `meetings.follow_up.approve`: mail's outgoing message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Approved {
    pub follow_up: Id,
    pub outgoing: Id,
}

/// The value of a `meetings.outcome` claim: one string `<outcome>;<basis>;<recorded at, UNIX seconds>`, the words
/// `held`, `no_show`, `cancelled_pre_start`, `unknown` and `machine`, `owner_attested` (the old wire's words).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutcomeValue {
    pub outcome: Outcome,
    pub basis: Basis,
    pub recorded_at: u64,
}

impl Outcome {
    pub const fn as_str(self) -> &'static str {
        match self {
            Outcome::Held => "held",
            Outcome::NoShow => "no_show",
            Outcome::CancelledPreStart => "cancelled_pre_start",
            Outcome::Unknown => "unknown",
        }
    }
    pub fn parse(word: &str) -> Option<Outcome> {
        [Outcome::Held, Outcome::NoShow, Outcome::CancelledPreStart, Outcome::Unknown].into_iter().find(|o| o.as_str() == word)
    }
}

impl Basis {
    pub const fn as_str(self) -> &'static str {
        match self {
            Basis::Machine => "machine",
            Basis::OwnerAttested => "owner_attested",
        }
    }
    pub fn parse(word: &str) -> Option<Basis> {
        [Basis::Machine, Basis::OwnerAttested].into_iter().find(|b| b.as_str() == word)
    }
}

impl OutcomeValue {
    /// The claim's value as stored.
    pub fn encode(&self) -> String {
        format!("{};{};{}", self.outcome.as_str(), self.basis.as_str(), self.recorded_at)
    }
    /// The value read back: exactly three parts, known words, a whole number (the old codec's exact key set).
    pub fn decode(text: &str) -> Option<OutcomeValue> {
        let mut parts = text.split(';');
        let outcome = Outcome::parse(parts.next()?)?;
        let basis = Basis::parse(parts.next()?)?;
        let at = parts.next()?;
        if parts.next().is_some() || at.is_empty() || !at.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        Some(OutcomeValue { outcome, basis, recorded_at: at.parse().ok()? })
    }
}

/// The value of a `meetings.opt_in` claim.
pub fn opt_in_value(wanted: bool) -> &'static str {
    if wanted { "on" } else { "off" }
}

/// One watched meeting (the row `meetings.watch`): ids, times and counts, no word.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchRow {
    pub event: Id,
    /// The event's revision when the times below were read (`EventSeen::revision`).
    pub revision: u32,
    pub start_ms: u64,
    pub end_ms: u64,
    /// The brief's moment armed, if any; cleared when it fired.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brief_due_ms: Option<u64>,
    /// The record of the brief delivered for this start, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brief: Option<Id>,
    /// How many times the question was raised (0, 1 or 2).
    #[serde(default)]
    pub asks: u8,
    /// No ask is left open: an outcome was earned or answered, or the question rested.
    #[serde(default)]
    pub settled: bool,
}

/// The state of one follow-up (the row `meetings.follow_up_state`): ids and a state, no word.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FollowUpStateRow {
    pub follow_up: Id,
    pub event: Id,
    pub state: FollowUpState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outgoing: Option<Id>,
}
