//! The **meetings** pack: which calendar events are meetings, and what is owed around one. Before a meeting it
//! renders a short brief for one reader; after it, it records what happened (held, no show, cancelled before the
//! start, unknown) as a claim on `calendar`'s event, earned by evidence or by the owner's answer; and it keeps a
//! drafted follow-up that a person approves before mail sends it.
//!
//! Every name the pack declares is a constant here. [`declaration`] is the data the core carries it by; [`body`]
//! is the compiled body.

mod body;
pub mod brief;
pub mod calendar_forms;
mod declaration;
pub mod forms;
pub mod ladder;
pub mod meeting_test;

#[cfg(test)]
mod tests;

pub use body::MeetingsBody;
pub use declaration::{VERSION, declaration, setting_secs};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("meetings");

/// Its kinds of row.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// What happened at a meeting: a claim of Memory's on `calendar`'s event, its predicate this name, its value
    /// one string `<outcome>;<basis>;<recorded at, UNIX seconds>` ([`crate::forms::OutcomeValue`]).
    pub const OUTCOME: Name = Name::new("meetings.outcome");
    /// The owner wants a brief for this event, or does not: a claim on the event, value `on` or `off`.
    pub const OPT_IN: Name = Name::new("meetings.opt_in");
    /// The text of a brief that was delivered to one reader: a record of Memory's whose sources are the rows it
    /// cites.
    pub const BRIEF: Name = Name::new("meetings.brief");
    /// A drafted follow-up for one person: a record of Memory's whose sources are the turns it rests on. NOT
    /// DECLARED in this build (it waits for `source-import`'s names and a paid call, MW-1).
    pub const FOLLOW_UP: Name = Name::new("meetings.follow_up");
    /// One meeting the pack watches: ids, times and the asks made, no word; keyed under the event's stored id,
    /// it goes with the event. The brief's and the question's jobs are armed for it.
    pub const WATCH: Name = Name::new("meetings.watch");
    /// The state of one follow-up (drafted, discarded, approved) and mail's outgoing message; keyed under the
    /// follow-up's stored id, erased with it.
    pub const FOLLOW_UP_STATE: Name = Name::new("meetings.follow_up_state");
}

/// Its verbs. Each is also the power a caller's Grant must name (a power is a verb's name).
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// The test: is this event a meeting, and why.
    pub const IS_MEETING: Name = Name::new("meetings.is_meeting");
    /// A fresh brief for one event and the caller, narrowed to the caller's view. Keeps nothing.
    pub const BRIEF_RENDER: Name = Name::new("meetings.brief.render");
    /// A machine's outcome, earned by evidence it cites.
    pub const OUTCOME_RECORD: Name = Name::new("meetings.outcome.record");
    /// The owner's answer: it stands over a machine's claim.
    pub const OUTCOME_ANSWER: Name = Name::new("meetings.outcome.answer");
    /// The outcome of one meeting as it reads now: the head and every machine claim that disagrees.
    pub const OUTCOME_READ: Name = Name::new("meetings.outcome.read");
    /// The owner wants a brief for an event, or does not.
    pub const OPT_IN_SET: Name = Name::new("meetings.opt_in.set");
    /// Start watching one event: the pack reads it through `calendar.read` and arms the brief and the question.
    pub const WATCH: Name = Name::new("meetings.watch");
    /// NOT DECLARED in this build, with the two below: a drafted follow-up from a landed session of
    /// `source-import`, through `model-routing`'s verb.
    pub const FOLLOW_UP_DRAFT: Name = Name::new("meetings.follow_up.draft");
    /// The draft is not sent.
    pub const FOLLOW_UP_DISCARD: Name = Name::new("meetings.follow_up.discard");
    /// A person approves the exact draft that was shown; mail sends it.
    pub const FOLLOW_UP_APPROVE: Name = Name::new("meetings.follow_up.approve");
}

/// Its jobs, each also a write verb of the same name that only the core calls.
pub mod jobs {
    use core_pack_api::base::register::Name;
    /// Armed for a watched meeting at its start less `meetings.brief.lead_secs`: render and keep the brief.
    pub const BRIEF_DELIVER: Name = Name::new("meetings.brief.deliver");
    /// Armed for a watched meeting at its end plus `meetings.outcome.grace_secs`, and once more the next morning.
    pub const OUTCOME_ASK: Name = Name::new("meetings.outcome.ask");
    /// The entry that hears `calendar`'s changes that can make or unmake a meeting.
    pub const HEARD: Name = Name::new("meetings.heard");
}

/// What the pack reads and calls of `calendar` (its published NAMES at commit b849ac08).
pub mod calendar {
    use core_pack_api::base::register::Name;
    /// The event: an Entity of Memory's.
    pub const EVENT: Name = Name::new("calendar.event");
    /// `calendar.read`: in `EventRef { event: Id }`, out `EventSeen`.
    pub const READ: Name = Name::new("calendar.read");
    /// `calendar.occurrences`: in `OccurrencesQuery`, out `Occurrences`; asked for the zone's offset (BOOK-N1).
    pub const OCCURRENCES: Name = Name::new("calendar.occurrences");
    /// A claim per attendee, counted: `<n>:<role><m>:<partstat><address as said>` (`AttendeeSaid::claim_value`).
    pub const ATTENDEE: Name = Name::new("calendar.attendee");
    /// `<confirmed|cancelled>;<basis>;<UNIX seconds>`.
    pub const STATUS: Name = Name::new("calendar.status");
    /// `<absolute|zoned|floating|all_day>;<busy|free>`.
    pub const TIME_KIND: Name = Name::new("calendar.time_kind");
}

