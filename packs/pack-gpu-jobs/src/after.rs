// PORTED FROM crates/oneiron/src/work_order/after.rs; crates/oneiron/src/work_order/setting_keys.rs @ fc850abbb26
//! The after slot's default rule: what follows an attempt's end. A retry is a new attempt of the same order under
//! a new key; the old key is never sent again. The end cause cuts the options, and the counts and the waits come
//! from the Setting `gpu.retry`. A wait stands as the reason `gpu.retry_not_before`, like any waiting order.
//!
//! Ported from the old `crates/oneiron/src/work_order/after.rs` and `work_order/setting_keys.rs`: values in,
//! values out.
use crate::declaration::{RETRY_ON_ENTRY, defaults};
use crate::forms::{DECIDED_BY_DEFAULT, Decision, End, OrderRow, WorkloadPin};
use crate::blocker::{self, Clearing};
use crate::words;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use std::collections::BTreeMap;

/// The rule's name in a decision's reason.
pub const AFTER_RULE: &str = "typed_retry@1";

/// How many tries one cause gets by itself, and the wait before each. Old: `RetryRule`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RetryRule {
    pub count: u8,
    pub first_ms: u64,
    /// The wait doubles with each try of the cause.
    pub doubling: bool,
}

/// The value of `gpu.retry`, read. Old: `RetryPolicy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RetryPolicy {
    pub never_started: RetryRule,
    pub start_window_passed: RetryRule,
    pub lost: RetryRule,
    /// For an end cause the order lists in `retry_on`.
    pub on_request: RetryRule,
}

impl RetryPolicy {
    /// The policy a value of `gpu.retry` holds: an entry it lacks or that does not read takes the default's, and
    /// a count above 32 is read as 32 (`declaration::defaults::RETRY_COUNT_MAX`).
    /// Old: `RetryPolicy::default` and its `SettingValue` reader.
    pub fn of_setting(value: &Value) -> RetryPolicy {
        let entries = value.as_map();
        let read = |entry: &str, default: RetryRule| {
            let Some(fields) = entries.and_then(|map| map.get(entry)).and_then(Value::as_map) else { return default };
            let int = |field: &str| fields.get(field).and_then(Value::as_int).filter(|n| *n >= 0);
            match (int("count"), int("first_ms")) {
                (Some(count), Some(first_ms)) => RetryRule { count: count.min(RETRY_COUNT_MAX) as u8, first_ms: first_ms as u64, doubling: default.doubling },
                _ => default,
            }
        };
        let default = RetryPolicy::default();
        RetryPolicy {
            never_started: read(words::NEVER_STARTED.as_str(), default.never_started),
            start_window_passed: read(words::START_WINDOW_PASSED.as_str(), default.start_window_passed),
            lost: read(words::LOST.as_str(), default.lost),
            on_request: read(RETRY_ON_ENTRY, default.on_request),
        }
    }
}

/// The most tries one rule may give: a count above it is read as it. Old: `RETRY_COUNT_MAX` of `work_order/after.rs`.
const RETRY_COUNT_MAX: i64 = defaults::RETRY_COUNT_MAX;

impl Default for RetryPolicy {
    /// The old table: 3 tries of an end that never started, the wait doubling from 30 s; one of a start window
    /// that passed; none of a lost machine; one of an end the order lists. The same as the declared default of
    /// `gpu.retry`, which does not hold `doubling`.
    fn default() -> RetryPolicy {
        let rule = |count, doubling| RetryRule { count, first_ms: 30_000, doubling };
        RetryPolicy { never_started: rule(3, true), start_window_passed: rule(1, false), lost: RetryRule { first_ms: 0, ..rule(0, false) }, on_request: rule(1, false) }
    }
}

/// What the rule picks after an end. Old: `AfterPick`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AfterPick {
    Done,
    RetryNow,
    RetryAt(Moment),
    GiveUp,
}

