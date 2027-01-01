//! Erasure follows lineage across rows. Completion also depends on every machine
//! that may hold a copy. Search must respect project boundaries throughout.

use super::fixture::{
    Letters, Vault, everyone, human, id, new_record, record_at, record_kind, sees, whole,
};
use super::vectors::room;
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_memory::index::Embedder;
use core_memory::words as w;
use core_memory::*;
use core_rows::memory::Query;
use core_rows::store::{Marker, RowKey, View};
use proptest::prelude::*;
use std::collections::BTreeSet;

fn core_cx(at: u64) -> WriteContext {
    let mut cx = human(at);
    cx.writer.class = WriterClass::Core;
    cx
}

fn holders(mask: u8) -> BTreeSet<Id> {
    (0..3)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| id(&format!("holder{i}")))
        .collect()
}

fn marker(v: &Vault, work: &Name) -> Marker {
    let mut due = v.store.markers(work);
    assert_eq!(due.len(), 1, "{work:?}");
    due.pop().unwrap()
}

// A crash before commit must leave enough information to retry the same step.
fn retry(build: impl Fn() -> EraseStep) -> EraseStep {
    let step = build();
    assert_eq!(step, build());
    step
}

fn apply_step(v: &mut Vault, at: u64, step: EraseStep, marker: Marker) {
    if let Needs::StoreImageThrough(seq) = step.needs {
        assert!(v.handle.compact().unwrap().seq >= seq);
    }
    if step.done {
        v.finish_marker(at, step.batch, &marker);
    } else {
        v.apply(&human(at), step.batch);
    }
    assert_eq!(v.store.markers(&marker.work).is_empty(), step.done);
}

fn sweep(v: &mut Vault, root: &RowKey, facts: &HolderFacts) {
    let (_, batch) = erase_begin(&v.view(), &human(100), root).unwrap();
    v.apply(&human(100), batch);

    let purge = marker(v, &w::WORK_ERASE_PURGE);
    let step = retry(|| purge_step(&v.view(), &core_cx(101), &purge).unwrap());
    assert!(step.done);
    assert_eq!(step.needs, Needs::Nothing);
    apply_step(v, 101, step, purge);

    let carry = marker(v, &w::WORK_ERASE_CARRY);
    let early = carry_step(&v.view(), &core_cx(102), &carry, facts).unwrap();
    assert_eq!(early.needs, Needs::Sweep);

    let sweep = marker(v, &w::WORK_ERASE_SWEEP);
    let step = retry(|| sweep_step(&v.view(), &core_cx(103), &sweep).unwrap());
    assert!(matches!(step.needs, Needs::StoreImageThrough(_)));
    apply_step(v, 103, step, sweep);
}

