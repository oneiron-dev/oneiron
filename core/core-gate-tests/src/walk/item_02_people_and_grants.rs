//! Item 2 of "What a bare node can do": "Invite a person, human or agent, with one verb; give a
//! role or a Grant written by hand; show who is in; take a Grant back. Bring the Owner back in
//! after a lost device."
//!
//! Walked in the vault of start A (the rooted vault the design means) and in a vault of start C,
//! where every row move of People and Grant is a body that runs. The forms are part B's own
//! (public since J1). The invitee accepts by their own proof (2.3, People's second pass); in a
//! rooted vault that act waits for the fold (see 2.3 in start A), so where a person must be in for
//! a later sentence, the Owner still accepts a first-pass invitation in the invitee's place.

use super::bench::*;
use crate::Gate;
use crate::core_body::part_b::grant::{RoleArgs, Shown};
use crate::core_body::part_b::people::{EnrolKeyArgs, InvitationArgs, InviteArgs, Invited, WayBackArgs, WayBackStarted, WhoIsIn};
use crate::open::Start;
use core_grant::fold::{Give, TakeBack};
use core_decls::grant::Holder;
use core_decls::grant::roles;
use core_grant::{Grant, GrantId, GrantKind, GrantState, Reach};
use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
use core_people::{PersonId, PersonKind};
use core_secret::KeyHandle;
use std::collections::BTreeMap;

fn invite(gate: &mut Gate, caller: Caller, name: &str, kind: PersonKind, label: &str) -> crate::CallAnswer {
    call(gate, caller, name, "people.invite", &InviteArgs { kind, label: label.into(), lasts: 86_400_000, by_link: false, asks_account: false }, vault_place(), at(1_200))
}

fn who_is_in(gate: &mut Gate, caller: Caller, name: &str, t: crate::Times) -> Vec<(PersonId, PersonKind)> {
    let w: WhoIsIn = done_as(call(gate, caller, name, "people.read", &(), vault_place(), t));
    w.people
}

fn shown(gate: &mut Gate, caller: Caller, name: &str, t: crate::Times) -> Vec<(Grant, GrantState)> {
    let s: Shown = done_as(call(gate, caller, name, "grant.show", &(), vault_place(), t));
    s.grants
}

fn grants_of(gate: &mut Gate, caller: Caller, name: &str, holder: Holder, t: crate::Times) -> Vec<(Grant, GrantState)> {
    shown(gate, caller, name, t).into_iter().filter(|(g, _)| g.holder == holder).collect()
}

/// A vault of start C with two people let in by an invitation each: the Owner invites, and (the
/// invitee's own accept not passing: `item_2_the_invitee_accepts_the_invitation`) the Owner accepts
/// it in the invitee's place, which the body of `people.accept` allows with no root.
pub(super) fn start_c_with_bob_and_scout(f: &Folders) -> (Gate, PersonId, PersonId) {
    let mut gate = opened(open_in(f, Start::NoRootYet, at(1_000)));
    let me = Caller::OneMachine;
    let bob: Invited = done_as(invite(&mut gate, me, "invite bob", PersonKind::Human, "bob"));
    let scout: Invited = done_as(invite(&mut gate, me, "invite scout", PersonKind::Agent, "scout"));
    for (n, i) in [("bob", &bob), ("scout", &scout)] {
        done(call(&mut gate, me, &format!("accept {n}"), "people.accept", &InvitationArgs { invitation: i.invitation }, vault_place(), at(1_300)));
    }
    (gate, bob.person, scout.person)
}

/// The invitation's row: its kind and state, and whether its end is armed as a due row.
fn invitation_waits(gate: &Gate, invited: &Invited, kind: PersonKind) {
    let (inv, _) = core_people::invitation::read_invitation(&gate.store.snapshot(), &invited.invitation).expect("the invitation's row");
    assert_eq!((inv.kind, inv.state, inv.person), (kind, core_people::InvitationState::Waiting, invited.person));
    let end = core_schedule::DueKey::new(crate::tables::jobs::INVITATION_END, Some(invited.invitation.0));
    assert!(core_rows::store::View::get(&gate.store.snapshot(), &end.row_key()).is_some(), "its end is armed in the invite's commit");
}

