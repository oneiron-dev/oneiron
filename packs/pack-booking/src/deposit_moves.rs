// PORTED FROM crates/oneiron/src/booking/lifecycle/deposit.rs lines 60 to 130, lifecycle/deposit/refund.rs lines 1 to 305 and lifecycle/deposit/held.rs lines 1 to 125 @ fc850abbb26
//! Where a deposit stands, and the moves a cancel, a visitor's move and a host's cancel make of it.
//!
//! Amounts here are the deposit's own record of the terms; the money itself moves as Line's entries (G58), and the
//! row, its settle job and the owner's return are the spine's. Every move goes forward; what is owed back never
//! passes what came in (BOOK-I4).

use core_pack_api::decls::setting::Value;
use serde::{Deserialize, Serialize};

use crate::deposit_terms::DepositTerms;

/// How long a deposit's checkout keeps its hold while the visitor pays (today's default of
/// `booking.checkout.ttl_secs`).
pub const DEPOSIT_CHECKOUT_WINDOW_SECS: u64 = 15 * 60;
/// The longest checkout lease (today's default of `booking.checkout.max_secs`).
pub const MAX_CHECKOUT_HOLD_TTL_SECS: u64 = 30 * 60;

/// Early host-cancel deposit refund policy frozen at checkout.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum HostCancelRefund {
    /// Return the whole deposit automatically, by void or refund.
    #[default]
    Full,
    /// Leave the deposit unchanged for the Owner to handle.
    Manual,
}

impl HostCancelRefund {
    /// Only the default or an explicit "full" authorises an automatic return.
    #[must_use]
    pub fn from_setting(value: Option<&Value>) -> Self {
        match value {
            None | Some(Value::Absent) => Self::Full,
            Some(Value::Text(text)) if text == "full" => Self::Full,
            _ => Self::Manual,
        }
    }

    pub(crate) fn is_full(&self) -> bool {
        *self == Self::Full
    }
}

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

/// A host's cancel under the policy kept at checkout, never the current Setting.
#[must_use]
pub const fn host_cancel_move_for(
    state: DepositState,
    booking_already_cancelled: bool,
    first_seen_at: u64,
    start_utc: u64,
    policy: HostCancelRefund,
) -> Option<DepositState> {
    match policy {
        HostCancelRefund::Manual => None,
        HostCancelRefund::Full => {
            host_cancel_move(state, booking_already_cancelled, first_seen_at, start_utc)
        }
    }
}

/// A provider's end of the refund owed now with nothing paid back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefundEndedUnpaid {
    /// The retry count the ended refund was asked under.
    pub retry: u32,
    /// Refunds made by hand at the provider cover a part of it.
    pub part_refunded_by_hand: bool,
    /// The provider holds no refund under the row's keys.
    pub no_keyed_refund: bool,
}

/// What a deposit's row says of its money, as the owner's return reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DepositLedger {
    pub state: DepositState,
    /// What the provider captured, once recorded.
    pub captured_minor: Option<u64>,
    /// What was refunded before the refund owed now.
    pub refunded_minor: u64,
    /// The owner asked the whole capture back while a smaller refund was owed.
    pub balance_owed_after_refund: bool,
    /// How many times the owner asked again for a refund the provider ended unpaid.
    pub refund_retry: u32,
    pub refund_ended_unpaid: Option<RefundEndedUnpaid>,
}

/// Which part of a deposit is still held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeldDepositKind {
    /// Authorised, its capture due: the owner's return lets it go.
    CaptureDue,
    /// Captured: the owner's return owes it back whole.
    Captured,
    /// Captured, a smaller refund owed: the balance is owed once that refund settles.
    BalanceAfterOwedRefund,
    /// Captured, a smaller refund settled: the balance is owed at once.
    BalanceAfterRefund { refunded_minor: u64 },
    /// The refund owed ended unpaid: asked again for the same amount, unless hand refunds cover a part of it
    /// (FIX BK-DEPOSIT-FAILED-REFUND-SURFACE).
    RefundEndedUnpaid { part_refunded_by_hand: bool },
    /// Hand refunds cover a part of the refund owed and the provider holds none under the row's keys: only a hand
    /// refund pays the rest (FIX BK-DEPOSIT-SHORT-HAND-REFUND-NO-OWNER-LINE).
    PartRefundedByHand,
}

