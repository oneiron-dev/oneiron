//! A decider for a slot: a model that may choose among the lawful options the default rule ranked. It is asked
//! only when a slot lists two or more lawful options; an answer that is one of them inside the deadline is the
//! decision, and anything else is the default rule's pick. How often it is asked is bounded by a Setting.
//!
//! Ported from the old `crates/oneiron/src/work_order/decider.rs` and `work_order/decider/setting_keys.rs`: values
//! in, values out. The call of the filler and the read of the clock are the body's.
#![allow(unused_variables)]

use crate::forms::{Decision, SlotAnswer, SlotAsk, Wait};
use core_pack_api::SettingsInForce;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;

/// The option of the place slot that picks no machine. Old: `PLACE_WAIT`.
pub const PLACE_WAIT: &str = "wait";

/// The Settings a decider is asked under, read. Old: `SlotPolicy` of `decider/setting_keys.rs`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotPolicy {
    /// The pack that fills `gpu.decide` (`gpu.decide.filled_by`); `None`: the default rule decides every slot.
    pub filled_by: Option<Name>,
    /// `gpu.decide.deadline_ms`, at most 60000.
    pub deadline_ms: u64,
    pub asks_per_hour: u32,
    /// `gpu.decide.place_wait_reask_ms`, at most 3600000.
    pub place_wait_reask_ms: u64,
}

impl SlotPolicy {
    /// The policy in force, with the old bounds (`SLOT_DEADLINE_MS_MAX`, `PLACE_WAIT_REASK_MS_MAX`): a value
    /// above a bound is read as the bound, a value that does not read as the default.
    pub fn of_settings(settings: &SettingsInForce) -> SlotPolicy {
        todo!("port work_order/decider/setting_keys.rs: slot_policy_in_txn")
    }
}

/// The asks of one hour. Old: `SlotAskWindow`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct AskWindow {
    pub hour_started: Moment,
    pub asked: u32,
}

impl AskWindow {
    /// The window after one more ask at `now`, or `None` when the hour's asks are spent. Old: `SlotAskWindow::admit`.
    pub fn admit(self, now: Moment, policy: &SlotPolicy) -> Option<AskWindow> {
        todo!("port work_order/decider.rs: SlotAskWindow::admit")
    }
}

/// True when the place slot may list "wait" for an order that waits by `wait` at `now`. Old: `may_wait`.
pub fn may_wait(wait: Wait, now: Moment) -> bool {
    todo!("port work_order/decider.rs: may_wait")
}

/// The question for a decider about `slot`, from the default rule's decision `rule` and one phrase of facts for
/// each of its options; `None` when the rule lists fewer than two options. Old: `SlotAsk` and its `question`.
pub fn ask_for(slot: Name, rule: &Decision, facts: &[(String, String)], policy: &SlotPolicy) -> Option<SlotAsk> {
    todo!("port work_order/decider.rs: SlotAsk")
}

/// The decision of a slot: the filler's `answer` when its pick is one of `ask`'s options, by `filler` with its
/// reason; else the default rule's `rule`, unchanged. Old: `DeciderReply`, `SlotAskWindow::by_decider`, `kept`.
pub fn decided(ask: &SlotAsk, rule: Decision, answer: Option<&SlotAnswer>, filler: &Name) -> Decision {
    todo!("port work_order/decider.rs: the reply's reading")
}
