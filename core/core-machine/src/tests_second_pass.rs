//! Tests of the second pass (NOTES.md, "Second pass"): the residence levels as data and the
//! record's level from Setting's part (item 1), a machine's level as the owner's choice (item 2,
//! machine-14), the owner's answer given later (item 3), a removal and a machine that gives itself
//! up (item 4), the one machine of a vault with no root (item 5), a temporary machine that ends with
//! its job (item 6), and what a pairing costs in signed acts (item 7).

use crate::acts::*;
use crate::pairing::*;
use crate::removal::take_backs;
use crate::rows::*;
use crate::settings::*;
use crate::tests::{PLAIN, World, apply, word};
use crate::*;
use core_base::fingerprint::{Id, Purpose};
use core_grant::fold::act_kinds as grant_kinds;
use core_decls::grant::Holder;
use core_grant::Reach;
use core_people::{ActDraft, PersonKind};
use core_base::register::Name;
use core_rows::scope::Moment;
use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_setting::{ActProofs, Actor, Doubt, KeyTable, ReadAt, SettingActPayload, SettingFold, SettingHanded, SettingPart, SlotStanding, SlotWrite, value_in_force};
use core_vault::{Ancestry, SignedAct};

fn keys() -> KeyTable {
    KeyTable::build(setting_keys().into_iter().map(|k| (Name::new("machine"), k))).unwrap()
}

fn proofs(decider: Actor, power_live: bool) -> ActProofs {
    ActProofs { decider: Some(decider), power_live, doubt: Doubt::None, kin: Default::default() }
}

/// Folds a signed Setting act as the Gate does, then has the record follow it.
fn fold_setting(w: &mut World, setting: &mut SettingPart, act: &SignedAct, p: &ActProofs) -> Vec<MachineId> {
    // The level is a normal key: it counts by the act's proofs, whoever signed.
    let handed = SettingHanded { keys: &keys(), proofs: p, signer_is_owner: false, owner_grants: &[], ancestors: &Default::default(), rows: &Default::default(), rootings_batch: false };
    core_rows::act::FoldRule::fold_act(&SettingFold, setting, &act.parts().unwrap(), &handed).unwrap();
    w.acts.push(act.clone());
    w.head = Some(act.id());
    w.part.follow_setting(setting)
}

fn owner_of(w: &World) -> ActProofs {
    proofs(Actor::Person(w.owner.0), true)
}

fn set_draft(machine: MachineId, value: &Value, seen: Vec<Id>) -> ActDraft {
    let write = SlotWrite::set(KEY_RESIDENCE, core_setting::SettingPlace::Machine(machine.0), value, seen);
    ActDraft { kind: core_setting::ACT_SET, payload: SettingActPayload { writes: vec![write] }.encode() }
}

fn job() -> TemporaryUse {
    TemporaryUse { job: Id::of(Purpose::new("test.machine"), &[b"job"]), cutoff: Moment(1_000) }
}

fn closed_try() -> Id {
    Id::of(Purpose::new("test.machine"), &[b"try"])
}

// --- Item 1 ------------------------------------------------------------------------------------

#[test]
fn the_six_residence_levels_are_the_pages_in_its_order_and_only_a_full_copy_may_become_home() {
    let names: Vec<&str> = RESIDENCE_LEVELS.iter().map(|r| r.name).collect();
    assert_eq!(names, ["thin", "shallow (the default)", "follow worlds", "recent N months", "predicted", "full copy"]);
    for (i, row) in RESIDENCE_LEVELS.iter().enumerate() {
        assert_eq!(row.number as usize, i + 1, "the page's order");
        assert_eq!(row.level as u8, row.number);
        assert_eq!(row.level.row(), row);
        assert_eq!(ResidenceLevel::of(Residence(row.number)).unwrap(), row.level);
        assert_eq!(row.may_become_home, row.level == ResidenceLevel::FullCopy, "only a full copy can become home");
        assert!(!row.holds.is_empty());
    }
    assert_eq!(ResidenceLevel::DEFAULT.row().name, "shallow (the default)");
    assert_eq!(ResidenceLevel::Predicted.residence(), Residence(5), "5 predicts");
    assert_eq!(ResidenceLevel::FullCopy.residence(), Residence(6), "6 is the full copy");
}

