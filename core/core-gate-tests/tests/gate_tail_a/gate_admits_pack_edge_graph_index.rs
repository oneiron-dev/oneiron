//! Only edges submitted through Memory may change a graph index, even for its owning pack.

use crate::laboratory::*;
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_decls::grant::powers;
use core_gate::core_body::part_a::memory::ERASE;
use core_gate::words::{NOT_MEMORYS_MOVE, NOT_YOUR_TABLE};
use core_memory::index as ix;
use core_memory::narrowed::graph_walk;
use core_memory::shapes::{EdgeBody, KIND_DELETE_MARK, KIND_EDGE, KIND_ERASE_MARK, TABLE_EDGE};
use core_memory::{entity_key, mark_key_of};
use core_pack::validate;
use core_pack_api::Answer;
use core_rows::memory::{EntityId, NewEdge, TABLE_ENTITY, edge_key};
use core_rows::scope::{Place, level};
use core_rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

const GRAPH: Name = Name::new("graph");
const GRAPH_NODE: Name = Name::new("graph.node");
const GRAPH_EDGE: Name = Name::new("graph.edge");
const GRAPH_REL: Name = Name::new("graph.calls");
const PUT_CHAIN: Name = Name::new("graph.put_chain");
const PUT_NODE: Name = Name::new("graph.put_node");
const PUT_EDGE: Name = Name::new("graph.put_edge");
const PUT_NODE_AND_EDGE: Name = Name::new("graph.put_node_and_edge");
const ARCHIVE_EDGE: Name = Name::new("graph.archive_edge");
const RESTORE_EDGE: Name = Name::new("graph.restore_edge");
const DELETE_EDGE: Name = Name::new("graph.delete_edge");
const WALK: Name = Name::new("graph.walk");
const DRAFT_EDGE_BY_HAND: Name = Name::new("graph.draft_edge_by_hand");
const FORGE_OWN_EDGE_INDEX: Name = Name::new("graph.forge_own_edge_index");

const ATTACKER: Name = Name::new("attacker");
const ATTACKER_NODE: Name = Name::new("attacker.node");
const ATTACKER_EDGE: Name = Name::new("attacker.edge");
const ATTACKER_REL: Name = Name::new("attacker.links");
const ATTACK_FORGE_INDEX: Name = Name::new("attacker.forge_index");
const ATTACK_FORGE_BESIDE_OWN: Name = Name::new("attacker.forge_beside_own");
const ATTACK_FORGE_ROW_ENTRIES: Name = Name::new("attacker.forge_row_entries");
const ATTACK_ARCHIVE_THEIRS: Name = Name::new("attacker.archive_theirs");
const ATTACK_UNOWNED_INDEX: Name = Name::new("attacker.unowned_index");
const ATTACK_TABLE_COUNT: Name = Name::new("attacker.table_count");
const ATTACK_MEMORY_OWN_KIND: Name = Name::new("attacker.memory_own_kind");

const PLAIN: Name = Name::new("plain");
const PLAIN_ROW: Name = Name::new("plain.row");
const PLAIN_FORGE_INDEX: Name = Name::new("plain.forge_index");
const PLAIN_ARCHIVE_THEIRS: Name = Name::new("plain.archive_theirs");

#[derive(Serialize, Deserialize)]
struct Chain {
    a: EntityId,
    b: EntityId,
    c: EntityId,
    ab: RowKey,
    bc: RowKey,
}

struct Graph {
    node: KindDecl,
    edge: KindDecl,
    relation: Name,
}

impl Graph {
    fn new(node: Name, edge: Name, relation: Name) -> Self {
        let mut node = KindDecl::new(node, TABLE_ENTITY, Shape::Entity { document: None });
        let mut edge = KindDecl::new(edge, TABLE_EDGE, Shape::Table);
        node.indexed.graph = true;
        edge.indexed.graph = true;
        Self {
            node,
            edge,
            relation,
        }
    }

    fn pack(self, pack: Name, reads: &[Name], verbs: &[Name]) -> Pack {
        let mut d = declared(pack.clone(), reads);
        d.kinds = vec![self.node.clone(), self.edge.clone()];
        d.verbs.extend(verbs.iter().map(|verb| writes(&pack, verb)));
        validate(&d).unwrap();
        pack_of(d, move |run| self.run(run))
    }

