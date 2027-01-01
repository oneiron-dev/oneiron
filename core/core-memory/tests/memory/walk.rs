use super::fixture::{Vault, everyone, human, id, whole};
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_memory::index::{IndexDoc, WalkOptions, entries_for, graph_walk, graph_walk_with};
use core_memory::index::{WalkDirection, WalkEdgeFilter, graph_walk_filtered};
use core_memory::shapes::KIND_EDGE;
use core_memory::{EdgeBody, EntityId, edge_key, index_arrived};
use core_rows::scope::Moment;
use core_rows::store::{Batch, Draft};
use core_rows::store::{Indexed, ROWS_A_LOOK, Row, RowKey, View};
use core_store::Snapshot;
use proptest::prelude::*;
use std::cell::Cell;

type Walk = Vec<(Id, f32)>;

fn graph(edges: impl IntoIterator<Item = (Id, Id, f32)>) -> Snapshot {
    let mut v = Vault::new();
    let row = RowKey::new(Name::new("test.note"), b"links");
    let mut doc = IndexDoc::new(row, whole(), Moment(1), 0);
    doc.edges.extend(edges);
    let graph = Indexed {
        words: false,
        vector: false,
        graph: true,
    };
    v.apply(&human(1), entries_for(&v.view(), &doc, &graph));
    v.view()
}

fn mass(walk: &Walk, node: Id) -> f32 {
    walk.iter()
        .find(|(id, _)| *id == node)
        .map_or(0.0, |&(_, p)| p)
}
fn unit(walk: &Walk) {
    let total: f64 = walk.iter().map(|&(_, p)| f64::from(p)).sum();
    assert!((total - 1.0).abs() < 1e-5, "total mass {total}");
}

struct Deadline<'a> {
    data: &'a Snapshot,
    checks: Cell<usize>,
    limit: usize,
}
impl View for Deadline<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.data.get(key)
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.data.scan(table, prefix)
    }
    fn seq(&self) -> u64 {
        self.data.seq()
    }
    fn past_deadline(&self) -> bool {
        self.checks.set(self.checks.get() + 1);
        self.checks.get() > self.limit
    }
}

// Each slice names the complete distribution readers should observe at successive deadlines.
fn cuts(data: &Snapshot, run: impl Fn(&dyn View) -> Walk, expected: &[(usize, &[(Id, f32)])]) {
    let mut limit = 0;
    for &(count, state) in expected {
        for _ in 0..count {
            let clock = Deadline {
                data,
                checks: Cell::new(0),
                limit,
            };
            let result = run(&clock);
            assert!(clock.checks.get() > limit);
            unit(&result);
            assert_eq!(result, state, "deadline at check {limit}");
            limit += 1;
        }
    }
    let clock = Deadline {
        data,
        checks: Cell::new(0),
        limit,
    };
    assert_eq!(run(&clock), run(data));
    assert_eq!(clock.checks.get(), limit);
}

#[test]
fn deadline_returns_the_last_complete_round_of_a_star() {
    for leaves in [1, 8] {
        let mut nodes: Vec<_> = (0..=leaves).map(|n| id(&format!("node {n}"))).collect();
        nodes.sort();
        let seed = nodes.pop().unwrap();
        let snap = graph(nodes.iter().map(|&leaf| (seed, leaf, 1.0)));
        let run = |v: &dyn View, n| graph_walk(v, &everyone(), &[seed], n);
        let start = [(seed, 1.0)];
        let first = run(&snap, 1);
        assert_eq!(mass(&first, seed), 0.15);
        for &node in &nodes {
            assert_eq!(mass(&first, node), 0.85 / leaves as f32)
        }
        if leaves == 1 {
            cuts(&snap, |v| run(v, 2), &[(3, &start), (4, &first)]);
        } else {
            let second = run(&snap, 2);
            assert!(
                nodes
                    .iter()
                    .chain([&seed])
                    .all(|&node| mass(&second, node) > 0.0)
            );
            cuts(
                &snap,
                |v| run(v, 3),
                &[(3, &start), (25, &first), (9, &second)],
            );
        }
    }
}

