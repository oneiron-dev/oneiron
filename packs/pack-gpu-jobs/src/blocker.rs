// PORTED FROM crates/oneiron/src/work_order/blocker.rs @ fc850abbb26
//! The ONE list of reasons: the placing side's fit, the serving side's refusal of a launch and the reads say why
//! work cannot run in the same words (`crate::words`), each with how it clears.
//!
//! Ported from the old `crates/oneiron/src/work_order/blocker.rs`: values in, values out.
use crate::forms::Blocker;
use crate::{keys, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;

/// How a reason clears. Old: `Clearing`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clearing {
    /// The Owner or the one who placed the order acts.
    Authority,
    /// The next period, or the Owner.
    Money,
    /// The Owner, the machine, or time.
    Standing,
    /// Never by waiting.
    Capability,
    /// By waiting: every running attempt has a cutoff.
    Capacity,
    /// Another order or a time.
    Condition,
    /// A person reads it; it says nothing about the order's fit.
    Fault,
}

/// How the reason `word` clears; a word that is no reason is a `Fault`. Old: `Blocker::clearing`.
pub fn clearing(word: &Name) -> Clearing {
    use words::*;
    let among = |list: &[Name]| list.contains(word);
    if among(&[NO_SUCH_WORKLOAD, WORKLOAD_WITHDRAWN, REQUEST_ABOVE_WORKLOAD, NEEDS_PLACE_OPEN, NO_ACCOUNT]) {
        Clearing::Authority
    } else if among(&[QUOTE_SHORT]) {
        Clearing::Money
    } else if among(&[
        MACHINE_NOT_READY,
        MACHINE_DRAINING,
        EXECUTION_OFF,
        NETWORK_CLOSED,
        RESUMABLE_ONLY,
        WARM_INPUT_ABSENT,
        PRESSURE_HIGH,
        FREE_MEMORY_LOW,
        PRESSURE_UNKNOWN,
        FREE_MEMORY_UNKNOWN,
        DISK_UNKNOWN,
    ]) {
        Clearing::Standing
    } else if among(&[NO_MACHINE, NOT_THIS_MACHINE, NO_SCOPE, BOUND_MISSING, NO_TOOL, NO_DEVICE, ABOVE_CEILING]) {
        Clearing::Capability
    } else if among(&[DEVICE_BUSY, MEMORY_BUSY, THREADS_BUSY, DISK_SHORT, KEEP_FREE]) {
        Clearing::Capacity
    } else if among(&[AFTER_ORDER, CAP_FULL, RETRY_NOT_BEFORE, ATTEMPT_OPEN, ATTEMPT_UNCONFIRMED]) {
        Clearing::Condition
    } else {
        Clearing::Fault
    }
}

/// A reason with nothing but its word and the machine it is about.
pub fn because(word: Name, machine: Option<Id>) -> Blocker {
    let key = key_of(&word);
    Blocker { word, machine, key, clears_at: None }
}

/// The Setting key that would let the order through, when the reason is a Setting's (`gpu.execution_off` names
/// `gpu.machine.execution`): a check that refuses names the key.
pub fn key_of(word: &Name) -> Option<Name> {
    use words::*;
    let pairs = [
        (EXECUTION_OFF, keys::MACHINE_EXECUTION),
        (NETWORK_CLOSED, keys::MACHINE_NETWORK),
        (RESUMABLE_ONLY, keys::MACHINE_ACCEPTS),
        (KEEP_FREE, keys::MACHINE_KEEP_FREE),
        (CAP_FULL, keys::CAPS),
        (RETRY_NOT_BEFORE, keys::RETRY),
        (ATTEMPT_UNCONFIRMED, keys::WRITE_OFF_WAIT_MS),
        (WRITE_OFF_TOO_EARLY, keys::WRITE_OFF_WAIT_MS),
        (NO_ACCOUNT, keys::RENT_ACCOUNTS),
        (OUTPUTS_NOT_HELD, keys::RENT_KEEP_OUTPUT_MS),
        (PRESSURE_HIGH, keys::MACHINE_PRESSURE_HIGH_PERMILLE),
        (FREE_MEMORY_LOW, keys::MACHINE_FREE_FLOOR_PERMILLE),
        (PRESSURE_UNKNOWN, keys::MACHINE_PRESSURE_HIGH_PERMILLE),
        (FREE_MEMORY_UNKNOWN, keys::MACHINE_FREE_FLOOR_PERMILLE),
    ];
    pairs.into_iter().find(|(reason, _)| reason == word).map(|(_, key)| key)
}

/// The earliest moment one of the reasons could clear; `None` when none says. Old: the queue view's earliest.
pub fn earliest(blocked: &[Blocker]) -> Option<Moment> {
    blocked.iter().filter_map(|reason| reason.clears_at).min()
}

/// True when every machine is blocked by a reason that never clears by waiting: such an order is refused at once.
/// `per_machine` holds one list of reasons for each allowed machine; an empty slice (no machine at all) is true.
/// Old: the capability rule of `work_order/blocker.rs` ("An order every allowed machine blocks this way is refused
/// at once").
pub fn never_by_waiting(per_machine: &[Vec<Blocker>]) -> bool {
    per_machine.iter().all(|blocked| blocked.iter().any(|reason| clearing(&reason.word) == Clearing::Capability))
}

