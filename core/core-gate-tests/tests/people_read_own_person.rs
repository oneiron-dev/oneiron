//! `people.read_own` answers the caller's own person (row people-read-own-person-by-proving-key):
//! the `PersonId` the Gate proved for this call from the key that signed its challenge. Through a
//! real rooted Gate whose Owner is ann, with bob let in on his own device's key and given the read
//! power: bob's key reads bob and never ann, ann's key reads ann, and neither read changes a row
//! or appends an act. A machine and a pack are no person and are refused as such, never answered
//! with the first person; a frame that does not decode is refused; neither `for_whom` nor bytes
//! the client sends move the answer off the proved person. A person without the read power is
//! refused by Grant, and `people.read` answers as before, labels and all.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::{Holder, pack_holder, powers};
use core_gate::call::{HandedValue, invitee::accept_on_own_proof};
use core_gate::core_body::all as core_verbs;
use core_gate::core_body::part_b::grant::GIVE;
use core_gate::core_body::part_b::people::{INVITE, InviteArgs, Invited, READ, READ_OWN, WhoIsIn};
use core_gate::core_body::part_b::words;
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::{CallAnswer, CallId, CallReq, CoreAnswer, CoreFacts, Gate, Ports, Receipt, Times};
use core_grant::fold::Give;
use core_grant::{GrantKind, Reach};
use core_pack_api::{ActContext, ActInput, PlaceFrom};
use core_people::{PeoplePart, PersonId, PersonKind, Presented};
use core_rows::scope::{Moment, ScopeValue};
use core_rows::store::RowKey;
use core_secret::{KeyHandle, Keystore};
use std::collections::BTreeMap;

const P: Purpose = Purpose::new("test.people_read_own_person");
/// The Gate's own tables (`gate.*`: its calls, receipts and measurements), no notion's state.
const GATE_TABLES: Name = Name::new("gate");

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

/// A device of a person's own, outside the Gate: its keystore and the one key it proves with.
struct Device {
    keys: Keystore,
    key: KeyHandle,
}

impl Device {
    fn new() -> Device {
        let mut keys = Keystore::in_memory();
        let key = keys.generate();
        Device { keys, key }
    }

    /// The device key's signature over the Gate's challenge for `call` at `t`.
    fn proof(&self, gate: &Gate, call: CallId, t: Times) -> Presented {
        let message = gate.challenge_for(call, t).message();
        let purpose = core_people::proof::PURPOSE_CALLER_PROOF;
        Presented::Key {
            key: self.keys.public(&self.key).unwrap(),
            signature: self.keys.sign(&self.key, purpose, &message).unwrap(),
        }
    }
}

/// The key that proves a call: ann's, the key this machine signs with, or a person's own device.
#[derive(Clone, Copy)]
enum Key<'a> {
    Ann,
    Device(&'a Device),
}

/// A real rooted vault of start A whose first person, and Owner, is ann.
fn open_gate() -> Gate {
    let gate = Gate::open(OpenArgs {
        store: StoreAt::InMemory,
        keystore: Keystore::in_memory(),
        compiled: Vec::new(),
        bodies: Vec::new(),
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "ann".into(),
        times: at(1_000),
    })
    .unwrap();
    assert!(gate.folded.rooted, "the vault is rooted");
    gate
}

/// The input frame of `verb` around `args`, as a client sends it.
fn frame(gate: &Gate, verb: &Name, args: Vec<u8>) -> Vec<u8> {
    let from = gate.tables.verbs.get(verb).unwrap().decl.place;
    ActInput {
        place: (from == PlaceFrom::Input).then_some(vault_place()),
        args,
        ..ActInput::default()
    }
    .encode()
}

/// The frame of a verb whose input form is `people.nothing`.
fn nothing(gate: &Gate, verb: &Name) -> Vec<u8> {
    frame(gate, verb, postcard::to_allocvec(&()).unwrap())
}

