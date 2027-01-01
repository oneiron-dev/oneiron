//! What is said when AWS refuses, fails or falls silent: nothing that is not known, and never a second create.

use crate::aws::{Fault, On};
use crate::bench::Bench;
use forms_compute::names::words as said;
use forms_compute::rent::*;
use pack_provider_aws::words;

/// A refusal reaches the pack without its status or its code: that nothing was made is proved by EC2's own list, later.
#[test]
fn a_create_that_is_refused_is_a_doubt_until_the_list_settles_it() {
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
        b.later(120_000);
        b.ticks();
        let word = said::IN_DOUBT;
        assert_eq!(
            b.look_up("a box").state,
            RentState::CannotTell { word },
            "{code}"
        );
        b.up(&ask);
        assert_eq!(b.far.creates().len(), 1, "{code}");
        assert!(b.far.far().first().instances.is_empty());
        if status == 400 {
            assert_eq!(b.told().outcome, UpOutcome::NotConfirmed, "{code}");
            b.later(600_000);
            assert_eq!(b.look_up("a box").state, RentState::NeverCreated, "{code}");
        }
    }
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
    assert_eq!(b.look_up("a box").state, RentState::Refused { word });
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
