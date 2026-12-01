// PORTED FROM crates/oneiron/src/booking/lifecycle/deposit.rs lines 60 to 130 and lifecycle/deposit/refund.rs lines 1 to 205 @ fc850abbb26
//! Where a deposit stands, and the moves a cancel, a visitor's move and a host's cancel make of it.
//!
//! Amounts here are the deposit's own record of the terms; the money itself moves as Line's entries (G58), and the
//! row, its settle job and the owner's return are the spine's. Every move goes forward; what is owed back never
//! passes what came in (BOOK-I4).

use serde::{Deserialize, Serialize};

use crate::deposit_terms::DepositTerms;

/// How long a deposit's checkout keeps its hold while the visitor pays (today's default of
/// `booking.checkout.ttl_secs`).
pub const DEPOSIT_CHECKOUT_WINDOW_SECS: u64 = 15 * 60;
/// The longest checkout lease (today's default of `booking.checkout.max_secs`).
pub const MAX_CHECKOUT_HOLD_TTL_SECS: u64 = 30 * 60;

/// Where one deposit stands. Changes only move forward.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DepositState {
    /// Checkout started; the card is not authorised yet.
    AwaitingAuthorization,
    /// The provider refused the card; the visitor may pay again on the same payment while the hold lives.
    AuthorizationFailed,
    /// The card is authorised for exactly the terms' amount.
    Authorized,
    /// The booking is confirmed; this capture is owed.
    CaptureDue { amount_minor: u64 },
    /// The provider captured this amount.
    Captured { amount_minor: u64 },
    /// The authorisation is to be let go: the hold died unconfirmed, or a cancel released it before capture.
    VoidDue,
    /// Let go; nothing was captured.
    Voided,
    /// This refund is owed.
    RefundDue { amount_minor: u64 },
    /// The provider refunded this amount in all.
    Refunded { amount_minor: u64 },
}

impl DepositState {
    /// Still in checkout: no booking yet, nothing settled.
    #[must_use]
    pub const fn is_open(self) -> bool {
        matches!(self, Self::AwaitingAuthorization | Self::AuthorizationFailed | Self::Authorized)
    }
}

/// A deposit move: the next state, and the capture to record when the move owes part of one back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DepositMove {
    pub next: DepositState,
    pub record_captured_minor: Option<u64>,
}

/// A visitor's cancel at `now_utc` of a booking starting at `start_utc`: the terms' refund, under the cap a
/// visitor's earlier move set. Before capture the capture shrinks by it (a void when nothing is kept); after, the
/// refund is owed, never above the capture. `None`: the deposit is untouched.
#[must_use]
pub fn visitor_cancel_move(
    state: DepositState,
    terms: &DepositTerms,
    refund_cap_minor: Option<u64>,
    start_utc: u64,
    now_utc: u64,
) -> Option<DepositMove> {
    let refund = terms.visitor_cancel_refund_minor(start_utc, now_utc);
    let refund = refund_cap_minor.map_or(refund, |cap| cap.min(refund));
    match state {
        DepositState::CaptureDue { amount_minor } => {
            let kept = amount_minor.saturating_sub(refund);
            let next = if kept == 0 { DepositState::VoidDue } else { DepositState::CaptureDue { amount_minor: kept } };
            Some(DepositMove { next, record_captured_minor: None })
        }
        DepositState::Captured { amount_minor } if refund.min(amount_minor) > 0 => Some(DepositMove {
            next: DepositState::RefundDue { amount_minor: refund.min(amount_minor) },
            record_captured_minor: Some(amount_minor),
        }),
        _ => None,
    }
}

/// A visitor's move away from a slot starting at `left_start_utc` (RULING DEPOSIT-RESCHEDULE-REFUND = A): what a
/// cancel now would refund caps every later visitor cancel's refund; the cap only goes down. `None`: unchanged. A
/// host's move sets no cap.
#[must_use]
pub fn visitor_move_refund_cap(
    terms: &DepositTerms,
    refund_cap_minor: Option<u64>,
    left_start_utc: u64,
    now_utc: u64,
) -> Option<u64> {
    let refund = terms.visitor_cancel_refund_minor(left_start_utc, now_utc);
    let cap = refund_cap_minor.map_or(refund, |cap| cap.min(refund));
    (refund_cap_minor != Some(cap)).then_some(cap)
}

/// The move that gives a deposit back whole: a capture still due is let go, a captured amount is owed back.
/// `None` for a deposit already voided, refunded, or owing either.
#[must_use]
pub const fn whole_return(state: DepositState) -> Option<DepositState> {
    match state {
        DepositState::CaptureDue { .. } => Some(DepositState::VoidDue),
        DepositState::Captured { amount_minor } => Some(DepositState::RefundDue { amount_minor }),
        _ => None,
    }
}

