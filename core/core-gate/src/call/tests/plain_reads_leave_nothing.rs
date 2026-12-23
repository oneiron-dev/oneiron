//! A plain read leaves nothing in the vault (row plain-reads-leave-no-signed-receipt). The vault of these tests is one
//! of start A on the journal in a folder: every receipt it stores carries the machine's dual signature.

use super::*;
use crate::commit::{
    ReceiptJudged, Said, TABLE_RECEIPT_PLACE_OPENING, TABLE_RECEIPT_SIGNATURE, commit_at,
    commit_plain_read_at, read_receipt, receipt_verdict,
};
use crate::core_body::part_a::memory::{PUT_RECORD, READ_ROW, SeenRow};
use crate::effect::{IntentKey, ReadLeft};
use crate::kinds::{TABLE_RECEIPT_LINE, TABLE_RECEIPT_LINE_HERE, TABLE_RUN_MEASURE};
use crate::open::{OpenArgs, Start, StoreAt, plan_of};
use core_memory::stored::Body as _;
use core_rows::memory::RecordBody;
use core_secret::{DualSuite, Keystore, SignatureVerdict};
use std::path::{Path, PathBuf};

/// Every table a receipt may have a row in, and the one of its measurement.
const OF_A_RECEIPT: [Name; 6] = [
    TABLE_RECEIPT,
    TABLE_RECEIPT_LINE,
    TABLE_RECEIPT_LINE_HERE,
    TABLE_RECEIPT_SIGNATURE,
    TABLE_RECEIPT_PLACE_OPENING,
    TABLE_RUN_MEASURE,
];

fn home() -> Place {
    Place::whole_world(id("home"))
}