#[test]
fn the_record_follows_the_level_the_machines_setting_says() {
    let mut w = World::start_a();
    let (laptop, laptop_key, _) = w.pair(1, Reach::Vault, None, None);
    let mut setting = SettingPart::new();
    let owner = owner_of(&w);
    assert_eq!(w.part.record(&laptop).unwrap().residence, Residence(2), "no act on its slot: shallow");
    // An Owner's signed act at the laptop's slot: the record says a full copy.
    let d = residence_draft(&w.part, &setting, &w.grants, laptop, ResidenceLevel::FullCopy, Moment(100)).unwrap();
    assert_eq!(d.kind, core_setting::ACT_SET);
    let a = w.sign_next(&w.owner_key.clone(), d);
    assert_eq!(fold_setting(&mut w, &mut setting, &a, &owner), vec![laptop]);
    assert_eq!(w.part.record(&laptop).unwrap().residence, Residence(6));
    assert_eq!(w.part.level_in_force(&laptop, &w.grants, Moment(100)), Some(ResidenceLevel::FullCopy));
    assert_eq!(w.part.record(&w.home).unwrap().residence, Residence(2), "the home machine's slot holds no act");
    assert!(w.part.follow_setting(&setting).is_empty(), "a second follow changes nothing");
    // The machine row, a view of the part, carries the level.
    apply(&mut w.wh, rewrite_rows(&w.store.snapshot(), &w.part, &crate::tests::place())).unwrap();
    assert_eq!(read_machine_row(&w.store.snapshot(), &laptop).unwrap().record.residence, Residence(6));
    // The laptop's own act on its own row is no owner's choice: on a key with no order it counts
    // for what it replaced.
    let own = set_draft(laptop, &ResidenceLevel::Thin.value(), setting.heads(&residence_slot(&laptop)));
    let a = w.sign_next(&laptop_key, own);
    assert!(fold_setting(&mut w, &mut setting, &a, &proofs(Actor::Machine(laptop.0), false)).is_empty());
    assert_eq!(w.part.record(&laptop).unwrap().residence, Residence(6));
    // A value that does not read is thin, the strictest (SG-2).
    let bad = set_draft(laptop, &Value::Text("everything".into()), setting.heads(&residence_slot(&laptop)));
    let a = w.sign_next(&w.owner_key.clone(), bad);
    fold_setting(&mut w, &mut setting, &a, &owner);
    assert_eq!(w.part.record(&laptop).unwrap().residence, Residence(1));
    // The draft is refused for a level the Grant does not admit, and for a machine that is not in.
    let (work, _, _) = w.pair(2, Reach::At(crate::tests::work_world()), None, None);
    let r = residence_draft(&w.part, &setting, &w.grants, work, ResidenceLevel::FullCopy, Moment(100));
    assert_eq!(word(r), words::GRANT_NOT_WHOLE_VAULT);
    let nobody = MachineId::of(&[b"nobody"]);
    let r = residence_draft(&w.part, &setting, &w.grants, nobody, ResidenceLevel::Shallow, Moment(100));
    assert_eq!(word(r), words::UNKNOWN_MACHINE);
}

// --- Item 2 ------------------------------------------------------------------------------------

