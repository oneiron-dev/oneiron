//! The inventory's answer for a retirement as a value of the log (the second reading of the encryption switch's
//! join, MED 1): a capsule's naming of key records and its release are signed acts, and a retirement is judged by
//! the namings and releases it SAW, the same on every machine and in every order of arrival.

use crate::acts::*;
use crate::tests::{PLAIN, World, word};
use crate::tests_key_records::{THIRD_PART, escrow, stated, state};
use crate::*;
use core_base::fingerprint::{Id, Purpose};
use core_grant::Reach;
use core_vault::SignedAct;

fn capsule(name: &[u8]) -> Id {
    Id::of(Purpose::new("machine.a_capsule_in_a_test"), &[name])
}

/// Folds as the Gate's fold does: the answer handed is the log's own, as the act saw it.
fn fold_by_the_log(w: &mut World, act: &SignedAct) -> Result<(), Refusal> {
    let ancestry = w.ancestry_with(act);
    let live = w.part.live_capsules_seen_by(&act.body.parents, &ancestry);
    let h = Handed { live_capsules: Some(&live), signer_acts_as_owner: w.acts_as_owner(act), ..Handed::new(w.rooting, &w.people, &w.grants, &ancestry) };
    fold_act(&mut w.part, act, &h)?;
    w.seen(act);
    Ok(())
}

/// The promise: a retirement that saw a live capsule name the record is refused by the FOLD, whoever signed it and
/// whichever door it came through; a retirement signed apart from the naming counts, and the retired record still
/// opens while the capsule lives; once the capsule's release is seen, the retirement counts and the record opens
/// nothing more. The door: a key that is no machine of the vault and no Owner names and releases nothing.
#[test]
fn a_retirement_that_saw_a_live_capsule_name_the_record_is_refused_by_the_fold() {
    let mut w = World::start_a();
    let owner = w.owner_key.clone();
    let (_, laptop_key, _) = w.pair(1, Reach::Vault, None, None);
    let (one, two) = (stated(&w, escrow(), THIRD_PART, 1, b"key one"), stated(&w, escrow(), THIRD_PART, 2, b"key two"));
    for draft in [key_record_draft(&one), key_activation_draft(one.id()), key_record_draft(&two), key_activation_draft(two.id())] {
        let act = w.sign_next(&owner, draft);
        w.fold(&act, PLAIN).unwrap();
    }
    let before_the_namings: Vec<_> = w.head.into_iter().collect();
    assert!(w.part.live_capsules_now().records.is_empty());

    // A stranger's key names nothing.
    let stranger = w.ks.generate();
    let forged = w.sign_next(&stranger, key_records_named_draft(capsule(b"forged"), &[one.id().0]));
    assert_eq!(word(w.fold(&forged, PLAIN)), words::KEY_SIGNER_NOT_ON_TRUST_PATH);

    // The machine that sealed each capsule names its records, in the commit of its seal.
    let (first, second) = (capsule(b"sealed to key one"), capsule(b"sealed to key two"));
    for draft in [key_records_named_draft(first, &[one.id().0]), key_records_named_draft(second, &[two.id().0])] {
        let naming = w.sign_next(&laptop_key, draft);
        w.fold(&naming, PLAIN).unwrap();
    }
    assert_eq!(w.part.live_capsules_now().records, [one.id(), two.id()].into());

    // A retirement that saw the naming: refused by the fold, with the word that says why.
    let retire = w.sign_next(&owner, key_retirement_draft(one.id()));
    assert_eq!(word(fold_by_the_log(&mut w, &retire)), words::KEY_RECORD_NAMED_BY_LIVE_CAPSULE);
    assert_eq!(state(&w, &one), KeyRecordState::OpeningOnly);

    // The capsule ends: a retirement that saw its release counts, and the record opens nothing more.
    let release = w.sign_next(&laptop_key, key_records_released_draft(first));
    w.fold(&release, PLAIN).unwrap();
    let retire = w.sign_next(&owner, key_retirement_draft(one.id()));
    fold_by_the_log(&mut w, &retire).unwrap();
    let gone = w.part.key_record(&one.id()).unwrap();
    assert!(gone.state == KeyRecordState::Retired && !gone.opens(&w.part.live_capsules_now()));

    // A retirement signed APART from a naming (it never saw it) counts on every machine alike, and the retired
    // record still opens what the live capsule names, until that capsule is wrapped again.
    let apart = w.sign(&owner, key_retirement_draft(two.id()), before_the_namings, 90);
    fold_by_the_log(&mut w, &apart).unwrap();
    let record = w.part.key_record(&two.id()).unwrap();
    assert!(record.state == KeyRecordState::Retired && record.opens(&w.part.live_capsules_now()));
}