/// Its Setting keys, each with today's number from the old code.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// Seconds before the start at which the brief is delivered.
    pub const BRIEF_LEAD_SECS: Name = Name::new("meetings.brief.lead_secs");
    /// The most words a brief has; the render cuts to it.
    pub const BRIEF_MAX_WORDS: Name = Name::new("meetings.brief.max_words");
    /// On: only a meeting by the test gets a brief; off, the default: every event that can be a meeting, whoever
    /// comes to it.
    pub const BRIEF_EXTERNAL_ONLY: Name = Name::new("meetings.brief.external_only");
    /// Seconds after the end before the question is asked.
    pub const OUTCOME_GRACE_SECS: Name = Name::new("meetings.outcome.grace_secs");
    /// A late ask still runs inside this window after the end plus the grace; then the outcome rests `unknown`.
    pub const OUTCOME_CATCH_UP_SECS: Name = Name::new("meetings.outcome.catch_up_secs");
    /// The hour of the next morning, in the event's own zone, at which the question is raised once more (0 to 23;
    /// another value reads as the default, 9).
    pub const OUTCOME_RE_ASK_LOCAL_HOUR: Name = Name::new("meetings.outcome.re_ask_local_hour");
    /// Seconds the question rests open after the morning's re-ask before it rests `unknown`.
    pub const OUTCOME_RESTED_KEEP_SECS: Name = Name::new("meetings.outcome.rested_keep_secs");
}

/// The effects its writes reach. Unguarded: the guard before a send is the class of the approve verb.
pub mod effects {
    use core_pack_api::base::register::Name;
    pub const ROWS: Name = Name::new("meetings.rows");
    /// NOT DECLARED in this build: the follow-up's send.
    pub const SENT_OUTSIDE: Name = Name::new("meetings.sent_outside");
}

/// The words its receipts end in.
pub mod receipts {
    use core_pack_api::base::register::Name;
    pub const BRIEFED: Name = Name::new("meetings.briefed");
    pub const ASKED: Name = Name::new("meetings.asked");
    pub const ANSWERED: Name = Name::new("meetings.answered");
    pub const EARNED: Name = Name::new("meetings.earned");
    /// An outcome claim that landed PROPOSED: it waits for a person's accept, settles nothing, stops no ask.
    pub const PROPOSED: Name = Name::new("meetings.proposed");
    pub const DRAFTED: Name = Name::new("meetings.drafted");
    /// NOT DECLARED in this build: `meetings.drafted` (the follow-up).
    pub const ALL: &[Name] = &[BRIEFED, ASKED, ANSWERED, EARNED, PROPOSED];
}

/// The words a refusal of this pack can end in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// A machine's outcome that cites no evidence row, or whose evidence earns no outcome.
    pub const NO_EVIDENCE: Name = Name::new("meetings.no_evidence");
    /// The input does not read as the verb's form, or a list in it is longer than its ceiling.
    pub const INPUT_UNREADABLE: Name = Name::new("meetings.input_unreadable");
    /// No event with that id is shown to the caller at the call's place (`calendar.read` does not answer it).
    pub const NO_SUCH_EVENT: Name = Name::new("meetings.no_such_event");
    /// The body was called with a name that is not one of its verbs or jobs.
    pub const NO_SUCH_ENTRY: Name = Name::new("meetings.no_such_entry");
    /// The writer Memory proved for the act is no person (an agent, a tool): it records evidence instead.
    pub const NOT_A_PERSON: Name = Name::new("meetings.not_a_person");
    /// The act's actor is not an Owner, or the verb was reached from another pack's body.
    pub const NOT_THE_OWNER: Name = Name::new("meetings.not_the_owner");
    /// A job's verb called by anyone but the pack's own firing.
    pub const JOB_ONLY: Name = Name::new("meetings.job_only");
    /// A cited row is no evidence this pack takes for that outcome about that event: not a believed
    /// `calendar.status` claim about it, or a cancel on no explicit basis (an absence after an import).
    pub const NOT_EVIDENCE: Name = Name::new("meetings.not_evidence");
    /// `held` and `no_show` are earned by a session of `source-import`, whose names do not stand yet.
    pub const EVIDENCE_NOT_LANDED: Name = Name::new("meetings.evidence_not_landed");
    /// An answer for an event that is no meeting, or is cancelled; or an answer that is not held, no show or
    /// unknown (a cancel is the evidence's path).
    pub const NOT_ANSWERABLE: Name = Name::new("meetings.not_answerable");
    /// `calendar.read` gave no answer about a heard event (the core refused the call, the inner act waits, its answer
    /// is not at hand or does not read): the hearing is refused, nothing of its stretch is acknowledged, and the core
    /// tells the stretch again.
    pub const CALENDAR_NO_ANSWER: Name = Name::new("meetings.calendar_no_answer");
    /// `meetings.outcome.record` by a writer whose claim would count at no head and settle no watch (anyone but an
    /// Owner in person, until a claim tells which verb stated it: CLAIM-KIND-DOOR); refused before anything is written.
    pub const RECORD_NOT_COUNTED: Name = Name::new("meetings.record_not_counted");
    pub const ALL: &[Name] = &[NO_EVIDENCE, INPUT_UNREADABLE, NO_SUCH_EVENT, NO_SUCH_ENTRY, NOT_A_PERSON, NOT_THE_OWNER, JOB_ONLY, NOT_EVIDENCE, EVIDENCE_NOT_LANDED, NOT_ANSWERABLE, CALENDAR_NO_ANSWER, RECORD_NOT_COUNTED];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> MeetingsBody {
    MeetingsBody::new()
}