impl HeldDepositKind {
    /// The refund held is owed and nothing moves it on by itself.
    #[must_use]
    pub const fn refund_stuck(self) -> bool {
        matches!(self, Self::RefundEndedUnpaid { .. } | Self::PartRefundedByHand)
    }
}

/// What a deposit still holds that the owner's return gives back, and how much. `None`: the return moves nothing
/// (never confirmed, or its whole return owed or made; a refund before the capture was recorded holds no balance;
/// a refund ended unpaid and asked again holds nothing until it settles or ends again). The owner's line and the
/// return read this one rule, so the line shows exactly when the return moves money.
#[must_use]
pub fn held_of(ledger: &DepositLedger) -> Option<(HeldDepositKind, u64)> {
    match ledger.state {
        DepositState::RefundDue { amount_minor } if ledger.refund_ended_unpaid.is_some() => ledger
            .refund_ended_unpaid
            .filter(|ended| ended.retry == ledger.refund_retry)
            .map(|ended| {
                let kind = if ended.no_keyed_refund {
                    HeldDepositKind::PartRefundedByHand
                } else {
                    HeldDepositKind::RefundEndedUnpaid { part_refunded_by_hand: ended.part_refunded_by_hand }
                };
                (kind, amount_minor)
            }),
        DepositState::CaptureDue { amount_minor } => Some((HeldDepositKind::CaptureDue, amount_minor)),
        DepositState::Captured { amount_minor } => Some((HeldDepositKind::Captured, amount_minor)),
        DepositState::RefundDue { amount_minor } if !ledger.balance_owed_after_refund => ledger
            .captured_minor
            .and_then(|captured| captured.checked_sub(ledger.refunded_minor.saturating_add(amount_minor)))
            .filter(|&balance| balance > 0)
            .map(|balance| (HeldDepositKind::BalanceAfterOwedRefund, balance)),
        DepositState::Refunded { amount_minor } => ledger
            .captured_minor
            .and_then(|captured| captured.checked_sub(amount_minor))
            .filter(|&balance| balance > 0)
            .map(|balance| (HeldDepositKind::BalanceAfterRefund { refunded_minor: amount_minor }, balance)),
        _ => None,
    }
}

/// What the owner's return changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OwnerReturn {
    /// Nothing: the whole return is owed or made, or only a hand refund pays the rest.
    Nothing,
    /// A move is owed now.
    Queued,
    /// The refund owed now settles first; its settling owes the balance.
    AfterOwedRefund,
    /// The refund that ended unpaid is asked again under the next retry count.
    Retried,
}

