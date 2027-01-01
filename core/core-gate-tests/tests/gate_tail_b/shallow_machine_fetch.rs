//! A thin index entry or a peer read must give no more access than the current source rows.

use crate::laboratory::*;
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
    ActInput, Audience, Callers, PortDecl, PortOperation, Reach as PortReach, ShownTo, VerbDecl,
};
use core_replica::{KIND_THIN_INDEX, ThinIndexEntry, thin_index_key};
use core_rows::memory::{EntityId, KIND_LINEAGE, Source, TABLE_ENTITY};
use core_rows::readers::Readers;
use core_rows::scope::{Moment, Place, level};
use core_rows::store::{Batch, DocumentForm, Draft, KindDecl, ReaderRule, RowKey, Shape, View};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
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
    let entity = |kind| {
        KindDecl::new(
            kind,
            TABLE_ENTITY,
            Shape::Entity {
                document: Some(DocumentForm::Text),
            },
        )
    };
    let mut open = entity(KIND_OPEN);
    open.indexed.words = true;
    let held = entity(KIND_HELD).read_by(ReaderRule::Holders);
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
    d.grant_asked.powers.extend([
        powers::READ,
        VERB_FILL_READ,
        VERB_READ_PLAIN_FOR,
        VERB_READ_INNER,
    ]);

    pack_of(d, |run| {
        if *run.verb == VERB_READ_PLAIN_FOR {
            let key: RowKey = run.args();
            let row = run.view.get(&key);
            return Ok(says(&row.map(|r| r.body)));
        }
        if *run.verb == VERB_READ_INNER {
            let key: RowKey = run.args();
            let frame = plain_input(&key).encode();
            return run.relay(&memory_verbs::READ_ROW, &frame);
        }
        Ok(says(&"filled"))
    })
}

fn with_alice() -> (Lab, Device) {
    let mut lab = Lab::with_packs(vec![security_pack()]);
    let alice = lab.let_in(
        "Alice",
        &[
            powers::READ,
            powers::WORK,
            VERB_READ_PLAIN_FOR,
            VERB_READ_INNER,
        ],
    );
    (lab, alice)
}

fn entity(kind: Name, number: u64, title: &str) -> PutEntityInput {
    entity_input(kind, number.to_le_bytes(), title, level::PUBLIC)
}

fn write(
    lab: &mut Lab,
    author: &Device,
    place: Place,
    input: &PutEntityInput,
    text: &str,
) -> EntityId {
    let key: RowKey = lab.read_at(author, memory_verbs::PUT_ENTITY, input, place);
    let id = entity_of(&key);
    let splice = DocumentEditForm::splice(id, 0, 0, text.into(), Source::UserStated, vec![]);
    let _: DocumentEdited = lab.read_at(author, memory_verbs::EDIT_DOCUMENT, &splice, place);
    id
}

fn paired(
    lab: &mut Lab,
    reach: Reach,
    peer_fetch: Option<Arc<dyn PeerFetchPort + Send + Sync>>,
) -> Gate {
    let mut peer = lab.pair_shallow(
        reach,
        Ports {
            peer_fetch,
            ..Ports::default()
        },
    );
    lab.exchange(&mut peer);
    peer
}

struct Link<'a> {
    home: &'a mut Lab,
    peer: Gate,
    place: Place,
}

impl<'a> Link<'a> {
    fn new(home: &'a mut Lab, reach: Reach, place: Place) -> Self {
        let peer = paired(home, reach, None);
        Self { home, peer, place }
    }

    fn read(
        &mut self,
        caller: Option<&Device>,
        verb: Name,
        input: ActInput,
        want_units: bool,
    ) -> Result<PeerReadResponse, Refusal> {
        let t = self.home.next();
        let call = CallId::of(&[
            b"peer-req",
            verb.as_str().as_bytes(),
            &t.recording.0.to_le_bytes(),
        ]);
        let gate = &mut self.home.gate;
        let presented = match caller {
            Some(device) => device.present(&self.peer, call, t),
            None => key_proof(
                &gate.keystore,
                &gate.signing_key.unwrap(),
                &self.peer,
                call,
                t,
            ),
        };
        let request = PeerReadRequest {
            from_machine: MachineId(self.peer.machine()),
            challenge: self.peer.challenge_for(call, t),
            presented: PresentedWire::from(&presented),
            for_whom: None,
            verb,
            input: input.encode(),
            place: self.place,
            want_units,
        };
        gate.serve_peer_read(request.from_machine, request, t)
    }
}

