//! Shared pins through the real Gate, with a room made by Scope and notes kept by Memory.

use core_gate::call::HandedValue;
use core_gate::core_body::part_a::scope::{self, History, Nothing, RoomAdd, RoomMember};
use core_gate::core_body::part_b::{machine, people};
use core_gate::types::{CallAnswer, CallId, CallReq};
use core_grant::Reach;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, roles};
use core_pack_api::decls::people::{InviteArgs, Invited, PersonId, PersonKind};
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::{Row, RowKey};
use pack_context_board::forms::{
    BuildArgs, Frame, Part, PinArgs, PinRef, Pinned, RoomPin, RoomPinPutArgs,
};
use pack_context_board::{body, declaration, kinds, verbs, words};
use proofs_host::{Build, Vault, decode, done, host_account, refused};
use proofs_test_client::forms::{PutArgs, PutOutput};
use serde::Serialize;

fn id(label: &str) -> Id {
    Id::of(Purpose::new("board.room_pin_test"), &[label.as_bytes()])
}

fn home() -> Place {
    Place::whole_world(id("home"))
}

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

fn note(vault: &mut Vault, at: Place) -> RowKey {
    let args = PutArgs {
        text: "tool list".into(),
    };
    let put: PutOutput = vault.owner(proofs_test_client::verbs::PUT, &args, at);
    record_key(RecordId(put.note))
}

