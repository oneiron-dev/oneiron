//! Security regression proofs for `shallow-machine-fetches-what-it-opens-fix-hold`:
//! 1. `ActInput::place`, served rows, and `read_inside` outside `peer_carriage` are refused with `NOT_CARRIED_HERE`.
//! 2. SC26 / audience source binding is enforced on `serve_peer_read` and propagated to the shallow machine.
//! 3. Port-fill read verbs (`fills.is_some()`) and `Callers::CoreOnly` verbs are refused by name over `serve_peer_read`.
//! 4. Opened entities whose access is later narrowed on home disappear completely from `replica.thin_index`.
//! 5. Open-kind entities written with `written_from` a held source carry restricted `replica.thin_index` readers.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_decls::grant::{Holder, Reach, powers};
use core_gate::core_body::part_a::memory::{
    self as memory_verbs, DocumentAt, DocumentEditForm, DocumentEdited, DocumentSeen,
    PutEntityInput, SeenRow, TableSelection,
};
use core_gate::core_body::part_b::replica::{THIN_INDEX, ThinIndexArgs, ThinIndexSeen};
use core_gate::host::{
    PeerFetchPort, PeerReadOutcome, PeerReadRequest, PeerReadResponse, PresentedWire, SourcesWire,
};
use core_gate::receive::exchange_until_quiet;
use core_gate::{CallId, CallReq, Gate, Ports};
use core_machine::MachineId;
use core_memory::{entity_key, holders_without, lineage_key};
use core_pack_api::{
    ActInput, Answer, Audience, Callers, InnerCall, PortDecl, PortOperation, Reach as PortReach,
    ShownTo, VerbDecl,
};
use core_replica::{KIND_THIN_INDEX, ThinIndexEntry, thin_index_key};
use core_rows::memory::{EntityId, KIND_LINEAGE, Source, TABLE_ENTITY};
use core_rows::readers::Readers;
use core_rows::scope::{Moment, Place, level};
use core_rows::store::{
    Batch, DocumentForm, Draft, Indexed, KindDecl, ReaderRule, RowKey, Shape, View,
};
use laboratory::*;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

const PACK_SEC: Name = Name::new("shallowsec");
const KIND_OPEN: Name = Name::new("shallowsec.open");
const KIND_HELD: Name = Name::new("shallowsec.held");
const KIND_PLAIN: Name = Name::new("shallowsec.plain");
const VERB_READ_PLAIN_FOR: Name = Name::new("shallowsec.read_plain_for");
const VERB_READ_INNER: Name = Name::new("shallowsec.read_inner");
const VERB_PORT: Name = Name::new("shallowsec.port");
const VERB_PORT_OP: Name = Name::new("shallowsec.port.op");
const VERB_FILL_READ: Name = Name::new("shallowsec.fill_read");
const VERB_CORE_ONLY_READ: Name = Name::new("shallowsec.core_only_read");

fn security_pack() -> Pack {
    let mut d = declared(PACK_SEC, &[]);
    let mut open = KindDecl::new(
        KIND_OPEN,
        TABLE_ENTITY,
        Shape::Entity {
            document: Some(DocumentForm::Text),
        },
    );
    open.indexed = Indexed {
        words: true,
        vector: false,
        graph: false,
    };
    let held = KindDecl::new(
        KIND_HELD,
        TABLE_ENTITY,
        Shape::Entity {
            document: Some(DocumentForm::Text),
        },
    )
    .read_by(ReaderRule::Holders);
    let plain = table(&KIND_PLAIN);
    d.kinds = vec![open, held, plain];
    d.ports_offered = vec![
        PortDecl::new(VERB_PORT, PACK_SEC, PACK_SEC).with(PortOperation::new(
            VERB_PORT_OP,
            PortReach::Inside,
            PACK_SEC,
            PACK_SEC,
        )),
    ];
    d.ports_filled = vec![VERB_PORT];
    let mut read_plain_for = VerbDecl::read(VERB_READ_PLAIN_FOR, PACK_SEC, PACK_SEC);
    read_plain_for.shows_to = ShownTo::Input {
        people: true,
        contacts: true,
    };
    let read_inner = VerbDecl::read(VERB_READ_INNER, PACK_SEC, PACK_SEC);
    let fill_read =
        VerbDecl::read(VERB_FILL_READ, PACK_SEC, PACK_SEC).filling(VERB_PORT, VERB_PORT_OP);
    let mut core_only_read = VerbDecl::read(VERB_CORE_ONLY_READ, PACK_SEC, PACK_SEC);
    core_only_read.callers = Callers::CoreOnly;
    d.verbs = vec![read_plain_for, read_inner, fill_read, core_only_read];
    d.grant_asked.powers.insert(powers::READ);
    d.grant_asked.powers.insert(VERB_FILL_READ);
    d.grant_asked.powers.insert(VERB_READ_PLAIN_FOR);
    d.grant_asked.powers.insert(VERB_READ_INNER);

    pack_of(d, |run| {
        if *run.verb == VERB_READ_PLAIN_FOR {
            let key: RowKey = run.args();
            let row = run.view.get(&key);
            return Ok(says(&row.map(|r| r.body)));
        }
        if *run.verb == VERB_READ_INNER {
            let key: RowKey = run.args();
            let frame = ActInput {
                args: encode(&key),
                ..ActInput::default()
            }
            .encode();
            let bytes = match run.core.call_verb(&memory_verbs::READ_ROW, &frame) {
                InnerCall::Done(b) => b,
                InnerCall::Refused(r) => return Err(r),
                other => {
                    return Err(Refusal::new(
                        Name::new("shallowsec.unexpected"),
                        format!("unexpected inner outcome: {other:?}"),
                    ));
                }
            };
            return Ok(Answer {
                output: bytes,
                ..Answer::default()
            });
        }
        Ok(says(&"filled".to_string()))
    })
}