/// One call through `Gate::call` at the vault's place, proved by `key`, with the input bytes as
/// given and `for_whom` as the caller names it.
fn call(
    gate: &mut Gate,
    key: Key<'_>,
    verb: Name,
    input: Vec<u8>,
    for_whom: Option<Holder>,
    ms: u64,
) -> CallAnswer {
    let (id, t) = (
        CallId::of(&[verb.as_str().as_bytes(), &ms.to_le_bytes()]),
        at(ms),
    );
    let presented = match key {
        Key::Ann => gate.present_signing_key(id, t).unwrap(),
        Key::Device(device) => device.proof(gate, id, t),
    };
    let req = CallReq {
        call: id,
        verb,
        input,
        presented,
        for_whom,
        place: vault_place(),
    };
    gate.call(req, t)
}

fn done(answer: CallAnswer) -> (Vec<u8>, Receipt) {
    match answer {
        CallAnswer::Done { output, receipt } => (output, receipt),
        other => panic!("expected done: {other:?}"),
    }
}

/// The word of a refused call; a call that answered anything fails here.
fn refused(answer: CallAnswer) -> Name {
    match answer {
        CallAnswer::Refused { refusal, .. } => refusal.word,
        other => panic!("expected a refusal: {other:?}"),
    }
}

/// `people.read_own` through the Gate: the person it answers, and its receipt.
fn read_own(
    gate: &mut Gate,
    key: Key<'_>,
    input: Vec<u8>,
    for_whom: Option<Holder>,
    ms: u64,
) -> (PersonId, Receipt) {
    let (output, receipt) = done(call(gate, key, READ_OWN, input, for_whom, ms));
    (postcard::from_bytes(&output).unwrap(), receipt)
}

/// bob, let in by a link, who accepts on his own device's proof: in, with his key bound, and no
/// Grant yet.
fn let_in_bob(gate: &mut Gate) -> (PersonId, Device) {
    let invite = InviteArgs {
        kind: PersonKind::Human,
        label: "bob".into(),
        lasts: 86_400_000,
        by_link: true,
        asks_account: false,
    };
    let input = frame(gate, &INVITE, postcard::to_allocvec(&invite).unwrap());
    let (out, _) = done(call(gate, Key::Ann, INVITE, input, None, 1_100));
    let handed: HandedValue = postcard::from_bytes(&out).unwrap();
    let invited: Invited = postcard::from_bytes(&handed.answer).unwrap();
    let secret = handed.value.as_slice().try_into().unwrap();
    let device = Device::new();
    let (keys, key, invitation) = (&device.keys, &device.key, invited.invitation);
    let place = vault_place();
    let joined = accept_on_own_proof(gate, keys, key, invitation, secret, "bob", place, at(1_101));
    done(joined.unwrap());
    (invited.person, device)
}

/// ann gives `person` the read power over the whole vault.
fn give_read(gate: &mut Gate, person: PersonId, ms: u64) {
    let give = Give {
        holder: Holder::person(person),
        role: None,
        powers: [powers::READ].into_iter().collect(),
        reach: Reach::Vault,
        kind: GrantKind::Ordinary,
        line_maxima: Default::default(),
        widens: None,
    };
    let input = frame(gate, &GIVE, postcard::to_allocvec(&give).unwrap());
    done(call(gate, Key::Ann, GIVE, input, None, ms));
}

/// ann, and bob with his own device and the read power.
fn ann_and_bob(gate: &mut Gate) -> (PersonId, PersonId, Device) {
    let ann = gate.folded.people.first_person().unwrap();
    let (bob, device) = let_in_bob(gate);
    give_read(gate, bob, 1_200);
    assert_ne!(ann, bob);
    (ann, bob, device)
}

/// What a read leaves as it was: every row outside the Gate's own tables, byte for byte, and the
/// people the fold holds.
fn state(gate: &Gate) -> (BTreeMap<RowKey, Vec<u8>>, PeoplePart) {
    let view = gate.store.snapshot();
    let rows = view
        .raw_rows()
        .filter(|(key, _)| !key.table.is_under(&GATE_TABLES))
        .map(|(key, row)| (key.clone(), row.to_stored()))
        .collect();
    (rows, gate.folded.people.clone())
}

