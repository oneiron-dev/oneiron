//! For both Gate paths that hold a call, the held answer's receipt names the ask row: the
//! guarded-policy hold of a member's erase and the `checkin.request_opening` hold each put the
//! `checkin.ask` row of the waiting ask in `Receipt.changed`, joined to the exact ask that
//! `checkin.own_held_acts` lists for the same caller.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_checkin::TABLE_ASK;
use core_decls::grant::{GrantKind, Holder, Reach, owner_open_key, powers, roles};
use core_gate::call::{HandedValue, invitee::accept_on_own_proof};
use core_gate::core_body::part_a::memory;
use core_gate::core_body::part_b::checkin::{OWN_HELD_ACTS, OwnHeldActSeen};
use core_gate::core_body::part_b::people::{InviteArgs, Invited};
use core_gate::core_body::part_b::vault;
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::{CallAnswer, CallId, CallReq, Gate, Ports, Receipt, ReceiptEnd, Times};
use core_gate_read::opening::{OpeningRequest, REQUEST_OPENING};
use core_grant::fold::Give;
use core_memory::shapes::KIND_RECORD;
use core_pack_api::{ActInput, PlaceFrom};
use core_people::{PersonId, PersonKind, Presented};
use core_rows::memory::Source;
use core_rows::scope::{Moment, Place, level};
use core_rows::store::RowKey;
use core_secret::{KeyHandle, Keystore};
use serde::Serialize;

const P: Purpose = Purpose::new("test.held_receipt_names_ask_row");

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

fn request(
    gate: &Gate,
    ms: u64,
    name: &str,
    verb: Name,
    args: &impl Serialize,
    place: Place,
) -> CallReq {
    CallReq {
        call: CallId::of(&[name.as_bytes(), &ms.to_le_bytes()]),
        verb: verb.clone(),
        input: frame(gate, &verb, postcard::to_allocvec(args).unwrap(), place),
        presented: Presented::OneMachine,
        for_whom: None,
        place,
    }
}

/// The Owner's call, proved by the key this machine keeps.
fn owner_call(
    gate: &mut Gate,
    ms: u64,
    name: &str,
    verb: Name,
    args: &impl Serialize,
    place: Place,
) -> CallAnswer {
    let mut req = request(gate, ms, name, verb, args, place);
    req.presented = gate.present_signing_key(req.call, at(ms)).unwrap();
    gate.call(req, at(ms))
}

struct Device {
    id: PersonId,
    keys: Keystore,
    handle: KeyHandle,
}

/// `device`'s call, proved by the key of their own device.
fn device_call(
    device: &Device,
    gate: &mut Gate,
    ms: u64,
    name: &str,
    verb: Name,
    args: &impl Serialize,
    place: Place,
) -> CallAnswer {
    let mut req = request(gate, ms, name, verb, args, place);
    let message = gate.challenge_for(req.call, at(ms)).message();
    let signature = device
        .keys
        .sign(
            &device.handle,
            core_people::proof::PURPOSE_CALLER_PROOF,
            &message,
        )
        .unwrap();
    req.presented = Presented::Key {
        key: device.keys.public(&device.handle).unwrap(),
        signature,
    };
    gate.call(req, at(ms))
}

fn done(answer: CallAnswer) -> Vec<u8> {
    let CallAnswer::Done { output, .. } = answer else {
        panic!("expected done: {answer:?}")
    };
    output
}

