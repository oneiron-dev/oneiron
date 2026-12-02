//! The checks of a cut: every key once, every waited-on key a key of the cut, no ring; and the order its tasks are
//! made in. The cases are the old wave's (`crates/oneiron/src/wave_orchestration.rs`: a wave's nodes are named
//! once, an edge names two nodes of the wave, and a wave with a ring is refused before anything is admitted) and
//! the batched admission's (`task_verb/fanout_batch.rs`: children are admitted in the order of the input).

use crate::ceilings;
use std::collections::BTreeMap;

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
    /// The task `of` waits on a key no task of the cut has.
    UnknownKey { of: String, waits_on: String },
    /// The tasks wait on each other in a ring; one key of the ring.
    Ring(String),
}

/// The order the tasks of a cut are made in: a task after every task it waits on, and among tasks that are ready
/// together the order of the input. Answers each task's place in the input. The same cut gives the same order.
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
    // How many of its waited-on tasks each task still lacks, and who waits on whom (a key named twice counts once).
    let mut lacks = vec![0usize; specs.len()];
    let mut waited_by: Vec<Vec<usize>> = vec![Vec::new(); specs.len()];
    for (place, (key, waits_on)) in specs.iter().enumerate() {
        let mut named: Vec<usize> = Vec::with_capacity(waits_on.len());
        for waited in waits_on.iter() {
            let on = *place_of.get(waited.as_str()).ok_or_else(|| CutRefusal::UnknownKey { of: (*key).to_owned(), waits_on: waited.clone() })?;
            named.push(on);
        }
        named.sort_unstable();
        named.dedup();
        lacks[place] = named.len();
        for on in named {
            waited_by[on].push(place);
        }
    }
    // Rounds over the input's order: each round makes every task that lacks nothing. One pass over the edges.
    let mut order: Vec<usize> = Vec::with_capacity(specs.len());
    let mut ready: Vec<usize> = (0..specs.len()).filter(|place| lacks[*place] == 0).collect();
    while !ready.is_empty() {
        let mut next: Vec<usize> = Vec::new();
        for place in ready {
            order.push(place);
            for waiter in &waited_by[place] {
                lacks[*waiter] -= 1;
                if lacks[*waiter] == 0 {
                    next.push(*waiter);
                }
            }
        }
        next.sort_unstable();
        ready = next;
    }
    match (0..specs.len()).find(|place| lacks[*place] > 0) {
        Some(in_a_ring) => Err(CutRefusal::Ring(specs[in_a_ring].0.to_owned())),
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
    fn a_task_is_made_after_what_it_waits_on_and_ready_tasks_keep_the_inputs_order() {
        assert_eq!(order(&[("ship", &["test", "docs"]), ("test", &["build"]), ("build", &[]), ("docs", &[]), ("announce", &["ship"])]), Ok(vec![2, 3, 1, 0, 4]));
    }

    #[test]
    fn a_ring_a_missing_key_a_key_twice_and_a_blank_key_are_each_refused() {
        assert_eq!(order(&[("a", &["b"]), ("b", &["c"]), ("c", &["a"]), ("d", &[])]), Err(CutRefusal::Ring("a".into())));
        assert_eq!(order(&[("a", &["a"])]), Err(CutRefusal::Ring("a".into())), "a task that waits on itself is a ring of one");
        assert_eq!(order(&[("a", &["z"])]), Err(CutRefusal::UnknownKey { of: "a".into(), waits_on: "z".into() }));
        assert_eq!(order(&[("a", &[]), ("a", &[])]), Err(CutRefusal::KeyTwice("a".into())));
        assert_eq!(order(&[("a", &[]), (" ", &[])]), Err(CutRefusal::BadKey(1)));
        assert_eq!(order(&[]), Err(CutRefusal::Empty));
    }

    proptest! {
        /// A cut whose every task waits only on tasks before it in the input is never refused, and its order puts
        /// every task after each task it waits on; a key named twice in one wait list counts once.
        #[test]
        fn a_cut_with_no_ring_orders_every_task_after_what_it_waits_on(edges in proptest::collection::vec(proptest::collection::vec(0usize..12, 0..5), 1..12)) {
            let keys: Vec<String> = (0..edges.len()).map(|i| format!("k{i}")).collect();
            let waits: Vec<Vec<String>> = edges.iter().enumerate().map(|(i, on)| on.iter().filter(|j| **j < i).map(|j| keys[*j].clone()).collect()).collect();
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