#[test]
fn a_partial_first_round_returns_the_unvisited_seeds_share() {
    let mut nodes = ["a", "b", "c", "d"].map(id);
    nodes.sort();
    let [a, b, c, d] = nodes;
    for [x, y, p, q] in [[a, b, c, d], [c, d, a, b]] {
        let snap = graph([(x, p, 1.0), (y, q, 1.0)]);
        let run = |v: &dyn View, n| {
            graph_walk_with(
                v,
                &everyone(),
                &[(x, 3.0), (y, 1.0)],
                n,
                WalkOptions::default(),
            )
        };
        let start = [(x, 0.75), (y, 0.25)];
        let returned = 0.75f64 * 0.15;
        let partial = [
            (p, (0.75 - returned) as f32),
            (y, (0.25 + returned * 0.25) as f32),
            (x, (returned * 0.75) as f32),
        ];
        cuts(
            &snap,
            |v| run(v, 2),
            &[(3, &start), (3, &partial), (8, &run(&snap, 1))],
        );
    }
}

#[test]
fn a_partial_adjacency_scan_never_leaks_second_hop_nodes() {
    let mut pair = [id("first"), id("second")];
    pair.sort();
    let [seed, hub] = pair;
    for (degree, restart, remaining) in [(1, 0.15, 4), (1, 0.0, 3), (ROWS_A_LOOK + 12, 0.15, 5)] {
        let leaves = (0..degree).map(|n| (hub, id(&format!("leaf {n}")), 1.0));
        let snap = graph([(seed, hub, 1.0)].into_iter().chain(leaves));
        let options = WalkOptions {
            restart,
            ..Default::default()
        };
        let run = |v: &dyn View, n| graph_walk_with(v, &everyone(), &[(seed, 1.0)], n, options);
        let first = run(&snap, 1);
        assert_eq!(mass(&first, hub), (1.0 - restart) as f32);
        assert_eq!(mass(&first, seed), restart as f32);
        assert_eq!(first.len(), if restart == 0.0 { 1 } else { 2 });
        cuts(
            &snap,
            |v| run(v, 2),
            &[(3, &[(seed, 1.0)]), (remaining, &first)],
        );
        if degree > ROWS_A_LOOK {
            assert_eq!(run(&snap, 2).len(), degree + 2);
            let from_hub = |v: &dyn View, n| graph_walk(v, &everyone(), &[hub], n);
            assert_eq!(from_hub(&snap, 1).len(), degree + 2);
            cuts(&snap, |v| from_hub(v, 1), &[(4, &[(hub, 1.0)])]);
            for limit in 0..4 {
                let clock = Deadline {
                    data: &snap,
                    checks: Cell::new(0),
                    limit,
                };
                assert_eq!(from_hub(&clock, 2), [(hub, 1.0)]);
                assert!(clock.checks.get() > limit);
            }
        }
    }
}

proptest! {
    #[test]
    fn restart_and_weighted_leaves_share_mass(
        weights in prop::collection::vec(1u8..100, 1..10),
        percent in 0..=100u8,
    ) {
        let root = id("root");
        let links: Vec<_> = weights.iter().enumerate()
            .map(|(i, &weight)| (root, id(&i.to_string()), f32::from(weight)))
            .collect();
        let snap = graph(links.iter().copied());
        let restart = f64::from(percent) / 100.0;
        let options = WalkOptions { restart, ..Default::default() };
        let walk = graph_walk_with(&snap, &everyone(), &[(root, 1.0)], 1, options);
        unit(&walk);
        prop_assert_eq!(mass(&walk, root), restart as f32);
        let total: f64 = weights.iter().map(|&w| f64::from(w)).sum();
        for (_, leaf, weight) in links {
            let expected = (1.0 - restart) * f64::from(weight) / total;
            prop_assert!((f64::from(mass(&walk, leaf)) - expected).abs() < 1e-6);
        }
    }
}

