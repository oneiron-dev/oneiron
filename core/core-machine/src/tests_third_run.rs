//! Tests of the core wave's third run: the device class a joining host declares is inside its proof
//! of possession, and the kinds that end a machine's standing named one by one.

use crate::acts::*;
use crate::pairing::*;
use crate::tests::{PLAIN, World, word};
use crate::*;
use core_grant::Reach;
use core_people::{ActDraft, PersonKind};
use core_rows::act::FoldRule;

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
