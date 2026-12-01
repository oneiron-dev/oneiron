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

/// Card T23, PE-13: a machine's word is never possession, on the confirmation path too. The key of
/// the machine a carried answer is about does not confirm it, even where People says that key's
/// sign-in proves the Owner; the Owner's word from another key does.
#[test]
fn a_machine_whose_sign_in_proves_the_owner_cannot_confirm_what_it_said_of_itself() {
    let mut w = World::start_a();
    let (laptop, laptop_key, _) = w.pair(1, Reach::Vault, None, None);
    let said = w.sign_next(&laptop_key, World::profile(laptop, w.owner, MachineClass::Yours, 1));
    let own_confirm = w.sign(&laptop_key, ActDraft::of(KIND_ANSWER_CONFIRMED, &AnswerRef { machine: laptop, answer: said.id() }), vec![said.id()], 30);
    let owner_confirm = w.sign(&w.owner_key.clone(), ActDraft::of(KIND_ANSWER_CONFIRMED, &AnswerRef { machine: laptop, answer: said.id() }), vec![said.id()], 30);
    let all = Ancestry::of(w.acts.iter().chain([&said, &own_confirm, &owner_confirm]));
    let proves_owner = Handed { signer_proves: SignerProves::Person(w.owner), ..Handed::new(w.rooting, &w.people, &w.grants, &all) };
    let mut part = w.part.clone();
    fold_act(&mut part, &said, &proves_owner).unwrap();
    assert_eq!(part.state(&laptop), MachineState::Held);
    assert_eq!(word(fold_act(&mut part, &own_confirm, &proves_owner)), words::CARRIED_OVER_ANSWER);
    assert_eq!((part.state(&laptop), part.class_in_force(&laptop)), (MachineState::Held, None));
    fold_act(&mut part, &owner_confirm, &proves_owner).unwrap();
    assert_eq!((part.state(&laptop), part.class_in_force(&laptop)), (MachineState::Answered, Some(MachineClass::Yours)));
}

