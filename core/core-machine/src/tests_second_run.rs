use crate::acts::*;
use crate::pairing::*;
use crate::removal::removal_leaves_a_full_copy;
use crate::settings::*;
use crate::tests::{World, owner_setting, word};
use crate::*;
use core_decls::setting::Value;
use core_grant::Reach;
use core_people::ActDraft;
use core_rows::act::FoldRule;
use core_setting::SettingPart;
use core_vault::Ancestry;

/// T1 and T2 require the generic fold to preserve identity and standing.
#[test]
fn the_seams_fold_rule_gives_the_same_part_and_names_the_kinds_that_end_a_machines_standing() {
    let (mut w, laptop, laptop_key) = World::paired();
    let name = DisplayName::try_from("laptop".to_owned()).unwrap();
    w.approve(ActDraft::of(KIND_NAME_SET, &NameSet { machine: laptop, name }));
    assert_eq!(w.part.display_name(&laptop), Some("laptop"));
    w.submit(&laptop_key, World::profile(laptop, w.owner, MachineClass::Work, 1)).unwrap();
    let end = w.approve(ActDraft::of(KIND_REMOVED, &Removal { machine: laptop, reason: RemovalReason::ByOwner }));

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
        let handed = Handed {
            signer_key: Some(act.body.signer),
            signer_acts_as_owner: w.acts_as_owner(act),
            ..Handed::new(w.rooting, &w.people, &w.grants, &all)
        };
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

/// Replica must prove another full copy at these parents. A residence setting is insufficient.
#[test]
fn the_last_machine_that_keeps_everything_is_removed_only_with_its_risky_setting_on() {
    let mut w = World::start_a();
    let yours = Some(LinkAnswer { owner: w.owner, class: MachineClass::Yours });
    let (laptop, _, signed) = w.pair(1, Reach::Vault, yours, None);
    w.fold_grant(&signed[1]).unwrap();
    let heads = vec![w.head()];
    let none = ProvedFullCopies::default();
    let guard = |w: &World, copies: &ProvedFullCopies, allowed: bool, m: &MachineId| removal_leaves_a_full_copy(&w.part, copies, &heads, allowed, m);
    assert_eq!(w.part.effective_home(), Some(w.home));
    assert_eq!(word(guard(&w, &none, false, &w.home)), words::LAST_FULL_COPY);
    guard(&w, &none, false, &laptop).unwrap();

    let mut record = w.part.record(&laptop).unwrap().clone();
    record.residence = ResidenceLevel::FullCopy.residence();
    w.part.admit(record);
    assert_eq!(word(guard(&w, &none, false, &w.home)), words::LAST_FULL_COPY);
    // Replica's proof judged at other parents counts for nothing; at these parents it lets the removal through.
    let elsewhere = ProvedFullCopies { at: [signed[0].id()].into(), machines: [laptop].into() };
    assert_eq!(word(guard(&w, &elsewhere, false, &w.home)), words::LAST_FULL_COPY);
    let proved = ProvedFullCopies { at: heads.iter().copied().collect(), machines: [laptop].into() };
    guard(&w, &proved, false, &w.home).unwrap();

    assert!(!allows_removing_last_full_copy(&SettingPart::default()));
    let setting = owner_setting(&mut w, KEY_REMOVE_LAST_FULL_COPY, Value::Bool(true));
    assert!(allows_removing_last_full_copy(&setting));
    guard(&w, &none, allows_removing_last_full_copy(&setting), &w.home).unwrap();
}

// Guards MA-1: a machine's own key and our host's key must never pick the home.
#[test]
fn a_machine_key_and_our_hosts_key_never_pick_the_home() {
    let (mut w, host) = World::hosted();
    let hosted = first_machine_draft(&w.ks, &w.home_key, w.vault, w.owner, MachineClass::Hosted).unwrap();
    w.submit(&host, hosted).unwrap();
    let owner_key = w.owner_key.clone();
    let pick = |machine| ActDraft::of(KIND_HOME_PICKED, &HomePick { machine });
    let yours = Some(LinkAnswer { owner: w.owner, class: MachineClass::Yours });
    let (laptop, laptop_key, signed) = w.pair(1, Reach::Vault, yours, None);
    w.fold_grant(&signed[1]).unwrap();
    let by_machine = w.sign_next(&laptop_key, pick(laptop));
    assert_eq!(word(w.fold(&by_machine)), words::NOT_AN_OWNER, "a machine's own key picks no home");
    assert_eq!(word(w.submit(&host, pick(laptop))), words::NOT_AN_OWNER, "our host's key picks no home");
    w.submit(&owner_key, pick(laptop)).unwrap();
    assert_eq!(w.part.home(), Some(laptop), "the Owner's pick stands");
}