fn peer_request_from(
    peer: &Gate,
    caller: Option<&Device>,
    home: &Gate,
    verb: Name,
    input: Vec<u8>,
    place: Place,
    want_units: bool,
    ms: u64,
) -> PeerReadRequest {
    let call = CallId::of(&[b"peer-req", verb.as_str().as_bytes(), &ms.to_le_bytes()]);
    let t = at(ms);
    let challenge = peer.challenge_for(call, t);
    let presented = match caller {
        Some(dev) => dev.present(peer, call, t),
        None => {
            let key = home.signing_key.expect("home owner key");
            let pubkey = home.keystore.public(&key).unwrap();
            let sig = home
                .keystore
                .sign(
                    &key,
                    core_people::proof::PURPOSE_CALLER_PROOF,
                    &challenge.message(),
                )
                .unwrap();
            core_people::Presented::Key {
                key: pubkey,
                signature: sig,
            }
        }
    };
    PeerReadRequest {
        from_machine: MachineId(peer.machine()),
        challenge,
        presented: PresentedWire::from(&presented),
        for_whom: None,
        verb,
        input,
        place,
        want_units,
    }
}

fn put_entity_with_doc(
    lab: &mut Lab,
    who: Option<&Device>,
    kind: Name,
    tag: &str,
    label: &str,
    doc_text: &str,
    level: u8,
    written_from: Vec<RowKey>,
    place: Place,
) -> EntityId {
    let key: RowKey = decode(
        &done(lab.call_at(
            who,
            memory_verbs::PUT_ENTITY,
            &PutEntityInput {
                kind,
                label: label.into(),
                fields: BTreeMap::new(),
                level,
                origin: tag.as_bytes().to_vec(),
                written_from,
            },
            place,
        ))
        .0,
    );
    let eid = EntityId(Id::from_stored(&key.key).unwrap());
    let _: DocumentEdited = decode(
        &done(lab.call_at(
            who,
            memory_verbs::EDIT_DOCUMENT,
            &DocumentEditForm::splice(eid, 0, 0, doc_text.into(), Source::UserStated, Vec::new()),
            place,
        ))
        .0,
    );
    eid
}

struct SharedPeerFetch {
    home: Arc<Mutex<Option<Gate>>>,
    online: Arc<AtomicBool>,
    clock_ms: Arc<AtomicU64>,
}

impl PeerFetchPort for SharedPeerFetch {
    fn fetch_read(
        &self,
        _to: MachineId,
        request: &PeerReadRequest,
    ) -> Result<PeerReadResponse, Refusal> {
        if !self.online.load(Ordering::SeqCst) {
            return Err(Refusal::new(
                core_replica::words::PEER_UNREACHABLE,
                "link cut",
            ));
        }
        let mut guard = self.home.lock().unwrap();
        let home = guard.as_mut().expect("home gate attached");
        let now = at(self.clock_ms.load(Ordering::SeqCst));
        home.serve_peer_read(request.from_machine, request.clone(), now)
    }
}

