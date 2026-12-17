//! Dropping a shared pin through the Gate changes only that room's entry.

use core_gate::call::HandedValue;
use core_gate::core_body::part_a::scope::{self, History, Nothing, RoomAdd, RoomMember};
use core_gate::core_body::part_b::{machine, people};
use core_gate::types::{CallAnswer, CallId, CallReq};
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, roles};
use core_pack_api::decls::people::{InviteArgs, Invited, PersonId, PersonKind};
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::{Row, RowKey};
use core_pack_api::{ActInput, FormNames};
use pack_context_board::forms::{
    self, PinArgs, RoomPin, RoomPinDropArgs, RoomPinDropped, RoomPinPolicySetArgs, RoomPinPutArgs,
    RoomPinReadArgs, RoomPins,
};
use pack_context_board::verbs::{
    PIN_PUT, ROOM_PIN_DROP, ROOM_PIN_POLICY_SET, ROOM_PIN_PUT, ROOM_PIN_READ,
};
use pack_context_board::{body, declaration, kinds, words};
use proofs_host::{Build, Vault, decode, done, host_account, refused};
use proofs_test_client::forms::{ListArgs, NoteSeen, PutArgs, PutOutput};
use proofs_test_client::verbs::{LIST, PUT};
use serde::Serialize;

fn id(label: &str) -> Id {
    Id::of(
        Purpose::new("board.room_pin_drop_test"),
        &[label.as_bytes()],
    )
}

fn home() -> Place {
    Place::whole_world(id("home"))
}

fn place(label: &str) -> Place {
    Place {
        relationship: Axis::One(id(label)),
        ..home()
    }
}

fn setup() -> Vault {
    let build = Build::default().with_pack(declaration(), body()).with_pack(
        proofs_test_client::declaration(),
        proofs_test_client::body(),
    );
    let mut vault = Vault::open_hosted(build);
    vault.install(&declaration());
    vault.install(&proofs_test_client::declaration());
    vault.never_ask_for_reversible_work();
    vault
}

fn scope_move(vault: &mut Vault, at: Place, verb: Name, args: &impl Serialize) -> CallAnswer {
    let input = ActInput {
        place: Some(at),
        args: postcard::to_allocvec(args).unwrap(),
        ..ActInput::default()
    };
    vault.owner_frame(verb, input, at)
}

fn room(vault: &mut Vault, at: Place, members: &[(PersonId, Option<Name>)]) -> Id {
    let made = scope_move(vault, at, scope::MAKE_ROOM, &Nothing);
    let room = decode(&done(made, &scope::MAKE_ROOM).0);
    for (who, role) in members {
        let add = RoomAdd {
            room,
            who: who.0,
            history: History::Full,
            role: role.clone(),
        };
        let added = scope_move(vault, at, scope::ADD_TO_ROOM, &add);
        vault.done_or_confirmed(added, &scope::ADD_TO_ROOM);
    }
    room
}

fn note(vault: &mut Vault) -> RowKey {
    let args = PutArgs {
        text: "tool list".into(),
    };
    let put: PutOutput = vault.owner(PUT, &args, home());
    record_key(RecordId(put.note))
}

fn pin(vault: &mut Vault, who: PersonId, at: Place, target: &RoomPinDropArgs) -> RoomPin {
    let args = RoomPinPutArgs {
        room: target.room,
        row: target.row.clone(),
        reason: "for repairs".into(),
    };
    let answer = vault.signed_in(who, ROOM_PIN_PUT, &args, at);
    decode(&done(answer, &ROOM_PIN_PUT).0)
}

fn read(vault: &mut Vault, who: PersonId, at: Place, room: Id) -> Vec<RoomPin> {
    let answer = vault.signed_in(who, ROOM_PIN_READ, &RoomPinReadArgs { room }, at);
    decode::<RoomPins>(&done(answer, &ROOM_PIN_READ).0).pins
}

fn check_drop(answer: CallAnswer, target: &RoomPinDropArgs, was_there: bool) {
    let dropped: RoomPinDropped = decode(&done(answer, &ROOM_PIN_DROP).0);
    assert_eq!(dropped.room, target.room);
    assert_eq!(dropped.row, target.row);
    assert_eq!(dropped.was_there, was_there);
}

fn personal_pins(vault: &mut Vault) -> Vec<(RowKey, Row)> {
    let pins = vault
        .stored_rows()
        .into_iter()
        .filter(|(key, _)| key.table == kinds::PIN)
        .collect();
    vault.reopen();
    pins
}