/// The registered body of `people.read_own`, run as `actor` for `for_whom` on `input`, as the
/// Gate runs it once a call is proved and judged.
fn run_body(
    gate: &Gate,
    actor: Holder,
    for_whom: Holder,
    input: &[u8],
) -> Result<CoreAnswer, Refusal> {
    let verb = core_verbs().into_iter().find(|v| v.decl.name == READ_OWN);
    let verb = verb.expect("people.read_own is a verb of the core");
    let times = at(5_000);
    let view = gate.store.snapshot();
    let cx = ActContext {
        actor,
        for_whom,
        place: vault_place(),
        settings: Default::default(),
        at: times.recording,
        act: Id::of(P, &[&actor.id.to_stored(), &for_whom.id.to_stored(), input]),
        scope: ScopeValue::nothing(actor.id, times.authority),
    };
    let facts = CoreFacts {
        folded: &gate.folded,
        tables: &gate.tables,
        machine: gate.machine,
        copy: gate.copy,
        times,
        signer: None,
        large_bytes_of: &|key| view.blobs_of_row(key),
        called_by: None,
        parent_fields: &[],
        children_in_vault: &|key, field| core_memory::children_of(&view, key, field),
        owner_access_of: &|| core_decls::grant::OwnerAccess::Closed,
    };
    (verb.run)(&cx, &view, input, &facts)
}

/// The person a body's answer names, after checking it wrote nothing and appended no act.
fn answered(answer: Result<CoreAnswer, Refusal>) -> PersonId {
    let answer = answer.expect("the body answers a person");
    assert!(answer.batch.is_empty(), "the body writes no row");
    assert!(answer.acts.is_empty(), "the body appends no act");
    postcard::from_bytes(&answer.output).unwrap()
}

#[test]
fn bobs_key_reads_bob_and_anns_key_reads_ann_and_nothing_changes() {
    let mut gate = open_gate();
    let (ann, bob, device) = ann_and_bob(&mut gate);
    let decl = &gate.tables.verbs.get(&READ_OWN).unwrap().decl;
    let forms = (decl.input.as_str(), decl.output.as_str());
    assert_eq!(forms, ("people.nothing", "people.person"));
    assert_eq!(decl.power, powers::READ);
    assert!(!decl.is_write(), "people.read_own is a read");

    let before = state(&gate);
    let input = nothing(&gate, &READ_OWN);
    let (person, receipt) = read_own(&mut gate, Key::Device(&device), input, None, 1_300);
    assert_eq!(person, bob, "bob's key reads bob's own PersonId");
    assert_ne!(person, ann, "and never ann's, the first person's");
    assert_eq!(receipt.actor, Holder::person(bob));
    assert!(receipt.acts.is_empty(), "the read appends no act");
    assert!(receipt.changed.is_empty(), "the read commits no row");
    assert!(
        state(&gate) == before,
        "every row and the people are as they were"
    );

    let input = nothing(&gate, &READ_OWN);
    let (person, receipt) = read_own(&mut gate, Key::Ann, input, None, 1_400);
    assert_eq!(person, ann, "ann's key reads ann's own PersonId");
    assert_eq!(receipt.actor, Holder::person(ann));
    assert!(receipt.acts.is_empty() && receipt.changed.is_empty());
    assert!(
        state(&gate) == before,
        "every row and the people are as they were"
    );

    let unit = nothing(&gate, &READ_OWN);
    let as_bob = Holder::person(bob);
    assert_eq!(answered(run_body(&gate, as_bob, as_bob, &unit)), bob);
}

#[test]
fn a_machine_or_a_pack_is_refused_as_no_person_and_never_read_as_ann() {
    let mut gate = open_gate();
    let (ann, _, _) = ann_and_bob(&mut gate);
    assert_eq!(
        words::ACTOR_NOT_A_PERSON,
        Name::new("gate.actor_not_a_person")
    );
    let unit = nothing(&gate, &READ_OWN);
    let machine = Holder::machine(gate.machine);
    let pack = pack_holder(&Name::new("notes"));
    for actor in [machine, pack] {
        for for_whom in [actor, Holder::person(ann)] {
            let refusal = run_body(&gate, actor, for_whom, &unit).expect_err("no person is proved");
            assert_eq!(
                refusal.word,
                words::ACTOR_NOT_A_PERSON,
                "{actor:?} for {for_whom:?}"
            );
        }
    }
}