#[test]
fn peer_read_refuses_act_input_place_and_served_rows_outside_peer_carriage() {
    use core_replica::words::NOT_CARRIED_HERE;
    let (mut lab, alice) = with_alice();
    let a = world("world-a");
    let b = world("world-b");
    let visible = write(
        &mut lab,
        &alice,
        a,
        &entity(KIND_OPEN, 1, "World A Alpha"),
        "alpha text",
    );
    let hidden = write(
        &mut lab,
        &alice,
        b,
        &entity(KIND_OPEN, 2, "World B Secret"),
        "world b text",
    );
    let mut link = Link::new(&mut lab, Reach::At(a), a);
    let alice = Some(&alice);
    for want_units in [false, true] {
        let select = ActInput {
            place: Some(b),
            ..plain_input(&TableSelection {
                table: TABLE_ENTITY,
                limit: 10,
            })
        };
        for (verb, args) in [
            (memory_verbs::READ_BY_PLACE, select),
            (memory_verbs::READ_ROW, plain_input(&entity_key(hidden))),
            (VERB_READ_INNER, plain_input(&entity_key(hidden))),
        ] {
            let error = link
                .read(alice, verb.clone(), args, want_units)
                .unwrap_err();
            assert_eq!(error.word, NOT_CARRIED_HERE, "{verb} units={want_units}");
        }
    }
    let key = entity_key(visible);
    let resp = link
        .read(alice, memory_verbs::READ_ROW, plain_input(&key), true)
        .unwrap();
    let PeerReadOutcome::Done {
        output,
        sources,
        served,
        ..
    } = resp.outcome
    else {
        panic!("visible row refused")
    };
    assert_eq!(decode::<Option<SeenRow>>(&output).unwrap().key, key);
    assert!(matches!(sources, SourcesWire::Proved(s) if !s.is_empty()));
    assert!(served.iter().any(|row| row.key == key));
}

fn derived(lab: &mut Lab, place: Place, label: &str, lineage: Vec<u8>) -> RowKey {
    let key = RowKey::by_id(KIND_PLAIN, id(label));
    lab.plant(
        Batch::new()
            .put(Draft::of(key.clone(), KIND_PLAIN, place, &label))
            .put(Draft::new(lineage_key(&key), KIND_LINEAGE, place, lineage)),
    );
    key
}

#[test]
fn peer_read_enforces_sc26_audience_binding_and_unproved_sources() {
    use core_gate::judge::words::SOURCE_UNPROVED;
    use core_scope::words::AUDIENCE_WIDER;
    let (mut lab, alice) = with_alice();
    let a = world("sc26-world-a");
    let b = world("sc26-world-b");
    let bob = lab.let_in("Bob", &[]);
    lab.give_at(bob.holder(), &[powers::READ], a);
    let mut source = entity(KIND_OPEN, 3, "World B Source");
    source.level = level::PRIVATE;
    let src = write(&mut lab, &alice, b, &source, "confidential world b source");
    let lineage = core_memory::lineage_for(&lab.rows(), &[entity_key(src)]).unwrap();
    let plain = derived(&mut lab, a, "derived summary words", encode(&lineage));
    const SECRET: &str = "CORRUPT_PLAIN_SECRET";
    let corrupt = derived(&mut lab, a, SECRET, vec![0xff, 0xfe, 0xfd]);
    let missing = RowKey::new(KIND_PLAIN, b"missing-src".to_vec());
    let unknown = core_memory::Lineage {
        written_from: [missing.clone()].into_iter().collect(),
        sources: [(missing, core_memory::SourceMark::Unknown)]
            .into_iter()
            .collect(),
        sealed: None,
        kept_levels: BTreeMap::new(),
    };
    let unproved = derived(&mut lab, a, "unproved words", encode(&unknown));
    let mut link = Link::new(&mut lab, Reach::Vault, a);
    for want_units in [false, true] {
        let audience = ActInput {
            audience: vec![Audience::Person(bob.person.0)],
            ..plain_input(&plain)
        };
        for (who, args, word) in [
            (Some(&alice), audience, AUDIENCE_WIDER),
            (OWNER, plain_input(&unproved), SOURCE_UNPROVED),
        ] {
            let resp = link
                .read(who, VERB_READ_PLAIN_FOR, args, want_units)
                .unwrap();
            assert!(resp.units.is_empty() && resp.opened.is_empty());
            let PeerReadOutcome::Refused { refusal } = resp.outcome else {
                panic!("expected {word}")
            };
            assert_eq!(refusal.word, word, "units={want_units}");
        }
        let resp = link
            .read(
                OWNER,
                VERB_READ_PLAIN_FOR,
                plain_input(&corrupt),
                want_units,
            )
            .unwrap();
        assert!(resp.units.is_empty() && resp.opened.is_empty());
        let PeerReadOutcome::Done { output, served, .. } = resp.outcome else {
            panic!("a corrupt lineage must hide the row")
        };
        assert_eq!(decode::<Option<Vec<u8>>>(&output), None);
        assert!(served.is_empty());
        assert!(!output.windows(SECRET.len()).any(|w| w == SECRET.as_bytes()));
    }

    let remote = Arc::new(UnprovedPeer {
        calls: AtomicUsize::new(0),
        opened: unproved.clone(),
    });
    let mut shallow = paired(&mut lab, Reach::Vault, Some(remote.clone()));
    let t = lab.next();
    let call = CallId::of(&[b"shallow-sc26-check"]);
    let req = CallReq {
        call,
        verb: VERB_READ_PLAIN_FOR,
        input: plain_input(&unproved).encode(),
        presented: alice.present(&shallow, call, t),
        for_whom: None,
        place: a,
    };
    assert_eq!(refused(shallow.call(req, t)).word, SOURCE_UNPROVED);
    assert_eq!(remote.calls.load(Ordering::SeqCst), 1);
    let follows = core_replica::follows_of(&shallow.store.snapshot(), MachineId(shallow.machine()));
    assert!(follows.is_none_or(|f| !f.opened.contains(&unproved)));
}