    fn run(&self, run: Run<'_>) -> Result<Answer, Refusal> {
        let mem = run.core.memory();
        let view = run.view;
        let place = run.cx.place;
        let cx = human_writer(run.cx);
        let verb = run.verb;
        let node = |index: u8, label: &str| {
            let entity = run.entity(encode(&(run.cx.act, index)), label, None);
            mem.put_entity(view, &self.node, &cx, entity)
        };
        let link = |batch: Batch, from, to, weight, level| -> Result<Batch, Refusal> {
            let edge = NewEdge {
                from,
                to,
                relation: self.relation.clone(),
                weight,
                place,
                level,
                written_from: vec![],
            };
            let added = mem.put_edge_in_batch(view, &self.edge, &cx, edge, &batch)?;
            Ok(batch.and(added))
        };
        let edge = |from, to| edge_key(from, to, &self.relation);

        if *verb == WALK {
            let (seeds, steps): (Vec<Id>, u32) = run.args();
            return Ok(says(&graph_walk(view, &seeds, steps)));
        }
        if *verb == PUT_CHAIN {
            let (a, first) = node(0, "A")?;
            let (b, second) = node(1, "B")?;
            let (c, third) = node(2, "C")?;
            let nodes = first.and(second).and(third);
            let ab = link(nodes, a, b, 1.0, level::PRIVATE)?;
            let batch = link(ab, b, c, 2.0, level::PRIVATE)?;
            let out = Chain {
                a,
                b,
                c,
                ab: edge(a, b),
                bc: edge(b, c),
            };
            return Ok(Answer {
                batch,
                ..says(&out)
            });
        }
        if *verb == PUT_NODE {
            let (id, batch) = node(0, &run.args::<String>())?;
            return Ok(Answer { batch, ..says(&id) });
        }
        if *verb == PUT_EDGE {
            let (from, to, weight, level) = run.args();
            let batch = link(Batch::new(), from, to, weight, level)?;
            return Ok(Answer {
                batch,
                ..says(&edge(from, to))
            });
        }
        if *verb == PUT_NODE_AND_EDGE {
            let (from, label, weight): (EntityId, String, f32) = run.args();
            let (to, batch) = node(0, &label)?;
            let batch = link(batch, from, to, weight, level::PRIVATE)?;
            return Ok(Answer {
                batch,
                ..says(&(to, edge(from, to)))
            });
        }

        let batch = if *verb == ARCHIVE_EDGE || *verb == ATTACK_ARCHIVE_THEIRS {
            mem.archive(view, &cx, &run.args())?
        } else if *verb == RESTORE_EDGE {
            mem.restore(view, &cx, &run.args())?
        } else if *verb == DELETE_EDGE {
            mem.delete_own_kind(view, &cx, &run.args())?
        } else if *verb == DRAFT_EDGE_BY_HAND {
            let (from, to) = run.args();
            let body = EdgeBody {
                from,
                to,
                relation: self.relation.clone(),
                weight: 1.0,
                level: level::PRIVATE,
                writer: cx.writer,
            };
            Batch::new().put(Draft::of(
                edge(from, to),
                self.edge.name.clone(),
                place,
                &body,
            ))
        } else if *verb == FORGE_OWN_EDGE_INDEX {
            let (from, to) = run.args();
            link(Batch::new(), from, to, 1.0, level::PRIVATE)?.put(extra_entry(
                &run,
                edge(from, to),
                from.0,
                id("forged-ghost-node"),
                99.0,
            ))
        } else if *verb == ATTACK_FORGE_INDEX || *verb == ATTACK_FORGE_BESIDE_OWN {
            let (key, entry): (RowKey, ix::EdgeEntry) = run.args();
            let base = if *verb == ATTACK_FORGE_BESIDE_OWN {
                node(0, "Decoy")?.1
            } else {
                Batch::new()
            };
            base.put(Draft::of(key, ix::TABLE_EDGE, place, &entry))
        } else if *verb == ATTACK_FORGE_ROW_ENTRIES {
            let (key, entries): (RowKey, ix::RowEntries) = run.args();
            Batch::new().put(Draft::of(key, ix::TABLE_ROW, place, &entries))
        } else if *verb == ATTACK_UNOWNED_INDEX {
            let row = RowKey::new(Name::new("ghost.undeclared"), b"row".to_vec());
            Batch::new().put(extra_entry(&run, row, id("ghost-a"), id("ghost-b"), 1.0))
        } else if *verb == ATTACK_TABLE_COUNT {
            let (a, first) = node(0, "A")?;
            let (b, second) = node(1, "B")?;
            let count = ix::WordCount {
                table: TABLE_EDGE,
                place,
                level: level::PRIVATE,
                sources: vec![],
                documents: 9,
                length: 9,
            };
            let key = RowKey::new(
                ix::TABLE_COUNT,
                ix::partition_key(&TABLE_EDGE, &place, level::PRIVATE),
            );
            link(first.and(second), a, b, 1.0, level::PRIVATE)?.put(Draft::of(
                key,
                ix::TABLE_COUNT,
                place,
                &count,
            ))
        } else if *verb == ATTACK_MEMORY_OWN_KIND {
            let (kind, key): (Name, RowKey) = run.args();
            Batch::new().put(Draft::of(key, kind, place, &0u8))
        } else {
            unreachable!("undeclared verb {verb}")
        };
        Ok(Answer { batch, ..says(&()) })
    }
}

