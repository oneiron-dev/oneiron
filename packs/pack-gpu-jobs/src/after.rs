// PORTED FROM crates/oneiron/src/work_order/after.rs; crates/oneiron/src/work_order/setting_keys.rs @ fc850abbb26
//! The after slot's default rule: what follows an attempt's end. A retry is a new attempt of the same order under
//! a new key; the old key is never sent again. The end cause cuts the options, and the counts and the waits come
//! from the Setting `gpu.retry`. A wait stands as the reason `gpu.retry_not_before`, like any waiting order.
use crate::blocker::{self, Clearing};
use crate::declaration::RETRY_ON_ENTRY;
use crate::forms::{DECIDED_BY_DEFAULT, Decision, End, OrderRow, WorkloadPin};
use crate::words;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use std::collections::BTreeMap;

/// The rule's name in a decision's reason.
pub const AFTER_RULE: &str = "typed_retry@1";

/// How many tries one cause gets by itself, and the wait before each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RetryRule {
    pub count: u32,
    pub first_ms: u64,
    /// The wait doubles with each try of the cause.
    pub doubling: bool,
}

/// The value of `gpu.retry`, read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RetryPolicy {
    pub never_started: RetryRule,
    pub start_window_passed: RetryRule,
    pub lost: RetryRule,
    /// For an end cause the order lists in `retry_on`.
    pub on_request: RetryRule,
}

impl RetryPolicy {
    /// The policy a value of `gpu.retry` holds: an entry it lacks or that does not read takes the default's.
    pub fn of_setting(value: &Value) -> RetryPolicy {
        let entries = value.as_map();
        let read = |entry: &str, default: RetryRule| {
            let Some(fields) = entries
                .and_then(|map| map.get(entry))
                .and_then(Value::as_map)
            else {
                return default;
            };
            let int = |field: &str| {
                fields
                    .get(field)
                    .and_then(Value::as_int)
                    .filter(|n| *n >= 0)
            };
            match (int("count"), int("first_ms")) {
                (Some(count), Some(first_ms)) => RetryRule {
                    count: u32::try_from(count).unwrap_or(u32::MAX),
                    first_ms: first_ms as u64,
                    doubling: default.doubling,
                },
                _ => default,
            }
        };
        let default = RetryPolicy::default();
        RetryPolicy {
            never_started: read(words::NEVER_STARTED.as_str(), default.never_started),
            start_window_passed: read(
                words::START_WINDOW_PASSED.as_str(),
                default.start_window_passed,
            ),
            lost: read(words::LOST.as_str(), default.lost),
            on_request: read(RETRY_ON_ENTRY, default.on_request),
        }
    }
}

impl Default for RetryPolicy {
    fn default() -> RetryPolicy {
        let rule = |count, first_ms, doubling| RetryRule {
            count,
            first_ms,
            doubling,
        };
        RetryPolicy {
            never_started: rule(3, 30_000, true),
            start_window_passed: rule(1, 30_000, false),
            lost: rule(0, 0, false),
            on_request: rule(1, 30_000, false),
        }
    }
}

/// What the rule picks after an end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AfterPick {
    Done,
    RetryNow,
    RetryAt(Moment),
    GiveUp,
}

/// The lawful options and default choice after an attempt. Counts exclude this end.
pub fn after_rule(
    order: &OrderRow,
    pin: &WorkloadPin,
    end: &End,
    tries_by_cause: &BTreeMap<String, u32>,
    policy: &RetryPolicy,
    now: Moment,
) -> (AfterPick, Decision) {
    let (pick, decision, _) = after_decision(order, pin, end, tries_by_cause, policy, now);
    (pick, decision)
}

