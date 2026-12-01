//! When an offer rests and when it is tried again: values in, values out. The rows are written by the attempt verbs.
//!
//! PORT of old `crates/oneiron-server/src/models/cooldown.rs`, `cooldown/offer_core.rs`, `cooldown/account_park.rs`,
//! `ladder/step_quota.rs`, `ladder/stream_health.rs` and `soniox/quota.rs`. Kept: the rest doubles per strike up to
//! the longest; a spent window rests until its reset, however far; spent credit rests until an Owner clears it; one
//! probe after a health rest; stable after N answers over M seconds; a spent prepaid account parks all its offers;
//! a failure does not widen a limit. Replaced: the wait slices and the state of the process (the state is the row).

use crate::forms::{Cooldown, CooldownWhy, Failure};
use core_pack_api::rows::scope::Moment;

/// The values of `model.cooldown.first_secs`, `.growth` and `.longest_secs`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LimitBounds {
    pub first_secs: u64,
    pub growth: u64,
    pub longest_secs: u64,
}

/// The values of the five `model.health.*` keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HealthBounds {
    pub rest_first_secs: u64,
    pub rest_longest_secs: u64,
    pub stable_answers: u32,
    pub stable_secs: u64,
    pub probe_hold_longest_secs: u64,
}

/// Whether an offer may be tried at a moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Try {
    /// It does not rest.
    Free,
    /// Its health rest ended: this ONE request is its probe (the row is put with the probe marked out).
    Probe,
    /// It rests, or its one probe is out.
    Resting { until: Moment, why: CooldownWhy },
}

/// Whether the offer of this row may be tried at `now` (old `health_rest`, `limit_rest`, `Health::probe_out`).
pub fn may_try(row: Option<&Cooldown>, now: Moment, health: &HealthBounds) -> Try {
    let _ = (row, now, health);
    todo!("port of old models/cooldown/offer_core.rs: health_rest, limit_rest; cooldown.rs: Health::probe_out")
}

/// The row of `offer` after an attempt at it failed with `failure`; `None` when the class starts no rest and the row stays as it is
/// (old `rest_end`, `failed_down_at`). `jitter_seed` spreads two offers refused together (the old code hashed the
/// offer's key and the time: the caller hands a number made the same way).
pub fn after_failure(offer: &str, earlier: Option<&Cooldown>, failure: &Failure, now: Moment, limits: &LimitBounds, health: &HealthBounds, jitter_seed: u64) -> Option<Cooldown> {
    let _ = (offer, earlier, failure, now, limits, health, jitter_seed);
    todo!("port of old models/cooldown.rs: rest_end; cooldown/offer_core.rs: failed_down_at; ladder/step_quota.rs")
}

/// What a served attempt does to the row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AfterAnswer {
    /// No row, or a row that stays as it is.
    Keep,
    /// The row changes (an answer on probation is counted).
    Put(Cooldown),
    /// The offer is stable again: the row goes.
    Remove,
}

/// The row after an attempt was served (old `succeeded_at`).
pub fn after_answer(earlier: Option<&Cooldown>, now: Moment, health: &HealthBounds) -> AfterAnswer {
    let _ = (earlier, now, health);
    todo!("port of old models/cooldown/offer_core.rs: succeeded_at")
}

/// One writer a row, a reader takes the longest: the row that rests longest among the rows of one offer.
pub fn longest<'a>(rows: impl IntoIterator<Item = &'a Cooldown>) -> Option<&'a Cooldown> {
    let _ = rows.into_iter();
    todo!("the design's choice 9: a reader takes the longest of the machines' rows")
}

/// True when this rest parks every offer of its prepaid provider (old `account_park.rs`, `parks_account`).
pub fn parks_account(row: &Cooldown) -> bool {
    let _ = row;
    todo!("port of old models/cooldown/account_park.rs: parks_account")
}

/// The earliest moment one of these resting offers is back: what `model.all_cooling` tells the caller. `None` when
/// every one waits for an Owner.
pub fn earliest_back<'a>(rows: impl IntoIterator<Item = &'a Cooldown>) -> Option<Moment> {
    let _ = rows.into_iter();
    todo!("port of old models/ladder/step_quota.rs: parked_refusal")
}
