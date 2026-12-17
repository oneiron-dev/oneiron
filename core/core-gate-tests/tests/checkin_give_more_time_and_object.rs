//! `checkin.give_more_time` and `checkin.object` through a real Gate
//! (row app-checkin-give-more-time-and-object): a person asked on a
//! rung extends that rung's wait, and another Owner objects inside a
//! delay window. Check-in keeps every rule; the verbs only expose
//! the two moves, so each refusal word is Check-in's own.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_checkin::AskState;
use core_decls::grant::{Holder, powers, roles};
use core_decls::setting::{SettingPlace, SlotValue, Value};
use core_gate::call::{HandedValue, invitee::accept_on_own_proof, read_held};
use core_gate::core_body::part_a::memory;
use core_gate::core_body::part_b::checkin::{
    AnswerArgs, AskArgs, GIVE_MORE_TIME, GiveMoreTimeArgs, OBJECT,
};
use core_gate::core_body::part_b::people::{InviteArgs, Invited};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::tick::TickBudget;
use core_gate::{CallAnswer, CallId, CallReq, Gate, HeldId, Ports, Times};
use core_grant::fold::Give;
use core_grant::{GrantKind, Reach};
use core_pack_api::forms::FormNames;
use core_pack_api::{ActInput, PlaceFrom};
use core_people::{PersonId, PersonKind, Presented};
use core_rows::memory::Source;
use core_rows::scope::{Moment, Place, level};
use core_rows::store::RowKey;
use core_secret::{KeyHandle, Keystore};
use serde::Serialize;
use std::collections::BTreeSet;

const P: Purpose = Purpose::new("test.checkin_give_more_time_and_object");
const DAY: u64 = core_checkin::DAY_MS as u64;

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

/// The first Owner's call, proved by the key this machine keeps.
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

struct Person {
    id: PersonId,
    device: Keystore,
    key: KeyHandle,
}

