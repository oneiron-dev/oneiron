//! The test: which event is a meeting. PORT of `calendar/meeting/facts.rs` (`meeting_event_in_txn`, lines 45 to
//! 107), `calendar/outcome.rs` (`is_meeting_class`) and `calendar/prep/wake.rs` (`prep_is_eligible`): values in,
//! values out, from what `calendar.read` answers. The rules kept:
//! - a cancelled event, an event that is not absolute or zoned time (all day, floating), and one whose end is not
//!   after its start, is no meeting, whatever else holds;
//! - an attendee counts only when it is shown NOT to be the vault's own (old `calendar/prep/home_node.rs` 269 to
//!   282 left out the owner's ids and the vault's own addresses). MEET-N4: `calendar.read` names no such fact of an
//!   attendee yet, so the test FAILS CLOSED: no attendee is shown external, and only the opt-in makes a meeting;
//! - a campaign tied to the event (`// NAMES[crm]`: not built, nothing read) and a promise tied to it (the names
//!   of `commitments` tie a promise to a task, never to an event) make no meeting in this build;
//! - the owner's opt-in arms it; the newest `meetings.opt_in` claim is the one in force;
//! - an event `calendar.read` says is `proposed` (an import not yet approved: its time and its attendees are the
//!   review's projection, not the vault's belief) is no meeting and gets no brief: nothing is armed, stored or said;
//! - the brief: an external attendee arms it alone; else only the opt-in, or the key `meetings.brief.external_only`
//!   off, as it is by default (then every event that can be a meeting, as the old policy had it).

use crate::calendar_forms::{EventSeen, StatusSaid, TimeKindSaid};
use crate::forms::MeetingReason;

/// What `calendar.read` and the owner's opt-in say of an event, read once.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EventFacts {
    pub cancelled: bool,
    /// The time is absolute or zoned; false for all day and floating.
    pub timed: bool,
    /// The attendees shown not to be the vault's own.
    pub external: u32,
    pub opted_in: bool,
    /// `calendar.read` gave the review's projection of an import not yet approved.
    pub proposed: bool,
}

/// The attendees `calendar.read` shows OUTSIDE the vault (`attendee_outside`, one for each attendee in their order;
/// an attendee with no mark counts as not shown outside).
pub fn shown_external(seen: &EventSeen) -> usize {
    seen.attendees.iter().zip(&seen.attendee_outside).filter(|(_, outside)| **outside).count()
}

/// The facts of the event as `calendar.read` answered it, with the opt-in in force.
pub fn facts(seen: &EventSeen, opted_in: bool) -> EventFacts {
    EventFacts {
        cancelled: seen.status == StatusSaid::Cancelled,
        timed: matches!(seen.time_kind, TimeKindSaid::Absolute | TimeKindSaid::Zoned),
        external: u32::try_from(shown_external(seen)).unwrap_or(u32::MAX),
        opted_in,
        proposed: seen.proposed,
    }
}

/// Whether the event can be a meeting at all: approved (not proposed), not cancelled, timed, an end not before a
/// start after the epoch.
pub fn can_be_a_meeting(facts: &EventFacts, start_secs: u64, end_secs: u64) -> bool {
    !facts.proposed && !facts.cancelled && facts.timed && start_secs != 0 && end_secs >= start_secs
}

/// The reasons an event is a meeting (`is_meeting_class`); empty for none.
pub fn reasons(facts: &EventFacts, start_secs: u64, end_secs: u64) -> Vec<MeetingReason> {
    if !can_be_a_meeting(facts, start_secs, end_secs) {
        return Vec::new();
    }
    let signals = [(facts.external > 0, MeetingReason::Attendee), (facts.opted_in, MeetingReason::OptedIn)];
    signals.into_iter().filter_map(|(holds, reason)| holds.then_some(reason)).collect()
}

/// Whether a brief is armed for the event (`prep_is_eligible`): an external attendee alone; else the opt-in, or
/// `meetings.brief.external_only` off (then every event that can be a meeting).
pub fn brief_eligible(facts: &EventFacts, start_secs: u64, end_secs: u64, external_only: bool) -> bool {
    can_be_a_meeting(facts, start_secs, end_secs) && (facts.external > 0 || facts.opted_in || !external_only)
}
