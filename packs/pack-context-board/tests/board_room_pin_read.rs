//! `board.room_pin.read` through the real Gate, with a room made by Scope and notes kept by Memory:
//! a current member reads the room's shared pins with each byline, and only the pins whose pinned
//! row that reader may read now.

use core_gate::call::HandedValue;
use core_gate::core_body::part_a::scope::{self, History, Nothing, RoomAdd};
use core_gate::core_body::part_b::{machine, people};
use core_gate::types::{CallAnswer, CallId, CallReq};
use core_grant::Reach;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, roles};
use core_pack_api::decls::people::{InviteArgs, Invited, PersonId, PersonKind};
use core_pack_api::forms::{FormNames, Walked};
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::RowKey;
use pack_context_board::forms::{
    PinArgs, RoomPin, RoomPinPutArgs, RoomPinReadArgs, RoomPins, names,
};
use pack_context_board::{body, declaration, verbs, words};
use proofs_host::{Build, Vault, decode, done, host_account, refused};
use proofs_test_client::forms::{PutArgs, PutOutput};
use serde::Serialize;

fn id(label: &str) -> Id {
    Id::of(
        Purpose::new("board.room_pin_read_test"),
        &[label.as_bytes()],
    )
}

fn home() -> Place {
    Place::whole_world(id("home"))
}

/// The room's place: one relationship inside the home world.
fn place() -> Place {
    Place {
        relationship: Axis::One(id("workshop")),
        ..home()
    }
}

fn scope_move(vault: &mut Vault, verb: Name, args: &impl Serialize) -> CallAnswer {
    let input = ActInput {
        place: Some(place()),
        args: postcard::to_allocvec(args).unwrap(),
        ..ActInput::default()
    };
    vault.owner_frame(verb, input, place())
}

/// A note the Owner keeps at `at`: a row to pin.
fn note(vault: &mut Vault, at: Place, text: &str) -> RowKey {
    let args = PutArgs { text: text.into() };
    let put: PutOutput = vault.owner(proofs_test_client::verbs::PUT, &args, at);
    record_key(RecordId(put.note))
}

/// A vault with the board and the notes pack, and a room the Owner made at [`place`].
fn setup() -> (Vault, Id) {
    let build = Build::default().with_pack(declaration(), body()).with_pack(
        proofs_test_client::declaration(),
        proofs_test_client::body(),
    );
    let mut vault = Vault::open_hosted(build);
    vault.install(&declaration());
    vault.install(&proofs_test_client::declaration());
    vault.never_ask_for_reversible_work();
    let made = scope_move(&mut vault, scope::MAKE_ROOM, &Nothing);
    let room = decode(&done(made, &scope::MAKE_ROOM).0);
    (vault, room)
}

fn add(vault: &mut Vault, room: Id, who: PersonId) {
    let args = RoomAdd {
        room,
        who: who.0,
        history: History::Full,
        role: None,
    };
    let added = scope_move(vault, scope::ADD_TO_ROOM, &args);
    vault.done_or_confirmed(added, &scope::ADD_TO_ROOM);
}

fn member(vault: &mut Vault, room: Id, label: &str) -> PersonId {
    let who = vault.let_in_by_account(label, Some(home()));
    add(vault, room, who);
    who
}

/// Invite an actual agent with its own hosted sign-in, just as for a human account.
fn agent(vault: &mut Vault) -> PersonId {
    let invite = InviteArgs {
        kind: PersonKind::Agent,
        label: "Scout".into(),
        lasts: 86_400_000,
        by_link: true,
        asks_account: true,
    };
    let link: HandedValue = vault.owner(people::INVITE, &invite, core_vault::log::log_place());
    let invited: Invited = decode(&link.answer);
    let account = host_account(&invite.label);
    let accepted = vault.accept_signed_in(
        invited.invitation,
        link.value.as_slice().try_into().unwrap(),
        invited.person,
        account,
        account,
    );
    done(accepted, &people::ACCEPT_INVITE);
    // The Owner names this machine for the agent (AgentNamed: agent, machine, moved_from).
    let named = (invited.person, vault.this_machine().id, None::<Id>);
    let answer = vault.owner_answer(machine::NAME_AGENT, &named, core_vault::log::log_place());
    vault.done_or_confirmed(answer, &machine::NAME_AGENT);
    vault.give(
        Holder::person(invited.person),
        Some(roles::MEMBER),
        &[],
        Reach::At(home()),
    );
    invited.person
}

