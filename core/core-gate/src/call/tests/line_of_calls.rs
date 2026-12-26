//! The calls of one line reach the disk together (row the-calls-of-one-line-reach-the-disk-together): between
//! `Gate::begin_line` and `Gate::end_line` each act is signed and published in its own commit, and a commit of the
//! vault's rows alone waits for the line's end, which writes them all as one record. On the journal in a folder: no
//! other engine lets a commit wait.

use super::*;
use crate::commit::{
    ReceiptJudged, TABLE_RECEIPT_SIGNATURE, every_receipt, read_receipt, receipt_verdict,
};
use crate::core_body::part_a::memory::{PUT_RECORD, READ_ROW, SeenRow};
use crate::open::{FORMAT_STAMP, OpenArgs, Start, StoreAt};
use core_memory::stored::Body as _;
use core_rows::memory::{RecordBody, TABLE_RECORD};
use core_secret::{DualSuite, Keystore, SignatureVerdict};
use std::path::Path;
use std::time::Duration;

/// The writes of the line.
const WRITES: usize = 40;

fn home() -> Place {
    Place::whole_world(id("home"))
}

/// A vault of start A in `dir`, its store on the journal and its keys in files, that has stated the key its machine
/// signs receipts with: they are judged by that pin.
pub(super) fn vault(dir: &Path) -> Gate {
    let mut gate = Gate::open(OpenArgs {
        store: StoreAt::Folder(dir.join("vault")),
        keystore: Keystore::open(&dir.join("keys")).expect("a keystore"),
        compiled: Vec::new(),
        bodies: Vec::new(),
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Ann".to_string(),
        times: at(1_000),
    })
    .expect("a vault of start A");
    gate.state_this_machines_keys(at(1_100))
        .expect("the machine states its keys");
    gate
}

/// The store of the vault in `dir` opened again, with no commit of an open's own.
fn reopened(dir: &Path) -> (Store, WriteHandle) {
    let folder = dir.join("vault");
    let mut keys = Keystore::open(&dir.join("keys")).expect("its keystore");
    let (_, key) = keys.file_key_for_folder(&folder).expect("its file key");
    Store::open(&folder, key, FORMAT_STAMP).expect("the store opens again")
}

/// The files under `from` as they are on the disk now, copied to `to`.
fn copy_files(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("a folder");
    for entry in std::fs::read_dir(from).expect("a folder") {
        let path = entry.expect("an entry of the folder").path();
        let to = to.join(path.file_name().expect("its name"));
        if path.is_dir() {
            copy_files(&path, &to);
        } else {
            std::fs::copy(&path, &to).expect("a file copied");
        }
    }
}

/// One call of the Owner's, proved by the key this machine signs with. `place` is what the input names, if the verb
/// takes its place from there.
fn by_owner<T: Serialize>(
    gate: &mut Gate,
    name: &str,
    verb: Name,
    place: Option<Place>,
    args: &T,
    ms: u64,
) -> (Vec<u8>, Receipt) {
    let call = CallId::of(&[name.as_bytes()]);
    let input = ActInput {
        place,
        args: encode(args),
        ..ActInput::default()
    };
    let presented = gate
        .present_signing_key(call, at(ms))
        .expect("the Owner's key signs here");
    let req = CallReq {
        call,
        verb,
        input: input.encode(),
        presented,
        for_whom: None,
        place: home(),
    };
    done(gate.call(req, at(ms)))
}

/// A record of the Owner's that says `text`: its key, and the receipt of its write.
fn put(gate: &mut Gate, text: &str, ms: u64) -> (RowKey, Receipt) {
    let record = PutRecordInput {
        kind: core_memory::shapes::KIND_RECORD,
        text: text.to_string(),
        fields: BTreeMap::new(),
        source: Source::Observed,
        level: 0,
        written_from: Vec::new(),
        origin: ms.to_be_bytes().to_vec(),
        occurred: None,
    };
    let (output, receipt) = by_owner(gate, text, PUT_RECORD, Some(home()), &record, ms);
    let key = postcard::from_bytes(&output).expect("a write of a record gives its key");
    (key, receipt)
}

/// What a call of the Owner's reads in the record at `key`.
fn read(gate: &mut Gate, key: &RowKey, ms: u64) -> Option<String> {
    let name = format!("read at {ms}");
    let (output, _) = by_owner(gate, &name, READ_ROW, None, key, ms);
    let seen: Option<SeenRow> = postcard::from_bytes(&output).expect("the answer's form");
    let record: Option<RecordBody> = seen?.row.body();
    record.map(|record| record.text)
}

/// How many records, receipts and receipts' signatures `view` holds.
fn counted(view: &dyn View) -> [usize; 3] {
    [TABLE_RECORD, TABLE_RECEIPT, TABLE_RECEIPT_SIGNATURE].map(|table| view.scan(&table, b"").len())
}

