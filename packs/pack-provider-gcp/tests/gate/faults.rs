//! What is said when Google refuses, fails or falls silent: nothing that is not known, and never a second create.

use crate::bench::Bench;
use crate::google::{Fault, On};
use core_gate::meter::Stage;
use forms_compute::names::{op, words as said};
use forms_compute::rent::*;
use pack_provider_gcp::words;

/// A refusal reaches the pack without its status, and that Google shows nothing proves nothing, however late.
#[test]
fn a_name_that_stands_and_a_spent_quota_stay_doubts() {
    for (status, reason) in [
        (409, "alreadyExists"),
        (403, "quotaExceeded"),
        (429, "rateLimitExceeded"),
    ] {
        let mut b = Bench::new();
        let ask = b.up_ask("a box");
        b.far.far().lay(On::Create, Fault::Error(status, reason));
        assert_eq!(b.up(&ask), RentState::Requested);
        let told = b.told();
        assert_eq!(
            (told.outcome, told.resource),
            (UpOutcome::NotConfirmed, None),
            "{reason}"
        );
        let word = said::IN_DOUBT;
        assert_eq!(
            b.look_up("a box").state,
            RentState::CannotTell { word },
            "{reason}"
        );
        assert_ne!(b.stage("a box"), Stage::Accepted, "{reason}");
        b.later(24 * 3_600_000);
        let word = said::IN_DOUBT;
        assert_eq!(
            b.look_up("a box").state,
            RentState::CannotTell { word },
            "{reason}"
        );
        b.up(&ask);
        assert_eq!(b.far.creates().len(), 1, "{reason}");
    }
}

/// Google took the create, and its operation ended in an error: that is its last word.
#[test]
fn an_operation_that_failed_made_nothing() {
    for (code, word) in [
        ("QUOTA_EXCEEDED", words::QUOTA),
        ("ZONE_RESOURCE_POOL_EXHAUSTED", words::PROVIDER_REFUSED),
    ] {
        let mut b = Bench::new();
        let ask = b.up_ask("a box");
        b.far.far().lay(On::Create, Fault::Fails(code));
        b.up(&ask);
        let told = b.told();
        assert_eq!(told.outcome, UpOutcome::RejectedFinal);
        assert_eq!((told.word.as_ref(), told.resource), (Some(&word), None));
        assert_eq!(b.look_up("a box").state, RentState::Refused { word });
    }
}

#[test]
fn a_create_whose_reply_is_lost_is_found_and_not_made_again() {
    let mut b = Bench::new();
    let ask = b.up_ask("a box");
    b.far.far().lay(On::Create, Fault::ReplyLost);
    assert_eq!(b.up(&ask), RentState::Requested);
    b.later(120_000);
    b.ticks();
    let told = b.told();
    assert_eq!(told.outcome, UpOutcome::Sent);
    assert_eq!(b.stage("a box"), Stage::Accepted);
    let found = b.look_up("a box").state;
    assert!(
        matches!(found, RentState::Up { resource, .. } if Some(&resource) == told.resource.as_ref())
    );
    b.up(&ask);
    assert_eq!(
        (b.far.creates().len(), b.far.far().first().machines.len()),
        (1, 1)
    );
}

#[test]
fn a_create_that_never_arrived_is_not_sent_again_and_stays_in_doubt() {
    let mut b = Bench::new();
    let ask = b.up_ask("a box");
    b.far.far().lay(On::Create, Fault::Dropped);
    b.up(&ask);
    b.later(600_000);
    b.ticks();
    b.up(&ask);
    assert_eq!(b.stage("a box"), Stage::Unknown);
    assert_eq!(
        (b.far.creates().len(), b.far.far().first().machines.len()),
        (1, 0)
    );
    let word = said::IN_DOUBT;
    assert_eq!(b.look_up("a box").state, RentState::CannotTell { word });
}

/// Google took the create, its reply was lost, and for a day it shows nothing of it. An empty page is no word on it: the
/// money stays held, nobody is told that nothing was made, and no second one is sent.
#[test]
fn a_create_that_is_shown_late_stays_in_doubt_until_it_is_shown() {
    let mut b = Bench::new();
    let ask = b.up_ask("a box");
    b.far.far().lay(On::Create, Fault::ReplyLost);
    b.far.far().hidden = true;
    assert_eq!(b.up(&ask), RentState::Requested);
    let word = said::IN_DOUBT;
    for ms in [700_000, 3_600_000, 24 * 3_600_000] {
        b.later(ms);
        b.ticks();
        let in_doubt = RentState::CannotTell { word: word.clone() };
        assert_eq!(b.look_up("a box").state, in_doubt);
        assert_eq!(b.up(&ask), in_doubt);
        assert_eq!(b.stage("a box"), Stage::Unknown);
        assert!(b.heard().ups.is_empty());
    }
    assert_eq!(b.far.creates().len(), 1);
}