#[test]
fn another_member_drops_only_the_requested_rooms_pin_once() {
    let mut vault = setup();
    let ada = vault.let_in_by_account("Ada", Some(home()));
    let bea = vault.let_in_by_account("Bea", Some(home()));
    let shop = place("workshop");
    let lab = place("lab");
    let first = RoomPinDropArgs {
        room: room(&mut vault, shop, &[(ada, None), (bea, None)]),
        row: note(&mut vault),
    };
    let second = RoomPinDropArgs {
        room: room(&mut vault, lab, &[(ada, None)]),
        row: first.row.clone(),
    };
    let shared = pin(&mut vault, ada, shop, &first);
    let other = pin(&mut vault, ada, lab, &second);
    let personal = PinArgs {
        row: first.row.clone(),
        reason: "my reminder".into(),
    };
    done(vault.signed_in(ada, PIN_PUT, &personal, shop), &PIN_PUT);
    let before = personal_pins(&mut vault);
    assert_eq!(before.len(), 1);
    assert_eq!(read(&mut vault, ada, shop, first.room), [shared]);

    let removed = vault.signed_in(bea, ROOM_PIN_DROP, &first, shop);
    check_drop(removed, &first, true);
    assert!(read(&mut vault, ada, shop, first.room).is_empty());
    let repeated = vault.signed_in(bea, ROOM_PIN_DROP, &first, shop);
    check_drop(repeated, &first, false);
    assert_eq!(read(&mut vault, ada, lab, second.room), [other]);
    assert_eq!(personal_pins(&mut vault), before);

    let listed = vault.signed_in(ada, LIST, &ListArgs::default(), home());
    let notes: Vec<NoteSeen> = decode(&done(listed, &LIST).0);
    assert_eq!(notes.len(), 1);
    assert_eq!(record_key(RecordId(notes[0].note)), first.row);
    assert_eq!(notes[0].text, "tool list");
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

fn drop_for(
    vault: &mut Vault,
    scout: PersonId,
    principal: PersonId,
    place: Place,
    target: &RoomPinDropArgs,
) -> CallAnswer {
    vault.machine.later(10);
    let call = CallId::of(&[b"room pin drop", &vault.now().to_le_bytes()]);
    let challenge = vault.host().challenge(call);
    let presented = vault
        .host()
        .gate()
        .vouch_for_sign_in(&challenge, scout, host_account("Scout"))
        .unwrap();
    vault.host().call(CallReq {
        call,
        verb: ROOM_PIN_DROP,
        input: proofs_host::frame(postcard::to_allocvec(target).unwrap()),
        presented,
        for_whom: Some(Holder::person(principal)),
        place,
    })
}

#[test]
fn a_restriction_checks_the_members_role_even_when_an_agent_drops_the_pin() {
    let mut vault = setup();
    let admin = vault.let_in_by_account("Ada", Some(home()));
    let member = vault.let_in_by_account("Bea", Some(home()));
    let scout = agent(&mut vault);
    let at = place("workshop");
    let role = Some(Name::new("scope.room_role.admin"));
    let members = [(admin, role), (member, None), (scout, None)];
    let room = room(&mut vault, at, &members);
    let target = RoomPinDropArgs {
        room,
        row: note(&mut vault),
    };
    pin(&mut vault, admin, at, &target);
    let delegated = drop_for(&mut vault, scout, member, at, &target);
    check_drop(delegated, &target, true);
    assert!(read(&mut vault, admin, at, room).is_empty());

    let shared = pin(&mut vault, member, at, &target);
    let restrict = RoomPinPolicySetArgs {
        room,
        managers_only: true,
    };
    let set = vault.signed_in(admin, ROOM_PIN_POLICY_SET, &restrict, at);
    done(set, &ROOM_PIN_POLICY_SET);
    let ordinary = vault.signed_in(member, ROOM_PIN_DROP, &target, at);
    assert_eq!(refused(ordinary).word, words::NOT_ROOM_MANAGER);
    let delegated = drop_for(&mut vault, scout, member, at, &target);
    assert_eq!(refused(delegated).word, words::NOT_ROOM_MANAGER);
    assert_eq!(read(&mut vault, member, at, room), [shared]);

    let owner = vault.owner_answer(ROOM_PIN_DROP, &target, at);
    check_drop(owner, &target, true);
    assert!(read(&mut vault, member, at, room).is_empty());
    let absent = vault.signed_in(member, ROOM_PIN_DROP, &target, at);
    assert_eq!(refused(absent).word, words::NOT_ROOM_MANAGER);

    pin(&mut vault, admin, at, &target);
    let direct = vault.signed_in(admin, ROOM_PIN_DROP, &target, at);
    check_drop(direct, &target, true);
    assert!(read(&mut vault, member, at, room).is_empty());

    pin(&mut vault, admin, at, &target);
    let delegated = drop_for(&mut vault, scout, admin, at, &target);
    check_drop(delegated, &target, true);
    assert!(read(&mut vault, member, at, room).is_empty());
}

#[test]
fn a_member_at_the_wrong_place_or_no_longer_in_the_room_cannot_drop_a_pin() {
    let mut vault = setup();
    let ada = vault.let_in_by_account("Ada", Some(home()));
    let bea = vault.let_in_by_account("Bea", Some(home()));
    let at = place("workshop");
    let room = room(&mut vault, at, &[(ada, None), (bea, None)]);
    let target = RoomPinDropArgs {
        room,
        row: note(&mut vault),
    };
    let shared = pin(&mut vault, ada, at, &target);
    for wrong in [home(), place("lab")] {
        let answer = vault.signed_in(bea, ROOM_PIN_DROP, &target, wrong);
        assert_eq!(refused(answer).word, words::NOT_IN_ROOM);
    }
    let remove = RoomMember { room, who: bea.0 };
    let removed = scope_move(&mut vault, at, scope::REMOVE_FROM_ROOM, &remove);
    vault.done_or_confirmed(removed, &scope::REMOVE_FROM_ROOM);
    let former = vault.signed_in(bea, ROOM_PIN_DROP, &target, at);
    assert_eq!(refused(former).word, words::NOT_IN_ROOM);
    assert_eq!(read(&mut vault, ada, at, room), [shared]);
}

#[test]
fn every_declared_form_is_walked_once() {
    let mut walked = FormNames::default();
    forms::walk(&mut walked);
    walked.against(&declaration()).unwrap();
}
