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

/// The promise (the second readings of the switch's join 3, MED 1 of `key_records.rs`): a machine of the vault that
/// SAW a capsule named by the machine that sealed it names it no more, not even with the same records, so it never
/// becomes a namer whose release lifts the guard; its release is refused and the retirement stays refused.
#[test]
fn a_machine_that_saw_the_sealers_naming_neither_names_the_capsule_again_with_the_same_records_nor_releases_it() {
    let mut w = World::start_a();
    let owner = w.owner_key.clone();
    let (_, laptop_key, _) = w.pair(1, Reach::Vault, None, None);
    let (_, phone_key, _) = w.pair(2, Reach::Vault, None, None);
    let one = stated(&w, escrow(), THIRD_PART, 1, b"key one");
    for draft in [key_record_draft(&one), key_activation_draft(one.id())] {
        let act = w.sign_next(&owner, draft);
        w.fold(&act, PLAIN).unwrap();
    }
    let sealed = capsule(b"sealed by the laptop");
    let naming = w.sign_next(&laptop_key, key_records_named_draft(sealed, &[one.id().0]));
    w.fold(&naming, PLAIN).unwrap();
    let again = w.sign_next(&phone_key, key_records_named_draft(sealed, &[one.id().0]));
    assert_eq!(word(w.fold(&again, PLAIN)), words::CAPSULE_NAMED_OTHERWISE, "the same records from another machine");
    let claimed = w.sign_next(&phone_key, key_records_released_draft(sealed));
    assert_eq!(word(w.fold(&claimed, PLAIN)), words::KEY_SIGNER_NOT_ON_TRUST_PATH);
    let retire = w.sign_next(&owner, key_retirement_draft(one.id()));
    assert_eq!(word(fold_by_the_log(&mut w, &retire)), words::KEY_RECORD_NAMED_BY_LIVE_CAPSULE, "the guard holds");
}

/// The promise (the second readings of the switch's join 4, LOW key_records.rs:729): the machine that sealed a capsule
/// and names it again with the same records, having seen its first naming, states nothing new; its own release ends
/// the capsule, and the retirement the capsule held back then counts.
#[test]
fn a_sealer_that_names_its_capsule_again_still_ends_it_with_its_own_release() {
    let mut w = World::start_a();
    let owner = w.owner_key.clone();
    let (_, laptop_key, _) = w.pair(1, Reach::Vault, None, None);
    let one = stated(&w, escrow(), THIRD_PART, 1, b"key one");
    for draft in [key_record_draft(&one), key_activation_draft(one.id())] {
        let act = w.sign_next(&owner, draft);
        w.fold(&act, PLAIN).unwrap();
    }
    let sealed = capsule(b"sealed by the laptop");
    for _ in 0..2 {
        let naming = w.sign_next(&laptop_key, key_records_named_draft(sealed, &[one.id().0]));
        w.fold(&naming, PLAIN).unwrap();
    }
    let release = w.sign_next(&laptop_key, key_records_released_draft(sealed));
    w.fold(&release, PLAIN).unwrap();
    assert!(w.part.live_capsules_now().records.is_empty(), "the sealer's release ends what it named, twice or once");
    let retire = w.sign_next(&owner, key_retirement_draft(one.id()));
    fold_by_the_log(&mut w, &retire).unwrap();
}

// Guards KR-5: a release must not end a capsule by records its own act never saw stated.
#[test]
fn a_release_proves_it_opens_a_capsule_only_by_the_key_records_it_saw_stated() {
    let mut w = World::start_a();
    let (_, laptop_key, _) = w.pair(1, Reach::Vault, None, None);
    let (phone, phone_key, _) = w.pair(2, Reach::Vault, None, None);
    let before_the_statement: Vec<_> = w.head.into_iter().collect();
    let said = w.sign_next(&phone_key, receiving_key_draft(phone, core_secret::Keystore::in_memory().receiving_key().unwrap()));
    w.fold(&said, PLAIN).unwrap();
    let phones: Vec<Id> = w.part.key_records_of(&Recipient::machine(phone)).iter().map(|r| r.id.0).collect();
    let to_the_phone = capsule(b"sealed to the phone");
    let naming = w.sign(&laptop_key, key_records_named_draft(to_the_phone, &phones), before_the_statement, 20);
    w.fold(&naming, PLAIN).unwrap();
    let blind = w.sign(&phone_key, key_records_released_draft(to_the_phone), vec![naming.id()], 30);
    assert_eq!(word(w.fold(&blind, PLAIN)), words::KEY_SIGNER_NOT_ON_TRUST_PATH, "the statement folded here first proves nothing the release did not see");
    let seeing = w.sign(&phone_key, key_records_released_draft(to_the_phone), vec![naming.id(), said.id()], 40);
    w.fold(&seeing, PLAIN).unwrap();
    assert!(w.part.live_capsules_now().records.is_empty(), "a release that saw the statement ends the capsule");
}
