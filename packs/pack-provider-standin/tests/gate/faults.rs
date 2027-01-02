//! What is said when the service fails: nothing that is not known, and never a second create.

use crate::bench::Bench;
use crate::service::{Fault, On};
use forms_compute::names::{op, words as said};
use forms_compute::rent::*;
use pack_provider_standin::words;

/// Each status a create can be answered with, taken by the service or not. The scheduler is never told that nothing
/// was made where a box stands, and no fault makes a second request.
#[test]
fn no_status_of_a_create_makes_a_second_box_or_hides_the_first() {
    let mut b = Bench::new();
    for status in [401, 402, 403, 404, 409, 429, 500] {
        for taken in [false, true] {
            let effect = format!("{status} {taken}");
            let (asked, took) = (b.far.asked(On::Create), b.far.far().took(On::Create));
            let fault = if taken {
                Fault::TakenThen(status)
            } else {
                Fault::Status(status)
            };
            let ask = b.up_ask(&effect);
            b.far.far().lay(On::Create, fault);
            assert_eq!(b.up(&ask), RentState::Requested, "{effect}");
            // The word on it, when there is one: with no proof either way the core says nothing.
            let word = |told: &&UpTold| told.create_key == ask.create_key;
            let told = b.heard().ups.iter().find(word).map(|told| told.outcome);
            let known = taken && [404, 500].contains(&status);
            let expected = match status {
                404 | 500 => known.then_some(UpOutcome::Sent),
                _ => Some(UpOutcome::NotConfirmed),
            };
            assert_eq!(told, expected, "{effect}");
            b.later(60_000);
            b.up(&ask);
            assert_eq!(b.far.asked(On::Create), asked + 1, "{effect}");
            assert_eq!(
                b.far.far().took(On::Create),
                took + usize::from(taken),
                "{effect}"
            );
            let state = b.look_up(&effect).state;
            match taken {
                true => assert!(matches!(state, RentState::Up { .. }), "{effect}: {state:?}"),
                false => assert_eq!(state, RentState::NeverCreated, "{effect}"),
            }
        }
    }
}

/// A lost reply: the box is found by its name, and the word on the create names it.
#[test]
fn a_create_whose_reply_is_lost_is_found_and_not_made_again() {
    let mut b = Bench::new();
    let ask = b.up_ask("a box");
    b.far.far().lay(On::Create, Fault::ReplyLost);
    assert_eq!(b.up(&ask), RentState::Requested);
    b.later(120_000);
    b.ticks();
    assert_eq!(
        (b.far.asked(On::Create), b.far.far().took(On::Create)),
        (1, 1)
    );
    assert!(matches!(b.look_up("a box").state, RentState::Up { .. }));
    b.up(&ask);
    assert_eq!(b.far.asked(On::Create), 1);
    assert_ne!(b.told().outcome, UpOutcome::DefinitelyUnsent);
}

/// A connection that closed before the service took the create: nobody can tell, until the service says "never".
#[test]
fn a_create_that_never_arrived_is_never_created_only_on_the_services_word() {
    let mut b = Bench::new();
    let ask = b.up_ask("a box");
    b.far.far().lay(On::Create, Fault::Dropped);
    b.up(&ask);
    b.later(120_000);
    b.ticks();
    assert_eq!(
        (b.far.asked(On::Create), b.far.far().took(On::Create)),
        (1, 0)
    );
    assert_eq!(b.look_up("a box").state, RentState::NeverCreated);
    b.up(&ask);
    assert_eq!(b.far.asked(On::Create), 1);
}

#[test]
fn a_refusal_in_so_many_words_is_final() {
    let mut b = Bench::new();
    let ask = b.up_ask("a box");
    b.far.far().lay(On::Create, Fault::Refuses);
    b.up(&ask);
    let told = b.told();
    assert_eq!(
        (told.outcome, told.resource),
        (UpOutcome::RejectedFinal, None)
    );
    let word = words::PROVIDER_REFUSED;
    assert_eq!(told.word.as_ref(), Some(&word));
    assert_eq!(b.up(&ask), RentState::Refused { word });
    assert_eq!(b.far.asked(On::Create), 1);
}

/// A listing that is not whole, or that fails, proves no absence.
#[test]
fn a_listing_that_is_not_whole_proves_nothing() {
    let mut b = Bench::new();
    b.a_box("a box");
    b.far.far().lay(On::List, Fault::Partial);
    let seen = b.look_up("a box");
    let word = said::PARTIAL_READING;
    assert_eq!(
        (seen.whole, seen.state),
        (false, RentState::CannotTell { word })
    );
    for (status, word) in [
        (401, words::LOGIN_REFUSED),
        (403, words::LOGIN_REFUSED),
        (429, words::UNREADABLE),
        (500, words::UNREADABLE),
    ] {
        b.far.far().lay(On::Quote, Fault::Status(status));
        let ask = b.quote_ask();
        assert_eq!(b.ask::<QuoteReply>(op::QUOTE, &ask), Err(word), "{status}");
    }
}

/// An end whose reply is lost is asked about, and a box that stands is not called gone.
#[test]
fn an_end_whose_reply_is_lost_ends_the_box_once() {
    let mut b = Bench::new();
    let resource = b.a_box("a box");
    b.far.far().lay(On::End, Fault::Status(500));
    let first = b.down_ask(&resource, DownAction::DeleteBox, "an end");
    assert!(matches!(b.down(&first), RentState::Stopping { .. }));
    assert!(matches!(b.look_up("a box").state, RentState::Up { .. }));

    b.far.far().lay(On::End, Fault::ReplyLost);
    let second = b.down_ask(&resource, DownAction::DeleteBox, "another end");
    b.down(&second);
    b.later(120_000);
    b.ticks();
    assert_eq!(b.far.far().took(On::End), 1);
    assert!(matches!(b.look_up("a box").state, RentState::Gone { .. }));
}
