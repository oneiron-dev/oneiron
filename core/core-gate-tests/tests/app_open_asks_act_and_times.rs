//! `checkin.open_asks` names the held act and its times (row
//! app-open-asks-name-the-act-and-times): each open ask a host lists
//! carries the held act's verb and place, when it was asked, when its
//! present wait and its cutoff end, how silence ends for its class, and
//! the answer kinds it accepts.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_decls::grant::{Holder, powers};
use core_gate::call::{HandedValue, held_key, invitee::accept_on_own_proof, read_held};
use core_gate::core_body::part_a::memory;
use core_gate::core_body::part_b::checkin::OpenAskSeen;
use core_gate::core_body::part_b::people::{InviteArgs, Invited};
use core_gate::open::{FORMAT_STAMP, OpenArgs, Start, StoreAt, vault_place};
use core_gate::{CallAnswer, CallId, CallReq, Gate, HeldId, Ports, Times};
use core_grant::{GrantKind, Reach, fold::Give};
use core_pack_api::{ActInput, PlaceFrom};
use core_people::{PersonId, Presented};
use core_rows::memory::Source;
use core_rows::scope::{Moment, Place, level};
use core_rows::store::{Batch, Change, RowKey, Stamp};
use core_secret::{KeyHandle, Keystore};
use serde::Serialize;

const P: Purpose = Purpose::new("test.app_open_asks");
const OPEN_ASKS: Name = Name::new("checkin.open_asks");

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn home() -> Place {
    Place::whole_world(Id::of(P, &[b"home"]))
}

fn frame(gate: &Gate, verb: &Name, args: Vec<u8>, place: Place) -> Vec<u8> {
    let from = gate.tables.verbs.get(verb).unwrap().decl.place;
    ActInput {
        place: (from == PlaceFrom::Input).then_some(place),
        args,
        ..ActInput::default()
    }
    .encode()
}

fn owner_call(
    gate: &mut Gate,
    ms: u64,
    name: &str,
    verb: Name,
    args: &impl Serialize,
    place: Place,
) -> CallAnswer {
    let call = CallId::of(&[name.as_bytes(), &ms.to_le_bytes()]);
    let input = frame(gate, &verb, postcard::to_allocvec(args).unwrap(), place);
    let presented = gate.present_signing_key(call, at(ms)).unwrap();
    gate.call(
        CallReq {
            call,
            verb,
            input,
            presented,
            for_whom: None,
            place,
        },
        at(ms),
    )
}

fn done(answer: CallAnswer) -> Vec<u8> {
    let CallAnswer::Done { output, .. } = answer else {
        panic!("expected done: {answer:?}")
    };
    output
}

fn open_gate() -> Gate {
    Gate::open(OpenArgs {
        store: StoreAt::InMemory,
        keystore: Keystore::in_memory(),
        compiled: Vec::new(),
        bodies: Vec::new(),
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Owner".into(),
        times: at(1_000),
    })
    .unwrap()
}

/// Put one record at `home()` and ask to erase it: the Owner's own
/// guarded act, held for the Owner's one confirm. The held act's id.
fn held_erase(gate: &mut Gate) -> HeldId {
    let input = memory::PutRecordInput {
        kind: core_memory::shapes::KIND_RECORD,
        text: "to erase".into(),
        fields: Default::default(),
        source: Source::UserStated,
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin: b"open asks".to_vec(),
    };
    let out = done(owner_call(
        gate,
        2_000,
        "put",
        memory::PUT_RECORD,
        &input,
        home(),
    ));
    let rec: RowKey = postcard::from_bytes(&out).unwrap();
    let answer = owner_call(gate, 2_100, "erase", memory::ERASE, &rec, home());
    let CallAnswer::Held { held, .. } = answer else {
        panic!("expected held: {answer:?}")
    };
    held
}

fn asks_of(answer: CallAnswer) -> Vec<OpenAskSeen> {
    postcard::from_bytes(&done(answer)).unwrap()
}

fn owner_asks(gate: &mut Gate, ms: u64, name: &str) -> Vec<OpenAskSeen> {
    asks_of(owner_call(gate, ms, name, OPEN_ASKS, &(), vault_place()))
}

