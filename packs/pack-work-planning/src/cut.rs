// PORTED FROM crates/oneiron/src/wave_orchestration.rs @ fc850abbb26
//! The checks of a cut and the order its tasks are made in: the old wave's rules (`crates/oneiron/src/
//! wave_orchestration.rs`: `validate`, `check_blocker_references`, `topological_order`), kept in their order. A
//! cut has no cap on its width: the two ceilings here keep the process alive and are no policy.

use crate::ceilings;
use std::collections::{BTreeMap, BTreeSet};

/// Why a cut is refused. Nothing is written for a refused cut.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CutRefusal {
    /// The cut has no task.
    Empty,
    /// More tasks, or more waited-on keys of one task, than the ceiling named.
    OverCeiling { what: &'static str, ceiling: usize },
    /// A key is blank or longer than `ceilings::KEY_BYTES`; the task's place in the cut.
    BadKey(usize),
    /// Two tasks have this key.
    KeyTwice(String),
    /// The task waits on itself.
    WaitsOnItself(String),
    /// The task `of` waits on a key no task of the cut has.
    UnknownKey { of: String, waits_on: String },
    /// The task `of` names one key twice in what it waits on.
    KeyRepeated { of: String, waits_on: String },
    /// The tasks wait on each other in a ring; one key of the ring.
    Ring(String),
}

