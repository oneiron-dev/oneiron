//! A remote send is identified by its act and request number alone. Request zero
//! keeps the act id. A logically equivalent call with a new id is a distinct send.

use core_decls::setting::Value;
use core_gate::{CallId, effect::rows::IntentKey};
use core_run::{
    Home, LEASE_MS_DEFAULT, TAKE_OVER_WAIT_MS_DEFAULT, lease_ms_of, take_over_wait,
    take_over_wait_ms_of,
};
use proofs_harness::proptest::prelude::*;

fn key(call: &[u8], number: u16) -> IntentKey {
    IntentKey {
        call: CallId::of(&[call]),
        number,
    }
}

proptest! {
    #[test]
    fn resend_keeps_the_act_and_request_identity(
        call in any::<Vec<u8>>(), number in 0u16..64, wire_number in any::<u16>(),
    ) {
        let first = key(&call, 0);
        prop_assert_eq!(first.sent_under(), first.call.0);
        let original = key(&call, number);
        let replay = IntentKey::from_bytes(&original.bytes()).expect("stored intent");
        prop_assert_eq!(original.sent_under(), replay.sent_under());
        prop_assert_eq!(original.work(), replay.work());
        prop_assert_eq!(original.id(), replay.id());

        // Stored form is the 33-byte act id followed by a big-endian request number.
        let wire = key(&call, wire_number);
        let bytes = wire.bytes();
        prop_assert_eq!(bytes.len(), 35);
        prop_assert_eq!(&bytes[..33], &wire.call.0.to_stored());
        prop_assert_eq!(&bytes[33..], &wire_number.to_be_bytes());
        prop_assert_eq!(IntentKey::from_bytes(&bytes), Some(wire));
    }

    // GA-5, D7-I4. Deduplication across machines belongs above this layer:
    // identical request content under distinct acts still names different work.
    #[test]
    fn sent_under_differs_by_act(
        one in any::<Vec<u8>>(), two in any::<Vec<u8>>(), a in 0u16..64, b in 0u16..64,
    ) {
        prop_assume!(one != two && a != b);
        let first = key(&one, a);
        for other in [key(&one, b), key(&two, a)] {
            prop_assert_ne!(first.sent_under(), other.sent_under());
            prop_assert_ne!(first.work(), other.work());
        }
    }

    #[test]
    fn only_home_bypasses_the_takeover_wait(w in any::<u64>()) {
        prop_assert_eq!(take_over_wait(Home::ThisMachine, w), 0);
        prop_assert_eq!(take_over_wait(Home::NotThisMachine, w), w);
        prop_assert_eq!(take_over_wait(Home::default(), w), w);
    }

    #[test]
    fn leases_require_positive_time_but_waits_allow_zero(ms in any::<i64>()) {
        prop_assert_eq!(lease_ms_of(&Value::Int(ms)).ok(), (ms > 0).then_some(ms as u64));
        prop_assert_eq!(take_over_wait_ms_of(&Value::Int(ms)).ok(), u64::try_from(ms).ok());
    }
}

#[test]
fn lease_defaults_unified_after_p01() {
    assert_eq!(core_gate::tables::TRY_LEASE_DEFAULT_MS, 60_000);
    assert_eq!(LEASE_MS_DEFAULT, 60_000);
    assert_eq!(TAKE_OVER_WAIT_MS_DEFAULT, 300_000);
}

#[test]
fn lease_and_take_over_wait_boundaries_pin_zero_one_and_negative() {
    let max = Some(i64::MAX as u64);
    for (ms, lease, wait) in [
        (i64::MIN, None, None),
        (-1, None, None),
        (0, None, Some(0)),
        (1, Some(1), Some(1)),
        (i64::MAX, max, max),
    ] {
        let value = Value::Int(ms);
        assert_eq!(lease_ms_of(&value).ok(), lease, "{ms} ms");
        assert_eq!(take_over_wait_ms_of(&value).ok(), wait, "{ms} ms");
    }
}
