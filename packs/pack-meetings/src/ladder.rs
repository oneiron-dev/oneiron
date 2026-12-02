//! The outcome's ladder and the due moments, pure: values in, values out. PORT of `calendar/outcome.rs`
//! (`outcome_from_machine_evidence`, `current_head`, `OutcomeHead::is_owner_answer`, `check_in_is_still_due`,
//! `plan_outcome_check_in`), `calendar/outcome/dispute.rs` (`disputing_machine_outcomes_in`) and
//! `calendar/prep/wake.rs` (`prep_fire_at`, `plan_check_in_re_ask`). The rules kept:
//! - silence is `unknown`, never `held` (MEET-I1); elapsed time is no evidence: no function here earns an outcome
//!   from a clock;
//! - a cancellation earns `cancelled_pre_start` only when it was known before the start;
//! - the owner's answer other than `unknown` is the head over every machine claim, also one recorded later; an
//!   owner's `unknown` (a reschedule) answers nothing, so later evidence still settles it (MEET-I2);
//! - the owner's NEWEST answer is his answer: it withdraws his earlier ones (`calendar/outcome/conditional.rs`
//!   189 to 215 retired the earlier heads), so his `unknown` after his `no_show` opens the event to evidence again;
//! - among heads of one rank, the later `recorded_at` wins, then the higher claim id: the same rows give the same
//!   head on every machine.

use crate::forms::{Basis, Evidence, Outcome, OutcomeValue};
use core_pack_api::base::fingerprint::Id;

/// The most rows one `meetings.outcome.record` may cite: a ceiling on what the caller chose, set high.
pub const SOURCES_AT_MOST: usize = 256;

/// The outcome one piece of machine evidence earns at `at_secs`, if any (`outcome_from_machine_evidence`).
pub fn earned(event_start_secs: u64, evidence: Evidence, at_secs: u64) -> Option<OutcomeValue> {
    let outcome = match evidence {
        // A cancellation that arrives once the event has begun is an ordinary cancellation: the outcome stays unknown.
        Evidence::CancelReceived if at_secs >= event_start_secs => return None,
        Evidence::CancelReceived => Outcome::CancelledPreStart,
        Evidence::Transcript | Evidence::JoinTelemetry => Outcome::Held,
        Evidence::ExplicitNoShow => Outcome::NoShow,
    };
    Some(OutcomeValue { outcome, basis: Basis::Machine, recorded_at: at_secs })
}

/// An owner's answer, which machine evidence never replaces: owner-attested, and not the `unknown` of a reschedule.
pub fn is_owner_answer(value: &OutcomeValue) -> bool {
    value.basis == Basis::OwnerAttested && value.outcome != Outcome::Unknown
}

/// The head among the believed outcome claims of one event (`current_head`): `None` is silence, read as unknown.
pub fn head(claims: &[(Id, OutcomeValue)]) -> Option<(Id, OutcomeValue)> {
    claims.iter().copied().max_by_key(|(id, value)| (is_owner_answer(value), value.recorded_at, *id))
}

/// The claims that stay live after an owner's answer: every claim that is not his, and the answer. The body
/// withdraws the rest in the answer's own batch (Memory's `withdraw_claim`; they stay as history).
pub fn after_answer(claims: &[(Id, OutcomeValue)], answer: (Id, OutcomeValue)) -> Vec<(Id, OutcomeValue)> {
    claims.iter().copied().filter(|(_, value)| value.basis != Basis::OwnerAttested).chain([answer]).collect()
}

/// Whether a lifecycle outcome heard from the publisher (a cancel said before the start) is stated beside the live
/// claims (PORT of old `calendar/outcome/conditional.rs` 219 to 245, `record_lifecycle_outcome_in_txn` with no
/// expected head): over silence or an OLDER `unknown` only. A claim of the same value already there (the cited status
/// is written once), a held or no show (they never lose), any other outcome, or a claim newer than it keeps it out.
pub fn lifecycle_may_state(claims: &[(Id, OutcomeValue)], value: &OutcomeValue) -> bool {
    claims.iter().all(|(_, live)| live.outcome == Outcome::Unknown && live.recorded_at <= value.recorded_at)
}