#[test]
fn walks_conserve_mass_across_a_bridge_and_redistribute_dangling_seeds() {
    let [seed, near, other, bridge, hub] = ["seed", "near", "other", "bridge", "hub"].map(id);
    let pairs = [
        (seed, near, 2.0),
        (seed, other, 2.0),
        (near, bridge, 0.05),
        (bridge, hub, 1.0),
    ];
    let leaves = (0..115).map(|n| (hub, id(&format!("leaf {n}")), 1.0));
    let [alone, root, sink] = ["alone", "root", "sink"].map(id);
    let edges = pairs
        .into_iter()
        .chain(leaves)
        .flat_map(|(a, b, w)| [(a, b, w), (b, a, w)]);
    let snap = graph(edges.chain([(root, sink, 1.0)]));
    let walk = |start, n| graph_walk(&snap, &everyone(), &[start], n);
    for n in [1, 2, 4, 10, 16] {
        let reached = walk(seed, n);
        unit(&reached);
        assert_eq!(reached, walk(seed, n));
        let far = mass(&reached, hub);
        assert_eq!(far > 0.0, n >= 4);
        assert!(mass(&reached, near) > far && mass(&reached, other) > far);
    }
    let weighted = [(alone, 1.0), (root, 3.0)];
    for n in 1..=16 {
        assert_eq!(walk(alone, n), [(alone, 1.0)]);
        let reached = walk(root, n);
        let mixed = graph_walk_with(&snap, &everyone(), &weighted, n, WalkOptions::default());
        unit(&reached);
        unit(&mixed);
        assert!(mass(&reached, sink) > 0.0);
        if n == 1 {
            let returned = 0.25 + 0.75 * 0.15;
            assert!((mass(&mixed, alone) - returned * 0.25).abs() < 1e-6);
            assert!((mass(&mixed, root) - returned * 0.75).abs() < 1e-6);
        }
        if n == 2 {
            assert!((mass(&reached, root) - (0.15 + 0.85 * 0.85)).abs() < 1e-6);
        }
    }
}

#[test]
fn walks_normalize_seeds_combine_before_capping_and_return_pruned_mass() {
    let [a, b, heavy, left, right, tiny, tail] =
        ["a", "b", "heavy", "left", "right", "tiny", "tail"].map(id);
    let star = [
        (a, heavy, 3.0),
        (heavy, a, 3.0),
        (a, left, 5.0),
        (right, a, 5.0),
        (a, tiny, 0.001),
        (tiny, tail, 1.0),
    ];
    let snap = graph(
        star.into_iter()
            .chain((0..6).map(|n| (a, id(&n.to_string()), 1.0))),
    );
    let walk = |seeds: &[(Id, f64)], n, opts| {
        let reached = graph_walk_with(&snap, &everyone(), seeds, n, opts);
        unit(&reached);
        reached
    };
    let opts = WalkOptions::default();
    let seeds = [(a, 3.0), (b, 1.0)];
    let initial = [(a, 0.75), (b, 0.25)];
    let split = [(a, 1.0), (a, 2.0), (b, 1.0), (b, -1.0), (b, f64::NAN)];
    let large = [a, a, a, b].map(|id| (id, f64::MAX));
    for start in [seeds.as_slice(), &split, &large] {
        assert_eq!(walk(start, 0, opts), initial);
    }
    assert_eq!(mass(&graph_walk(&snap, &everyone(), &[a, a, b], 0), a), 0.5);
    let biased = walk(&seeds, 4, opts);
    assert!(mass(&biased, a) > mass(&biased, b));
    let restart = |restart| WalkOptions { restart, ..opts };
    let degree = |max_neighbours| WalkOptions {
        max_neighbours,
        ..opts
    };
    for policy in [restart(1.0), degree(0)] {
        assert_eq!(walk(&seeds, 4, policy), initial);
    }
    let from_a = |n, o| walk(&[(a, 1.0)], n, o);
    let half = from_a(1, restart(0.5));
    assert_eq!(mass(&half, a), 0.5);
    assert!(mass(&half, a) > mass(&from_a(1, opts), a));
    let cap = from_a(1, degree(2));
    assert_eq!(cap.len(), 3);
    assert!((mass(&cap, heavy) - 0.85 * 6.0 / 11.0).abs() < 1e-6);
    assert!((mass(&cap, left.min(right)) - 0.85 * 5.0 / 11.0).abs() < 1e-6);
    let prune = |prune_eps| from_a(2, WalkOptions { prune_eps, ..opts });
    let full = prune(0.0);
    let pruned = prune(1e-3);
    let lost = mass(&full, tail);
    assert!(lost > 0.0);
    assert_eq!(mass(&pruned, tail), 0.0);
    assert!((mass(&pruned, a) - mass(&full, a) - lost).abs() < 1e-6);
}

#[test]
fn edge_direction_limits_the_second_hop() {
    use WalkDirection::{Both, Inward, Outward};
    let [a, b, c] = ["a", "b", "c"].map(id);
    let snap = graph([(a, b, 1.0), (b, c, 1.0)]);
    let opts = WalkOptions::default();
    let walk = |seed, direction| {
        let filter = WalkEdgeFilter {
            direction,
            ..Default::default()
        };
        let reached = graph_walk_filtered(&snap, &everyone(), &[(seed, 1.0)], 2, opts, filter);
        unit(&reached);
        reached
    };
    for (start, along, against, end) in [(a, Outward, Inward, c), (c, Inward, Outward, a)] {
        let reached = walk(start, along);
        assert!(mass(&reached, b) > 0.0);
        assert_eq!(mass(&reached, end), 0.85f64.powi(2) as f32);
        assert_eq!(walk(start, against), [(start, 1.0)]);
    }
    assert_eq!(
        walk(a, Both),
        graph_walk_with(&snap, &everyone(), &[(a, 1.0)], 2, opts)
    );
}