fn extra_entry(run: &Run<'_>, row: RowKey, node: Id, other: Id, weight: f32) -> Draft {
    let place = run.cx.place;
    let key = ix::edge_key(&node, &other, true, &ix::encode_row_key(&row));
    let of = ix::IndexedRow {
        row,
        place,
        written: run.cx.at,
        level: level::PRIVATE,
        sources: vec![],
    };
    Draft::of(
        key,
        ix::TABLE_EDGE,
        place,
        &ix::EdgeEntry {
            of,
            node,
            other,
            weight,
            outward: true,
        },
    )
}

fn graph_pack() -> Pack {
    Graph::new(GRAPH_NODE, GRAPH_EDGE, GRAPH_REL).pack(
        GRAPH,
        &[WALK],
        &[
            PUT_CHAIN,
            PUT_NODE,
            PUT_EDGE,
            PUT_NODE_AND_EDGE,
            ARCHIVE_EDGE,
            RESTORE_EDGE,
            DELETE_EDGE,
            DRAFT_EDGE_BY_HAND,
            FORGE_OWN_EDGE_INDEX,
        ],
    )
}

fn attacker_pack() -> Pack {
    Graph::new(ATTACKER_NODE, ATTACKER_EDGE, ATTACKER_REL).pack(
        ATTACKER,
        &[],
        &[
            ATTACK_FORGE_INDEX,
            ATTACK_FORGE_BESIDE_OWN,
            ATTACK_FORGE_ROW_ENTRIES,
            ATTACK_ARCHIVE_THEIRS,
            ATTACK_UNOWNED_INDEX,
            ATTACK_TABLE_COUNT,
            ATTACK_MEMORY_OWN_KIND,
        ],
    )
}

fn plain_pack() -> Pack {
    let mut d = declared(PLAIN, &[]);
    d.kinds.push(table(&PLAIN_ROW));
    for verb in [PLAIN_FORGE_INDEX, PLAIN_ARCHIVE_THEIRS] {
        d.verbs.push(writes(&PLAIN, &verb));
    }
    validate(&d).unwrap();
    pack_of(d, |run| {
        let batch = if *run.verb == PLAIN_ARCHIVE_THEIRS {
            run.core
                .memory()
                .archive(run.view, &human_writer(run.cx), &run.args())?
        } else {
            let row = item(&PLAIN_ROW);
            let extra = extra_entry(&run, row.clone(), id("plain-a"), id("plain-b"), 1.0);
            Batch::new()
                .put(Draft::of(row, PLAIN_ROW, run.cx.place, &1u8))
                .put(extra)
        };
        Ok(Answer { batch, ..says(&()) })
    })
}

fn walk(
    lab: &mut Lab,
    who: Option<&Device>,
    place: Place,
    seed: EntityId,
    steps: u32,
) -> Vec<(Id, f32)> {
    lab.read_at(who, WALK, &([seed.0].as_slice(), steps), place)
}

fn ids(walked: &[(Id, f32)]) -> BTreeSet<Id> {
    walked.iter().map(|&(id, _)| id).collect()
}