// ---------------------------------------------------------------------------------------------
// 2.1, 2.2 Invite a person, human or agent, with one verb
// ---------------------------------------------------------------------------------------------

/// 2.1 in start C: one verb invites a human and an agent; each invitation waits as a row.
#[test]
fn item_2_one_verb_invites_a_human_or_an_agent_in_a_vault_with_no_root() {
    let f = Folders::new();
    let mut gate = opened(open_in(&f, Start::NoRootYet, at(1_000)));
    for (n, kind) in [("bob", PersonKind::Human), ("scout", PersonKind::Agent)] {
        let invited: Invited = done_as(invite(&mut gate, Caller::OneMachine, &format!("invite {n}"), kind, n));
        invitation_waits(&gate, &invited, kind);
    }
}

/// 2.2 in start A: the same verb in the rooted vault. Since gate-j1-4's mend (q57, row
/// invite-number-at-accept) nothing is signed at the invite: the invitation's row carries no
/// admission and takes no number of the inviter's sequence; the admission is signed and appended
/// at the accept.
#[test]
fn item_2_one_verb_invites_a_human_or_an_agent_in_a_rooted_vault() {
    let f = Folders::new();
    let mut gate = start_a(&f);
    let me = owner(&gate);
    for (n, kind) in [("bob", PersonKind::Human), ("scout", PersonKind::Agent)] {
        let invited: Invited = done_as(invite(&mut gate, me, &format!("invite {n}"), kind, n));
        invitation_waits(&gate, &invited, kind);
        let (inv, _) = core_people::invitation::read_invitation(&gate.store.snapshot(), &invited.invitation).expect("the row");
        assert!(inv.admission.is_none(), "the invite signs nothing: the admission is signed at the accept (gate-j1-4, q57)");
    }
}

/// Invites by a link (People's second pass): the invitation and the link's secret, which the Gate
/// hands beside the answer once and keeps in no row.
fn invite_by_link(gate: &mut Gate, caller: Caller, name: &str, kind: PersonKind, label: &str) -> (Invited, [u8; 32]) {
    let a = InviteArgs { kind, label: label.into(), lasts: 86_400_000, by_link: true, asks_account: false };
    let handed: crate::call::HandedValue = done_as(call(gate, caller, name, "people.invite", &a, vault_place(), at(1_200)));
    let secret: [u8; 32] = handed.value.as_slice().try_into().expect("a link's secret is 32 bytes");
    (postcard::from_bytes(&handed.answer).expect("the invitation"), secret)
}

/// Bob's own device accepts by his own proof: his new key over the Gate's challenge and the
/// invitation, the link's secret; in a rooted vault his device signs the accept (prepare, land).
fn bob_accepts(gate: &mut Gate, device: &Device, bob: &Invited, secret: [u8; 32]) -> crate::CallAnswer {
    crate::call::invitee::accept_on_own_proof(gate, &device.keys, &device.key, bob.invitation, secret, "bob accepts", vault_place(), at(1_300))
        .unwrap_or_else(|r| panic!("the prepare step: {r}"))
}

/// 2.3 The invitee's half of the invitation: the person invited accepts it, by their own proof
/// (step 3, 1.6, row "accept": "the invited person, on the machine the invitation names"), in
/// start C: People's `prove_invitee` proves bob by the link's secret and his new key; the accept
/// is rows (no root, no signed act); the act is bob's, under no Grant. His key binds to nothing
/// there (TRIAL[people-19]; 2.8 in start C below).
#[test]
fn item_2_the_invitee_accepts_the_invitation() {
    let f = Folders::new();
    let mut gate = opened(open_in(&f, Start::NoRootYet, at(1_000)));
    let (bob, secret) = invite_by_link(&mut gate, Caller::OneMachine, "invite bob", PersonKind::Human, "bob");
    let device = Device::new();
    let (_, receipt) = done(bob_accepts(&mut gate, &device, &bob, secret));
    assert_eq!(receipt.actor, Holder::person(bob.person), "the act is bob's");
    assert!(receipt.under.is_empty(), "no Grant: the invitation is the power");
    assert!(gate.folded.people.is_in(&bob.person), "bob is in by his own accept");
}