/// The rule on the end `end` of `order`'s last attempt at `now`: the lawful options the end allows and the
/// rule's pick, as the slot's decision. `tries_by_cause` counts the attempts that ended with each cause before
/// this one. An exit with 0 is done; an end whose cause the policy or the order's `retry_on` gives tries left is
/// tried again (at once, or after the wait); a workload that is not `retry_safe` is never tried again after it
/// started; anything else is given up. Old: `after_rule`, `retry_class`, `same_class`.
pub fn after_rule(order: &OrderRow, pin: &WorkloadPin, end: &End, tries_by_cause: &BTreeMap<String, u32>, policy: &RetryPolicy, now: Moment) -> (AfterPick, Decision) {
    use words::*;
    let cause = &end.cause;
    let started = !(never_started(cause) || *cause == START_WINDOW_PASSED);
    let (options, pick, why): (&[&str], AfterPick, String) = if *cause == EXITED && end.exit == Some(0) {
        (&["done"], AfterPick::Done, "it succeeded".to_string())
    } else if *cause == WRITTEN_OFF {
        (&["give_up"], AfterPick::GiveUp, "the Owner wrote it off: nothing starts again unless somebody orders again".to_string())
    } else if [REVOKED, STOPPED].contains(cause) {
        (&["give_up"], AfterPick::GiveUp, "this end is never tried again".to_string())
    } else if started && !pin.retry_safe {
        (&["give_up"], AfterPick::GiveUp, "the workload is not safe to run twice, and it started".to_string())
    } else {
        let options: &[&str] = if never_started(cause) { &["retry_now", "retry_at", "give_up"] } else { &["retry_at", "give_up"] };
        match retry_class(cause, order, policy) {
            None => (&["give_up"], AfterPick::GiveUp, "a failure that would come again is not tried again unless the order lists it".to_string()),
            Some(rule) => {
                // The ends of this class before this one.
                let earlier = tries_by_cause.iter().filter(|(ended, _)| class_of(ended) == class_of(cause.as_str())).fold(0_u32, |sum, (_, n)| sum.saturating_add(*n));
                if earlier >= u32::from(rule.count) {
                    (options, AfterPick::GiveUp, format!("{} tries of this end are used", rule.count))
                } else {
                    let factor = if rule.doubling { 1_u64.checked_shl(earlier).unwrap_or(u64::MAX) } else { 1 };
                    let wait = rule.first_ms.saturating_mul(factor);
                    (options, AfterPick::RetryAt(Moment(now.0.saturating_add(wait))), format!("try {} of {} after {wait} ms", earlier + 1, rule.count))
                }
            }
        }
    };
    let decision = Decision { options: options.iter().map(|option| option.to_string()).collect(), pick: option_of(pick).to_string(), by: DECIDED_BY_DEFAULT, why: format!("{AFTER_RULE}: {why}") };
    (pick, decision)
}

/// The name of a pick among a decision's options. Old: `AfterPick::option`.
fn option_of(pick: AfterPick) -> &'static str {
    match pick {
        AfterPick::Done => "done",
        AfterPick::RetryNow => "retry_now",
        AfterPick::RetryAt(_) => "retry_at",
        AfterPick::GiveUp => "give_up",
    }
}

/// An end of zero seconds that never started: the word itself, or a launch the scope refused with a reason that
/// clears by waiting (the body names such an end by the refusal's word). A refusal that never clears by waiting is
/// not tried again. Old: a refusal before launch ended `NeverStarted`; a changed template ended
/// `LaunchRefusedChanged`, never retried.
fn never_started(cause: &Name) -> bool {
    *cause == words::NEVER_STARTED || matches!(blocker::clearing(cause), Clearing::Standing | Clearing::Capacity | Clearing::Condition)
}

/// The ends an order may list in `retry_on`: an exit other than 0, and a limit. Old: `retry_class`'s listed arms.
const LISTABLE: [Name; 4] = [words::EXITED, words::MEMORY_LIMIT, words::DISK_LIMIT, words::TIME_LIMIT];

/// Which rule an end draws on, when any. Old: `retry_class`.
fn retry_class(cause: &Name, order: &OrderRow, policy: &RetryPolicy) -> Option<RetryRule> {
    match cause {
        cause if never_started(cause) => Some(policy.never_started),
        cause if *cause == words::START_WINDOW_PASSED => Some(policy.start_window_passed),
        cause if *cause == words::LOST => Some(policy.lost),
        cause if LISTABLE.contains(cause) && order.retry_on.contains(cause) => Some(policy.on_request),
        _ => None,
    }
}