/// The order the tasks of a cut are made in, as the old wave ordered them: a task after every task it waits on,
/// and of the tasks that are ready the one whose key sorts first. Answers each task's place in the input. The
/// same tasks give the same order whatever the order of the input.
///
/// The checks, in the old order: a task list that is not empty; keys that are not blank and name one task each
/// (in the order of the input); then, task by task in the order of the keys and blocker by blocker as written:
/// no task waits on itself, on a key no task has, or on one key twice; then no ring.
pub fn order_of_a_cut(specs: &[(&str, &[String])]) -> Result<Vec<usize>, CutRefusal> {
    if specs.is_empty() {
        return Err(CutRefusal::Empty);
    }
    if specs.len() > ceilings::SPECS {
        return Err(CutRefusal::OverCeiling { what: "the tasks of one cut", ceiling: ceilings::SPECS });
    }
    let mut place_of: BTreeMap<&str, usize> = BTreeMap::new();
    for (place, (key, waits_on)) in specs.iter().enumerate() {
        if key.trim().is_empty() || key.len() > ceilings::KEY_BYTES {
            return Err(CutRefusal::BadKey(place));
        }
        if waits_on.len() > ceilings::WAITS_ON {
            return Err(CutRefusal::OverCeiling { what: "the keys one task waits on", ceiling: ceilings::WAITS_ON });
        }
        if place_of.insert(key, place).is_some() {
            return Err(CutRefusal::KeyTwice((*key).to_owned()));
        }
    }
    for (key, place) in &place_of {
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for waited in specs[*place].1 {
            if waited == key {
                return Err(CutRefusal::WaitsOnItself((*key).to_owned()));
            }
            if !place_of.contains_key(waited.as_str()) {
                return Err(CutRefusal::UnknownKey { of: (*key).to_owned(), waits_on: waited.clone() });
            }
            if !seen.insert(waited.as_str()) {
                return Err(CutRefusal::KeyRepeated { of: (*key).to_owned(), waits_on: waited.clone() });
            }
        }
    }
    // Kahn's order with the frontier in the order of the keys.
    let mut lacks: BTreeMap<&str, usize> = specs.iter().map(|(key, waits_on)| (*key, waits_on.len())).collect();
    let mut waited_by: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (key, waits_on) in specs {
        for waited in waits_on.iter() {
            waited_by.entry(waited.as_str()).or_default().push(key);
        }
    }
    let mut frontier: BTreeSet<&str> = lacks.iter().filter(|(_, count)| **count == 0).map(|(key, _)| *key).collect();
    let mut order: Vec<usize> = Vec::with_capacity(specs.len());
    while let Some(key) = frontier.pop_first() {
        lacks.remove(key);
        order.push(place_of[key]);
        for waiter in waited_by.get(key).into_iter().flatten() {
            if let Some(count) = lacks.get_mut(waiter) {
                *count -= 1;
                if *count == 0 {
                    frontier.insert(waiter);
                }
            }
        }
    }
    match lacks.keys().next() {
        Some(in_a_ring) => Err(CutRefusal::Ring((*in_a_ring).to_owned())),
        None => Ok(order),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn order(specs: &[(&str, &[&str])]) -> Result<Vec<usize>, CutRefusal> {
        let owned: Vec<(&str, Vec<String>)> = specs.iter().map(|(key, waits)| (*key, waits.iter().map(|w| (*w).to_owned()).collect())).collect();
        let borrowed: Vec<(&str, &[String])> = owned.iter().map(|(key, waits)| (*key, waits.as_slice())).collect();
        order_of_a_cut(&borrowed)
    }

    #[test]
    fn a_task_is_made_after_what_it_waits_on_and_of_the_ready_tasks_the_key_that_sorts_first() {
        assert_eq!(order(&[("ship", &["test", "docs"]), ("test", &["build"]), ("build", &[]), ("docs", &[]), ("announce", &["ship"])]), Ok(vec![2, 3, 1, 0, 4]));
        // The order hangs on the keys, not on the order of the input.
        assert_eq!((order(&[("b", &[]), ("a", &[]), ("c", &["b"])]), order(&[("c", &["b"]), ("a", &[]), ("b", &[])])), (Ok(vec![1, 0, 2]), Ok(vec![1, 2, 0])));
    }

    #[test]
    fn a_ring_a_missing_key_a_key_twice_and_a_blank_key_are_each_refused() {
        assert_eq!(order(&[("a", &["b"]), ("b", &["c"]), ("c", &["a"]), ("d", &[])]), Err(CutRefusal::Ring("a".into())));
        assert_eq!(order(&[("a", &["a"])]), Err(CutRefusal::WaitsOnItself("a".into())));
        assert_eq!(order(&[("a", &["z"])]), Err(CutRefusal::UnknownKey { of: "a".into(), waits_on: "z".into() }));
        assert_eq!(order(&[("a", &[]), ("b", &["a", "a"])]), Err(CutRefusal::KeyRepeated { of: "b".into(), waits_on: "a".into() }), "the old wave refuses a blocker named twice");
        // The old order of the checks: task by task in the order of the keys, and for one blocker itself, unknown, repeated.
        assert_eq!(order(&[("b", &["zz"]), ("a", &["a"])]), Err(CutRefusal::WaitsOnItself("a".into())));
        assert_eq!(order(&[("a", &["zz", "a"])]), Err(CutRefusal::UnknownKey { of: "a".into(), waits_on: "zz".into() }));
        assert_eq!(order(&[("a", &[]), ("a", &[])]), Err(CutRefusal::KeyTwice("a".into())));
        assert_eq!(order(&[("a", &[]), (" ", &[])]), Err(CutRefusal::BadKey(1)));
        assert_eq!(order(&[]), Err(CutRefusal::Empty));
    }

    proptest! {
        /// A cut whose every task waits only on tasks before it in the input is never refused, and its order puts
        /// every task after each task it waits on.
        #[test]
        fn a_cut_with_no_ring_orders_every_task_after_what_it_waits_on(edges in proptest::collection::vec(proptest::collection::vec(0usize..12, 0..5), 1..12)) {
            let keys: Vec<String> = (0..edges.len()).map(|i| format!("k{i}")).collect();
            let waits: Vec<Vec<String>> = edges.iter().enumerate().map(|(i, on)| on.iter().filter(|j| **j < i).collect::<BTreeSet<_>>().into_iter().map(|j| keys[*j].clone()).collect()).collect();
            let specs: Vec<(&str, &[String])> = keys.iter().zip(&waits).map(|(k, w)| (k.as_str(), w.as_slice())).collect();
            let order = order_of_a_cut(&specs).expect("no ring");
            prop_assert_eq!(order.len(), specs.len());
            let at: BTreeMap<usize, usize> = order.iter().enumerate().map(|(position, place)| (*place, position)).collect();
            for (place, on) in waits.iter().enumerate() {
                for waited in on {
                    let waited_place = keys.iter().position(|k| k == waited).expect("a key of the cut");
                    prop_assert!(at[&waited_place] < at[&place]);
                }
            }
        }

        /// One edge back from an earlier task to a later one that already waits on it (through a chain) is a ring.
        #[test]
        fn a_chain_closed_into_a_ring_is_refused(len in 2usize..10) {
            let keys: Vec<String> = (0..len).map(|i| format!("k{i}")).collect();
            let waits: Vec<Vec<String>> = (0..len).map(|i| vec![keys[(i + len - 1) % len].clone()]).collect();
            let specs: Vec<(&str, &[String])> = keys.iter().zip(&waits).map(|(k, w)| (k.as_str(), w.as_slice())).collect();
            prop_assert!(matches!(order_of_a_cut(&specs), Err(CutRefusal::Ring(_))));
        }
    }
}
