// PORTED FROM crates/oneiron/src/llm/decision/questions/refresh/execution.rs @ fc850abbb26
//! Which units one refresh of a standing question asks, when a scheduled refresh is due, how long a failed refresh
//! waits, and whether a refresh may still land what it read. Also ported here: the failed refresh's hold of
//! `refresh.rs` (line 73) and `refresh/pump.rs` (lines 85-100, 215). Each unit asked again is a new act of the spine's;
//! what the asker may read is the Gate's view.

use core_pack_api::rows::memory::EntityId;
use core_pack_api::rows::scope::Moment;
use std::collections::BTreeSet;

/// Default of `standq.refresh.retry`, in seconds: the wait after a refresh that failed (`FAILED_REFRESH_HOLD_SECS`).
pub const REFRESH_RETRY_SECONDS_DEFAULT: u64 = 300;

/// Milliseconds in a second: a question's cadence and the hold are written in seconds, a moment is in milliseconds.
const MILLISECONDS_IN_A_SECOND: u64 = 1_000;

/// What started a refresh.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshTrigger {
    /// A unit of the question changed.
    Arrival(EntityId),
    /// The question's cadence came round.
    Schedule,
    /// A person asked for it.
    Manual,
    /// A backfill: each covered unit with no answer at the question's current version, once.
    Backfill,
}

/// The state of a question's schedule that a refresh reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScheduleHead {
    /// The current version of the question.
    pub version: u32,
    pub paused: bool,
    /// When a scheduled refresh last landed; none before the first.
    pub last_refresh: Option<Moment>,
    /// A failed refresh holds the question until this moment.
    pub retry_at: Option<Moment>,
}

/// How a question is kept fresh: asked again when a unit changes, and every so many seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RefreshCadence {
    pub on_arrival: bool,
    /// `None`: never on a schedule.
    pub every_seconds: Option<u64>,
}

/// A backfill of explicit joins: a unit with the sources its answer must rest on (fix 2383).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackfillJoin {
    pub unit: EntityId,
    pub sources: Vec<EntityId>,
}

/// One unit a refresh asks; with the sources of its join when a backfill named them, else `None`: the unit is shown
/// its neighbourhood.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitToAsk {
    pub unit: EntityId,
    pub join_sources: Option<Vec<EntityId>>,
}

/// What one refresh may read of a question besides its head.
#[derive(Debug, Clone, Copy)]
pub struct RefreshInputs<'a> {
    /// The units of the current version, frozen for it.
    pub units: &'a [EntityId],
    pub cadence: RefreshCadence,
    /// When the current version was written.
    pub version_written_at: Moment,
    /// The backfill set for the question: the version it was set at and its joins (empty: every unit).
    pub backfill: Option<(u32, &'a [BackfillJoin])>,
    /// The units that have an answer at the current version that still counts ([`answered_units_at`]).
    pub answered_at_head: &'a BTreeSet<EntityId>,
    /// For an arrival: whether the unit's change is still waiting to be asked about.
    pub arrival_waiting: bool,
}

/// One answer as [`answered_units_at`] reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnswerStanding {
    pub unit: EntityId,
    pub version: u32,
    /// Its claim is marked stale or is no longer active.
    pub stale_or_closed: bool,
}

/// The units counted as answered at `version`: those with an answer of that version whose claim is neither stale nor
/// closed. A unit whose only answer went stale is asked again by a backfill.
pub fn answered_units_at(version: u32, answers: impl IntoIterator<Item = AnswerStanding>) -> BTreeSet<EntityId> {
    answers.into_iter().filter(|answer| answer.version == version && !answer.stale_or_closed).map(|answer| answer.unit).collect()
}

/// Whether a scheduled refresh is due at `now`: the question has a cadence, and its period has passed since the last
/// scheduled refresh, or since its version was written when it has none yet.
pub fn scheduled_refresh_due(cadence: RefreshCadence, last_refresh: Option<Moment>, version_written_at: Moment, now: Moment) -> bool {
    let Some(every) = cadence.every_seconds else {
        return false;
    };
    now.0 >= last_refresh.unwrap_or(version_written_at).0.saturating_add(every.saturating_mul(MILLISECONDS_IN_A_SECOND))
}

