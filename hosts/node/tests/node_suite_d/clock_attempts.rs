//! Clock journal durability, refusal deduplication and lock lifetime across restarts.

use crate::clock_journal::{at, journal, open, request, start};
use crate::record::{Decision, Request, Store};
use serde_json::json;
use std::fs;
use std::io::ErrorKind;
use std::os::fd::AsFd;

fn run(store: &mut Store, session: &str, prior: u64, second: u64) {
    start(store, request(session, prior, 2), second * 1000);
    store
        .close(session, "success", Some(0), None, Some(5))
        .unwrap();
}

#[test]
fn competing_profile() {
    let (root, store) = journal();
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
    let (root, store) = journal();
    let copy = store.slot().unwrap().as_fd().try_clone_to_owned().unwrap();
    drop(store);
    open(&root).unwrap();
    drop(copy);
}

#[test]
fn clock_attempts() {
    let (root, mut store) = journal();
    assert!(store.recover(None).unwrap());
    run(&mut store, "first", 0, 0);
    let count = store.events().len();
    drop(store);
    let mut store = open(&root).unwrap();
    let mut gap = |ask: &Request, second: u64, written: usize, observed: u64| {
        assert_eq!(store.admit(ask, at(second * 1000)).unwrap(), Decision::Gap);
        let last = store.events().last().unwrap();
        assert_eq!(store.events().len(), count + written);
        assert_eq!(last["observed"], observed);
        assert_eq!(last["eligible_ms"], 60_000);
    };
    let mut second = request("second", 1, 2);
    gap(&second, 55, 1, 55_000);
    second.call = "again".into();
    gap(&second, 59, 1, 55_000);
    gap(&request("other", 1, 2), 59, 2, 59_000);
    run(&mut store, "second", 1, 60);

    let third = request("third", 2, 2);
    let busy = Request {
        busy: true,
        ..request("third", 2, 2)
    };
    for (ask, second, decision, observed, eligible) in [
        (&busy, 119_u64, Decision::Busy, 1, None),
        (&third, 119, Decision::Gap, 59_000, Some(120_000)),
        (&third, 120, Decision::Cap, 3, Some(3_600_000)),
        (&third, 3_599, Decision::Cap, 3, Some(3_600_000)),
    ] {
        assert_eq!(store.admit(ask, at(second * 1000)).unwrap(), decision);
        let last = store.events().last().unwrap();
        assert_eq!(last["observed"], observed);
        assert_eq!(last["eligible_ms"], json!(eligible));
    }
    run(&mut store, "third", 2, 3_600);

    // The take was sent and its reply lost: neither a start nor a second take, until the vault's own count tells.
    let lost = request("lost", 3, 2);
    assert_eq!(store.admit(&lost, at(3_660_000)).unwrap(), Decision::Admit);
    drop(store);
    let mut store = open(&root).unwrap();
    assert!(
        store.pending_inbox().is_err(),
        "a room intent has no inbox cursor"
    );
    for takes in [None, Some(3)] {
        assert!(!store.recover(takes).unwrap());
        assert_eq!(store.events().last().unwrap()["kind"], "uncertain");
        assert!(store.start("lost", at(3_660_000)).is_err());
        assert!(store.admit(&lost, at(7_260_000)).is_err());
        drop(store);
        store = open(&root).unwrap();
    }
    assert!(store.recover(Some(4)).unwrap());
    assert!(
        store.admit(&lost, at(7_260_000)).is_err(),
        "a call is never sent again"
    );
    // A take that took nothing starts nothing.
    assert_eq!(
        store.admit(&request("later", 4, 2), at(7_260_000)).unwrap(),
        Decision::Admit
    );
    store.close("later", "no-take", None, None, None).unwrap();
    assert!(store.start("later", at(7_260_000)).is_err());
}

#[test]
fn a_failed_commit_or_lost_journal_cannot_reset_the_slot() {
    let (root, mut store) = journal();
    let file = store.dir.join("events.jsonl");
    let stage = file.with_file_name("events.next");
    fs::create_dir(&stage).unwrap();
    assert!(store.admit(&request("a", 0, 2), at(0)).is_err());
    assert!(store.events().is_empty());
    assert!(store.failed());
    fs::remove_dir(stage).unwrap();
    assert!(
        store.admit(&request("a", 0, 2), at(0)).is_err(),
        "a failed write needs a fresh open"
    );
    drop(store);
    let mut store = open(&root).unwrap();
    assert_eq!(
        store.admit(&request("a", 0, 2), at(0)).unwrap(),
        Decision::Admit
    );
    fs::write(&file, "").unwrap();
    assert!(store.recover(None).is_err());
    drop(store);
    assert!(open(&root).is_err());
    fs::remove_file(file).unwrap();
    assert!(open(&root).is_err());
    assert!(Store::open_clock(root.path(), "v", "another world", "r").is_ok());
}
