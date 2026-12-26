//! Domain 5 ready-to-drop proptest packet: core-memory erase closure, tombstone
//! persistence, multi-step erase completion, and place-scoped word/vector recall.
//!
//! Drop-in target: `core/core-memory/tests/memory/partition_erase.rs`, declared as
//! one new module in `core/core-memory/tests/memory/main.rs`. No other file changes.
//! Properties assert current behaviour only; see `review/memory-packet.md` in the
//! audit work folder for the integration notes and API references.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_memory::index::{self, Embedder, VectorFill};
use core_memory::shapes::KIND_RECORD;
use core_memory::words as w;
use core_memory::*;
use core_rows::memory::Query;
use core_rows::scope::{Axis, Moment, Place, Window};
use core_rows::store::{Batch, Change, KindDecl, Marker, Op, RowKey, Stamp, View};
use core_scope::{ScopeValue, Sight};
use core_store::{Snapshot, Store, WriteHandle};
use proptest::prelude::*;
use std::collections::BTreeSet;

const P: Purpose = Purpose::new("test.memory.partition_erase");

fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}

fn whole() -> Place {
    Place::whole_world(id("world"))
}

fn place_project(name: &str) -> Place {
    Place {
        project: Axis::One(id(name)),
        ..whole()
    }
}

fn human(at: u64) -> WriteContext {
    WriteContext {
        writer: Writer {
            id: id("writer-a"),
            class: WriterClass::Human,
        },
        at: Moment(at),
    }
}

fn core_cx(at: u64) -> WriteContext {
    WriteContext {
        writer: Writer {
            id: id("writer-a"),
            class: WriterClass::Core,
        },
        at: Moment(at),
    }
}

fn kind(name: Name) -> KindDecl {
    kinds()
        .into_iter()
        .find(|k| k.name == name)
        .expect("a kind of Memory")
}

fn new_record(place: Place, text: &str, origin: &str, from: Vec<RowKey>) -> NewRecord {
    NewRecord {
        place,
        text: text.into(),
        fields: Default::default(),
        source: Source::Observed,
        level: 0,
        written_from: from,
        origin: origin.as_bytes().to_vec(),
        occurred: None,
    }
}

fn reader_at(place: Place) -> ScopeValue {
    ScopeValue {
        reader: id("reader"),
        at: Moment(100_000),
        sights: vec![Sight {
            place,
            window: Window::ALWAYS,
            floor: 9,
        }],
    }
}

fn embed_of(text: &str) -> Vec<f32> {
    vec![text.len() as f32, 1.0, text.split(' ').count() as f32]
}

struct EmbedAll;

impl Embedder for EmbedAll {
    fn embed(&self, text: &str) -> Option<Vec<f32>> {
        Some(embed_of(text))
    }
}

struct Vault {
    store: Store,
    handle: WriteHandle,
}

impl Vault {
    fn new() -> Vault {
        let (store, handle) = Store::open_in_memory();
        Vault { store, handle }
    }

    fn view(&self) -> Snapshot {
        self.store.snapshot()
    }

    fn stamp(at: u64) -> Stamp {
        Stamp {
            who: id("writer-a"),
            when: Moment(at),
            basis: id("act"),
            machine: id("machine"),
        }
    }

    fn apply_change(&mut self, change: Change) {
        self.handle.apply(change).expect("the change applies");
    }

    fn apply(&mut self, at: u64, batch: Batch) {
        self.apply_change(Change::from_batch(batch, &Self::stamp(at)));
    }

    fn record(
        &mut self,
        at: u64,
        text: &str,
        place: Place,
        origin: &str,
        from: Vec<RowKey>,
    ) -> RowKey {
        let (rid, batch) = put_record(
            &self.view(),
            &kind(KIND_RECORD),
            &human(at),
            new_record(place, text, origin, from),
        )
        .expect("the record is put");
        self.apply(at, batch);
        record_key(rid)
    }