/// The owner gives a deposit back whole, as a host's cancel does; a balance after a smaller refund is owed once,
/// and a refund that ended unpaid is asked again for the same amount and no more. Moves `ledger` forward.
pub fn owner_return(ledger: &mut DepositLedger) -> OwnerReturn {
    let Some((kind, amount_minor)) = held_of(ledger) else {
        return OwnerReturn::Nothing;
    };
    match kind {
        HeldDepositKind::CaptureDue => {
            ledger.state = DepositState::VoidDue;
            OwnerReturn::Queued
        }
        HeldDepositKind::Captured => {
            ledger.captured_minor = Some(amount_minor);
            ledger.state = DepositState::RefundDue { amount_minor };
            OwnerReturn::Queued
        }
        HeldDepositKind::BalanceAfterOwedRefund => {
            ledger.balance_owed_after_refund = true;
            OwnerReturn::AfterOwedRefund
        }
        HeldDepositKind::BalanceAfterRefund { refunded_minor } => {
            ledger.refunded_minor = refunded_minor;
            ledger.state = DepositState::RefundDue { amount_minor };
            OwnerReturn::Queued
        }
        HeldDepositKind::RefundEndedUnpaid { part_refunded_by_hand: true } | HeldDepositKind::PartRefundedByHand => {
            OwnerReturn::Nothing
        }
        HeldDepositKind::RefundEndedUnpaid { part_refunded_by_hand: false } => {
            ledger.refund_retry = ledger.refund_retry.saturating_add(1);
            OwnerReturn::Retried
        }
    }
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

    fn ledger(state: DepositState) -> DepositLedger {
        DepositLedger { state, captured_minor: None, refunded_minor: 0, balance_owed_after_refund: false, refund_retry: 0, refund_ended_unpaid: None }
    }

    #[test]
    fn the_owners_return_gives_back_whole_and_a_balance_once() {
        let mut due = ledger(DepositState::CaptureDue { amount_minor: 1_000 });
        assert_eq!(owner_return(&mut due), OwnerReturn::Queued);
        assert_eq!(due.state, DepositState::VoidDue);
        assert_eq!(owner_return(&mut due), OwnerReturn::Nothing);
        let mut late = ledger(DepositState::RefundDue { amount_minor: 250 });
        late.captured_minor = Some(1_000);
        assert_eq!(held_of(&late), Some((HeldDepositKind::BalanceAfterOwedRefund, 750)));
        assert_eq!(owner_return(&mut late), OwnerReturn::AfterOwedRefund);
        assert_eq!(owner_return(&mut late), OwnerReturn::Nothing);
        let mut settled = ledger(DepositState::Refunded { amount_minor: 250 });
        settled.captured_minor = Some(1_000);
        assert_eq!(owner_return(&mut settled), OwnerReturn::Queued);
        assert_eq!((settled.state, settled.refunded_minor), (DepositState::RefundDue { amount_minor: 750 }, 250));
        // A refund before the capture was recorded holds no balance.
        assert_eq!(held_of(&ledger(DepositState::Refunded { amount_minor: 250 })), None);
    }

    #[test]
    fn a_refund_ended_unpaid_is_asked_again_once_and_never_when_hand_refunds_cover_a_part() {
        let mut ended = ledger(DepositState::RefundDue { amount_minor: 250 });
        ended.refund_ended_unpaid = Some(RefundEndedUnpaid { retry: 0, part_refunded_by_hand: false, no_keyed_refund: false });
        assert_eq!(owner_return(&mut ended), OwnerReturn::Retried);
        assert_eq!(ended.refund_retry, 1);
        assert_eq!(owner_return(&mut ended), OwnerReturn::Nothing);
        let mut by_hand = ledger(DepositState::RefundDue { amount_minor: 250 });
        by_hand.refund_ended_unpaid = Some(RefundEndedUnpaid { retry: 0, part_refunded_by_hand: true, no_keyed_refund: false });
        assert_eq!(owner_return(&mut by_hand), OwnerReturn::Nothing);
        by_hand.refund_ended_unpaid = Some(RefundEndedUnpaid { retry: 0, part_refunded_by_hand: false, no_keyed_refund: true });
        assert!(held_of(&by_hand).unwrap().0.refund_stuck());
        assert_eq!(owner_return(&mut by_hand), OwnerReturn::Nothing);
    }

    proptest! {
        /// BOOK-I4 for the owner's return: what is owed back with what went back never passes the capture.
        #[test]
        fn the_owners_return_never_owes_more_than_was_captured(
            captured in 0u64..2_000, refunded in 0u64..2_000, owed in 0u64..2_000, settled in proptest::bool::ANY,
        ) {
            let state = if settled { DepositState::Refunded { amount_minor: refunded } } else { DepositState::RefundDue { amount_minor: owed } };
            let mut row = ledger(state);
            row.captured_minor = Some(captured);
            row.refunded_minor = if settled { 0 } else { refunded };
            if let Some((_, amount)) = held_of(&row) {
                let already = if settled { refunded } else { refunded + owed };
                prop_assert!(already + amount <= captured);
            }
        }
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
