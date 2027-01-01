//! What is said when Agent37 refuses, fails or falls silent: nothing that is not known, and never a second create.

use crate::agent37::{Fault, On};
use crate::bench::Bench;
use forms_compute::names::words as said;
use forms_compute::rent::*;
use pack_provider_agent37::words;

/// A refusal reaches the pack without its status: that nothing was made is proved by the whole list, some time later.
#[test]
fn a_create_that_is_refused_is_a_doubt_until_the_list_settles_it() {
    for (status, code) in [
        (402, "insufficient_balance"),
        (422, "memory_limit"),
        (409, "conflict"),
    ] {
        let mut b = Bench::new();
        let ask = b.up_ask("a box");
        b.far.far().lay(On::Create, Fault::Error(status, code));
        assert_eq!(b.up(&ask), RentState::Requested);
        let told = b.told();
        assert_eq!(
            (told.outcome, told.resource),
            (UpOutcome::NotConfirmed, None),
            "{code}"
        );
        let word = said::IN_DOUBT;
        assert_eq!(b.look_up("a box").state, RentState::CannotTell { word });
        b.later(600_000);
        assert_eq!(b.look_up("a box").state, RentState::NeverCreated, "{code}");
        b.up(&ask);
        assert_eq!((b.far.creates().len(), b.far.far().made), (1, 0), "{code}");
        // An instance that was made could be gone by itself by now: that nothing was made is proved no more.
        b.later(3_600_000);
        let late = b.look_up("a box").state;
        assert!(matches!(
            late,
            RentState::Gone {
                billed_ms: None,
                ..
            }
        ));
    }
}

/// The question after it shows every instance, and this one is found by its name, whether labels are shown or not.
#[test]
fn a_create_whose_reply_is_lost_is_found_by_its_name_and_not_made_again() {
    for shows_labels in [true, false] {
        let mut b = Bench::new();
        b.far.far().shows_labels = shows_labels;
        b.a_box("another box");
        let ask = b.up_ask("a box");
        b.far.far().lay(On::Create, Fault::ReplyLost);
        assert_eq!(b.up(&ask), RentState::Requested);
        b.later(120_000);
        b.ticks();
        let told = b.told();
        assert_eq!(told.create_key, ask.create_key);
        assert_eq!(told.outcome, UpOutcome::Sent);
        let resource = told.resource.expect("the instance");
        let found = b.look_up("a box").state;
        assert!(matches!(found, RentState::Up { resource: up, .. } if up == resource));
        b.up(&ask);
        assert_eq!((b.far.creates().len(), b.far.far().made), (2, 2));
        let end = b.down_ask(&resource, DownAction::DeleteBox, "an end");
        assert!(matches!(b.down(&end), RentState::Stopping { .. }));
        assert_eq!(b.far.far().first().instances.len(), 1);
    }
}

#[test]
fn a_create_that_never_arrived_is_not_sent_again() {
    let mut b = Bench::new();
    let ask = b.up_ask("a box");
    b.far.far().lay(On::Create, Fault::Dropped);
    b.up(&ask);
    b.later(120_000);
    b.ticks();
    let told = b.told();
    assert_eq!(
        (told.outcome, told.resource),
        (UpOutcome::NotConfirmed, None)
    );
    b.up(&ask);
    assert_eq!((b.far.creates().len(), b.far.far().made), (1, 0));
    b.later(600_000);
    assert_eq!(b.look_up("a box").state, RentState::NeverCreated);
}

/// An instance of this name that no row here knows is not taken up, and one of another tag is not this vault's.
#[test]
fn an_instance_that_somebody_else_named_so_is_left_alone() {
    let mut b = Bench::new();
    let ask = b.up_ask("a box");
    let name = b.label_of("a box");
    b.far.far().stands("theirs", "running", 1.into());
    b.far.far().first().instances.get_mut("theirs").unwrap()["name"] = name.into();
    let word = words::NOT_ITS_OWN;
    assert_eq!(b.up(&ask), RentState::Refused { word });
    let word = said::UNKNOWN_RESOURCE;
    assert_eq!(b.look_up("a box").state, RentState::CannotTell { word });
    assert_eq!(b.far.creates().len(), 0);

    let resource = b.a_box("another box");
    let mut far = b.far.far();
    let one = far.first().instances.get_mut(&resource.id).unwrap();
    one["labels"]["oneiron-vault"] = "vanother".into();
    drop(far);
    let word = words::NOT_ITS_OWN;
    let refused = RentState::Refused { word };
    assert_eq!(b.look_up("another box").state, refused);
    let end = b.down_ask(&resource, DownAction::DeleteBox, "an end");
    assert_eq!(b.down(&end), refused);
}

#[test]
fn a_list_that_is_not_whole_proves_nothing_and_makes_nothing() {
    let mut b = Bench::new();
    let ask = b.up_ask("a box");
    let word = said::PARTIAL_READING;
    b.far.far().lay(On::List, Fault::More);
    assert_eq!(b.up(&ask), RentState::Refused { word: word.clone() });
    b.far.far().lay(On::List, Fault::More);
    let seen = b.look_up("a box");
    assert_eq!(
        (seen.whole, seen.state),
        (false, RentState::CannotTell { word })
    );
    b.far.far().lay(On::List, Fault::More);
    let page = b.meter("");
    assert!(!page.whole && page.quota.is_empty());
    assert_eq!(b.far.creates().len(), 0);
}

/// An end whose reply is lost is asked about. One that did not arrive leaves the instance standing, and the next end
/// does what it did not.
#[test]
fn an_end_is_done_when_agent37_shows_it() {
    for (fault, arrived) in [
        (Fault::ReplyLost, true),
        (Fault::Dropped, false),
        (Fault::Error(503, "unavailable"), false),
    ] {
        let mut b = Bench::new();
        let resource = b.a_box("a box");
        b.far.far().lay(On::End, fault);
        let end = b.down_ask(&resource, DownAction::DeleteBox, "an end");
        assert!(matches!(b.down(&end), RentState::Stopping { .. }));
        b.later(120_000);
        b.ticks();
        let gone = matches!(b.look_up("a box").state, RentState::Gone { .. });
        assert_eq!(gone, arrived, "{fault:?}");
        let again = b.down_ask(&resource, DownAction::DeleteBox, "another end");
        b.down(&again);
        let state = b.look_up("a box").state;
        assert!(matches!(state, RentState::Gone { .. }), "{fault:?}");
    }
}
