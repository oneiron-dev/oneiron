// PORTED FROM crates/oneiron/src/booking/lifecycle/transition.rs lines 120 to 165 and lifecycle/types.rs (hold lifetimes) @ fc850abbb26
//! When a hold lapses. A hold lives `booking.hold.ttl_secs` (today 300; the old maximum of 300 is not carried);
//! a hold that pays a deposit lives as long as its checkout lease, never past `booking.checkout.max_secs`. The
//! caller names no lifetime. A row is dead from its expiry second on.

use crate::refusal::BookingRefusal;

/// Today's value of `booking.hold.ttl_secs`.
pub const DEFAULT_HOLD_TTL_SECS: u64 = 5 * 60;

/// Whether a row living until `expires_at` is dead at `now`: from that second on.
#[must_use]
pub const fn is_expired(now: u64, expires_at: u64) -> bool {
    now >= expires_at
}

/// An ordinary hold's expiry; a deadline past the last second stays there and never lapses.
#[must_use]
pub const fn ordinary_hold_expires_at(now_utc: u64, hold_ttl_secs: u64) -> u64 {
    now_utc.saturating_add(hold_ttl_secs)
}

/// The checkout lease a hold extension names, as read: whether it is bound to this hold's session, and its expiry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CheckoutLeaseFacts {
    pub bound_to_this_session: bool,
    pub expires_at: u64,
}

/// A hold extended by a checkout: refused when the lease is another session's or dead; else it lapses with the
/// lease, and never later than `checkout_max_secs` from now. (The lease's deposit being this event type's and
/// still open is the spine's read.)
///
/// # Errors
/// `InvalidConstraint` naming the rule.
pub fn checkout_hold_expires_at(now_utc: u64, lease: CheckoutLeaseFacts, checkout_max_secs: u64) -> Result<u64, BookingRefusal> {
    if !lease.bound_to_this_session {
        return Err(BookingRefusal::InvalidConstraint("checkout lease is bound to another session".to_owned()));
    }
    if is_expired(now_utc, lease.expires_at) {
        return Err(BookingRefusal::InvalidConstraint("checkout lease has expired".to_owned()));
    }
    Ok(lease.expires_at.min(now_utc.saturating_add(checkout_max_secs)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hold_lapses_at_its_second_and_a_checkout_never_past_its_maximum() {
        assert_eq!(ordinary_hold_expires_at(100, DEFAULT_HOLD_TTL_SECS), 400);
        assert_eq!(ordinary_hold_expires_at(u64::MAX - 1, DEFAULT_HOLD_TTL_SECS), u64::MAX);
        assert!(is_expired(400, 400));
        assert!(!is_expired(399, 400));
        let lease = CheckoutLeaseFacts { bound_to_this_session: true, expires_at: 10_000 };
        assert_eq!(checkout_hold_expires_at(100, lease, 1_800), Ok(1_900));
        assert_eq!(checkout_hold_expires_at(9_000, lease, 1_800), Ok(10_000));
        assert!(checkout_hold_expires_at(10_000, lease, 1_800).is_err());
        assert!(checkout_hold_expires_at(100, CheckoutLeaseFacts { bound_to_this_session: false, ..lease }, 1_800).is_err());
    }
}