proptest! {
    #[test]
    fn erase_reach_is_transitive_closure_and_keys_stay_closed(
        sources in prop::collection::vec(prop::collection::vec(0usize..8, 0..=3), 1..=8),
        pick in any::<u8>(),
    ) {
        let mut v = Vault::new();
        let chosen = usize::from(pick) % sources.len();
        let mut keys: Vec<RowKey> = vec![];
        let mut expected = BTreeSet::new();
        let mut original = None;
        // Edges refer only to earlier writes, so a single forward pass decides
        // reachability without inspecting the store's lineage graph.
        for (i, mut parents) in sources.into_iter().enumerate() {
            parents.sort_unstable();
            parents.dedup();
            let from: Vec<_> = parents
                .into_iter()
                .filter_map(|p| keys.get(p).cloned())
                .collect();
            let reached = i == chosen || from.iter().any(|k| expected.contains(k));
            let request = new_record(
                whole(),
                &format!("memo{i} harbour"),
                from,
                &format!("prop-{i}"),
            );
            if i == chosen {
                original = Some(request.clone());
            }
            let key = v.put(&human(10 + 10 * i as u64), request);
            if reached {
                expected.insert(key.clone());
            }
            keys.push(key);
        }
        let root = &keys[chosen];
        let named = erase_statement(&v.view(), root).keys();
        prop_assert_eq!(named.len(), expected.len());
        prop_assert_eq!(&named.into_iter().collect::<BTreeSet<_>>(), &expected);
        let (_, taken) = erase_taken(&v.view(), &human(900), root).unwrap();
        v.apply(&human(900), taken);
        let view = v.view();
        for key in &keys {
            if !expected.contains(key) {
                prop_assert!(view.get(key).is_some());
                continue;
            }
            prop_assert!(view.get(key).is_none());
            prop_assert!(
                matches!(mark_of(&view, key), Some(Mark::Erased { .. })),
                "missing erase mark for {:?}",
                key
            );
            for way in [WayIn::Arrival, WayIn::RestoreFromBackup] {
                prop_assert!(admit_way_in(&view, key, way).is_err());
            }
        }
        let again = put_record(&view, &record_kind(), &human(950), original.unwrap());
        prop_assert!(again.is_err());
        prop_assert!(view.get(root).is_none());
    }

    #[test]
    fn erase_steps_never_complete_without_every_holder(
        chain_len in 0..=3usize,
        held_mask in 0..8u8,
        confirmed_mask in 0..8u8,
        removed_mask in 0..8u8,
    ) {
        let mut v = Vault::new();
        let mut chain = Vec::new();
        for depth in 0..=chain_len {
            let source = chain.last().cloned().into_iter().collect();
            let cx = human(10 + depth as u64 * 10);
            let text = format!("chain{depth} harbour");
            chain.push(record_at(&mut v, &cx, whole(), &text, source, &format!("steps-{depth}")));
        }
        let root = &chain[0];
        let facts = HolderFacts {
            held_by: holders(held_mask),
            confirmed: holders(confirmed_mask),
            removed: holders(removed_mask),
        };
        sweep(&mut v, root, &facts);
        let mut progress = erase_progress(&v.view(), root).unwrap();
        prop_assert_eq!(progress.stage, PresenceState::ErasedCompleteOnMachine);
        prop_assert!(progress.swept_here);
        for _ in 0..16 {
            let carry = marker(&v, &w::WORK_ERASE_CARRY);
            let step = retry(|| carry_step(&v.view(), &core_cx(104), &carry, &facts).unwrap());
            if step.needs != Needs::Nothing {
                if facts.held_by.is_empty() {
                    prop_assert_eq!(step.needs, Needs::Confirmations);
                }
                break;
            }
            let done = step.done;
            let folded = progress.confirmed.len();
            apply_step(&mut v, 104, step, carry);
            progress = erase_progress(&v.view(), root).unwrap();
            prop_assert!(progress.confirmed.len() <= folded + 1);
            if done {
                prop_assert!(progress.complete);
                break;
            }
        }
        let complete = held_mask != 0 && held_mask & !(confirmed_mask | removed_mask) == 0;
        prop_assert_eq!(progress.complete, complete);
        prop_assert_eq!(v.store.markers(&w::WORK_ERASE_CARRY).is_empty(), complete);
        match progress.stage {
            PresenceState::ErasedCompleteInVault => {
                prop_assert!(facts.held_by.is_subset(&progress.confirmed));
            }
            PresenceState::ErasedClosedWithRemovedMachine => {
                prop_assert!(progress.never_confirmed.is_subset(&facts.removed));
                prop_assert!(
                    facts
                        .held_by
                        .difference(&progress.confirmed)
                        .all(|id| progress.never_confirmed.contains(id))
                );
            }
            _ => prop_assert!(!progress.complete),
        }
    }

    #[test]
    fn scoped_search_never_returns_other_place_or_erased_rows(
        n_a in 1..=4usize,
        n_b in 0..=4usize,
    ) {
        let mut v = Vault::new();
        let a = room("pa");
        let b = room("pb");
        let groups = [
            (a, &["quartz", "cobalt", "saffron", "juniper"][..n_a]),
            (b, &["walnut", "copper", "violet", "pebble"][..n_b]),
        ];
        let mut rows = Vec::new();
        for (place, terms) in groups {
            for &term in terms {
                let cx = human(10 + rows.len() as u64 * 10);
                let text = format!("{term} harbour");
                let origin = format!("record-{}", rows.len());
                let key = record_at(&mut v, &cx, place, &text, vec![], &origin);
                rows.push((place, term, key));
            }
        }
        prop_assert_eq!(v.drain_vectors(500, &Letters), (n_a + n_b, 0));
        let query = Query {
            vector: Letters.embed("quartz harbour"),
            limit: 8,
            ..Query::default()
        };
        let check = |v: &Vault, erased: Option<&RowKey>| {
            for (scope, project) in [(everyone(), None), (sees(&[a]), Some(a)), (sees(&[b]), Some(b))] {
                let mut visible = BTreeSet::new();
                for (at, term, key) in &rows {
                    let live = Some(key) != erased && project.is_none_or(|p| p == *at);
                    let hits = v.word_rows(&scope, term, None, 8);
                    assert!(hits.iter().eq(live.then_some(key)), "{term} in {project:?}");
                    if live {
                        visible.insert(key.clone());
                    }
                }
                let hits = plain_search(&v.view(), &scope, &query);
                assert_eq!(hits.len(), visible.len());
                let keys: BTreeSet<_> = hits.into_iter().map(|h| h.hit.row).collect();
                assert_eq!(keys, visible);
            }
        };
        check(&v, None);
        let (_, taken) = erase_taken(&v.view(), &human(900), &rows[0].2).unwrap();
        v.apply(&human(900), taken);
        v.drain_vectors(950, &Letters);
        check(&v, Some(&rows[0].2));
    }
}