/// Defect 1: A shallow machine whose `Carriage` admits only World A cannot bypass `peer_carriage`
/// via `ActInput::place = Some(world_b)`, nor receive served rows or `read_inside` rows from World B.
#[test]
fn peer_read_refuses_act_input_place_and_served_rows_outside_peer_carriage() {
    let mut lab = Lab::open(Rooting::Rooted, vec![security_pack()]);
    let world_a = world("world-a");
    let world_b = world("world-b");

    let alice = lab.let_in(
        "Alice",
        &[
            powers::READ,
            powers::WORK,
            VERB_READ_PLAIN_FOR,
            VERB_READ_INNER,
        ],
    );
    let item_a = put_entity_with_doc(
        &mut lab,
        Some(&alice),
        KIND_OPEN,
        "item-a",
        "World A Alpha",
        "alpha text",
        level::PUBLIC,
        Vec::new(),
        world_a,
    );
    let item_b = put_entity_with_doc(
        &mut lab,
        Some(&alice),
        KIND_OPEN,
        "item-b",
        "World B Secret",
        "world b text",
        level::PUBLIC,
        Vec::new(),
        world_b,
    );

    // Pair shallow machine whose machine.hold Grant admits ONLY World A.
    let mut shallow = lab.pair_shallow(Reach::At(world_a), Ports::default());
    lab.exchange(&mut shallow);
    let peer_id = MachineId(shallow.machine());

    // 1a. req.place = world_a, ActInput { place: Some(world_b) } on memory.read_by_place -> NOT_CARRIED_HERE!
    for want_units in [false, true] {
        let t = lab.next();
        let input = ActInput {
            place: Some(world_b),
            args: encode(&TableSelection {
                table: TABLE_ENTITY,
                limit: 10,
            }),
            ..ActInput::default()
        }
        .encode();
        let req = peer_request_from(
            &shallow,
            Some(&alice),
            &lab.gate,
            memory_verbs::READ_BY_PLACE,
            input,
            world_a,
            want_units,
            t.recording.0,
        );
        let err = lab
            .gate
            .serve_peer_read(peer_id, req, t)
            .expect_err("ActInput::place outside peer_carriage must be refused");
        assert_eq!(
            err.word,
            core_replica::words::NOT_CARRIED_HERE,
            "want_units={want_units}: {err:?}"
        );
    }

    // 1b. req.place = world_a, ActInput::place = None, serving a World B row directly -> NOT_CARRIED_HERE!
    for want_units in [false, true] {
        let t = lab.next();
        let input = ActInput {
            args: encode(&entity_key(item_b)),
            ..ActInput::default()
        }
        .encode();
        let req = peer_request_from(
            &shallow,
            Some(&alice),
            &lab.gate,
            memory_verbs::READ_ROW,
            input,
            world_a,
            want_units,
            t.recording.0,
        );
        let err = lab
            .gate
            .serve_peer_read(peer_id, req, t)
            .expect_err("served row outside peer_carriage must be refused");
        assert_eq!(
            err.word,
            core_replica::words::NOT_CARRIED_HERE,
            "want_units={want_units}: {err:?}"
        );
    }

    // 1c. Pack read at world_a performing an inner read in world_b (`out.read_inside`) -> NOT_CARRIED_HERE!
    {
        let t = lab.next();
        let input = ActInput {
            args: encode(&entity_key(item_b)),
            ..ActInput::default()
        }
        .encode();
        let req = peer_request_from(
            &shallow,
            Some(&alice),
            &lab.gate,
            VERB_READ_INNER,
            input,
            world_a,
            false,
            t.recording.0,
        );
        let err = lab
            .gate
            .serve_peer_read(peer_id, req, t)
            .expect_err("out.read_inside outside peer_carriage must be refused");
        assert_eq!(err.word, core_replica::words::NOT_CARRIED_HERE);
    }

    // Positive control: reading World A row via serve_peer_read succeeds!
    let t = lab.next();
    let input = ActInput {
        args: encode(&entity_key(item_a)),
        ..ActInput::default()
    }
    .encode();
    let req = peer_request_from(
        &shallow,
        Some(&alice),
        &lab.gate,
        memory_verbs::READ_ROW,
        input,
        world_a,
        true,
        t.recording.0,
    );
    let resp = lab
        .gate
        .serve_peer_read(peer_id, req, t)
        .expect("World A read is admitted by peer_carriage");
    match resp.outcome {
        PeerReadOutcome::Done {
            output,
            sources,
            served,
            ..
        } => {
            let seen: Option<SeenRow> = decode(&output);
            assert_eq!(seen.expect("item_a returned").key, entity_key(item_a));
            assert!(
                matches!(sources, SourcesWire::Proved(ref s) if !s.is_empty()),
                "proved sources must be propagated"
            );
            assert!(
                served.iter().any(|s| s.key == entity_key(item_a)),
                "served rows must be propagated"
            );
        }
        other => panic!("expected Done, got {other:?}"),
    }
}

