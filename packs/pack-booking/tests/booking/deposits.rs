//! THE MONEY PATH IS CLOSED UNTIL G58: the doors of the close. A paid event type is refused before any operation of
//! the port `booking.payment` is called: the test filler counts EVERY call of its body, and the count stays 0.
//!
//! The doors of the deposit itself left the build with the close, because each began with a published page that
//! offers a paid event type, which the page's put now refuses: the checkout, the capture and the lost answer of a
//! refund; the void at a lease's end; the ceiling a visitor's move sets; the one owed amount in both orders of two
//! cancels; the erase of an event and of a page with a deposit. The run that opens the path brings them back.

use super::teller;
use super::*;
use pack_booking::deposit_terms::{DepositRefundRule, DepositTerms};
use pack_booking::forms::{CheckoutAsk, DepositReturnAsk, Filler};
use pack_booking::{jobs, kinds, words};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

/// A vault with calendar, the test filler of `booking.payment` and this pack, and the count of the filler's calls.
fn vault_with_a_filler() -> (Vault, Arc<AtomicU32>) {
    let calls = Arc::new(AtomicU32::new(0));
    let build = Build::default().with_pack(pack_calendar::declaration(), pack_calendar::body()).with_pack(teller::declaration(), teller::body(calls.clone())).with_pack(declaration(), pack_booking::body());
    let mut vault = Vault::open(build);
    vault.install(&pack_calendar::declaration());
    vault.install(&teller::declaration());
    vault.install(&declaration());
    (vault, calls)
}

/// The terms of the tests with a deposit of 5,000 in `eur`.
fn paid(key: &str) -> EventType {
    let mut paid = terms(key);
    paid.deposit = Some(DepositTerms { amount_minor: 5_000, currency: "eur".to_owned(), refund: DepositRefundRule { full_refund_notice_secs: DAY, late_cancel_refund_percent: 50 } });
    paid
}

fn offering(key: &str, event_type: Id) -> PagePut {
    PagePut { terms: PageTerms { key: key.to_owned(), display_name: "Paid".to_owned(), event_types: vec![event_type], invite_from: None } }
}

/// The close at the page: at its put, at its publish, and at a press on a published page whose type turns paid.
#[test]
fn a_page_that_offers_a_paid_event_type_is_refused_at_its_put_and_at_its_publish_with_deposit_not_offered_a_type_that_turns_paid_after_the_publish_is_not_offered_and_the_payment_filler_is_never_called() {
    let (mut vault, calls) = vault_with_a_filler();
    // At the put: the page offers a paid type.
    let paid_type = event_type(&mut vault, &paid("paid-hour"));
    assert_eq!(refusal_word(vault.owner_answer(verbs::PAGE_PUT, &offering("paid-door", paid_type), home())), words::DEPOSIT_NOT_OFFERED.as_str(), "at the put");
    // At the publish: the page was put while its type was free, and the type asks a deposit since.
    let later = event_type(&mut vault, &terms("later-paid"));
    let stored: PageStored = vault.owner(verbs::PAGE_PUT, &offering("later-door", later), home());
    assert_eq!(event_type(&mut vault, &paid("later-paid")), later, "the same event type, now with a deposit");
    assert_eq!(refusal_word(vault.owner_answer(verbs::PAGE_PUBLISH, &PageRef { page: stored.page }, home())), words::DEPOSIT_NOT_OFFERED.as_str(), "at the publish");
    // At a press: a page published while its type was free; the type turns paid; it is not offered, held or read.
    let page = published_page(&mut vault);
    let nine = tomorrow(&vault) + 9 * HOUR;
    assert_eq!(event_type(&mut vault, &paid("intro")), page.event_type);
    assert_eq!(refusal_word(vault.owner_answer(verbs::HOLD, &hold_ask(&page, "ada", nine), home())), words::INVALID_EVENT_TYPE.as_str(), "the type changed since the publish");
    assert_eq!(refusal_word(vault.owner_answer(verbs::PAGE_PUBLISH, &PageRef { page: page.page }, home())), words::DEPOSIT_NOT_OFFERED.as_str(), "and the page is not published again with it");
    assert_eq!(own_rows(&mut vault).iter().filter(|(_, row)| row.kind == kinds::HOLD || row.kind == kinds::DEPOSIT).count(), 0, "no hold and no deposit was written");
    assert_eq!(calls.load(Ordering::SeqCst), 0, "no operation of booking.payment was called");
}

/// The close at the money's own verbs and jobs.
#[test]
fn the_checkout_the_owners_return_and_the_naming_of_a_filler_answer_deposit_not_offered_the_deposits_settle_job_fires_and_writes_nothing_and_the_payment_filler_is_never_called() {
    let (mut vault, calls) = vault_with_a_filler();
    assert_eq!(refusal_word(vault.owner_answer(verbs::PAYMENT_FILLER_SET, &Filler { pack: teller::PACK }, home())), words::DEPOSIT_NOT_OFFERED.as_str(), "the naming of a filler");
    let page = published_page(&mut vault);
    let nine = tomorrow(&vault) + 9 * HOUR;
    let held = hold(&mut vault, &page, "ada", nine);
    let checkout = CheckoutAsk { page: page.page, page_token: page.token.clone(), hold_token: held.hold_token.clone(), session: session("ada") };
    assert_eq!(refusal_word(vault.owner_answer(verbs::CHECKOUT_OPEN, &checkout, home())), words::DEPOSIT_NOT_OFFERED.as_str(), "the checkout");
    let event = confirm(&mut vault, &page, "ada", &held, nine).booking.expect("a free type books as before");
    assert_eq!(refusal_word(vault.owner_answer(verbs::DEPOSIT_RETURN, &DepositReturnAsk { booking: event }, home())), words::DEPOSIT_NOT_OFFERED.as_str(), "the Owner's return");
    // The settle job fires at its cadence (a minute) and finds nothing.
    let mut fired = vault.tick_after(61_000).receipts;
    fired.extend(vault.ticks(3));
    assert!(fired.iter().any(|receipt| receipt.verb == jobs::DEPOSIT_SETTLE), "the settle job fired: {:?}", fired.iter().map(|receipt| receipt.verb.as_str().to_owned()).collect::<Vec<_>>());
    assert_eq!(own_rows(&mut vault).iter().filter(|(_, row)| row.kind == kinds::DEPOSIT || row.kind == kinds::PAYMENT_FILLER).count(), 0, "no deposit and no filler row");
    assert_eq!(calls.load(Ordering::SeqCst), 0, "no operation of booking.payment was called");
}