fn assert_index(lab: &Lab, key: &RowKey, present: bool) {
    let rows = lab.rows();
    let encoded = ix::encode_row_key(key);
    let count = rows
        .scan(&ix::TABLE_EDGE, b"")
        .iter()
        .filter(|(k, _)| k.ends_with(&encoded))
        .count();
    assert_eq!(count, if present { 2 } else { 0 }, "{key:?}");
    let reverse = RowKey::new(ix::TABLE_ROW, encoded);
    assert_eq!(rows.get(&reverse).is_some(), present, "{key:?}");
}

#[test]
fn pack_edge_graph_index_traverses_one_and_two_hops() {
    let mut lab = Lab::with_packs(vec![graph_pack()]);
    let place = world("repo");
    let chain: Chain = lab.read_at(OWNER, PUT_CHAIN, &(), place);
    for key in [&chain.ab, &chain.bc] {
        assert_index(&lab, key, true);
    }
    let [a, b, c] = [chain.a.0, chain.b.0, chain.c.0];
    assert_eq!(
        ids(&walk(&mut lab, OWNER, place, chain.a, 1)),
        BTreeSet::from([a, b])
    );
    assert_eq!(
        ids(&walk(&mut lab, OWNER, place, chain.a, 2)),
        BTreeSet::from([a, b, c])
    );
}

fn linked(lab: &mut Lab, place: Place) -> (EntityId, EntityId, RowKey) {
    let a: EntityId = lab.read_at(OWNER, PUT_NODE, &"A", place);
    let (b, edge) = lab.read_at(OWNER, PUT_NODE_AND_EDGE, &(a, "B", 1f32), place);
    (a, b, edge)
}

#[test]
fn graph_walk_isolates_hidden_edges_and_entities_between_readers() {
    let open = world("open");
    let hidden = world("hidden");
    let mut baseline = Lab::with_packs(vec![graph_pack()]);
    let mut lab = Lab::with_packs(vec![graph_pack()]);
    let (a, b, edge) = linked(&mut lab, open);
    assert_eq!(linked(&mut baseline, open), (a, b, edge));

    let (h1, _): (EntityId, RowKey) =
        lab.read_at(OWNER, PUT_NODE_AND_EDGE, &(b, "H1", 3f32), hidden);
    let h2: EntityId = lab.read_at(OWNER, PUT_NODE, &"H2", hidden);
    let sealed: EntityId = lab.read_at(OWNER, PUT_NODE, &"S", open);
    let _: RowKey = lab.read_at(OWNER, PUT_EDGE, &(b, h2, 4f32, level::PRIVATE), open);
    let _: RowKey = lab.read_at(OWNER, PUT_EDGE, &(a, sealed, 5f32, level::SEALED), open);

    let reader = |lab: &mut Lab| {
        let bob = lab.let_in("Bob", &[]);
        lab.give_at(bob.holder(), &[powers::READ, WALK], open);
        bob
    };
    let ordinary = reader(&mut baseline);
    let bob = reader(&mut lab);
    assert_eq!(
        ids(&walk(&mut lab, OWNER, open, a, 2)),
        BTreeSet::from([a.0, b.0, h1.0, h2.0, sealed.0])
    );
    // Invisible rows must not perturb scores or ordering, even when the seed is adjacent.
    for seed in [a, b] {
        for steps in 1..=2 {
            let seen = walk(&mut lab, Some(&bob), open, seed, steps);
            assert_eq!(
                seen,
                walk(&mut baseline, Some(&ordinary), open, seed, steps)
            );
            assert_eq!(ids(&seen), BTreeSet::from([a.0, b.0]));
        }
    }
}