#[test]
fn relation_filters_require_real_edges_and_apply_the_last_multiplier_before_capping() {
    const DEPENDS: Name = Name::new("lean.depends_on");
    const MENTIONS: Name = Name::new("notes.mentions");
    const SUPPORTS: Name = Name::new("claims.supports");
    const NOTE: Name = Name::new("test.note");
    let mut v = Vault::new();
    let [a, b, c, d, x, y, z] = ["a", "b", "c", "d", "x", "y", "z"].map(id);
    let note = RowKey::new(NOTE, b"synthetic");
    let cx = human(1);
    let kinds = super::fixture::memory_kinds();
    v.apply(
        &cx,
        Batch::new().put(Draft::new(note.clone(), NOTE, whole(), b"note".to_vec())),
    );
    for (from, to, relation, weight) in [
        (a, b, DEPENDS, 1.0),
        (a, c, MENTIONS, 1.0),
        (a, d, SUPPORTS, 1.0),
        (x, y, DEPENDS, 1.0),
        (x, z, MENTIONS, 3.0),
        (y, x, SUPPORTS, 1.0),
    ] {
        let key = edge_key(EntityId(from), EntityId(to), &relation);
        let edge = EdgeBody {
            from: EntityId(from),
            to: EntityId(to),
            relation,
            weight,
            level: 0,
            writer: cx.writer,
        };
        let row = Draft::of(key.clone(), KIND_EDGE, whole(), &edge);
        v.apply(&cx, Batch::new().put(row));
        v.apply(&cx, index_arrived(&v.view(), &key, &kinds));
    }
    for (key, other) in [
        (note, "synthetic"),
        (RowKey::new(NOTE, b"absent"), "missing"),
    ] {
        let mut doc = IndexDoc::new(key, whole(), Moment(1), 0);
        doc.edges.push((a, id(other), 1.0));
        v.apply(
            &cx,
            entries_for(&v.view(), &doc, &kinds.get(&KIND_EDGE).unwrap().indexed),
        );
    }
    let snap = v.view();
    let walk = |seeds: &[(Id, f64)],
                max_neighbours,
                relations: Option<&[Name]>,
                relation_weights: &[(Name, f64)]| {
        let opts = WalkOptions {
            restart: 0.0,
            max_neighbours,
            ..Default::default()
        };
        let filter = WalkEdgeFilter {
            relations,
            relation_weights,
            ..Default::default()
        };
        let reached = graph_walk_filtered(&snap, &everyone(), seeds, 1, opts, filter);
        unit(&reached);
        reached
    };
    let seed = [(a, 1.0)];
    assert_eq!(walk(&seed, 5, Some(&[DEPENDS]), &[]), [(b, 1.0)]);
    assert_eq!(
        walk(&[(a, 1.0), (b, 3.0)], 5, Some(&[]), &[]),
        [(b, 0.75), (a, 0.25)]
    );
    let all = walk(&seed, 5, None, &[(DEPENDS, 2.0)]);
    assert_eq!(mass(&all, b), 2.0 / 6.0);
    for node in [c, d, id("synthetic"), id("missing")] {
        assert_eq!(mass(&all, node), 1.0 / 6.0);
    }
    let weighted = |limit, weights: &[(Name, f64)]| walk(&[(x, 1.0)], limit, None, weights);
    assert_eq!(weighted(1, &[]), [(z, 1.0)]);
    let boost = [(DEPENDS, 0.0), (DEPENDS, 5.0)];
    let scaled = weighted(2, &boost);
    assert_eq!(mass(&scaled, y), 2.0 / 3.0);
    assert_eq!(mass(&scaled, z), 1.0 / 3.0);
    for weights in [boost.as_slice(), &[(DEPENDS, 2.5)]] {
        assert_eq!(weighted(1, weights), [(y, 1.0)]);
    }
    for invalid in [0.0, -1.0, f64::NAN, f64::INFINITY, f64::MAX] {
        assert_eq!(
            weighted(1, &[(MENTIONS, 2.0), (MENTIONS, invalid)]),
            [(y, 1.0)]
        );
    }
}
