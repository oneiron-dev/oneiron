//! THE MONEY PATH IS CLOSED UNTIL G58: the doors of the close. A paid event type is refused before any operation of
//! the port `booking.payment` is called: the test filler counts EVERY call of its body, and the count stays 0.
//!
//! The doors of the deposit itself left the build with the close, because each began with a published page that
//! offers a paid event type, which the page's put now refuses: the checkout, the capture and the lost answer of a
//! refund; the void at a lease's end; the ceiling a visitor's move sets; the one owed amount in both orders of two
//! cancels; the erase of an event and of a page with a deposit. The run that opens the path brings them back.

use super::*;
use pack_booking::deposit_terms::{DepositRefundRule, DepositTerms};

/// The terms of the tests with a deposit of 5,000 in `eur`.
fn paid(key: &str) -> EventType {
    let mut paid = terms(key);
    paid.deposit = Some(DepositTerms { amount_minor: 5_000, currency: "eur".to_owned(), refund: DepositRefundRule { full_refund_notice_secs: DAY, late_cancel_refund_percent: 50 } });
    paid
}

fn offering(key: &str, event_type: Id) -> PagePut {
    PagePut { terms: PageTerms { key: key.to_owned(), display_name: "Paid".to_owned(), event_types: vec![event_type], invite_from: None } }
}
