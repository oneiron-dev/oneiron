//! People can join by proof of an invitation link or by the inviter accepting on their behalf.

use crate::laboratory::{Device, call_on, invitation, from_link};
use super::bench::*;
use crate::Gate;
use crate::core_body::part_b::grant::RoleArgs;
use crate::core_body::part_b::people::{EnrolKeyArgs, InvitationArgs, Invited, WayBackArgs, WayBackStarted, WhoIsIn};
use crate::open::Start;
use core_decls::grant::Holder;
use core_decls::grant::roles;
use core_grant::Reach;
use core_people::acts::KeyClass;
use core_people::{PersonId, PersonKind};
use core_secret::KeyHandle;

fn invite(gate: &mut Gate, caller: Caller, name: &str, kind: PersonKind, label: &str) -> crate::CallAnswer {
    call(gate, caller, name, "people.invite", &invitation(label, kind, false, 86_400_000), vault_place(), at(1_200))
}

/// The invitation's row: its kind and state, and whether its end is armed as a due row.
fn invitation_waits(gate: &Gate, invited: &Invited, kind: PersonKind) {
    let (inv, _) = core_people::invitation::read_invitation(&gate.store.snapshot(), &invited.invitation).expect("the invitation's row");
    assert!(inv.admission.is_none());
    assert_eq!((inv.kind, inv.state, inv.person), (kind, core_people::InvitationState::Waiting, invited.person));
    let end = core_schedule::DueKey::new(crate::tables::jobs::INVITATION_END, Some(invited.invitation.0));
    assert!(core_rows::store::View::get(&gate.store.snapshot(), &end.row_key()).is_some(), "its end is armed in the invite's commit");
}

/// Admission must take its number at acceptance, never at invitation (gate-j1-4, q57).
#[test]
fn item_2_one_verb_invites_a_human_or_an_agent_in_a_rooted_vault() {
    let f = Folders::new();
    let mut gate = start_a(&f);
    let me = owner(&gate);
    for (n, kind) in [("bob", PersonKind::Human), ("scout", PersonKind::Agent)] {
        let invited: Invited = done_as(invite(&mut gate, me, &format!("invite {n}"), kind, n));
        invitation_waits(&gate, &invited, kind);
    }
}

// With no root yet, a link proves admission without binding a key (TRIAL[people-19]).
#[test]
fn item_2_the_invitee_accepts_the_invitation() {
    let f = Folders::new();
    let mut gate = opened(open_in(&f, Start::NoRootYet, at(1_000)));
    let args = invitation("bob", PersonKind::Human, true, 86_400_000);
    let invited = call(&mut gate, Caller::OneMachine, "invite bob", "people.invite", &args, vault_place(), at(1_200));
    let (bob, secret) = from_link(done_as(invited));
    let device = Device::new(bob.person);
    let accepted = crate::call::invitee::accept_on_own_proof(
        &mut gate, &device.keys, &device.key, bob.invitation, secret, "bob accepts", vault_place(), at(1_300),
    ).expect("prepare acceptance");
    let (_, receipt) = done(accepted);
    assert_eq!(receipt.actor, Holder::person(bob.person), "the act is bob's");
    assert!(receipt.under.is_empty(), "no Grant: the invitation is the power");
    assert!(gate.folded.people.is_in(&bob.person), "bob is in by his own accept");
}

fn enroll(gate: &mut Gate, person: PersonId) -> Device {
    let device = Device::new(person);
    let key = device.public();
    let class = KeyClass::Device;
    let possession = Some(device.possession(gate, person, class));
    let enrol = EnrolKeyArgs { person, key, class, possession };
    let me = owner(gate);
    let (enrolment, _) = held(call(gate, me, "enrol device", "people.enrol_key", &enrol, vault_place(), at(1_310)));
    confirm_own(gate, me, "confirm enrolment", &enrolment, at(1_311));
    assert_eq!(gate.folded.people.person_of_key(&key), Some(person));
    device
}

pub(super) fn start_a_with_bob_a_member(f: &Folders, at_place: core_rows::scope::Place) -> (Gate, Device) {
    let mut gate = start_a(f);
    let me = owner(&gate);
    let invited: Invited = done_as(invite(&mut gate, me, "invite bob", PersonKind::Human, "bob"));
    done(call(&mut gate, me, "accept for bob", "people.accept", &InvitationArgs { invitation: invited.invitation }, vault_place(), at(1_300)));
    let device = enroll(&mut gate, invited.person);
    let role = RoleArgs { holder: device.holder(), role: roles::MEMBER, reach: Reach::At(at_place) };
    done(call(&mut gate, me, "member for bob", "grant.give_role", &role, at_place, at(1_320)));
    (gate, device)
}

#[test]
fn item_2_the_owner_is_brought_back_in_after_a_lost_device() {
    let f = Folders::new();
    let mut gate = start_a(&f);
    let person = first_person(&gate);
    let lost = enroll(&mut gate, person);
    recover(&mut gate, lost.public());
}

#[test]
#[ignore = "DESIGN card T24 with VA-6: the Owner's only key is the vault's root key, and Vault refuses its removal with `vault.root_stays` (the holder of the root always stays); a lost root device needs a hand-over of the root by the kit, which card T24 does not speak of and no door gives"]
fn item_2_the_owner_whose_only_device_holds_the_root_is_brought_back_in_after_losing_it() {
    let f = Folders::new();
    let mut gate = start_a(&f);
    let lost = gate.keystore.public(&gate.signing_key.unwrap()).unwrap();
    recover(&mut gate, lost);
}

// The recovery root starts the hold. Only its landing may replace the old key.
fn recover(gate: &mut Gate, lost: core_secret::PublicKey) {
    let person = first_person(gate);
    let root = gate.folded.people.recovery_root_of(&person).unwrap();
    let device = Device::new(person);
    let new_key = device.public();
    let class = KeyClass::Device;
    let possession = device.possession(gate, person, class);
    let way = WayBackArgs { person, new_key, class, possession, remove: vec![lost] };
    let by_root = Caller::Key(KeyHandle(root.id()));
    let started: WayBackStarted = done_as(call(gate, by_root, "way back", "people.start_way_back", &way, vault_place(), at(2_000)));
    let copy = core_schedule::ThisCopy { id: gate.copy.storage, joined: gate.copy.joined };
    let armed = core_schedule::due(&gate.store.snapshot(), core_rows::scope::Moment(u64::MAX), &copy)
        .into_iter()
        .find(|d| d.key.job == crate::tables::jobs::WAY_BACK_LANDING)
        .expect("the start commit arms the landing");
    let hold = core_vault::ActId(armed.key.subject.expect("the landing names its hold"));
    let hold = gate.folded.people.hold(&hold).expect("the hold counts");
    assert_eq!((hold.settles, hold.ends_at), (gate.machine, armed.due_at));
    let due = started.due;
    assert_eq!(due, armed.due_at);
    let keys = |gate: &Gate| [lost, new_key].map(|key| gate.folded.people.person_of_key(&key));
    assert_eq!(keys(gate), [Some(person), None]);
    crate::g1::quiet_tick(gate, due.0 + 1);
    assert_eq!(keys(gate), [None, Some(person)]);
    let who: WhoIsIn = done_as(call_on(gate, &device, crate::core_body::part_b::people::READ, &(), due.0 + 10));
    assert_eq!(who.people, vec![(person, PersonKind::Human)]);
}