/// A vault of start A in `dir`: its store on the journal, its keys in files, and the key this machine signs its
/// receipts with stated to it, as a host states it when it opens one: its receipts are judged by that pin.
fn vault(dir: &Path) -> Gate {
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

/// One call of the Owner's, proved by the key this machine signs with.
fn by_owner<T: Serialize>(
    gate: &mut Gate,
    name: &str,
    verb: Name,
    args: &T,
    t: Times,
) -> CallAnswer {
    let from_input = gate
        .tables
        .verbs
        .get(&verb)
        .is_some_and(|entry| entry.decl.place == PlaceFrom::Input);
    let input = ActInput {
        place: from_input.then_some(home()),
        args: encode(args),
        ..ActInput::default()
    }
    .encode();
    let call = CallId::of(&[name.as_bytes()]);
    let presented = gate
        .present_signing_key(call, t)
        .expect("the Owner's key signs here");
    let req = CallReq {
        call,
        verb,
        input,
        presented,
        for_whom: None,
        place: home(),
    };
    gate.call(req, t)
}

/// A record of the Owner's that says `text`: its key, and the receipt of its write.
fn put(gate: &mut Gate, text: &str, t: Times) -> (RowKey, Receipt) {
    let record = PutRecordInput {
        kind: core_memory::shapes::KIND_RECORD,
        text: text.to_string(),
        fields: BTreeMap::new(),
        source: Source::Observed,
        level: 0,
        written_from: Vec::new(),
        origin: t.recording.0.to_be_bytes().to_vec(),
        occurred: None,
    };
    let (output, receipt) = done(by_owner(gate, text, PUT_RECORD, &record, t));
    let key = postcard::from_bytes(&output).expect("a write of a record gives its key");
    (key, receipt)
}

/// The length and the digest of every file under `dir`.
fn files_in(dir: &Path, found: &mut BTreeMap<PathBuf, (usize, Id)>) {
    for entry in std::fs::read_dir(dir).expect("a folder") {
        let path = entry.expect("an entry of the folder").path();
        if path.is_dir() {
            files_in(&path, found);
        } else {
            let bytes = std::fs::read(&path).expect("a file");
            found.insert(path, (bytes.len(), Id::of(P, &[&bytes])));
        }
    }
}

/// What a commit would move: the files of the store, the last commit published and the last on the disk, and the
/// count of rows in each table of a receipt.
type Kept = (BTreeMap<PathBuf, (usize, Id)>, u64, u64, Vec<usize>);

fn kept(gate: &Gate, dir: &Path) -> Kept {
    let mut files = BTreeMap::new();
    files_in(&dir.join("vault"), &mut files);
    let view = gate.store.snapshot();
    let rows = OF_A_RECEIPT
        .iter()
        .map(|table| view.scan(table, b"").len())
        .collect();
    (files, gate.seq(), gate.durable_seq(), rows)
}

/// Two hundred plain reads give their exact answers, each with its receipt handed back, and leave nothing: no byte in
/// a file of the store, no commit, none that waits for the disk, and no row of a receipt, a signature or an opening.
#[test]
fn two_hundred_plain_reads_leave_no_byte_and_no_receipt_and_give_their_exact_answers() {
    let dir = tempfile::tempdir().expect("a folder");
    let mut gate = vault(dir.path());
    let texts = [
        "the heron nests by the marsh",
        "the boat is tarred in May",
        "the gate key hangs left",
    ];
    let mut records = Vec::new();
    for (text, ms) in texts.iter().zip(2_000..) {
        records.push(put(&mut gate, text, at(ms)).0);
    }
    let before = kept(&gate, dir.path());
    assert!(
        before.3[0] > 0 && before.3[3] > 0,
        "the writes left receipts and signatures: {:?}",
        before.3
    );

    for (n, ms) in (0..200usize).zip(3_000..) {
        let (key, text) = (&records[n % records.len()], texts[n % texts.len()]);
        let name = format!("read {n}");
        let (output, receipt) = done(by_owner(&mut gate, &name, READ_ROW, key, at(ms)));
        let seen: Option<SeenRow> = postcard::from_bytes(&output).expect("the answer's form");
        let seen = seen.expect("the record is seen");
        let said: RecordBody = seen.row.body().expect("a record's body");
        assert_eq!((&seen.key, said.text.as_str()), (key, text), "{name}");
        assert_eq!(
            (receipt.call, &receipt.verb, receipt.end, receipt.at),
            (
                CallId::of(&[name.as_bytes()]),
                &READ_ROW,
                ReceiptEnd::Applied,
                Moment(ms)
            )
        );
        assert!(
            receipt.changed.is_empty() && !receipt.under.is_empty(),
            "{name}: its caller is told what it ran under, and that nothing changed"
        );
    }

    assert_eq!(kept(&gate, dir.path()), before, "nothing is left of them");
    assert_eq!(gate.reads_due_in(), None, "no commit waits for the disk");
    assert!(
        receipts(&gate).iter().all(|kept| kept.verb != READ_ROW),
        "no receipt in the vault names a read"
    );
}

/// A write is the next commit after a read that left none: its receipt is stored, and with it the machine's Ed25519 +
/// ML-DSA-87 signature, which verifies against that machine's trusted pins.
#[test]
fn a_write_after_a_plain_read_leaves_its_receipt_and_the_machines_dual_signature() {
    let dir = tempfile::tempdir().expect("a folder");
    let mut gate = vault(dir.path());
    let read = crate::core_body::part_b::vault::READ;
    done(by_owner(&mut gate, "a read", read, &(), at(2_000)));
    let before = gate.seq();
    let (key, receipt) = put(&mut gate, "the tide table hangs in the shed", at(2_100));
    assert_eq!(
        (gate.seq(), gate.durable_seq()),
        (before + 1, before + 1),
        "one commit, on the disk at its answer"
    );
    let view = gate.store.snapshot();
    let stored = read_receipt(&view, &receipt.id).expect("the write's receipt is stored");
    assert_eq!(
        (stored.call, stored.end),
        (receipt.call, ReceiptEnd::Applied)
    );
    assert!(stored.changed.contains(&key), "it names the record it put");
    let signature = RowKey::by_id(TABLE_RECEIPT_SIGNATURE, receipt.id.0);
    assert!(view.get(&signature).is_some(), "its signature is a row");
    let dual = SignatureVerdict::Dual(DualSuite::Ed25519MlDsa87);
    assert_eq!(
        receipt_verdict(&view, &gate.folded, &stored),
        ReceiptJudged::By(dual)
    );
}

/// The pins of a plain read are judged though nothing is written: one that no longer holds refuses the read as stale,
/// as its commit did, and one that holds lets it be answered at the commit it was judged on. Neither leaves a row.
#[test]
fn a_plain_read_whose_pin_no_longer_holds_is_refused_and_leaves_nothing() {
    let mut gate = bench();
    let pinned = core_rows::store::storage_id_draft(id("copy"), world()).key;
    let before = (gate.seq(), receipts(&gate).len());
    let mut read = |is: Expected| {
        let plan = plan_of(
            CallId::of(&[b"a pinned read"]),
            NOTES_LIST,
            Holder::person(ann()),
            Origin::Host,
            ReceiptEnd::Applied,
            Batch::new().expect(pinned.clone(), is),
        );
        commit_plain_read_at(&mut gate, plan, at(30), Said::default())
    };
    let stale = read(Expected::Absent).expect_err("the pinned row is there");
    assert_eq!(stale.word, crate::words::STALE);
    let answered = read(Expected::Present).expect("the pin holds");
    assert_eq!(answered.committed.seq, before.0);
    assert_eq!((gate.seq(), receipts(&gate).len()), before);
}

/// A read whose request left the vault keeps its receipt, though its own commit would hold the receipt alone. The
/// record that it left counts by its key: this one's body, which names no request, does not read back.
#[test]
fn a_read_that_left_the_vault_keeps_its_receipt() {
    let mut gate = bench();
    let call = CallId::of(&[b"a read outside"]);
    let ends = |end, batch| {
        let by = Holder::person(ann());
        plan_of(call, NOTES_LIST, by, Origin::Host, end, batch)
    };
    let left = ReadLeft {
        key: IntentKey { call, number: 0 },
        verb: NOTES_LIST,
        port: Name::new("notes.port"),
        operation: Name::new("notes.port.look"),
        written: Moment(20),
        request: None,
    };
    let leaves = ends(ReceiptEnd::ReadLeft, Batch::new().put(left.draft(world())));
    commit_at(&mut gate, leaves, at(20)).expect("that it leaves is recorded");

    let read = ends(ReceiptEnd::Applied, Batch::new());
    let read = commit_plain_read_at(&mut gate, read, at(30), Said::default()).expect("it ends");
    let kept = read_receipt(&gate.store.snapshot(), &read.receipt.id);
    assert_eq!(kept.map(|kept| kept.end), Some(ReceiptEnd::Applied));
}