    /// The Gate's drain of the vector work: each marker once, filled and cleared, or kept.
    fn drain_vectors(&mut self, at: u64, embedder: &dyn Embedder) -> (usize, usize) {
        let (mut filled, mut kept) = (0, 0);
        for m in self.store.markers(&index::WORK_VECTOR) {
            let mut change = match index::vector_fill(&self.view(), &m.key, embedder) {
                VectorFill::Filled(b) => {
                    filled += 1;
                    Change::from_batch(b, &Self::stamp(at))
                }
                VectorFill::NothingOwed => Change::default(),
                VectorFill::NoAnswer => {
                    kept += 1;
                    continue;
                }
            };
            change.ops.push(Op::Clear {
                work: m.work.clone(),
                key: m.key.clone(),
                token: m.token,
            });
            self.handle.apply(change).expect("a fill applies");
        }
        (filled, kept)
    }
}

/// One erase step as the Gate's tick lands it: a Store image first when the step
/// asks for one, the batch committed, the marker cleared in the same commit when done.
fn apply_step(v: &mut Vault, at: u64, step: EraseStep, marker: &Marker) {
    if let Needs::StoreImageThrough(seq) = step.needs {
        let done = v.handle.compact().expect("the store compacts");
        assert!(
            done.seq >= seq,
            "the image holds the commit the sweep needs"
        );
    }
    let mut change = Change::from_batch(step.batch, &Vault::stamp(at));
    if step.done {
        change.ops.push(Op::Clear {
            work: marker.work.clone(),
            key: marker.key.clone(),
            token: marker.token,
        });
    }
    v.apply_change(change);
}

fn mask_set(machines: &[Id], mask: u8) -> BTreeSet<Id> {
    machines
        .iter()
        .enumerate()
        .filter(|(i, _)| mask & (1u8 << i) != 0)
        .map(|(_, m)| *m)
        .collect()
}

