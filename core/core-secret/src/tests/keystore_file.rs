//! What the keystore's own file holds after an erase and after a dropped deposit (the second
//! reader's HIGH and MED lines on `keystore.rs`). Each test opens the sealed file with the
//! machine key, as an attacker holding the folder would.

use super::second_pass::{WitnessingWriter, digest};
use super::*;
use crate::custody::{deposit, prepare_erase, put_deposited, sweep_deposits};
use crate::keystore::{CONTENTS_VERSION, MACHINE_KEY_FILE, PURPOSE_KEYSTORE_FILE, SEALED_FILE};
use core_base::register::Refusal;

/// The plain contents of the keystore file in `folder`, as the disk holds them now.
pub(super) fn keystore_file_contents(folder: &std::path::Path) -> Vec<u8> {
    let key: [u8; 32] = std::fs::read(folder.join(MACHINE_KEY_FILE)).unwrap().try_into().unwrap();
    let sealed = std::fs::read(folder.join(SEALED_FILE)).unwrap();
    crate::envelope::open_with(&key, PURPOSE_KEYSTORE_FILE, &[CONTENTS_VERSION], &sealed).unwrap()
}

fn put_ask() -> PutAsk {
    PutAsk { place: world_place(), bindings: vec![binding()], placement: Placement::BearerHeader, paid: false, by: PutBy::Owner(id("owner")), now: Moment(10) }
}

#[test]
fn an_erase_leaves_no_fingerprint_and_no_pending_entry_of_the_value_in_the_keystore_file() {
    let folder = tempfile::tempdir().unwrap();
    let mut ks = Keystore::open(folder.path()).unwrap();
    let mut writer = WitnessingWriter::open(&mut ks);
    let (v1, v2) = (fake_openai_key('u'), fake_openai_key('v'));
    // A put committed and not yet swept, and a rotation of it deposited and still held.
    let put = deposit(&mut ks, SecretValue::from_text(&v1), None).unwrap();
    let record = put_deposited(&ks, put, put_ask()).unwrap().record;
    let rotation = deposit(&mut ks, SecretValue::from_text(&v2), Some(record.id)).unwrap();
    let fingerprints = [ks.fingerprint(v1.as_bytes()).unwrap(), ks.fingerprint(v2.as_bytes()).unwrap()];
    let before = keystore_file_contents(folder.path());
    let secret = record.id.0.to_stored();
    assert!(contains(&before, &secret) && contains(&before, &rotation.0.0.to_stored()), "the file names the value before the erase");
    assert!(fingerprints.iter().all(|fp| contains(&before, &fp.to_stored())));

    let prepared = prepare_erase(&record, &[]).unwrap();
    let commit = writer.commit(&[digest(&prepared.closed.record)]);
    crate::custody::finish_erase(&mut ks, prepared.ticket, &commit).unwrap();

    let after = keystore_file_contents(folder.path());
    assert!(!contains(&after, &secret), "no entry names the erased value");
    assert!(fingerprints.iter().all(|fp| !contains(&after, &fp.to_stored())), "no fingerprint");
    for wrap in [put.0, rotation.0] {
        assert!(!contains(&after, &wrap.0.to_stored()), "no pending entry and no wrapping key");
    }
    assert!(ks.pending_deposits().is_empty());
    assert_eq!((ks.mask_known_values(&v1), ks.mask_known_values(&v2)), (v1, v2));
}

#[test]
fn a_dropped_deposit_leaves_the_same_bytes_masked_for_a_deposit_that_was_kept() {
    let folder = tempfile::tempdir().unwrap();
    let mut ks = Keystore::open(folder.path()).unwrap();
    let value = fake_openai_key('w');
    let first = deposit(&mut ks, SecretValue::from_text(&value), None).unwrap();
    let second = deposit(&mut ks, SecretValue::from_text(&value), None).unwrap();
    let kept = put_deposited(&ks, second, put_ask()).unwrap().record;
    let kept_handle = Handle(kept.id).text();
    // The second put commits; the first is refused. The sweep drops the first only.
    let read = move |secret: &SecretId| -> Result<Option<CustodyRecord>, Refusal> {
        Ok((*secret == kept.id).then(|| kept.clone()))
    };
    let swept = sweep_deposits(&mut ks, &BTreeSet::new(), &read).unwrap();
    assert_eq!((swept.kept, swept.dropped), (1, 1));
    assert!(!ks.holds_wrapping_key(&first.0) && ks.holds_wrapping_key(&second.0));
    assert_eq!(
        ks.mask_known_values(&value),
        kept_handle,
        "the kept bytes stay masked, as the kept value"
    );
    drop(ks);
    let ks = Keystore::open(folder.path()).unwrap();
    assert_eq!(
        ks.mask_known_values(&value),
        kept_handle,
        "also after the keystore is opened again"
    );
}