struct UnprovedPeer {
    calls: AtomicUsize,
    opened: RowKey,
}

impl PeerFetchPort for UnprovedPeer {
    fn fetch_read(&self, _: MachineId, _: &PeerReadRequest) -> Result<PeerReadResponse, Refusal> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(PeerReadResponse {
            outcome: PeerReadOutcome::Done {
                output: encode(&Some(b"forged".to_vec())),
                sources: SourcesWire::Unproved,
                served: vec![],
                read_inside: vec![],
                shown: vec![],
                floor: None,
            },
            units: vec![],
            opened: vec![self.opened.clone()],
        })
    }
}

#[test]
fn peer_read_refuses_port_fill_read_verb_by_name() {
    let mut lab = Lab::with_packs(vec![security_pack()]);
    let mut link = Link::new(&mut lab, Reach::Vault, world("fill-world"));
    for verb in [VERB_FILL_READ, VERB_CORE_ONLY_READ] {
        for want_units in [false, true] {
            let err = link
                .read(OWNER, verb.clone(), plain_input(&()), want_units)
                .unwrap_err();
            assert_eq!(err.word, core_gate::words::NO_SUCH_VERB, "{verb}");
        }
    }
}

#[derive(Default)]
struct Home(Mutex<Option<Gate>>);

impl PeerFetchPort for Home {
    fn fetch_read(
        &self,
        _: MachineId,
        request: &PeerReadRequest,
    ) -> Result<PeerReadResponse, Refusal> {
        let mut guard = self.0.lock().unwrap();
        let gate = guard
            .as_mut()
            .ok_or_else(|| Refusal::new(core_replica::words::PEER_UNREACHABLE, "link cut"))?;
        gate.serve_peer_read(
            request.from_machine,
            request.clone(),
            at(request.challenge.at.0),
        )
    }
}

fn titles(peer: &mut Gate, who: &Device, place: Place, ms: u64) -> Vec<String> {
    let answer = call_on_at(peer, who, THIN_INDEX, &ThinIndexArgs::default(), place, ms);
    let index: ThinIndexSeen = done_as(answer);
    index.items.into_iter().map(|item| item.title).collect()
}

fn commit(gate: &mut Gate, batch: Batch, ms: u64) {
    let call = CallId::of(&[b"narrow", &ms.to_le_bytes()]);
    let owner = Holder::person(gate.first_person().unwrap());
    let plan = core_gate::open::plan_of(
        call,
        memory_verbs::PUT_ENTITY,
        owner,
        core_gate::Origin::Host,
        core_gate::ReceiptEnd::Applied,
        batch,
    );
    core_gate::commit::commit_at(gate, plan, at(ms)).unwrap();
}