fn held_receipt(answer: CallAnswer) -> Receipt {
    let CallAnswer::Held { receipt, .. } = answer else {
        panic!("expected held: {answer:?}")
    };
    receipt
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

/// A person invited by link at `ms` and joined on their own key at `ms + 100`.
fn join_person(gate: &mut Gate, ms: u64, label: &str, kind: PersonKind) -> Device {
    let args = InviteArgs {
        kind,
        label: label.into(),
        lasts: 86_400_000,
        by_link: true,
        asks_account: false,
    };
    let out = done(owner_call(
        gate,
        ms,
        &format!("invite {label}"),
        Name::new("people.invite"),
        &args,
        vault_place(),
    ));
    let handed: HandedValue = postcard::from_bytes(&out).unwrap();
    let invited: Invited = postcard::from_bytes(&handed.answer).unwrap();
    let secret = handed.value.as_slice().try_into().unwrap();
    let mut keys = Keystore::in_memory();
    let handle = keys.generate();
    let join = format!("join {label}");
    let joined = accept_on_own_proof(
        gate,
        &keys,
        &handle,
        invited.invitation,
        secret,
        &join,
        vault_place(),
        at(ms + 100),
    )
    .unwrap();
    done(joined);
    Device {
        id: invited.person,
        keys,
        handle,
    }
}

fn give_member(gate: &mut Gate, ms: u64, person: PersonId) {
    let give = Give::new(
        Holder::person(person),
        Some(roles::MEMBER),
        [powers::WORK, powers::ERASE, powers::READ]
            .into_iter()
            .collect(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    done(owner_call(
        gate,
        ms,
        "give member",
        Name::new("grant.give"),
        &give,
        vault_place(),
    ));
}

/// `checkin.own_held_acts` called by `device` at `ms`.
fn own_held_acts(device: &Device, gate: &mut Gate, ms: u64) -> Vec<OwnHeldActSeen> {
    let name = format!("own held acts {ms}");
    postcard::from_bytes(&done(device_call(
        device,
        gate,
        ms,
        &name,
        OWN_HELD_ACTS,
        &(),
        vault_place(),
    )))
    .unwrap()
}

/// The held `receipt` must name, in `changed`, the `checkin.ask` row of the one waiting entry
/// for `verb` that `checkin.own_held_acts` lists for the caller.
fn assert_receipt_names_waiting_ask(
    receipt: &Receipt,
    seen: &[OwnHeldActSeen],
    verb: &Name,
    unique: bool,
) {
    assert_eq!(receipt.end, ReceiptEnd::Held, "{verb}");
    let matching: Vec<&OwnHeldActSeen> = seen.iter().filter(|s| s.verb == *verb).collect();
    assert_eq!(matching.len(), 1, "one waiting entry for {verb}: {seen:?}");
    let expected = RowKey::by_id(TABLE_ASK, matching[0].ask.0);
    assert!(
        receipt.changed.contains(&expected),
        "held receipt for {verb} must name the ask row {expected:?}          of the waiting ask listed by checkin.own_held_acts; changed: {:?}",
        receipt.changed
    );
    if unique {
        let ask_keys: Vec<&RowKey> = receipt
            .changed
            .iter()
            .filter(|key| key.table == TABLE_ASK)
            .collect();
        assert_eq!(
            ask_keys,
            vec![&expected],
            "the ask row named for {verb} must uniquely identify the waiting ask"
        );
    }
}

#[test]
fn guarded_policy_held_receipt_names_waiting_ask_row() {
    let mut gate = open_gate();
    let device = join_person(&mut gate, 1_100, "Mina", PersonKind::Human);
    give_member(&mut gate, 1_300, device.id);
    let record = memory::PutRecordInput {
        kind: KIND_RECORD,
        text: "draft note".into(),
        fields: Default::default(),
        source: Source::UserStated,
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin: b"held receipt names ask row".to_vec(),
    };
    let out = done(device_call(
        &device,
        &mut gate,
        1_400,
        "put record",
        memory::PUT_RECORD,
        &record,
        home(),
    ));
    let record_key: RowKey = postcard::from_bytes(&out).unwrap();
    let receipt = held_receipt(device_call(
        &device,
        &mut gate,
        1_500,
        "erase record",
        memory::ERASE,
        &record_key,
        home(),
    ));
    let seen = own_held_acts(&device, &mut gate, 1_600);
    assert_receipt_names_waiting_ask(&receipt, &seen, &memory::ERASE, true);
}

#[test]
fn opening_request_held_receipt_names_waiting_ask_row() {
    let mut gate = open_gate();
    let device = join_person(&mut gate, 1_100, "Noa", PersonKind::Human);
    give_member(&mut gate, 1_300, device.id);
    let key = owner_open_key(vault::RECEIPTS.as_str()).expect("vault.receipts has an opening key");
    let opening = OpeningRequest {
        key,
        requester_reason: "need receipts open".into(),
        target: None,
    };
    let receipt = held_receipt(device_call(
        &device,
        &mut gate,
        1_400,
        "request opening",
        REQUEST_OPENING,
        &opening,
        vault_place(),
    ));
    let seen = own_held_acts(&device, &mut gate, 1_500);
    assert_receipt_names_waiting_ask(&receipt, &seen, &REQUEST_OPENING, true);
}
