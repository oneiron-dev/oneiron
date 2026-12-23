//! Tests of the core wave's second run: the seam's form of the fold and its ends per kind (card
//! T2), a machine's word on the confirmation path (card T23, PE-13), the marks of the three
//! Settings, the guard before the removal of the last full copy, and the rows' readers.

use crate::acts::*;
use crate::pairing::*;
use crate::removal::removal_leaves_a_full_copy;
use crate::rows::*;
use crate::settings::*;
use crate::tests::{PLAIN, World, apply, place, word};
use crate::*;
use core_decls::setting::{SetBy, Value};
use core_grant::Reach;
use core_people::ActDraft;
use core_rows::act::FoldRule;
use core_rows::store::{RowKey, View};
use core_setting::{ActProofs, Actor, Doubt, KeyTable, SettingActPayload, SettingFold, SettingHanded, SettingPart, SettingPlace, SlotWrite};
use core_vault::Ancestry;

/// Card T2's Register field: per kind, the standing it ends. And card T1: the seam's form of the
/// fold, from an act's plain parts with the signer's key handed in, gives the part the signed acts give.
#[test]
fn the_seams_fold_rule_gives_the_same_part_and_names_the_kinds_that_end_a_machines_standing() {
    let mut w = World::start_a();
    let (laptop, laptop_key, _) = w.pair(1, Reach::Vault, None, None);
    let said = w.sign_next(&laptop_key, World::profile(laptop, w.owner, MachineClass::Work, 1));
    w.fold(&said, PLAIN).unwrap();
    let end = w.sign_next(&w.owner_key.clone(), ActDraft::of(KIND_REMOVED, &Removal { machine: laptop, reason: RemovalReason::ByOwner }));
    w.fold(&end, PLAIN).unwrap();

    assert_eq!(MachineFold.kinds(), ACT_KINDS);
    for kind in ACT_KINDS {
        assert_eq!(MachineFold.ends(kind), END_KINDS.contains(kind).then_some(STANDING_MACHINE), "{kind}");
    }
    assert_eq!(MachineFold.ends(&core_base::register::Name::new("grant.act.give")), None, "a kind that is not Machine's");
    assert_eq!(ends(&end), Some(laptop), "which machine is read from the act");

    let all = Ancestry::of(w.acts.iter());
    let mut by_parts = MachinePart::default();
    for act in w.acts.iter().filter(|a| ACT_KINDS.contains(&a.body.kind)) {
        let parts = act.parts().expect("a signed act of the log verifies");
        let handed = Handed { signer_key: Some(act.body.signer), ..Handed::new(w.rooting, &w.people, &w.grants, &all) };
        // The parts carry the signer by its key's id: with no key, or another key, the act counts for nothing.
        let before = by_parts.clone();
        let no_key = Handed { signer_key: None, ..handed };
        assert_eq!(word(MachineFold.fold_act(&mut by_parts, &parts, &no_key)), words::SIGNER_NOT_ALLOWED);
        let other = if act.body.signer == w.public(&w.home_key) { w.public(&laptop_key) } else { w.public(&w.home_key) };
        let other_key = Handed { signer_key: Some(other), ..handed };
        assert_eq!(word(MachineFold.fold_act(&mut by_parts, &parts, &other_key)), words::SIGNER_NOT_ALLOWED);
        assert_eq!(by_parts, before);
        MachineFold.fold_act(&mut by_parts, &parts, &handed).unwrap();
    }
    assert_eq!(by_parts, w.part, "one rule behind both doors");
}