/// 2.3 in start A: the same, and the accept is ONE act signed by bob's new key, which admits him
/// and binds that key (`people.invitee_accepted`).
///
/// WHAT HAPPENED: everything up to the land passes (People proves bob; the Gate's prepare step
/// gives the body his device signs; People's `accept_by_invitee` takes the signed act); the commit
/// then folds the act and the fold's check (b) of the signer's standing holds it aside
/// (`gate.act_not_counted`): a `NewKey` signer has no standing before its own act.
/// WHERE: `fold.rs` (the line `!folded.values.standing.contains_key(&act.body.signer)`).
/// WHOSE: the fold's builder (People's notes: `signer_of(&kind).signs_before_standing()`).
#[test]
fn item_2_the_invitee_accepts_the_invitation_in_a_rooted_vault() {
    let f = Folders::new();
    let mut gate = start_a(&f);
    let me = owner(&gate);
    let (bob, secret) = invite_by_link(&mut gate, me, "invite bob", PersonKind::Human, "bob");
    let device = Device::new();
    let answer = bob_accepts(&mut gate, &device, &bob, secret);
    if let crate::CallAnswer::Refused { refusal, .. } = &answer {
        panic!("the land step refused {}: {}", refusal.word, refusal.why);
    }
    let (_, receipt) = done(answer);
    assert_eq!(receipt.actor, Holder::person(bob.person), "the act is bob's");
    assert_eq!(receipt.acts.len(), 1, "bob's own signed accept");
    assert!(gate.folded.people.is_in(&bob.person), "bob is in by his own accept");
    let key = device.keys.public(&device.key).expect("bob's key");
    assert_eq!(gate.folded.people.person_of_key(&key), Some(bob.person), "his new key speaks for him");
    let role = RoleArgs { holder: Holder::person(bob.person), role: roles::MEMBER, reach: Reach::At(home()) };
    done(call(&mut gate, me, "member for bob", "grant.give_role", &role, home(), at(1_320)));
    let (_, receipt) = done(call_from_device(&mut gate, &device, "bob reads", "people.read", &(), home(), at(1_400)));
    assert_eq!(receipt.actor, Holder::person(bob.person), "bob acts under his role by his own key");
}

// ---------------------------------------------------------------------------------------------
// 2.4 to 2.7 Give a role or a Grant written by hand; show who is in; take a Grant back
// ---------------------------------------------------------------------------------------------

