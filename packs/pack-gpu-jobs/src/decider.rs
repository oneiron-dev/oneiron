// PORTED FROM crates/oneiron/src/work_order/decider.rs @ fc850abbb26
//! A decider for a slot: a model that may choose among the lawful options the default rule ranked. It is asked
//! only when a slot lists two or more lawful options; an answer that is one of them inside the deadline is the
//! decision, and anything else is the default rule's pick. How often it is asked is bounded by a Setting.
//!
//! Ported from the old `crates/oneiron/src/work_order/decider.rs` and `work_order/decider/setting_keys.rs`: values
//! in, values out. The call of the filler and the read of the clock are the body's.

use std::collections::BTreeMap;

use crate::declaration::defaults;
use crate::forms::{Decision, SlotAnswer, SlotAsk, SlotOption, Wait};
use crate::keys;
use core_pack_api::SettingsInForce;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;

/// The option of the place slot that picks no machine. Old: `PLACE_WAIT`.
pub const PLACE_WAIT: &str = "wait";

/// The reason of a decider's pick where it gave none, or gave one that is not told.
pub(crate) const PICKED: &str = "the decider the owner named picked it";


/// The old `PLACE_WAIT_REASK_MS_MAX`.
const PLACE_WAIT_REASK_MS_MAX: u64 = 3_600_000;

/// The Settings a decider is asked under, read. Old: `SlotPolicy` of `decider/setting_keys.rs`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotPolicy {
    /// The pack that fills `gpu.decide` (`gpu.decide.filled_by`); `None`: the default rule decides every slot.
    pub filled_by: Option<Name>,
    /// `gpu.decide.deadline_ms`.
    pub deadline_ms: u64,
    /// `gpu.decide.place_wait_reask_ms`, at most 3600000.
    pub place_wait_reask_ms: u64,
}

impl SlotPolicy {
    /// The policy in force: the deadline as it is set, and the wait with its old bound
    /// (`PLACE_WAIT_REASK_MS_MAX`): a value above it is read as the bound. A value that does not read is the default.
    pub fn of_settings(settings: &SettingsInForce) -> SlotPolicy {
        let int = |key: &Name, default: i64| u64::try_from(settings.get(key).and_then(Value::as_int).filter(|value| *value >= 0).unwrap_or(default)).unwrap_or(0);
        let filled_by = settings.get(&keys::DECIDE_FILLED_BY).and_then(Value::as_text).filter(|text| !text.is_empty()).and_then(|text| Name::parse(text).ok());
        SlotPolicy {
            filled_by,
            deadline_ms: int(&keys::DECIDE_DEADLINE_MS, defaults::DECIDE_DEADLINE_MS),
            place_wait_reask_ms: int(&keys::DECIDE_PLACE_WAIT_REASK_MS, defaults::DECIDE_PLACE_WAIT_REASK_MS).min(PLACE_WAIT_REASK_MS_MAX),
        }
    }
}

/// True when the place slot may list "wait" for an order that waits by `wait` at `now`. Old: `may_wait`.
pub fn may_wait(wait: Wait, now: Moment) -> bool {
    match wait {
        Wait::No => false,
        Wait::Until(until) => until > now,
        Wait::Open => true,
    }
}

/// The question for a decider about `slot`, from the default rule's decision `rule` and one phrase of facts for
/// each of its options; `None` when the rule lists fewer than two options. The options keep the rule's order; an
/// option with no phrase shows none. Old: `SlotAsk` and its `question`; `decide_slot`'s first test.
pub fn ask_for(slot: Name, rule: &Decision, facts: &[(String, String)], policy: &SlotPolicy) -> Option<SlotAsk> {
    if rule.options.len() < 2 {
        return None;
    }
    let facts: BTreeMap<&str, &str> = facts.iter().map(|(id, phrase)| (id.as_str(), phrase.as_str())).collect();
    let options = rule.options.iter().map(|id| SlotOption { id: id.clone(), facts: facts.get(id.as_str()).map_or_else(String::new, |phrase| (*phrase).to_owned()) }).collect();
    Some(SlotAsk { question: question(&slot).to_owned(), slot, options, default: rule.pick.clone(), deadline_ms: policy.deadline_ms })
}

/// The question a slot puts to its decider. Old: `SlotAsk::question`.
pub fn question(slot: &Name) -> &'static str {
    if slot == &crate::forms::slots::RANK {
        "Which of these waiting orders should start first? Each option is an order's id; its facts say what the default rule knows of it."
    } else if slot == &crate::forms::slots::PLACE {
        "Which machine should this order's next attempt run on, or should it wait for a better one? Each option is a machine's id, or wait; its facts say what the machine offers."
    } else {
        "What should follow this order's ended attempt? The options are the steps its end allows."
    }
}

