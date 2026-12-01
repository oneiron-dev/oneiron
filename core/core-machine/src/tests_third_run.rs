//! Tests of the core wave's third run: the device class a joining host declares is inside its proof
//! of possession, and the kinds that end a machine's standing named one by one.

use crate::acts::*;
use crate::pairing::*;
use crate::settings::{allows_removing_last_full_copy, setting_keys};
use crate::tests::{PLAIN, World, word};
use crate::*;
use core_grant::Reach;
use core_people::{ActDraft, PersonKind};
use core_rows::act::FoldRule;
use core_setting::{ActProofs, Actor, Doubt, KeyTable, SettingActPayload, SettingFold, SettingHanded, SettingPart, SettingPlace, SlotId, SlotWrite};
use core_decls::setting::Value;
use core_vault::SignedAct;
use std::collections::BTreeSet;

/// The door of the pairing proof: the device class the joining host declares is signed with its
/// key over the link, so neither the redeem nor the fold of the Owner's `machine.paired` accepts a
/// class changed after the joining machine signed.
/// Old-fix property MA3 (brief 12): the device class the host declares is what the profile records.
#[test]
fn the_device_class_a_joining_host_declares_is_inside_its_proof_of_possession() {
    let mut w = World::start_a();
    let link = w.show(1, Reach::Vault, None, None);
    let key = w.ks.generate();
    let mut reply = answer_pin_as(&w.ks, &key, &link.offer(), DeviceClass::Phone).unwrap();
    reply.device = DeviceClass::Computer;
    assert_eq!(word(redeem(&w.store.snapshot(), w.home, &reply)), words::BAD_POSSESSION);
    reply.device = DeviceClass::Phone;
    let redeemed = redeem(&w.store.snapshot(), w.home, &reply).unwrap();
    let mut paired: Paired = postcard::from_bytes(&redeemed.acts[0].payload).unwrap();
    assert_eq!(paired.device, DeviceClass::Phone);
    paired.device = DeviceClass::Computer;
    let forged = w.sign_next(&w.owner_key.clone(), ActDraft::of(KIND_PAIRED, &paired));
    assert_eq!(word(w.fold(&forged, PLAIN)), words::BAD_POSSESSION);
    let honest = w.sign_next(&w.owner_key.clone(), redeemed.acts[0].clone());
    w.fold(&honest, PLAIN).unwrap();
}

/// Card T2's Register field, named one by one and not through the list under test: a removal and a
/// job's end end a machine's standing; a pairing and a profile end nothing.
#[test]
fn a_removal_and_a_jobs_end_end_a_machines_standing_and_a_pairing_does_not() {
    assert_eq!(MachineFold.ends(&KIND_REMOVED), Some(STANDING_MACHINE));
    assert_eq!(MachineFold.ends(&KIND_JOB_ENDED), Some(STANDING_MACHINE));
    assert_eq!(MachineFold.ends(&KIND_PAIRED), None);
    assert_eq!(MachineFold.ends(&KIND_PROFILE), None);
}

/// The door of the home pick: the act that moves the home follows the risky mark of
/// `machine.home_pick`. A member's pick counts only when Setting's verdict for that key is handed in
/// (a Grant of the Owner's that names it, or the mark moved to normal); an Owner's always does.
#[test]
fn the_home_pick_is_an_owners_or_a_persons_whom_the_risky_setting_lets_change_it() {
    let mut w = World::start_a();
    let yours = Some(LinkAnswer { owner: w.owner, class: MachineClass::Yours });
    let (laptop, _, signed) = w.pair(1, Reach::Vault, yours, None);
    w.fold_grant(&signed[1]).unwrap();
    let (_, member_key) = w.member(b"member", PersonKind::Human);
    let pick = w.sign_next(&member_key, ActDraft::of(KIND_HOME_PICKED, &HomePick { machine: laptop }));
    assert_eq!(word(w.fold(&pick, PLAIN)), words::NOT_AN_OWNER);
    let ancestry = w.ancestry_with(&pick);
    let allowed = Handed { home_pick_allowed: true, ..Handed::new(w.rooting, &w.people, &w.grants, &ancestry) };
    fold_act(&mut w.part, &pick, &allowed).unwrap();
    assert_eq!(w.part.home(), Some(laptop));
}

/// The door of the switch for the last full copy through Setting's one fold rule, which reads the
/// risky mark: a member who holds the power to set does not turn `machine.remove_last_full_copy`
/// on (a risky key's act by anyone else is a proposal); the Owner does.
#[test]
fn an_ordinary_setter_does_not_turn_on_the_switch_for_the_last_full_copy_and_the_owner_does() {
    let mut w = World::start_a();
    let (member, member_key) = w.member(b"member", PersonKind::Human);
    let keys = KeyTable::build(setting_keys().into_iter().map(|k| (core_base::register::Name::new("machine"), k))).unwrap();
    let slot = SlotId { key: KEY_REMOVE_LAST_FULL_COPY, place: SettingPlace::Vault };
    let draft = |setting: &SettingPart| {
        let write = SlotWrite::set(KEY_REMOVE_LAST_FULL_COPY, SettingPlace::Vault, &Value::Bool(true), setting.heads(&slot));
        ActDraft { kind: core_setting::ACT_SET, payload: SettingActPayload { writes: vec![write] }.encode() }
    };
    let ancestors = BTreeSet::new();
    let fold = |setting: &mut SettingPart, act: &SignedAct, person: PersonId, owner: bool| {
        let proofs = ActProofs { decider: Some(Actor::Person(person.0)), power_live: true, doubt: Doubt::None, kin: Default::default() };
        let h = SettingHanded { keys: &keys, proofs: &proofs, signer_is_owner: owner, owner_grants: &[], ancestors: &ancestors, rows: &Default::default(), rootings_batch: false };
        SettingFold.fold_act(setting, &act.parts().unwrap(), &h)
    };
    let mut setting = SettingPart::default();
    let by_member = w.sign_next(&member_key, draft(&setting));
    let _ = fold(&mut setting, &by_member, member, false);
    assert!(!allows_removing_last_full_copy(&setting), "a member's set of a risky key does not count in full");
    let by_owner = w.sign_next(&w.owner_key.clone(), draft(&setting));
    fold(&mut setting, &by_owner, w.owner, true).unwrap();
    assert!(allows_removing_last_full_copy(&setting));
}
