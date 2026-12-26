//! Gate admission for a pack's own `TABLE_EDGE` graph index rows (closes `CODEH-N6`):
//! 1. Pack-declared entity + edge kinds (`TABLE_EDGE`, `Shape::Table`, `indexed.graph = true`)
//!    commit A -> B -> C through `put_edge_in_batch` and traverse 1 and 2 hops via `graph_walk`.
//! 2. Visibility / reader isolation: hidden edges and entities (in another place, pointing across
//!    places, or sealed) never enter or perturb `graph_walk` for a narrower reader (exact equality
//!    with a twin vault without them).
//! 3. Security refusals: cross-pack / unowned / plain-table `memory.index.graph.edge` forgeries,
//!    cross-pack archive attempts, `TABLE_COUNT`, and Memory's own `KIND_EDGE` / delete / erase
//!    marks are refused with `gate.not_your_table`; hand-drafted edges or forged entries beside
//!    `put_edge_in_batch` are refused with `gate.not_memorys_move`.
//! 4. Cleanup on archive, delete, and erase removes `memory.index.graph.edge` and
//!    `memory.index.row` entries so `graph_walk` no longer traverses them.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_base::fingerprint::Id;
use core_base::register::Name;
use core_decls::grant::powers;
use core_gate::core_body::part_a::memory::ERASE;
use core_gate::words::{NOT_MEMORYS_MOVE, NOT_YOUR_TABLE};
use core_memory::index as ix;
use core_memory::narrowed::graph_walk;
use core_memory::shapes::{EdgeBody, KIND_DELETE_MARK, KIND_EDGE, KIND_ERASE_MARK, TABLE_EDGE};
use core_memory::{entity_key, mark_key_of};
use core_pack::validate;
use core_pack_api::Answer;
use core_rows::memory::{
    EntityId, NewEdge, NewEntity, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass, edge_key,
};
use core_rows::scope::{Place, level};
use core_rows::store::{Batch, Draft, Indexed, KindDecl, RowKey, Shape, View};
use laboratory::*;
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

