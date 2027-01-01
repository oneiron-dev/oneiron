//! What is said when Daytona fails: nothing that is not known, and never a second create.

use crate::bench::Bench;
use crate::service::{Fault, ORG_A, On};
use forms_compute::names::{op, words as said};
use forms_compute::rent::*;
use pack_provider_daytona::words;
use serde_json::json;

/// Each status a create can be answered with, taken or not. The scheduler is never told that nothing was made, and no
/// fault makes a second request.
#[test]
fn no_status_of_a_create_makes_a_second_box_or_says_that_none_was_made() {
    let mut b = Bench::new();
    b.far.far().of(ORG_A).limits["regionUsage"][0]["totalCpuQuota"] = json!(1_000);
    for status in [401, 402, 403, 404, 409, 429, 500] {
        for taken in [false, true] {
            let effect = format!("{status} {taken}");
            let (asked, took) = (b.far.asked(On::Create), b.far.far().of(ORG_A).creates);
            let fault = match taken {
                true => Fault::TakenThen(status),
                false => Fault::Status(status),
            };
            let ask = b.up_ask(&effect);
            b.far.far().lay(On::Create, fault);
            assert_eq!(b.up(&ask), RentState::Requested, "{effect}");
            b.later(60_000);
            b.up(&ask);
            let word = |told: &&UpTold| told.create_key == ask.create_key;
            let told = b.heard().ups.iter().find(word).map(|told| told.outcome);
            assert!(
                !matches!(
                    told,
                    Some(UpOutcome::DefinitelyUnsent | UpOutcome::RejectedFinal)
                ),
                "{effect}: {told:?}"
            );
            assert_eq!(b.far.asked(On::Create), asked + 1, "{effect}");
            assert_eq!(b.far.far().of(ORG_A).creates, took + usize::from(taken));
            let state = b.look_up(&effect).state;
            match taken {
                true => assert!(matches!(state, RentState::Up { .. }), "{effect}: {state:?}"),
                false => assert!(
                    matches!(state, RentState::CannotTell { .. }),
                    "{effect}: {state:?}"
                ),
            }
        }
    }
}

#[test]
fn a_create_whose_reply_is_lost_is_found_by_its_label_and_not_made_again() {
    let mut b = Bench::new();
    let ask = b.up_ask("a box");
    b.far.far().lay(On::Create, Fault::ReplyLost);
    assert_eq!(b.up(&ask), RentState::Requested);
    b.later(120_000);
    b.ticks();
    assert!(matches!(b.look_up("a box").state, RentState::Up { .. }));
    b.up(&ask);
    assert_eq!(b.far.asked(On::Create), 1);
    assert!(
        b.heard()
            .ups
            .iter()
            .all(|told| told.outcome != UpOutcome::DefinitelyUnsent)
    );
}

/// A connection that closed before Daytona took the create. Nothing it answers proves that no box was made.
#[test]
fn a_create_that_never_arrived_stays_in_doubt() {
    let mut b = Bench::new();
    let ask = b.up_ask("a box");
    b.far.far().lay(On::Create, Fault::Dropped);
    b.up(&ask);
    assert_eq!(b.look_up("a box").state, RentState::Requested);
    b.later(120_000);
    b.ticks();
    let word = said::NOT_CONFIRMED;
    assert_eq!(b.look_up("a box").state, RentState::CannotTell { word });
    b.up(&ask);
    assert_eq!(
        (b.far.asked(On::Create), b.far.far().of(ORG_A).creates),
        (1, 0)
    );
}

/// An answer that names a box without this vault's tag is no proof of ours: it is not handed out, and stays in doubt.
#[test]
fn a_box_without_the_vaults_tag_is_not_handed_out() {
    for tag in [json!(null), json!("vanother")] {
        let mut b = Bench::new();
        let ask = b.up_ask("a box");
        let name = b.label_of("a box");
        b.a_box("a good one");
        let mut one = b.far.far().of(ORG_A).boxes.values().next().unwrap().clone();
        (one["id"], one["name"]) = (json!("sbx-odd"), json!(name));
        one["labels"] = json!({ "oneiron-lease": name, "oneiron-vault": tag });
        b.far.far().lay(On::Create, Fault::Says(one.clone()));
        b.up_then(&ask, |far| {
            far.of(ORG_A).boxes.insert("sbx-odd".into(), one.clone());
        });
        let told = b.told();
        assert_eq!(
            (told.outcome, told.word, told.resource),
            (UpOutcome::NotConfirmed, Some(said::NOT_CONFIRMED), None)
        );
        let word = words::NOT_ITS_OWN;
        assert_eq!(b.look_up("a box").state, RentState::CannotTell { word });
    }
}