fn ask_row(gate: &Gate, ask: core_checkin::AskId) -> core_checkin::AskRow {
    core_checkin::read_ask(&gate.store.snapshot(), ask)
        .unwrap()
        .0
}

/// The five fields an ask shows beside the held act's verb and place,
/// each against the ask's own row as it stands in the store.
fn assert_times(seen: &OpenAskSeen, row: &core_checkin::AskRow) {
    assert_eq!(seen.opened_at, row.opened_at);
    assert_eq!(seen.rung_ends, row.rung_ends);
    assert_eq!(seen.cutoff, row.cutoff);
    assert_eq!(seen.silence_end, core_checkin::end_of_silence(row));
    assert_eq!(
        seen.answer_kinds,
        row.proof.answer.clone().unwrap_or_default()
    );
}

#[test]
fn an_open_ask_names_the_held_act_and_its_times() {
    let mut gate = open_gate();
    let held_id = held_erase(&mut gate);
    let (held, _) = read_held(&gate.store.snapshot(), &held_id).unwrap();
    assert_eq!(held.verb.as_str(), "memory.erase");
    assert_eq!(held.place, home());
    let row = ask_row(&gate, held.ask);

    let seen = owner_asks(&mut gate, 2_200, "the owner's asks");
    assert_eq!(seen.len(), 1);
    let seen = &seen[0];
    assert_eq!(seen.ask, held.ask);
    assert_eq!(seen.verb, Some(held.verb.clone()));
    assert_eq!(seen.verb.as_ref().map(|v| v.as_str()), Some("memory.erase"));
    assert_eq!(seen.place, Some(home()));
    assert_times(seen, &row);
}

struct Member {
    id: PersonId,
    device: Keystore,
    key: KeyHandle,
}

/// A second person in the vault, invited by link and proved by their
/// own key, given only the read power `checkin.open_asks` stands on.
/// They stand on no rung of the Owner's own ask.
fn member(gate: &mut Gate) -> Member {
    let invite = InviteArgs {
        kind: core_people::PersonKind::Human,
        label: "Member".into(),
        lasts: 86_400_000,
        by_link: true,
        asks_account: false,
    };
    let out = done(owner_call(
        gate,
        2_300,
        "invite",
        Name::new("people.invite"),
        &invite,
        vault_place(),
    ));
    let handed: HandedValue = postcard::from_bytes(&out).unwrap();
    let invited: Invited = postcard::from_bytes(&handed.answer).unwrap();
    let secret = handed.value.as_slice().try_into().unwrap();
    let mut device = Keystore::in_memory();
    let key = device.generate();
    let joined = accept_on_own_proof(
        gate,
        &device,
        &key,
        invited.invitation,
        secret,
        "join",
        vault_place(),
        at(2_400),
    )
    .unwrap();
    done(joined);
    let give = Give {
        holder: Holder::person(invited.person),
        role: None,
        powers: [powers::READ, OPEN_ASKS].into_iter().collect(),
        reach: Reach::Vault,
        kind: GrantKind::Ordinary,
        line_maxima: Default::default(),
        widens: None,
    };
    done(owner_call(
        gate,
        2_500,
        "give read",
        Name::new("grant.give"),
        &give,
        vault_place(),
    ));
    Member {
        id: invited.person,
        device,
        key,
    }
}

fn member_asks(member: &Member, gate: &mut Gate, ms: u64, name: &str) -> Vec<OpenAskSeen> {
    let call = CallId::of(&[name.as_bytes(), &ms.to_le_bytes()]);
    let input = frame(
        gate,
        &OPEN_ASKS,
        postcard::to_allocvec(&()).unwrap(),
        vault_place(),
    );
    let message = gate.challenge_for(call, at(ms)).message();
    let signature = member
        .device
        .sign(
            &member.key,
            core_people::proof::PURPOSE_CALLER_PROOF,
            &message,
        )
        .unwrap();
    let presented = Presented::Key {
        key: member.device.public(&member.key).unwrap(),
        signature,
    };
    let req = CallReq {
        call,
        verb: OPEN_ASKS,
        input,
        presented,
        for_whom: None,
        place: vault_place(),
    };
    asks_of(gate.call(req, at(ms)))
}