/// Another person's call, proved by the key of their own device.
fn person_call(
    person: &Person,
    gate: &mut Gate,
    ms: u64,
    name: &str,
    verb: Name,
    args: &impl Serialize,
    place: Place,
) -> CallAnswer {
    let mut req = request(gate, ms, name, verb, args, place);
    let message = gate.challenge_for(req.call, at(ms)).message();
    let signature = person
        .device
        .sign(
            &person.key,
            core_people::proof::PURPOSE_CALLER_PROOF,
            &message,
        )
        .unwrap();
    req.presented = Presented::Key {
        key: person.device.public(&person.key).unwrap(),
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

fn held(answer: CallAnswer) -> HeldId {
    let CallAnswer::Held { held, .. } = answer else {
        panic!("expected held: {answer:?}")
    };
    held
}

fn refused_word(answer: CallAnswer) -> Name {
    let CallAnswer::Refused { refusal, .. } = answer else {
        panic!("expected refused: {answer:?}")
    };
    refusal.word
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

/// A person invited by link at `ms` and joined on their own proof
/// at `ms + 100`. No Grant yet.
fn invite(gate: &mut Gate, ms: u64, label: &str) -> Person {
    let args = InviteArgs {
        kind: PersonKind::Human,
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
    let mut device = Keystore::in_memory();
    let key = device.generate();
    let join_name = format!("join {label} {ms}");
    let joined = accept_on_own_proof(
        gate,
        &device,
        &key,
        invited.invitation,
        secret,
        &join_name,
        vault_place(),
        at(ms + 100),
    )
    .unwrap();
    done(joined);
    Person {
        id: invited.person,
        device,
        key,
    }
}

/// The Owner gives `person` the Member role and `powers` at the vault.
fn give_member(gate: &mut Gate, ms: u64, person: PersonId, powers: &[Name]) {
    let give = Give {
        holder: Holder::person(person),
        role: Some(roles::MEMBER),
        powers: powers.iter().cloned().collect(),
        reach: Reach::Vault,
        kind: GrantKind::Ordinary,
        line_maxima: Default::default(),
        widens: None,
    };
    done(owner_call(
        gate,
        ms,
        "give member powers",
        Name::new("grant.give"),
        &give,
        vault_place(),
    ));
}

fn record(text: &str) -> memory::PutRecordInput {
    memory::PutRecordInput {
        kind: core_memory::shapes::KIND_RECORD,
        text: text.into(),
        fields: Default::default(),
        source: Source::UserStated,
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin: b"checkin verbs".to_vec(),
    }
}

fn ask_row(gate: &Gate, ask: core_checkin::AskId) -> core_checkin::AskRow {
    core_checkin::read_ask(&gate.store.snapshot(), ask)
        .unwrap()
        .0
}

fn ask_of(gate: &Gate, held_id: &HeldId) -> core_checkin::AskId {
    read_held(&gate.store.snapshot(), held_id).unwrap().0.ask
}

/// The Owner confirms a held act by hand, then ticks until it lands.
fn confirm_held(gate: &mut Gate, ms: u64, held_id: &HeldId) {
    let (row, _) = read_held(&gate.store.snapshot(), held_id).unwrap();
    let args = AnswerArgs {
        ask: row.ask,
        reply: core_checkin::Reply::ApproveOnce,
        proof: core_checkin::ProofKind::ConfirmByHand,
        effect: row.effect,
    };
    done(owner_call(
        gate,
        ms,
        "confirm held",
        Name::new("checkin.answer"),
        &args,
        row.place,
    ));
    for _ in 0..8 {
        let report = gate.tick(at(ms + 1), TickBudget { max_steps: 1 });
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        if read_held(&gate.store.snapshot(), held_id).is_none() {
            return;
        }
    }
    panic!("eight ticks did not resume the confirmed act");
}

#[test]
fn give_more_time_extends_the_rung_wait_through_the_gate() {
    let mut gate = open_gate();
    let owner = gate.folded.owners()[0];
    let member = invite(&mut gate, 2_000, "Member");
    give_member(
        &mut gate,
        2_200,
        member.id,
        &[powers::WORK, powers::ERASE, GIVE_MORE_TIME.clone()],
    );

    // The member keeps a record at home and asks to erase it: a
    // guarded act by a non-Owner, held on the ladder for the Owner.
    let out = done(person_call(
        &member,
        &mut gate,
        3_000,
        "member put",
        memory::PUT_RECORD,
        &record("to erase"),
        home(),
    ));
    let rec: RowKey = postcard::from_bytes(&out).unwrap();
    let held_id = held(person_call(
        &member,
        &mut gate,
        3_100,
        "member erase",
        memory::ERASE,
        &rec,
        home(),
    ));
    let ask = ask_of(&gate, &held_id);
    let row = ask_row(&gate, ask);
    let t1 = Moment(3_100 + DAY);
    assert_eq!(row.state, AskState::Open);
    assert_eq!(row.rung_ends, Some(t1));
    assert!(row.rungs[row.rung as usize].people.contains(&owner));

    let t2 = Moment(t1.0 + DAY);
    let extend = GiveMoreTimeArgs { ask, until: t2 };
    let answer = person_call(
        &member,
        &mut gate,
        3_200,
        "member extends",
        GIVE_MORE_TIME,
        &extend,
        home(),
    );
    assert_eq!(refused_word(answer), core_checkin::words::NOT_ON_RUNG);

    let no_longer = GiveMoreTimeArgs { ask, until: t1 };
    let answer = owner_call(
        &mut gate,
        3_300,
        "owner keeps wait",
        GIVE_MORE_TIME,
        &no_longer,
        home(),
    );
    assert_eq!(refused_word(answer), core_checkin::words::SHORTER_WAIT);

    done(owner_call(
        &mut gate,
        3_400,
        "owner extends",
        GIVE_MORE_TIME,
        &extend,
        home(),
    ));
    let row = ask_row(&gate, ask);
    assert_eq!(
        (row.state, row.rung, row.rung_ends),
        (AskState::Open, 0, Some(t2))
    );

    // Past the first wait the rung does not end; past the extended
    // wait it does, and the used-up ladder holds the ask.
    gate.tick(at(t1.0 + 1_000), TickBudget::default());
    let row = ask_row(&gate, ask);
    assert_eq!(
        (row.state, row.rung, row.rung_ends),
        (AskState::Open, 0, Some(t2))
    );

    gate.tick(at(t2.0 + 1_000), TickBudget::default());
    let row = ask_row(&gate, ask);
    assert_eq!((row.state, row.rung_ends), (AskState::Held, None));
}

#[test]
fn object_holds_an_ask_inside_its_delay_window_through_the_gate() {
    let mut gate = open_gate();
    let second = invite(&mut gate, 2_000, "Second");
    let member = invite(&mut gate, 2_200, "Member");
    give_member(&mut gate, 2_400, member.id, &[OBJECT.clone()]);
    // Making an Owner is a guarded act: held for the Owner's confirm.
    let make_owner = held(owner_call(
        &mut gate,
        2_500,
        "make second owner",
        Name::new("grant.make_owner"),
        &Holder::person(second.id),
        vault_place(),
    ));
    confirm_held(&mut gate, 2_550, &make_owner);
    assert_eq!(gate.folded.owners().len(), 2);

    // The veto window in force: with two Owners an erase waits it out.
    let window = SlotValue {
        key: core_checkin::keys::VETO_WINDOW_MS,
        place: SettingPlace::Vault,
        value: Value::Int(DAY as i64),
    };
    done(owner_call(
        &mut gate,
        2_600,
        "set veto window",
        Name::new("setting.set"),
        &window,
        vault_place(),
    ));

    // The first Owner's own erase, held for their confirm inside the
    // window the second Owner may object in.
    let out = done(owner_call(
        &mut gate,
        3_000,
        "owner put",
        memory::PUT_RECORD,
        &record("to erase"),
        home(),
    ));
    let rec: RowKey = postcard::from_bytes(&out).unwrap();
    let held_id = held(owner_call(
        &mut gate,
        3_100,
        "owner erase",
        memory::ERASE,
        &rec,
        home(),
    ));
    let ask = ask_of(&gate, &held_id);
    let row = ask_row(&gate, ask);
    assert_eq!(row.proof.window_ms, Some(DAY));
    assert_eq!(row.state, AskState::Open);
    assert!(!row.window_passed);

    let object = AskArgs { ask };
    let answer = person_call(
        &member,
        &mut gate,
        3_200,
        "member objects",
        OBJECT,
        &object,
        home(),
    );
    assert_eq!(refused_word(answer), core_checkin::words::NOT_AN_OWNER);

    let answer = owner_call(&mut gate, 3_300, "asker objects", OBJECT, &object, home());
    assert_eq!(refused_word(answer), core_checkin::words::NOT_AN_OWNER);

    done(person_call(
        &second,
        &mut gate,
        3_400,
        "second owner objects",
        OBJECT,
        &object,
        home(),
    ));
    let row = ask_row(&gate, ask);
    assert_eq!(row.state, AskState::HeldByObjection);
    assert_eq!(row.objections, [second.id].into_iter().collect());
}

#[test]
fn every_core_verb_form_is_walked_once_including_give_more_time() {
    let named: BTreeSet<Name> = core_gate_bodies::core_body::all()
        .into_iter()
        .flat_map(|v| [v.decl.input, v.decl.output])
        .collect();
    let mut walked = FormNames::default();
    core_gate_bodies::forms::all(&mut walked);
    assert_eq!(walked.twice(), Vec::<Name>::new(), "a form is walked twice");
    let walked = walked.names();
    let missing: Vec<&Name> = named.difference(&walked).collect();
    let extra: Vec<&Name> = walked.difference(&named).collect();
    assert!(
        missing.is_empty() && extra.is_empty(),
        "named and not walked: {missing:?}; walked and not named: {extra:?}"
    );
    assert!(walked.contains(&Name::new("checkin.give_more_time_args")));
}
