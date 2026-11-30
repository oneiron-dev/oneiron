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
use core_rows::scope::Moment;
use core_rows::store::{RowKey, View};
use core_setting::{ActProofs, Actor, Doubt, KeyTable, SettingAct, SettingActPayload, SettingPart, SettingPlace, SlotWrite};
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

/// The guard before a loss that cannot be undone, and the Setting that lets it through: the
/// machine that keeps everything is not removed while no other machine that is in does, unless
/// the vault's risky Setting says so.
#[test]
fn the_last_machine_that_keeps_everything_is_removed_only_with_its_risky_setting_on() {
    let mut w = World::start_a();
    let yours = Some(LinkAnswer { owner: w.owner, class: MachineClass::Yours });
    let (laptop, _, signed) = w.pair(1, Reach::Vault, yours, None);
    w.fold_grant(&signed[1]).unwrap();
    let mut setting = SettingPart::default();
    let guard = |w: &World, setting: &SettingPart, m: &MachineId| removal_leaves_a_full_copy(&w.part, &w.grants, setting, m, Moment(1));
    // With no pick, the machine that made the vault is the one that keeps everything.
    assert_eq!(w.part.first_machine(), Some(w.home));
    assert_eq!(word(guard(&w, &setting, &w.home)), words::LAST_FULL_COPY);
    let pick = w.sign_next(&w.owner_key.clone(), ActDraft::of(KIND_HOME_PICKED, &HomePick { machine: w.home }));
    w.fold(&pick, PLAIN).unwrap();
    // A machine that does not keep everything is removed freely; the picked home is not.
    guard(&w, &setting, &laptop).unwrap();
    assert_eq!(word(guard(&w, &setting, &w.home)), words::LAST_FULL_COPY);

    // The way through that loses nothing: another machine that is in keeps everything.
    let mut with_second = w.part.clone();
    let mut record = w.part.record(&laptop).unwrap().clone();
    record.residence = ResidenceLevel::FullCopy.residence();
    with_second.admit(record);
    removal_leaves_a_full_copy(&with_second, &w.grants, &setting, &w.home, Moment(1)).unwrap();

    // The way through that may lose: the Owner switches the vault's risky Setting on.
    assert!(!allows_removing_last_full_copy(&setting));
    let keys = KeyTable::build(setting_keys().into_iter().map(|k| (core_base::register::Name::new("machine"), k))).unwrap();
    let write = SlotWrite::set(KEY_REMOVE_LAST_FULL_COPY, SettingPlace::Vault, &Value::Bool(true), Vec::new());
    let on = w.sign_next(&w.owner_key.clone(), ActDraft { kind: core_setting::ACT_SET, payload: SettingActPayload { writes: vec![write] }.encode() });
    let by_owner = ActProofs { decider: Some(Actor::Person(w.owner.0)), power_live: true, doubt: Doubt::None, kin: Default::default() };
    core_setting::fold_act(&mut setting, &SettingAct { id: on.id().0, kind: &on.body.kind, payload: &on.body.payload }, &by_owner, &keys).unwrap();
    assert!(allows_removing_last_full_copy(&setting));
    guard(&w, &setting, &w.home).unwrap();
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
    let mut reply = answer_pin(&w.ks, &key, &link.offer()).unwrap();
    assert_eq!(reply.device, DeviceClass::Computer);
    reply.device = DeviceClass::Phone;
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