/// The agent `actor` puts a room pin for `principal`, proved by the agent's own sign-in.
fn acting_for(
    vault: &mut Vault,
    actor: PersonId,
    label: &str,
    principal: PersonId,
    args: &RoomPinPutArgs,
) -> CallAnswer {
    vault.machine.later(10);
    let call = CallId::of(&[b"room pin", &actor.0.to_stored(), &principal.0.to_stored()]);
    let challenge = vault.host().challenge(call);
    let presented = vault
        .host()
        .gate()
        .vouch_for_sign_in(&challenge, actor, host_account(label))
        .unwrap();
    vault.host().call(CallReq {
        call,
        verb: verbs::ROOM_PIN_PUT,
        input: proofs_host::frame(postcard::to_allocvec(args).unwrap()),
        presented,
        for_whom: Some(Holder::person(principal)),
        place: place(),
    })
}

/// `who` pins a row into the room. The pin the room must list for it, written out from the
/// arguments and the receipt, not read back from the board.
fn pin_in_room(vault: &mut Vault, who: PersonId, args: &RoomPinPutArgs) -> RoomPin {
    vault.machine.later(10);
    let answer = vault.signed_in(who, verbs::ROOM_PIN_PUT, args, place());
    let (_, receipt) = done(answer, &verbs::ROOM_PIN_PUT);
    RoomPin {
        room: args.room,
        row: args.row.clone(),
        reason: args.reason.clone(),
        pinned_by: who.0,
        via_agent: None,
        pinned_at: receipt.at,
    }
}

fn read_at(vault: &mut Vault, who: PersonId, room: Id, at: Place) -> CallAnswer {
    vault.signed_in(who, verbs::ROOM_PIN_READ, &RoomPinReadArgs { room }, at)
}

/// The room's list as `who` reads it at the room's place, and the bytes of that answer.
fn read(vault: &mut Vault, who: PersonId, room: Id) -> (RoomPins, Vec<u8>) {
    let (bytes, _) = done(read_at(vault, who, room, place()), &verbs::ROOM_PIN_READ);
    (decode(&bytes), bytes)
}

fn holds(bytes: &[u8], part: &[u8]) -> bool {
    bytes.windows(part.len()).any(|window| window == part)
}

#[test]
fn a_second_member_reads_the_first_members_shared_pin_and_byline_but_no_personal_pin() {
    let (mut vault, room) = setup();
    let ada = member(&mut vault, room, "Ada");
    let bea = member(&mut vault, room, "Bea");
    let shared = RoomPinPutArgs {
        room,
        row: note(&mut vault, place(), "tool list"),
        reason: "needed for repairs".into(),
    };
    let expected = pin_in_room(&mut vault, ada, &shared);
    let personal = PinArgs {
        row: note(&mut vault, place(), "private list"),
        reason: "my reminder".into(),
    };
    let put = vault.signed_in(ada, verbs::PIN_PUT, &personal, place());
    done(put, &verbs::PIN_PUT);

    let (pins, bytes) = read(&mut vault, bea, room);
    let want = RoomPins {
        room,
        pins: vec![expected],
    };
    assert_eq!(pins, want);
    assert!(
        !holds(&bytes, personal.row.key.as_slice()),
        "no row of a personal pin"
    );
    assert!(
        !holds(&bytes, personal.reason.as_bytes()),
        "no reason of a personal pin"
    );
    let (own, _) = read(&mut vault, ada, room);
    assert_eq!(
        own, want,
        "the pinner's own read holds no personal pin either"
    );
}