/// Defect 2: `serve_peer_read` enforces SC26 / audience source binding before returning `Done`,
/// refuses inadmissible recipients and `Sources::Unproved`, and propagates proved `sources`/`served`
/// so the shallow machine also enforces SC26 before trusting or caching any units.
#[test]
fn peer_read_enforces_sc26_audience_binding_and_unproved_sources() {
    let mut lab = Lab::open(Rooting::Rooted, vec![security_pack()]);
    let world_a = world("sc26-world-a");
    let world_b = world("sc26-world-b");

    // Alice can read both World A and World B; Bob can read ONLY World A.
    let alice = lab.let_in(
        "Alice",
        &[
            powers::READ,
            powers::WORK,
            VERB_READ_PLAIN_FOR,
            VERB_READ_INNER,
        ],
    );
    let bob = lab.let_in("Bob", &[]);
    lab.give_at(bob.holder(), &[powers::READ], world_a);

    // Source entity sits in World B (Bob has no sight there).
    let src_b = put_entity_with_doc(
        &mut lab,
        Some(&alice),
        KIND_OPEN,
        "src-b",
        "World B Source",
        "confidential world b source",
        level::PRIVATE,
        Vec::new(),
        world_b,
    );
    let src_b_key = entity_key(src_b);

    // Plain pack row sits in World A, derived via lineage from World B source `src_b`.
    let plain_key = RowKey::new(KIND_PLAIN, b"derived-summary".to_vec());
    let lineage = core_memory::lineage_for(&lab.rows(), std::slice::from_ref(&src_b_key)).unwrap();
    lab.plant(
        Batch::new()
            .put(Draft::of(
                plain_key.clone(),
                KIND_PLAIN,
                world_a,
                &"derived summary words".to_string(),
            ))
            .put(Draft::of(
                lineage_key(&plain_key),
                KIND_LINEAGE,
                world_a,
                &lineage,
            )),
    );

    // Second plain pack row in World A with corrupted/unreadable lineage -> blocked at Layer 1
    // (`NarrowedView` F-T1-08 returns `None` before any plaintext enters the pack body).
    let corrupt_key = RowKey::new(KIND_PLAIN, b"corrupt-lineage-row".to_vec());
    lab.plant(
        Batch::new()
            .put(Draft::of(
                corrupt_key.clone(),
                KIND_PLAIN,
                world_a,
                &"CORRUPT_PLAIN_SECRET".to_string(),
            ))
            .put(Draft::new(
                lineage_key(&corrupt_key),
                KIND_LINEAGE,
                world_a,
                vec![0xff, 0xfe, 0xfd],
            )),
    );

    // Third plain pack row in World A with readable `Lineage` containing `SourceMark::Unknown` ->
    // Layer 2 SC26 `serve_peer_read` sees `Sources::Unproved` and refuses with `SOURCE_UNPROVED`.
    let unproved_key = RowKey::new(KIND_PLAIN, b"unproved-row".to_vec());
    let missing_src = RowKey::new(KIND_PLAIN, b"missing-src".to_vec());
    let unproved_lineage = core_memory::Lineage {
        written_from: [missing_src.clone()].into_iter().collect(),
        sources: [(missing_src, core_memory::SourceMark::Unknown)]
            .into_iter()
            .collect(),
        sealed: None,
        kept_levels: BTreeMap::new(),
    };
    lab.plant(
        Batch::new()
            .put(Draft::of(
                unproved_key.clone(),
                KIND_PLAIN,
                world_a,
                &"unproved words".to_string(),
            ))
            .put(Draft::of(
                lineage_key(&unproved_key),
                KIND_LINEAGE,
                world_a,
                &unproved_lineage,
            )),
    );

    let mut shallow = lab.pair_shallow(Reach::Vault, Ports::default());
    lab.exchange(&mut shallow);
    let peer_id = MachineId(shallow.machine());

    // 2a. Alice calls VERB_READ_PLAIN_FOR with recipient Bob -> lineage source in World B is
    // inadmissible to Bob -> MUST be refused with AUDIENCE_WIDER and zero units/opened!
    for want_units in [false, true] {
        let t = lab.next();
        let input = ActInput {
            audience: vec![Audience::Person(bob.person.0)],
            args: encode(&plain_key),
            ..ActInput::default()
        }
        .encode();
        let req = peer_request_from(
            &shallow,
            Some(&alice),
            &lab.gate,
            VERB_READ_PLAIN_FOR,
            input,
            world_a,
            want_units,
            t.recording.0,
        );
        let resp = lab
            .gate
            .serve_peer_read(peer_id, req, t)
            .expect("SC26 refusal returns PeerReadOutcome::Refused");
        assert!(
            resp.units.is_empty() && resp.opened.is_empty(),
            "refused peer read must ship zero units and zero opened"
        );
        match resp.outcome {
            PeerReadOutcome::Refused { refusal } => {
                assert_eq!(
                    refusal.word,
                    core_scope::words::AUDIENCE_WIDER,
                    "want_units={want_units}: {refusal:?}"
                );
            }
            other => panic!("expected Refused(AUDIENCE_WIDER), got {other:?}"),
        }
    }

    // 2a-bis. Reading a corrupt-lineage (`Held::Unreadable`) plain row is blocked at Layer 1
    // (`NarrowedView` F-T1-08): `serve_peer_read` returns `Done` with encoded `None` and ships
    // zero `units`, zero `opened`, and zero plaintext.
    for want_units in [false, true] {
        let t = lab.next();
        let input = ActInput {
            args: encode(&corrupt_key),
            ..ActInput::default()
        }
        .encode();
        let req = peer_request_from(
            &shallow,
            OWNER,
            &lab.gate,
            VERB_READ_PLAIN_FOR,
            input,
            world_a,
            want_units,
            t.recording.0,
        );
        let resp = lab
            .gate
            .serve_peer_read(peer_id, req, t)
            .expect("Layer-1 F-T1-08 blocks corrupt-lineage plain row as Done(None)");
        assert!(
            resp.units.is_empty() && resp.opened.is_empty(),
            "corrupt-lineage peer read must ship zero units and zero opened"
        );
        match resp.outcome {
            PeerReadOutcome::Done { output, served, .. } => {
                let got: Option<Vec<u8>> = decode(&output);
                assert!(
                    got.is_none(),
                    "want_units={want_units}: corrupt-lineage row must return None, got {got:?}"
                );
                assert!(
                    served.is_empty(),
                    "want_units={want_units}: corrupt-lineage plain row must not be served"
                );
                assert!(
                    !output
                        .windows(b"CORRUPT_PLAIN_SECRET".len())
                        .any(|w| w == b"CORRUPT_PLAIN_SECRET"),
                    "want_units={want_units}: zero plaintext may reach peer output"
                );
            }
            other => panic!("expected Done(None) at Layer 1, got {other:?}"),
        }
    }

    // 2b. Reading a row with `Sources::Unproved` (even as the Owner!) -> MUST be refused with SOURCE_UNPROVED!
    for want_units in [false, true] {
        let t = lab.next();
        let input = ActInput {
            args: encode(&unproved_key),
            ..ActInput::default()
        }
        .encode();
        let req = peer_request_from(
            &shallow,
            OWNER,
            &lab.gate,
            VERB_READ_PLAIN_FOR,
            input,
            world_a,
            want_units,
            t.recording.0,
        );
        let resp = lab
            .gate
            .serve_peer_read(peer_id, req, t)
            .expect("SC26 unproved refusal returns PeerReadOutcome::Refused");
        assert!(
            resp.units.is_empty() && resp.opened.is_empty(),
            "unproved peer read must ship zero units and zero opened"
        );
        match resp.outcome {
            PeerReadOutcome::Refused { refusal } => {
                assert_eq!(
                    refusal.word,
                    core_gate::judge::words::SOURCE_UNPROVED,
                    "want_units={want_units}: {refusal:?}"
                );
            }
            other => panic!("expected Refused(SOURCE_UNPROVED), got {other:?}"),
        }
    }

    // 2c. Shallow machine itself refuses a peer response that carries `SourcesWire::Unproved`
    // and caches zero units locally.
    let forged_calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    struct ForgedUnprovedPeer {
        calls: Arc<std::sync::atomic::AtomicUsize>,
        opened_key: RowKey,
    }
    impl PeerFetchPort for ForgedUnprovedPeer {
        fn fetch_read(
            &self,
            _to: MachineId,
            _request: &PeerReadRequest,
        ) -> Result<PeerReadResponse, Refusal> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(PeerReadResponse {
                outcome: PeerReadOutcome::Done {
                    output: encode(&Some(b"forged".to_vec())),
                    sources: SourcesWire::Unproved,
                    served: Vec::new(),
                    read_inside: Vec::new(),
                    shown: Vec::new(),
                    floor: None,
                },
                units: Vec::new(),
                opened: vec![self.opened_key.clone()],
            })
        }
    }
    let mut forged_shallow = lab.pair_shallow(
        Reach::Vault,
        Ports {
            peer_fetch: Some(Arc::new(ForgedUnprovedPeer {
                calls: forged_calls.clone(),
                opened_key: unproved_key.clone(),
            })),
            ..Ports::default()
        },
    );
    lab.exchange(&mut forged_shallow);
    let t_ms = lab.next().recording.0;
    let call = CallId::of(&[b"shallow-sc26-check"]);
    let ans = forged_shallow.call(
        CallReq {
            call,
            verb: VERB_READ_PLAIN_FOR,
            input: ActInput {
                args: encode(&unproved_key),
                ..ActInput::default()
            }
            .encode(),
            presented: alice.present(&forged_shallow, call, at(t_ms)),
            for_whom: None,
            place: world_a,
        },
        at(t_ms),
    );
    assert_eq!(refused(ans).word, core_gate::judge::words::SOURCE_UNPROVED);
    assert_eq!(
        forged_calls.load(Ordering::SeqCst),
        1,
        "shallow fetch port was invoked"
    );
    assert!(
        core_replica::follows_of(
            &forged_shallow.store.snapshot(),
            MachineId(forged_shallow.machine())
        )
        .is_none_or(|f| !f.opened.contains(&unproved_key)),
        "SC26-refused remote read must not record opened keys on shallow machine"
    );
}