#[test]
fn gate_refuses_forged_graph_index_and_ownership_violations() {
    let mut lab = Lab::with_packs(vec![graph_pack(), attacker_pack(), plain_pack()]);
    let place = world("fence");
    let chain: Chain = lab.read_at(OWNER, PUT_CHAIN, &(), place);
    let rows = lab.rows();
    let encoded = ix::encode_row_key(&chain.ab);
    let before = rows.scan(&ix::TABLE_EDGE, b"");
    let (key, entry) = before.iter().find(|(k, _)| k.ends_with(&encoded)).unwrap();
    let copied = (
        RowKey::new(ix::TABLE_EDGE, key.clone()),
        entry.read::<ix::EdgeEntry>().unwrap(),
    );
    let reverse = RowKey::new(ix::TABLE_ROW, encoded);
    let entries = rows
        .get(&reverse)
        .unwrap()
        .read::<ix::RowEntries>()
        .unwrap();

    for verb in [ATTACK_FORGE_INDEX, ATTACK_FORGE_BESIDE_OWN] {
        assert_eq!(
            refused(lab.call_at(OWNER, verb, &copied, place)).word,
            NOT_YOUR_TABLE
        );
    }
    let reverse_copy = (&reverse, entries);
    assert_eq!(
        refused(lab.call_at(OWNER, ATTACK_FORGE_ROW_ENTRIES, &reverse_copy, place)).word,
        NOT_YOUR_TABLE
    );
    for verb in [ATTACK_ARCHIVE_THEIRS, PLAIN_ARCHIVE_THEIRS] {
        assert_eq!(
            refused(lab.call_at(OWNER, verb, &chain.ab, place)).word,
            NOT_YOUR_TABLE
        );
    }
    for verb in [ATTACK_UNOWNED_INDEX, ATTACK_TABLE_COUNT, PLAIN_FORGE_INDEX] {
        assert_eq!(
            refused(lab.call_at(OWNER, verb, &(), place)).word,
            NOT_YOUR_TABLE
        );
    }
    for kind in [KIND_EDGE, KIND_DELETE_MARK, KIND_ERASE_MARK] {
        let key = if kind == KIND_EDGE {
            chain.ab.clone()
        } else {
            mark_key_of(&chain.ab)
        };
        let answer = lab.call_at(OWNER, ATTACK_MEMORY_OWN_KIND, &(kind, key), place);
        assert_eq!(refused(answer).word, NOT_YOUR_TABLE);
    }
    for verb in [DRAFT_EDGE_BY_HAND, FORGE_OWN_EDGE_INDEX] {
        let answer = lab.call_at(OWNER, verb, &(chain.a, chain.c), place);
        assert_eq!(refused(answer).word, NOT_MEMORYS_MOVE);
    }
    assert_eq!(lab.rows().scan(&ix::TABLE_EDGE, b""), before);
    assert_eq!(lab.rows().get(&reverse), rows.get(&reverse));
}

#[test]
fn archiving_deleting_and_erasing_edges_removes_graph_index_entries() {
    let mut lab = Lab::with_packs(vec![graph_pack()]);
    let place = world("cleanup");
    let Chain { a, b, c, ab, bc } = lab.read_at(OWNER, PUT_CHAIN, &(), place);
    let all = BTreeSet::from([a.0, b.0, c.0]);
    let first = BTreeSet::from([a.0, b.0]);
    assert_eq!(ids(&walk(&mut lab, OWNER, place, a, 2)), all);
    for (verb, present, expected) in [
        (ARCHIVE_EDGE, false, &first),
        (RESTORE_EDGE, true, &all),
        (DELETE_EDGE, false, &first),
    ] {
        done(lab.call_at(OWNER, verb, &bc, place));
        if present {
            lab.rest();
        }
        assert_index(&lab, &bc, present);
        assert_eq!(&ids(&walk(&mut lab, OWNER, place, a, 2)), expected);
    }
    let erase = |lab: &mut Lab, key: &RowKey| {
        let answer = lab.call_at(OWNER, ERASE, key, place);
        lab.settled(answer);
        lab.rest();
    };
    erase(&mut lab, &ab);
    assert_index(&lab, &ab, false);
    assert_eq!(
        ids(&walk(&mut lab, OWNER, place, a, 2)),
        BTreeSet::from([a.0])
    );

    let d: EntityId = lab.read_at(OWNER, PUT_NODE, &"D", place);
    let (e, de): (EntityId, RowKey) = lab.read_at(OWNER, PUT_NODE_AND_EDGE, &(d, "E", 1f32), place);
    assert_index(&lab, &de, true);
    assert_eq!(
        ids(&walk(&mut lab, OWNER, place, d, 1)),
        BTreeSet::from([d.0, e.0])
    );
    erase(&mut lab, &entity_key(e));
    assert!(lab.rows().get(&de).is_none());
    assert_index(&lab, &de, false);
    assert_eq!(
        ids(&walk(&mut lab, OWNER, place, d, 1)),
        BTreeSet::from([d.0])
    );
}
