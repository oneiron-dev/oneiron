// PORTED FROM crates/oneiron/src/booking/agent_front.rs lines 25 to 355 @ fc850abbb26
//! The constraint front of a published page: one visitor turn is admitted, the text is parsed (by the spine, through
//! `model-routing`), the page is solved, and the front either offers the solver's top slots or goes on by mail. The
//! agent reads the mask and proposes from it: nothing holds, confirms, cancels or sends here (BOOK-I3).
//!
//! The cards (lens view descriptions) are the spine's; here are the rules around them.

use serde::{Deserialize, Serialize};

use crate::constraint::{Constraint, ConstraintSessionCaps, ConstraintSessionTally, validate_visitor_zone};
use crate::refusal::BookingRefusal;
use crate::solver::RankedSlot;

/// Today's value of `booking.front.max_offered_slots`.
pub const DEFAULT_MAX_OFFERED_SLOTS: u16 = 3;

/// What the agent of the front may do: read the mask and propose from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConstraintAgentCapability {
    ReadMask,
    Propose,
}

pub const CONSTRAINT_AGENT_CAPABILITIES: [ConstraintAgentCapability; 2] =
    [ConstraintAgentCapability::ReadMask, ConstraintAgentCapability::Propose];

/// Every line the front can say: the owner's words, never shipped prompt or persona text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConstraintFrontCopy {
    pub speaker: String,
    pub slots_line: String,
    pub no_fit_line: String,
    pub off_topic_line: String,
}

impl ConstraintFrontCopy {
    /// # Errors
    /// `InvalidConfig` naming the first blank line.
    pub fn validate(&self) -> Result<(), BookingRefusal> {
        for (field, value) in [
            ("speaker", &self.speaker),
            ("slots_line", &self.slots_line),
            ("no_fit_line", &self.no_fit_line),
            ("off_topic_line", &self.off_topic_line),
        ] {
            if value.trim().is_empty() {
                return Err(BookingRefusal::InvalidConfig(format!("constraint front copy {field} must be configured")));
            }
        }
        Ok(())
    }
}

/// The front's caps admit at least one turn, one parse and one offered slot, so a turn never finds a bad page
/// after it spent a model call.
///
/// # Errors
/// `InvalidConfig` naming the cap.
pub fn validate_front_caps(caps: &ConstraintSessionCaps) -> Result<(), BookingRefusal> {
    if caps.max_turns == 0 || caps.max_model_calls == 0 {
        return Err(BookingRefusal::InvalidConfig("constraint front caps must admit one turn and one parse pass".to_owned()));
    }
    if caps.max_offered_slots == 0 {
        return Err(BookingRefusal::InvalidConfig("constraint front must offer at least one slot".to_owned()));
    }
    Ok(())
}

/// A session ref of any length: not empty, of ASCII letters, digits, `.`, `_` and `-`.
///
/// # Errors
/// `InvalidConstraint` naming the rule.
pub fn validate_session_ref(value: &str) -> Result<(), BookingRefusal> {
    if value.is_empty() {
        return Err(BookingRefusal::InvalidConstraint("session ref must not be empty".to_owned()));
    }
    if !value.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-')) {
        return Err(BookingRefusal::InvalidConstraint("session ref must use only ASCII alnum, '.', '_', or '-'".to_owned()));
    }
    Ok(())
}

/// Admits one turn before any model call, in the old order: the copy, the session, the zone, the window, then one
/// turn and one parse call on the session's tally. On a refusal the tally keeps what it admitted before it.
///
/// # Errors
/// The first rule broken; `SessionCapExhausted` when the tally is spent.
pub fn admit_constraint_turn(
    copy: &ConstraintFrontCopy,
    session_ref: &str,
    detected_visitor_zone: &str,
    window_start: u64,
    window_end: u64,
    caps: &ConstraintSessionCaps,
    tally: &mut ConstraintSessionTally,
) -> Result<(), BookingRefusal> {
    copy.validate()?;
    validate_session_ref(session_ref)?;
    validate_visitor_zone(detected_visitor_zone)?;
    if window_start >= window_end {
        return Err(BookingRefusal::InvalidConstraint("booking window must satisfy start < end".to_owned()));
    }
    tally.admit_turn(caps)?;
    tally.admit_model_call(caps)
}

/// What the front answers after the solve.
#[derive(Debug, Clone, PartialEq)]
pub enum ConstraintFrontOutcome {
    /// The solver's top slots, in the solver's order.
    Slots { offered: Vec<RankedSlot>, constraint: Constraint, visitor_tz: String },
    /// No slot fits: the page goes on by mail (#8122), or answers its no-fit line when it offers no mail.
    ContinueByMail { constraint: Constraint, visitor_tz: String },
    /// The text was off topic: the one configured answer, no solve and no second turn.
    Deflect,
}