/// The guard before a loss that cannot be undone, and the Setting that lets it through: the home
/// is not removed while no other machine that is in is PROVED full by Replica at the same parents,
/// unless the vault's risky Setting says so. A residence level is not fullness: a second machine
/// whose record says full copy, with no proof handed in, does not count.
#[test]
fn the_last_machine_that_keeps_everything_is_removed_only_with_its_risky_setting_on() {
    let mut w = World::start_a();
    let yours = Some(LinkAnswer { owner: w.owner, class: MachineClass::Yours });
    let (laptop, _, signed) = w.pair(1, Reach::Vault, yours, None);
    w.fold_grant(&signed[1]).unwrap();
    let heads = vec![w.head.unwrap()];
    let none = ProvedFullCopies::default();
    let guard = |w: &World, copies: &ProvedFullCopies, allowed: bool, m: &MachineId| removal_leaves_a_full_copy(&w.part, copies, &heads, allowed, m);
    // With no pick, the machine that made the vault is the home, and nothing is handed in.
    assert_eq!(w.part.effective_home(), Some(w.home));
    assert_eq!(word(guard(&w, &none, false, &w.home)), words::LAST_FULL_COPY);
    // A machine that is not the home and not proved full is removed freely.
    guard(&w, &none, false, &laptop).unwrap();

    // A level is not fullness: the laptop's record says full copy, and nothing is proved.
    let mut record = w.part.record(&laptop).unwrap().clone();
    record.residence = ResidenceLevel::FullCopy.residence();
    w.part.admit(record);
    assert_eq!(word(guard(&w, &none, false, &w.home)), words::LAST_FULL_COPY);
    // Replica's proof judged at other parents counts for nothing; at these parents it lets the removal through.
    let elsewhere = ProvedFullCopies { at: [signed[0].id()].into(), machines: [laptop].into() };
    assert_eq!(word(guard(&w, &elsewhere, false, &w.home)), words::LAST_FULL_COPY);
    let proved = ProvedFullCopies { at: heads.iter().copied().collect(), machines: [laptop].into() };
    guard(&w, &proved, false, &w.home).unwrap();

    // The way through that may lose: the Owner switches the vault's risky Setting on.
    let mut setting = SettingPart::default();
    assert!(!allows_removing_last_full_copy(&setting));
    let keys = KeyTable::build(setting_keys().into_iter().map(|k| (core_base::register::Name::new("machine"), k))).unwrap();
    let write = SlotWrite::set(KEY_REMOVE_LAST_FULL_COPY, SettingPlace::Vault, &Value::Bool(true), Vec::new());
    let on = w.sign_next(&w.owner_key.clone(), ActDraft { kind: core_setting::ACT_SET, payload: SettingActPayload { writes: vec![write] }.encode() });
    let by_owner = ActProofs { decider: Some(Actor::Person(w.owner.0)), power_live: true, doubt: Doubt::None, kin: Default::default() };
    let handed = SettingHanded { keys: &keys, proofs: &by_owner, signer_is_owner: true, owner_grants: &[], ancestors: &Default::default(), rows: &Default::default(), rootings_batch: false };
    SettingFold.fold_act(&mut setting, &on.parts().unwrap(), &handed).unwrap();
    assert!(allows_removing_last_full_copy(&setting));
    guard(&w, &none, allows_removing_last_full_copy(&setting), &w.home).unwrap();
}

// Guards MA-1: a machine's own key and our host's key must never pick the home.
#[test]
fn a_machine_key_and_our_hosts_key_never_pick_the_home() {
    let mut ks = core_secret::Keystore::in_memory();
    let owner_key = ks.generate();
    let host = ks.generate();
    let host_pub = ks.public(&host).unwrap();
    let mut w = World::with(ks, owner_key, core_people::Rooting::Hosted { host: host_pub }, MachineClass::Hosted);
    let hosted = first_machine_draft(&w.ks, &w.home_key, w.vault, w.owner, MachineClass::Hosted).unwrap();
    let a = w.sign_next(&host, hosted);
    w.fold(&a, PLAIN).unwrap();
    let owner_key = w.owner_key.clone();
    let pick = |machine| ActDraft::of(KIND_HOME_PICKED, &HomePick { machine });
    let yours = Some(LinkAnswer { owner: w.owner, class: MachineClass::Yours });
    let (laptop, laptop_key, signed) = w.pair(1, Reach::Vault, yours, None);
    w.fold_grant(&signed[1]).unwrap();
    let by_machine = w.sign_next(&laptop_key, pick(laptop));
    assert_eq!(word(w.fold(&by_machine, PLAIN)), words::NOT_AN_OWNER, "a machine's own key picks no home");
    let by_host = w.sign_next(&host, pick(laptop));
    assert_eq!(word(w.fold(&by_host, PLAIN)), words::NOT_AN_OWNER, "our host's key picks no home");
    let by_owner = w.sign_next(&owner_key, pick(laptop));
    w.fold(&by_owner, PLAIN).unwrap();
    assert_eq!(w.part.home(), Some(laptop), "the Owner's pick stands");
}