/// The word of this list for a refusal word a scope's filler answered; an unknown word stays itself only when it
/// is a word of this pack, else `gpu.no_scope`. Old: `Blocker::of_node_reason`.
pub fn of_scope_refusal(word: &Name) -> Name {
    if words::ALL.contains(word) {
        return word.clone();
    }
    // The old node's codes of a machine's standing keep their clearing: they clear by the Owner or time, never
    // count as "cannot".
    let code = word
        .as_str()
        .split_once(':')
        .map_or(word.as_str(), |(code, _)| code)
        .trim();
    let legacy = [
        ("not_enabled", words::EXECUTION_OFF),
        ("paused", words::EXECUTION_OFF),
        ("drained", words::MACHINE_DRAINING),
        ("devices_unreadable", words::MACHINE_NOT_READY),
        ("pressure_high", words::PRESSURE_HIGH),
        ("free_memory_low", words::FREE_MEMORY_LOW),
        ("pressure_unknown", words::PRESSURE_UNKNOWN),
        ("free_memory_unknown", words::FREE_MEMORY_UNKNOWN),
    ];
    legacy
        .into_iter()
        .find(|(name, _)| *name == code)
        .map_or(words::NO_SCOPE, |(_, mapped)| mapped)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every word of the list clears one way, and only a capability word never clears by waiting.
    #[test]
    fn every_reason_clears_one_way_and_only_capability_never_by_waiting() {
        assert_eq!(clearing(&words::NO_DEVICE), Clearing::Capability);
        assert_eq!(clearing(&words::DEVICE_BUSY), Clearing::Capacity);
        assert_eq!(clearing(&words::EXECUTION_OFF), Clearing::Standing);
        assert_eq!(clearing(&words::RETRY_NOT_BEFORE), Clearing::Condition);
        assert_eq!(clearing(&words::PORT_ANSWER_UNREADABLE), Clearing::Fault);
        let busy = vec![because(words::DEVICE_BUSY, None)];
        let cannot = vec![because(words::NO_DEVICE, None)];
        assert!(never_by_waiting(&[]));
        assert!(never_by_waiting(&[cannot.clone(), vec![because(words::ABOVE_CEILING, None), busy[0].clone()]]));
        assert!(!never_by_waiting(&[cannot, busy]));
        assert!(!never_by_waiting(&[Vec::new()]), "a machine that fits is no capability reason");
    }

    /// A check that refuses names the Setting that would let the order through.
    #[test]
    fn a_reason_of_a_setting_names_its_key() {
        assert_eq!(because(words::EXECUTION_OFF, None).key, Some(keys::MACHINE_EXECUTION));
        assert_eq!(because(words::NO_DEVICE, None).key, None);
    }

    /// The earliest moment is the least that any reason says; none says, none is known.
    #[test]
    fn the_earliest_moment_is_the_least_any_reason_says() {
        let at = |ms| Blocker { clears_at: Some(Moment(ms)), ..because(words::MEMORY_BUSY, None) };
        assert_eq!(earliest(&[at(9), because(words::NO_TOOL, None), at(4)]), Some(Moment(4)));
        assert_eq!(earliest(&[because(words::NO_TOOL, None)]), None);
    }

    /// A word of this pack stays itself; an old standing code keeps its clearing; anything else cannot run there.
    #[test]
    fn a_refusal_of_a_scope_reads_as_a_word_of_this_list() {
        assert_eq!(of_scope_refusal(&words::DEVICE_BUSY), words::DEVICE_BUSY);
        assert_eq!(of_scope_refusal(&Name::new("other.word")), words::NO_SCOPE);
        for (code, expected) in [
            ("pressure_high", words::PRESSURE_HIGH),
            ("free_memory_low", words::FREE_MEMORY_LOW),
            ("pressure_unknown", words::PRESSURE_UNKNOWN),
            ("free_memory_unknown", words::FREE_MEMORY_UNKNOWN),
        ] {
            assert_eq!(of_scope_refusal(&expected), expected);
            assert_eq!(of_scope_refusal(&Name::new(code)), expected);
        }
    }

    #[test]
    fn admission_words_are_standing_and_name_their_threshold_keys() {
        for (word, key) in [
            (words::PRESSURE_HIGH, keys::MACHINE_PRESSURE_HIGH_PERMILLE),
            (words::FREE_MEMORY_LOW, keys::MACHINE_FREE_FLOOR_PERMILLE),
            (words::PRESSURE_UNKNOWN, keys::MACHINE_PRESSURE_HIGH_PERMILLE),
            (words::FREE_MEMORY_UNKNOWN, keys::MACHINE_FREE_FLOOR_PERMILLE),
        ] {
            assert_eq!(clearing(&word), Clearing::Standing);
            assert_eq!(key_of(&word), Some(key));
            assert!(!never_by_waiting(&[vec![because(word, None)]]));
        }
    }
}