/// The promise (the second readings of the switch's join 2, MED of `key_records.rs`): a capsule's release is
/// PROVED, not claimed. It counts from the machine that named the capsule (it sealed it), from a machine whose key
/// records the capsule names (it opens it) and from an Owner. Another machine of the vault releases nothing, so the
/// retirement's guard holds; and a naming of the same capsule id with other records counts for nothing.
#[test]
fn a_capsule_is_released_only_by_its_namer_a_machine_it_names_or_an_owner() {
    let mut w = World::start_a();
    let owner = w.owner_key.clone();
    let (_, laptop_key, _) = w.pair(1, Reach::Vault, None, None);
    let (phone, phone_key, _) = w.pair(2, Reach::Vault, None, None);
    let (one, two) = (stated(&w, escrow(), THIRD_PART, 1, b"key one"), stated(&w, escrow(), THIRD_PART, 2, b"key two"));
    for draft in [key_record_draft(&one), key_activation_draft(one.id()), key_record_draft(&two), key_activation_draft(two.id())] {
        let act = w.sign_next(&owner, draft);
        w.fold(&act, PLAIN).unwrap();
    }
    let said = w.sign_next(&phone_key, receiving_key_draft(phone, core_secret::Keystore::in_memory().receiving_key().unwrap()));
    w.fold(&said, PLAIN).unwrap();
    let phones: Vec<Id> = w.part.key_records_of(&Recipient::machine(phone)).iter().map(|r| r.id.0).collect();
    let (sealed, to_the_phone, by_the_owner) = (capsule(b"sealed by the laptop"), capsule(b"sealed to the phone"), capsule(b"ended by an owner"));
    for draft in [key_records_named_draft(sealed, &[one.id().0]), key_records_named_draft(to_the_phone, &phones), key_records_named_draft(by_the_owner, &[two.id().0])] {
        let naming = w.sign_next(&laptop_key, draft);
        w.fold(&naming, PLAIN).unwrap();
    }

    // Another machine of the vault neither releases what the laptop sealed nor names it again with other records.
    let claimed = w.sign_next(&phone_key, key_records_released_draft(sealed));
    assert_eq!(word(w.fold(&claimed, PLAIN)), words::KEY_SIGNER_NOT_ON_TRUST_PATH);
    let renamed = w.sign_next(&phone_key, key_records_named_draft(sealed, &[two.id().0]));
    assert_eq!(word(w.fold(&renamed, PLAIN)), words::CAPSULE_NAMED_OTHERWISE);
    let retire = w.sign_next(&owner, key_retirement_draft(one.id()));
    assert_eq!(word(fold_by_the_log(&mut w, &retire)), words::KEY_RECORD_NAMED_BY_LIVE_CAPSULE, "the guard holds");

    // The namer, the machine whose records a capsule names, and an Owner each release.
    for (key, ended) in [(laptop_key, sealed), (phone_key, to_the_phone), (owner.clone(), by_the_owner)] {
        let release = w.sign_next(&key, key_records_released_draft(ended));
        w.fold(&release, PLAIN).unwrap();
    }
    assert!(w.part.live_capsules_now().records.is_empty(), "every capsule released");
    let retire = w.sign_next(&owner, key_retirement_draft(one.id()));
    fold_by_the_log(&mut w, &retire).unwrap();
}
