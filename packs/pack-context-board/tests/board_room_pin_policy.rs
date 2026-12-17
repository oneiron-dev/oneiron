//! A room's pin policy follows the member the call is for, including calls made by an agent.

use core_gate::call::HandedValue;
use core_gate::core_body::part_a::scope::{self, History, Nothing, RoomAdd};
use core_gate::core_body::part_b::{machine, people};
use core_gate::types::{CallAnswer, CallId, CallReq};
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, roles};
use core_pack_api::decls::people::{InviteArgs, Invited, PersonId, PersonKind};
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::{ActInput, FormNames};
use pack_context_board::forms::{
    self, PinArgs, Pinned, RoomPin, RoomPinPolicy, RoomPinPolicyReadArgs, RoomPinPolicySetArgs,
    RoomPinPutArgs,
};
use pack_context_board::verbs::{PIN_PUT, ROOM_PIN_POLICY_READ, ROOM_PIN_POLICY_SET, ROOM_PIN_PUT};
use pack_context_board::{body, declaration, words};
use proofs_host::{Build, Vault, decode, done, host_account, refused};
use proofs_test_client::forms::{PutArgs, PutOutput};
use serde::Serialize;

fn id(label: &str) -> Id {
    Id::of(
        Purpose::new("board.room_pin_policy_test"),
        &[label.as_bytes()],
    )
}