#[test]
fn machine_14_a_machines_level_is_the_owners_choice_and_full_copy_reads_as_full_copy() {
    let mut w = World::start_a();
    let (laptop, _, _) = w.pair(1, Reach::Vault, None, None);
    let keys = keys();
    apply(&mut w.wh, core_setting::first_commit(&keys)).unwrap();
    let mut setting = SettingPart::new();
    let owner = owner_of(&w);
    let d = residence_draft(&w.part, &setting, &w.grants, laptop, ResidenceLevel::FullCopy, Moment(100)).unwrap();
    let a = w.sign_next(&w.owner_key.clone(), d);
    fold_setting(&mut w, &mut setting, &a, &owner);
    apply(&mut w.wh, core_setting::projection(&w.store.snapshot(), &setting, &keys)).unwrap();
    let at = |m: MachineId| ReadAt { machine: Some(m.0), ..ReadAt::vault() };
    // Both reads agree: the fold's (the record) and the rows' (`value_in_force`).
    let read = |t: &KeyTable, m: MachineId, w: &World| value_in_force(&w.store.snapshot(), t, &KEY_RESIDENCE, &at(m)).unwrap().value;
    assert_eq!(read(&keys, laptop, &w), ResidenceLevel::FullCopy.value(), "full copy reads as full copy");
    assert_eq!(read(&keys, w.home, &w), ResidenceLevel::Shallow.value(), "no row: the shallow default");
    assert_eq!(w.part.record(&laptop).unwrap().residence, Residence(6));
    // The same rows read under a declaration with an order meet the default: full copy would read
    // as shallow. That is why the key has no order.
    let ordered = KeyTable::build(
        [KeyDecl::new(KEY_RESIDENCE, Value::Int(2), Value::Int(1), CompareRule::SmallerIsStricter).at(&[PlaceKind::Machine])]
            .into_iter()
            .map(|k| (Name::new("machine"), k)),
    )
    .unwrap();
    assert_eq!(read(&ordered, laptop, &w), Value::Int(2));
    // The cost of no order (ARCH-0086 1.5, "only its holders move it"): two values made apart
    // conflict, and the slot gives what both descend from until a later act saw both.
    let (tablet, _, _) = w.pair(2, Reach::Vault, None, None);
    let seen = setting.heads(&residence_slot(&tablet));
    let one = w.sign_next(&w.owner_key.clone(), set_draft(tablet, &ResidenceLevel::FullCopy.value(), seen.clone()));
    let second = w.second_owner_key();
    let two = w.sign_next(&second, set_draft(tablet, &ResidenceLevel::FollowWorlds.value(), seen));
    fold_setting(&mut w, &mut setting, &one, &owner);
    fold_setting(&mut w, &mut setting, &two, &owner);
    assert_eq!(setting.read(&residence_slot(&tablet), &keys, &core_setting::SlotRead::NoRow).unwrap().1, SlotStanding::Conflict);
    assert_eq!(w.part.record(&tablet).unwrap().residence, Residence(2));
    let settle = set_draft(tablet, &ResidenceLevel::FullCopy.value(), setting.heads(&residence_slot(&tablet)));
    let a = w.sign_next(&w.owner_key.clone(), settle);
    fold_setting(&mut w, &mut setting, &a, &owner);
    assert_eq!(w.part.record(&tablet).unwrap().residence, Residence(6));
}

// --- Item 3 ------------------------------------------------------------------------------------

/// Old-fix property MA6 (brief 12): no role until the Owner answers whose machine it is.
#[test]
fn a_machine_paired_with_no_answer_is_answered_later_by_the_owner() {
    let mut w = World::start_a();
    let (laptop, _, _) = w.pair(1, Reach::Vault, None, None);
    assert_eq!(w.part.state(&laptop), MachineState::Paired);
    assert_eq!(w.part.class_in_force(&laptop), None);
    let d = answer_later(&w.part, laptop, w.owner, MachineClass::Yours).unwrap();
    // A member cannot give the owner's yes; the Owner's key can.
    let (_, member_key) = w.member(b"member", PersonKind::Human);
    let by_member = w.sign_next(&member_key, d.clone());
    assert_eq!(word(w.fold(&by_member, PLAIN)), words::SIGNER_NOT_ALLOWED);
    let by_owner = w.sign_next(&w.owner_key.clone(), d);
    w.fold(&by_owner, PLAIN).unwrap();
    assert_eq!(w.part.state(&laptop), MachineState::Answered);
    assert_eq!(w.part.class_in_force(&laptop), Some(MachineClass::Yours));
    assert_eq!(word(answer_later(&w.part, laptop, w.owner, MachineClass::Work)), words::ALREADY_ANSWERED);
    assert_eq!(word(answer_later(&w.part, MachineId::of(&[b"nobody"]), w.owner, MachineClass::Yours)), words::UNKNOWN_MACHINE);
    let rm = w.sign_next(&w.owner_key.clone(), removal_plan(&w.part, &w.grants, laptop, RemovalReason::ByOwner).unwrap()[0].clone());
    w.fold(&rm, PLAIN).unwrap();
    assert_eq!(word(answer_later(&w.part, laptop, w.owner, MachineClass::Yours)), words::REMOVED);
}