/// 2.4 to 2.7 in start C: a role to a human, a Grant written by hand to an agent, who is in,
/// every Grant shown, and one Grant taken back (it ends; the other stands).
#[test]
fn item_2_a_role_and_a_grant_by_hand_are_given_shown_and_one_is_taken_back() {
    let f = Folders::new();
    let (mut gate, bob, scout) = start_c_with_bob_and_scout(&f);
    let me = Caller::OneMachine;
    // 2.6 Who is in.
    let mut people = who_is_in(&mut gate, me, "who", at(1_400));
    people.sort_by_key(|(p, _)| *p);
    let mut want = vec![(first_person(&gate), PersonKind::Human), (bob, PersonKind::Human), (scout, PersonKind::Agent)];
    want.sort_by_key(|(p, _)| *p);
    assert_eq!(people, want);
    // 2.4 A role for bob.
    let role = RoleArgs { holder: Holder::person(bob), role: roles::MEMBER, reach: Reach::At(home()) };
    done(call(&mut gate, me, "member for bob", "grant.give_role", &role, home(), at(1_500)));
    // 2.5 A Grant written by hand for the agent: two powers at one world.
    let by_hand = Give {
        holder: Holder::person(scout),
        role: None,
        powers: [core_decls::grant::powers::READ, core_decls::grant::powers::WORK].into_iter().collect(),
        reach: Reach::At(home()),
        kind: GrantKind::Ordinary,
        line_maxima: BTreeMap::new(),
        widens: None,
    };
    done(call(&mut gate, me, "by hand for scout", "grant.give", &by_hand, home(), at(1_510)));
    // 2.6 Shown: each holds the Grant given, standing.
    let bobs = grants_of(&mut gate, me, "show bob", Holder::person(bob), at(1_600));
    assert_eq!(bobs.len(), 1);
    assert_eq!((bobs[0].0.role.clone(), bobs[0].1), (Some(roles::MEMBER), GrantState::Standing));
    let scouts = grants_of(&mut gate, me, "show scout", Holder::person(scout), at(1_610));
    assert_eq!(scouts.len(), 1);
    assert_eq!((scouts[0].0.powers.clone(), scouts[0].1), (by_hand.powers.clone(), GrantState::Standing));
    // 2.7 Take the agent's Grant back.
    let grant: GrantId = scouts[0].0.id;
    done(call(&mut gate, me, "take back scout's", "grant.take_back", &TakeBack { grant }, home(), at(1_700)));
    let scouts = grants_of(&mut gate, me, "show scout again", Holder::person(scout), at(1_710));
    assert_eq!(scouts.iter().map(|(g, s)| (g.id, *s)).collect::<Vec<_>>(), vec![(grant, GrantState::Ended)]);
    let bobs = grants_of(&mut gate, me, "show bob again", Holder::person(bob), at(1_720));
    assert_eq!(bobs[0].1, GrantState::Standing, "the other Grant stands");
}

/// A vault of start A with bob in, his device's key enrolled, and the role Member at `at_place`:
/// the Owner invites; accepts in bob's place (by hand: 2.3); enrols bob's first key with bob's
/// proof of possession ("a holder of the power to add people, for a person who holds no key yet",
/// people-6); gives the role.
pub(super) fn start_a_with_bob_a_member(f: &Folders, at_place: core_rows::scope::Place) -> (Gate, PersonId, Device) {
    let mut gate = start_a(f);
    let me = owner(&gate);
    let invited: Invited = done_as(invite(&mut gate, me, "invite bob", PersonKind::Human, "bob"));
    done(call(&mut gate, me, "accept for bob", "people.accept", &InvitationArgs { invitation: invited.invitation }, vault_place(), at(1_300)));
    let bob = invited.person;
    let device = Device::new();
    let key = device.keys.public(&device.key).expect("bob's key");
    let possession = device
        .keys
        .sign(&device.key, PURPOSE_KEY_POSSESSION, &possession_message(gate.folded.vault.vault(), bob, key, KeyClass::Device))
        .expect("bob's key signs its possession");
    let enrol = EnrolKeyArgs { person: bob, key, class: KeyClass::Device, possession: Some(possession) };
    // Card T10: a change of keys is a guarded act; the Owner's own is held for his one confirm.
    let (enrolment, _) = held(call(&mut gate, me, "enrol bob's key", "people.enrol_key", &enrol, vault_place(), at(1_310)));
    confirm_own(&mut gate, me, "confirm bob's key", &enrolment, at(1_311));
    let role = RoleArgs { holder: Holder::person(bob), role: roles::MEMBER, reach: Reach::At(at_place) };
    done(call(&mut gate, me, "member for bob", "grant.give_role", &role, at_place, at(1_320)));
    (gate, bob, device)
}