/// The units one refresh asks, in the old order of its cases. A paused question asks none. A manual refresh asks every
/// unit. A backfill asks only while it was set at the current version: with joins, each join whose unit has no
/// counted answer, with the join's sources; without, each unit with no counted answer. A scheduled refresh asks every
/// unit when due, none before. An arrival asks its unit when the question refreshes on arrival, the unit is one of
/// the version's, and its change is still waiting.
pub fn units_to_ask(trigger: RefreshTrigger, head: &ScheduleHead, inputs: &RefreshInputs<'_>, now: Moment) -> Vec<UnitToAsk> {
    let neighbourhood = |unit: &EntityId| UnitToAsk { unit: *unit, join_sources: None };
    if head.paused {
        return Vec::new();
    }
    match trigger {
        RefreshTrigger::Manual => inputs.units.iter().map(neighbourhood).collect(),
        RefreshTrigger::Backfill => {
            let joins = match inputs.backfill {
                Some((version, joins)) if version == head.version => joins,
                _ => return Vec::new(),
            };
            if joins.is_empty() {
                inputs.units.iter().filter(|unit| !inputs.answered_at_head.contains(unit)).map(neighbourhood).collect()
            } else {
                joins
                    .iter()
                    .filter(|join| !inputs.answered_at_head.contains(&join.unit))
                    .map(|join| UnitToAsk { unit: join.unit, join_sources: Some(join.sources.clone()) })
                    .collect()
            }
        }
        RefreshTrigger::Schedule => {
            if !scheduled_refresh_due(inputs.cadence, head.last_refresh, inputs.version_written_at, now) {
                return Vec::new();
            }
            inputs.units.iter().map(neighbourhood).collect()
        }
        RefreshTrigger::Arrival(unit) => {
            if !inputs.cadence.on_arrival || !inputs.units.contains(&unit) || !inputs.arrival_waiting {
                return Vec::new();
            }
            vec![neighbourhood(&unit)]
        }
    }
}

/// The moment a refresh that failed at `now` holds its question until.
pub fn retry_at_after_failure(now: Moment, retry_seconds: u64) -> Moment {
    Moment(now.0.saturating_add(retry_seconds.saturating_mul(MILLISECONDS_IN_A_SECOND)))
}

/// Whether the question is held at `now`: paused, or under a failed refresh's hold.
pub fn held_at(head: &ScheduleHead, now: Moment) -> bool {
    head.paused || head.retry_at.is_some_and(|until| until > now)
}

/// Whether a refresh may land what it read: the head it started from still stands (the same version, not paused, the
/// same last refresh). A head that moved lands nothing; the next refresh asks again.
pub fn head_unchanged(started: &ScheduleHead, now: &ScheduleHead) -> bool {
    now.version == started.version && !now.paused && now.last_refresh == started.last_refresh
}