/// Defect 3: Port-fill read verbs (`fills.is_some()`) and `Callers::CoreOnly` verbs are refused
/// when invoked directly by name over `serve_peer_read`.
#[test]
fn peer_read_refuses_port_fill_read_verb_by_name() {
    let mut lab = Lab::open(Rooting::Rooted, vec![security_pack()]);
    let w = world("fill-world");
    let mut shallow = lab.pair_shallow(Reach::Vault, Ports::default());
    lab.exchange(&mut shallow);
    let peer_id = MachineId(shallow.machine());

    for verb in [VERB_FILL_READ, VERB_CORE_ONLY_READ] {
        let t = lab.next();
        let req = peer_request_from(
            &shallow,
            OWNER,
            &lab.gate,
            verb.clone(),
            ActInput {
                args: encode(&()),
                ..ActInput::default()
            }
            .encode(),
            w,
            false,
            t.recording.0,
        );
        let err = lab
            .gate
            .serve_peer_read(peer_id, req, t)
            .expect_err("fills.is_some() and CoreOnly verbs must be refused over serve_peer_read");
        assert_eq!(err.word, core_gate::words::NO_SUCH_VERB, "verb={verb}");
    }
}

/// Defect 4: An opened entity on a shallow machine whose access is later narrowed on home
/// (higher sensitivity level, narrowed `row.readers`, or removed holder) disappears completely
/// from `replica.thin_index` — both because `take_row` drops stale thin-index rows when
/// `TABLE_ENTITY` lands and because `thin_index` step 3 skips any locally held target.
#[test]
fn opened_entity_narrowed_on_home_disappears_from_shallow_thin_index() {
    let mut lab = Lab::open(Rooting::Rooted, vec![security_pack()]);
    let w = world("narrow-world");
    let alice = lab.let_in(
        "Alice",
        &[
            powers::READ,
            powers::WORK,
            VERB_READ_PLAIN_FOR,
            VERB_READ_INNER,
        ],
    );
    let bob = lab.let_in("Bob", &[powers::READ, powers::WORK]);

    // Entity 1: starts PUBLIC, opened on shallow, then raised to SEALED on home.
    let e_level = put_entity_with_doc(
        &mut lab,
        Some(&alice),
        KIND_OPEN,
        "narrow-level",
        "Level Narrowed Note",
        "initial public text",
        level::PUBLIC,
        Vec::new(),
        w,
    );
    // Entity 2: starts open (`readers: None`), opened on shallow, then narrowed to `Readers::named([alice])`.
    let e_readers = put_entity_with_doc(
        &mut lab,
        Some(&alice),
        KIND_OPEN,
        "narrow-readers",
        "Readers Narrowed Note",
        "shared initially",
        level::PUBLIC,
        Vec::new(),
        w,
    );
    // Entity 3: held by Bob (`ReaderRule::Holders`), opened on shallow, then Bob removed as holder.
    let e_holder = put_entity_with_doc(
        &mut lab,
        Some(&bob),
        KIND_HELD,
        "narrow-holder",
        "Holder Narrowed Note",
        "bob held initially",
        level::PUBLIC,
        Vec::new(),
        w,
    );

    let online = Arc::new(AtomicBool::new(true));
    let clock_ms = Arc::new(AtomicU64::new(lab.next().recording.0));
    let home: Arc<Mutex<Option<Gate>>> = Arc::new(Mutex::new(None));

    // Pair shallow machine B (default Shallow residence) wired to home via SharedPeerFetch.
    let mut shallow = lab.pair_shallow(
        Reach::Vault,
        Ports {
            peer_fetch: Some(Arc::new(SharedPeerFetch {
                home: home.clone(),
                online: online.clone(),
                clock_ms: clock_ms.clone(),
            })),
            ..Ports::default()
        },
    );
    lab.exchange(&mut shallow);

    // Before opening: Bob sees all three titles via thin_index (unopened).
    let t_before = lab.next().recording.0;
    let before: ThinIndexSeen = decode(
        &done(call_on_at(
            &mut shallow,
            &bob,
            THIN_INDEX,
            &ThinIndexArgs::default(),
            w,
            t_before,
        ))
        .0,
    );
    let before_titles: Vec<&str> = before.items.iter().map(|i| i.title.as_str()).collect();
    assert!(before_titles.contains(&"Level Narrowed Note"));
    assert!(before_titles.contains(&"Readers Narrowed Note"));
    assert!(before_titles.contains(&"Holder Narrowed Note"));
    assert!(
        shallow
            .store
            .snapshot()
            .get(&thin_index_key(&entity_key(e_level)))
            .is_some(),
        "thin index exists before opening"
    );

    // Attach home gate to the peer fetch port.
    *home.lock().unwrap() = Some(lab.gate);

    // Bob opens all three entities on-demand on shallow machine B!
    for (idx, eid) in [e_level, e_readers, e_holder].into_iter().enumerate() {
        let ms = t_before + 100 + (idx as u64) * 10;
        clock_ms.store(ms, Ordering::SeqCst);
        let _: Option<DocumentSeen> = decode(
            &done(call_on_at(
                &mut shallow,
                &bob,
                memory_verbs::READ_DOCUMENT_AT,
                &DocumentAt {
                    document: core_rows::document::DocumentId::head(eid),
                    at: None,
                },
                w,
                ms,
            ))
            .0,
        );
        // Half 4b: landing the full entity row MUST have removed the stale thin_index row!
        assert!(
            shallow.store.snapshot().get(&entity_key(eid)).is_some(),
            "entity {eid:?} is now locally held on shallow"
        );
        assert!(
            shallow
                .store
                .snapshot()
                .get(&thin_index_key(&entity_key(eid)))
                .is_none(),
            "stale thin_index row must be deleted when full entity lands"
        );
    }

    // Sync Follows::opened back to home so home follows all three opened entities.
    let sync_t = at(t_before + 300);
    {
        let mut guard = home.lock().unwrap();
        let h = guard.as_mut().unwrap();
        assert!(exchange_until_quiet(h, &mut shallow, sync_t, 16).quiet);
    }

    // Now narrow access to all three entities on home!
    {
        let mut guard = home.lock().unwrap();
        let h = guard.as_mut().unwrap();
        let owner_person = h.first_person().unwrap();
        let t_narrow = at(t_before + 400);

        // (a) Raise `e_level` to `level::SEALED` (hidden from Bob).
        let call_lvl = CallId::of(&[b"narrow-level-put"]);
        let presented_lvl = h.present_signing_key(call_lvl, t_narrow).unwrap();
        done(
            h.call(
                CallReq {
                    call: call_lvl,
                    verb: memory_verbs::PUT_ENTITY,
                    input: ActInput {
                        place: Some(w),
                        args: encode(&PutEntityInput {
                            kind: KIND_OPEN,
                            label: "Level Narrowed Note".into(),
                            fields: BTreeMap::new(),
                            level: level::SEALED,
                            origin: b"narrow-level".to_vec(),
                            written_from: Vec::new(),
                        }),
                        ..ActInput::default()
                    }
                    .encode(),
                    presented: presented_lvl,
                    for_whom: None,
                    place: w,
                },
                t_narrow,
            ),
        );

        // (b) Narrow `e_readers`'s `row.readers` to Alice alone.
        let r_row = h.store.snapshot().get(&entity_key(e_readers)).unwrap();
        let narrowed_readers_batch = Batch::new().put(
            Draft::new(entity_key(e_readers), r_row.kind, r_row.place, r_row.body)
                .with_readers(Some(Readers::named([alice.person.0]))),
        );
        let plan_r = core_gate::open::plan_of(
            CallId::of(&[b"narrow-readers-commit"]),
            memory_verbs::PUT_ENTITY,
            Holder::person(owner_person),
            core_gate::Origin::Host,
            core_gate::ReceiptEnd::Applied,
            narrowed_readers_batch,
        );
        core_gate::commit::commit_at(h, plan_r, at(t_before + 410)).unwrap();

        // (c) Remove Bob from `e_holder`'s holders list via person-entity erase + `holders_without`.
        let bob_person_row = core_rows::store::RowKey::by_id(TABLE_ENTITY, bob.person.0);
        let erase_mark = core_memory::Mark::Erased {
            at: Moment(t_before + 420),
            case: bob_person_row.clone(),
            stage: core_memory::PresenceState::ErasedCompleteInVault,
            detail: None,
            kind: None,
        };
        let rm_batch = holders_without(&h.store.snapshot(), bob.person.0).put(Draft::of(
            core_memory::mark_key_of(&bob_person_row),
            core_memory::shapes::KIND_ERASE_MARK,
            Place::whole_world(w.world),
            &erase_mark,
        ));
        let plan_h = core_gate::open::plan_of(
            CallId::of(&[b"narrow-holder-commit"]),
            memory_verbs::PUT_ENTITY,
            Holder::person(owner_person),
            core_gate::Origin::Host,
            core_gate::ReceiptEnd::Applied,
            rm_batch,
        );
        core_gate::commit::commit_at(h, plan_h, at(t_before + 420)).unwrap();

        assert!(exchange_until_quiet(h, &mut shallow, at(t_before + 500), 16).quiet);
    }

    // Also plant a synthetic stale `replica.thin_index` row for `e_level` directly on shallow
    // (simulating pre-fix persisted state) to prove Half 4a (`view.get(&entry.target).is_some()`)
    // ALSO blocks stale thin-index leaks independently!
    {
        let stale_entry = ThinIndexEntry {
            target: entity_key(e_level),
            kind: KIND_OPEN,
            title: "Level Narrowed Note".into(),
            time: Moment(t_before),
        };
        let stale_bytes = core_rows::form::encode(&stale_entry).unwrap();
        let owner_person = shallow.first_person().unwrap();
        let plan_stale = core_gate::open::plan_of(
            CallId::of(&[b"plant-stale-thin"]),
            memory_verbs::PUT_ENTITY,
            Holder::person(owner_person),
            core_gate::Origin::Host,
            core_gate::ReceiptEnd::Applied,
            Batch::new().put(Draft::new(
                thin_index_key(&entity_key(e_level)),
                KIND_THIN_INDEX,
                w,
                stale_bytes,
            )),
        );
        core_gate::commit::commit_at(&mut shallow, plan_stale, at(t_before + 510)).unwrap();
    }

    // Cut link: Bob queries `replica.thin_index` on shallow -> ALL THREE narrowed entities MUST be gone!
    online.store(false, Ordering::SeqCst);
    let bob_after: ThinIndexSeen = decode(
        &done(call_on_at(
            &mut shallow,
            &bob,
            THIN_INDEX,
            &ThinIndexArgs::default(),
            w,
            t_before + 600,
        ))
        .0,
    );
    let bob_titles: Vec<&str> = bob_after.items.iter().map(|i| i.title.as_str()).collect();
    assert!(
        !bob_titles.contains(&"Level Narrowed Note"),
        "entity raised to SEALED must not leak from stale thin_index: {bob_titles:?}"
    );
    assert!(
        !bob_titles.contains(&"Readers Narrowed Note"),
        "entity with narrowed row.readers must not leak from thin_index: {bob_titles:?}"
    );
    assert!(
        !bob_titles.contains(&"Holder Narrowed Note"),
        "entity whose holder was removed must not leak from thin_index: {bob_titles:?}"
    );

    // Positive control: Alice still sees `e_readers` in `replica.thin_index`.
    let alice_after: ThinIndexSeen = decode(
        &done(call_on_at(
            &mut shallow,
            &alice,
            THIN_INDEX,
            &ThinIndexArgs::default(),
            w,
            t_before + 610,
        ))
        .0,
    );
    let alice_titles: Vec<&str> = alice_after.items.iter().map(|i| i.title.as_str()).collect();
    assert!(
        alice_titles.contains(&"Readers Narrowed Note"),
        "Alice still sees the entity restricted to Alice: {alice_titles:?}"
    );
}