#[test]
fn a_pin_an_agent_put_for_a_member_reads_back_with_the_member_and_the_agent() {
    let (mut vault, room) = setup();
    let ada = member(&mut vault, room, "Ada");
    let bea = member(&mut vault, room, "Bea");
    let scout = agent(&mut vault);
    add(&mut vault, room, scout);
    let args = RoomPinPutArgs {
        room,
        row: note(&mut vault, place(), "tool list"),
        reason: "found for Ada".into(),
    };
    let answer = acting_for(&mut vault, scout, "Scout", ada, &args);
    let (_, receipt) = done(answer, &verbs::ROOM_PIN_PUT);
    let expected = RoomPin {
        room,
        row: args.row,
        reason: args.reason,
        pinned_by: ada.0,
        via_agent: Some(scout.0),
        pinned_at: receipt.at,
    };
    let (pins, _) = read(&mut vault, bea, room);
    assert_eq!(pins.pins, vec![expected]);
}

#[test]
fn a_pin_of_a_row_the_reader_may_not_read_is_left_out_whole() {
    let (mut vault, room) = setup();
    let ada = member(&mut vault, room, "Ada");
    let seen = RoomPinPutArgs {
        room,
        row: note(&mut vault, place(), "tool list"),
        reason: "needed for repairs".into(),
    };
    let ada_pin = pin_in_room(&mut vault, ada, &seen);
    // A note of a world only the Owner reads, pinned into the room by the Owner.
    let hidden = RoomPinPutArgs {
        room,
        row: note(&mut vault, Place::whole_world(id("east")), "east plans"),
        reason: "east only".into(),
    };
    vault.machine.later(10);
    let owner_pin: RoomPin = vault.owner(verbs::ROOM_PIN_PUT, &hidden, place());
    let asked = RoomPinReadArgs { room };
    let owners: RoomPins = vault.owner(verbs::ROOM_PIN_READ, &asked, place());
    let both = vec![ada_pin.clone(), owner_pin.clone()];
    assert_eq!(owners.pins, both, "the Owner reads both, the oldest first");

    let (pins, bytes) = read(&mut vault, ada, room);
    assert_eq!(
        pins.pins,
        vec![ada_pin],
        "Ada reads only the pin of the row she may read"
    );
    let pinner = postcard::to_allocvec(&owner_pin.pinned_by).unwrap();
    assert!(
        !holds(&bytes, hidden.row.key.as_slice()),
        "no target of the hidden pin"
    );
    assert!(
        !holds(&bytes, hidden.reason.as_bytes()),
        "no reason of the hidden pin"
    );
    assert!(!holds(&bytes, &pinner), "no byline of the hidden pin");
}

#[test]
fn a_non_member_and_a_member_at_another_place_are_refused() {
    let (mut vault, room) = setup();
    let ada = member(&mut vault, room, "Ada");
    let args = RoomPinPutArgs {
        room,
        row: note(&mut vault, place(), "tool list"),
        reason: "needed for repairs".into(),
    };
    pin_in_room(&mut vault, ada, &args);
    let ned = vault.let_in_by_account("Ned", Some(home()));
    let outsider = read_at(&mut vault, ned, room, place());
    assert_eq!(refused(outsider).word, words::NOT_IN_ROOM);
    let elsewhere = Place {
        relationship: Axis::One(id("elsewhere")),
        ..home()
    };
    for at in [home(), elsewhere] {
        let answer = read_at(&mut vault, ada, room, at);
        assert_eq!(refused(answer).word, words::NOT_IN_ROOM);
    }
}

#[test]
fn the_walk_holds_both_forms_of_the_read_and_the_declaration_names_them() {
    let mut walked = FormNames::default();
    pack_context_board::forms(&mut walked);
    for form in [names::ROOM_PIN_READ_ARGS, names::ROOM_PINS] {
        let walks: Vec<&Walked> = walked
            .0
            .iter()
            .filter(|(name, _)| name == &form)
            .map(|(_, how)| how)
            .collect();
        let once_typed = matches!(walks.as_slice(), [Walked::Form(_)]);
        assert!(once_typed, "{form} is walked once, as a typed form");
    }
    let declared = declaration();
    let verb = declared
        .verbs
        .iter()
        .find(|verb| verb.name == verbs::ROOM_PIN_READ)
        .expect("the read is declared");
    let forms = (&verb.input, &verb.output);
    assert_eq!(forms, (&names::ROOM_PIN_READ_ARGS, &names::ROOM_PINS));
    assert!(!verb.is_write(), "a read");
    assert!(walked.against(&declared).is_ok());
}