/// A decider may still choose a delayed retry after the default count runs out.
/// Keep its due time with the decision so the two use the same schedule.
pub(crate) fn after_decision(
    order: &OrderRow,
    pin: &WorkloadPin,
    end: &End,
    tries: &BTreeMap<String, u32>,
    policy: &RetryPolicy,
    now: Moment,
) -> (AfterPick, Decision, Option<Moment>) {
    use words::*;
    let cause = &end.cause;
    let class = retry_class(cause);
    let started = !matches!(class, Some(RetryClass::NeverStarted | RetryClass::Window));
    let mut retry_at = None;
    let (options, pick, why): (&[&str], AfterPick, String) = if *cause == EXITED
        && end.exit == Some(0)
    {
        (&["done"], AfterPick::Done, "it succeeded".to_string())
    } else if *cause == WRITTEN_OFF {
        (
            &["give_up"],
            AfterPick::GiveUp,
            "the Owner wrote it off: nothing starts again unless somebody orders again".to_string(),
        )
    } else if [REVOKED, STOPPED].contains(cause) {
        (
            &["give_up"],
            AfterPick::GiveUp,
            "this end is never tried again".to_string(),
        )
    } else if started && !pin.retry_safe {
        (
            &["give_up"],
            AfterPick::GiveUp,
            "the workload is not safe to run twice, and it started".to_string(),
        )
    } else if let Some(class) =
        class.filter(|c| *c != RetryClass::Listed || order.retry_on.contains(cause))
    {
        let options: &[&str] = if class == RetryClass::NeverStarted {
            &["retry_now", "retry_at", "give_up"]
        } else {
            &["retry_at", "give_up"]
        };
        let (earlier, count, wait) = class.schedule(tries, policy);
        let at = Moment(now.0.saturating_add(wait));
        retry_at = Some(at);
        if earlier >= count {
            (
                options,
                AfterPick::GiveUp,
                format!("{count} tries of this end are used"),
            )
        } else {
            (
                options,
                AfterPick::RetryAt(at),
                format!("try {} of {count} after {wait} ms", earlier + 1),
            )
        }
    } else {
        (
            &["give_up"],
            AfterPick::GiveUp,
            "a failure that would come again is not tried again unless the order lists it"
                .to_string(),
        )
    };
    let decision = Decision {
        options: options.iter().map(|option| option.to_string()).collect(),
        pick: option_of(pick).to_string(),
        by: DECIDED_BY_DEFAULT,
        why: format!("{AFTER_RULE}: {why}"),
    };
    (pick, decision, retry_at)
}

/// The name of a pick among a decision's options.
fn option_of(pick: AfterPick) -> &'static str {
    match pick {
        AfterPick::Done => "done",
        AfterPick::RetryNow => "retry_now",
        AfterPick::RetryAt(_) => "retry_at",
        AfterPick::GiveUp => "give_up",
    }
}

/// The pick that an option's name stands for, [`option_of`] read back. A retry that waits is due at `retry_at`.
pub(crate) fn pick_of(option: &str, retry_at: Option<Moment>) -> Option<AfterPick> {
    let waits = retry_at.map(AfterPick::RetryAt);
    let picks = [
        Some(AfterPick::Done),
        Some(AfterPick::RetryNow),
        waits,
        Some(AfterPick::GiveUp),
    ];
    let mut picks = picks.into_iter().flatten();
    picks.find(|pick| option_of(*pick) == option)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RetryClass {
    NeverStarted,
    Window,
    Lost,
    Listed,
}

/// Refusals that clear by waiting share a budget with launches that never
/// started. Exits and limits share one budget across all listed causes.
fn retry_class(cause: &Name) -> Option<RetryClass> {
    use words::*;
    if *cause == NEVER_STARTED
        || matches!(
            blocker::clearing(cause),
            Clearing::Standing | Clearing::Capacity | Clearing::Condition
        )
    {
        Some(RetryClass::NeverStarted)
    } else if *cause == START_WINDOW_PASSED {
        Some(RetryClass::Window)
    } else if *cause == LOST {
        Some(RetryClass::Lost)
    } else if [EXITED, MEMORY_LIMIT, DISK_LIMIT, TIME_LIMIT].contains(cause) {
        Some(RetryClass::Listed)
    } else {
        None
    }
}

impl RetryClass {
    fn schedule(self, tries: &BTreeMap<String, u32>, policy: &RetryPolicy) -> (u32, u32, u64) {
        let rule = match self {
            Self::NeverStarted => policy.never_started,
            Self::Window => policy.start_window_passed,
            Self::Lost => policy.lost,
            Self::Listed => policy.on_request,
        };
        let earlier = tries
            .iter()
            .filter(|(cause, _)| {
                Name::parse(cause).is_ok_and(|name| retry_class(&name) == Some(self))
            })
            .fold(0_u32, |sum, (_, n)| sum.saturating_add(*n));
        let factor = if rule.doubling {
            1_u64.checked_shl(earlier).unwrap_or(u64::MAX)
        } else {
            1
        };
        (earlier, rule.count, rule.first_ms.saturating_mul(factor))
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
    /// and a count is read as it is set, however large.
    #[test]
    fn the_setting_reads_as_the_old_table_and_a_count_as_it_is_set() {
        let declared = crate::declaration().keys.into_iter().find(|key| key.name == crate::keys::RETRY).expect("declared").default;
        assert_eq!(RetryPolicy::of_setting(&declared), RetryPolicy::default());
        let value = Value::Map(BTreeMap::from([
            ("gpu.lost".to_string(), retry_entry(5_000, 5)),
            ("retry_on".to_string(), retry_entry(-1, 5)),
        ]));
        let read = RetryPolicy::of_setting(&value);
        assert_eq!((read.lost.count, read.lost.first_ms), (5_000, 5));
        assert_eq!(read.on_request, RetryPolicy::default().on_request);
        assert_eq!(RetryPolicy::of_setting(&Value::Absent), RetryPolicy::default());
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