/// A host's cancel heard from `calendar` (RULING DEPOSIT-HOST-CANCEL-REFUND = A): the deposit comes back whole,
/// whatever the visitor's rule. A booking the visitor cancelled first keeps its own cancel's refund; a cancel first
/// seen at or after the start (a held meeting or a no-show tidied away) leaves the deposit as it stands
/// (RULING DEPOSIT-HOST-CANCEL-AFTER-START = A).
#[must_use]
pub const fn host_cancel_move(
    state: DepositState,
    booking_already_cancelled: bool,
    first_seen_at: u64,
    start_utc: u64,
) -> Option<DepositState> {
    if booking_already_cancelled || first_seen_at >= start_utc {
        return None;
    }
    whole_return(state)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::deposit_terms::DepositRefundRule;

    fn terms(amount_minor: u64, percent: u8) -> DepositTerms {
        DepositTerms {
            amount_minor,
            currency: "eur".to_owned(),
            refund: DepositRefundRule { full_refund_notice_secs: 3_600, late_cancel_refund_percent: percent },
        }
    }

    #[test]
    fn a_visitor_cancel_before_capture_shrinks_the_capture_or_voids_it() {
        let due = DepositState::CaptureDue { amount_minor: 1_000 };
        let late = visitor_cancel_move(due, &terms(1_000, 25), None, 10_000, 9_999).unwrap();
        assert_eq!(late.next, DepositState::CaptureDue { amount_minor: 750 });
        let early = visitor_cancel_move(due, &terms(1_000, 25), None, 10_000, 0).unwrap();
        assert_eq!(early.next, DepositState::VoidDue);
    }

    #[test]
    fn a_visitor_cancel_after_capture_owes_the_refund_and_records_the_capture() {
        let captured = DepositState::Captured { amount_minor: 1_000 };
        let moved = visitor_cancel_move(captured, &terms(1_000, 25), None, 10_000, 9_999).unwrap();
        assert_eq!(moved, DepositMove { next: DepositState::RefundDue { amount_minor: 250 }, record_captured_minor: Some(1_000) });
        // Nothing to give back: untouched.
        assert_eq!(visitor_cancel_move(captured, &terms(1_000, 0), None, 10_000, 9_999), None);
        assert_eq!(visitor_cancel_move(DepositState::Voided, &terms(1_000, 100), None, 10_000, 0), None);
    }

    #[test]
    fn a_visitors_move_caps_later_refunds_and_the_cap_only_goes_down() {
        let terms = terms(1_000, 25);
        // A late move keeps only the late share.
        assert_eq!(visitor_move_refund_cap(&terms, None, 10_000, 9_999), Some(250));
        // A later early move does not raise it.
        assert_eq!(visitor_move_refund_cap(&terms, Some(250), 50_000, 0), None);
        let captured = DepositState::Captured { amount_minor: 1_000 };
        let capped = visitor_cancel_move(captured, &terms, Some(250), 50_000, 0).unwrap();
        assert_eq!(capped.next, DepositState::RefundDue { amount_minor: 250 });
    }

    #[test]
    fn a_host_cancel_gives_back_whole_unless_the_visitor_cancelled_first_or_it_was_seen_after_the_start() {
        let captured = DepositState::Captured { amount_minor: 1_000 };
        assert_eq!(host_cancel_move(captured, false, 5, 10), Some(DepositState::RefundDue { amount_minor: 1_000 }));
        assert_eq!(host_cancel_move(DepositState::CaptureDue { amount_minor: 1_000 }, false, 5, 10), Some(DepositState::VoidDue));
        assert_eq!(host_cancel_move(captured, true, 5, 10), None);
        assert_eq!(host_cancel_move(captured, false, 10, 10), None);
        assert_eq!(host_cancel_move(DepositState::RefundDue { amount_minor: 250 }, false, 5, 10), None);
    }

    fn any_state() -> impl Strategy<Value = DepositState> {
        prop_oneof![
            Just(DepositState::AwaitingAuthorization),
            Just(DepositState::Authorized),
            (0u64..2_000).prop_map(|amount_minor| DepositState::CaptureDue { amount_minor }),
            (0u64..2_000).prop_map(|amount_minor| DepositState::Captured { amount_minor }),
            Just(DepositState::VoidDue),
            (0u64..2_000).prop_map(|amount_minor| DepositState::RefundDue { amount_minor }),
        ]
    }

    proptest! {
        /// BOOK-I4 for the moves: a refund owed never passes the capture, and a capture never grows.
        #[test]
        fn no_move_owes_more_than_came_in(
            state in any_state(), percent in 0u8..=100, cap in proptest::option::of(0u64..2_000), start in 0u64..20_000, now in 0u64..20_000,
        ) {
            if let Some(moved) = visitor_cancel_move(state, &terms(1_000, percent), cap, start, now) {
                match (state, moved.next) {
                    (DepositState::Captured { amount_minor: came_in }, DepositState::RefundDue { amount_minor: back }) => {
                        prop_assert!(back <= came_in);
                        prop_assert!(cap.is_none_or(|cap| back <= cap));
                    }
                    (DepositState::CaptureDue { amount_minor: before }, DepositState::CaptureDue { amount_minor: after }) => prop_assert!(after <= before),
                    (DepositState::CaptureDue { .. }, DepositState::VoidDue) => {}
                    (from, to) => prop_assert!(false, "unexpected move {from:?} to {to:?}"),
                }
            }
        }
    }
}