#[test]
fn a_held_answer_is_confirmed_answered_over_or_let_drop_by_the_moves() {
    let mut w = World::start_a();
    let (laptop, laptop_key, _) = w.pair(1, Reach::Vault, None, None);
    assert_eq!(word(confirm_held(&w.part, laptop)), words::NOT_HELD);
    let carried = w.sign_next(&laptop_key, World::profile(laptop, w.owner, MachineClass::Yours, 1));
    w.fold(&carried, PLAIN).unwrap();
    assert_eq!(w.part.state(&laptop), MachineState::Held);
    let c = w.sign_next(&w.owner_key.clone(), confirm_held(&w.part, laptop).unwrap());
    w.fold(&c, PLAIN).unwrap();
    assert_eq!(w.part.class_in_force(&laptop), Some(MachineClass::Yours));
    // A second machine's carried answer is let drop: paired again, with no class.
    let (tablet, tablet_key, _) = w.pair(2, Reach::Vault, None, None);
    let carried = w.sign_next(&tablet_key, World::profile(tablet, w.owner, MachineClass::Yours, 1));
    w.fold(&carried, PLAIN).unwrap();
    let d = w.sign_next(&w.owner_key.clone(), let_drop(&w.part, tablet).unwrap());
    w.fold(&d, PLAIN).unwrap();
    assert_eq!(w.part.state(&tablet), MachineState::Paired);
    // A third: the Owner answers over the held answer, at a revision above it.
    let (phone, phone_key, _) = w.pair(3, Reach::Vault, None, None);
    let carried = w.sign_next(&phone_key, World::profile(phone, w.owner, MachineClass::Yours, 1));
    w.fold(&carried, PLAIN).unwrap();
    let d = answer_later(&w.part, phone, w.owner, MachineClass::Work).unwrap();
    let a = w.sign_next(&w.owner_key.clone(), d);
    w.fold(&a, PLAIN).unwrap();
    assert_eq!(w.part.class_in_force(&phone), Some(MachineClass::Work));
    assert_eq!(w.part.answers(&phone).iter().map(|a| a.revision).max(), Some(2));
}

// --- Item 4 ------------------------------------------------------------------------------------

#[test]
fn a_removal_ends_the_machines_grants_and_a_machine_that_gives_itself_up_signs_its_removal_alone() {
    let mut w = World::start_a();
    let (laptop, laptop_key, _) = w.pair(1, Reach::Vault, None, None);
    let me = Holder::machine(laptop.0);
    let kinds = |d: &[ActDraft]| d.iter().map(|x| x.kind.clone()).collect::<Vec<_>>();
    assert_eq!(kinds(&removal_plan(&w.part, &w.grants, laptop, RemovalReason::ByOwner).unwrap()), vec![KIND_REMOVED, grant_kinds::TAKE_BACK]);
    let plan = removal_plan(&w.part, &w.grants, laptop, RemovalReason::GaveUp).unwrap();
    assert_eq!(kinds(&plan), vec![KIND_REMOVED]);
    // The laptop gives itself up: its removal counts, and its Grant has ended by the design's
    // rule, though Grant's part still lists it standing until an Owner signs the take-back.
    let a = w.sign_next(&laptop_key, plan[0].clone());
    w.fold(&a, PLAIN).unwrap();
    assert_eq!(w.part.state(&laptop), MachineState::Removed);
    let held: Vec<_> = w.grants.standing_of(&me).iter().map(|g| g.id).collect();
    assert_eq!(held.len(), 1, "Grant's part cannot see the removal");
    assert_eq!(grants_ended_by_removal(&w.part, &w.grants), held);
    assert!(!holder_stands(&w.part, &me));
    for d in take_backs(&w.grants, laptop) {
        let a = w.sign_next(&w.owner_key.clone(), d);
        w.fold_grant(&a).unwrap();
    }
    assert!(grants_ended_by_removal(&w.part, &w.grants).is_empty());
    // Removal is final, and a plan for a machine that is not in is refused.
    assert_eq!(word(removal_plan(&w.part, &w.grants, laptop, RemovalReason::ByOwner)), words::REMOVED);
    assert_eq!(word(removal_plan(&w.part, &w.grants, MachineId::of(&[b"nobody"]), RemovalReason::ByOwner)), words::UNKNOWN_MACHINE);
}