fn setup() -> (Vault, RoomPinPutArgs) {
    let build = Build::default().with_pack(declaration(), body()).with_pack(
        proofs_test_client::declaration(),
        proofs_test_client::body(),
    );
    let mut vault = Vault::open_hosted(build);
    vault.install(&declaration());
    vault.install(&proofs_test_client::declaration());
    vault.never_ask_for_reversible_work();
    let made = scope_move(&mut vault, scope::MAKE_ROOM, &Nothing);
    let args = RoomPinPutArgs {
        room: decode(&done(made, &scope::MAKE_ROOM).0),
        row: note(&mut vault, place()),
        reason: "needed for repairs".into(),
    };
    (vault, args)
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

fn frame(vault: &mut Vault, who: PersonId, step: &str) -> Frame {
    let args = BuildArgs {
        run: id("run"),
        step: id(step),
        turn: None,
        part: Part::State,
        message: None,
        budget_tokens: None,
        base: None,
        filler: None,
    };
    let answer = vault.signed_in(who, verbs::FRAME_BUILD, &args, place());
    decode(&done(answer, &verbs::FRAME_BUILD).0)
}

fn rows(vault: &mut Vault, table: Name) -> Vec<(RowKey, Row)> {
    let rows = vault
        .stored_rows()
        .into_iter()
        .filter(|(key, _)| key.table == table)
        .collect();
    vault.reopen();
    rows
}

fn only_pin(vault: &mut Vault, expected: &RoomPin) -> RowKey {
    let pins = rows(vault, kinds::ROOM_PIN);
    assert_eq!(pins.len(), 1);
    let (key, row) = &pins[0];
    assert_eq!(row.place, place());
    assert_eq!(row.kind, kinds::ROOM_PIN);
    assert_eq!(&row.read_in_form::<RoomPin>().unwrap(), expected);
    key.clone()
}

#[test]
fn members_see_and_replace_one_shared_pin_without_writing_a_personal_pin() {
    let (mut vault, args) = setup();
    let ada = member(&mut vault, args.room, "Ada");
    let bea = member(&mut vault, args.room, "Bea");
    let answer = vault.signed_in(ada, verbs::ROOM_PIN_PUT, &args, place());
    let (bytes, receipt) = done(answer, &verbs::ROOM_PIN_PUT);
    let pin: RoomPin = decode(&bytes);
    assert_eq!(
        pin,
        RoomPin {
            room: args.room,
            row: args.row.clone(),
            reason: args.reason.clone(),
            pinned_by: ada.0,
            via_agent: None,
            pinned_at: receipt.at,
        }
    );
    let key = only_pin(&mut vault, &pin);
    assert!(rows(&mut vault, kinds::PIN).is_empty());
    let built = frame(&mut vault, bea, "shared");
    let pins = built.sections.iter().find(|s| s.key == "pins").unwrap();
    assert_eq!(pins.lines.len(), 1);
    assert_eq!(pins.lines[0].row.as_ref(), Some(&args.row));
    assert!(pins.lines[0].text.contains(&args.reason));
    let outsider = vault.let_in_by_account("Ned", Some(home()));
    let outside = frame(&mut vault, outsider, "outside");
    assert!(!outside.sections.iter().any(|s| s.key == "pins"));

    let updated = RoomPinPutArgs {
        reason: "for tomorrow".into(),
        ..args
    };
    let answer = vault.signed_in(bea, verbs::ROOM_PIN_PUT, &updated, place());
    let changed: RoomPin = decode(&done(answer, &verbs::ROOM_PIN_PUT).0);
    assert_eq!(changed.pinned_by, bea.0);
    assert_eq!(changed.reason, updated.reason);
    assert_eq!(only_pin(&mut vault, &changed), key);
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

#[test]
fn an_agent_pins_for_a_current_member_and_the_gate_proves_both_identities() {
    let (mut vault, args) = setup();
    let ada = member(&mut vault, args.room, "Ada");
    let scout = agent(&mut vault);
    add(&mut vault, args.room, scout);
    let answer = acting_for(&mut vault, scout, "Scout", ada, &args);
    let (bytes, receipt) = done(answer, &verbs::ROOM_PIN_PUT);
    assert_eq!(receipt.actor, Holder::person(scout));
    assert_eq!(receipt.for_whom, Holder::person(ada));
    let pin: RoomPin = decode(&bytes);
    assert_eq!(pin.pinned_by, ada.0);
    assert_eq!(pin.via_agent, Some(scout.0));
    assert_eq!(pin.pinned_at, receipt.at);
    only_pin(&mut vault, &pin);
}

#[test]
fn a_place_grant_alone_does_not_make_a_room_member_or_allow_agent_impersonation() {
    let (mut vault, args) = setup();
    let ada = member(&mut vault, args.room, "Ada");
    let bea = member(&mut vault, args.room, "Bea");
    let ned = vault.let_in_by_account("Ned", Some(home()));
    let outsider = vault.signed_in(ned, verbs::ROOM_PIN_PUT, &args, place());
    assert_eq!(refused(outsider).word, words::NOT_IN_ROOM);
    let human = acting_for(&mut vault, bea, "Bea", ada, &args);
    assert_eq!(refused(human).word, words::NOT_IN_ROOM);
    let scout = agent(&mut vault);
    add(&mut vault, args.room, scout);
    let not_a_member = acting_for(&mut vault, scout, "Scout", ned, &args);
    assert_eq!(refused(not_a_member).word, words::NOT_IN_ROOM);

    let remove = RoomMember {
        room: args.room,
        who: ada.0,
    };
    let removed = scope_move(&mut vault, scope::REMOVE_FROM_ROOM, &remove);
    vault.done_or_confirmed(removed, &scope::REMOVE_FROM_ROOM);
    let former = acting_for(&mut vault, scout, "Scout", ada, &args);
    assert_eq!(refused(former).word, words::NOT_IN_ROOM);
    assert!(rows(&mut vault, kinds::ROOM_PIN).is_empty());
}

#[test]
fn a_wider_or_unrelated_place_a_missing_room_and_an_oversized_reason_write_nothing() {
    let (mut vault, mut args) = setup();
    let ada = member(&mut vault, args.room, "Ada");
    let other = Place {
        relationship: Axis::One(id("other")),
        ..home()
    };
    for at in [home(), other] {
        let answer = vault.signed_in(ada, verbs::ROOM_PIN_PUT, &args, at);
        assert_eq!(refused(answer).word, words::NOT_IN_ROOM);
    }
    let missing = RoomPinPutArgs {
        room: id("absent"),
        ..args.clone()
    };
    let unknown = vault.signed_in(ada, verbs::ROOM_PIN_PUT, &missing, place());
    assert_eq!(refused(unknown).word, words::NOT_IN_ROOM);
    args.reason = "é".repeat(257);
    let long = vault.signed_in(ada, verbs::ROOM_PIN_PUT, &args, place());
    assert_eq!(refused(long).word, words::INPUT_UNREADABLE);
    assert!(rows(&mut vault, kinds::ROOM_PIN).is_empty());
}

#[test]
fn memory_refuses_a_hidden_source_and_a_pin_cannot_make_it_readable() {
    let (mut vault, mut args) = setup();
    let ada = member(&mut vault, args.room, "Ada");
    let east = Place::whole_world(id("east"));
    args.row = note(&mut vault, east);
    let hidden = vault.signed_in(ada, verbs::ROOM_PIN_PUT, &args, place());
    assert_eq!(refused(hidden).word.as_str(), "memory.source_not_shown");
    assert!(rows(&mut vault, kinds::ROOM_PIN).is_empty());

    // The room maker can see both worlds, but the other member still sees no such pin.
    let pin: RoomPin = vault.owner(verbs::ROOM_PIN_PUT, &args, place());
    only_pin(&mut vault, &pin);
    let built = frame(&mut vault, ada, "hidden");
    assert!(!built.sections.iter().any(|s| s.key == "pins"));
    assert!(!built.state_text.contains(&args.reason));
}

#[test]
fn personal_pins_remain_private_and_drop_independently_of_the_shared_pin() {
    let (mut vault, args) = setup();
    let ada = member(&mut vault, args.room, "Ada");
    let bea = member(&mut vault, args.room, "Bea");
    let pin: RoomPin = vault.owner(verbs::ROOM_PIN_PUT, &args, place());
    let personal = PinArgs {
        row: args.row.clone(),
        reason: "my reminder".into(),
    };
    let put = vault.signed_in(ada, verbs::PIN_PUT, &personal, place());
    assert_eq!(
        decode::<Pinned>(&done(put, &verbs::PIN_PUT).0).row,
        args.row
    );
    assert_eq!(rows(&mut vault, kinds::PIN).len(), 1);
    assert!(
        frame(&mut vault, ada, "mine")
            .state_text
            .contains(&personal.reason)
    );
    let other = frame(&mut vault, bea, "theirs");
    assert!(other.state_text.contains(&args.reason));
    assert!(!other.state_text.contains(&personal.reason));

    let target = PinRef {
        row: args.row.clone(),
    };
    let drop = vault.signed_in(ada, verbs::PIN_DROP, &target, place());
    assert_eq!(
        decode::<Pinned>(&done(drop, &verbs::PIN_DROP).0).row,
        args.row
    );
    assert!(rows(&mut vault, kinds::PIN).is_empty());
    only_pin(&mut vault, &pin);
}
