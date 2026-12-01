//! The after slot's default rule: what follows an attempt's end. A retry is a new attempt of the same order under
//! a new key; the old key is never sent again. The end cause cuts the options, and the counts and the waits come
//! from the Setting `gpu.retry`. A wait stands as the reason `gpu.retry_not_before`, like any waiting order.
//!
//! Ported from the old `crates/oneiron/src/work_order/after.rs` and `work_order/setting_keys.rs`: values in,
//! values out.
#![allow(unused_variables)]

use crate::forms::{Decision, End, OrderRow, WorkloadPin};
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
        todo!("port work_order/after.rs: RetryPolicy, with the bound of work_order/setting_keys.rs")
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
    todo!("port work_order/after.rs: after_rule")
}