/// The decision of a slot: the filler's `answer` when its pick is one of `ask`'s options, by `filler` with its
/// reason; else the default rule's `rule` with its options, its pick and its `by` unchanged (an answer outside the
/// options, an abstention, a failure or silence keeps the rule's pick), and a reason that says a decider was asked
/// and how it missed. Old: `DeciderReply`, `SlotDecision::by_decider`, `kept` with its miss.
pub fn decided(ask: &SlotAsk, rule: Decision, answer: Option<&SlotAnswer>, filler: &Name) -> Decision {
    match answer {
        Some(answer) if ask.options.iter().any(|option| option.id == answer.pick) => Decision {
            options: ask.options.iter().map(|option| option.id.clone()).collect(),
            pick: answer.pick.clone(),
            by: filler.clone(),
            why: if answer.why.is_empty() { PICKED.to_owned() } else { answer.why.clone() },
        },
        // The rule's pick stands, and its reason says that a decider was asked and how it missed.
        missed => {
            let how = if missed.is_some() { "picked none of the options" } else { "gave no answer in time" };
            Decision { why: format!("{}; the decider {filler} was asked and {how}", rule.why), ..rule }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::DECIDED_BY_DEFAULT;

    fn rule(options: &[&str]) -> Decision {
        Decision { options: options.iter().map(|option| (*option).to_owned()).collect(), pick: options.first().map_or_else(String::new, |pick| (*pick).to_owned()), by: DECIDED_BY_DEFAULT, why: "the rule".into() }
    }

    fn policy() -> SlotPolicy {
        SlotPolicy { filled_by: Some(Name::new("decider")), deadline_ms: 5_000, place_wait_reask_ms: 60_000 }
    }

    /// The old defaults, the old ceiling of the wait (a value above it is the ceiling), a deadline as it is set
    /// whatever its number, and an empty filler is none.
    #[test]
    fn the_policy_reads_the_old_defaults_and_ceilings() {
        let read = SlotPolicy::of_settings(&SettingsInForce::new());
        assert_eq!(read, SlotPolicy { filled_by: None, deadline_ms: 5_000, place_wait_reask_ms: 60_000 });
        let mut settings = SettingsInForce::new();
        settings.insert(keys::DECIDE_DEADLINE_MS, Value::Int(600_000));
        settings.insert(keys::DECIDE_PLACE_WAIT_REASK_MS, Value::Int(i64::MAX));
        settings.insert(keys::DECIDE_FILLED_BY, Value::Text("decider".into()));
        let read = SlotPolicy::of_settings(&settings);
        let set = SlotPolicy {
            filled_by: Some(Name::new("decider")),
            deadline_ms: 600_000,
            place_wait_reask_ms: 3_600_000,
        };
        assert_eq!(read, set);
    }

    #[test]
    fn an_order_may_wait_while_its_wait_lasts() {
        assert!(!may_wait(Wait::No, Moment(1)));
        assert!(may_wait(Wait::Until(Moment(10)), Moment(9)));
        assert!(!may_wait(Wait::Until(Moment(10)), Moment(10)));
        assert!(may_wait(Wait::Open, Moment(u64::MAX)));
    }

    /// The old `decide_slot`: no ask under two options; the ask keeps the rule's order and its pick.
    #[test]
    fn a_slot_is_asked_only_with_two_options_in_the_rules_order() {
        assert_eq!(ask_for(Name::new("gpu.slot.rank"), &rule(&["a"]), &[], &policy()), None);
        let ask = ask_for(Name::new("gpu.slot.place"), &rule(&["m2", "m1", PLACE_WAIT]), &[("m1".into(), "idle".into())], &policy()).expect("asked");
        assert_eq!(ask.options.iter().map(|option| (option.id.as_str(), option.facts.as_str())).collect::<Vec<_>>(), vec![("m2", ""), ("m1", "idle"), (PLACE_WAIT, "")]);
        assert_eq!((ask.default.as_str(), ask.deadline_ms), ("m2", 5_000));
    }

    /// The old rule I9: only an answer among the options decides; anything else keeps the rule's pick.
    #[test]
    fn only_an_answer_among_the_options_decides() {
        let filler = Name::new("decider");
        let ask = ask_for(Name::new("gpu.slot.place"), &rule(&["m2", "m1"]), &[], &policy()).expect("asked");
        let answer = |pick: &str| SlotAnswer { pick: pick.into(), why: "cheaper".into() };
        let by_filler = decided(&ask, rule(&["m2", "m1"]), Some(&answer("m1")), &filler);
        assert_eq!((by_filler.pick.as_str(), &by_filler.by, by_filler.why.as_str()), ("m1", &filler, "cheaper"));
        let kept = |answer: Option<&SlotAnswer>| {
            let decision = decided(&ask, rule(&["m2", "m1"]), answer, &filler);
            assert_eq!(Decision { why: rule(&["m2", "m1"]).why, ..decision.clone() }, rule(&["m2", "m1"]), "the rule's options, pick and `by` stand");
            decision.why
        };
        assert!(kept(Some(&answer("m9"))).ends_with("was asked and picked none of the options"), "outside the options");
        assert!(kept(None).ends_with("was asked and gave no answer in time"), "silent, failed or abstained");
        assert!(ask.question.starts_with("Which machine"), "the ask carries the slot's question");
    }
}
