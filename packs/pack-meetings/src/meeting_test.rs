//! The test: which event is a meeting. PORT of `calendar/meeting/facts.rs` (`meeting_event_in_txn`, lines 45 to
//! 107), `calendar/outcome.rs` (`is_meeting_class`) and `calendar/prep/wake.rs` (`prep_is_eligible`): values in,
//! values out. The rules kept:
//! - a cancelled event, an event that is not absolute or zoned time (all day, floating), and one whose end is not
//!   after its start, is no meeting, whatever else holds;
//! - each believed `calendar.attendee` claim counts (the old count named every attendee claim, not only those
//!   outside the vault: the event's own organiser is no attendee claim);
//! - a believed claim of `campaign.` or `commitments.` about the event ties it (the old prefixes `campaign.` and
//!   `commitment.`; the promise's pack is named `commitments` now);
//! - the owner's opt-in arms it; the newest `meetings.opt_in` claim is the one in force;
//! - the brief: an attendee, a campaign or a commitment arms it alone; else only the opt-in, or the key
//!   `meetings.brief.external_only` off (then every event that can be a meeting, as the old policy had it).

use crate::forms::MeetingReason;

/// What the claims about an event say, read once.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EventFacts {
    pub cancelled: bool,
    /// The time is absolute or zoned (a `calendar.time_kind` claim says so); false for all day and floating.
    pub timed: bool,
    pub attendees: u32,
    pub campaign: bool,
    pub commitment: bool,
    pub opted_in: bool,
}

/// One believed claim about the event: its predicate and value.
pub struct ClaimSaid<'a> {
    pub predicate: &'a str,
    pub value: &'a str,
}

/// The facts the believed claims give. `opt_in` is the value of the newest `meetings.opt_in` claim, if any.
pub fn facts<'a>(claims: impl IntoIterator<Item = ClaimSaid<'a>>, opt_in: Option<&str>) -> EventFacts {
    let mut facts = EventFacts { opted_in: opt_in == Some("on"), ..EventFacts::default() };
    for claim in claims {
        match claim.predicate {
            "calendar.status" => facts.cancelled |= claim.value.split(';').next() == Some("cancelled"),
            "calendar.time_kind" => facts.timed = matches!(claim.value.split(';').next(), Some("absolute" | "zoned")),
            "calendar.attendee" => facts.attendees = facts.attendees.saturating_add(1),
            p if p.starts_with("campaign.") => facts.campaign = true,
            p if p.starts_with("commitments.") => facts.commitment = true,
            _ => {}
        }
    }
    facts
}

/// Whether the event can be a meeting at all: not cancelled, timed, an end not before a start after the epoch.
pub fn can_be_a_meeting(facts: &EventFacts, start_secs: u64, end_secs: u64) -> bool {
    !facts.cancelled && facts.timed && start_secs != 0 && end_secs >= start_secs
}

/// The reasons an event is a meeting (`is_meeting_class`); empty for none.
pub fn reasons(facts: &EventFacts, start_secs: u64, end_secs: u64) -> Vec<MeetingReason> {
    if !can_be_a_meeting(facts, start_secs, end_secs) {
        return Vec::new();
    }
    let signals = [
        (facts.attendees > 0, MeetingReason::Attendee),
        (facts.campaign, MeetingReason::Campaign),
        (facts.commitment, MeetingReason::Commitment),
        (facts.opted_in, MeetingReason::OptedIn),
    ];
    signals.into_iter().filter_map(|(holds, reason)| holds.then_some(reason)).collect()
}

/// Whether a brief is armed for the event (`prep_is_eligible`): an attendee, a campaign or a commitment alone;
/// else the opt-in, or `meetings.brief.external_only` off (then every event that can be a meeting).
pub fn brief_eligible(facts: &EventFacts, start_secs: u64, end_secs: u64, external_only: bool) -> bool {
    can_be_a_meeting(facts, start_secs, end_secs) && (facts.attendees > 0 || facts.campaign || facts.commitment || facts.opted_in || !external_only)
}
