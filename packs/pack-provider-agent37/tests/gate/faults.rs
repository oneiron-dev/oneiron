//! What is said when Agent37 refuses, fails or falls silent: nothing that is not known, and never a second create.

use crate::agent37::{Fault, On};
use crate::bench::Bench;
use core_gate::meter::Stage;
use forms_compute::names::{op, words as said};
use forms_compute::rent::*;
use pack_provider_agent37::words;

/// A refusal reaches the pack without its status, and that the list shows nothing proves nothing, however late.
#[test]
fn a_create_that_is_refused_stays_a_doubt() {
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
        for ms in [0, 600_000, 3_600_000, 24 * 3_600_000] {
            b.later(ms);
            let word = said::IN_DOUBT;
            let state = b.look_up("a box").state;
            assert_eq!(state, RentState::CannotTell { word }, "{code} {ms}");
        }
        assert_ne!(b.stage("a box"), Stage::Accepted, "{code}");
        b.up(&ask);
        assert_eq!((b.far.creates().len(), b.far.far().made), (1, 0), "{code}");
    }
}

/// The list after it shows every instance and not which one is this create's, so the core is told nothing by it. A look-up
/// finds the one by both its labels; where no label is shown a name alone is nobody's proof.
#[test]
fn a_create_whose_reply_is_lost_is_found_by_its_labels_and_not_made_again() {
    for shows_labels in [true, false] {
        let mut b = Bench::new();
        b.far.far().shows_labels = shows_labels;
        b.a_box("another box");
        let ask = b.up_ask("a box");
        b.far.far().lay(On::Create, Fault::ReplyLost);
        assert_eq!(b.up(&ask), RentState::Requested);
        b.later(120_000);
        b.ticks();
        assert_eq!(b.heard().ups.len(), 1);
        assert_eq!(b.stage("a box"), Stage::Unknown);
        let found = b.look_up("a box").state;
        b.up(&ask);
        assert_eq!((b.far.creates().len(), b.far.far().made), (2, 2));
        let RentState::Up { resource, .. } = found else {
            let word = words::NOT_ITS_OWN;
            assert_eq!(found, RentState::CannotTell { word });
            assert!(!shows_labels);
            continue;
        };
        assert!(shows_labels);
        assert_eq!(resource.original_effect, ask.effect);
        let end = b.down_ask(&resource, DownAction::DeleteBox, "an end");
        assert!(matches!(b.down(&end), RentState::Stopping { .. }));
        assert_eq!(b.far.far().first().instances.len(), 1);
    }
}

/// An instance that shows no label is known by the id its own create was answered with, and by no other one's.
#[test]
fn an_instance_with_no_labels_is_known_by_the_id_of_its_create() {
    let mut b = Bench::new();
    b.far.far().shows_labels = false;
    let (one, other) = (b.a_box("a box"), b.a_box("another box"));
    let found = b.look_up("a box").state;
    assert!(matches!(found, RentState::Up { resource, .. } if resource == one));
    let crossed = ResourceRef {
        id: other.id.clone(),
        incarnation: other.id.clone(),
        ..one.clone()
    };
    let unpaid = ResourceRef {
        original_effect: other.original_effect,
        ..one.clone()
    };
    for strange in [crossed, unpaid] {
        let end = b.down_ask(&strange, DownAction::DeleteBox, "a wrong end");
        let word = words::NOT_ITS_OWN;
        assert_eq!(b.down(&end), RentState::Refused { word });
        let mut ask = b.look_up_ask("a box");
        ask.resource = Some(strange);
        let seen: LookupReply = b.ask(op::LOOK_UP, &ask).unwrap();
        let word = said::UNKNOWN_RESOURCE;
        assert_eq!(seen.state, RentState::CannotTell { word });
    }
    let end = b.down_ask(&one, DownAction::DeleteBox, "an end");
    assert!(matches!(b.down(&end), RentState::Stopping { .. }));
    assert!(b.far.far().first().instances.contains_key(&other.id));
    assert!(matches!(b.look_up("a box").state, RentState::Gone { .. }));
}

#[test]
fn a_create_that_never_arrived_is_not_sent_again_and_stays_in_doubt() {
    let mut b = Bench::new();
    // One box of this account alone in the list is no proof of another create.
    b.a_box("another box");
    let ask = b.up_ask("a box");
    b.far.far().lay(On::Create, Fault::Dropped);
    b.up(&ask);
    for ms in [120_000, 600_000, 24 * 3_600_000] {
        b.later(ms);
        b.ticks();
        b.up(&ask);
        assert_eq!(b.stage("a box"), Stage::Unknown);
    }
    assert_eq!(b.heard().ups.len(), 1);
    assert_eq!((b.far.creates().len(), b.far.far().made), (2, 1));
    let word = said::IN_DOUBT;
    assert_eq!(b.look_up("a box").state, RentState::CannotTell { word });
}

/// It was taken, its reply was lost, and the list shows it late: a doubt until then, and then the one that was made.
#[test]
fn a_create_that_is_shown_late_stays_in_doubt_until_it_is_shown() {
    let mut b = Bench::new();
    let ask = b.up_ask("a box");
    b.far.far().lay(On::Create, Fault::ReplyLost);
    b.far.far().hidden = true;
    b.up(&ask);
    b.far
        .far()
        .first()
        .instances
        .values_mut()
        .for_each(|one| one["busy"] = true.into());
    assert_eq!(b.look_up("a box").state, RentState::Requested);
    let word = said::IN_DOUBT;
    for ms in [700_000, 3_600_000, 24 * 3_600_000] {
        b.later(ms);
        b.ticks();
        let in_doubt = RentState::CannotTell { word: word.clone() };
        assert_eq!(b.look_up("a box").state, in_doubt);
        assert_eq!(b.up(&ask), in_doubt);
        assert_eq!(b.stage("a box"), Stage::Unknown);
    }
    b.far.far().hidden = false;
    assert!(matches!(b.look_up("a box").state, RentState::Up { .. }));
    assert_eq!(b.far.creates().len(), 1);
}

/// A list may leave out what stands: an instance whose id is known is gone on Agent37's word about that id alone.
#[test]
fn an_instance_the_list_leaves_out_is_not_gone() {
    let mut b = Bench::new();
    let resource = b.a_box("a box");
    b.far.far().hidden = true;
    let word = said::IN_DOUBT;
    assert_eq!(b.look_up("a box").state, RentState::CannotTell { word });
    b.far.far().first().instances.remove(&resource.id);
    assert!(matches!(b.look_up("a box").state, RentState::Gone { .. }));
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
    let word = words::NOT_ITS_OWN;
    assert_eq!(b.look_up("a box").state, RentState::CannotTell { word });
    assert_eq!(b.far.creates().len(), 0);

    let resource = b.a_box("another box");
    let mut far = b.far.far();
    let one = far.first().instances.get_mut(&resource.id).unwrap();
    one["labels"]["oneiron-vault"] = "vanother".into();
    drop(far);
    let word = words::NOT_ITS_OWN;
    let state = b.look_up("another box").state;
    assert_eq!(state, RentState::CannotTell { word: word.clone() });
    let end = b.down_ask(&resource, DownAction::DeleteBox, "an end");
    assert_eq!(b.down(&end), RentState::Refused { word });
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
