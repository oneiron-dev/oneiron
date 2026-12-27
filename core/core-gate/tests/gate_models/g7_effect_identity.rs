//! G7 Effects identity + lease/wait pins for the CURRENT build (domain 1 packet).
//!
//! These properties pin today's behaviour, including where D7 wants it to change:
//! - A send is looked up and de-duplicated under an id made only from the act id and the
//!   request number within the act (`IntentKey::sent_under`), so a resend of the same request
//!   goes under the same far-side id, and two different act ids never share one. There is no
//!   cross-device logical-effect key in the Gate today: the caller's act id is the whole key.
//! - The home machine waits 0 ms to take work over; every other machine waits the full
//!   `run.take_over_wait_ms` in force.
//! - The two lease parsers differ at zero exactly as built: a lease must be at least 1 ms,
//!   a take-over wait may be 0 ms.
//!
//! Every API used here is public in the current tree; nothing here needs a new dependency.

use core_decls::setting::Value;
use core_gate::CallId;
use core_gate::effect::rows::IntentKey;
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
    /// Request 0 of an act goes under the act's own id (GA-5: "a send is first looked up
    /// by the act's id"): no purpose is mixed in, no machine, no boot.
    #[test]
    fn sent_under_number_zero_is_the_act_id(call in any::<Vec<u8>>()) {
        let k = key(&call, 0);
        prop_assert_eq!(k.sent_under(), k.call.0);
    }

    /// A resend of request n goes under the same id as its first send, on any machine that
    /// holds the same act id and number: the derivation is a pure function of (call, number).
    #[test]
    fn sent_under_is_stable_for_a_resend(call in any::<Vec<u8>>(), n in 0u16..64) {
        let a = key(&call, n);
        let b = key(&call, n);
        prop_assert_eq!(a.sent_under(), b.sent_under());
        prop_assert_eq!(a.work(), b.work());
        prop_assert_eq!(a.id(), b.id());
    }

    /// Two requests of one act are told apart by the far side: different numbers, different ids.
    #[test]
    fn sent_under_differs_by_request_number(
        call in any::<Vec<u8>>(),
        a in 0u16..64,
        b in 0u16..64,
    ) {
        prop_assume!(a != b);
        let (ka, kb) = (key(&call, a), key(&call, b));
        prop_assert_ne!(ka.sent_under(), kb.sent_under());
        prop_assert_ne!(ka.work(), kb.work());
    }

    /// CURRENT BEHAVIOUR, pinned on purpose: the far-side id carries nothing about the
    /// request's content, its outgoing row or revision, a logical run/step, or the machine.
    /// Two acts (two call ids) therefore never share a far-side id, however alike their
    /// requests are — this is the cross-device duplicate-send hole D7-I4 must close above
    /// this layer, not inside it. If D7 enforces the slot above this layer, retain this test
    /// and add a separate property for the higher-level slot.
    #[test]
    fn sent_under_differs_by_act(
        one in any::<Vec<u8>>(),
        two in any::<Vec<u8>>(),
        n in 0u16..64,
    ) {
        prop_assume!(one != two);
        prop_assert_ne!(key(&one, n).sent_under(), key(&two, n).sent_under());
        prop_assert_ne!(key(&one, n).work(), key(&two, n).work());
    }

    /// The stored key round-trips: 33 bytes of act id + 2 bytes of number, big-endian.
    #[test]
    fn intent_key_bytes_round_trip(call in any::<Vec<u8>>(), n in any::<u16>()) {
        let k = key(&call, n);
        let bytes = k.bytes();
        prop_assert_eq!(bytes.len(), 35);
        prop_assert_eq!(IntentKey::from_bytes(&bytes), Some(k));
    }

    /// The home in force goes first, at the lease end: its wait is 0 for every setting value.
    #[test]
    fn take_over_wait_home_goes_first(w in any::<u64>()) {
        prop_assert_eq!(take_over_wait(Home::ThisMachine, w), 0);
    }

    /// Every other machine (and "no home handed in", which is the default) waits the full
    /// `run.take_over_wait_ms` in force after the lease end.
    #[test]
    fn take_over_wait_others_wait_the_full_wait(w in any::<u64>()) {
        prop_assert_eq!(take_over_wait(Home::NotThisMachine, w), w);
        prop_assert_eq!(take_over_wait(Home::default(), w), w);
    }

    /// A lease is born live or not at all: values under 1 ms never read as a lease.
    #[test]
    fn lease_ms_of_accepts_only_positive(ms in any::<i64>()) {
        if ms >= 1 {
            prop_assert_eq!(lease_ms_of(&Value::Int(ms)).ok(), Some(ms as u64));
        } else {
            prop_assert!(lease_ms_of(&Value::Int(ms)).is_err());
        }
    }

    /// A take-over wait, unlike a lease, may be 0 ms ("go at the lease end").
    #[test]
    fn take_over_wait_ms_of_accepts_zero(ms in any::<i64>()) {
        if ms >= 0 {
            prop_assert_eq!(take_over_wait_ms_of(&Value::Int(ms)).ok(), Some(ms as u64));
        } else {
            prop_assert!(take_over_wait_ms_of(&Value::Int(ms)).is_err());
        }
    }
}

/// The lease defaults unified after P01: both the Gate's `run.try_lease_ms`
/// (`TRY_LEASE_DEFAULT_MS`) and Run's `run.lease_ms` (`LEASE_MS_DEFAULT`) default to 60 s,
/// while the take-over wait (`TAKE_OVER_WAIT_MS_DEFAULT`) defaults to 5 min.
#[test]
fn lease_defaults_unified_after_p01() {
    assert_eq!(core_gate::tables::TRY_LEASE_DEFAULT_MS, 60_000);
    assert_eq!(LEASE_MS_DEFAULT, 60_000);
    assert_eq!(core_gate::tables::TRY_LEASE_DEFAULT_MS, LEASE_MS_DEFAULT);
    assert_eq!(TAKE_OVER_WAIT_MS_DEFAULT, 300_000);
}

/// Explicit boundary pins for `lease_ms_of` and `take_over_wait_ms_of` at 0, 1, -1, and i64 extremes.
#[test]
fn lease_and_take_over_wait_boundaries_pin_zero_one_and_negative() {
    assert!(lease_ms_of(&Value::Int(0)).is_err(), "lease_ms_of must reject 0");
    assert!(lease_ms_of(&Value::Int(-1)).is_err(), "lease_ms_of must reject -1");
    assert!(lease_ms_of(&Value::Int(i64::MIN)).is_err(), "lease_ms_of must reject i64::MIN");
    assert_eq!(lease_ms_of(&Value::Int(1)).ok(), Some(1));
    assert_eq!(lease_ms_of(&Value::Int(i64::MAX)).ok(), Some(i64::MAX as u64));

    assert_eq!(take_over_wait_ms_of(&Value::Int(0)).ok(), Some(0));
    assert_eq!(take_over_wait_ms_of(&Value::Int(1)).ok(), Some(1));
    assert_eq!(take_over_wait_ms_of(&Value::Int(i64::MAX)).ok(), Some(i64::MAX as u64));
    assert!(take_over_wait_ms_of(&Value::Int(-1)).is_err(), "take_over_wait_ms_of must reject -1");
    assert!(take_over_wait_ms_of(&Value::Int(i64::MIN)).is_err(), "take_over_wait_ms_of must reject i64::MIN");
}