// --- Item 5 ------------------------------------------------------------------------------------

#[test]
fn the_one_machine_of_a_vault_with_no_root_is_in_is_the_home_and_pairs_nothing() {
    let storage = Id::of(Purpose::new("test.machine"), &[b"storage"]);
    let one = MachineId(storage);
    let part = MachinePart::one_machine(storage);
    assert!(part.is_in(&one) && this_one_machine(&part, &one));
    assert_eq!(part.home(), Some(one), "the one machine keeps everything: it is the home");
    assert_eq!(part.everyone_in(), vec![one]);
    assert_eq!(part.the_one_machine(), Some(one));
    assert!(part.record(&one).is_none(), "it has no profile");
    let other = MachineId::of(&[b"other"]);
    assert!(!part.is_in(&other) && !this_one_machine(&part, &other));
    assert!(!this_one_machine(&MachinePart::default(), &one), "an empty part names no machine");
    // No machine pairs on it.
    let w = World::start_a();
    let r = show_link(&w.store.snapshot(), &part, one, [1; 32], w.pin(), Reach::Vault, None, None, Moment(1), crate::tests::place());
    assert_eq!(word(r), words::NO_ROOT);
    // The rooting's first act Machine folds ends it: the part is the log's from then on.
    let mut rooted = part.clone();
    let first = w.acts.iter().find(|a| a.body.kind == KIND_FIRST_MACHINE).unwrap();
    let ancestry = Ancestry::of(w.acts.iter());
    fold_act(&mut rooted, first, &Handed::new(w.rooting, &w.people, &w.grants, &ancestry)).unwrap();
    assert!(!rooted.is_in(&one) && rooted.the_one_machine().is_none());
    assert!(rooted.is_in(&w.home), "the first machine is named by its key");
}

// --- Item 6 ------------------------------------------------------------------------------------

#[test]
fn a_temporary_machine_ends_with_its_job_as_a_fact_of_the_log() {
    let mut w = World::start_a();
    let (rented, rented_key, _) = w.pair(1, Reach::Vault, Some(LinkAnswer { owner: w.owner, class: MachineClass::Rented }), Some(job()));
    let (laptop, _, _) = w.pair(2, Reach::Vault, None, None);
    let other_job = Id::of(Purpose::new("test.machine"), &[b"another job"]);
    let r = job_end_drafts(&w.part, &w.grants, rented, other_job, closed_try(), RemovalReason::GaveUp);
    assert_eq!(word(r), words::NOT_ITS_JOB);
    let r = job_end_drafts(&w.part, &w.grants, laptop, job().job, closed_try(), RemovalReason::GaveUp);
    assert_eq!(word(r), words::NOT_TEMPORARY);
    let drafts = job_end_drafts(&w.part, &w.grants, rented, job().job, closed_try(), RemovalReason::GaveUp).unwrap();
    assert_eq!(drafts.iter().map(|d| d.kind.clone()).collect::<Vec<_>>(), vec![KIND_JOB_ENDED]);
    // A member cannot end it; a forged act for another job counts for nothing.
    let (_, member_key) = w.member(b"member", PersonKind::Human);
    let a = w.sign_next(&member_key, drafts[0].clone());
    assert_eq!(word(w.fold(&a, PLAIN)), words::NOT_AN_OWNER);
    let forged = ActDraft::of(KIND_JOB_ENDED, &JobEnded { machine: rented, job: other_job, closed_try: closed_try() });
    let a = w.sign_next(&rented_key, forged);
    assert_eq!(word(w.fold(&a, PLAIN)), words::NOT_ITS_JOB);
    // MA-2 in both orders: the machine's end and a concurrent Owner's change of its class.
    let base = w.head.unwrap();
    let end = w.sign(&rented_key, drafts[0].clone(), vec![base], 900);
    let change = w.sign(&w.owner_key.clone(), World::profile(rented, w.owner, MachineClass::ExecutionNode, 2), vec![base], 900);
    let (people, grants, part, acts) = (w.people.clone(), w.grants.clone(), w.part.clone(), w.acts.clone());
    let all = Ancestry::of(acts.iter().chain([&end, &change]));
    let h = Handed::new(w.rooting, &people, &grants, &all);
    let mut one = part.clone();
    fold_act(&mut one, &end, &h).unwrap();
    assert_eq!(word(fold_act(&mut one, &change, &h)), words::REMOVED);
    let mut two = part.clone();
    fold_act(&mut two, &change, &h).unwrap();
    fold_act(&mut two, &end, &h).unwrap();
    for p in [&one, &two] {
        assert_eq!(p.state(&rented), MachineState::Removed);
        assert_eq!(p.job_ended(&rented), Some(&JobEnded { machine: rented, job: job().job, closed_try: closed_try() }));
        assert_eq!(p.standing_acts(&rented).1, Some(end.id()));
    }
    // Before its cutoff, the job's end has ended the Grant: the end is in the log, not a date.
    w.part = one;
    let me = Holder::machine(rented.0);
    assert!(!w.grants.standing_of(&me).is_empty() && !holder_stands(&w.part, &me));
    assert_eq!(grants_ended_by_removal(&w.part, &w.grants).len(), 1);
    // Signed by an Owner, the take-backs ride the same commit.
    let mut w = World::start_a();
    let (rented, _, _) = w.pair(1, Reach::Vault, None, Some(job()));
    for d in job_end_drafts(&w.part, &w.grants, rented, job().job, closed_try(), RemovalReason::ByOwner).unwrap() {
        let kind = d.kind.clone();
        let a = w.sign_next(&w.owner_key.clone(), d);
        if kind == grant_kinds::TAKE_BACK { w.fold_grant(&a).unwrap() } else { w.fold(&a, PLAIN).unwrap() }
    }
    assert!(w.grants.standing_of(&Holder::machine(rented.0)).is_empty());
    assert_eq!(w.part.state(&rented), MachineState::Removed);
}