/// The sources an answer names: the rows its context showed, the unit first; the unit alone when it was shown no
/// context (STANDQ-I1).
pub fn answer_sources(unit: EntityId, context: Option<&[EntityId]>) -> Vec<EntityId> {
    context.map_or_else(|| vec![unit], <[EntityId]>::to_vec)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(at: u8) -> EntityId {
        EntityId::of(&[&[at]])
    }

    fn head() -> ScheduleHead {
        ScheduleHead { version: 2, paused: false, last_refresh: None, retry_at: None }
    }

    fn asked(units: &[UnitToAsk]) -> Vec<EntityId> {
        units.iter().map(|unit| unit.unit).collect()
    }

    #[test]
    fn a_paused_question_asks_nothing_and_a_manual_refresh_asks_every_unit() {
        let units = [id(1), id(2)];
        let none = BTreeSet::new();
        let inputs = RefreshInputs {
            units: &units,
            cadence: RefreshCadence { on_arrival: true, every_seconds: Some(60) },
            version_written_at: Moment(0),
            backfill: None,
            answered_at_head: &none,
            arrival_waiting: true,
        };
        assert_eq!(asked(&units_to_ask(RefreshTrigger::Manual, &head(), &inputs, Moment(0))), units);
        let paused = ScheduleHead { paused: true, ..head() };
        for trigger in [RefreshTrigger::Manual, RefreshTrigger::Schedule, RefreshTrigger::Backfill, RefreshTrigger::Arrival(id(1))] {
            assert!(units_to_ask(trigger, &paused, &inputs, Moment(u64::MAX)).is_empty());
        }
    }

    #[test]
    fn a_schedule_asks_when_its_period_passed_since_the_last_refresh() {
        let cadence = RefreshCadence { on_arrival: false, every_seconds: Some(60) };
        assert!(!scheduled_refresh_due(cadence, None, Moment(1_000), Moment(60_999)));
        assert!(scheduled_refresh_due(cadence, None, Moment(1_000), Moment(61_000)));
        assert!(!scheduled_refresh_due(cadence, Some(Moment(100_000)), Moment(1_000), Moment(159_999)));
        assert!(scheduled_refresh_due(cadence, Some(Moment(100_000)), Moment(1_000), Moment(160_000)));
        assert!(!scheduled_refresh_due(RefreshCadence { every_seconds: None, ..cadence }, None, Moment(0), Moment(u64::MAX)));
    }

    #[test]
    fn fix_2383_a_backfill_answers_each_unanswered_unit_once_at_its_version() {
        let units = [id(1), id(2), id(3)];
        let answered = answered_units_at(
            2,
            [
                AnswerStanding { unit: id(1), version: 2, stale_or_closed: false },
                AnswerStanding { unit: id(2), version: 2, stale_or_closed: true },
                AnswerStanding { unit: id(3), version: 1, stale_or_closed: false },
            ],
        );
        assert_eq!(answered, BTreeSet::from([id(1)]));
        let joins = [BackfillJoin { unit: id(1), sources: vec![id(9)] }, BackfillJoin { unit: id(3), sources: vec![id(8)] }];
        let mut inputs = RefreshInputs {
            units: &units,
            cadence: RefreshCadence { on_arrival: false, every_seconds: None },
            version_written_at: Moment(0),
            backfill: Some((2, &[])),
            answered_at_head: &answered,
            arrival_waiting: false,
        };
        assert_eq!(asked(&units_to_ask(RefreshTrigger::Backfill, &head(), &inputs, Moment(0))), [id(2), id(3)]);
        inputs.backfill = Some((2, &joins));
        let with_joins = units_to_ask(RefreshTrigger::Backfill, &head(), &inputs, Moment(0));
        assert_eq!(with_joins, vec![UnitToAsk { unit: id(3), join_sources: Some(vec![id(8)]) }]);
        inputs.backfill = Some((1, &joins));
        assert!(units_to_ask(RefreshTrigger::Backfill, &head(), &inputs, Moment(0)).is_empty());
    }

    #[test]
    fn an_arrival_asks_its_unit_only_when_it_may() {
        let units = [id(1)];
        let none = BTreeSet::new();
        let mut inputs = RefreshInputs {
            units: &units,
            cadence: RefreshCadence { on_arrival: true, every_seconds: None },
            version_written_at: Moment(0),
            backfill: None,
            answered_at_head: &none,
            arrival_waiting: true,
        };
        assert_eq!(asked(&units_to_ask(RefreshTrigger::Arrival(id(1)), &head(), &inputs, Moment(0))), [id(1)]);
        assert!(units_to_ask(RefreshTrigger::Arrival(id(2)), &head(), &inputs, Moment(0)).is_empty());
        inputs.arrival_waiting = false;
        assert!(units_to_ask(RefreshTrigger::Arrival(id(1)), &head(), &inputs, Moment(0)).is_empty());
        inputs.arrival_waiting = true;
        inputs.cadence.on_arrival = false;
        assert!(units_to_ask(RefreshTrigger::Arrival(id(1)), &head(), &inputs, Moment(0)).is_empty());
    }

    #[test]
    fn a_failed_refresh_holds_for_the_retry_and_a_moved_head_lands_nothing() {
        let until = retry_at_after_failure(Moment(10_000), REFRESH_RETRY_SECONDS_DEFAULT);
        assert_eq!(until, Moment(310_000));
        let held = ScheduleHead { retry_at: Some(until), ..head() };
        assert!(held_at(&held, Moment(309_999)));
        assert!(!held_at(&held, Moment(310_000)));
        assert!(held_at(&ScheduleHead { paused: true, ..head() }, Moment(0)));
        assert!(head_unchanged(&head(), &head()));
        assert!(!head_unchanged(&head(), &ScheduleHead { version: 3, ..head() }));
        assert!(!head_unchanged(&head(), &ScheduleHead { paused: true, ..head() }));
        assert!(!head_unchanged(&head(), &ScheduleHead { last_refresh: Some(Moment(1)), ..head() }));
    }

    #[test]
    fn standq_i1_an_answer_names_its_unit_and_what_it_was_read_from() {
        assert_eq!(answer_sources(id(1), None), vec![id(1)]);
        assert_eq!(answer_sources(id(1), Some(&[id(1), id(4)])), vec![id(1), id(4)]);
    }
}
