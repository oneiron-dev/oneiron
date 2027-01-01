//! A version can be opened only by the record that owns it.

use super::*;

#[test]
fn a_version_opens_only_through_the_record_of_its_own_value() {
    let mut ks = Keystore::in_memory();
    let (a, b) = (fake_openai_key('a'), fake_openai_key('b'));
    let (record_a, record_b) = (keep(&mut ks, &a, false), keep(&mut ks, &b, false));
    assert_eq!(open_version(&ks, &record_b, 1).unwrap(), b.as_bytes());
    // A record of one value that names the key and the sealed bytes of another opens nothing.
    let mut forged = record_a.clone();
    forged.versions[0] = record_b.versions[0].clone();
    assert_eq!(
        open_version(&ks, &forged, 1).unwrap_err().word,
        words::CANNOT_OPEN
    );
}