/// 2.8 in start A: the role given lets bob act (a read and a write the role covers, as bob, under
/// it); its take-back stops him (Grant's word, with a receipt).
#[test]
fn item_2_in_a_rooted_vault_the_person_given_a_role_acts_under_it_until_it_is_taken_back() {
    let f = Folders::new();
    let (mut gate, bob, device) = start_a_with_bob_a_member(&f, home());
    // At the home world, where his role reaches.
    let (_, receipt) = done(call_from_device(&mut gate, &device, "bob reads", "people.read", &(), home(), at(1_400)));
    assert_eq!(receipt.actor, Holder::person(bob), "the act is bob's");
    let mut r = super::item_05_memory::record("bob's words", "bob");
    r.level = core_rows::scope::level::PRIVATE;
    let (_, receipt) = done(call_from_device(&mut gate, &device, "bob writes", "memory.put_record", &r, home(), at(1_410)));
    assert_eq!((receipt.actor, receipt.end), (Holder::person(bob), crate::types::ReceiptEnd::Applied));
    assert!(!receipt.under.is_empty(), "under bob's role Grant");
    let me = owner(&gate);
    let grant = grants_of(&mut gate, me, "show bob", Holder::person(bob), at(1_500))[0].0.id;
    done(call(&mut gate, me, "take back bob's", "grant.take_back", &TakeBack { grant }, home(), at(1_510)));
    let refusal = refused(call_from_device(&mut gate, &device, "bob writes again", "memory.put_record", &super::item_05_memory::record("more", "bob 2"), home(), at(1_600)));
    assert_eq!(refusal.0.word, core_grant::words::MISSING_POWER);
    assert_eq!(refusal.1.expect("a receipt").actor, Holder::person(bob));
}

/// 2.8 in start C: the person given a role acts under it.
///
/// WHAT: a role or a Grant is given so that the person may act under it; taken back, they may not.
/// WHAT HAPPENED: in start C nobody but the first person can be proved (`Presented::OneMachine`
/// proves the vault's one owner; `part_from_rows` binds no key to anyone, and `people.enrol_key`
/// refuses `gate.needs_root`); bob's device key is refused `people.key_not_bound`, so bob never calls:
/// the Grant he holds cannot be used. In start A he acts (the test above).
/// WHERE: `core_people::prove` (`OneMachine`), `judge.rs` `prove_presented`.
/// WHOSE: DESIGN: step 2, 4.5 says start C is "one machine" where "the first person acts under the
/// proof this host takes for its one owner" and is silent on how a second person is proved there;
/// step 1 item 2 lets the vault invite people.
// Card T23, "Before a root": the accept by the invitee's own proof binds his key in his row, and the rows of the one
// machine are the roster, so bob is proved by the key on his device and acts under the role he was given.
#[test]
fn item_2_the_person_given_a_role_acts_under_it_until_it_is_taken_back() {
    let f = Folders::new();
    let mut gate = opened(open_in(&f, Start::NoRootYet, at(1_000)));
    let (invited, secret) = invite_by_link(&mut gate, Caller::OneMachine, "invite bob", PersonKind::Human, "bob");
    let device = Device::new();
    done(bob_accepts(&mut gate, &device, &invited, secret));
    let bob = invited.person;
    let role = RoleArgs { holder: Holder::person(bob), role: roles::MEMBER, reach: Reach::At(home()) };
    done(call(&mut gate, Caller::OneMachine, "member for bob", "grant.give_role", &role, home(), at(1_500)));
    let (_, receipt) = done(call_from_device(&mut gate, &device, "bob reads", "people.read", &(), home(), at(1_600)));
    assert_eq!(receipt.actor, Holder::person(bob), "the act is bob's");
    assert!(!receipt.under.is_empty(), "and it runs under the role he was given, at the place it reaches");
}

// ---------------------------------------------------------------------------------------------
// 2.9 Bring the Owner back in after a lost device
// ---------------------------------------------------------------------------------------------

