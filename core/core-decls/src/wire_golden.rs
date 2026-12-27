//! Stored declarations use named MessagePack. Pin the version and literal field/variant
//! spellings, not just a round trip through two halves of the same codec.

use crate::grant::{PactEndKind, PactEnding, PactId};
use crate::schedule::{Trigger, Weekday};
use crate::setting::Value;
use core_base::Id;
use core_rows::{form, scope::Moment};

#[track_caller]
fn stored<T>(value: T, bytes: &[u8])
where
    T: serde::Serialize + serde::de::DeserializeOwned + std::fmt::Debug + PartialEq,
{
    assert_eq!(form::encode(&value).unwrap(), bytes);
    assert_eq!(form::decode::<T>(bytes).unwrap(), value);
}

#[test]
fn triggers_keep_the_old_and_civil_forms() {
    stored(Trigger::At(Moment(128)), b"\x01\x81\xa2At\xcc\x80");
    stored(
        Trigger::Every { period_ms: 1000, first: None },
        b"\x01\x81\xa5Every\x82\xa5first\xc0\xa9period_ms\xcd\x03\xe8",
    );
    stored(
        Trigger::Civil { hour: 9, minute: 30, zone: "UTC".into(), days: vec![Weekday::Monday, Weekday::Sunday] },
        b"\x01\x81\xa5Civil\x84\xa4days\x92\xa6monday\xa6sunday\xa4hour\x09\xa4zone\xa3UTC\xa6minute\x1e",
    );
}

#[test]
fn setting_map_orders_encoded_keys_not_strings() {
    // The one-byte key precedes the two-byte key despite the BTreeMap iteration order.
    let value = Value::Map(
        [("aa".into(), Value::Absent), ("z".into(), Value::List(vec![Value::Bool(false), Value::Int(-33)]))].into(),
    );
    stored(value, b"\x01\x81\xa3Map\x82\xa1z\x81\xa4List\x92\x81\xa4Bool\xc2\x81\xa3Int\xd0\xdf\xa2aa\xa6Absent");
}

#[test]
fn pact_endings_sign_the_versioned_form() {
    let pact = PactId(Id::from_stored(&[1; 33]).unwrap());
    for (kind, tag) in [(PactEndKind::Disconnect, &b"\xaaDisconnect"[..]), (PactEndKind::Dissolve, b"\xa8Dissolve")] {
        let bytes = [&b"\x01\x82\xa4kind"[..], tag, b"\xa4pact\xc4\x21", &[1; 33]].concat();
        let ending = PactEnding { pact, kind };
        assert_eq!(ending.signed_bytes(), bytes);
        stored(ending, &bytes);
    }
}
