//! A room's pin policy follows the member the call is for, including calls made by an agent.

use crate::fixtures::{home, note};
use crate::room::{hosted, place, signed};
use core_gate::call::HandedValue;
use core_gate::core_body::part_a::scope::{ADD_TO_ROOM, History, RoomAdd};
use core_gate::core_body::part_b::people;
use core_gate::types::{CallAnswer, CallId, CallReq};
use core_grant::Reach;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, roles};
use core_pack_api::decls::people::{InviteArgs, Invited, PersonId, PersonKind};
use core_pack_api::rows::scope::Place;
use pack_context_board::forms::{
    PinArgs, Pinned, RoomPin, RoomPinPolicy, RoomPinPolicyReadArgs, RoomPinPolicySetArgs,
    RoomPinPutArgs,
};
use pack_context_board::verbs::{PIN_PUT, ROOM_PIN_POLICY_READ, ROOM_PIN_POLICY_SET, ROOM_PIN_PUT};
use pack_context_board::words;
use proofs_host::{Vault, decode, done, host_account, refused};
use serde::Serialize;

/// The vault owner makes the room and leaves a note in it for the members to pin.
fn room(
    vault: &mut Vault,
    label: &str,
    admin: PersonId,
    member: PersonId,
    scout: PersonId,
) -> (Place, RoomPinPutArgs) {
    let place = place(label);
    let room = vault.make_room(place, &[]);
    let admin = RoomAdd {
        room,
        who: admin.0,
        history: History::Full,
        role: Some(Name::new("scope.room_role.admin")),
    };
    let added = vault.call_at(None, ADD_TO_ROOM, &admin, place);
    vault.done_or_confirmed(added, &ADD_TO_ROOM);
    for who in [member, scout] {
        vault.add_to_room(place, room, who);
    }
    let pin = RoomPinPutArgs {
        room,
        row: note(vault, label, place),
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
    vault.name_agent(invited.person);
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
    let policy: RoomPinPolicy = signed(vault, who, ROOM_PIN_POLICY_READ, &args, at);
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
    let mut vault = hosted();
    let admin = vault.let_in_by_account("Ada", Some(home()));
    let member = vault.let_in_by_account("Bea", Some(home()));
    let scout = agent(&mut vault);
    let (at_a, a) = room(&mut vault, "A", admin, member, scout);
    let (at_b, b) = room(&mut vault, "B", admin, member, scout);
    for (at, pin) in [(at_a, &a), (at_b, &b)] {
        check_policy(&mut vault, member, at, pin.room, false);
        let stored: RoomPin = signed(&mut vault, member, ROOM_PIN_PUT, pin, at);
        assert_eq!(stored.pinned_by, member.0);
    }

    let restrict = RoomPinPolicySetArgs {
        room: a.room,
        managers_only: true,
    };
    let policy: RoomPinPolicy = signed(&mut vault, admin, ROOM_PIN_POLICY_SET, &restrict, at_a);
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
    for answer in [
        vault.signed_in(member, ROOM_PIN_PUT, &b, at_b),
        acting_for(&mut vault, scout, member, ROOM_PIN_PUT, &b, at_b),
        vault.signed_in(admin, ROOM_PIN_PUT, &a, at_a),
        vault.owner_answer(ROOM_PIN_PUT, &a, at_a),
    ] {
        done(answer, &ROOM_PIN_PUT);
    }
    let delegated = acting_for(&mut vault, scout, admin, ROOM_PIN_PUT, &a, at_a);
    let pin: RoomPin = decode(&done(delegated, &ROOM_PIN_PUT).0);
    assert_eq!((pin.pinned_by, pin.via_agent), (admin.0, Some(scout.0)));

    let personal = PinArgs {
        row: a.row.clone(),
        reason: "my reminder".into(),
    };
    let mine: Pinned = signed(&mut vault, member, PIN_PUT, &personal, at_a);
    assert_eq!(mine.row, a.row);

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