/// 2.9 in start A: a device of the Owner's is lost; a new device's key comes in by the way back in
/// (step 3, 1.4; VA-4, VA-5, VA-7; card T24): the call is the recovery root's, the act is signed by
/// it (the Gate's table of signers, `call/sign.rs`) and names the machine at the vault's root as
/// its settler; its commit arms the landing at the end of the wait; the tick after the wait lands
/// it, signed by that machine's own key: the end of the hold, the enrolment of the new key and the
/// removal of the lost one, each bound to that end, in one commit. The new key speaks for the
/// Owner, the lost one no longer does, and the Owner acts from the new device.
///
/// The lost device is one the Owner enrolled, not the one whose key roots the vault: an end never
/// takes the standing of the root's holder (`vault.root_stays`; the root is handed on, VA-6), so a
/// way back in removes no root key.
///
/// By hand: the recovery root `open` made is in the Gate's keystore (start A: `RecoveryRoot::
/// MadeHere`); the walk signs the caller's proof with it there, as a host would with the root its
/// recovery box releases after sign-in and the recovery PIN.
#[test]
fn item_2_the_owner_is_brought_back_in_after_a_lost_device() {
    let f = Folders::new();
    let mut gate = start_a(&f);
    let me = owner(&gate);
    let first = first_person(&gate);
    let vault = gate.folded.vault.vault();
    let root = gate.folded.people.recovery_root_of(&first).expect("start A has a recovery root");
    // The device that will be lost: the Owner enrols its key (card T10: held for his one confirm).
    let lost_device = Device::new();
    let lost = lost_device.keys.public(&lost_device.key).expect("the device's key");
    let possession = lost_device.keys.sign(&lost_device.key, PURPOSE_KEY_POSSESSION, &possession_message(vault, first, lost, KeyClass::Device)).expect("the device's key signs its possession");
    let enrol = EnrolKeyArgs { person: first, key: lost, class: KeyClass::Device, possession: Some(possession) };
    let (enrolment, _) = held(call(&mut gate, me, "enrol the device", "people.enrol_key", &enrol, vault_place(), at(1_310)));
    confirm_own(&mut gate, me, "confirm the device", &enrolment, at(1_311));
    assert_eq!(gate.folded.people.person_of_key(&lost), Some(first), "the device's key speaks for the Owner until it is lost");
    // The new device makes its key and proves it holds it.
    let device = Device::new();
    let new_key = device.keys.public(&device.key).expect("the new key");
    let possession = device.keys.sign(&device.key, PURPOSE_KEY_POSSESSION, &possession_message(vault, first, new_key, KeyClass::Device)).expect("the new key signs its possession");
    // The call is the recovery root's (the lost device's key is not used).
    let by_root = Caller::Key(KeyHandle(root.id()));
    let way = WayBackArgs { person: first, new_key, class: KeyClass::Device, possession, remove: vec![lost] };
    // The opening of a hold takes no ask and no confirm: the box's key proves no Owner, the wait in
    // force is the guard, and any owner key cancels (card T24).
    let started: WayBackStarted = done_as(call(&mut gate, by_root, "way back", "people.start_way_back", &way, vault_place(), at(2_000)));
    // The start's commit opens the hold and arms its landing at the hold's own end.
    let landing = core_schedule::DueKey::new(crate::tables::jobs::WAY_BACK_LANDING, None);
    let armed = core_schedule::due(&gate.store.snapshot(), core_rows::scope::Moment(u64::MAX), &core_schedule::ThisCopy { id: gate.copy.storage, joined: gate.copy.joined })
        .into_iter()
        .find(|d| d.key.job == landing.job)
        .expect("the landing is armed in the start's commit");
    let hold = gate.folded.people.hold(&core_vault::ActId(armed.key.subject.expect("the landing names its hold"))).expect("the hold counts");
    assert_eq!((hold.settles, hold.ends_at), (gate.machine, armed.due_at), "the hold names this machine, the vault's root machine, and ends when its landing is due");
    let due = armed.due_at;
    assert_eq!(started.due, due, "the start's answer names the hold's end");
    assert_eq!(gate.folded.people.person_of_key(&new_key), None, "nothing lands before the wait ends");
    // After the wait, the tick lands it.
    let report = gate.tick(at(due.0 + 1), crate::tick::TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(gate.folded.people.person_of_key(&new_key), Some(first), "the new device's key speaks for the Owner");
    assert_eq!(gate.folded.people.person_of_key(&lost), None, "the lost device's key no longer does");
    let w: WhoIsIn = done_as(call_from_device(&mut gate, &device, "who, from the new device", "people.read", &(), vault_place(), at(due.0 + 10)));
    assert_eq!(w.people, vec![(first, PersonKind::Human)]);
}

/// 2.9 as the trial walked it: the Owner has ONE device, the one whose key roots the vault, and it
/// is lost. The hold opens and its landing is one commit of three acts; the third, the removal of
/// the lost key, is refused by Vault (`vault.root_stays`: the holder of the root always stays), so
/// the landing counts for nothing as a whole and the lost device's key goes on speaking for the
/// Owner. What this Owner needs is a hand-over of the root to the new device by the kit (VA-6),
/// and no door of the core gives one yet.
#[test]
#[ignore = "DESIGN card T24 with VA-6: the Owner's only key is the vault's root key, and Vault refuses its removal with `vault.root_stays` (the holder of the root always stays); a lost root device needs a hand-over of the root by the kit, which card T24 does not speak of and no door gives"]
fn item_2_the_owner_whose_only_device_holds_the_root_is_brought_back_in_after_losing_it() {
    let f = Folders::new();
    let mut gate = start_a(&f);
    let first = first_person(&gate);
    let root = gate.folded.people.recovery_root_of(&first).expect("start A has a recovery root");
    let lost = gate.keystore.public(&gate.signing_key.expect("the owner's device key")).expect("held");
    let (device, way) = way_back_to_a_new_device(&gate, vec![lost]);
    let started: WayBackStarted = done_as(call(&mut gate, Caller::Key(KeyHandle(root.id())), "way back", "people.start_way_back", &way, vault_place(), at(2_000)));
    let report = gate.tick(at(started.due.0 + 1), crate::tick::TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(gate.folded.people.person_of_key(&way.new_key), Some(first), "the new device's key speaks for the Owner");
    assert_eq!(gate.folded.people.person_of_key(&lost), None, "the lost device's key no longer does");
    let w: WhoIsIn = done_as(call_from_device(&mut gate, &device, "who, from the new device", "people.read", &(), vault_place(), at(started.due.0 + 10)));
    assert_eq!(w.people, vec![(first, PersonKind::Human)]);
}

/// Card T24, the door of the start on a machine that is not at the vault's root: the hold names the
/// machine at the root as its settler, not the machine the call is made on, so People's fold
/// counts it (a hold that names any other machine counts for nothing, `people.hold_names_no_settler`).
#[test]
fn t24_a_way_back_started_on_another_machine_names_the_machine_at_the_vaults_root() {
    let f = Folders::new();
    let mut gate = start_a(&f);
    let first = first_person(&gate);
    let root = gate.folded.people.recovery_root_of(&first).expect("start A has a recovery root");
    let at_the_root = gate.machine;
    let (_, way) = way_back_to_a_new_device(&gate, Vec::new());
    gate.machine = id("a machine that is not at the root");
    let started: WayBackStarted = done_as(call(&mut gate, Caller::Key(KeyHandle(root.id())), "way back", "people.start_way_back", &way, vault_place(), at(2_000)));
    let armed = core_schedule::due(&gate.store.snapshot(), started.due, &core_schedule::ThisCopy { id: gate.copy.storage, joined: gate.copy.joined })
        .into_iter()
        .find(|d| d.key.job == crate::tables::jobs::WAY_BACK_LANDING)
        .expect("the landing is armed in the start's commit");
    let hold = gate.folded.people.hold(&core_vault::ActId(armed.key.subject.expect("the landing names its hold"))).expect("the hold counts");
    assert_eq!(hold.settles, at_the_root);
}

/// A new device with its key, and the arguments of a way back in that brings that key in.
fn way_back_to_a_new_device(gate: &Gate, remove: Vec<core_secret::PublicKey>) -> (Device, WayBackArgs) {
    let first = first_person(gate);
    let device = Device::new();
    let new_key = device.keys.public(&device.key).expect("the new key");
    let statement = possession_message(gate.folded.vault.vault(), first, new_key, KeyClass::Device);
    let possession = device.keys.sign(&device.key, PURPOSE_KEY_POSSESSION, &statement).expect("the new key signs its possession");
    (device, WayBackArgs { person: first, new_key, class: KeyClass::Device, possession, remove })
}
