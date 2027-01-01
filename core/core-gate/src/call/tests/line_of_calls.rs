//! A line publishes each commit immediately. The journal can delay its sync
//! until the line ends, except when a pack writes to its own table.

use super::*;
use crate::commit::{
    ReceiptJudged, TABLE_RECEIPT_SIGNATURE, every_receipt, read_receipt, receipt_verdict,
};
use crate::core_body::part_a::memory::{PUT_RECORD, READ_ROW, SeenRow};
use crate::open::{FORMAT_STAMP, OpenArgs, StoreAt};
use core_memory::stored::Body as _;
use core_rows::memory::{RecordBody, TABLE_RECORD};
use core_secret::{DualSuite, Keystore, SignatureVerdict};
use std::path::Path;
use std::time::Duration;

const WRITES: usize = 40;

fn home() -> Place {
    Place::whole_world(id("home"))
}

pub(super) fn vault(dir: &Path) -> Gate {
    let mut gate = Gate::open(OpenArgs {
        store: StoreAt::Folder(dir.join("vault")),
        keystore: Keystore::open(&dir.join("keys")).expect("a keystore"),
        first_person: "Ann".into(),
        ..open_args(vec![], vec![])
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

pub(super) fn by_owner(
    gate: &mut Gate,
    name: &str,
    verb: Name,
    args: &impl Serialize,
    t: Times,
) -> CallAnswer {
    let place = gate
        .tables
        .verbs
        .get(&verb)
        .filter(|entry| entry.decl.place == PlaceFrom::Input)
        .map(|_| home());
    owner_input(
        gate,
        name,
        verb,
        ActInput {
            args: encode(args),
            place,
            ..ActInput::default()
        },
        t,
    )
}

pub(super) fn owner_input(
    gate: &mut Gate,
    tag: &str,
    verb: Name,
    input: ActInput,
    t: Times,
) -> CallAnswer {
    let mut req =
        Caller::Owner.request(gate, CallId::of(&[tag.as_bytes()]), verb, input.encode(), t);
    req.place = home();
    gate.call(req, t)
}

pub(super) fn put(gate: &mut Gate, text: &str, ms: u64) -> (RowKey, Receipt) {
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
    let (output, receipt) = done(by_owner(gate, text, PUT_RECORD, &record, at(ms)));
    let key = postcard::from_bytes(&output).expect("a write of a record gives its key");
    (key, receipt)
}

pub(super) fn read(gate: &mut Gate, key: &RowKey, ms: u64) -> String {
    let name = format!("read at {ms}");
    let (output, receipt) = done(by_owner(gate, &name, READ_ROW, key, at(ms)));
    let seen: Option<SeenRow> = postcard::from_bytes(&output).expect("read answer");
    let seen = seen.expect("visible record");
    let record: RecordBody = seen.row.body().expect("record body");
    assert_eq!(&seen.key, key);
    assert_eq!(receipt.call, CallId::of(&[name.as_bytes()]));
    assert_eq!(
        (receipt.verb, receipt.end, receipt.at),
        (READ_ROW, ReceiptEnd::Applied, Moment(ms))
    );
    assert!(
        receipt.changed.is_empty() && !receipt.under.is_empty(),
        "{name}"
    );
    record.text
}

pub(super) fn verify_write(gate: &Gate, key: &RowKey, receipt: &Receipt) {
    let view = gate.store.snapshot();
    let stored = read_receipt(&view, &receipt.id).expect("write receipt");
    assert_eq!(
        (stored.call, stored.end),
        (receipt.call, ReceiptEnd::Applied)
    );
    assert!(stored.changed.contains(key));
    assert!(
        view.get(&RowKey::by_id(TABLE_RECEIPT_SIGNATURE, receipt.id.0))
            .is_some()
    );
    let dual = SignatureVerdict::Dual(DualSuite::Ed25519MlDsa87);
    assert_eq!(
        receipt_verdict(&view, &gate.folded, &stored),
        ReceiptJudged::By(dual)
    );
}

fn counted(view: &dyn View) -> [usize; 3] {
    [TABLE_RECORD, TABLE_RECEIPT, TABLE_RECEIPT_SIGNATURE].map(|table| view.scan(&table, b"").len())
}

// The first commit establishes the signing key.
fn assert_every_receipt_is_signed(view: &dyn View, folded: &Folded) {
    let receipts = every_receipt(view).into_iter();
    for receipt in receipts.filter(|receipt| receipt.end != ReceiptEnd::FirstCommit) {
        let signature = RowKey::by_id(TABLE_RECEIPT_SIGNATURE, receipt.id.0);
        assert!(view.get(&signature).is_some(), "{receipt:?}");
        let judged = receipt_verdict(view, folded, &receipt);
        assert_ne!(judged, ReceiptJudged::NotSigned, "{receipt:?}");
    }
}

#[test]
fn a_line_of_forty_writes_is_signed_write_by_write_and_is_on_the_disk_at_its_end() {
    let dir = tempfile::tempdir().expect("a folder");
    let mut gate = vault(dir.path());
    let (key, alone) = put(&mut gate, "a write outside a line", 2_000);
    assert_eq!(gate.seq(), gate.durable_seq(), "on the disk at its answer");
    verify_write(&gate, &key, &alone);

    let before = counted(&gate.store.snapshot());
    let durable = gate.durable_seq();
    gate.begin_line();
    for (n, ms) in (0..WRITES).zip((3_000..).step_by(2)) {
        let text = format!("write {n} of the line");
        let (key, receipt) = put(&mut gate, &text, ms);
        verify_write(&gate, &key, &receipt);
        assert_eq!(read(&mut gate, &key, ms + 1), text);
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

#[test]
fn a_commit_that_may_not_wait_is_on_the_disk_at_its_answer_in_a_line_too() {
    let dir = tempfile::tempdir().expect("a folder");
    let key = core_secret::FileKey::generate();
    let store = Store::open(dir.path(), key, "line of calls bench").expect("the journal opens");
    let mut gate = bench_on(store, None);
    let before = gate.seq();
    let commits = |gate: &mut Gate, call: CallReq| {
        done(gate.call(call, at(30)));
        (gate.seq() - before, gate.durable_seq() - before)
    };
    let record = |name: &str| super::put(name, "a record", name.as_bytes(), None);
    gate.begin_line();
    assert_eq!(commits(&mut gate, record("one")), (1, 0));
    let note = req("note", NOTES_WRITE, text_frame("a note"), None);
    assert_eq!(commits(&mut gate, note), (2, 2));
    assert_eq!(commits(&mut gate, record("two")), (3, 2));
    gate.end_line().expect("the line lands");
    assert_eq!(gate.durable_seq() - before, 3);

    assert_eq!(commits(&mut gate, record("three")), (4, 4));
    gate.wait_reads_for(Duration::ZERO);
    gate.begin_line();
    assert_eq!(commits(&mut gate, record("four")), (5, 5));
}
