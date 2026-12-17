//! `people.read` carries the person's label (row
//! app-people-read-carries-the-persons-label): beside who is in, with
//! their kind, as it was, each returned person carries the stored
//! display label of their person row, in the same order. Through a
//! real rooted Gate: the first person and a second person let in by
//! invitation are read with their exact labels, a person put out is
//! in neither list, and the read leaves their rows as they were.

use core_base::register::Name;
use core_gate::call::{HandedValue, invitee::accept_on_own_proof};
use core_gate::core_body::part_b::people::{
    INVITE, InviteArgs, Invited, PUT_OUT, PutOutArgs, READ, WhoIsIn,
};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::{CallAnswer, CallId, CallReq, Gate, Ports, Times};
use core_pack_api::{ActInput, PlaceFrom};
use core_people::acts::PutOutHow;
use core_people::{PersonId, PersonKind};
use core_rows::scope::Moment;
use core_secret::Keystore;
use serde::Serialize;

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn open_gate() -> Gate {
    Gate::open(OpenArgs {
        store: StoreAt::InMemory,
        keystore: Keystore::in_memory(),
        compiled: Vec::new(),
        bodies: Vec::new(),
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Alice Owner".into(),
        times: at(1_000),
    })
    .unwrap()
}

/// The first Owner's call at the vault's own place.
fn owner(gate: &mut Gate, name: &str, verb: Name, args: &impl Serialize, ms: u64) -> CallAnswer {
    let (id, t, place) = (
        CallId::of(&[name.as_bytes(), &ms.to_le_bytes()]),
        at(ms),
        vault_place(),
    );
    let from = gate.tables.verbs.get(&verb).unwrap().decl.place;
    let input = ActInput {
        place: (from == PlaceFrom::Input).then_some(place),
        args: postcard::to_allocvec(args).unwrap(),
        ..ActInput::default()
    }
    .encode();
    let presented = gate.present_signing_key(id, t).unwrap();
    let req = CallReq {
        call: id,
        verb,
        input,
        presented,
        for_whom: None,
        place,
    };
    gate.call(req, t)
}

fn done(answer: CallAnswer) -> Vec<u8> {
    match answer {
        CallAnswer::Done { output, .. } => output,
        other => panic!("expected done: {other:?}"),
    }
}

/// A person let in by a link, who accepts on their own device's proof.
fn let_in(gate: &mut Gate, label: &str, ms: u64) -> PersonId {
    let invite = InviteArgs {
        kind: PersonKind::Human,
        label: label.into(),
        lasts: 86_400_000,
        by_link: true,
        asks_account: false,
    };
    let name = format!("invite {label}");
    let out = done(owner(gate, &name, INVITE, &invite, ms));
    let handed: HandedValue = postcard::from_bytes(&out).unwrap();
    let invited: Invited = postcard::from_bytes(&handed.answer).unwrap();
    let secret = handed.value.as_slice().try_into().unwrap();
    let mut keys = Keystore::in_memory();
    let key = keys.generate();
    let joined = accept_on_own_proof(
        gate,
        &keys,
        &key,
        invited.invitation,
        secret,
        "accept",
        vault_place(),
        at(ms + 1),
    );
    done(joined.unwrap());
    invited.person
}

fn read_who(gate: &mut Gate, ms: u64) -> WhoIsIn {
    postcard::from_bytes(&done(owner(gate, "who is in", READ, &(), ms))).unwrap()
}

/// The person ids of `who.people` and `who.labels` are one list, in
/// the same order, and each label is the stored label of its person.
fn assert_labels(who: &WhoIsIn, expected: &[(PersonId, PersonKind, &str)]) {
    assert_eq!(who.people.len(), expected.len());
    for (person, kind, _) in expected {
        assert!(
            who.people.contains(&(*person, *kind)),
            "the expected person is in: {who:?}"
        );
    }
    let people_ids: Vec<PersonId> = who.people.iter().map(|(p, _)| *p).collect();
    let label_ids: Vec<PersonId> = who.labels.iter().map(|(p, _)| *p).collect();
    assert_eq!(label_ids, people_ids);
    for (person, _, label) in expected {
        let found = who.labels.iter().find(|(p, _)| p == person);
        assert_eq!(found.map(|(_, l)| l.as_str()), Some(*label));
    }
}

#[test]
fn people_read_carries_each_persons_kept_label() {
    let mut gate = open_gate();
    let first = gate.folded.people.first_person().unwrap();
    let second = let_in(&mut gate, "Bob Member", 1_100);

    let view = gate.store.snapshot();
    let first_label = core_people::person::read_person(&view, &first)
        .unwrap()
        .label;
    let second_label = core_people::person::read_person(&view, &second)
        .unwrap()
        .label;
    assert_eq!(first_label, "Alice Owner");
    assert_eq!(second_label, "Bob Member");
    let before_in = gate.folded.people.everyone_in();
    let before_rows: Vec<_> = before_in
        .iter()
        .map(|p| core_people::person::read_person(&view, p))
        .collect();

    let who = read_who(&mut gate, 1_200);
    assert_eq!(gate.folded.people.everyone_in(), before_in);
    let after_view = gate.store.snapshot();
    let after_rows: Vec<_> = before_in
        .iter()
        .map(|p| core_people::person::read_person(&after_view, p))
        .collect();
    assert_eq!(
        after_rows, before_rows,
        "the read left every person row as it was"
    );
    assert_labels(
        &who,
        &[
            (first, PersonKind::Human, "Alice Owner"),
            (second, PersonKind::Human, "Bob Member"),
        ],
    );

    let out = PutOutArgs {
        person: second,
        how: PutOutHow::Remove,
    };
    done(owner(&mut gate, "put out", PUT_OUT, &out, 1_300));

    let after = read_who(&mut gate, 1_400);
    assert_labels(&after, &[(first, PersonKind::Human, "Alice Owner")]);
    assert!(!after.people.iter().any(|(p, _)| *p == second));
    assert!(!after.labels.iter().any(|(p, _)| *p == second));
}