/// A box that is shown to others, that would not stop when idle or that is not the one priced is used by nobody and can
/// be deleted.
#[test]
fn a_box_that_is_not_the_one_offered_is_not_handed_out() {
    for (field, value) in [
        ("public", json!(true)),
        ("autoStopInterval", json!(0)),
        ("autoStopInterval", json!(null)),
        ("autoDeleteInterval", json!(-1)),
        // What it does not say is not taken for what was asked.
        ("public", json!(null)),
        ("public", json!("false")),
        ("public", json!(0)),
        // A box that bills more than the one priced, one of a size nobody knows, and one made too late.
        ("cpu", json!(8)),
        ("memory", json!(16)),
        ("disk", json!(11)),
        ("disk", json!(null)),
        ("createdAt", json!("2100-01-01T00:00:00Z")),
        ("createdAt", json!(null)),
    ] {
        let mut b = Bench::new();
        let ask = b.up_ask("a box");
        let name = b.label_of("a box");
        b.a_box("a good one");
        let mut one = b.far.far().of(ORG_A).boxes.values().next().unwrap().clone();
        (one["id"], one["name"], one[field]) = (json!("sbx-odd"), json!(name), value);
        one["labels"]["oneiron-lease"] = json!(name);
        // It is answered to the create, and stands.
        b.far.far().lay(On::Create, Fault::Says(one.clone()));
        b.up_then(&ask, |far| {
            far.of(ORG_A).boxes.insert("sbx-odd".into(), one.clone());
        });
        let told = b.told();
        let word = words::NOT_AS_OFFERED;
        assert_eq!(
            (told.outcome, told.word),
            (UpOutcome::NotConfirmed, Some(word.clone())),
            "{field}"
        );
        assert_eq!(b.look_up("a box").state, RentState::CannotTell { word });
        let resource = told.resource.expect("the box that stands");
        let delete = b.down_ask(&resource, DownAction::DeleteBox, "its end");
        assert!(matches!(b.down(&delete), RentState::Stopping { .. }));
        assert!(!b.far.far().of(ORG_A).boxes.contains_key("sbx-odd"));
    }
}

#[test]
fn limits_are_read_before_a_create_and_an_unknown_one_is_not_taken_for_free() {
    let mut b = Bench::new();
    let good = b.up_ask("a box");
    b.far.far().of(ORG_A).limits["regionUsage"][0]["currentCpuUsage"] = json!(97);
    let ask = b.quote_ask();
    let reply = b.quote(&ask);
    let full = &reply.denials[0];
    assert!(reply.offers.is_empty());
    assert_eq!(
        (&full.word, full.needs, full.has),
        (&said::QUOTA_EXHAUSTED, Some(4), Some(3))
    );
    let word = said::QUOTA_EXHAUSTED;
    assert_eq!(b.up(&good), RentState::Refused { word });

    for (permissions, word) in [
        (
            vec!["write:sandboxes", "delete:sandboxes"],
            words::QUOTA_UNKNOWN,
        ),
        (vec!["write:sandboxes", "read:limits"], words::KEY_TOO_WEAK),
        (vec!["delete:sandboxes", "read:limits"], words::KEY_TOO_WEAK),
    ] {
        b.far.far().of(ORG_A).permissions = permissions;
        let reply = b.quote(&ask);
        assert!(reply.offers.is_empty());
        assert_eq!(reply.denials[0].word, word);
        assert_eq!(b.up(&good), RentState::Refused { word });
    }
    assert_eq!(b.far.asked(On::Create), 0);
}

#[test]
fn a_listing_that_is_not_whole_or_does_not_read_proves_nothing() {
    let mut b = Bench::new();
    b.a_box("a box");
    let other = json!({ "id": "sbx-other", "name": "dt-3", "state": "stopped" });
    let full = json!({ "items": vec![other; 200] });
    b.far.far().lay(On::List, Fault::Says(full));
    let seen = b.look_up("a box");
    let word = said::PARTIAL_READING;
    assert_eq!(
        (seen.whole, seen.state),
        (false, RentState::CannotTell { word })
    );
    for (fault, word) in [
        (Fault::Status(401), words::LOGIN_REFUSED),
        (Fault::Status(403), words::LOGIN_REFUSED),
        (Fault::Status(429), words::UNREADABLE),
        (Fault::Status(500), words::UNREADABLE),
        (Fault::Says(json!({ "data": [] })), words::UNREADABLE),
        (Fault::Says(json!([])), words::UNREADABLE),
    ] {
        b.far.far().lay(On::List, fault.clone());
        let ask = b.look_up_ask("a box");
        assert_eq!(
            b.ask::<LookupReply>(op::LOOK_UP, &ask),
            Err(word),
            "{fault:?}"
        );
    }
}