proptest! {
    /// Erase reach is the transitive closure over written-from edges, with no depth
    /// or count cut; every reached key stays closed to every way back in, and an
    /// identical re-put at the erased root's key is still refused.
    #[test]
    fn erase_reach_is_transitive_closure_and_keys_stay_closed(
        sources in prop::collection::vec(prop::collection::vec(0usize..8, 0..=3), 1..=8),
        pick in any::<u8>(),
    ) {
        let mut v = Vault::new();
        let mut keys: Vec<RowKey> = Vec::new();
        let mut edges: Vec<Vec<usize>> = Vec::new();
        for (i, cand) in sources.iter().enumerate() {
            let mut src_idx: Vec<usize> = cand.iter().copied().filter(|&j| j < i).collect();
            src_idx.sort_unstable();
            src_idx.dedup();
            let from: Vec<RowKey> = src_idx.iter().map(|&j| keys[j].clone()).collect();
            let at = 10 + (i as u64) * 10;
            let key = v.record(
                at, &format!("memo{i} harbour"), whole(), &format!("prop-{i}"), from
            );
            edges.push(src_idx);
            keys.push(key);
        }
        let root_i = (pick as usize) % keys.len();
        let root = keys[root_i].clone();

        // The test's own closure model: the root plus everything derived from it.
        let mut closure: BTreeSet<usize> = BTreeSet::from([root_i]);
        let mut frontier = vec![root_i];
        while let Some(cur) = frontier.pop() {
            for (i, srcs) in edges.iter().enumerate() {
                if srcs.contains(&cur) && closure.insert(i) {
                    frontier.push(i);
                }
            }
        }

        let view = v.view();
        let statement = erase_statement(&view, &root);
        let named: BTreeSet<RowKey> = statement.keys().into_iter().collect();
        let expected: BTreeSet<RowKey> = closure.iter().map(|&i| keys[i].clone()).collect();
        prop_assert_eq!(named, expected);
        drop(view);

        let (_, taken) = erase_taken(&v.view(), &human(900), &root).expect("the erase is taken");
        v.apply(900, taken);

        let view = v.view();
        for &i in &closure {
            let key = &keys[i];
            prop_assert!(view.get(key).is_none(), "reached row {} is gone", i);
            prop_assert!(
                matches!(mark_of(&view, key), Some(Mark::Erased { .. })),
                "reached row {} keeps its erase mark", i
            );
            prop_assert!(
                admit_way_in(&view, key, WayIn::Arrival).is_err(),
                "reached row {} refuses arrival", i
            );
            prop_assert!(
                admit_way_in(&view, key, WayIn::RestoreFromBackup).is_err(),
                "reached row {} refuses restore", i
            );
        }
        for (i, key) in keys.iter().enumerate() {
            if !closure.contains(&i) {
                prop_assert!(view.get(key).is_some(), "row {} outside the reach stands", i);
            }
        }
        // The identical record at the erased root's key is never made again.
        let from: Vec<RowKey> = edges[root_i].iter().map(|&j| keys[j].clone()).collect();
        let again = put_record(
            &view,
            &kind(KIND_RECORD),
            &human(950),
            new_record(whole(), &format!("memo{root_i} harbour"), &format!("prop-{root_i}"), from),
        );
        prop_assert!(again.is_err(), "the erased root's key stays closed");
        prop_assert!(view.get(&root).is_none());
    }

    /// The two-commit erase life, driven only through Memory's step values:
    /// steps are deterministic when nothing was applied (a crash before the
    /// commit retries the same step), carry waits for the sweep, folds at most
    /// one confirmation per commit, and never reports complete unless every
    /// holder confirmed or every missing holder was removed and is named.
    #[test]
    fn erase_steps_never_complete_without_every_holder(
        chain_len in 0..=3usize,
        held_mask in 0..8u8,
        confirmed_mask in 0..8u8,
        removed_mask in 0..8u8,
    ) {
        let mut v = Vault::new();
        let root = v.record(10, "chain0 harbour", whole(), "steps-0", vec![]);
        let mut last = root.clone();
        for depth in 1..=chain_len {
            last = v.record(
                10 + (depth as u64) * 10,
                &format!("chain{depth} harbour"),
                whole(),
                &format!("steps-{depth}"),
                vec![last],
            );
        }

        let machines: Vec<Id> = (0..3).map(|i| id(&format!("holder{i}"))).collect();
        let held_by = mask_set(&machines, held_mask);
        let confirmed_in = mask_set(&machines, confirmed_mask);
        let removed_in = mask_set(&machines, removed_mask);
        let facts = HolderFacts {
            held_by: held_by.clone(),
            confirmed: confirmed_in.clone(),
            removed: removed_in.clone()
        };

        let (_, begun) = erase_begin(&v.view(), &human(100), &root).expect("the erase begins");
        v.apply(100, begun);

        let purge_markers = v.store.markers(&w::WORK_ERASE_PURGE);
        prop_assert_eq!(purge_markers.len(), 1);
        let purge_marker = purge_markers.into_iter().next().unwrap();
        let view = v.view();
        let step1 = purge_step(&view, &core_cx(101), &purge_marker).expect("the purge step");
        let step2 = purge_step(&view, &core_cx(101), &purge_marker).expect("the purge step again");
        prop_assert_eq!(step1.clone(), step2, "an unapplied purge step rebuilds identically");
        prop_assert!(step1.done);
        prop_assert_eq!(step1.needs, Needs::Nothing);
        drop(view);
        apply_step(&mut v, 101, step1, &purge_marker);

        // Carry before this machine's sweep waits for the sweep, whatever the facts.
        let carry_markers = v.store.markers(&w::WORK_ERASE_CARRY);
        prop_assert_eq!(carry_markers.len(), 1);
        let carry_marker = carry_markers.into_iter().next().unwrap();
        let early = carry_step(&v.view(), &core_cx(102), &carry_marker, &facts)
            .expect("carry before the sweep");
        prop_assert_eq!(early.needs, Needs::Sweep);

        let sweep_markers = v.store.markers(&w::WORK_ERASE_SWEEP);
        prop_assert_eq!(sweep_markers.len(), 1);
        let sweep_marker = sweep_markers.into_iter().next().unwrap();
        let view = v.view();
        let sweep1 = sweep_step(&view, &core_cx(103), &sweep_marker).expect("the sweep step");
        let sweep2 = sweep_step(&view, &core_cx(103), &sweep_marker).expect("the sweep step again");
        prop_assert_eq!(sweep1.clone(), sweep2, "an unapplied sweep step rebuilds identically");
        prop_assert!(matches!(sweep1.needs, Needs::StoreImageThrough(_)));
        drop(view);
        apply_step(&mut v, 103, sweep1, &sweep_marker);

        let progress = erase_progress(&v.view(), &root).expect("the erase progress");
        prop_assert_eq!(progress.stage, PresenceState::ErasedCompleteOnMachine);
        prop_assert!(progress.swept_here, "the sweep step wrote this machine's swept record");

        let mut folded = progress.confirmed.len();
        for _ in 0..16 {
            let Some(marker) = v.store.markers(&w::WORK_ERASE_CARRY).into_iter().next() else {
                break
            };
            let view = v.view();
            let step = carry_step(&view, &core_cx(104), &marker, &facts).expect("the carry step");
            let step_again = carry_step(&view, &core_cx(104), &marker, &facts)
                .expect("the carry step again");
            prop_assert_eq!(
                step.clone(), step_again,
                "an unapplied carry step rebuilds identically"
            );
            drop(view);
            if step.needs != Needs::Nothing {
                if held_by.is_empty() {
                    prop_assert_eq!(
                        step.needs, Needs::Confirmations,
                        "unknown holders never complete"
                    );
                }
                break;
            }
            let done = step.done;
            apply_step(&mut v, 104, step, &marker);
            let progress = erase_progress(&v.view(), &root).expect("the erase progress");
            prop_assert!(
                progress.confirmed.len() <= folded + 1,
                "one confirmation folded per commit"
            );
            folded = progress.confirmed.len();
            if done {
                prop_assert!(progress.complete, "a finished carry step is complete");
                break;
            }
        }

        let progress = erase_progress(&v.view(), &root).expect("the erase progress");
        if progress.stage == PresenceState::ErasedCompleteInVault {
            prop_assert!(
                held_by.is_subset(&progress.confirmed),
                "complete in the vault only when every holder confirmed"
            );
        }
        if progress.stage == PresenceState::ErasedClosedWithRemovedMachine {
            prop_assert!(
                progress.never_confirmed.is_subset(&removed_in),
                "only removed machines are named never-confirmed"
            );
            prop_assert!(
                held_by.iter().all(|m| progress.confirmed.contains(m) || progress.never_confirmed.contains(m)),
                "every holder is confirmed or named"
            );
        }
        if held_by.is_empty() {
            prop_assert!(!progress.complete, "unknown holders: never complete");
            prop_assert!(
                !v.store.markers(&w::WORK_ERASE_CARRY).is_empty(),
                "the carry marker stays"
            );
        }
        let covered = held_by.iter().all(|m| confirmed_in.contains(m) || removed_in.contains(m));
        if !held_by.is_empty() && covered {
            prop_assert!(progress.complete, "confirmed-or-removed holders complete the erase");
            prop_assert!(
                v.store.markers(&w::WORK_ERASE_CARRY).is_empty(),
                "the carry marker is cleared"
            );
        }
        if !held_by.is_empty() && !covered {
            prop_assert!(
                !progress.complete,
                "a holder neither confirmed nor removed blocks completion"
            );
        }
    }

    /// Word and vector recall for a reader who sees only one project place never
    /// returns rows of the other place, and an erased row leaves both legs at once.
    #[test]
    fn scoped_search_never_returns_other_place_or_erased_rows(
        n_a in 1..=4usize,
        n_b in 0..=4usize,
    ) {
        let a_terms = ["quartz", "cobalt", "saffron", "juniper"];
        let b_terms = ["walnut", "copper", "violet", "pebble"];
        let place_a = place_project("pa");
        let place_b = place_project("pb");
        let mut v = Vault::new();
        let mut a_keys: Vec<RowKey> = Vec::new();
        let mut b_keys: Vec<RowKey> = Vec::new();
        let mut at = 10u64;
        for i in 0..n_a {
            a_keys.push(v.record(
                at, &format!("{} harbour", a_terms[i]), place_a, &format!("pa-{i}"), vec![]
            ));
            at += 10;
        }
        for j in 0..n_b {
            b_keys.push(v.record(
                at, &format!("{} harbour", b_terms[j]), place_b, &format!("pb-{j}"), vec![]
            ));
            at += 10;
        }
        let (filled, kept) = v.drain_vectors(500, &EmbedAll);
        prop_assert_eq!((filled, kept), (n_a + n_b, 0), "every written row got its vector");

        let reader_a = reader_at(place_a);
        let reader_whole = reader_at(whole());

        let word_hits = |view: &Snapshot, scope: &ScopeValue, word: &str| -> Vec<RowKey> {
            plain_search(view, scope, &Query { words: Some(word.into()), limit: 8, ..Query::default() })
                .into_iter()
                .map(|f| f.hit.row)
                .collect()
        };

        let view = v.view();
        for (i, key) in a_keys.iter().enumerate() {
            prop_assert_eq!(word_hits(&view, &reader_a, a_terms[i]), vec![key.clone()]);
        }
        for (j, key) in b_keys.iter().enumerate() {
            prop_assert!(
                word_hits(&view, &reader_a, b_terms[j]).is_empty(),
                "place B word {} is invisible to the A reader", j
            );
            prop_assert_eq!(
                word_hits(&view, &reader_whole, b_terms[j]), vec![key.clone()],
                "place B word {} is indexed", j
            );
        }

        let query_vec = embed_of("quartz harbour");
        let vector_hits: BTreeSet<RowKey> =
            plain_search(&view, &reader_a, &Query { vector: Some(query_vec), limit: 8, ..Query::default() })
                .into_iter()
                .map(|f| f.hit.row)
                .collect();
        prop_assert!(vector_hits.contains(&a_keys[0]), "the A row's own vector finds it");
        prop_assert!(
            vector_hits.is_disjoint(&b_keys.iter().cloned().collect::<BTreeSet<_>>()),
            "no place B row in the vector leg"
        );
        drop(view);

        let (_, taken) = erase_taken(&v.view(), &human(900), &a_keys[0])
            .expect("the erase is taken");
        v.apply(900, taken);
        v.drain_vectors(950, &EmbedAll);

        let view = v.view();
        prop_assert!(
            word_hits(&view, &reader_a, a_terms[0]).is_empty(),
            "the erased row leaves the word leg"
        );
        for (i, key) in a_keys.iter().enumerate().skip(1) {
            prop_assert_eq!(
                word_hits(&view, &reader_a, a_terms[i]), vec![key.clone()],
                "the surviving A row {} still answers", i
            );
        }
        let vector_hits: BTreeSet<RowKey> =
            plain_search(&view, &reader_a, &Query { vector: Some(embed_of("quartz harbour")), limit: 8, ..Query::default() })
                .into_iter()
                .map(|f| f.hit.row)
                .collect();
        prop_assert!(!vector_hits.contains(&a_keys[0]), "the erased row leaves the vector leg");
        prop_assert!(
            vector_hits.is_disjoint(&b_keys.iter().cloned().collect::<BTreeSet<_>>()),
            "still no place B row in the vector leg"
        );
    }
}