#[test]
fn a_bad_frame_is_refused_and_neither_for_whom_nor_sent_bytes_move_the_proved_person() {
    let mut gate = open_gate();
    let (ann, bob, device) = ann_and_bob(&mut gate);
    let bad = vec![0xFF; 4];
    let refusal = run_body(&gate, Holder::person(bob), Holder::person(bob), &bad);
    assert_eq!(
        refusal.expect_err("not a frame").word,
        words::INPUT_UNREADABLE
    );
    let at_door = call(&mut gate, Key::Device(&device), READ_OWN, bad, None, 1_300);
    assert_eq!(refused(at_door), core_pack_api::words::INPUT_FRAME);

    let input = nothing(&gate, &READ_OWN);
    let for_ann = Some(Holder::person(ann));
    let (person, receipt) = read_own(&mut gate, Key::Device(&device), input, for_ann, 1_400);
    assert_eq!(person, bob, "bob's call for ann still reads bob");
    assert_eq!(
        (receipt.actor, receipt.for_whom),
        (Holder::person(bob), Holder::person(ann))
    );
    let input = nothing(&gate, &READ_OWN);
    let for_bob = Some(Holder::person(bob));
    let (person, _) = read_own(&mut gate, Key::Ann, input, for_bob, 1_500);
    assert_eq!(person, ann, "ann's call for bob still reads ann");

    let anns_id = frame(&gate, &READ_OWN, postcard::to_allocvec(&ann).unwrap());
    let (person, _) = read_own(
        &mut gate,
        Key::Device(&device),
        anns_id.clone(),
        None,
        1_600,
    );
    assert_eq!(person, bob, "ann's id in bob's input does not make bob ann");

    let (as_bob, as_ann) = (Holder::person(bob), Holder::person(ann));
    let unit = nothing(&gate, &READ_OWN);
    assert_eq!(answered(run_body(&gate, as_bob, as_ann, &unit)), bob);
    assert_eq!(answered(run_body(&gate, as_bob, as_bob, &anns_id)), bob);
}

#[test]
fn without_the_read_power_a_person_is_refused_and_people_read_is_unchanged() {
    let mut gate = open_gate();
    let ann = gate.folded.people.first_person().unwrap();
    let (bob, device) = let_in_bob(&mut gate);
    let input = nothing(&gate, &READ_OWN);
    let no_power = call(
        &mut gate,
        Key::Device(&device),
        READ_OWN,
        input,
        None,
        1_150,
    );
    assert_eq!(refused(no_power), core_grant::words::MISSING_POWER);
    give_read(&mut gate, bob, 1_200);
    let input = nothing(&gate, &READ_OWN);
    let (person, _) = read_own(&mut gate, Key::Device(&device), input, None, 1_300);
    assert_eq!(person, bob, "with the read power, bob reads bob");

    let decl = &gate.tables.verbs.get(&READ).unwrap().decl;
    let forms = (decl.input.as_str(), decl.output.as_str());
    assert_eq!(forms, ("people.nothing", "people.who_is_in"));
    assert_eq!(decl.power, powers::READ);
    let both = [(ann, "ann"), (bob, "bob")];
    for (key, ms) in [(Key::Ann, 1_400), (Key::Device(&device), 1_500)] {
        let input = nothing(&gate, &READ);
        let (out, _) = done(call(&mut gate, key, READ, input, None, ms));
        let who: WhoIsIn = postcard::from_bytes(&out).unwrap();
        assert_eq!(who.people.len(), both.len(), "{who:?}");
        let people: Vec<PersonId> = who.people.iter().map(|(p, _)| *p).collect();
        let labelled: Vec<PersonId> = who.labels.iter().map(|(p, _)| *p).collect();
        assert_eq!(labelled, people, "one label a person, in the same order");
        for (person, label) in both {
            assert!(who.people.contains(&(person, PersonKind::Human)), "{who:?}");
            let found = who.labels.iter().find(|(p, _)| *p == person);
            assert_eq!(found.map(|(_, l)| l.as_str()), Some(label));
        }
    }
}
