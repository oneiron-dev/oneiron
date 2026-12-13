//! The Owner's `stop` at the door writes the commits of the plain reads that wait before it answers (row
//! read-receipts-reach-disk-as-one-group): every receipt a read was answered with is in the vault opened again from
//! the folder as the stop left it, before the close's own write. The host serves its door here, in this process; the
//! reads at the door and the stop come from another thread, as a client.

use core_gate::commit::read_receipt;
use core_gate::types::ReceiptId;
use host_node::door::ask;
use host_node::{Host, Opening};
use proofs_host::{Machine, owner_call};
use serde_json::{Value, json};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

/// A bound of age no test waits out: a read's commit waits until something else writes it.
pub(super) const NO_AGE_IN_A_TEST: Duration = Duration::from_secs(3600);

/// Copies the folder `from`, with every folder in it, to `to`: the files as they stand on the disk.
pub(super) fn copy_folder(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("the copy's folder");
    for entry in std::fs::read_dir(from).expect("the folder lists") {
        let entry = entry.expect("an entry of the folder");
        let at = to.join(entry.file_name());
        if entry.file_type().expect("the entry's type").is_dir() {
            copy_folder(&entry.path(), &at);
        } else {
            std::fs::copy(entry.path(), at).expect("a file is copied");
        }
    }
}

/// The receipts of `ids` that the vault of `m` lacks once its Store's folder is replaced by `copy` and opened again.
/// `m`'s host is closed first.
pub(super) fn receipts_missing_from(m: &Machine, copy: &Path, ids: &[ReceiptId]) -> Vec<ReceiptId> {
    std::fs::remove_dir_all(m.data()).expect("the folder as the close left it goes");
    std::fs::rename(copy, m.data()).expect("the copy takes its place");
    let snapshot = m.closed_store().snapshot();
    ids.iter()
        .filter(|id| read_receipt(&snapshot, id).is_none())
        .cloned()
        .collect()
}

/// Once the door at `door` answers: three plain reads of the Owner's at it, then his `stop`. The ids of the reads'
/// receipts, and the stop's answer.
fn reads_then_stop(door: &Path) -> (Vec<ReceiptId>, Value) {
    let start = Instant::now();
    while UnixStream::connect(door).is_err() {
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "the door answers within 30 s"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let read = |n: usize| {
        let call = format!("who is in at the door {n}");
        let params = json!({"call": call, "verb": "people.read", "args_raw": ""});
        let answer = ask(door, "call", &params).expect("the door answers the read");
        assert_eq!(
            answer["result"]["answer"], "done",
            "the read is done: {answer}"
        );
        serde_json::from_value(answer["result"]["receipt"]["id"].clone())
            .expect("the read's receipt names its id")
    };
    let ids = (0..3).map(read).collect();
    (
        ids,
        ask(door, "stop", &json!({})).expect("the door answers stop"),
    )
}

#[test]
fn stop_makes_all_answered_plain_read_receipts_survive_reopen() {
    let m = Machine::new();
    let mut host = Host::open(Opening {
        read_wait: NO_AGE_IN_A_TEST,
        ..m.opening()
    })
    .unwrap_or_else(|refusal| panic!("the vault opens: {refusal}"));
    m.at(1_100);
    let mut ids: Vec<ReceiptId> = (0..3)
        .map(|n| {
            owner_call(&mut host, &format!("who is in {n}"), "people.read", &())
                .1
                .id
        })
        .collect();
    let gate = host.gate();
    assert!(
        gate.durable_seq() + 3 <= gate.seq(),
        "the three reads' commits wait for the disk: {} of {}",
        gate.durable_seq(),
        gate.seq()
    );

    let door = host_node::door::door_in(&m.keys());
    let client = std::thread::spawn({
        let door = door.clone();
        move || reads_then_stop(&door)
    });
    host.serve(&door).expect("the door serves until the stop");
    let (at_the_door, stopped) = client.join().expect("the client of the door");
    assert_eq!(
        stopped["result"]["stopping"], true,
        "stop is answered as done: {stopped}"
    );
    ids.extend(at_the_door);

    // The folder as the stop left it, before the close writes anything.
    let copy = m.folder().join("as the stop left it");
    copy_folder(&m.data(), &copy);
    host.close();
    let missing = receipts_missing_from(&m, &copy, &ids);
    assert!(
        missing.is_empty(),
        "every receipt a read was answered with is there after the stop: {} of {} missing",
        missing.len(),
        ids.len()
    );
}
