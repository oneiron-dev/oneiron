//! What is said when AWS refuses, fails or falls silent: nothing that is not known, and never a second create.

use crate::aws::{Fault, On};
use crate::bench::Bench;
use core_gate::meter::Stage;
use forms_compute::names::words as said;
use forms_compute::rent::*;
use pack_provider_aws::words;

/// A refusal reaches the pack without its status or its code, and that the list shows nothing proves nothing, however late.
#[test]
fn a_create_that_is_refused_stays_a_doubt() {
    for (status, code) in [
        (500, "InsufficientInstanceCapacity"),
        (400, "SpotMaxPriceTooLow"),
        (400, "MaxSpotInstanceCountExceeded"),
        (400, "IdempotentParameterMismatch"),
    ] {
        let mut b = Bench::new();
        let ask = b.up_ask("a box");
        b.far.far().lay(On::Create, Fault::Error(status, code));
        assert_eq!(b.up(&ask), RentState::Requested);
        for ms in [700_000, 3_600_000, 24 * 3_600_000] {
            b.later(ms);
            b.ticks();
            let word = said::IN_DOUBT;
            let state = b.look_up("a box").state;
            assert_eq!(state, RentState::CannotTell { word }, "{code} {ms}");
        }
        b.up(&ask);
        assert_eq!(b.far.creates().len(), 1, "{code}");
        assert_ne!(b.stage("a box"), Stage::Accepted, "{code}");
        if status == 400 {
            assert_eq!(b.told().outcome, UpOutcome::NotConfirmed, "{code}");
        }
    }
}

#[test]
fn a_create_that_never_arrived_is_not_sent_again_and_stays_in_doubt() {
    let mut b = Bench::new();
    b.a_box("another box");
    let ask = b.up_ask("a box");
    b.far.far().lay(On::Create, Fault::Dropped);
    b.up(&ask);
    b.later(700_000);
    b.ticks();
    let word = said::IN_DOUBT;
    let in_doubt = RentState::CannotTell { word };
    assert_eq!(b.up(&ask), in_doubt);
    assert_eq!(b.look_up("a box").state, in_doubt);
    assert_eq!(b.stage("a box"), Stage::Unknown);
    assert_eq!((b.far.creates().len(), b.heard().ups.len()), (2, 1));
}

/// EC2 took the create, its reply was lost, and it shows nothing of it for a while: a doubt until it does, and then the one
/// that was made.
#[test]
fn a_create_that_is_shown_late_stays_in_doubt_until_it_is_shown() {
    let mut b = Bench::new();
    let ask = b.up_ask("a box");
    b.far.far().lay(On::Create, Fault::ReplyLost);
    b.far.far().hidden = true;
    b.up(&ask);
    assert_eq!(b.look_up("a box").state, RentState::Requested);
    let word = said::IN_DOUBT;
    for ms in [700_000, 3_600_000] {
        b.later(ms);
        b.ticks();
        let in_doubt = RentState::CannotTell { word: word.clone() };
        assert_eq!(b.look_up("a box").state, in_doubt);
        assert_eq!(b.up(&ask), in_doubt);
        assert_eq!(b.stage("a box"), Stage::Unknown);
        assert!(b.heard().ups.is_empty());
    }
    b.far.far().hidden = false;
    assert!(matches!(b.look_up("a box").state, RentState::Up { .. }));
    assert_eq!(b.far.creates().len(), 1);
}

/// EC2 may not know a new instance yet, by its own id neither: that is no end of it. What ended it shows for an hour.
#[test]
fn a_new_instance_that_is_not_found_is_not_gone() {
    let mut b = Bench::new();
    let resource = b.a_box("a box");
    b.far.far().hidden = true;
    let word = said::IN_DOUBT;
    let in_doubt = RentState::CannotTell { word };
    assert_eq!(b.look_up("a box").state, in_doubt);
    let end = b.down_ask(&resource, DownAction::DeleteBox, "an end");
    assert_eq!(b.down(&end), in_doubt);
    b.later(3_600_000);
    assert!(matches!(b.look_up("a box").state, RentState::Gone { .. }));
}

#[test]
fn a_create_whose_reply_is_lost_is_found_by_its_tag_and_not_made_again() {
    let mut b = Bench::new();
    b.a_box("another box");
    let ask = b.up_ask("a box");
    b.far.far().lay(On::Create, Fault::ReplyLost);
    assert_eq!(b.up(&ask), RentState::Requested);
    b.later(120_000);
    b.ticks();
    let told = b.told();
    assert_eq!(told.create_key, ask.create_key);
    assert_eq!(told.outcome, UpOutcome::Sent);
    assert_eq!(b.stage("a box"), Stage::Accepted);
    let found = b.look_up("a box").state;
    assert!(
        matches!(found, RentState::Up { resource, .. } if Some(&resource) == told.resource.as_ref())
    );
    b.up(&ask);
    assert_eq!(b.far.creates().len(), 2);
    assert_eq!(b.far.far().first().instances.len(), 2);
}

/// The tags of a create are its key: what carries them and has no row here, or another vault's tag, is left alone.
#[test]
fn an_instance_that_somebody_else_tagged_so_is_left_alone() {
    let mut b = Bench::new();
    let resource = b.a_box("another box");
    let ask = b.up_ask("a box");
    let name = b.label_of("a box");
    let lease = "TagSpecification.1.Tag.2.Value".to_owned();
    b.far.far().first().instances[0].asked.insert(lease, name);
    let word = words::NOT_ITS_OWN;
    assert_eq!(b.up(&ask), RentState::Refused { word: word.clone() });
    let end = b.down_ask(&resource, DownAction::DeleteBox, "an end");
    assert_eq!(b.down(&end), RentState::Refused { word: word.clone() });
    let vault = "TagSpecification.1.Tag.1.Value".to_owned();
    let theirs = "vanother".to_owned();
    b.far.far().first().instances[0].asked.insert(vault, theirs);
    assert_eq!(b.look_up("a box").state, RentState::CannotTell { word });
    assert_eq!((b.far.creates().len(), b.far.ended().len()), (1, 0));
}

/// An end whose reply is lost is asked about at the host it went to. One that did not arrive leaves the instance standing,
/// and the next end does what it did not.
#[test]
fn an_end_is_done_when_aws_shows_it() {
    for (fault, arrived) in [
        (Fault::ReplyLost, true),
        (Fault::Dropped, false),
        (Fault::Error(503, "Unavailable"), false),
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
        let asked = b.far.ends[0].seen();
        assert!(asked.iter().any(|seen| seen.method == "GET"), "{fault:?}");
        let again = b.down_ask(&resource, DownAction::DeleteBox, "another end");
        b.down(&again);
        let state = b.look_up("a box").state;
        assert!(matches!(state, RentState::Gone { .. }), "{fault:?}");
    }
}
