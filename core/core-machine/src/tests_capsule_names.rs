//! Retirement depends on the namings and releases the signer saw.

use crate::acts::*;
use crate::tests::{World, word};
use crate::tests_key_records::{THIRD_PART, escrow, stated};
use crate::*;
use core_base::fingerprint::{Id, Purpose};
use core_grant::Reach;
use core_vault::SignedAct;

fn capsule(name: &[u8]) -> Id {
    Id::of(Purpose::new("machine.a_capsule_in_a_test"), &[name])
}

fn fold_by_the_log(w: &mut World, act: &SignedAct) -> Result<(), Refusal> {
    let ancestry = w.ancestry_with(act);
    let live = w.part.live_capsules_seen_by(&act.body.parents, &ancestry);
    let h = Handed { live_capsules: Some(&live), signer_acts_as_owner: w.acts_as_owner(act), ..Handed::new(w.rooting, &w.people, &w.grants, &ancestry) };
    fold_act(&mut w.part, act, &h)?;
    w.seen(act);
    Ok(())
}

#[test]
fn a_capsule_can_be_named_twice_but_only_its_sealer_can_release_it() {
    let (mut w, _, laptop) = World::paired();
    let (_, phone, _) = w.pair(2, Reach::Vault, None, None);
    let one = stated(&w, escrow(), THIRD_PART, 1, b"key one");
    w.approve(key_record_draft(&one));
    w.approve(key_activation_draft(one.id()));
    let sealed = capsule(b"sealed by the laptop");
    let name = || key_records_named_draft(sealed, &[one.id().0]);
    let release = || key_records_released_draft(sealed);
    w.submit(&laptop, name()).unwrap();
    assert_eq!(word(w.submit(&phone, name())), words::CAPSULE_NAMED_OTHERWISE);
    assert_eq!(word(w.submit(&phone, release())), words::KEY_SIGNER_NOT_ON_TRUST_PATH);
    let retire = |w: &mut World| {
        let act = w.owner_act(key_retirement_draft(one.id()));
        fold_by_the_log(w, &act)
    };
    assert_eq!(word(retire(&mut w)), words::KEY_RECORD_NAMED_BY_LIVE_CAPSULE);
    w.submit(&laptop, name()).unwrap();
    w.submit(&laptop, release()).unwrap();
    assert!(w.part.live_capsules_now().records.is_empty());
    retire(&mut w).unwrap();
}

// Guards KR-5: a release must not end a capsule by records its own act never saw stated.
#[test]
fn a_release_proves_it_opens_a_capsule_only_by_the_key_records_it_saw_stated() {
    let (mut w, _, laptop_key) = World::paired();
    let (phone, phone_key, _) = w.pair(2, Reach::Vault, None, None);
    let before_the_statement: Vec<_> = vec![w.head()];
    let said = w.sign_next(&phone_key, receiving_key_draft(phone, core_secret::Keystore::in_memory().receiving_key().unwrap()));
    w.fold(&said).unwrap();
    let phones: Vec<Id> = w.part.key_records_of(&Recipient::machine(phone)).iter().map(|r| r.id.0).collect();
    let to_the_phone = capsule(b"sealed to the phone");
    let naming = w.sign(&laptop_key, key_records_named_draft(to_the_phone, &phones), before_the_statement, 20);
    w.fold(&naming).unwrap();
    let blind = w.sign(&phone_key, key_records_released_draft(to_the_phone), vec![naming.id()], 30);
    assert_eq!(word(w.fold(&blind)), words::KEY_SIGNER_NOT_ON_TRUST_PATH, "the statement folded here first proves nothing the release did not see");
    let seeing = w.sign(&phone_key, key_records_released_draft(to_the_phone), vec![naming.id(), said.id()], 40);
    w.fold(&seeing).unwrap();
    assert!(w.part.live_capsules_now().records.is_empty(), "a release that saw the statement ends the capsule");
}
