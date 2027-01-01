//! End-to-end tests for `WrittenApart::BothStand` rows through the Gate's own entries (`call`,
//! `receive`, `exchange_until_quiet`) — never calling merge functions directly.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_checkin::classes::REVERSIBLE_WORK;
use core_decls::grant::powers;
use core_gate::core_body::part_a::memory::{
    DELETE, DocumentEditForm, EDIT_DOCUMENT, ERASE, PUT_ENTITY, PUT_RECORD, PutEntityInput,
    PutRecordInput, READ_DOCUMENT, REDACT, Redaction, SEARCH, SearchHit, SearchQuery,
};
use core_gate::core_body::part_b::replica_versions::{
    SETTLE_VERSIONS, SettleVersionsArgs, SettleVersionsDone, VERSIONS_BESIDE, VersionsBesideArgs,
    VersionsBesideSeen,
};
use core_gate::receive::exchange_until_quiet;
use core_gate::{CallAnswer, Gate};
use core_machine::MachineId;
use core_pack_api::{
    Access, ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration,
    EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version,
};
use core_replica::versions_beside::{
    TABLE_VERSION_BESIDE, TABLE_VERSIONS_SEEN, VersionId, erased_with, is_versions_beside_table,
    seen_key,
};
use core_rows::memory::{Source, TABLE_ENTITY, TABLE_RECORD};
use core_rows::scope::{Place, level};
use core_rows::store::{Batch, Draft, KindDecl, ReaderRule, RowKey, Shape, View};
use core_store::ReadTrace;
use laboratory::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

const PACK_NAME: Name = Name::new("bstand");
const KIND_BOTH: Name = Name::new("bstand.note");
const TABLE_BOTH: Name = Name::new("bstand.note");
const KIND_PLAIN: Name = Name::new("bstand.plain");
const TABLE_PLAIN: Name = Name::new("bstand.plain");
const KIND_ENTITY_BOTH: Name = Name::new("bstand.card");
const KIND_ENTITY_LATER: Name = Name::new("bstand.card_later");
const KIND_SRC_RECORD: Name = Name::new("bstand.source_rec");

const VERB_WRITE: Name = Name::new("bstand.write");
const VERB_READ: Name = Name::new("bstand.read");
const VERB_DELETE: Name = Name::new("bstand.delete");
const VERB_WRITE_PLAIN: Name = Name::new("bstand.write_plain");
const VERB_READ_PLAIN: Name = Name::new("bstand.read_plain");
const VERB_WRITE_BLOB: Name = Name::new("bstand.write_blob");

const EFF_NOTES: Name = Name::new("bstand.notes");

