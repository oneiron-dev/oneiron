//! What is said when the control app or Modal fails: nothing that is not known, and never a second create.

use crate::bench::Bench;
use crate::service::{Fault, On, WS_A};
use forms_compute::names::{op, words as said};
use forms_compute::rent::*;
use pack_provider_modal::words;
use serde_json::json;

/// Modal refused, and the control app wrote that down: nothing was made, and the key makes nothing later either.
#[test]
fn a_refused_create_is_final_and_named() {
    let mut b = Bench::new();
    b.far.far().of(WS_A).at_its_limit = true;
    let ask = b.up_ask("a box");
    assert_eq!(b.up(&ask), RentState::Requested);
    b.later(60_000);
    b.ticks();
    let word = words::USAGE_LIMIT;
    assert_eq!(b.look_up("a box").state, RentState::Refused { word });
    b.far.far().of(WS_A).at_its_limit = false;
    b.up(&ask);
    b.ticks();
    assert_eq!(
        (b.far.asked(On::Create), b.far.far().of(WS_A).creates),
        (1, 0)
    );
    let word = words::USAGE_LIMIT;
    assert_eq!(b.look_up("a box").state, RentState::Refused { word });
    // The scheduler was told either nothing yet, or what is so.
    let told = b.heard().ups.last().map(|told| told.outcome);
    assert!(
        !matches!(told, Some(UpOutcome::Sent | UpOutcome::DefinitelyUnsent)),
        "{told:?}"
    );
}

/// Each status a create can be answered with, taken or not: no fault makes a second request.
#[test]
fn no_status_of_a_create_makes_a_second_box_or_says_that_none_was_made() {
    let mut b = Bench::new();
    for status in [401, 402, 403, 404, 409, 429, 500] {
        for taken in [false, true] {
            let effect = format!("{status} {taken}");
            let (asked, took) = (b.far.asked(On::Create), b.far.far().of(WS_A).creates);
            let ask = b.up_ask(&effect);
            let fault = match taken {
                true => Fault::TakenThen(status),
                false => Fault::Status(status),
            };
            b.far.far().lay(On::Create, fault);
            assert_eq!(b.up(&ask), RentState::Requested, "{effect}");
            b.later(60_000);
            b.up(&ask);
            let word = |told: &&UpTold| told.create_key == ask.create_key;
            let told = b.heard().ups.iter().find(word).map(|told| told.outcome);
            let nothing = [UpOutcome::DefinitelyUnsent, UpOutcome::RejectedFinal];
            assert!(
                told.is_none_or(|told| !nothing.contains(&told)),
                "{effect}: {told:?}"
            );
            assert_eq!(b.far.asked(On::Create), asked + 1, "{effect}");
            assert_eq!(b.far.far().of(WS_A).creates, took + usize::from(taken));
            let state = b.look_up(&effect).state;
            match taken {
                true => assert!(matches!(state, RentState::Up { .. }), "{effect}: {state:?}"),
                false => {
                    let word = said::NOT_CONFIRMED;
                    assert_eq!(state, RentState::CannotTell { word }, "{effect}");
                }
            }
        }
    }
}

#[test]
fn a_create_whose_reply_is_lost_is_found_by_its_key_and_not_made_again() {
    let mut b = Bench::new();
    let ask = b.up_ask("a box");
    b.far.far().lay(On::Create, Fault::ReplyLost);
    assert_eq!(b.up(&ask), RentState::Requested);
    b.later(120_000);
    b.ticks();
    assert!(matches!(b.look_up("a box").state, RentState::Up { .. }));
    b.up(&ask);
    assert_eq!(b.far.asked(On::Create), 1);

    // Another that never arrived: nothing proves that, and it is not sent again.
    let ask = b.up_ask("another box");
    b.far.far().lay(On::Create, Fault::Dropped);
    b.up(&ask);
    assert_eq!(b.look_up("another box").state, RentState::Requested);
    b.later(120_000);
    b.ticks();
    let word = said::NOT_CONFIRMED;
    assert_eq!(
        b.look_up("another box").state,
        RentState::CannotTell { word }
    );
    b.up(&ask);
    assert_eq!(b.far.asked(On::Create), 2);
}

/// The app wrote the key down and heard nothing of Modal.
#[test]
fn what_the_control_app_itself_does_not_know_stays_in_doubt() {
    let mut b = Bench::new();
    let resource = b.a_box("a box");
    for (said_of_it, state) in [
        (json!({ "state": "asked" }), Some(said::NOT_CONFIRMED)),
        (
            json!({ "id": resource.id, "state": "a new word",
            "tags": { "oneiron-vault": resource.owner_tag, "oneiron-lease": b.label_of("a box") } }),
            Some(said::IN_DOUBT),
        ),
        (json!({ "id": resource.id }), None),
    ] {
        b.far.far().lay(On::OneBox, Fault::Says(said_of_it.clone()));
        let ask = b.look_up_ask("a box");
        let heard = b.ask::<LookupReply>(op::LOOK_UP, &ask);
        match state {
            Some(word) => assert_eq!(heard.unwrap().state, RentState::CannotTell { word }),
            None => assert_eq!(heard, Err(words::UNREADABLE), "{said_of_it}"),
        }
    }
    for (fault, word) in [
        (Fault::Status(401), words::LOGIN_REFUSED),
        (Fault::Status(429), words::UNREADABLE),
        (Fault::Status(500), words::UNREADABLE),
    ] {
        b.far.far().lay(On::OneBox, fault);
        let ask = b.look_up_ask("a box");
        assert_eq!(b.ask::<LookupReply>(op::LOOK_UP, &ask), Err(word));
    }
}