#[derive(Clone, Debug, Serialize, Deserialize)]
struct NodeArgs {
    origin: String,
    label: String,
    level: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct EdgeArgs {
    from: EntityId,
    to: EntityId,
    weight: f32,
    level: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct NodeAndEdgeArgs {
    from: EntityId,
    to_origin: String,
    to_label: String,
    weight: f32,
    level: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct WalkArgs {
    seeds: Vec<Id>,
    steps: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct ChainOut {
    a: EntityId,
    b: EntityId,
    c: EntityId,
    ab: RowKey,
    bc: RowKey,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct ForgeIndexArgs {
    key: RowKey,
    entry: ix::EdgeEntry,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct ForgeRowArgs {
    key: RowKey,
    entries: ix::RowEntries,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
enum MemoryOwnKind {
    Edge,
    DeleteMark,
    EraseMark,
}

fn node_kind(name: Name) -> KindDecl {
    let mut kind = KindDecl::new(name, TABLE_ENTITY, Shape::Entity { document: None });
    kind.indexed = Indexed {
        words: false,
        vector: false,
        graph: true,
    };
    kind
}

fn edge_kind(name: Name) -> KindDecl {
    let mut kind = KindDecl::new(name, TABLE_EDGE, Shape::Table);
    kind.indexed = Indexed {
        words: false,
        vector: false,
        graph: true,
    };
    kind
}

fn write_cx(run: &Run<'_>) -> WriteContext {
    WriteContext {
        writer: Writer {
            id: run.cx.actor.id,
            class: WriterClass::Human,
        },
        at: run.cx.at,
    }
}

fn new_entity(place: Place, origin: &str, label: &str, level: u8) -> NewEntity {
    NewEntity {
        origin: origin.as_bytes().to_vec(),
        place,
        label: label.into(),
        fields: Default::default(),
        level,
        document: None,
        source: Source::UserStated,
        written_from: Vec::new(),
    }
}

fn graph_pack() -> Pack {
    let mut d = declared(GRAPH, &[WALK]);
    d.kinds = vec![node_kind(GRAPH_NODE), edge_kind(GRAPH_EDGE)];
    for verb in [
        PUT_CHAIN,
        PUT_NODE,
        PUT_EDGE,
        PUT_NODE_AND_EDGE,
        ARCHIVE_EDGE,
        RESTORE_EDGE,
        DELETE_EDGE,
        DRAFT_EDGE_BY_HAND,
        FORGE_OWN_EDGE_INDEX,
    ] {
        d.verbs.push(writes(&GRAPH, &verb));
    }
    validate(&d).expect("graph pack declaration with TABLE_EDGE graph index validates");

    pack_of(d, |run| {
        let mem = run.core.memory();
        let node = node_kind(GRAPH_NODE);
        let edge = edge_kind(GRAPH_EDGE);
        let cx = write_cx(&run);
        let place = run.cx.place;

        if *run.verb == WALK {
            let args: WalkArgs = run.args();
            let walked = graph_walk(run.view, &args.seeds, args.steps);
            return Ok(says(&walked));
        }

        if *run.verb == PUT_CHAIN {
            let prefix: String = run.args();
            let mut batch = Batch::new();
            let (a, ba) = mem.put_entity(
                run.view,
                &node,
                &cx,
                new_entity(place, &format!("{prefix}:a"), "A", level::PRIVATE),
            )?;
            batch = batch.and(ba);
            let (b, bb) = mem.put_entity(
                run.view,
                &node,
                &cx,
                new_entity(place, &format!("{prefix}:b"), "B", level::PRIVATE),
            )?;
            batch = batch.and(bb);
            let (c, bc_ent) = mem.put_entity(
                run.view,
                &node,
                &cx,
                new_entity(place, &format!("{prefix}:c"), "C", level::PRIVATE),
            )?;
            batch = batch.and(bc_ent);

            let e_ab = NewEdge {
                from: a,
                to: b,
                relation: GRAPH_REL,
                weight: 1.0,
                place,
                level: level::PRIVATE,
                written_from: Vec::new(),
            };
            let bab = mem.put_edge_in_batch(run.view, &edge, &cx, e_ab, &batch)?;
            batch = batch.and(bab);

            let e_bc = NewEdge {
                from: b,
                to: c,
                relation: GRAPH_REL,
                weight: 2.0,
                place,
                level: level::PRIVATE,
                written_from: Vec::new(),
            };
            let bbc = mem.put_edge_in_batch(run.view, &edge, &cx, e_bc, &batch)?;
            batch = batch.and(bbc);

            let out = ChainOut {
                a,
                b,
                c,
                ab: edge_key(a, b, &GRAPH_REL),
                bc: edge_key(b, c, &GRAPH_REL),
            };
            return Ok(Answer {
                batch,
                ..says(&out)
            });
        }

        if *run.verb == PUT_NODE {
            let args: NodeArgs = run.args();
            let (eid, batch) = mem.put_entity(
                run.view,
                &node,
                &cx,
                new_entity(place, &args.origin, &args.label, args.level),
            )?;
            return Ok(Answer {
                batch,
                ..says(&eid)
            });
        }

        if *run.verb == PUT_EDGE {
            let args: EdgeArgs = run.args();
            let new = NewEdge {
                from: args.from,
                to: args.to,
                relation: GRAPH_REL,
                weight: args.weight,
                place,
                level: args.level,
                written_from: Vec::new(),
            };
            let batch = mem.put_edge_in_batch(run.view, &edge, &cx, new, &Batch::new())?;
            let key = edge_key(args.from, args.to, &GRAPH_REL);
            return Ok(Answer {
                batch,
                ..says(&key)
            });
        }

        if *run.verb == PUT_NODE_AND_EDGE {
            let args: NodeAndEdgeArgs = run.args();
            let (to, mut batch) = mem.put_entity(
                run.view,
                &node,
                &cx,
                new_entity(place, &args.to_origin, &args.to_label, args.level),
            )?;
            let new = NewEdge {
                from: args.from,
                to,
                relation: GRAPH_REL,
                weight: args.weight,
                place,
                level: args.level,
                written_from: Vec::new(),
            };
            let eb = mem.put_edge_in_batch(run.view, &edge, &cx, new, &batch)?;
            batch = batch.and(eb);
            let key = edge_key(args.from, to, &GRAPH_REL);
            return Ok(Answer {
                batch,
                ..says(&(to, key))
            });
        }

        if *run.verb == ARCHIVE_EDGE {
            let key: RowKey = run.args();
            let batch = mem.archive(run.view, &cx, &key)?;
            return Ok(Answer { batch, ..says(&()) });
        }

        if *run.verb == RESTORE_EDGE {
            let key: RowKey = run.args();
            let batch = mem.restore(run.view, &cx, &key)?;
            return Ok(Answer { batch, ..says(&()) });
        }

        if *run.verb == DELETE_EDGE {
            let key: RowKey = run.args();
            let batch = mem.delete_own_kind(run.view, &cx, &key)?;
            return Ok(Answer { batch, ..says(&()) });
        }

        if *run.verb == DRAFT_EDGE_BY_HAND {
            let (from, to): (EntityId, EntityId) = run.args();
            let key = edge_key(from, to, &GRAPH_REL);
            let body = EdgeBody {
                from,
                to,
                relation: GRAPH_REL,
                weight: 1.0,
                level: level::PRIVATE,
                writer: cx.writer,
            };
            let batch = Batch::new().put(Draft::of(key, GRAPH_EDGE, place, &body));
            return Ok(Answer { batch, ..says(&()) });
        }

        if *run.verb == FORGE_OWN_EDGE_INDEX {
            let (from, to): (EntityId, EntityId) = run.args();
            let new = NewEdge {
                from,
                to,
                relation: GRAPH_REL,
                weight: 1.0,
                place,
                level: level::PRIVATE,
                written_from: Vec::new(),
            };
            let mut batch = mem.put_edge_in_batch(run.view, &edge, &cx, new, &Batch::new())?;
            let ekey = edge_key(from, to, &GRAPH_REL);
            let fake_other = id("forged-ghost-node");
            let forged_entry = ix::EdgeEntry {
                of: ix::IndexedRow {
                    row: ekey.clone(),
                    place,
                    written: run.cx.at,
                    level: level::PRIVATE,
                    sources: Vec::new(),
                },
                node: from.0,
                other: fake_other,
                weight: 99.0,
                outward: true,
            };
            let forged_key = ix::edge_key(&from.0, &fake_other, true, &ix::encode_row_key(&ekey));
            batch = batch.put(Draft::of(forged_key, ix::TABLE_EDGE, place, &forged_entry));
            return Ok(Answer { batch, ..says(&()) });
        }

        unreachable!("unexpected verb {}", run.verb)
    })
}

fn attacker_pack() -> Pack {
    let mut d = declared(ATTACKER, &[]);
    d.kinds = vec![node_kind(ATTACKER_NODE), edge_kind(ATTACKER_EDGE)];
    for verb in [
        ATTACK_FORGE_INDEX,
        ATTACK_FORGE_BESIDE_OWN,
        ATTACK_FORGE_ROW_ENTRIES,
        ATTACK_ARCHIVE_THEIRS,
        ATTACK_UNOWNED_INDEX,
        ATTACK_TABLE_COUNT,
        ATTACK_MEMORY_OWN_KIND,
    ] {
        d.verbs.push(writes(&ATTACKER, &verb));
    }
    validate(&d).expect("attacker pack declaration validates");

    pack_of(d, |run| {
        let mem = run.core.memory();
        let node = node_kind(ATTACKER_NODE);
        let edge = edge_kind(ATTACKER_EDGE);
        let cx = write_cx(&run);
        let place = run.cx.place;

        if *run.verb == ATTACK_FORGE_INDEX {
            let args: ForgeIndexArgs = run.args();
            let batch = Batch::new().put(Draft::of(args.key, ix::TABLE_EDGE, place, &args.entry));
            return Ok(Answer { batch, ..says(&()) });
        }

        if *run.verb == ATTACK_FORGE_BESIDE_OWN {
            let args: ForgeIndexArgs = run.args();
            let (_, mut batch) = mem.put_entity(
                run.view,
                &node,
                &cx,
                new_entity(place, "attacker:decoy", "Decoy", level::PRIVATE),
            )?;
            batch = batch.put(Draft::of(args.key, ix::TABLE_EDGE, place, &args.entry));
            return Ok(Answer { batch, ..says(&()) });
        }

        if *run.verb == ATTACK_FORGE_ROW_ENTRIES {
            let args: ForgeRowArgs = run.args();
            let batch = Batch::new().put(Draft::of(args.key, ix::TABLE_ROW, place, &args.entries));
            return Ok(Answer { batch, ..says(&()) });
        }

        if *run.verb == ATTACK_ARCHIVE_THEIRS {
            let key: RowKey = run.args();
            let batch = mem.archive(run.view, &cx, &key)?;
            return Ok(Answer { batch, ..says(&()) });
        }

        if *run.verb == ATTACK_UNOWNED_INDEX {
            let ghost_row = RowKey::new(Name::new("ghost.undeclared"), b"row".to_vec());
            let from = id("ghost-a");
            let to = id("ghost-b");
            let entry = ix::EdgeEntry {
                of: ix::IndexedRow {
                    row: ghost_row.clone(),
                    place,
                    written: run.cx.at,
                    level: level::PRIVATE,
                    sources: Vec::new(),
                },
                node: from,
                other: to,
                weight: 1.0,
                outward: true,
            };
            let key = ix::edge_key(&from, &to, true, &ix::encode_row_key(&ghost_row));
            let batch = Batch::new().put(Draft::of(key, ix::TABLE_EDGE, place, &entry));
            return Ok(Answer { batch, ..says(&()) });
        }

        if *run.verb == ATTACK_TABLE_COUNT {
            let (a, mut batch) = mem.put_entity(
                run.view,
                &node,
                &cx,
                new_entity(place, "attacker:a", "A", level::PRIVATE),
            )?;
            let (b, bb) = mem.put_entity(
                run.view,
                &node,
                &cx,
                new_entity(place, "attacker:b", "B", level::PRIVATE),
            )?;
            batch = batch.and(bb);
            let new = NewEdge {
                from: a,
                to: b,
                relation: ATTACKER_REL,
                weight: 1.0,
                place,
                level: level::PRIVATE,
                written_from: Vec::new(),
            };
            let eb = mem.put_edge_in_batch(run.view, &edge, &cx, new, &batch)?;
            batch = batch.and(eb);
            let count = ix::WordCount {
                table: TABLE_EDGE,
                place,
                level: level::PRIVATE,
                sources: Vec::new(),
                documents: 9,
                length: 9,
            };
            let ckey = RowKey::new(
                ix::TABLE_COUNT,
                ix::partition_key(&TABLE_EDGE, &place, level::PRIVATE),
            );
            batch = batch.put(Draft::of(ckey, ix::TABLE_COUNT, place, &count));
            return Ok(Answer { batch, ..says(&()) });
        }

        if *run.verb == ATTACK_MEMORY_OWN_KIND {
            let (which, target): (MemoryOwnKind, RowKey) = run.args();
            let draft = match which {
                MemoryOwnKind::Edge => Draft::of(target, KIND_EDGE, place, &0u8),
                MemoryOwnKind::DeleteMark => {
                    Draft::of(mark_key_of(&target), KIND_DELETE_MARK, place, &0u8)
                }
                MemoryOwnKind::EraseMark => {
                    Draft::of(mark_key_of(&target), KIND_ERASE_MARK, place, &0u8)
                }
            };
            return Ok(Answer {
                batch: Batch::new().put(draft),
                ..says(&())
            });
        }

        unreachable!("unexpected attacker verb {}", run.verb)
    })
}

fn plain_attacker_pack() -> Pack {
    let mut d = declared(PLAIN, &[]);
    d.kinds = vec![table(&PLAIN_ROW)];
    for verb in [PLAIN_FORGE_INDEX, PLAIN_ARCHIVE_THEIRS] {
        d.verbs.push(writes(&PLAIN, &verb));
    }
    validate(&d).expect("plain attacker declaration validates");

    pack_of(d, |run| {
        let place = run.cx.place;
        let cx = write_cx(&run);
        if *run.verb == PLAIN_FORGE_INDEX {
            let prow = item(&PLAIN_ROW);
            let from = id("plain-a");
            let to = id("plain-b");
            let entry = ix::EdgeEntry {
                of: ix::IndexedRow {
                    row: prow.clone(),
                    place,
                    written: run.cx.at,
                    level: level::PRIVATE,
                    sources: Vec::new(),
                },
                node: from,
                other: to,
                weight: 1.0,
                outward: true,
            };
            let key = ix::edge_key(&from, &to, true, &ix::encode_row_key(&prow));
            let batch = Batch::new()
                .put(Draft::of(prow, PLAIN_ROW, place, &1u8))
                .put(Draft::of(key, ix::TABLE_EDGE, place, &entry));
            return Ok(Answer { batch, ..says(&()) });
        }
        if *run.verb == PLAIN_ARCHIVE_THEIRS {
            let key: RowKey = run.args();
            let batch = run.core.memory().archive(run.view, &cx, &key)?;
            return Ok(Answer { batch, ..says(&()) });
        }
        unreachable!("unexpected plain verb {}", run.verb)
    })
}

fn walk_at<'a>(
    lab: &mut Lab,
    who: impl Into<Option<&'a Device>>,
    place: Place,
    seeds: &[Id],
    steps: u32,
) -> Vec<(Id, f32)> {
    let args = WalkArgs {
        seeds: seeds.to_vec(),
        steps,
    };
    decode(&done(lab.call_at(who, WALK, &args, place)).0)
}

fn ids_of(walked: &[(Id, f32)]) -> BTreeSet<Id> {
    walked.iter().map(|(node, _)| *node).collect()
}

fn graph_index_entries_for(lab: &Lab, edge: &RowKey) -> usize {
    let encoded = ix::encode_row_key(edge);
    lab.rows()
        .scan(&ix::TABLE_EDGE, b"")
        .into_iter()
        .filter(|(k, _)| k.ends_with(&encoded))
        .count()
}

fn row_index_entry_for(lab: &Lab, edge: &RowKey) -> bool {
    lab.rows()
        .get(&RowKey::new(ix::TABLE_ROW, ix::encode_row_key(edge)))
        .is_some()
}

#[test]
fn pack_edge_graph_index_traverses_one_and_two_hops() {
    let mut lab = Lab::with_packs(vec![graph_pack()]);
    let place = world("repo");

    let chain: ChainOut = decode(&done(lab.call_at(OWNER, PUT_CHAIN, &"chain", place)).0);

    assert_eq!(
        graph_index_entries_for(&lab, &chain.ab),
        2,
        "A -> B writes outward and inward memory.index.graph.edge entries"
    );
    assert_eq!(
        graph_index_entries_for(&lab, &chain.bc),
        2,
        "B -> C writes outward and inward memory.index.graph.edge entries"
    );
    assert!(row_index_entry_for(&lab, &chain.ab));
    assert!(row_index_entry_for(&lab, &chain.bc));

    let one_hop = walk_at(&mut lab, OWNER, place, &[chain.a.0], 1);
    assert_eq!(
        ids_of(&one_hop),
        BTreeSet::from([chain.a.0, chain.b.0]),
        "1-hop graph_walk from A reaches A and B only, not C"
    );

    let two_hops = walk_at(&mut lab, OWNER, place, &[chain.a.0], 2);
    assert_eq!(
        ids_of(&two_hops),
        BTreeSet::from([chain.a.0, chain.b.0, chain.c.0]),
        "2-hop graph_walk from A traverses A -> B -> C"
    );
}

#[test]
fn graph_walk_isolates_hidden_edges_and_entities_between_readers() {
    let open = world("open");
    let hidden = world("hidden");

    // Twin vault without any hidden nodes or edges.
    let mut lab_without = Lab::with_packs(vec![graph_pack()]);
    let a: EntityId = decode(
        &done(lab_without.call_at(
            OWNER,
            PUT_NODE,
            &NodeArgs {
                origin: "iso:a".into(),
                label: "A".into(),
                level: level::PRIVATE,
            },
            open,
        ))
        .0,
    );
    let (b, _ab): (EntityId, RowKey) = decode(
        &done(lab_without.call_at(
            OWNER,
            PUT_NODE_AND_EDGE,
            &NodeAndEdgeArgs {
                from: a,
                to_origin: "iso:b".into(),
                to_label: "B".into(),
                weight: 1.0,
                level: level::PRIVATE,
            },
            open,
        ))
        .0,
    );
    let bob_without = lab_without.let_in("Bob", &[]);
    lab_without.give_at(bob_without.holder(), &[powers::READ, WALK], open);

    // Twin vault with the exact same open graph PLUS three hidden edges/entities:
    // 1. Edge + target entity H1 in `hidden` place.
    // 2. Target entity H2 in `hidden` place, edge B -> H2 placed in `open` (hidden via lineage).
    // 3. Target entity S and sealed edge A -> S in `open` (`level::SEALED`).
    let mut lab_with = Lab::with_packs(vec![graph_pack()]);
    let a_w: EntityId = decode(
        &done(lab_with.call_at(
            OWNER,
            PUT_NODE,
            &NodeArgs {
                origin: "iso:a".into(),
                label: "A".into(),
                level: level::PRIVATE,
            },
            open,
        ))
        .0,
    );
    let (b_w, _): (EntityId, RowKey) = decode(
        &done(lab_with.call_at(
            OWNER,
            PUT_NODE_AND_EDGE,
            &NodeAndEdgeArgs {
                from: a_w,
                to_origin: "iso:b".into(),
                to_label: "B".into(),
                weight: 1.0,
                level: level::PRIVATE,
            },
            open,
        ))
        .0,
    );
    assert_eq!(
        (a, b),
        (a_w, b_w),
        "deterministic entity ids match across twin vaults"
    );

    let (h1, _): (EntityId, RowKey) = decode(
        &done(lab_with.call_at(
            OWNER,
            PUT_NODE_AND_EDGE,
            &NodeAndEdgeArgs {
                from: b_w,
                to_origin: "iso:h1".into(),
                to_label: "H1".into(),
                weight: 3.0,
                level: level::PRIVATE,
            },
            hidden,
        ))
        .0,
    );
    let h2: EntityId = decode(
        &done(lab_with.call_at(
            OWNER,
            PUT_NODE,
            &NodeArgs {
                origin: "iso:h2".into(),
                label: "H2".into(),
                level: level::PRIVATE,
            },
            hidden,
        ))
        .0,
    );
    let _b_h2: RowKey = decode(
        &done(lab_with.call_at(
            OWNER,
            PUT_EDGE,
            &EdgeArgs {
                from: b_w,
                to: h2,
                weight: 4.0,
                level: level::PRIVATE,
            },
            open,
        ))
        .0,
    );
    let s: EntityId = decode(
        &done(lab_with.call_at(
            OWNER,
            PUT_NODE,
            &NodeArgs {
                origin: "iso:s".into(),
                label: "S".into(),
                level: level::PRIVATE,
            },
            open,
        ))
        .0,
    );
    let _a_s: RowKey = decode(
        &done(lab_with.call_at(
            OWNER,
            PUT_EDGE,
            &EdgeArgs {
                from: a_w,
                to: s,
                weight: 5.0,
                level: level::SEALED,
            },
            open,
        ))
        .0,
    );

    let bob_with = lab_with.let_in("Bob", &[]);
    lab_with.give_at(bob_with.holder(), &[powers::READ, WALK], open);

    // Owner sees every node, proving all three hidden edges really stand in memory.index.graph.edge.
    let owner_walk = walk_at(&mut lab_with, OWNER, open, &[a.0], 2);
    assert_eq!(
        ids_of(&owner_walk),
        BTreeSet::from([a.0, b.0, h1.0, h2.0, s.0]),
        "Owner traverses all open and hidden edges"
    );

    // Reader 2 (narrowed to `open` and below SEALED) gets bit-for-bit identical results to the
    // twin vault without any hidden edges or entities.
    for (seed, steps) in [(a.0, 1), (a.0, 2), (b.0, 2)] {
        let with_res = walk_at(&mut lab_with, &bob_with, open, &[seed], steps);
        let without_res = walk_at(&mut lab_without, &bob_without, open, &[seed], steps);
        assert_eq!(
            with_res, without_res,
            "hidden edges and entities never enter or perturb reader 2's graph_walk"
        );
        assert_eq!(ids_of(&with_res), BTreeSet::from([a.0, b.0]));
    }
}

#[test]
fn gate_refuses_forged_graph_index_and_ownership_violations() {
    let mut lab = Lab::with_packs(vec![graph_pack(), attacker_pack(), plain_attacker_pack()]);
    let place = world("fence");

    let chain: ChainOut = decode(&done(lab.call_at(OWNER, PUT_CHAIN, &"own", place)).0);

    let snap = lab.rows();
    let encoded_ab = ix::encode_row_key(&chain.ab);
    let (raw_ix_key, raw_ix_row) = snap
        .scan(&ix::TABLE_EDGE, b"")
        .into_iter()
        .find(|(k, _)| k.ends_with(&encoded_ab))
        .expect("graph edge index entry exists");
    let copied_entry: ix::EdgeEntry = postcard::from_bytes(&raw_ix_row.body).expect("EdgeEntry");
    let raw_row_key = RowKey::new(ix::TABLE_ROW, encoded_ab);
    let copied_row_entries: ix::RowEntries =
        postcard::from_bytes(&snap.get(&raw_row_key).expect("RowEntries").body)
            .expect("RowEntries decodes");
    let before_ix: Vec<(Vec<u8>, Vec<u8>)> = snap
        .scan(&ix::TABLE_EDGE, b"")
        .into_iter()
        .map(|(k, r)| (k, r.body))
        .collect();

    let forge_args = ForgeIndexArgs {
        key: RowKey::new(ix::TABLE_EDGE, raw_ix_key),
        entry: copied_entry,
    };

    // 1. Second pack (even declaring its own TABLE_EDGE kind) cannot forge memory.index.graph.edge
    //    for the first pack's edge (alone or beside its own entity).
    assert_eq!(
        refused(lab.call_at(OWNER, ATTACK_FORGE_INDEX, &forge_args, place)).word,
        NOT_YOUR_TABLE
    );
    assert_eq!(
        refused(lab.call_at(OWNER, ATTACK_FORGE_BESIDE_OWN, &forge_args, place)).word,
        NOT_YOUR_TABLE
    );

    // 2. Second pack cannot forge memory.index.row for the first pack's edge.
    assert_eq!(
        refused(lab.call_at(
            OWNER,
            ATTACK_FORGE_ROW_ENTRIES,
            &ForgeRowArgs {
                key: raw_row_key,
                entries: copied_row_entries,
            },
            place,
        ))
        .word,
        NOT_YOUR_TABLE
    );

    // 3. Second pack cannot archive the first pack's edge (even when called by the Owner).
    assert_eq!(
        refused(lab.call_at(OWNER, ATTACK_ARCHIVE_THEIRS, &chain.ab, place)).word,
        NOT_YOUR_TABLE
    );

    // 4. Second pack cannot put memory.index.graph.edge for an undeclared / unowned row.
    assert_eq!(
        refused(lab.call_at(OWNER, ATTACK_UNOWNED_INDEX, &(), place)).word,
        NOT_YOUR_TABLE
    );

    // 5. Second pack cannot put TABLE_COUNT even beside its own valid put_edge_in_batch.
    assert_eq!(
        refused(lab.call_at(OWNER, ATTACK_TABLE_COUNT, &(), place)).word,
        NOT_YOUR_TABLE
    );

    // 6. Memory's own KIND_EDGE, delete mark, and erase mark stay refused (TRIAL[gate-g5-12]).
    for which in [
        MemoryOwnKind::Edge,
        MemoryOwnKind::DeleteMark,
        MemoryOwnKind::EraseMark,
    ] {
        assert_eq!(
            refused(lab.call_at(
                OWNER,
                ATTACK_MEMORY_OWN_KIND,
                &(which, chain.ab.clone()),
                place
            ))
            .word,
            NOT_YOUR_TABLE
        );
    }

    // 7. Plain-table pack cannot write graph index entries for its plain row or archive an edge.
    assert_eq!(
        refused(lab.call_at(OWNER, PLAIN_FORGE_INDEX, &(), place)).word,
        NOT_YOUR_TABLE
    );
    assert_eq!(
        refused(lab.call_at(OWNER, PLAIN_ARCHIVE_THEIRS, &chain.ab, place)).word,
        NOT_YOUR_TABLE
    );

    // 8. Even the owning pack cannot draft a TABLE_EDGE row by hand or attach forged index entries
    //    beside its own put_edge_in_batch (`gate.not_memorys_move`).
    assert_eq!(
        refused(lab.call_at(OWNER, DRAFT_EDGE_BY_HAND, &(chain.a, chain.c), place)).word,
        NOT_MEMORYS_MOVE
    );
    assert_eq!(
        refused(lab.call_at(OWNER, FORGE_OWN_EDGE_INDEX, &(chain.a, chain.c), place)).word,
        NOT_MEMORYS_MOVE
    );

    // None of the refused attacks changed memory.index.graph.edge.
    let after_ix: Vec<(Vec<u8>, Vec<u8>)> = lab
        .rows()
        .scan(&ix::TABLE_EDGE, b"")
        .into_iter()
        .map(|(k, r)| (k, r.body))
        .collect();
    assert_eq!(after_ix, before_ix);
}

#[test]
fn archiving_deleting_and_erasing_edges_removes_graph_index_entries() {
    let mut lab = Lab::with_packs(vec![graph_pack()]);
    let place = world("cleanup");

    let chain: ChainOut = decode(&done(lab.call_at(OWNER, PUT_CHAIN, &"clean", place)).0);
    assert_eq!(
        ids_of(&walk_at(&mut lab, OWNER, place, &[chain.a.0], 2)),
        BTreeSet::from([chain.a.0, chain.b.0, chain.c.0])
    );

    // 1. Archive edge B -> C: removes its graph index entries; 2-hop walk no longer reaches C.
    done(lab.call_at(OWNER, ARCHIVE_EDGE, &chain.bc, place));
    assert_eq!(graph_index_entries_for(&lab, &chain.bc), 0);
    assert!(!row_index_entry_for(&lab, &chain.bc));
    assert_eq!(
        ids_of(&walk_at(&mut lab, OWNER, place, &[chain.a.0], 2)),
        BTreeSet::from([chain.a.0, chain.b.0]),
        "archived edge is no longer traversed"
    );

    // Restore edge B -> C and drain WORK_INDEX_OWED: graph index returns and walk reaches C again.
    done(lab.call_at(OWNER, RESTORE_EDGE, &chain.bc, place));
    lab.rest();
    assert_eq!(graph_index_entries_for(&lab, &chain.bc), 2);
    assert_eq!(
        ids_of(&walk_at(&mut lab, OWNER, place, &[chain.a.0], 2)),
        BTreeSet::from([chain.a.0, chain.b.0, chain.c.0])
    );

    // 2. Pack delete (`delete_own_kind`) on edge B -> C: removes its graph index entries.
    done(lab.call_at(OWNER, DELETE_EDGE, &chain.bc, place));
    assert_eq!(graph_index_entries_for(&lab, &chain.bc), 0);
    assert!(!row_index_entry_for(&lab, &chain.bc));
    assert_eq!(
        ids_of(&walk_at(&mut lab, OWNER, place, &[chain.a.0], 2)),
        BTreeSet::from([chain.a.0, chain.b.0])
    );

    // 3. Core `memory.erase` on edge A -> B: removes its graph index entries.
    let erase_ab = lab.call_at(OWNER, ERASE, &chain.ab, place);
    lab.settled(erase_ab);
    lab.rest();
    assert_eq!(graph_index_entries_for(&lab, &chain.ab), 0);
    assert!(!row_index_entry_for(&lab, &chain.ab));
    assert_eq!(
        ids_of(&walk_at(&mut lab, OWNER, place, &[chain.a.0], 2)),
        BTreeSet::from([chain.a.0]),
        "erased edge is no longer traversed"
    );

    // 4. Core `memory.erase` on an endpoint entity cascades to its edge and graph index entries.
    let d: EntityId = decode(
        &done(lab.call_at(
            OWNER,
            PUT_NODE,
            &NodeArgs {
                origin: "clean:d".into(),
                label: "D".into(),
                level: level::PRIVATE,
            },
            place,
        ))
        .0,
    );
    let (e, de): (EntityId, RowKey) = decode(
        &done(lab.call_at(
            OWNER,
            PUT_NODE_AND_EDGE,
            &NodeAndEdgeArgs {
                from: d,
                to_origin: "clean:e".into(),
                to_label: "E".into(),
                weight: 1.0,
                level: level::PRIVATE,
            },
            place,
        ))
        .0,
    );
    assert_eq!(graph_index_entries_for(&lab, &de), 2);
    assert_eq!(
        ids_of(&walk_at(&mut lab, OWNER, place, &[d.0], 1)),
        BTreeSet::from([d.0, e.0])
    );

    let erase_e = lab.call_at(OWNER, ERASE, &entity_key(e), place);
    lab.settled(erase_e);
    lab.rest();
    assert!(
        lab.rows().get(&de).is_none(),
        "edge erased with its endpoint"
    );
    assert_eq!(graph_index_entries_for(&lab, &de), 0);
    assert!(!row_index_entry_for(&lab, &de));
    assert_eq!(
        ids_of(&walk_at(&mut lab, OWNER, place, &[d.0], 1)),
        BTreeSet::from([d.0]),
        "erasing endpoint entity removes its edge from graph_walk"
    );
}