/// The marks: handing the home over and removing a machine can each end with data that has no
/// other copy, so those two keys start risky; the level is normal.
#[test]
fn the_home_pick_and_the_removal_of_the_last_full_copy_start_risky_and_the_level_normal() {
    let mark = |key: &core_base::register::Name| setting_keys().into_iter().find(|k| k.name == *key).map(|k| k.set_by);
    assert_eq!(mark(&KEY_HOME_PICK), Some(SetBy::Risky));
    assert_eq!(mark(&KEY_REMOVE_LAST_FULL_COPY), Some(SetBy::Risky));
    assert_eq!(mark(&KEY_RESIDENCE), Some(SetBy::Normal));
    assert_eq!(setting_keys().len(), 3);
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

/// The same guard holds for a signed removal that arrives: an Owner's removal of the home folds only
/// with Replica's proof of another full copy at the act's parents, or with the risky Setting on, as
/// handed in; with nothing handed it is refused and the part is unchanged.
#[test]
fn a_signed_removal_of_the_last_full_copy_that_arrives_is_refused_without_replicas_proof() {
    let mut w = World::start_a();
    let yours = Some(LinkAnswer { owner: w.owner, class: MachineClass::Yours });
    let (laptop, _, signed) = w.pair(1, Reach::Vault, yours, None);
    w.fold_grant(&signed[1]).unwrap();
    let end = w.sign_next(&w.owner_key.clone(), ActDraft::of(KIND_REMOVED, &Removal { machine: w.home, reason: RemovalReason::ByOwner }));
    let ancestry = w.ancestry_with(&end);
    let before = w.part.clone();
    assert_eq!(word(w.fold(&end, PLAIN)), words::LAST_FULL_COPY);
    assert_eq!(w.part, before);
    let proved = ProvedFullCopies { at: end.body.parents.iter().copied().collect(), machines: [laptop].into() };
    let handed = Handed { full_copies: Some(&proved), ..Handed::new(w.rooting, &w.people, &w.grants, &ancestry) };
    let mut with_proof = w.part.clone();
    fold_act(&mut with_proof, &end, &handed).unwrap();
    assert_eq!(with_proof.state(&w.home), MachineState::Removed);
    let switched_on = Handed { last_copy_allowed: true, ..Handed::new(w.rooting, &w.people, &w.grants, &ancestry) };
    fold_act(&mut w.part, &end, &switched_on).unwrap();
    assert_eq!(w.part.state(&w.home), MachineState::Removed);
}

/// The rows' readers check the kind they read: a row of another kind is an error, whatever its body.
#[test]
fn a_row_of_another_kind_is_not_read_as_a_machines_or_a_links() {
    let mut w = World::start_a();
    let link = w.show(7, Reach::Vault, None, None);
    apply(&mut w.wh, rewrite_rows(&w.store.snapshot(), &w.part, &place())).unwrap();
    let view = w.store.snapshot();
    let mut machine_row = view.get(&RowKey::by_id(TABLE_MACHINE, w.home.0)).unwrap();
    let mut link_row = view.get(&RowKey::by_id(TABLE_LINK, link.id.0)).unwrap();
    assert!(MachineRow::from_row(&machine_row).is_ok() && PairingLink::from_row(&link_row).is_ok());
    // The same bodies under the other kind's name.
    std::mem::swap(&mut machine_row.kind, &mut link_row.kind);
    assert!(MachineRow::from_row(&machine_row).is_err() && PairingLink::from_row(&link_row).is_err());
}

/// Property MA3 of the old engine's fixes: the profile records the device class its host declared,
/// a computer when none is given, and a label other than computer or phone is refused.
#[test]
fn ma3_the_profile_records_the_device_class_a_computer_unless_the_host_says_phone_and_no_other_label_reads() {
    assert_eq!(DeviceClass::of_label(None).ok(), Some(DeviceClass::Computer));
    assert_eq!(DeviceClass::of_label(Some("computer")).ok(), Some(DeviceClass::Computer));
    assert_eq!(DeviceClass::of_label(Some("phone")).ok(), Some(DeviceClass::Phone));
    assert_eq!(word(DeviceClass::of_label(Some("tablet"))), words::DEVICE_CLASS_UNKNOWN);

    let mut w = World::start_a();
    assert_eq!(w.part.device_class(&w.home), Some(DeviceClass::Computer), "omitted: a computer");
    let link = w.show(1, Reach::Vault, None, None);
    let key = w.ks.generate();
    assert_eq!(answer_pin(&w.ks, &key, &link.offer()).unwrap().device, DeviceClass::Computer);
    // The host says phone inside its signed answer (the class is in the proof of possession).
    let reply = answer_pin_as(&w.ks, &key, &link.offer(), DeviceClass::Phone).unwrap();
    let redeemed = redeem(&w.store.snapshot(), w.home, &reply).unwrap();
    let owner_key = w.owner_key.clone();
    let paired = w.sign_next(&owner_key, redeemed.acts[0].clone());
    w.fold(&paired, PLAIN).unwrap();
    assert_eq!(w.part.device_class(&redeemed.machine), Some(DeviceClass::Phone));
    assert_eq!(machine_row(&w.part, &redeemed.machine).map(|r| r.device), Some(DeviceClass::Phone), "the row shows it");
    // The row is in the stored form with the class, and a computer's row reads back as a computer.
    apply(&mut w.wh, rewrite_rows(&w.store.snapshot(), &w.part, &place())).unwrap();
    assert_eq!(read_machine_row(&w.store.snapshot(), &redeemed.machine).map(|r| r.device), Some(DeviceClass::Phone));
    assert_eq!(read_machine_row(&w.store.snapshot(), &w.home).map(|r| r.device), Some(DeviceClass::Computer));
    // A signed payload whose device class is neither of the two does not read: the act counts for nothing.
    let mut payload = redeemed.acts[0].payload.clone();
    *payload.last_mut().unwrap() = 2;
    let other_label = w.sign_next(&owner_key, ActDraft { kind: KIND_PAIRED, payload });
    assert_eq!(word(w.fold(&other_label, PLAIN)), words::PAYLOAD_UNREADABLE);
    assert_eq!(w.part.device_class(&MachineId::of(&[b"nobody"])), None);
}

/// The old engine's election properties (MA8, and the fix "the host root acts as nobody" of the
/// old home pick): the home is picked by an Owner only, among machines that are in and answered
/// for; a machine that is held, in conflict or removed is not picked, and our host's key picks none.
#[test]
fn ma8_the_home_is_picked_by_an_owner_among_machines_in_and_answered_and_our_hosts_key_picks_none() {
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
    let (laptop, _, signed) = w.pair(1, Reach::Vault, yours, None);
    w.fold_grant(&signed[1]).unwrap();
    // Our host's key roots this vault and still picks no home.
    let by_host = w.sign_next(&host, pick(laptop));
    assert_eq!(word(w.fold(&by_host, PLAIN)), words::NOT_AN_OWNER);
    // Held: paired with no answer, then only the machine's own word.
    let (held, held_key, signed) = w.pair(2, Reach::Vault, None, None);
    w.fold_grant(&signed[1]).unwrap();
    let own_word = w.sign_next(&held_key, World::profile(held, w.owner, MachineClass::Yours, 1));
    w.fold(&own_word, PLAIN).unwrap();
    assert_eq!(w.part.state(&held), MachineState::Held);
    let p = w.sign_next(&owner_key, pick(held));
    assert_eq!(word(w.fold(&p, PLAIN)), words::NO_CLASS);
    // In conflict: two answers of the Owner's made apart that say otherwise.
    let (torn, _, signed) = w.pair(3, Reach::Vault, None, None);
    w.fold_grant(&signed[1]).unwrap();
    let base = w.head.unwrap();
    let one = w.sign(&owner_key, World::profile(torn, w.owner, MachineClass::Yours, 1), vec![base], 40);
    let other = w.sign(&owner_key, World::profile(torn, w.owner, MachineClass::Work, 1), vec![base], 40);
    w.fold(&one, PLAIN).unwrap();
    w.fold(&other, PLAIN).unwrap();
    assert_eq!(w.part.state(&torn), MachineState::Conflict);
    let p = w.sign_next(&owner_key, pick(torn));
    assert_eq!(word(w.fold(&p, PLAIN)), words::NO_CLASS);
    // The Owner's pick of a machine that is in and answered for stands; once it is removed there is no home.
    let p = w.sign_next(&owner_key, pick(laptop));
    w.fold(&p, PLAIN).unwrap();
    assert_eq!(w.part.home(), Some(laptop));
    let end = w.sign_next(&owner_key, ActDraft::of(KIND_REMOVED, &Removal { machine: laptop, reason: RemovalReason::ByOwner }));
    w.fold_with_full_copy(&end, w.home).unwrap();
    assert_eq!(w.part.home(), None, "a removed machine is no home");
    let p = w.sign_next(&owner_key, pick(laptop));
    assert_eq!(word(w.fold(&p, PLAIN)), words::REMOVED);
}