/// Ends of one class count against one count: an exit and the three limits are one class. Old: `same_class`.
fn class_of(cause: &str) -> u8 {
    match cause {
        cause if Name::parse(cause).is_ok_and(|cause| never_started(&cause)) => 0,
        cause if cause == words::START_WINDOW_PASSED.as_str() => 1,
        cause if cause == words::LOST.as_str() => 2,
        cause if LISTABLE.iter().any(|listed| listed.as_str() == cause) => 3,
        _ => 4,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::declaration::retry_entry;
    use crate::fit::fixtures::{order, pin};
    use crate::forms::Request;

    fn end(cause: Name, exit: Option<i32>) -> End {
        End { cause, occupied_ms: 0, exit, checkpoint: None }
    }
    fn tries(pairs: &[(Name, u32)]) -> BTreeMap<String, u32> {
        pairs.iter().map(|(cause, n)| (cause.as_str().to_string(), *n)).collect()
    }

    /// The declared default of `gpu.retry` reads as the old table; an entry that does not read takes the default's,
    /// and a count above 32 is read as 32.
    #[test]
    fn the_setting_reads_as_the_old_table_and_a_count_above_32_as_32() {
        let declared = crate::declaration().keys.into_iter().find(|key| key.name == crate::keys::RETRY).expect("declared").default;
        assert_eq!(RetryPolicy::of_setting(&declared), RetryPolicy::default());
        let value = Value::Map(BTreeMap::from([("gpu.lost".to_string(), retry_entry(99, 5)), ("retry_on".to_string(), retry_entry(-1, 5))]));
        let read = RetryPolicy::of_setting(&value);
        assert_eq!((read.lost.count, read.lost.first_ms, read.on_request), (32, 5, RetryPolicy::default().on_request));
        assert_eq!(RetryPolicy::of_setting(&Value::Absent), RetryPolicy::default());
    }

    /// An end that never started is tried again after a wait that doubles, until its count is used.
    #[test]
    fn a_never_started_end_waits_doubling_until_its_count_is_used() {
        let policy = RetryPolicy::default();
        let never = end(words::NEVER_STARTED, None);
        let after = |n| after_rule(&order(Request::default()), &pin(), &never, &tries(&[(words::NEVER_STARTED, n)]), &policy, Moment(1_000)).0;
        assert_eq!((after(0), after(2), after(3)), (AfterPick::RetryAt(Moment(31_000)), AfterPick::RetryAt(Moment(121_000)), AfterPick::GiveUp));
    }

    /// An exit with 0 is done; a nonzero exit or a limit is tried again only when the order lists it, and the exit
    /// and the limits count against one count.
    #[test]
    fn a_failure_is_tried_again_only_when_listed_and_one_class_shares_one_count() {
        let policy = RetryPolicy::default();
        let mut listed = order(Request::default());
        assert_eq!(after_rule(&listed, &pin(), &end(words::EXITED, Some(0)), &BTreeMap::new(), &policy, Moment(0)).0, AfterPick::Done);
        assert_eq!(after_rule(&listed, &pin(), &end(words::EXITED, Some(3)), &BTreeMap::new(), &policy, Moment(0)).0, AfterPick::GiveUp);
        listed.retry_on = vec![words::EXITED];
        assert_eq!(after_rule(&listed, &pin(), &end(words::EXITED, Some(3)), &BTreeMap::new(), &policy, Moment(0)).0, AfterPick::RetryAt(Moment(30_000)));
        assert_eq!(after_rule(&listed, &pin(), &end(words::EXITED, Some(3)), &tries(&[(words::TIME_LIMIT, 1)]), &policy, Moment(0)).0, AfterPick::GiveUp);
    }

    /// A launch refused with a reason that clears by waiting never started, and shares that count; one refused
    /// with a reason that never clears by waiting is given up.
    #[test]
    fn a_launch_refused_for_a_while_never_started_and_one_refused_for_good_is_given_up() {
        let policy = RetryPolicy::default();
        let order = order(Request::default());
        let unsafe_pin = WorkloadPin { retry_safe: false, ..pin() };
        let off = end(words::EXECUTION_OFF, None);
        assert_eq!(after_rule(&order, &unsafe_pin, &off, &tries(&[(words::NEVER_STARTED, 1)]), &policy, Moment(0)).0, AfterPick::RetryAt(Moment(60_000)));
        assert_eq!(after_rule(&order, &pin(), &off, &tries(&[(words::NEVER_STARTED, 2), (words::MACHINE_DRAINING, 1)]), &policy, Moment(0)).0, AfterPick::GiveUp);
        assert_eq!(after_rule(&order, &pin(), &end(words::NO_SCOPE, None), &BTreeMap::new(), &policy, Moment(0)).0, AfterPick::GiveUp);
    }

    /// A lost machine is not tried again by default; a write-off, a revoke and a stop never; a workload that is not
    /// safe to run twice is not tried again once it started, and the decision lists only the lawful options.
    #[test]
    fn ends_that_are_never_tried_again_and_a_workload_not_safe_twice() {
        let policy = RetryPolicy { lost: RetryRule { count: 5, ..RetryPolicy::default().lost }, ..RetryPolicy::default() };
        let unsafe_pin = WorkloadPin { retry_safe: false, ..pin() };
        let order = order(Request::default());
        for cause in [words::WRITTEN_OFF, words::REVOKED, words::STOPPED] {
            let (pick, decision) = after_rule(&order, &pin(), &end(cause, None), &BTreeMap::new(), &policy, Moment(0));
            assert_eq!((pick, decision.options), (AfterPick::GiveUp, vec!["give_up".to_string()]));
        }
        assert_eq!(after_rule(&order, &pin(), &end(words::LOST, None), &BTreeMap::new(), &RetryPolicy::default(), Moment(0)).0, AfterPick::GiveUp);
        assert_eq!(after_rule(&order, &unsafe_pin, &end(words::LOST, None), &BTreeMap::new(), &policy, Moment(0)).0, AfterPick::GiveUp);
        let (pick, decision) = after_rule(&order, &unsafe_pin, &end(words::NEVER_STARTED, None), &BTreeMap::new(), &policy, Moment(0));
        assert_eq!((pick, decision.options.len(), decision.pick), (AfterPick::RetryAt(Moment(30_000)), 3, "retry_at".to_string()));
    }
}