#[test]
fn opened_entity_narrowed_on_home_disappears_from_shallow_thin_index() {
    let (mut lab, alice) = with_alice();
    let w = world("narrow-world");
    let bob = lab.let_in("Bob", &[powers::READ, powers::WORK]);
    let mut level_note = entity(KIND_OPEN, 4, "Level Narrowed Note");
    let reader_note = entity(KIND_OPEN, 5, "Readers Narrowed Note");
    let holder_note = entity(KIND_HELD, 6, "Holder Narrowed Note");
    let level_id = write(&mut lab, &alice, w, &level_note, "initial public text");
    let readers_id = write(&mut lab, &alice, w, &reader_note, "shared initially");
    let holder_id = write(&mut lab, &bob, w, &holder_note, "bob held initially");

    let link = Arc::new(Home::default());
    let mut shallow = paired(&mut lab, Reach::Vault, Some(link.clone()));
    let start = lab.next().recording.0;
    let before = titles(&mut shallow, &bob, w, start);
    let labels = [&level_note.label, &reader_note.label, &holder_note.label];
    assert!(
        labels.iter().all(|title| before.contains(title)),
        "{before:?}"
    );
    let key = entity_key(level_id);
    let thin = thin_index_key(&key);
    assert!(shallow.store.snapshot().get(&thin).is_some());
    *link.0.lock().unwrap() = Some(lab.gate);
    for (i, id) in [level_id, readers_id, holder_id].into_iter().enumerate() {
        let ms = start + 100 + i as u64 * 10;
        let doc = DocumentAt {
            document: core_rows::document::DocumentId::head(id),
            at: None,
        };
        let ans = call_on_at(
            &mut shallow,
            &bob,
            memory_verbs::READ_DOCUMENT_AT,
            &doc,
            w,
            ms,
        );
        let seen: Option<DocumentSeen> = done_as(ans);
        assert!(seen.is_some(), "{id:?}");
        let rows = shallow.store.snapshot();
        assert!(rows.get(&entity_key(id)).is_some());
        assert!(rows.get(&thin_index_key(&entity_key(id))).is_none());
    }
    let mut home = link.0.lock().unwrap().take().unwrap();
    assert!(exchange_until_quiet(&mut home, &mut shallow, at(start + 300), 16).quiet);

    level_note.level = level::SEALED;
    let t = at(start + 400);
    let call = CallId::of(&[b"narrow-level-put"]);
    done(
        home.call(
            CallReq {
                call,
                verb: memory_verbs::PUT_ENTITY,
                input: ActInput {
                    place: Some(w),
                    ..plain_input(&level_note)
                }
                .encode(),
                presented: home.present_signing_key(call, t).unwrap(),
                for_whom: None,
                place: w,
            },
            t,
        ),
    );

    let readers_key = entity_key(readers_id);
    let row = home.store.snapshot().get(&readers_key).unwrap();
    let narrowed = Draft::new(readers_key, row.kind, row.place, row.body)
        .with_readers(Some(Readers::named([alice.person.0])));
    commit(&mut home, Batch::new().put(narrowed), start + 410);
    let person = RowKey::by_id(TABLE_ENTITY, bob.person.0);
    let mark = core_memory::Mark::Erased {
        at: Moment(start + 420),
        case: person.clone(),
        stage: core_memory::PresenceState::ErasedCompleteInVault,
        detail: None,
        kind: None,
    };
    let removed = holders_without(&home.store.snapshot(), bob.person.0).put(Draft::of(
        core_memory::mark_key_of(&person),
        core_memory::shapes::KIND_ERASE_MARK,
        w,
        &mark,
    ));
    commit(&mut home, removed, start + 420);
    assert!(exchange_until_quiet(&mut home, &mut shallow, at(start + 500), 16).quiet);

    // An old summary can remain after the full entity's audience narrows.
    let stale = ThinIndexEntry {
        target: key,
        kind: KIND_OPEN,
        title: level_note.label.clone(),
        time: Moment(start),
    };
    let draft = Draft::new(
        thin,
        KIND_THIN_INDEX,
        w,
        core_rows::form::encode(&stale).unwrap(),
    );
    commit(&mut shallow, Batch::new().put(draft), start + 510);
    let after = titles(&mut shallow, &bob, w, start + 600);
    assert!(
        labels.iter().all(|title| !after.contains(title)),
        "{after:?}"
    );
    assert!(titles(&mut shallow, &alice, w, start + 610).contains(&reader_note.label));
}

#[test]
fn derived_open_entity_from_held_source_restricted_in_shallow_thin_index() {
    let (mut lab, alice) = with_alice();
    let w = world("lineage-thin-world");
    let bob = lab.let_in("Bob", &[powers::READ, powers::WORK]);
    let diary = entity(KIND_HELD, 7, "Alice Held Diary");
    let source = write(&mut lab, &alice, w, &diary, "private diary words");
    let mut summary = entity(KIND_OPEN, 8, "Derived From Held Diary");
    summary.written_from.push(entity_key(source));
    let id = write(&mut lab, &alice, w, &summary, "summary of diary");
    let mut shallow = paired(&mut lab, Reach::Vault, None);
    let key = thin_index_key(&entity_key(id));
    let row = shallow.store.snapshot().get(&key).unwrap();
    assert_eq!(row.readers, Some(Readers::named([alice.person.0])));
    let ms = lab.next().recording.0;
    assert!(titles(&mut shallow, &alice, w, ms).contains(&summary.label));
    let bob_sees = titles(&mut shallow, &bob, w, ms + 10);
    assert!(!bob_sees.contains(&summary.label));
    assert!(!bob_sees.contains(&diary.label));
}