#[derive(Clone, Debug, Serialize, Deserialize)]
struct WriteArgs {
    id: String,
    text: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct WriteBlobArgs {
    id: String,
    text: String,
    blob: Vec<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct KeyArgs {
    id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct ReadOut {
    text: Option<String>,
}

fn note_key(id: &str) -> RowKey {
    RowKey::new(TABLE_BOTH, id.as_bytes().to_vec())
}

fn plain_key(id: &str) -> RowKey {
    RowKey::new(TABLE_PLAIN, id.as_bytes().to_vec())
}

fn test_world(tag: &str) -> Place {
    Place::whole_world(Id::of(Purpose::new("test.bstand.world"), &[tag.as_bytes()]))
}

struct BothStandPackBody(Pin);

impl CompiledBody for BothStandPackBody {
    fn pin(&self) -> Pin {
        self.0.clone()
    }

    fn call(
        &self,
        verb: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        _core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let bad = || Refusal::new(Name::new("bstand.bad_input"), "bad input");
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| bad())?;
        let args = &frame.args;
        if *verb == VERB_WRITE {
            let a: WriteArgs = postcard::from_bytes(args).map_err(|_| bad())?;
            let key = note_key(&a.id);
            let _ = view.get(&key);
            let batch = Batch::new().put(Draft::new(key, KIND_BOTH, cx.place, a.text.into_bytes()));
            return Ok(Answer {
                batch,
                ..Answer::default()
            });
        }
        if *verb == VERB_READ {
            let a: KeyArgs = postcard::from_bytes(args).map_err(|_| bad())?;
            let text = view
                .get(&note_key(&a.id))
                .map(|r| String::from_utf8(r.body).unwrap());
            return Ok(Answer {
                output: postcard::to_allocvec(&ReadOut { text }).unwrap(),
                ..Answer::default()
            });
        }
        if *verb == VERB_DELETE {
            let a: KeyArgs = postcard::from_bytes(args).map_err(|_| bad())?;
            let key = note_key(&a.id);
            let _ = view.get(&key);
            let batch = Batch::new().delete(key);
            return Ok(Answer {
                batch,
                ..Answer::default()
            });
        }
        if *verb == VERB_WRITE_PLAIN {
            let a: WriteArgs = postcard::from_bytes(args).map_err(|_| bad())?;
            let key = plain_key(&a.id);
            let _ = view.get(&key);
            let batch =
                Batch::new().put(Draft::new(key, KIND_PLAIN, cx.place, a.text.into_bytes()));
            return Ok(Answer {
                batch,
                ..Answer::default()
            });
        }
        if *verb == VERB_READ_PLAIN {
            let a: KeyArgs = postcard::from_bytes(args).map_err(|_| bad())?;
            let text = view
                .get(&plain_key(&a.id))
                .map(|r| String::from_utf8(r.body).unwrap());
            return Ok(Answer {
                output: postcard::to_allocvec(&ReadOut { text }).unwrap(),
                ..Answer::default()
            });
        }
        if *verb == VERB_WRITE_BLOB {
            let a: WriteBlobArgs = postcard::from_bytes(args).map_err(|_| bad())?;
            let key = note_key(&a.id);
            let _ = view.get(&key);
            let hash = _core.stage_blob(&a.blob)?;
            let batch = Batch::new()
                .put(Draft::new(
                    key.clone(),
                    KIND_BOTH,
                    cx.place,
                    a.text.into_bytes(),
                ))
                .use_blob(key, hash);
            return Ok(Answer {
                output: postcard::to_allocvec(&hash).unwrap(),
                batch,
                ..Answer::default()
            });
        }
        Err(bad())
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn both_stand_pack() -> Pack {
    let mut d = Declaration::new(PACK_NAME, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: EFF_NOTES,
        guarded: false,
    }];
    d.kinds = vec![
        KindDecl::new(KIND_BOTH, TABLE_BOTH, Shape::Table)
            .read_by(ReaderRule::AnyoneInThePlace)
            .both_stand(),
        KindDecl::new(KIND_PLAIN, TABLE_PLAIN, Shape::Table).read_by(ReaderRule::AnyoneInThePlace),
        KindDecl::new(
            KIND_ENTITY_BOTH,
            TABLE_ENTITY,
            Shape::Entity { document: None },
        )
        .both_stand(),
        KindDecl::new(
            KIND_ENTITY_LATER,
            TABLE_ENTITY,
            Shape::Entity { document: None },
        ),
        KindDecl::new(KIND_SRC_RECORD, TABLE_RECORD, Shape::Record),
    ];
    let f = Name::new("bstand.form");
    let write_decl = |name: Name| VerbDecl {
        access: Access::Write {
            class: REVERSIBLE_WORK,
            undo: Undo::ByVerb { verb: name.clone() },
        },
        effects: vec![EFF_NOTES],
        ..VerbDecl::read(name, f.clone(), f.clone())
    };
    d.verbs = vec![
        write_decl(VERB_WRITE),
        VerbDecl::read(VERB_READ, f.clone(), f.clone()),
        write_decl(VERB_DELETE),
        write_decl(VERB_WRITE_PLAIN),
        VerbDecl::read(VERB_READ_PLAIN, f.clone(), f.clone()),
        write_decl(VERB_WRITE_BLOB),
    ];
    let body = Arc::new(BothStandPackBody(d.pin()));
    Pack(d, body)
}

fn read_note_on_lab(
    lab: &mut Lab,
    who: Option<&Device>,
    id: &str,
    place: Place,
) -> (Option<String>, core_gate::Receipt) {
    let (bytes, receipt) = done(lab.call_at(who, VERB_READ, &KeyArgs { id: id.into() }, place));
    let out: ReadOut = decode(&bytes);
    (out.text, receipt)
}

fn read_note_on_peer(
    lab: &mut Lab,
    peer: &mut Gate,
    who: Option<&Device>,
    id: &str,
    place: Place,
) -> (Option<String>, core_gate::Receipt) {
    let (bytes, receipt) =
        done(lab.call_on_peer_at(peer, who, VERB_READ, &KeyArgs { id: id.into() }, place));
    let out: ReadOut = decode(&bytes);
    (out.text, receipt)
}

fn list_versions_on_lab(
    lab: &mut Lab,
    who: Option<&Device>,
    row: Option<RowKey>,
    place: Place,
) -> VersionsBesideSeen {
    let (bytes, _) = done(lab.call_at(who, VERSIONS_BESIDE, &VersionsBesideArgs { row }, place));
    decode(&bytes)
}

fn list_versions_on_peer(
    lab: &mut Lab,
    peer: &mut Gate,
    who: Option<&Device>,
    row: Option<RowKey>,
    place: Place,
) -> VersionsBesideSeen {
    let (bytes, _) = done(lab.call_on_peer_at(
        peer,
        who,
        VERSIONS_BESIDE,
        &VersionsBesideArgs { row },
        place,
    ));
    decode(&bytes)
}

#[test]
fn versions_beside_stand() {
    let pack = both_stand_pack();
    let mut lab = Lab::open(Rooting::Rooted, vec![pack.clone()]);
    let place = test_world("shared");

    // Pair machine B (with pack), C (on disk, with pack), D (with pack), and E (WITHOUT pack).
    let mut b = lab.pair_in_full_with_packs(&[pack.clone()]);
    let c_dir = tempfile::tempdir().unwrap();
    let mut c = lab.pair_in_full_in_folder(&c_dir, &[pack.clone()]);
    let mut d = lab.pair_in_full_with_packs(&[pack.clone()]);
    let mut e_no_pack = lab.pair_in_full();

    let mid_a = lab.machine();
    let mid_b = MachineId(b.machine());
    let mid_c = MachineId(c.machine());
    let mid_d = MachineId(d.machine());
    let mid_e = MachineId(e_no_pack.machine());

    // Agent Bob named on machine B, holding ONLY the pack's verbs + memory.read (NO memory.write!).
    let bob = lab.let_in_agent_on(
        "Bob",
        &[
            VERB_WRITE,
            VERB_READ,
            VERB_DELETE,
            VERB_WRITE_PLAIN,
            VERB_READ_PLAIN,
            powers::READ,
        ],
        mid_b,
    );

    // Bring all machines into step with each other.
    for _ in 0..2 {
        let t = lab.next();
        assert!(exchange_until_quiet(&mut lab.gate, &mut b, t, 12).quiet);
        let t = lab.next();
        assert!(exchange_until_quiet(&mut lab.gate, &mut c, t, 12).quiet);
        let t = lab.next();
        assert!(exchange_until_quiet(&mut lab.gate, &mut d, t, 12).quiet);
        // Sync vault log and machine records to E without sending the pack catalogue,
        // so E does NOT hold the kind's declaration (`e_no_pack.tables.kinds.get(&KIND_BOTH)` is None).
        let t = lab.next();
        let to_e: Vec<Vec<u8>> = lab
            .gate
            .units_for(mid_e, t)
            .into_iter()
            .filter(|raw| {
                !matches!(
                    core_replica::decode(raw),
                    Ok(core_replica::Unit::Catalogue(_))
                )
            })
            .collect();
        let rep = e_no_pack.receive(mid_a, to_e, t);
        assert!(rep.refused.is_empty(), "{:?}", rep.refused);
    }
    assert!(
        e_no_pack.tables.kinds.get(&KIND_BOTH).is_none(),
        "machine E must not hold bstand.note's declaration"
    );

    // -----------------------------------------------------------------------------------------
    // 1. MUST PROVE #1: Owner on A and agent on B change one BothStand row apart; both see later
    //    content + receipt mark + full version list; agent settles keeping EARLIER; after exchange
    //    both read the earlier one attributed to its first writer, with nothing beside.
    // -----------------------------------------------------------------------------------------
    let r1 = note_key("r1");
    done(lab.call_at(
        OWNER,
        VERB_WRITE,
        &WriteArgs {
            id: "r1".into(),
            text: "owner-earlier".into(),
        },
        place,
    ));
    let _ = lab.next();
    done(lab.call_on_peer_at(
        &mut b,
        Some(&bob),
        VERB_WRITE,
        &WriteArgs {
            id: "r1".into(),
            text: "agent-later".into(),
        },
        place,
    ));

    let t = lab.next();
    assert!(exchange_until_quiet(&mut lab.gate, &mut b, t, 12).quiet);

    let (a_text, a_rcpt) = read_note_on_lab(&mut lab, OWNER, "r1", place);
    let (b_text, b_rcpt) = read_note_on_peer(&mut lab, &mut b, Some(&bob), "r1", place);
    assert_eq!(a_text.as_deref(), Some("agent-later"));
    assert_eq!(b_text.as_deref(), Some("agent-later"));
    assert_eq!(a_rcpt.versions_beside, vec![r1.clone()]);
    assert_eq!(b_rcpt.versions_beside, vec![r1.clone()]);

    let a_list = list_versions_on_lab(&mut lab, OWNER, None, place);
    let b_list = list_versions_on_peer(&mut lab, &mut b, Some(&bob), None, place);
    assert_eq!(a_list, b_list);
    assert_eq!(a_list.rows.len(), 1);
    let row_v = &a_list.rows[0];
    assert_eq!(row_v.key, r1);
    assert_eq!(row_v.kind, KIND_BOTH);
    assert!(!row_v.deleted);
    assert_eq!(row_v.versions.len(), 2);
    assert!(row_v.versions[0].at_key);
    assert_eq!(row_v.versions[0].body, b"agent-later");
    assert_eq!(row_v.versions[0].who, bob.person.0);
    assert_eq!(row_v.versions[0].machine, mid_b.0);
    assert!(!row_v.versions[1].at_key);
    assert_eq!(row_v.versions[1].body, b"owner-earlier");
    assert_eq!(row_v.versions[1].who, lab.owner.0);
    assert_eq!(row_v.versions[1].machine, mid_a.0);
    assert!(row_v.versions[1].moment < row_v.versions[0].moment);

    let later_id = row_v.versions[0].id;
    let earlier_id = row_v.versions[1].id;

    // Agent Bob (NO memory.write, ONLY pack write verb!) settles by keeping the EARLIER one.
    let settle_ans = lab.call_on_peer_at(
        &mut b,
        Some(&bob),
        SETTLE_VERSIONS,
        &SettleVersionsArgs {
            row: r1.clone(),
            keep: Some(earlier_id),
            let_go: vec![later_id],
        },
        place,
    );
    let (settle_bytes, _) = match settle_ans {
        CallAnswer::Done { output, receipt } => (output, receipt),
        other => panic!("agent settle must succeed immediately without waiting: {other:?}"),
    };
    let settled: SettleVersionsDone = decode(&settle_bytes);
    assert_eq!(settled.row, r1);
    assert!(settled.kept.is_some());
    assert_eq!(settled.remaining_beside, 0);

    let t = lab.next();
    assert!(exchange_until_quiet(&mut b, &mut lab.gate, t, 12).quiet);

    let (a_text2, a_rcpt2) = read_note_on_lab(&mut lab, OWNER, "r1", place);
    let (b_text2, b_rcpt2) = read_note_on_peer(&mut lab, &mut b, Some(&bob), "r1", place);
    assert_eq!(a_text2.as_deref(), Some("owner-earlier"));
    assert_eq!(b_text2.as_deref(), Some("owner-earlier"));
    assert!(a_rcpt2.versions_beside.is_empty());
    assert!(b_rcpt2.versions_beside.is_empty());
    let json_clean = serde_json::to_string(&a_rcpt2).unwrap();
    assert!(
        !json_clean.contains("versions_beside"),
        "empty versions_beside omitted from JSON"
    );
    assert_eq!(
        lab.gate.store.snapshot().get(&r1).unwrap().stamp.who,
        lab.owner.0
    );
    assert_eq!(b.store.snapshot().get(&r1).unwrap().stamp.who, lab.owner.0);
    assert!(
        list_versions_on_lab(&mut lab, OWNER, Some(r1.clone()), place)
            .rows
            .is_empty()
    );
    assert!(
        list_versions_on_peer(&mut lab, &mut b, Some(&bob), Some(r1.clone()), place)
            .rows
            .is_empty()
    );

    // -----------------------------------------------------------------------------------------
    // 2. MUST PROVE #2: A makes 2 changes in a row, B makes 1; C takes A then B; D takes B then A
    //    then A again; all 4 agree with EXACTLY 2 versions; C closed & reopened from log agrees;
    //    a change made after machines met leaves no version beside.
    // -----------------------------------------------------------------------------------------
    let r2 = note_key("r2");
    done(lab.call_at(
        OWNER,
        VERB_WRITE,
        &WriteArgs {
            id: "r2".into(),
            text: "a-step-1".into(),
        },
        place,
    ));
    done(lab.call_at(
        OWNER,
        VERB_WRITE,
        &WriteArgs {
            id: "r2".into(),
            text: "a-step-2".into(),
        },
        place,
    ));
    let _ = lab.next();
    done(lab.call_on_peer_at(
        &mut b,
        Some(&bob),
        VERB_WRITE,
        &WriteArgs {
            id: "r2".into(),
            text: "b-only".into(),
        },
        place,
    ));

    // C takes in A then B.
    let t = lab.next();
    let units_a_for_c = lab.gate.units_for(mid_c, t);
    let rep_ca = c.receive(mid_a, units_a_for_c, t);
    assert!(rep_ca.refused.is_empty(), "{:?}", rep_ca.refused);
    let t = lab.next();
    let units_b_for_c = b.units_for(mid_c, t);
    let rep_cb = c.receive(mid_b, units_b_for_c, t);
    assert!(rep_cb.refused.is_empty(), "{:?}", rep_cb.refused);

    // D takes in B then A, and A a SECOND time.
    let t = lab.next();
    let units_b_for_d = b.units_for(mid_d, t);
    let rep_db = d.receive(mid_b, units_b_for_d, t);
    assert!(rep_db.refused.is_empty(), "{:?}", rep_db.refused);
    let t = lab.next();
    let units_a_for_d = lab.gate.units_for(mid_d, t);
    let rep_da1 = d.receive(mid_a, units_a_for_d.clone(), t);
    assert!(rep_da1.refused.is_empty(), "{:?}", rep_da1.refused);
    let t = lab.next();
    let rep_da2 = d.receive(mid_a, units_a_for_d, t);
    assert!(rep_da2.refused.is_empty(), "{:?}", rep_da2.refused);

    // Machine E (no declaration of bstand.note!) takes A's pre-merge unit and B's pre-merge unit separately.
    let t = lab.next();
    let units_a_for_e: Vec<Vec<u8>> = lab
        .gate
        .units_for(mid_e, t)
        .into_iter()
        .filter(|raw| {
            !matches!(
                core_replica::decode(raw),
                Ok(core_replica::Unit::Catalogue(_))
            )
        })
        .collect();
    let rep_ea = e_no_pack.receive(mid_a, units_a_for_e, t);
    assert!(rep_ea.refused.is_empty(), "{:?}", rep_ea.refused);
    let t = lab.next();
    let units_b_for_e: Vec<Vec<u8>> = b
        .units_for(mid_e, t)
        .into_iter()
        .filter(|raw| {
            !matches!(
                core_replica::decode(raw),
                Ok(core_replica::Unit::Catalogue(_))
            )
        })
        .collect();
    let rep_eb = e_no_pack.receive(mid_b, units_b_for_e, t);
    assert!(rep_eb.refused.is_empty(), "{:?}", rep_eb.refused);

    // A and B also exchange with each other.
    let t = lab.next();
    assert!(exchange_until_quiet(&mut lab.gate, &mut b, t, 12).quiet);

    // All four give the exact same read, receipt mark, and list with EXACTLY TWO versions.
    let (ra, rca) = read_note_on_lab(&mut lab, OWNER, "r2", place);
    let (rb, rcb) = read_note_on_peer(&mut lab, &mut b, OWNER, "r2", place);
    let (rc, rcc) = read_note_on_peer(&mut lab, &mut c, OWNER, "r2", place);
    let (rd, rcd) = read_note_on_peer(&mut lab, &mut d, OWNER, "r2", place);
    assert_eq!(ra.as_deref(), Some("b-only"));
    assert_eq!(rb, ra);
    assert_eq!(rc, ra);
    assert_eq!(rd, ra);
    assert_eq!(rca.versions_beside, vec![r2.clone()]);
    assert_eq!(rcb.versions_beside, vec![r2.clone()]);
    assert_eq!(rcc.versions_beside, vec![r2.clone()]);
    assert_eq!(rcd.versions_beside, vec![r2.clone()]);

    let la = list_versions_on_lab(&mut lab, OWNER, Some(r2.clone()), place);
    let lb = list_versions_on_peer(&mut lab, &mut b, OWNER, Some(r2.clone()), place);
    let lc = list_versions_on_peer(&mut lab, &mut c, OWNER, Some(r2.clone()), place);
    let ld = list_versions_on_peer(&mut lab, &mut d, OWNER, Some(r2.clone()), place);
    assert_eq!(la, lb);
    assert_eq!(la, lc);
    assert_eq!(la, ld);
    assert_eq!(la.rows.len(), 1);
    assert_eq!(
        la.rows[0].versions.len(),
        2,
        "must have exactly TWO versions, not three"
    );
    assert_eq!(la.rows[0].versions[0].body, b"b-only");
    assert_eq!(la.rows[0].versions[1].body, b"a-step-2");

    // Close C, reopen from disk (refolding its log), and verify it gives the exact same read & list.
    c.keystore.save().unwrap();
    drop(c);
    let t = lab.next();
    let mut c_reopened = reopen_peer_in_folder(&c_dir, &[pack.clone()], t);
    let (rc2, rcc2) = read_note_on_peer(&mut lab, &mut c_reopened, OWNER, "r2", place);
    let lc2 = list_versions_on_peer(&mut lab, &mut c_reopened, OWNER, Some(r2.clone()), place);
    assert_eq!(rc2.as_deref(), Some("b-only"));
    assert_eq!(rcc2.versions_beside, vec![r2.clone()]);
    assert_eq!(lc2, la);

    // A change made AFTER the machines met leaves no version beside.
    done(lab.call_at(
        OWNER,
        VERB_WRITE,
        &WriteArgs {
            id: "r1".into(),
            text: "after-meeting".into(),
        },
        place,
    ));
    let t = lab.next();
    assert!(exchange_until_quiet(&mut lab.gate, &mut b, t, 12).quiet);
    let (a_after, a_after_r) = read_note_on_lab(&mut lab, OWNER, "r1", place);
    let (b_after, b_after_r) = read_note_on_peer(&mut lab, &mut b, OWNER, "r1", place);
    assert_eq!(a_after.as_deref(), Some("after-meeting"));
    assert_eq!(b_after.as_deref(), Some("after-meeting"));
    assert!(a_after_r.versions_beside.is_empty());
    assert!(b_after_r.versions_beside.is_empty());
    assert!(
        list_versions_on_lab(&mut lab, OWNER, Some(r1.clone()), place)
            .rows
            .is_empty()
    );
    assert!(
        list_versions_on_peer(&mut lab, &mut b, OWNER, Some(r1.clone()), place)
            .rows
            .is_empty()
    );

    // -----------------------------------------------------------------------------------------
    // 3. MUST PROVE #3: Control kind (declares nothing) merges as today; machine E without the
    //    pack declaration merges BothStand rows by the rule the unit carries.
    // -----------------------------------------------------------------------------------------
    let p1 = plain_key("p1");
    done(lab.call_at(
        OWNER,
        VERB_WRITE_PLAIN,
        &WriteArgs {
            id: "p1".into(),
            text: "plain-a".into(),
        },
        place,
    ));
    let _ = lab.next();
    done(lab.call_on_peer_at(
        &mut b,
        Some(&bob),
        VERB_WRITE_PLAIN,
        &WriteArgs {
            id: "p1".into(),
            text: "plain-b".into(),
        },
        place,
    ));
    let t = lab.next();
    assert!(exchange_until_quiet(&mut lab.gate, &mut b, t, 12).quiet);
    let (pa_bytes, pa_rcpt) =
        done(lab.call_at(OWNER, VERB_READ_PLAIN, &KeyArgs { id: "p1".into() }, place));
    let (pb_bytes, pb_rcpt) = done(lab.call_on_peer_at(
        &mut b,
        Some(&bob),
        VERB_READ_PLAIN,
        &KeyArgs { id: "p1".into() },
        place,
    ));
    assert_eq!(
        decode::<ReadOut>(&pa_bytes).text.as_deref(),
        Some("plain-b")
    );
    assert_eq!(
        decode::<ReadOut>(&pb_bytes).text.as_deref(),
        Some("plain-b")
    );
    assert!(pa_rcpt.versions_beside.is_empty());
    assert!(pb_rcpt.versions_beside.is_empty());
    assert!(
        list_versions_on_lab(&mut lab, OWNER, Some(p1.clone()), place)
            .rows
            .is_empty()
    );
    assert!(
        list_versions_on_peer(&mut lab, &mut b, OWNER, Some(p1), place)
            .rows
            .is_empty()
    );

    // Machine E has NO declaration of `bstand.note` — still merged A and B by the unit's carried rule!
    assert!(e_no_pack.tables.kinds.get(&KIND_BOTH).is_none());
    let le = list_versions_on_peer(&mut lab, &mut e_no_pack, OWNER, Some(r2.clone()), place);
    assert_eq!(
        le, la,
        "machine without kind declaration must merge by the carried BothStand rule"
    );

    // -----------------------------------------------------------------------------------------
    // 4. BINDING DESIGN RULING (TO-THE-OPERATOR-20261223-1141):
    //    Delete on A and edit on B apart -> after exchange both read the row as deleted, both
    //    list B's edit words in `replica.versions_beside`, and a settle keeping B's edit makes
    //    the row stand again on both machines! Also test letting go an edit beside a delete.
    // -----------------------------------------------------------------------------------------
    let r_del = note_key("r-del");
    done(lab.call_at(
        OWNER,
        VERB_WRITE,
        &WriteArgs {
            id: "r-del".into(),
            text: "before-delete".into(),
        },
        place,
    ));
    let t = lab.next();
    assert!(exchange_until_quiet(&mut lab.gate, &mut b, t, 12).quiet);

    // Apart: Owner on A deletes; Agent Bob on B edits.
    done(lab.call_at(OWNER, VERB_DELETE, &KeyArgs { id: "r-del".into() }, place));
    let _ = lab.next();
    done(lab.call_on_peer_at(
        &mut b,
        Some(&bob),
        VERB_WRITE,
        &WriteArgs {
            id: "r-del".into(),
            text: "b-unseen-edit".into(),
        },
        place,
    ));

    let t = lab.next();
    assert!(exchange_until_quiet(&mut lab.gate, &mut b, t, 12).quiet);

    // Both machines read the row as DELETED, and BOTH list B's unseen edit in replica.versions_beside.
    let (da, _) = read_note_on_lab(&mut lab, OWNER, "r-del", place);
    let (db, _) = read_note_on_peer(&mut lab, &mut b, Some(&bob), "r-del", place);
    assert_eq!(da, None, "hard delete outranks on A");
    assert_eq!(db, None, "hard delete outranks on B");

    let dla = list_versions_on_lab(&mut lab, OWNER, Some(r_del.clone()), place);
    let dlb = list_versions_on_peer(&mut lab, &mut b, Some(&bob), Some(r_del.clone()), place);
    assert_eq!(dla, dlb);
    assert_eq!(dla.rows.len(), 1);
    assert!(dla.rows[0].deleted);
    assert_eq!(dla.rows[0].versions.len(), 1);
    assert!(!dla.rows[0].versions[0].at_key);
    assert_eq!(dla.rows[0].versions[0].body, b"b-unseen-edit");
    assert_eq!(dla.rows[0].versions[0].who, bob.person.0);
    assert_eq!(dla.rows[0].versions[0].machine, mid_b.0);

    // Settle keeping B's edit makes the row STAND AGAIN on both machines!
    let b_edit_id = dla.rows[0].versions[0].id;
    let bring_back = lab.call_on_peer_at(
        &mut b,
        Some(&bob),
        SETTLE_VERSIONS,
        &SettleVersionsArgs {
            row: r_del.clone(),
            keep: Some(b_edit_id),
            let_go: Vec::new(),
        },
        place,
    );
    done(bring_back);

    let t = lab.next();
    assert!(exchange_until_quiet(&mut b, &mut lab.gate, t, 12).quiet);

    let (ra_back, rca_back) = read_note_on_lab(&mut lab, OWNER, "r-del", place);
    let (rb_back, rcb_back) = read_note_on_peer(&mut lab, &mut b, Some(&bob), "r-del", place);
    assert_eq!(ra_back.as_deref(), Some("b-unseen-edit"));
    assert_eq!(rb_back.as_deref(), Some("b-unseen-edit"));
    assert!(rca_back.versions_beside.is_empty());
    assert!(rcb_back.versions_beside.is_empty());
    assert_eq!(
        lab.gate.store.snapshot().get(&r_del).unwrap().stamp.who,
        bob.person.0
    );
    assert_eq!(
        b.store.snapshot().get(&r_del).unwrap().stamp.who,
        bob.person.0
    );
    assert!(
        list_versions_on_lab(&mut lab, OWNER, Some(r_del.clone()), place)
            .rows
            .is_empty()
    );
    assert!(
        list_versions_on_peer(&mut lab, &mut b, Some(&bob), Some(r_del.clone()), place)
            .rows
            .is_empty()
    );

    // Delete on A vs edit on B again, then settle by letting B's edit go (keeping deleted).
    done(lab.call_at(OWNER, VERB_DELETE, &KeyArgs { id: "r-del".into() }, place));
    let _ = lab.next();
    done(lab.call_on_peer_at(
        &mut b,
        Some(&bob),
        VERB_WRITE,
        &WriteArgs {
            id: "r-del".into(),
            text: "b-let-go".into(),
        },
        place,
    ));
    let t = lab.next();
    assert!(exchange_until_quiet(&mut lab.gate, &mut b, t, 12).quiet);
    let dlist = list_versions_on_lab(&mut lab, OWNER, Some(r_del.clone()), place);
    assert_eq!(dlist.rows.len(), 1);
    let drop_id = dlist.rows[0].versions[0].id;
    done(lab.call_at(
        OWNER,
        SETTLE_VERSIONS,
        &SettleVersionsArgs {
            row: r_del.clone(),
            keep: None,
            let_go: vec![drop_id],
        },
        place,
    ));
    let t = lab.next();
    assert!(exchange_until_quiet(&mut lab.gate, &mut b, t, 12).quiet);
    assert_eq!(read_note_on_lab(&mut lab, OWNER, "r-del", place).0, None);
    assert_eq!(
        read_note_on_peer(&mut lab, &mut b, Some(&bob), "r-del", place).0,
        None
    );
    assert!(
        list_versions_on_lab(&mut lab, OWNER, Some(r_del.clone()), place)
            .rows
            .is_empty()
    );
    assert!(
        list_versions_on_peer(&mut lab, &mut b, Some(&bob), Some(r_del), place)
            .rows
            .is_empty()
    );
}

#[test]
fn concurrent_settles_apart_and_unnamed_arrival_stays_beside() {
    let pack = both_stand_pack();
    let mut lab = Lab::open(Rooting::Rooted, vec![pack.clone()]);
    let place = test_world("settle");
    let mut b = lab.pair_in_full_with_packs(&[pack.clone()]);
    let mut c = lab.pair_in_full_with_packs(&[pack]);
    let t = lab.next();
    assert!(exchange_until_quiet(&mut lab.gate, &mut b, t, 12).quiet);
    let t = lab.next();
    assert!(exchange_until_quiet(&mut lab.gate, &mut c, t, 12).quiet);

    let key = note_key("cs");
    done(lab.call_at(
        OWNER,
        VERB_WRITE,
        &WriteArgs {
            id: "cs".into(),
            text: "x".into(),
        },
        place,
    ));
    let _ = lab.next();
    done(lab.call_on_peer_at(
        &mut b,
        OWNER,
        VERB_WRITE,
        &WriteArgs {
            id: "cs".into(),
            text: "y".into(),
        },
        place,
    ));
    let t = lab.next();
    assert!(exchange_until_quiet(&mut lab.gate, &mut b, t, 12).quiet);

    let list = list_versions_on_lab(&mut lab, OWNER, Some(key.clone()), place);
    let y_id = list.rows[0].versions[0].id;
    let x_id = list.rows[0].versions[1].id;

    // A settles keeping x, B settles keeping y APART -> both are new writes, so both survive!
    done(lab.call_at(
        OWNER,
        SETTLE_VERSIONS,
        &SettleVersionsArgs {
            row: key.clone(),
            keep: Some(x_id),
            let_go: vec![y_id],
        },
        place,
    ));
    let _ = lab.next();
    done(lab.call_on_peer_at(
        &mut b,
        OWNER,
        SETTLE_VERSIONS,
        &SettleVersionsArgs {
            row: key.clone(),
            keep: Some(y_id),
            let_go: vec![x_id],
        },
        place,
    ));
    let t = lab.next();
    assert!(exchange_until_quiet(&mut lab.gate, &mut b, t, 12).quiet);
    let after = list_versions_on_lab(&mut lab, OWNER, Some(key.clone()), place);
    assert_eq!(after.rows.len(), 1);
    assert_eq!(
        after.rows[0].versions.len(),
        2,
        "concurrent settles must both survive"
    );

    // Unnamed version arriving meanwhile (on C) stays beside when settling only the two old ones.
    let key2 = note_key("unnamed");
    done(lab.call_at(
        OWNER,
        VERB_WRITE,
        &WriteArgs {
            id: "unnamed".into(),
            text: "v1".into(),
        },
        place,
    ));
    let _ = lab.next();
    done(lab.call_on_peer_at(
        &mut b,
        OWNER,
        VERB_WRITE,
        &WriteArgs {
            id: "unnamed".into(),
            text: "v2".into(),
        },
        place,
    ));
    let _ = lab.next();
    done(lab.call_on_peer_at(
        &mut c,
        OWNER,
        VERB_WRITE,
        &WriteArgs {
            id: "unnamed".into(),
            text: "v3-arrived".into(),
        },
        place,
    ));
    let t = lab.next();
    assert!(exchange_until_quiet(&mut lab.gate, &mut b, t, 12).quiet);
    let t = lab.next();
    assert!(exchange_until_quiet(&mut lab.gate, &mut c, t, 12).quiet);
    let three = list_versions_on_lab(&mut lab, OWNER, Some(key2.clone()), place);
    assert_eq!(three.rows[0].versions.len(), 3);
    let v3_id = three.rows[0].versions[0].id;
    let v2_id = three.rows[0].versions[1].id;
    let v1_id = three.rows[0].versions[2].id;
    let (res_bytes, _) = done(lab.call_at(
        OWNER,
        SETTLE_VERSIONS,
        &SettleVersionsArgs {
            row: key2.clone(),
            keep: Some(v1_id),
            let_go: vec![v2_id],
        },
        place,
    ));
    let res: SettleVersionsDone = decode(&res_bytes);
    assert_eq!(res.remaining_beside, 1, "unnamed v3 must remain beside");
    let left = list_versions_on_lab(&mut lab, OWNER, Some(key2), place);
    assert_eq!(left.rows[0].versions.len(), 2);
    assert_eq!(left.rows[0].versions[1].id, v3_id);
}

#[test]
fn reader_visibility_unauthorized_settle_and_never_waits() {
    let pack = both_stand_pack();
    let mut lab = Lab::open(Rooting::Rooted, vec![pack.clone()]);
    let p_open = test_world("open-w");
    let p_secret = test_world("secret-w");
    let mut b = lab.pair_in_full_with_packs(&[pack]);
    let mid_b = MachineId(b.machine());

    // Reader Alice has memory.read ONLY at p_open (NOT at p_secret), and NO write power.
    let alice = lab.let_in("Alice", &[]);
    lab.owner(
        core_gate::core_body::part_b::grant::GIVE,
        &core_grant::fold::Give::new(
            alice.holder(),
            None,
            [powers::READ, VERB_READ].into_iter().collect(),
            core_grant::Reach::At(p_open),
            core_decls::grant::GrantKind::Ordinary,
        ),
    );
    // Agent Bob has write power on B AND Owner forces AlwaysAsk on REVERSIBLE_WORK for Bob!
    let bob = lab.let_in_agent_on("Bob", &[VERB_WRITE, VERB_READ, powers::READ], mid_b);
    lab.asks_first(bob.person, true);

    let t = lab.next();
    assert!(exchange_until_quiet(&mut lab.gate, &mut b, t, 12).quiet);

    // Write same key at p_secret on A (earlier) and at p_open on B (later).
    let key = note_key("split-place");
    done(lab.call_at(
        OWNER,
        VERB_WRITE,
        &WriteArgs {
            id: "split-place".into(),
            text: "secret-words".into(),
        },
        p_secret,
    ));
    let _ = lab.next();
    done(lab.call_on_peer_at(
        &mut b,
        OWNER,
        VERB_WRITE,
        &WriteArgs {
            id: "split-place".into(),
            text: "open-words".into(),
        },
        p_open,
    ));
    let t = lab.next();
    assert!(exchange_until_quiet(&mut lab.gate, &mut b, t, 12).quiet);

    // Owner sees BOTH versions and receipt mark.
    let (_, owner_rcpt) = read_note_on_lab(&mut lab, OWNER, "split-place", p_open);
    assert_eq!(owner_rcpt.versions_beside, vec![key.clone()]);
    let owner_list = list_versions_on_lab(&mut lab, OWNER, Some(key.clone()), p_open);
    assert_eq!(owner_list.rows[0].versions.len(), 2);

    // Alice can read p_open, NOT p_secret -> neither mark nor list reveals the p_secret version beside!
    let (alice_text, alice_rcpt) = read_note_on_lab(&mut lab, Some(&alice), "split-place", p_open);
    assert_eq!(alice_text.as_deref(), Some("open-words"));
    assert!(
        alice_rcpt.versions_beside.is_empty(),
        "hidden version beside must not appear in receipt mark"
    );
    assert!(
        list_versions_on_lab(&mut lab, Some(&alice), Some(key.clone()), p_open)
            .rows
            .is_empty(),
        "hidden version beside must not appear in list"
    );

    // Alice (no write power) is refused replica.settle_versions.
    let v_open = owner_list.rows[0].versions[0].id;
    let v_secret = owner_list.rows[0].versions[1].id;
    let r_unauth = refused(lab.call_at(
        Some(&alice),
        SETTLE_VERSIONS,
        &SettleVersionsArgs {
            row: key.clone(),
            keep: Some(v_open),
            let_go: vec![v_secret],
        },
        p_open,
    ));
    assert_eq!(r_unauth.word, core_grant::words::MISSING_POWER);

    // Bob on B (with wait_on_reversible = true!) settles a row at p_open immediately without waiting!
    let key2 = note_key("no-wait");
    done(lab.call_at(
        OWNER,
        VERB_WRITE,
        &WriteArgs {
            id: "no-wait".into(),
            text: "w1".into(),
        },
        p_open,
    ));
    let _ = lab.next();
    done(lab.call_on_peer_at(
        &mut b,
        OWNER,
        VERB_WRITE,
        &WriteArgs {
            id: "no-wait".into(),
            text: "w2".into(),
        },
        p_open,
    ));
    let t = lab.next();
    assert!(exchange_until_quiet(&mut lab.gate, &mut b, t, 12).quiet);
    let l2 = list_versions_on_peer(&mut lab, &mut b, OWNER, Some(key2.clone()), p_open);
    let ans = lab.call_on_peer_at(
        &mut b,
        Some(&bob),
        SETTLE_VERSIONS,
        &SettleVersionsArgs {
            row: key2,
            keep: Some(l2.rows[0].versions[1].id),
            let_go: vec![l2.rows[0].versions[0].id],
        },
        p_open,
    );
    assert!(
        matches!(ans, CallAnswer::Done { .. }),
        "settle_versions must never wait for a yes: {ans:?}"
    );
}

#[test]
fn erase_wipes_versions_beside_and_redaction_seals_derived_version() {
    let pack = both_stand_pack();
    let mut lab = Lab::open(Rooting::Rooted, vec![pack.clone()]);
    let place = test_world("mem");
    let mut b = lab.pair_in_full_with_packs(&[pack]);
    let t = lab.next();
    assert!(exchange_until_quiet(&mut lab.gate, &mut b, t, 12).quiet);

    // 1. BothStand Entity: concurrent edits on A and B -> ERASE wipes both versions and versions_seen on both machines.
    let e_origin = b"entity-origin-1".to_vec();
    let eid = core_memory::entity_id(&KIND_ENTITY_BOTH, &e_origin);
    let ekey = core_memory::entity_key(eid);
    done(lab.call_at(
        OWNER,
        PUT_ENTITY,
        &PutEntityInput {
            kind: KIND_ENTITY_BOTH,
            origin: e_origin.clone(),
            label: "entity-a".into(),
            fields: BTreeMap::new(),
            level: level::PRIVATE,
            written_from: Vec::new(),
        },
        place,
    ));
    let _ = lab.next();
    done(lab.call_on_peer_at(
        &mut b,
        OWNER,
        PUT_ENTITY,
        &PutEntityInput {
            kind: KIND_ENTITY_BOTH,
            origin: e_origin,
            label: "entity-b".into(),
            fields: BTreeMap::new(),
            level: level::PRIVATE,
            written_from: Vec::new(),
        },
        place,
    ));
    let t = lab.next();
    assert!(exchange_until_quiet(&mut lab.gate, &mut b, t, 12).quiet);
    assert_eq!(
        list_versions_on_lab(&mut lab, OWNER, Some(ekey.clone()), place).rows[0]
            .versions
            .len(),
        2
    );

    // Erase the entity on A (confirmed by Owner; no live network path port, so exchange manually).
    let erase_ans = lab.call_at(OWNER, ERASE, &ekey, place);
    if let CallAnswer::Held { held, receipt } = erase_ans {
        done(lab.answer(OWNER, held, core_checkin::Reply::ApproveOnce));
        let report = lab.tick();
        assert!(
            report
                .receipts
                .iter()
                .any(|r| r.call == receipt.call && r.end == core_gate::ReceiptEnd::Applied),
            "erase must apply after owner confirm: {:?}",
            report.receipts
        );
    } else {
        done(erase_ans);
    }
    let t = lab.next();
    assert!(exchange_until_quiet(&mut lab.gate, &mut b, t, 12).quiet);
    assert!(lab.gate.store.snapshot().get(&seen_key(&ekey)).is_none());
    assert!(b.store.snapshot().get(&seen_key(&ekey)).is_none());
    assert!(
        list_versions_on_lab(&mut lab, OWNER, Some(ekey.clone()), place)
            .rows
            .is_empty()
    );
    assert!(
        list_versions_on_peer(&mut lab, &mut b, OWNER, Some(ekey), place)
            .rows
            .is_empty()
    );
    assert!(
        lab.gate
            .store
            .snapshot()
            .scan(&TABLE_VERSION_BESIDE, &[])
            .is_empty()
    );
    assert!(
        b.store
            .snapshot()
            .scan(&TABLE_VERSION_BESIDE, &[])
            .is_empty()
    );

    // 2. Source record redacted -> a version_beside derived from that source is sealed on BOTH
    //    machines (Owner alone opens `SealCause::SourceRedacted`; a non-Owner reader is denied).
    let member = lab.let_in("Member", &[powers::READ]);
    let (src_bytes, _) = done(lab.call_at(
        OWNER,
        PUT_RECORD,
        &PutRecordInput {
            kind: KIND_SRC_RECORD,
            text: "sensitive-source".into(),
            fields: BTreeMap::new(),
            source: Source::UserStated,
            level: level::PRIVATE,
            written_from: Vec::new(),
            origin: b"source-rec-1".to_vec(),
            occurred: None,
        },
        place,
    ));
    let src_key: RowKey = decode(&src_bytes);
    let t = lab.next();
    assert!(exchange_until_quiet(&mut lab.gate, &mut b, t, 12).quiet);

    let d_origin = b"derived-origin-1".to_vec();
    let d_id = core_memory::entity_id(&KIND_ENTITY_BOTH, &d_origin);
    let dkey = core_memory::entity_key(d_id);
    done(lab.call_at(
        OWNER,
        PUT_ENTITY,
        &PutEntityInput {
            kind: KIND_ENTITY_BOTH,
            origin: d_origin.clone(),
            label: "from-source".into(),
            fields: BTreeMap::new(),
            level: level::PRIVATE,
            written_from: vec![src_key.clone()],
        },
        place,
    ));
    let _ = lab.next();
    done(lab.call_on_peer_at(
        &mut b,
        OWNER,
        PUT_ENTITY,
        &PutEntityInput {
            kind: KIND_ENTITY_BOTH,
            origin: d_origin,
            label: "independent-later".into(),
            fields: BTreeMap::new(),
            level: level::PRIVATE,
            written_from: Vec::new(),
        },
        place,
    ));
    let t = lab.next();
    assert!(exchange_until_quiet(&mut lab.gate, &mut b, t, 12).quiet);
    assert_eq!(
        list_versions_on_lab(&mut lab, Some(&member), Some(dkey.clone()), place).rows[0]
            .versions
            .len(),
        2
    );
    let derived_beside_id =
        list_versions_on_lab(&mut lab, OWNER, Some(dkey.clone()), place).rows[0].versions[1].id;
    let derived_vb_key =
        core_replica::versions_beside::version_beside_key(&dkey, derived_beside_id);

    // Redact the source record -> the derived version beside's lineage is sealed on A and on B!
    let redact_ans = lab.call_at(
        OWNER,
        REDACT,
        &Redaction {
            key: src_key,
            text: "[redacted]".into(),
        },
        place,
    );
    if let CallAnswer::Held { held, receipt } = redact_ans {
        done(lab.answer(OWNER, held, core_checkin::Reply::ApproveOnce));
        let report = lab.tick();
        assert!(
            report
                .receipts
                .iter()
                .any(|r| r.call == receipt.call && r.end == core_gate::ReceiptEnd::Applied),
            "redact must apply after owner confirm: {:?}",
            report.receipts
        );
    } else {
        done(redact_ans);
    }
    let t = lab.next();
    assert!(exchange_until_quiet(&mut lab.gate, &mut b, t, 12).quiet);
    assert_eq!(
        core_memory::lineage_of(&lab.gate.store.snapshot(), &derived_vb_key).and_then(|l| l.sealed),
        Some(core_memory::SealCause::SourceRedacted),
        "derived version_beside lineage must be sealed on A"
    );
    assert_eq!(
        core_memory::lineage_of(&b.store.snapshot(), &derived_vb_key).and_then(|l| l.sealed),
        Some(core_memory::SealCause::SourceRedacted),
        "derived version_beside lineage must be sealed on B"
    );
    assert!(
        list_versions_on_lab(&mut lab, Some(&member), Some(dkey.clone()), place)
            .rows
            .is_empty(),
        "sealed derived version beside must be hidden from non-Owner reader on A"
    );
    assert!(
        list_versions_on_peer(&mut lab, &mut b, Some(&member), Some(dkey), place)
            .rows
            .is_empty(),
        "sealed derived version beside must be hidden from non-Owner reader on B"
    );
}

#[test]
fn measure_real_vault_byte_cost_1_vs_2_machines() {
    let pack = both_stand_pack();
    let mut lab = Lab::open(Rooting::Rooted, vec![pack.clone()]);
    let place = test_world("cost");
    let mut b = lab.pair_in_full_with_packs(&[pack]);
    let t = lab.next();
    assert!(exchange_until_quiet(&mut lab.gate, &mut b, t, 12).quiet);

    // 1 machine writes a BothStand row: zero extra `replica.versions_seen` rows!
    let k1 = note_key("cost-row");
    done(lab.call_at(
        OWNER,
        VERB_WRITE,
        &WriteArgs {
            id: "cost-row".into(),
            text: "v1".into(),
        },
        place,
    ));
    let snap1 = lab.gate.store.snapshot();
    assert!(
        snap1.get(&seen_key(&k1)).is_none(),
        "1 machine must write 0 versions_seen rows"
    );
    assert!(snap1.scan(&TABLE_VERSIONS_SEEN, &[]).is_empty());

    // Sync to B, then B writes over it -> now 2 machines have written the key -> 1 versions_seen row.
    let t = lab.next();
    assert!(exchange_until_quiet(&mut lab.gate, &mut b, t, 12).quiet);
    done(lab.call_on_peer_at(
        &mut b,
        OWNER,
        VERB_WRITE,
        &WriteArgs {
            id: "cost-row".into(),
            text: "v2".into(),
        },
        place,
    ));
    let t = lab.next();
    assert!(exchange_until_quiet(&mut lab.gate, &mut b, t, 12).quiet);

    let snap2 = lab.gate.store.snapshot();
    let sk = seen_key(&k1);
    let srow = snap2
        .get(&sk)
        .expect("2 machines write 1 versions_seen row");
    let body_bytes = srow.body.len();
    let key_bytes = sk.key.len();
    let full_stored_bytes = core_rows::form::encode(&(&sk, &srow)).unwrap().len();
    println!(
        "REAL_VAULT_MEASURED_COST: 1_machine_extra_bytes=0 | 2_machines: body={} bytes ({:.1} bytes/machine), key={} bytes, full_stored_row={} bytes",
        body_bytes,
        body_bytes as f64 / 2.0,
        key_bytes,
        full_stored_bytes
    );
    assert!(body_bytes > 0 && body_bytes < 130);
}

/// Finding 1 (+ Finding 8 end-to-end): when a `BothStand` row's winning live version sits in a
/// place a peer's carriage does not admit, promoting an admitted `version_beside` must attach and
/// serve ONLY the promoted version's own large bytes and NEVER attach or serve the unadmitted
/// live row's large bytes (and never leak the unadmitted place in `versions_seen`).
#[test]
fn promoted_version_beside_serves_own_blob_and_never_leaks_unadmitted_blob() {
    let pack = both_stand_pack();
    let mut lab = Lab::open(Rooting::Rooted, vec![pack.clone()]);
    let place_shared = test_world("blob-shared");
    let place_secret = test_world("blob-secret");
    let mut b = lab.pair_in_full_with_packs(&[pack]);
    let mut c = lab.pair_shallow(
        core_grant::Reach::At(place_shared),
        core_gate::Ports::default(),
    );
    let c_machine = MachineId(c.machine());
    // Let C carry vault-level Setting defaults so C reads the vault's accepted byte bounds,
    // while its carriage still admits `place_shared` and NEVER `place_secret`.
    lab.owner(
        core_gate::core_body::part_b::grant::GIVE,
        &core_grant::fold::Give::new(
            core_grant::Holder::machine(c.machine()),
            None,
            [core_machine::powers::HOLD].into_iter().collect(),
            core_grant::Reach::At(core_setting::store_place(
                &core_setting::SettingPlace::Vault,
            )),
            core_decls::grant::GrantKind::Ordinary,
        ),
    );
    lab.owner(
        core_gate::core_body::part_b::machine::SET_RESIDENCE,
        &core_gate::core_body::part_b::machine::ResidenceArgs {
            machine: c_machine,
            level: core_machine::ResidenceLevel::FollowWorlds,
        },
    );

    let t = lab.next();
    assert!(exchange_until_quiet(&mut lab.gate, &mut b, t, 12).quiet);
    assert!(exchange_until_quiet(&mut lab.gate, &mut c, t, 12).quiet);
    c.say_follows(
        core_gate::core_body::part_b::replica::SayFollowsArgs {
            worlds: [place_shared.world].into_iter().collect(),
            places: Default::default(),
            since: None,
            opened: Default::default(),
        },
        t,
    )
    .expect("c follows place_shared");
    let t = lab.next();
    assert!(exchange_until_quiet(&mut lab.gate, &mut c, t, 12).quiet);

    let key = note_key("cross-place-blob");
    let shared_bytes = b"shared-blob-payload-visible-to-c".to_vec();
    let secret_bytes = b"secret-blob-payload-forbidden-to-c".to_vec();

    // A writes admitted version in `place_shared` with `shared_bytes` (earlier stamp).
    let (h_shared_raw, _) = done(lab.call_at(
        OWNER,
        VERB_WRITE_BLOB,
        &WriteBlobArgs {
            id: "cross-place-blob".into(),
            text: "shared-text".into(),
            blob: shared_bytes.clone(),
        },
        place_shared,
    ));
    let h_shared: core_rows::store::BlobHash = decode(&h_shared_raw);

    // B concurrently writes unadmitted version in `place_secret` with `secret_bytes` (later stamp).
    let _ = lab.next();
    let (h_secret_raw, _) = done(lab.call_on_peer_at(
        &mut b,
        OWNER,
        VERB_WRITE_BLOB,
        &WriteBlobArgs {
            id: "cross-place-blob".into(),
            text: "secret-text".into(),
            blob: secret_bytes.clone(),
        },
        place_secret,
    ));
    let h_secret: core_rows::store::BlobHash = decode(&h_secret_raw);

    // Sync A <-> B: on A, live winner at `key` is in `place_secret` (using `h_secret`),
    // while `place_shared` (using `h_shared`) sits in `replica.version_beside`.
    let t = lab.next();
    assert!(exchange_until_quiet(&mut lab.gate, &mut b, t, 12).quiet);
    let snap_a = lab.gate.store.snapshot();
    assert_eq!(snap_a.get(&key).unwrap().place, place_secret);
    assert_eq!(snap_a.blobs_of_row(&key), vec![h_secret]);

    // Check outgoing unit from A for peer C (admitted ONLY to `place_shared`).
    let raw_units = lab.gate.units_for(c_machine, t);
    let promoted = raw_units
        .iter()
        .map(|bytes| core_replica::decode(bytes).expect("unit decodes"))
        .find_map(|u| match u {
            core_replica::Unit::Row(cr) if cr.key == key => Some(cr),
            _ => None,
        })
        .expect("A must send promoted admitted version to C");
    assert_eq!(promoted.row.place, place_shared);
    assert!(
        promoted.uses.iter().any(|u| u.hash == h_shared),
        "promoted version must carry its own blob hash: {:?}",
        promoted.uses
    );
    assert!(
        !promoted.uses.iter().any(|u| u.hash == h_secret),
        "promoted version must NEVER carry unadmitted live row's blob hash: {:?}",
        promoted.uses
    );
    for (wk, wr) in &promoted.with {
        if wk.table == TABLE_VERSIONS_SEEN {
            assert_ne!(
                wr.place, place_secret,
                "versions_seen companion must never leak unadmitted place"
            );
        }
    }

    // `piece_for` MUST refuse asking for the unadmitted live row's blob `h_secret`.
    let bad_ask = core_replica::encode_ask(&core_replica::PieceAsk {
        row: key.clone(),
        hash: h_secret,
        from: 0,
        len: 1024,
    });
    let err = lab
        .gate
        .piece_for(c_machine, &bad_ask, t)
        .expect_err("unadmitted live blob must never be served to C");
    assert_eq!(err.word, core_replica::words::NO_SUCH_LARGE_BYTES);

    // `piece_for` MUST serve the promoted version's own blob `h_shared`.
    let good_ask = core_replica::encode_ask(&core_replica::PieceAsk {
        row: key.clone(),
        hash: h_shared,
        from: 0,
        len: 1024,
    });
    let piece = core_replica::decode_piece(
        &lab.gate
            .piece_for(c_machine, &good_ask, t)
            .expect("promoted version's own blob must be served to C"),
    )
    .expect("piece decodes");
    assert_eq!(piece.bytes, shared_bytes);

    // End-to-end exchange A <-> C delivers the promoted version AND its blob, never `h_secret`.
    let ex = exchange_until_quiet(&mut lab.gate, &mut c, t, 12);
    assert!(ex.quiet);
    let snap_c = c.store.snapshot();
    let row_c = snap_c
        .get(&key)
        .unwrap_or_else(|| panic!("c did not receive key; reports={:?}", ex.reports));
    assert_eq!(row_c.place, place_shared);
    assert_eq!(snap_c.blobs_of_row(&key), vec![h_shared]);
    assert_eq!(
        c.store
            .blob_range(
                &h_shared,
                core_rows::store::ByteRange {
                    from: 0,
                    len: shared_bytes.len() as u64,
                },
            )
            .unwrap(),
        Some(shared_bytes)
    );
    assert_eq!(c.store.blob_len(&h_secret).unwrap(), None);
}

/// Finding 2: `replica.settle_versions` must refuse `LaterStands` kinds, `Shape::Record`,
/// undeclared kinds/tables, and core/side tables (`memory.mark`, `memory.lineage`, `memory.holders`,
/// `gate.receipt`, `replica.version_beside`, `replica.versions_seen`, `memory.index.*`) at BOTH
/// power judgement and commit planning.
#[test]
fn settle_versions_refuses_later_stands_records_undeclared_and_core_tables() {
    let pack = both_stand_pack();
    let mut lab = Lab::open(Rooting::Rooted, vec![pack]);
    let place = test_world("settle-guard");

    // 1. `LaterStands` plain table row (`KIND_PLAIN`).
    let (_, plain_receipt) = done(lab.call_at(
        OWNER,
        VERB_WRITE_PLAIN,
        &WriteArgs {
            id: "plain-1".into(),
            text: "only-later-stands".into(),
        },
        place,
    ));
    let pkey = plain_key("plain-1");
    let prow_before = lab.gate.store.snapshot().get(&pkey).unwrap();
    let pvid = core_replica::versions_beside::VersionId::of_row(&prow_before);
    let err = refused(lab.call_at(
        OWNER,
        SETTLE_VERSIONS,
        &SettleVersionsArgs {
            row: pkey.clone(),
            keep: Some(pvid),
            let_go: Vec::new(),
        },
        place,
    ));
    assert_eq!(err.word, core_memory::words::WRONG_SHAPE);
    assert_eq!(lab.gate.store.snapshot().get(&pkey), Some(prow_before));

    // 2. `Shape::Record` row (`KIND_SRC_RECORD`).
    let (rec_raw, _) = done(lab.call_at(
        OWNER,
        PUT_RECORD,
        &PutRecordInput {
            kind: KIND_SRC_RECORD,
            text: "immutable-record".into(),
            fields: BTreeMap::new(),
            source: Source::UserStated,
            level: level::PRIVATE,
            written_from: Vec::new(),
            origin: b"rec-settle-guard".to_vec(),
            occurred: None,
        },
        place,
    ));
    let rkey: RowKey = decode(&rec_raw);
    let rrow_before = lab.gate.store.snapshot().get(&rkey).unwrap();
    let rvid = core_replica::versions_beside::VersionId::of_row(&rrow_before);
    let err = refused(lab.call_at(
        OWNER,
        SETTLE_VERSIONS,
        &SettleVersionsArgs {
            row: rkey.clone(),
            keep: Some(rvid),
            let_go: Vec::new(),
        },
        place,
    ));
    assert_eq!(err.word, core_memory::words::NOT_SHOWN);
    assert_eq!(lab.gate.store.snapshot().get(&rkey), Some(rrow_before));

    // 3. Derived `BothStand` Entity so a real `memory.lineage` row exists, plus a deleted one for
    //    `memory.mark`, plus `gate.receipt`, `memory.holders`, `replica.version_beside`,
    //    `replica.versions_seen`, `memory.index.*`, and an undeclared table.
    let e_origin = b"ent-settle-guard".to_vec();
    let eid = core_memory::entity_id(&KIND_ENTITY_BOTH, &e_origin);
    let ekey = core_memory::entity_key(eid);
    done(lab.call_at(
        OWNER,
        PUT_ENTITY,
        &PutEntityInput {
            kind: KIND_ENTITY_BOTH,
            origin: e_origin,
            label: "ent-with-lineage".into(),
            fields: BTreeMap::new(),
            level: level::PRIVATE,
            written_from: vec![rkey],
        },
        place,
    ));
    let lkey = core_memory::lineage_key(&ekey);
    let lrow_before = lab
        .gate
        .store
        .snapshot()
        .get(&lkey)
        .expect("lineage exists");
    let lvid = core_replica::versions_beside::VersionId::of_row(&lrow_before);
    let receipt_key = RowKey::by_id(Name::new("gate.receipt"), plain_receipt.id.0);
    let receipt_row = lab
        .gate
        .store
        .snapshot()
        .get(&receipt_key)
        .expect("receipt exists");
    let receipt_vid = core_replica::versions_beside::VersionId::of_row(&receipt_row);

    let forbidden_core_or_side: Vec<(RowKey, core_replica::versions_beside::VersionId)> = vec![
        (lkey.clone(), lvid),
        (receipt_key.clone(), receipt_vid),
        (core_memory::mark_key_of(&ekey), lvid),
        (core_memory::holders_key(&ekey), lvid),
        (seen_key(&ekey), lvid),
        (
            core_replica::versions_beside::version_beside_key(&ekey, lvid),
            lvid,
        ),
        (
            RowKey::new(Name::new("memory.index.row"), b"x".to_vec()),
            lvid,
        ),
    ];
    for (target, vid) in forbidden_core_or_side {
        let before = lab.gate.store.snapshot().get(&target);
        let err = refused(lab.call_at(
            OWNER,
            SETTLE_VERSIONS,
            &SettleVersionsArgs {
                row: target.clone(),
                keep: Some(vid),
                let_go: Vec::new(),
            },
            place,
        ));
        assert_eq!(
            err.word,
            core_memory::words::NOT_SHOWN,
            "core/side table {:?} must be refused",
            target.table
        );
        assert_eq!(lab.gate.store.snapshot().get(&target), before);
    }

    // 4. LaterStands Entity in `memory.entity` (shares table with a BothStand Entity kind!).
    let later_ent_origin = b"ent-later-stands".to_vec();
    let later_eid = core_memory::entity_id(&KIND_ENTITY_LATER, &later_ent_origin);
    let later_ekey = core_memory::entity_key(later_eid);
    done(lab.call_at(
        OWNER,
        PUT_ENTITY,
        &PutEntityInput {
            kind: KIND_ENTITY_LATER,
            origin: later_ent_origin,
            label: "later-entity".into(),
            fields: BTreeMap::new(),
            level: level::PRIVATE,
            written_from: Vec::new(),
        },
        place,
    ));
    let later_erow = lab.gate.store.snapshot().get(&later_ekey).unwrap();
    let later_evid = core_replica::versions_beside::VersionId::of_row(&later_erow);
    let err = refused(lab.call_at(
        OWNER,
        SETTLE_VERSIONS,
        &SettleVersionsArgs {
            row: later_ekey.clone(),
            keep: Some(later_evid),
            let_go: Vec::new(),
        },
        place,
    ));
    assert_eq!(err.word, core_memory::words::WRONG_SHAPE);
    assert_eq!(lab.gate.store.snapshot().get(&later_ekey), Some(later_erow));

    // 5. Undeclared user table / kind.
    let unknown_key = RowKey::new(Name::new("unknown.table"), b"k".to_vec());
    let err = refused(lab.call_at(
        OWNER,
        SETTLE_VERSIONS,
        &SettleVersionsArgs {
            row: unknown_key,
            keep: Some(pvid),
            let_go: Vec::new(),
        },
        place,
    ));
    assert_eq!(err.word, core_memory::words::WRONG_SHAPE);
}

/// The text of a page and the rows its read marks as having a version beside, alike on both machines.
fn read_page(
    desks: &mut Desks,
    who: Option<&Device>,
    name: &str,
    place: Place,
) -> (Option<String>, Vec<RowKey>) {
    let [here, there] = desks
        .both(who, READ_DOCUMENT, &page(name), place)
        .map(|(text, receipt)| (decode(&text), receipt.versions_beside));
    assert_eq!(here, there, "both machines read {name:?} alike");
    here
}

/// Whether a search by `word` finds a page, alike on both machines.
fn finds_page(desks: &mut Desks, name: &str, word: &str, place: Place) -> bool {
    let query = SearchQuery {
        words: Some(word.into()),
        vector: None,
        tables: vec![TABLE_ENTITY],
        limit: 0,
        inside: Vec::new(),
    };
    let key = core_memory::entity_key(page(name));
    let [here, there] = desks.both(OWNER, SEARCH, &query, place).map(|(hits, _)| {
        let hits: Vec<SearchHit> = decode(&hits);
        hits.iter().any(|hit| hit.key == key)
    });
    assert_eq!(here, there, "both machines find {name:?} alike by {word:?}");
    here
}

/// The versions of one edit (or of every row) that `who` is told of, alike on both machines, each with its words.
fn edits_beside(
    desks: &mut Desks,
    who: Option<&Device>,
    edit: Option<&RowKey>,
    place: Place,
) -> Vec<(VersionId, String)> {
    let args = VersionsBesideArgs { row: edit.cloned() };
    let [here, there] = desks
        .both(who, VERSIONS_BESIDE, &args, place)
        .map(|(seen, _)| decode::<VersionsBesideSeen>(&seen));
    assert_eq!(here, there, "both machines list alike");
    let versions = here.rows.into_iter().flat_map(|row| row.versions);
    versions
        .map(|v| (v.id, decode::<core_memory::DocumentEdit>(&v.body).insert))
        .collect()
}

/// The key of the edit of the old form the Owner's page of this name is born with, on each of his machines.
fn born_edit(desks: &Desks, name: &str) -> RowKey {
    core_memory::document_key(page(name), 0, desks.lab.owner.0)
}

/// Row old-form-document-edit-versions-can-settle: one person's page is born on two machines before they meet, and
/// either of the two texts is kept.
#[test]
fn an_edit_of_the_old_form_written_apart_settles_and_its_text_is_indexed_anew() {
    let mut desks = Desks::with_pages();
    let place = test_world("pages");
    let mina = desks.lab.let_in("Mina", &[PUT_PAGE, powers::READ]);
    let reader = desks.lab.let_in("Reader", &[powers::READ]);
    desks.meet();
    // The version kept, as they are listed (the one at the key first), and where and by whom it is settled.
    for (name, kept, desk, who) in [
        ("earlier", 1, Desk::Here, OWNER),
        ("later", 0, Desk::There, Some(&mina)),
    ] {
        let edit = born_edit(&desks, name);
        desks.put(Desk::Here, name, Some("lantern"), place);
        desks.put(Desk::There, name, Some("compass"), place);
        desks.meet();
        let listed = edits_beside(&mut desks, OWNER, None, place);
        let (ids, words): (Vec<_>, Vec<_>) = listed.into_iter().unzip();
        assert_eq!(words, ["compass", "lantern"]);
        let marked = (Some(words[0].clone()), vec![edit.clone()]);
        assert_eq!(read_page(&mut desks, OWNER, name, place), marked);
        assert!(finds_page(&mut desks, name, &words[0], place));
        assert!(!finds_page(&mut desks, name, &words[1], place));

        let (keep, let_go) = (kept, 1 - kept);
        let settle = SettleVersionsArgs {
            row: edit,
            keep: Some(ids[keep]),
            let_go: vec![ids[let_go]],
        };
        let powerless = desks.call_at(desk, Some(&reader), SETTLE_VERSIONS, &settle, place);
        assert_eq!(refused(powerless).word, core_grant::words::MISSING_POWER);
        done(desks.call_at(desk, who, SETTLE_VERSIONS, &settle, place));
        desks.meet();
        assert!(edits_beside(&mut desks, OWNER, None, place).is_empty());
        let settled = (Some(words[keep].clone()), Vec::new());
        assert_eq!(read_page(&mut desks, OWNER, name, place), settled);
        assert!(finds_page(&mut desks, name, &words[keep], place));
        assert!(!finds_page(&mut desks, name, &words[let_go], place));
    }
}

/// The operations of a document stand in the table of its edits of the old form, and are never settled.
#[test]
fn settle_versions_refuses_a_text_and_a_layout_operation() {
    let mut lab = Lab::with_packs(vec![pages()]);
    let place = test_world("operations");
    done(lab.call_at(OWNER, PUT_PAGE, &("typed", None::<&str>), place));
    done(lab.call_at(OWNER, EDIT_DOCUMENT, &typed("typed", "words"), place));
    done(lab.call_at(OWNER, TITLE_PAGE, &("typed", Some("Words")), place));
    let rows = core_memory::document_rows(&lab.rows(), page("typed"));
    let kinds: BTreeSet<&str> = rows.iter().map(|(_, row)| row.kind.as_str()).collect();
    assert_eq!(
        kinds,
        BTreeSet::from(["memory.document_op", "memory.layout_op"])
    );
    for (key, row) in rows {
        let settle = SettleVersionsArgs {
            row: key.clone(),
            keep: Some(VersionId::of_row(&row)),
            let_go: Vec::new(),
        };
        let answer = refused(lab.call_at(OWNER, SETTLE_VERSIONS, &settle, place));
        assert_eq!(answer.word, core_memory::words::WRONG_SHAPE, "{}", row.kind);
        assert_eq!(lab.rows().get(&key), Some(row));
    }
}

/// Words typed at the start of a page's text: a text operation, with a key of its own.
fn typed(name: &str, words: &str) -> DocumentEditForm {
    DocumentEditForm::splice(
        page(name),
        0,
        0,
        words.into(),
        Source::UserStated,
        Vec::new(),
    )
}

/// The edit of the first page is deleted here before the other machine's version of it has come: that version then
/// stands beside the delete, where no walk of the page's rows meets it.
#[test]
fn an_erase_of_a_page_or_of_its_edit_takes_every_version_of_the_edit() {
    let mut desks = Desks::with_pages();
    let place = test_world("erased pages");
    for (name, stand) in [("a deleted edit", 1), ("its edit", 2), ("the page", 2)] {
        let edit = born_edit(&desks, name);
        desks.put(Desk::Here, name, Some("lantern"), place);
        desks.put(Desk::There, name, Some("compass"), place);
        if stand == 1 {
            let deleted = desks.lab.call_at(OWNER, DELETE, &edit, place);
            desks.lab.settled(deleted);
        }
        desks.meet();
        let beside = edits_beside(&mut desks, OWNER, None, place);
        assert_eq!(beside.len(), stand, "{name}: {beside:?}");

        let erased = match name {
            "its edit" => edit,
            _ => core_memory::entity_key(page(name)),
        };
        desks.erase(&erased, place);
        let listed = edits_beside(&mut desks, OWNER, None, place);
        assert!(listed.is_empty(), "{name}: {listed:?}");
        for gate in [&desks.lab.gate, &desks.there] {
            let beside = gate.store.snapshot().scan(&TABLE_VERSION_BESIDE, &[]);
            assert!(beside.is_empty(), "{name}: {beside:?}");
        }
    }
}

/// A version of an edit is shown as its document is, whole: neither where that version itself, nor where another edit
/// of the page, stands in a place the reader does not read.
#[test]
fn a_version_of_an_edit_is_shown_only_with_its_whole_document() {
    let mut desks = Desks::with_pages();
    let (open, closed) = (test_world("open pages"), test_world("closed pages"));
    let mina = desks.lab.let_in("Mina", &[PUT_PAGE, powers::READ]);
    let alice = desks.lab.let_in("Alice", &[]);
    let of_the_open = [PUT_PAGE, powers::READ];
    desks.lab.give_at(alice.holder(), &of_the_open, open);
    let mut third = desks.lab.pair_in_full_with_packs(&[pages()]);
    desks.lab.exchange(&mut third);
    desks.meet();

    let another = ("another's edit", Some("ledger"));
    let (lab, mina) = (&mut desks.lab, Some(&mina));
    done(lab.call_on_peer_at(&mut third, mina, PUT_PAGE, &another, closed));
    for (name, here) in [("the version", closed), ("another's edit", open)] {
        desks.put(Desk::Here, name, Some("lantern"), here);
        desks.put(Desk::There, name, Some("compass"), open);
    }
    desks.lab.exchange(&mut third);
    desks.meet();
    for (name, text) in [("the version", Some("compass")), ("another's edit", None)] {
        let edit = born_edit(&desks, name);
        let owners = edits_beside(&mut desks, OWNER, Some(&edit), open);
        assert_eq!(owners.len(), 2, "{name}");
        let alice = Some(&alice);
        let read = (text.map(String::from), Vec::new());
        assert_eq!(read_page(&mut desks, alice, name, open), read);
        assert!(edits_beside(&mut desks, alice, Some(&edit), open).is_empty());
        let settle = SettleVersionsArgs {
            row: edit,
            keep: Some(owners[0].0),
            let_go: vec![owners[1].0],
        };
        let answer = desks.call_at(Desk::Here, alice, SETTLE_VERSIONS, &settle, open);
        assert_eq!(refused(answer).word, core_memory::words::NOT_SHOWN);
    }
}

/// A page typed into on two machines apart, with no edit of the old form: no version stands beside and nothing is
/// marked, and an erase asks for the versions of its rows in Replica's own two tables alone.
#[test]
fn a_page_typed_into_apart_has_no_version_beside_and_reads_no_more() {
    let mut desks = Desks::with_pages();
    let place = test_world("typed pages");
    desks.put(Desk::Here, "typed", None, place);
    desks.meet();
    for (desk, words) in [(Desk::Here, "lantern "), (Desk::There, "compass ")] {
        done(desks.call_at(desk, OWNER, EDIT_DOCUMENT, &typed("typed", words), place));
    }
    desks.meet();
    let (text, marked) = read_page(&mut desks, OWNER, "typed", place);
    let text = text.expect("the page reads");
    assert!(
        text.contains("lantern") && text.contains("compass"),
        "{text:?}"
    );
    assert!(marked.is_empty());
    assert!(edits_beside(&mut desks, OWNER, None, place).is_empty());
    for gate in [&desks.lab.gate, &desks.there] {
        let mut rows = gate.store.snapshot();
        assert!(rows.scan(&TABLE_VERSION_BESIDE, &[]).is_empty());
        assert!(rows.scan(&TABLE_VERSIONS_SEEN, &[]).is_empty());
        let parts = core_memory::document_rows(&rows, page("typed"));
        let mut erased: Vec<RowKey> = parts.into_iter().map(|(key, _)| key).collect();
        erased.push(core_memory::entity_key(page("typed")));
        let trace = Arc::new(Mutex::new(ReadTrace::default()));
        rows.attach_trace(trace.clone());
        assert!(erased_with(&rows, &erased, &BTreeSet::new()).is_empty());
        let read = trace.lock().unwrap();
        let tables = read.keys.iter().map(|key| &key.table);
        let tables = tables.chain(read.prefixes.iter().map(|(table, _)| table));
        let mut tables = tables.chain(&read.tables);
        assert!(tables.all(is_versions_beside_table), "{read:?}");
        assert!(read.ranges.is_empty() && !read.whole, "{read:?}");
    }
}