// --- Item 7 ------------------------------------------------------------------------------------

#[test]
fn a_pairing_costs_three_signed_acts_one_per_notion_whose_part_it_changes() {
    let mut w = World::start_a();
    let link = w.show(1, Reach::Vault, None, None);
    let key = w.ks.generate();
    let reply = answer_pin(&w.ks, &key, &link.offer()).unwrap();
    let redeemed = redeem(&w.store.snapshot(), w.home, &reply).unwrap();
    let owner_of_kind = |k: &Name| -> &'static str {
        if crate::ACT_KINDS.contains(k) {
            "machine"
        } else if core_grant::ACT_KINDS.contains(k) {
            "grant"
        } else if core_setting::ACT_KINDS.contains(k) {
            "setting"
        } else {
            "other"
        }
    };
    // Fold the redeem's acts, then draft the level: the machine holds nothing until it has one.
    let mut kinds: Vec<Name> = Vec::new();
    for d in redeemed.acts {
        kinds.push(d.kind.clone());
        let is_give = d.kind == grant_kinds::GIVE;
        let a = w.sign_next(&w.owner_key.clone(), d);
        if is_give { w.fold_grant(&a).unwrap() } else { w.fold(&a, PLAIN).unwrap() }
    }
    let level = residence_draft(&w.part, &SettingPart::new(), &w.grants, redeemed.machine, ResidenceLevel::FullCopy, Moment(100)).unwrap();
    kinds.push(level.kind);
    let notions: Vec<&str> = kinds.iter().map(owner_of_kind).collect();
    assert_eq!(notions, ["machine", "grant", "setting"], "three acts, one per notion: the frame holds one kind per act");
    // With the owner's answer on the link, the pairing is four.
    let link = w.show(2, Reach::Vault, Some(LinkAnswer { owner: w.owner, class: MachineClass::Yours }), None);
    let key = w.ks.generate();
    let reply = answer_pin(&w.ks, &key, &link.offer()).unwrap();
    assert_eq!(redeem(&w.store.snapshot(), w.home, &reply).unwrap().acts.len() + 1, 4);
}

#[test]
fn the_second_pass_words_and_kind_are_declared_once() {
    assert!(ACT_KINDS.contains(&KIND_JOB_ENDED));
    for w in [words::ALREADY_ANSWERED, words::NOT_TEMPORARY, words::NOT_ITS_JOB] {
        assert!(crate::words().contains(&w));
    }
}
