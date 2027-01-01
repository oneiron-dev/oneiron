use crate::tests::{World, word};
use crate::tests_key_records::{
    THIRD_PART, escrow, fold_with_live, kept, rotate_escrow, stated,
};
use crate::*;
use core_secret::{KeyRecordsToOpen, NamedRecord};
use std::collections::BTreeSet;

/// The 16-byte reference identifies the statement across concurrent signatures.
#[test]
fn a_capsules_reference_finds_the_one_record_of_its_recipient() {
    let mut w = World::start_a();
    let owner = w.owner_key.clone();
    let second = w.second_owner_key();
    let record = stated(&w, escrow(), THIRD_PART, 1, b"a key handed over");
    let base = w.head();
    let (a, b) = (w.sign(&owner, key_record_draft(&record), vec![base], 20), w.sign(&second, key_record_draft(&record), vec![base], 20));
    assert_ne!(a.id(), b.id());
    let ancestry = core_vault::Ancestry::of(w.acts.iter().chain([&a, &b]));
    let live = LiveCapsules { at: [base].into(), records: BTreeSet::new() };
    let fold = |order: [&core_vault::SignedAct; 2]| {
        let mut part = w.part.clone();
        for act in order {
            let handed = Handed {
                signer_acts_as_owner: w.acts_as_owner(act),
                live_capsules: Some(&live),
                ..Handed::new(w.rooting, &w.people, &w.grants, &ancestry)
            };
            fold_act(&mut part, act, &handed).unwrap();
        }
        part
    };
    let part = fold([&a, &b]);
    assert_eq!(part, fold([&b, &a]));
    let mut reference = [0u8; 16];
    reference.copy_from_slice(&record.id().0.as_bytes()[..16]);
    let found = part.key_records_of(&escrow());
    assert_eq!(found.len(), 1);
    let found = &found[0];
    assert_eq!((found.id, found.authorised_by, found.reference()), (record.id(), a.id().min(b.id()), reference));
    assert_eq!(part.record_named(escrow().id, reference), NamedRecord::OpensNothing);
    assert_eq!(part.record_named(escrow().id, [0; 16]), NamedRecord::NotTheRecipients);
}

#[test]
fn a_retired_record_opens_what_a_live_capsule_still_names() {
    let mut w = World::start_a();
    let owner = w.owner_key.clone();
    let (one, two) = rotate_escrow(&mut w);
    let retire = w.sign_next(&owner, key_retirement_draft(one.id()));
    fold_with_live(&mut w, &retire, &[two.id()]).unwrap();
    let retired = w.part.key_record(&one.id()).unwrap();
    assert_eq!(retired.state, KeyRecordState::Retired);
    let naming_one = LiveCapsules { at: BTreeSet::from([retire.id()]), records: BTreeSet::from([one.id()]) };
    assert!(retired.opens(&naming_one), "a live capsule still naming it opens under the retired record");
    assert!(!retired.opens(&LiveCapsules::default()), "no live capsule naming it, it opens nothing");
}

#[test]
fn a_machines_own_key_makes_no_later_generation_active() {
    let (mut w, laptop, laptop_key) = World::paired();
    let me = Recipient::machine(laptop);
    let (one, two) = (stated(&w, me, THIRD_PART, 1, b"the laptop's key"), stated(&w, me, THIRD_PART, 2, b"the laptop's next key"));
    w.submit(&laptop_key, key_record_draft(&one)).unwrap();
    w.submit(&laptop_key, key_activation_draft(one.id())).unwrap();
    assert_eq!(w.part.active_key_record(&me, &kept(), THIRD_PART).map(|r| r.id), Some(one.id()));
    w.submit(&laptop_key, key_record_draft(&two)).unwrap();
    assert_eq!(word(w.submit(&laptop_key, key_activation_draft(two.id()))), words::KEY_SIGNER_NOT_ON_TRUST_PATH);
    assert_eq!(w.part.active_key_record(&me, &kept(), THIRD_PART).map(|r| r.id), Some(one.id()));
}