/// Defect 5: An open-kind entity written with `written_from` a held source row gets a
/// `replica.thin_index` row restricted to the source's holders (never `readers: None`),
/// visible to the source's holder and hidden from callers who cannot read the held source.
#[test]
fn derived_open_entity_from_held_source_restricted_in_shallow_thin_index() {
    let mut lab = Lab::open(Rooting::Rooted, vec![security_pack()]);
    let w = world("lineage-thin-world");
    let alice = lab.let_in(
        "Alice",
        &[
            powers::READ,
            powers::WORK,
            VERB_READ_PLAIN_FOR,
            VERB_READ_INNER,
        ],
    );
    let bob = lab.let_in("Bob", &[powers::READ, powers::WORK]);

    // Alice writes a held source entity (`ReaderRule::Holders`).
    let held_src = put_entity_with_doc(
        &mut lab,
        Some(&alice),
        KIND_HELD,
        "held-src",
        "Alice Held Diary",
        "private diary words",
        level::PUBLIC,
        Vec::new(),
        w,
    );

    // Alice writes an OPEN-kind entity derived via `written_from: [held_src]`.
    let derived_open = put_entity_with_doc(
        &mut lab,
        Some(&alice),
        KIND_OPEN,
        "derived-open",
        "Derived From Held Diary",
        "summary of diary",
        level::PUBLIC,
        vec![entity_key(held_src)],
        w,
    );

    // Sync to a shallow machine B (never opening either entity!).
    let mut shallow = lab.pair_shallow(Reach::Vault, Ports::default());
    lab.exchange(&mut shallow);

    // Verify stored thin_index row on shallow B carries restricted readers (never `None`!).
    let derived_idx = thin_index_key(&entity_key(derived_open));
    let thin_row = shallow
        .store
        .snapshot()
        .get(&derived_idx)
        .expect("derived open entity has a thin index row on shallow");
    assert_eq!(
        thin_row.readers,
        Some(Readers::named([alice.person.0])),
        "derived open entity thin_index must inherit source holders restriction, never None"
    );

    // Offline `replica.thin_index`: Alice sees it, Bob MUST NOT see it!
    let t_ms = lab.next().recording.0;
    let alice_idx: ThinIndexSeen = decode(
        &done(call_on_at(
            &mut shallow,
            &alice,
            THIN_INDEX,
            &ThinIndexArgs::default(),
            w,
            t_ms,
        ))
        .0,
    );
    let alice_titles: Vec<&str> = alice_idx.items.iter().map(|i| i.title.as_str()).collect();
    assert!(
        alice_titles.contains(&"Derived From Held Diary"),
        "Alice (holder of source) must see derived open entity in thin_index: {alice_titles:?}"
    );

    let bob_idx: ThinIndexSeen = decode(
        &done(call_on_at(
            &mut shallow,
            &bob,
            THIN_INDEX,
            &ThinIndexArgs::default(),
            w,
            t_ms + 10,
        ))
        .0,
    );
    let bob_titles: Vec<&str> = bob_idx.items.iter().map(|i| i.title.as_str()).collect();
    assert!(
        !bob_titles.contains(&"Derived From Held Diary"),
        "Bob must NOT see open entity derived from Alice's held source in thin_index: {bob_titles:?}"
    );
    assert!(
        !bob_titles.contains(&"Alice Held Diary"),
        "Bob must NOT see Alice's held source in thin_index: {bob_titles:?}"
    );
}