fn home() -> Place {
    Place::whole_world(id("home"))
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

/// The vault owner makes the room and leaves a note in it for the members to pin.
fn room(
    vault: &mut Vault,
    label: &str,
    admin: PersonId,
    member: PersonId,
    scout: PersonId,
) -> (Place, RoomPinPutArgs) {
    let place = Place {
        relationship: Axis::One(id(label)),
        ..home()
    };
    let made = scope_move(vault, place, scope::MAKE_ROOM, &Nothing);
    let room = decode(&done(made, &scope::MAKE_ROOM).0);
    for who in [admin, member, scout] {
        let add = RoomAdd {
            room,
            who: who.0,
            history: History::Full,
            role: (who == admin).then_some(Name::new("scope.room_role.admin")),
        };
        let answer = scope_move(vault, place, scope::ADD_TO_ROOM, &add);
        vault.done_or_confirmed(answer, &scope::ADD_TO_ROOM);
    }
    let note = PutArgs { text: label.into() };
    let put: PutOutput = vault.owner(proofs_test_client::verbs::PUT, &note, place);
    let pin = RoomPinPutArgs {
        room,
        row: record_key(RecordId(put.note)),
        reason: "room agenda".into(),
    };
    (place, pin)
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
    scout: PersonId,
    principal: PersonId,
    verb: Name,
    args: &impl Serialize,
    place: Place,
) -> CallAnswer {
    vault.machine.later(10);
    let call = CallId::of(&[b"room pin policy", &vault.now().to_le_bytes()]);
    let challenge = vault.host().challenge(call);
    let presented = vault
        .host()
        .gate()
        .vouch_for_sign_in(&challenge, scout, host_account("Scout"))
        .unwrap();
    vault.host().call(CallReq {
        call,
        verb,
        input: proofs_host::frame(postcard::to_allocvec(args).unwrap()),
        presented,
        for_whom: Some(Holder::person(principal)),
        place,
    })
}

fn check_policy(vault: &mut Vault, who: PersonId, at: Place, room: Id, managers_only: bool) {
    let args = RoomPinPolicyReadArgs { room };
    let answer = vault.signed_in(who, ROOM_PIN_POLICY_READ, &args, at);
    let policy: RoomPinPolicy = decode(&done(answer, &ROOM_PIN_POLICY_READ).0);
    assert_eq!(
        policy,
        RoomPinPolicy {
            room,
            managers_only
        }
    );
}

#[test]
fn managers_restrict_only_their_room_and_only_shared_pins() {
    let mut vault = setup();
    let admin = vault.let_in_by_account("Ada", Some(home()));
    let member = vault.let_in_by_account("Bea", Some(home()));
    let scout = agent(&mut vault);
    let (at_a, a) = room(&mut vault, "A", admin, member, scout);
    let (at_b, b) = room(&mut vault, "B", admin, member, scout);
    for (at, pin) in [(at_a, &a), (at_b, &b)] {
        check_policy(&mut vault, member, at, pin.room, false);
        let answer = vault.signed_in(member, ROOM_PIN_PUT, pin, at);
        let stored: RoomPin = decode(&done(answer, &ROOM_PIN_PUT).0);
        assert_eq!(stored.pinned_by, member.0);
    }

    let restrict = RoomPinPolicySetArgs {
        room: a.room,
        managers_only: true,
    };
    let answer = vault.signed_in(admin, ROOM_PIN_POLICY_SET, &restrict, at_a);
    let policy: RoomPinPolicy = decode(&done(answer, &ROOM_PIN_POLICY_SET).0);
    assert_eq!(
        policy,
        RoomPinPolicy {
            room: a.room,
            managers_only: true
        }
    );
    vault.reopen();
    check_policy(&mut vault, member, at_a, a.room, true);
    check_policy(&mut vault, member, at_b, b.room, false);

    let open = RoomPinPolicySetArgs {
        room: a.room,
        managers_only: false,
    };
    for answer in [
        vault.signed_in(member, ROOM_PIN_PUT, &a, at_a),
        vault.signed_in(member, ROOM_PIN_POLICY_SET, &open, at_a),
        acting_for(&mut vault, scout, member, ROOM_PIN_PUT, &a, at_a),
        acting_for(&mut vault, scout, member, ROOM_PIN_POLICY_SET, &open, at_a),
    ] {
        assert_eq!(refused(answer).word, words::NOT_ROOM_MANAGER);
    }
    check_policy(&mut vault, member, at_a, a.room, true);
    done(
        vault.signed_in(member, ROOM_PIN_PUT, &b, at_b),
        &ROOM_PIN_PUT,
    );
    done(
        acting_for(&mut vault, scout, member, ROOM_PIN_PUT, &b, at_b),
        &ROOM_PIN_PUT,
    );
    done(
        vault.signed_in(admin, ROOM_PIN_PUT, &a, at_a),
        &ROOM_PIN_PUT,
    );
    done(vault.owner_answer(ROOM_PIN_PUT, &a, at_a), &ROOM_PIN_PUT);
    let delegated = acting_for(&mut vault, scout, admin, ROOM_PIN_PUT, &a, at_a);
    let pin: RoomPin = decode(&done(delegated, &ROOM_PIN_PUT).0);
    assert_eq!((pin.pinned_by, pin.via_agent), (admin.0, Some(scout.0)));

    let personal = PinArgs {
        row: a.row.clone(),
        reason: "my reminder".into(),
    };
    let mine = vault.signed_in(member, PIN_PUT, &personal, at_a);
    assert_eq!(decode::<Pinned>(&done(mine, &PIN_PUT).0).row, a.row);

    let outsider = vault.let_in_by_account("Cal", Some(home()));
    let read = RoomPinPolicyReadArgs { room: a.room };
    for (who, at) in [(outsider, at_a), (admin, home()), (admin, at_b)] {
        let answer = vault.signed_in(who, ROOM_PIN_POLICY_READ, &read, at);
        assert_eq!(refused(answer).word, words::NOT_IN_ROOM);
        let answer = vault.signed_in(who, ROOM_PIN_POLICY_SET, &open, at);
        assert_eq!(refused(answer).word, words::NOT_IN_ROOM);
    }
    done(
        vault.owner_answer(ROOM_PIN_POLICY_SET, &open, at_a),
        &ROOM_PIN_POLICY_SET,
    );
    check_policy(&mut vault, member, at_a, a.room, false);
    done(
        vault.signed_in(member, ROOM_PIN_PUT, &a, at_a),
        &ROOM_PIN_PUT,
    );
}

#[test]
fn the_walk_covers_the_policy_and_all_other_declared_forms() {
    let mut walked = FormNames::default();
    forms::walk(&mut walked);
    walked.against(&declaration()).unwrap();
}
