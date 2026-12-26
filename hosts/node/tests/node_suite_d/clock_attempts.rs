//! The clock's journal of its attempts (`clock::record::Store`): one controller for a slot, the gap and the cap of the
//! starts, a take whose reply was lost, and a journal that cannot be reset by losing it.
#[path = "../../src/clock/record.rs"]
mod record;

use record::{Decision, Request, Store, Time};
use serde_json::json;
use std::fs;
use std::io::ErrorKind;
use std::os::fd::AsFd;

fn open(root: &tempfile::TempDir) -> std::io::Result<Store> {
    record::create_dir(&root.path().join("vault"))?;
    Store::open_clock(root.path(), "vault", "world", "room")
}

fn at(second: u64) -> Time {
    Time {
        elapsed_ms: second * 1000,
        wall_ms: second * 1000,
        boot_id: "boot".into(),
    }
}

fn request(session: &str, prior_takes: u64) -> Request {
    Request {
        session: session.into(),
        call: format!("take-{session}"),
        lead: "lead".into(),
        carrier: "carrier".into(),
        due_token: session.into(),
        reason: "due".into(),
        prior_takes,
        gap_s: 60,
        per_hour: 2,
        busy: false,
    }
}

fn run(store: &mut Store, session: &str, prior: u64, second: u64) {
    assert_eq!(
        store.admit(&request(session, prior), at(second)).unwrap(),
        Decision::Admit
    );
    store
        .won(session, prior + 1, &format!("receipt-{session}"), "due")
        .unwrap();
    store.start(session, at(second)).unwrap();
    store
        .close(session, "success", Some(0), None, Some(5))
        .unwrap();
}

#[test]
fn competing_profile() {
    let root = tempfile::tempdir().unwrap();
    let store = open(&root).unwrap();
    assert_eq!(open(&root).unwrap_err().kind(), ErrorKind::WouldBlock);
    // The clean-up of a turn holds the slot after its controller is gone.
    let slot = store.slot().unwrap();
    drop(store);
    assert_eq!(open(&root).unwrap_err().kind(), ErrorKind::WouldBlock);
    drop(slot);
    open(&root).unwrap();
}

/// A child that another thread starts has a copy of every descriptor until its exec. It does not hold a closed store.
#[test]
fn a_copied_descriptor_does_not_hold_a_closed_store() {
    let root = tempfile::tempdir().unwrap();
    let store = open(&root).unwrap();
    let copy = store.slot().unwrap().as_fd().try_clone_to_owned().unwrap();
    drop(store);
    open(&root).unwrap();
    drop(copy);
}

#[test]
fn clock_attempts() {
    let root = tempfile::tempdir().unwrap();
    let mut store = open(&root).unwrap();
    assert!(store.recover(None).unwrap());
    run(&mut store, "first", 0, 0);
    let count = store.events().len();
    drop(store);
    let mut store = open(&root).unwrap();
    let busy = Request {
        busy: true,
        ..request("third", 2)
    };
    // Each refusal is written once, however often the clock asks; a restart forgets no start.
    for (ask, second, decision, written, observed, eligible) in [
        (
            request("second", 1),
            55,
            Decision::Gap,
            1,
            55_000,
            json!(60_000),
        ),
        (
            Request {
                call: "again".into(),
                ..request("second", 1)
            },
            59,
            Decision::Gap,
            1,
            55_000,
            json!(60_000),
        ),
        (
            request("other", 1),
            59,
            Decision::Gap,
            2,
            59_000,
            json!(60_000),
        ),
    ] {
        assert_eq!(store.admit(&ask, at(second)).unwrap(), decision);
        let last = store.events().last().unwrap();
        assert_eq!(
            (
                store.events().len(),
                &last["observed"],
                &last["eligible_ms"]
            ),
            (count + written, &json!(observed), &eligible)
        );
    }
    run(&mut store, "second", 1, 60);
    for (ask, second, decision, observed, eligible) in [
        (busy, 119, Decision::Busy, 1, json!(null)),
        (
            request("third", 2),
            119,
            Decision::Gap,
            59_000,
            json!(120_000),
        ),
        (request("third", 2), 120, Decision::Cap, 3, json!(3_600_000)),
        (
            request("third", 2),
            3_599,
            Decision::Cap,
            3,
            json!(3_600_000),
        ),
    ] {
        assert_eq!(store.admit(&ask, at(second)).unwrap(), decision);
        let last = store.events().last().unwrap();
        assert_eq!(
            (&last["observed"], &last["eligible_ms"]),
            (&json!(observed), &eligible)
        );
    }
    run(&mut store, "third", 2, 3_600);

    // The take was sent and its reply lost: neither a start nor a second take, until the vault's own count tells.
    let lost = request("lost", 3);
    assert_eq!(store.admit(&lost, at(3_660)).unwrap(), Decision::Admit);
    drop(store);
    let mut store = open(&root).unwrap();
    for takes in [None, Some(3)] {
        assert!(!store.recover(takes).unwrap());
        assert_eq!(store.events().last().unwrap()["kind"], "uncertain");
        assert!(store.start("lost", at(3_660)).is_err());
        assert!(store.admit(&lost, at(7_260)).is_err());
        drop(store);
        store = open(&root).unwrap();
    }
    assert!(store.recover(Some(4)).unwrap());
    assert!(
        store.admit(&lost, at(7_260)).is_err(),
        "a call is never sent again"
    );
    // A take that took nothing starts nothing.
    assert_eq!(
        store.admit(&request("later", 4), at(7_260)).unwrap(),
        Decision::Admit
    );
    store.close("later", "no-take", None, None, None).unwrap();
    assert!(store.start("later", at(7_260)).is_err());
}

#[test]
fn a_failed_commit_or_lost_journal_cannot_reset_the_slot() {
    let root = tempfile::tempdir().unwrap();
    let mut store = open(&root).unwrap();
    let file = root.path().join("vault/world/events.jsonl");
    let stage = file.with_file_name("events.next");
    fs::create_dir(&stage).unwrap();
    assert!(store.admit(&request("a", 0), at(0)).is_err());
    assert!(store.events().is_empty());
    fs::remove_dir(stage).unwrap();
    assert!(
        store.admit(&request("a", 0), at(0)).is_err(),
        "a failed write needs a fresh open"
    );
    drop(store);
    let mut store = open(&root).unwrap();
    assert_eq!(
        store.admit(&request("a", 0), at(0)).unwrap(),
        Decision::Admit
    );
    fs::write(&file, "").unwrap();
    assert!(store.recover(None).is_err());
    drop(store);
    assert!(open(&root).is_err());
    fs::remove_file(file).unwrap();
    assert!(open(&root).is_err());
    assert!(Store::open_clock(root.path(), "vault", "another world", "room").is_ok());
}
