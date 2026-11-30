//! The second reader's lines on custody that need a test of their own: a version opens only
//! through the record of its own value, and a body takes a resolved deposit, never the keystore.

use super::*;
use crate::custody::{deposit, put_resolved, resolve_deposit, rotate_resolved};

#[test]
fn a_version_opens_only_through_the_record_of_its_own_value() {
    let mut ks = Keystore::in_memory();
    let (a, b) = (fake_openai_key('a'), fake_openai_key('b'));
    let (record_a, record_b) = (keep(&mut ks, &a, false), keep(&mut ks, &b, false));
    assert_eq!(open_version(&ks, &record_b, 1).unwrap(), b.as_bytes());
    // A record of one value that names the key and the sealed bytes of another opens nothing.
    let mut forged = record_a.clone();
    forged.versions[0] = record_b.versions[0].clone();
    assert_eq!(open_version(&ks, &forged, 1).unwrap_err().word, words::CANNOT_OPEN);
}

#[test]
fn a_put_and_a_rotation_take_a_deposit_resolved_before_the_body() {
    let mut ks = Keystore::in_memory();
    let (v1, v2) = (fake_openai_key('c'), fake_openai_key('d'));
    let handle = deposit(&mut ks, SecretValue::from_text(&v1), None).unwrap();
    let put = resolve_deposit(&ks, handle).unwrap();
    let ask = PutAsk { place: world_place(), bindings: vec![binding()], placement: Placement::BearerHeader, paid: false, by: PutBy::Owner(id("owner")), now: Moment(10) };
    let kept = put_resolved(&put, ask.clone()).unwrap().record;
    let handle = deposit(&mut ks, SecretValue::from_text(&v2), Some(kept.id)).unwrap();
    let rotation = resolve_deposit(&ks, handle).unwrap();
    assert!(!format!("{put:?} {rotation:?}").contains(&v1) && !format!("{rotation:?}").contains(&v2), "a resolved deposit holds ciphertext only");
    let (rotated, _) = rotate_resolved(&kept, &rotation, id("owner"), Moment(30)).unwrap();
    assert_eq!(open_version(&ks, &rotated, 2).unwrap(), v2.as_bytes());
    // A deposit made for another value is refused by the body, with no keystore at hand.
    let handle = deposit(&mut ks, SecretValue::from_text(&fake_openai_key('e')), None).unwrap();
    let another_put = resolve_deposit(&ks, handle).unwrap();
    assert_eq!(rotate_resolved(&kept, &another_put, id("owner"), Moment(30)).unwrap_err().word, words::WRONG_SECRET);
    assert_eq!(put_resolved(&rotation, ask).unwrap_err().word, words::WRONG_SECRET);
}