/// The outcome of a turn from the parse's reading and the solve's slots. The zone the parse read overrides the
/// one detected.
#[must_use]
pub fn front_outcome(
    parsed: Option<(Constraint, Option<String>)>,
    detected_visitor_zone: &str,
    solved_slots: &[RankedSlot],
    max_offered_slots: u16,
) -> ConstraintFrontOutcome {
    let Some((constraint, zone_override)) = parsed else {
        return ConstraintFrontOutcome::Deflect;
    };
    let visitor_tz = zone_override.unwrap_or_else(|| detected_visitor_zone.to_owned());
    if solved_slots.is_empty() {
        return ConstraintFrontOutcome::ContinueByMail { constraint, visitor_tz };
    }
    ConstraintFrontOutcome::Slots { offered: top_ranked_slots(solved_slots, max_offered_slots), constraint, visitor_tz }
}

/// The top `max_offered` slots by rank, in the solver's own order among them: nothing invented, rewritten or rounded.
#[must_use]
pub fn top_ranked_slots(slots: &[RankedSlot], max_offered: u16) -> Vec<RankedSlot> {
    let max_offered = usize::from(max_offered);
    if slots.len() <= max_offered {
        return slots.to_vec();
    }
    let mut by_rank: Vec<usize> = (0..slots.len()).collect();
    by_rank.sort_by(|left, right| slots[*right].rank.total_cmp(&slots[*left].rank).then(left.cmp(right)));
    by_rank.truncate(max_offered);
    by_rank.sort_unstable();
    by_rank.into_iter().map(|index| slots[index].clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::constraint::CONSTRAINT_SCHEMA_VERSION;

    fn copy() -> ConstraintFrontCopy {
        ConstraintFrontCopy {
            speaker: "The host's assistant".to_owned(),
            slots_line: "These times fit:".to_owned(),
            no_fit_line: "Nothing fits; write to us.".to_owned(),
            off_topic_line: "I can only help with times.".to_owned(),
        }
    }

    fn caps() -> ConstraintSessionCaps {
        ConstraintSessionCaps { max_turns: 1, max_model_calls: 1, max_offered_slots: 2 }
    }

    fn constraint() -> Constraint {
        Constraint { schema_version: CONSTRAINT_SCHEMA_VERSION, weekdays: vec![], local_time_windows: vec![], utc_window: None, allow_flex_pool: false }
    }

    fn slot(start_utc: u64, rank: f32) -> RankedSlot {
        RankedSlot { start_utc, end_utc: start_utc + 60, rank }
    }

    #[test]
    fn a_turn_is_admitted_once_within_the_caps_and_refused_before_any_call_otherwise() {
        let mut tally = ConstraintSessionTally::default();
        admit_constraint_turn(&copy(), "session-1", "UTC", 0, 10, &caps(), &mut tally).unwrap();
        assert_eq!(admit_constraint_turn(&copy(), "session-1", "UTC", 0, 10, &caps(), &mut tally), Err(BookingRefusal::SessionCapExhausted));
        let mut fresh = ConstraintSessionTally::default();
        assert!(admit_constraint_turn(&copy(), "session 1", "UTC", 0, 10, &caps(), &mut fresh).is_err());
        assert!(admit_constraint_turn(&copy(), "session-1", "UTC", 10, 10, &caps(), &mut fresh).is_err());
        let mut blank = copy();
        blank.no_fit_line = " ".to_owned();
        assert!(admit_constraint_turn(&blank, "session-1", "UTC", 0, 10, &caps(), &mut fresh).unwrap_err().to_string().contains("no_fit_line"));
        assert_eq!(fresh, ConstraintSessionTally::default());
    }

    #[test]
    fn the_front_offers_the_top_slots_in_the_solvers_order_or_goes_on_by_mail_or_deflects() {
        let slots = [slot(0, 0.5), slot(60, 1.0), slot(120, 0.5), slot(180, 1.0)];
        assert_eq!(top_ranked_slots(&slots, 3), vec![slot(0, 0.5), slot(60, 1.0), slot(180, 1.0)]);
        let ConstraintFrontOutcome::Slots { offered, visitor_tz, .. } = front_outcome(Some((constraint(), Some("Asia/Tokyo".to_owned()))), "UTC", &slots, 2) else {
            panic!("slots were expected");
        };
        assert_eq!((offered, visitor_tz.as_str()), (vec![slot(60, 1.0), slot(180, 1.0)], "Asia/Tokyo"));
        assert!(matches!(front_outcome(Some((constraint(), None)), "UTC", &[], 2), ConstraintFrontOutcome::ContinueByMail { .. }));
        assert_eq!(front_outcome(None, "UTC", &slots, 2), ConstraintFrontOutcome::Deflect);
    }

    #[test]
    fn front_caps_must_admit_one_of_each() {
        assert!(validate_front_caps(&caps()).is_ok());
        assert!(validate_front_caps(&ConstraintSessionCaps { max_turns: 0, ..caps() }).is_err());
        assert!(validate_front_caps(&ConstraintSessionCaps { max_offered_slots: 0, ..caps() }).is_err());
    }
}