/// It is shown while its run still lasts: by both its tags, and the money is then accepted.
#[test]
fn a_create_that_is_shown_late_is_then_known() {
    let mut b = Bench::new();
    let ask = b.up_ask("a box");
    b.far.far().lay(On::Create, Fault::ReplyLost);
    b.far.far().hidden = true;
    b.up(&ask);
    b.later(60_000);
    b.ticks();
    assert_eq!(b.look_up("a box").state, RentState::Requested);
    assert_eq!(b.stage("a box"), Stage::Unknown);
    b.far.far().hidden = false;
    b.later(60_000);
    b.ticks();
    assert!(matches!(b.look_up("a box").state, RentState::Up { .. }));
    b.later(300_000);
    b.ticks();
    assert_eq!(b.stage("a box"), Stage::Accepted);
    assert_eq!(b.told().outcome, UpOutcome::Sent);
    assert_eq!(b.far.creates().len(), 1);
}

/// A machine of this name that no row here knows is not taken up.
#[test]
fn a_machine_that_somebody_else_named_so_is_left_alone() {
    let mut b = Bench::new();
    b.a_box("another");
    let ask = b.up_ask("a box");
    let (name, other) = (b.label_of("a box"), b.label_of("another"));
    let mut far = b.far.far();
    let mut stands = far.first().machines[&other].clone();
    (stands["name"], stands["labels"]) = (name.clone().into(), crate::google::theirs());
    far.first().machines.insert(name, stands);
    drop(far);
    let word = words::NOT_ITS_OWN;
    assert_eq!(b.up(&ask), RentState::Refused { word: word.clone() });
    assert_eq!(b.look_up("a box").state, RentState::CannotTell { word });
    assert_eq!(b.far.creates().len(), 1);
}

/// A zone that did not answer may hold what is not shown.
#[test]
fn a_listing_that_is_not_whole_proves_nothing() {
    let mut b = Bench::new();
    b.a_box("a box");
    b.far.far().lay(On::Find, Fault::Partial);
    let seen = b.look_up("a box");
    let word = said::PARTIAL_READING;
    assert_eq!(
        (seen.whole, seen.state),
        (false, RentState::CannotTell { word })
    );
    b.far.far().lay(On::Machines, Fault::Partial);
    assert!(!b.meter("").whole);
    for (status, word) in [
        (401, words::LOGIN_REFUSED),
        (403, words::LOGIN_REFUSED),
        (500, words::UNREADABLE),
    ] {
        b.far.far().lay(On::Find, Fault::Error(status, "a fault"));
        if status == 401 {
            // A login that is refused is renewed once, and the read asked again.
            b.far.far().lay(On::Find, Fault::Error(status, "a fault"));
        }
        let ask = b.look_up_ask("a box");
        let seen = b.ask::<LookupReply>(op::LOOK_UP, &ask);
        assert_eq!(seen, Err(word), "{status}");
    }
}

/// An end whose reply is lost is asked about. One that did not arrive leaves the machine standing, and is never said to
/// have ended it: the next end does.
#[test]
fn an_end_is_done_when_google_shows_it() {
    for (fault, arrived) in [
        (Fault::ReplyLost, true),
        (Fault::Dropped, false),
        (Fault::Error(503, "backendError"), false),
    ] {
        let mut b = Bench::new();
        let resource = b.a_box("a box");
        b.far.far().lay(On::End, fault);
        let end = b.down_ask(&resource, DownAction::DeleteBox, "an end");
        assert!(matches!(b.down(&end), RentState::Stopping { .. }));
        b.later(120_000);
        b.ticks();
        let state = b.look_up("a box").state;
        assert_eq!(
            matches!(state, RentState::Gone { .. }),
            arrived,
            "{fault:?}"
        );
        assert_eq!(matches!(state, RentState::Up { .. }), !arrived, "{fault:?}");
        let again = b.down_ask(&resource, DownAction::DeleteBox, "another end");
        b.down(&again);
        let state = b.look_up("a box").state;
        assert!(matches!(state, RentState::Gone { .. }), "{fault:?}");
    }
}