/// Every receipt in `view` has its signature beside it and is not judged unsigned, but that of the vault's first
/// commit, which is the commit that puts the key this machine signs with.
fn assert_every_receipt_is_signed(view: &dyn View, folded: &Folded) {
    let receipts = every_receipt(view).into_iter();
    for receipt in receipts.filter(|receipt| receipt.end != ReceiptEnd::FirstCommit) {
        let signature = RowKey::by_id(TABLE_RECEIPT_SIGNATURE, receipt.id.0);
        assert!(view.get(&signature).is_some(), "{receipt:?}");
        let judged = receipt_verdict(view, folded, &receipt);
        assert_ne!(judged, ReceiptJudged::NotSigned, "{receipt:?}");
    }
}

/// Forty writes in one line. Each is signed as it is published and seen by the next call, a reader of the store or of
/// its feed is handed no receipt without its signature, and a crash before the line's end keeps whole writes alone; the
/// line's end puts all of them on the disk.
#[test]
fn a_line_of_forty_writes_is_signed_write_by_write_and_is_on_the_disk_at_its_end() {
    let dir = tempfile::tempdir().expect("a folder");
    let mut gate = vault(dir.path());
    let dual = ReceiptJudged::By(SignatureVerdict::Dual(DualSuite::Ed25519MlDsa87));
    let judged = |gate: &Gate, receipt: &Receipt| {
        let view = gate.store.snapshot();
        let stored = read_receipt(&view, &receipt.id).expect("its receipt is stored");
        receipt_verdict(&view, &gate.folded, &stored)
    };

    let (_, alone) = put(&mut gate, "a write outside a line", 2_000);
    assert_eq!(gate.seq(), gate.durable_seq(), "on the disk at its answer");
    assert_eq!(judged(&gate, &alone), dual);

    let before = counted(&gate.store.snapshot());
    let durable = gate.durable_seq();
    gate.begin_line();
    for (n, ms) in (0..WRITES).zip((3_000..).step_by(2)) {
        let text = format!("write {n} of the line");
        let (key, receipt) = put(&mut gate, &text, ms);
        assert_eq!(judged(&gate, &receipt), dual, "{text}");
        assert_eq!(read(&mut gate, &key, ms + 1), Some(text));
    }

    let line = durable + WRITES as u64;
    assert_eq!((gate.seq(), gate.durable_seq()), (line, durable));
    assert_every_receipt_is_signed(&gate.store.snapshot(), &gate.folded);
    let feed = gate.store.feed_since(durable);
    let told = |table: Name| -> BTreeSet<(u64, Vec<u8>)> {
        let of_it = feed.iter().filter(|entry| entry.key.table == table);
        of_it.map(|e| (e.seq, e.key.key.clone())).collect()
    };
    assert_eq!(told(TABLE_RECEIPT).len(), WRITES);
    assert_eq!(told(TABLE_RECEIPT), told(TABLE_RECEIPT_SIGNATURE));

    let crash = tempfile::tempdir().expect("a folder");
    copy_files(dir.path(), crash.path());
    let (kept, _writer) = reopened(crash.path());
    let kept = counted(&kept.snapshot());
    let acts = kept[0] - before[0];
    assert!(acts < WRITES, "the line is not on the disk yet: {acts}");
    assert_eq!(kept, before.map(|rows| rows + acts), "whole writes alone");

    gate.end_line().expect("the line lands");
    assert_eq!((gate.seq(), gate.durable_seq()), (line, line));
    let whole = before.map(|rows| rows + WRITES);
    assert_eq!(counted(&gate.store.snapshot()), whole);
    let folded = gate.folded.clone();
    drop(gate);
    let (store, _writer) = reopened(dir.path());
    assert_eq!(counted(&store.snapshot()), whole);
    assert_every_receipt_is_signed(&store.snapshot(), &folded);
}

/// In a line, a commit that writes a row of a pack's own table is on the disk at its answer, with those that waited
/// before it. After the line, and in a line with a wait of zero, every commit is.
#[test]
fn a_commit_that_may_not_wait_is_on_the_disk_at_its_answer_in_a_line_too() {
    let dir = tempfile::tempdir().expect("a folder");
    let key = core_secret::FileKey::generate();
    let store = Store::open(dir.path(), key, "line of calls bench").expect("the journal opens");
    let mut gate = bench_on(store, None);
    let before = gate.seq();
    // The commits made since `before`, and how many of them are on the disk.
    let commits = |gate: &mut Gate, call: &str, verb: Name, input: Vec<u8>| {
        done(gate.call(req(call, verb, input, None), at(30)));
        (gate.seq() - before, gate.durable_seq() - before)
    };
    let record = |origin: &[u8]| (core_memory_put(), put_record_frame("a record", origin));

    gate.begin_line();
    let (verb, input) = record(b"one");
    assert_eq!(commits(&mut gate, "one", verb, input), (1, 0));
    let note = text_frame("a note");
    assert_eq!(commits(&mut gate, "note", NOTES_WRITE, note), (2, 2));
    let (verb, input) = record(b"two");
    assert_eq!(commits(&mut gate, "two", verb, input), (3, 2));
    gate.end_line().expect("the line lands");
    assert_eq!(gate.durable_seq() - before, 3);

    let (verb, input) = record(b"three");
    assert_eq!(commits(&mut gate, "three", verb, input), (4, 4));
    gate.wait_reads_for(Duration::ZERO);
    gate.begin_line();
    let (verb, input) = record(b"four");
    assert_eq!(commits(&mut gate, "four", verb, input), (5, 5));
}