#[test]
fn a_person_on_no_reached_rung_is_shown_no_ask() {
    let mut gate = open_gate();
    let held_id = held_erase(&mut gate);
    let (held, _) = read_held(&gate.store.snapshot(), &held_id).unwrap();
    let row = ask_row(&gate, held.ask);
    let member = member(&mut gate);
    assert!(
        !row.reached().contains(&member.id),
        "the member is on no reached rung"
    );
    assert_eq!(owner_asks(&mut gate, 2_600, "the owner's asks").len(), 1);
    assert!(member_asks(&member, &mut gate, 2_700, "the member's asks").is_empty());
}

#[test]
fn an_ask_whose_held_act_is_gone_still_lists_without_a_verb_or_place() {
    let dir = tempfile::tempdir().unwrap();
    let store_path = dir.path().join("vault");
    let keys_path = dir.path().join("keys");
    let folder_gate = |start: Start, ms: u64| {
        Gate::open(OpenArgs {
            store: StoreAt::Folder(store_path.clone()),
            keystore: Keystore::open(&keys_path).unwrap(),
            compiled: Vec::new(),
            bodies: Vec::new(),
            ports: Ports::default(),
            start,
            first_person: "Owner".into(),
            times: at(ms),
        })
        .unwrap()
    };
    let (held_id, row) = {
        let mut gate = folder_gate(Start::OwnersKey, 1_000);
        let held_id = held_erase(&mut gate);
        let (held, _) = read_held(&gate.store.snapshot(), &held_id).unwrap();
        (held_id, ask_row(&gate, held.ask))
    };
    // The held act's row is gone (its machine kept the ask and lost the
    // act): take the one row out of the store between two opens.
    {
        let mut keystore = Keystore::open(&keys_path).unwrap();
        let (_, file_key) = keystore.file_key_for_folder(&store_path).unwrap();
        let (_store, mut handle) =
            core_store::Store::open(&store_path, file_key, FORMAT_STAMP).unwrap();
        let stamp_id = Id::of(P, &[b"the held act is gone"]);
        let stamp = Stamp {
            who: stamp_id,
            when: Moment(3_000),
            basis: stamp_id,
            machine: stamp_id,
        };
        let batch = Batch::new().delete(held_key(&held_id));
        handle.apply(Change::from_batch(batch, &stamp)).unwrap();
    }
    let mut gate = folder_gate(Start::NoRootYet, 3_100);
    assert!(
        read_held(&gate.store.snapshot(), &held_id).is_none(),
        "no held row stands"
    );
    let answer = owner_call(
        &mut gate,
        3_200,
        "asks with no held act",
        OPEN_ASKS,
        &(),
        vault_place(),
    );
    let seen = asks_of(answer);
    assert_eq!(seen.len(), 1);
    let seen = &seen[0];
    assert_eq!(seen.ask, row.id);
    assert_eq!(seen.verb, None);
    assert_eq!(seen.place, None);
    assert_times(seen, &row);
}

#[test]
fn the_listed_asks_round_trip_through_postcard() {
    let mut gate = open_gate();
    held_erase(&mut gate);
    let seen = owner_asks(&mut gate, 2_200, "asks to store");
    assert_eq!(seen.len(), 1);
    let bytes = postcard::to_allocvec(&seen).unwrap();
    let back: Vec<OpenAskSeen> = postcard::from_bytes(&bytes).unwrap();
    assert_eq!(back, seen);
    let (back, seen) = (&back[0], &seen[0]);
    assert_eq!(back.verb, seen.verb);
    assert_eq!(back.place, seen.place);
    assert_eq!(back.opened_at, seen.opened_at);
    assert_eq!(back.rung_ends, seen.rung_ends);
    assert_eq!(back.cutoff, seen.cutoff);
    assert_eq!(back.silence_end, seen.silence_end);
    assert_eq!(back.answer_kinds, seen.answer_kinds);
}