/// What the head reads as: silence is `unknown` (`project_event_outcome`).
pub fn head_outcome(claims: &[(Id, OutcomeValue)]) -> Outcome {
    head(claims).map_or(Outcome::Unknown, |(_, value)| value.outcome)
}

/// The machine claims that dispute an owner's answer at the head, oldest first; empty when the head is no owner's
/// answer.
pub fn disputing(claims: &[(Id, OutcomeValue)]) -> Vec<(Id, OutcomeValue)> {
    let Some((_, answer)) = head(claims).filter(|(_, value)| is_owner_answer(value)) else {
        return Vec::new();
    };
    let mut found: Vec<(Id, OutcomeValue)> =
        claims.iter().copied().filter(|(_, value)| value.basis == Basis::Machine && value.outcome != answer.outcome).collect();
    found.sort_by_key(|(id, value)| (value.recorded_at, *id));
    found
}

/// Whether the question is still due (`check_in_is_still_due`): a meeting, not cancelled, and no outcome claim
/// at all (an owner's `unknown` counts as an answer here, as it did).
pub fn ask_is_due(meeting: bool, cancelled: bool, claims: &[(Id, OutcomeValue)]) -> bool {
    meeting && !cancelled && claims.is_empty()
}

/// The brief's moment: the start less the lead, or none when that falls before the epoch (`prep_fire_at`).
pub fn brief_due_secs(start_secs: u64, lead_secs: u64) -> Option<u64> {
    start_secs.checked_sub(lead_secs)
}

/// The question's first moment: the end plus the grace (`plan_outcome_check_in`).
pub fn ask_due_secs(end_secs: u64, grace_secs: u64) -> u64 {
    end_secs.saturating_add(grace_secs)
}

/// The first wait of a firing whose read of calendar got no answer, and the longest: the core's ladder of refused
/// work (page 12 of the core's news: one minute after the first try, doubling, one hour at most).
pub const RETRY_FIRST_MS: u64 = 60_000;
pub const RETRY_MOST_MS: u64 = 3_600_000;

/// The moment such a firing tries again, counted from the moment it was first due, so no count is stored: a try at
/// `due + 60·(2ⁿ − 1)` seconds waits `60·2ⁿ` seconds, an hour at most.
pub fn retry_at_ms(due_ms: u64, now_ms: u64) -> u64 {
    now_ms.saturating_add(now_ms.saturating_sub(due_ms).saturating_add(RETRY_FIRST_MS).clamp(RETRY_FIRST_MS, RETRY_MOST_MS))
}

/// A late ask still runs inside the catch-up window after its moment; after it the question rests.
pub fn ask_lapsed(due_secs: u64, catch_up_secs: u64, now_secs: u64) -> bool {
    now_secs > due_secs.saturating_add(catch_up_secs)
}

const SECS_PER_DAY: i64 = 86_400;

/// The moment of the one morning re-ask for a question first asked at `asked_at`: `hour`:00 on the next local
/// calendar day, `offset_minutes_at` the zone's offset at an instant, so a daylight-saving change overnight still
/// lands on the morning's own clock (`plan_check_in_re_ask`, kept line for line).
pub fn re_ask_secs(asked_at: u64, hour: u8, offset_minutes_at: impl Fn(u64) -> i16) -> u64 {
    let offset_secs = |at: u64| i64::from(offset_minutes_at(at)) * 60;
    let asked = i64::try_from(asked_at).unwrap_or(i64::MAX);
    let morning_local = asked
        .saturating_add(offset_secs(asked_at))
        .div_euclid(SECS_PER_DAY)
        .saturating_add(1)
        .saturating_mul(SECS_PER_DAY)
        .saturating_add(i64::from(hour) * 3_600);
    let estimate = morning_local.saturating_sub(offset_secs(asked_at));
    let morning_offset = offset_secs(u64::try_from(estimate).unwrap_or(asked_at));
    u64::try_from(morning_local.saturating_sub(morning_offset)).unwrap_or(asked_at)
}
