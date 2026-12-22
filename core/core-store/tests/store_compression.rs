//! Row `store-compresses-before-it-seals`: a record and an image are compressed before the file
//! key seals them, when the Gate hands in the Setting `store.compression`.
//!
//! On stores in a folder:
//! - the same acts, compacted once, take at most a third of the disk;
//! - a store written without compression opens with it, reads every row byte for byte, and is a
//!   third of its size after one compaction;
//! - switched off, the store writes the form it wrote before there was compression;
//! - compression is invisible: a store that switches it between its commits, compactions and
//!   opens reads as one that never compressed (a property over random runs);
//! - a compressed frame cut at any byte ends as ST-2 says, and compressed bytes cut under their
//!   seal refuse the open. Nothing panics.

use core_base::fingerprint::{Id, Purpose, file_hash};
use core_base::register::Name;
use core_rows::form::FORM_V1;
use core_rows::scope::{Moment, Place};
use core_rows::store::Row;
use core_secret::FileKey;
use core_store::{Batch, Change, Draft, RowKey, Stamp, Store, View, WriteHandle, words};
use proofs_harness::proptest::{self, prelude::*};
use std::fs;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;
use tempfile::{TempDir, tempdir};

const TEST: Purpose = Purpose::new("test.store_compression");
const JOURNAL: &str = "oneiron.journal";
const FRAME_HEAD: usize = 40;
/// The first byte under the seal of compressed bytes.
const COMPRESSED: u8 = 0xff;

// ---------------------------------------------------------------------------------------------
// The fill
// ---------------------------------------------------------------------------------------------

/// Bytes that no codec makes smaller, the same at every run (splitmix64).
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let z = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn bytes(&mut self, len: usize) -> Vec<u8> {
        let words = std::iter::repeat_with(|| self.next().to_le_bytes());
        words.take(len.div_ceil(8)).flatten().take(len).collect()
    }

    fn id(&mut self) -> Id {
        Id::of(TEST, &[&self.bytes(32)])
    }

    /// The words of `tools/m3/write_flat_in_old_vault.py`, picked at random and not by its formula.
    fn word(&mut self) -> String {
        const A: &str = "lat mor sen vik dal rop tum gal fen kor bis nal";
        const B: &str = "ar en ix od ul ey is on at um or el ap ig ust ane ok ry ech il";
        let mut pick = |from: &str| {
            let parts: Vec<&str> = from.split(' ').collect();
            parts[self.next() as usize % parts.len()].to_string()
        };
        pick(A) + &pick(B)
    }
}

/// A body as rows hold them: every field under its name, ids and signatures as raw bytes.
fn body(fields: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = vec![FORM_V1, 0x80 | fields.len() as u8];
    for (name, value) in fields {
        out.push(0xa0 | name.len() as u8);
        out.extend_from_slice(name.as_bytes());
        out.push(0xc5);
        out.extend_from_slice(&(value.len() as u16).to_be_bytes());
        out.extend_from_slice(value);
    }
    out
}

/// The rows of act `n`. The mix is that of `tools/m3/act_is_small.sh`: of 20 acts 7 turns, 1 post,
/// 8 notes and 4 held notes. The kinds of row, how many of each an act writes and how long they
/// are were counted in a real vault that the Gate filled with that tool's notes (34 rows an act,
/// 5,020 bytes of them a signature: `NOTES.md`, "Compression before the seal"). What is new with
/// each act is random here too: its ids, its nonce, its signature, the choice of its words.
fn act(n: u64) -> Change {
    let mut vault = Random(7);
    let [world, machine, grant] = [vault.id(), vault.id(), vault.id()];
    let people = [vault.id(), vault.id(), vault.id()];

    let mut random = Random(n.wrapping_mul(1_000_003) ^ 0x5eed);
    let who = people[random.next() as usize % people.len()];
    let [receipt, call, item, edit] = [random.id(), random.id(), random.id(), random.id()];
    let when = 1_766_000_000_000 + n * 41_000 + random.next() % 40_000;
    let time = when.to_be_bytes();
    let (verb, kind, words) = match n % 20 {
        0..=6 => ("talk.turn.post", "talk.turn", 12),
        7 => ("talk.turn.post", "talk.post", 5),
        8..=15 => ("notes.create", "notes.note", 20),
        _ => ("notes.create", "notes.private_note", 20),
    };
    let held = kind == "notes.private_note";
    let words: Vec<String> = (0..words).map(|_| random.word()).collect();
    let text = format!("{kind} {n}: {}", words.join(" "));

    let [world_b, machine_b, grant_b] = [world, machine, grant].map(|id| id.to_stored());
    let [who_b, receipt_b, call_b] = [who, receipt, call].map(|id| id.to_stored());
    let [item_b, edit_b] = [item, edit].map(|id| id.to_stored());
    let of = |parts: &[&[u8]]| parts.concat();

    let mut rows: Vec<(&'static str, Vec<u8>, Vec<u8>)> = vec![
        (
            "gate.receipt_signature",
            of(&[&receipt_b]),
            random.bytes(5_020),
        ),
        (
            "gate.receipt",
            of(&[&receipt_b]),
            body(&[
                ("id", &receipt_b),
                ("call", &call_b),
                ("verb", verb.as_bytes()),
                ("actor", &who_b),
                ("for_whom", &who_b),
                ("world", &world_b),
                ("at", &time),
                ("machine", &machine_b),
                ("under", &grant_b),
                ("end", b"applied"),
                ("changed", &of(&[&item_b, &edit_b])),
                ("proved", b"proved by a key of their own"),
            ]),
        ),
        (
            "gate.call",
            of(&[&call_b]),
            body(&[
                ("receipt", &receipt_b),
                ("verb", verb.as_bytes()),
                ("actor", &who_b),
                ("answer", &of(&[&item_b, &time])),
            ]),
        ),
        (
            "grant.nonce",
            of(&[&random.id().to_stored()]),
            body(&[("grant", &grant_b), ("call", &call_b), ("until", &time)]),
        ),
        (
            "gate.receipt_place_opening",
            of(&[&world_b, &receipt_b]),
            body(&[("receipt", &receipt_b), ("at", &time)]),
        ),
        (
            "memory.document_edit",
            of(&[&item_b, &edit_b, &time]),
            body(&[("text", text.as_bytes()), ("edit", &edit_b)]),
        ),
        (
            kind,
            of(&[&item_b]),
            body(&[("at", &time), ("held", &[u8::from(held)])]),
        ),
    ];
    for line in [&item_b, &edit_b, &call_b] {
        let fields: [(&str, &[u8]); 3] =
            [("receipt", &receipt_b), ("row", line), ("kind", b"entity")];
        rows.push(("gate.receipt_line", of(&[&receipt_b, line]), body(&fields)));
    }
    for line in [&item_b, &edit_b] {
        let fields: [(&str, &[u8]); 2] = [("row", line), ("table", b"memory.index")];
        rows.push((
            "gate.receipt_line_here",
            of(&[&receipt_b, line]),
            body(&fields),
        ));
    }
    let orders: Vec<Vec<u8>> = ["at", "kind", "who", "world", "level", "state", "place"]
        .iter()
        .map(|order| of(&[&world_b, order.as_bytes(), &who_b, &time, &item_b]))
        .collect();
    for order in &orders {
        let fields: [(&str, &[u8]); 3] = [("item", &item_b), ("world", &world_b), ("at", &time)];
        rows.push(("memory.index.order", order.clone(), body(&fields)));
    }
    let keys = [("item", &item_b[..]), ("orders", &orders.concat())];
    rows.push((
        "memory.index.order.row",
        of(&[&item_b, b"order"]),
        body(&keys),
    ));
    if !held {
        let mut terms = Vec::new();
        for (at, word) in words.iter().enumerate() {
            let fields: [(&str, &[u8]); 4] = [
                ("item", &item_b),
                ("world", &world_b),
                ("at", &time),
                ("n", &[at as u8]),
            ];
            let key = of(&[&world_b, word.as_bytes(), &[at as u8], &item_b]);
            terms.extend_from_slice(&key[33..]);
            rows.push(("memory.index.words.posting", key, body(&fields)));
        }
        let fields = [("item", &item_b[..]), ("terms", &terms)];
        rows.push(("memory.index.row", of(&[&item_b, b"words"]), body(&fields)));
    }

    let place = Place::whole_world(world);
    let batch = rows
        .into_iter()
        .fold(Batch::new(), |batch, (name, key, bytes)| {
            let name = Name::new(name);
            batch.put(Draft::new(
                RowKey::new(name.clone(), key),
                name,
                place,
                bytes,
            ))
        });
    let stamp = Stamp {
        who,
        when: Moment(when),
        basis: receipt,
        machine,
    };
    Change::from_batch(batch, &stamp)
}

/// One small row whose text compresses.
fn note(n: u64) -> Change {
    let id = Id::of(TEST, &[b"a note"]);
    let name = Name::new("notes.note");
    let text = "the frost came early and the frost stayed late ".repeat(8);
    let draft = Draft::new(
        RowKey::new(name.clone(), n.to_be_bytes().to_vec()),
        name,
        Place::whole_world(id),
        body(&[("text", text.as_bytes()), ("n", &n.to_be_bytes())]),
    );
    let stamp = Stamp {
        who: id,
        when: Moment(n),
        basis: id,
        machine: id,
    };
    Change::from_batch(Batch::new().put(draft), &stamp)
}

// ---------------------------------------------------------------------------------------------
// The store and its files
// ---------------------------------------------------------------------------------------------

/// The folder and the file key of one store.
struct Kept {
    dir: TempDir,
    key: Arc<FileKey>,
}

impl Kept {
    fn new() -> Kept {
        Kept {
            dir: tempdir().unwrap(),
            key: Arc::new(FileKey::generate()),
        }
    }

    fn open(&self) -> (Store, WriteHandle) {
        self.try_open().expect("the store opens")
    }

    fn try_open(&self) -> Result<(Store, WriteHandle), core_base::register::Refusal> {
        Store::open(self.dir.path(), self.key.clone(), "test-build")
    }

    /// The word the open is refused with.
    fn refused(&self) -> Name {
        match self.try_open() {
            Ok(_) => panic!("the open was not refused"),
            Err(refusal) => refusal.word,
        }
    }

    fn journal(&self) -> std::path::PathBuf {
        self.dir.path().join(JOURNAL)
    }

    /// The one image file and its generation.
    fn image(&self) -> (std::path::PathBuf, u64) {
        let names = files(self.dir.path());
        let mut images = names
            .iter()
            .filter_map(|(name, _)| name.strip_prefix("oneiron.image."));
        let generation = images.next().expect("an image").parse().unwrap();
        assert!(images.next().is_none(), "one image is kept");
        (
            self.dir.path().join(format!("oneiron.image.{generation}")),
            generation,
        )
    }

    /// The bytes of the images and of the journal on the disk.
    fn on_disk(&self) -> u64 {
        let kept = |name: &str| name == JOURNAL || name.starts_with("oneiron.image.");
        files(self.dir.path())
            .iter()
            .filter(|(name, _)| kept(name))
            .map(|(_, len)| len)
            .sum()
    }

    /// What the key opens in the image.
    fn image_payload(&self) -> Vec<u8> {
        let (path, generation) = self.image();
        self.key
            .open(
                image_piece(generation),
                &fs::read(path).unwrap()[FRAME_HEAD..],
            )
            .unwrap()
    }

    /// What the key opens in each record of a journal whose first record is number `first`.
    fn record_payloads(&self, first: u64) -> Vec<Vec<u8>> {
        let bytes = fs::read(self.journal()).unwrap();
        let records = frames(&bytes).into_iter().skip(1).zip(first..);
        records
            .map(|(at, n)| self.key.open(n, &bytes[at][FRAME_HEAD..]).unwrap())
            .collect()
    }
}

fn files(dir: &Path) -> Vec<(String, u64)> {
    let entries = fs::read_dir(dir).unwrap().map(|e| e.unwrap());
    entries
        .map(|e| {
            (
                e.file_name().into_string().unwrap(),
                e.metadata().unwrap().len(),
            )
        })
        .collect()
}

/// The number an image is sealed under.
fn image_piece(generation: u64) -> u64 {
    1 << 62 | generation
}

/// Where each frame of a file lies.
fn frames(bytes: &[u8]) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let len = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        found.push(at..at + FRAME_HEAD + len);
        at += FRAME_HEAD + len;
    }
    found
}

/// A whole and sound frame around `sealed`.
fn frame(sealed: &[u8]) -> Vec<u8> {
    let len = (sealed.len() as u32).to_le_bytes();
    [&len[..], &file_hash(&len)[..4], &file_hash(sealed), sealed].concat()
}

/// Every row, byte for byte: its key, kind, place, stamp and body.
fn rows(store: &Store) -> Vec<(RowKey, Row)> {
    store
        .snapshot()
        .raw_rows()
        .map(|(key, row)| (key.clone(), row.clone()))
        .collect()
}

fn fill(w: &mut WriteHandle, acts: Range<u64>) {
    for n in acts {
        w.apply(act(n)).unwrap();
    }
}

// ---------------------------------------------------------------------------------------------
// (a) The size
// ---------------------------------------------------------------------------------------------

#[test]
fn the_same_acts_take_at_most_a_third_of_the_disk_once_compacted() {
    let measured = [false, true].map(|on| {
        let kept = Kept::new();
        let (store, mut w) = kept.open();
        w.keep_compressed(on);
        assert_eq!(w.keeps_compressed(), on);
        fill(&mut w, 0..240);
        let journal = kept.on_disk();
        let done = w.compact().unwrap();
        // The tick compares the log with the image as it is kept, now and after an open.
        assert_eq!(w.image_bytes(), done.image_bytes);
        let sealed = fs::metadata(kept.image().0).unwrap().len();
        assert!(done.image_bytes < sealed && sealed < done.image_bytes + done.image_bytes / 50);
        let read = rows(&store);
        drop((store, w));
        let (store, w) = kept.open();
        assert_eq!(w.image_bytes(), done.image_bytes);
        assert!(
            rows(&store) == read,
            "compression {on}: every row reads the same after an open"
        );
        (journal, kept.on_disk(), read)
    });
    let [(journal_off, off, rows_off), (journal_on, on, rows_on)] = measured;
    assert!(rows_off == rows_on, "the two stores hold the same rows");
    println!(
        "240 acts, {} rows; image and journal {off} -> {on} bytes",
        rows_on.len()
    );
    println!("the journal before the compaction {journal_off} -> {journal_on} bytes");
    assert!(
        on * 3 <= off,
        "compacted: {on} bytes with compression, {off} without"
    );
    assert!(
        journal_on * 2 <= journal_off,
        "journal: {journal_on} bytes, {journal_off} without"
    );
}

/// The tick compacts beside the writer: that image is streamed, never held whole.
#[test]
fn the_image_that_the_tick_writes_beside_the_writer_is_compressed_too() {
    let [off, on] = [false, true].map(|on| {
        let kept = Kept::new();
        let (store, mut w) = kept.open();
        w.keep_compressed(on);
        fill(&mut w, 0..60);
        assert!(
            w.compact_past_image_beside(0).unwrap().is_none(),
            "begun beside the writer"
        );
        // Commits go on meanwhile and follow the image in the fresh journal.
        fill(&mut w, 60..64);
        let done = loop {
            match w.compact_past_image_beside(u64::MAX).unwrap() {
                Some(done) => break done,
                None => std::thread::sleep(std::time::Duration::from_millis(1)),
            }
        };
        let payload = kept.image_payload();
        assert_eq!(payload[0], if on { COMPRESSED } else { FORM_V1 });
        assert_eq!(
            (done.image_bytes, w.image_bytes()),
            (payload.len() as u64, payload.len() as u64)
        );
        let read = rows(&store);
        drop((store, w));
        assert!(
            rows(&kept.open().0) == read,
            "compression {on}: the same after an open"
        );
        kept.on_disk()
    });
    assert!(on * 3 <= off, "{on} bytes with compression, {off} without");
}

// ---------------------------------------------------------------------------------------------
// (b) A store from before
// ---------------------------------------------------------------------------------------------

#[test]
fn a_store_written_uncompressed_reads_the_same_with_compression_on_and_shrinks_to_a_third() {
    let kept = Kept::new();
    // As a build from before compression leaves it: an image and a journal of records after it.
    let expected = {
        let (store, mut w) = kept.open();
        fill(&mut w, 0..200);
        w.compact().unwrap();
        fill(&mut w, 200..240);
        rows(&store)
    };
    assert_eq!(kept.image_payload()[0], FORM_V1);
    assert!(
        kept.record_payloads(201)
            .iter()
            .all(|record| record[0] == FORM_V1)
    );
    let before = kept.on_disk();
    {
        let (store, mut w) = kept.open();
        w.keep_compressed(true);
        assert!(
            rows(&store) == expected,
            "every row reads the same with compression on"
        );
        w.compact().unwrap();
        assert!(rows(&store) == expected, "and after the compaction");
    }
    assert_eq!(kept.image_payload()[0], COMPRESSED);
    let (store, _w) = kept.open();
    assert!(
        rows(&store) == expected,
        "and after an open of the compressed image"
    );
    let after = kept.on_disk();
    assert!(
        after * 3 <= before,
        "{before} bytes before the compaction, {after} after it"
    );
}

// ---------------------------------------------------------------------------------------------
// The Setting off
// ---------------------------------------------------------------------------------------------

#[test]
fn each_record_says_its_own_form_and_switched_off_the_store_writes_the_form_from_before() {
    let (switched, never) = (Kept::new(), Kept::new());
    let plain = {
        let (_store, mut w) = never.open();
        (1..=3).for_each(|n| drop(w.apply(note(n)).unwrap()));
        let records = never.record_payloads(1);
        w.compact().unwrap();
        records
    };
    {
        let (_store, mut w) = switched.open();
        assert!(
            !w.keeps_compressed(),
            "a store compresses only once its caller says so"
        );
        for (n, on) in [(1, false), (2, true), (3, false)] {
            w.keep_compressed(on);
            w.apply(note(n)).unwrap();
        }
        let records = switched.record_payloads(1);
        let forms: Vec<u8> = records.iter().map(|record| record[0]).collect();
        assert_eq!(
            forms,
            [FORM_V1, COMPRESSED, FORM_V1],
            "one journal holds both"
        );
        assert_eq!(
            [&records[0], &records[2]],
            [&plain[0], &plain[2]],
            "byte for byte"
        );
        w.keep_compressed(true);
        w.compact().unwrap();
        assert_eq!(switched.image_payload()[0], COMPRESSED);
        w.keep_compressed(false);
        w.compact().unwrap();
    }
    assert_eq!(never.image_payload()[0], FORM_V1);
    assert!(
        switched.image_payload() == never.image_payload(),
        "byte for byte, the image too"
    );
}

// ---------------------------------------------------------------------------------------------
// Compression is invisible
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum Step {
    Act(u64),
    Note(u64),
    Switch(bool),
    Compact,
    /// The image written beside the writer: it ends at a later compaction or at the close.
    CompactBeside,
    Reopen,
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        3 => (0..40u64).prop_map(Step::Act),
        3 => (0..6u64).prop_map(Step::Note),
        3 => any::<bool>().prop_map(Step::Switch),
        1 => Just(Step::Compact),
        2 => Just(Step::CompactBeside),
        2 => Just(Step::Reopen),
    ]
}

/// One store under the steps of a run. A handle starts uncompressed, so a store that switches says
/// it again after an open, as the Gate does.
struct Run {
    kept: Kept,
    switches: bool,
    on: bool,
    open: Option<(Store, WriteHandle)>,
}

impl Run {
    fn new(switches: bool) -> Run {
        let kept = Kept::new();
        let open = Some(kept.open());
        Run {
            kept,
            switches,
            on: false,
            open,
        }
    }

    fn take(&mut self, step: &Step) {
        if let Step::Reopen = step {
            self.open = None;
            self.open = Some(self.kept.open());
        }
        if let Step::Switch(on) = step {
            self.on = *on && self.switches;
        }
        let (_, w) = self.open.as_mut().unwrap();
        w.keep_compressed(self.on);
        match step {
            Step::Act(n) => drop(w.apply(act(*n)).unwrap()),
            Step::Note(n) => drop(w.apply(note(*n)).unwrap()),
            Step::Compact => drop(w.compact().unwrap()),
            Step::CompactBeside => drop(w.compact_past_image_beside(0).unwrap()),
            Step::Switch(_) | Step::Reopen => {}
        }
    }

    fn reads(&self) -> (u64, Vec<(RowKey, Row)>) {
        let (store, _) = self.open.as_ref().unwrap();
        (store.snapshot().seq(), rows(store))
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 48, ..ProptestConfig::default() })]
    #[test]
    fn a_store_that_switches_compression_reads_as_one_that_never_compressed(
        steps in proptest::collection::vec(step(), 1..14),
    ) {
        let (mut switches, mut never) = (Run::new(true), Run::new(false));
        for step in steps.iter().chain([&Step::Reopen]) {
            switches.take(step);
            never.take(step);
            prop_assert!(switches.reads() == never.reads(), "after {step:?} of {steps:?}");
        }
        // The whole moment too, not its rows alone: feed, cursors, uses. Both write it uncompressed.
        for run in [&mut switches, &mut never] {
            run.on = false;
            run.take(&Step::Compact);
        }
        prop_assert!(switches.kept.image_payload() == never.kept.image_payload());
    }
}

// ---------------------------------------------------------------------------------------------
// (c) ST-2 on compressed frames
// ---------------------------------------------------------------------------------------------

/// A store of two notes, each a compressed record; gives its rows after the first and after both.
fn two_notes(kept: &Kept) -> [Vec<(RowKey, Row)>; 2] {
    let (store, mut w) = kept.open();
    w.keep_compressed(true);
    let read = [1, 2].map(|n| {
        w.apply(note(n)).unwrap();
        rows(&store)
    });
    assert!(
        kept.record_payloads(1)
            .iter()
            .all(|record| record[0] == COMPRESSED)
    );
    read
}

#[test]
fn a_compressed_record_cut_at_any_byte_is_dropped_whole_and_nothing_before_it_is() {
    let kept = Kept::new();
    let [one, two] = two_notes(&kept);
    let bytes = fs::read(kept.journal()).unwrap();
    let last = frames(&bytes).pop().unwrap();
    for cut in last.clone() {
        fs::write(kept.journal(), &bytes[..cut]).unwrap();
        assert!(rows(&kept.open().0) == one, "cut at byte {cut} of {last:?}");
        assert_eq!(
            fs::read(kept.journal()).unwrap(),
            bytes[..last.start],
            "cut at byte {cut}"
        );
    }
    fs::write(kept.journal(), &bytes).unwrap();
    assert!(rows(&kept.open().0) == two, "the whole frame");

    // The same cuts of a record that another follows refuse the open and leave the file alone.
    let first = frames(&bytes)[1].clone();
    for cut in first.start + 1..first.end {
        let damaged = [&bytes[..cut], &bytes[first.end..]].concat();
        fs::write(kept.journal(), &damaged).unwrap();
        assert_eq!(
            kept.refused(),
            words::DAMAGED,
            "the first record without {cut}..{}",
            first.end
        );
        assert!(fs::read(kept.journal()).unwrap() == damaged);
    }
}

#[test]
fn a_compressed_image_cut_or_changed_at_any_byte_refuses_the_open() {
    let kept = Kept::new();
    let [_, two] = two_notes(&kept);
    drop(kept.open().1.compact().unwrap());
    assert_eq!(
        kept.image_payload()[0],
        FORM_V1,
        "no word of the caller, no compression"
    );
    let (_store, mut w) = kept.open();
    w.keep_compressed(true);
    w.compact().unwrap();
    drop((_store, w));
    assert_eq!(kept.image_payload()[0], COMPRESSED);
    let (path, _) = kept.image();
    let bytes = fs::read(&path).unwrap();
    for at in 0..bytes.len() {
        fs::write(&path, &bytes[..at]).unwrap();
        assert_eq!(kept.refused(), words::DAMAGED, "cut at byte {at}");
        let mut changed = bytes.clone();
        changed[at] ^= 1;
        fs::write(&path, &changed).unwrap();
        assert_eq!(kept.refused(), words::DAMAGED, "byte {at} changed");
    }
    fs::write(&path, &bytes).unwrap();
    assert!(rows(&kept.open().0) == two, "the whole image");
}

/// Compressed bytes that are cut and THEN sealed: every check of the frame and of the key passes, so
/// only the reader of the compressed form can tell.
#[test]
fn compressed_bytes_cut_under_their_seal_refuse_the_open_and_are_never_taken_for_a_torn_tail() {
    let kept = Kept::new();
    two_notes(&kept);
    let bytes = fs::read(kept.journal()).unwrap();
    let last = frames(&bytes).pop().unwrap();
    let payload = kept.record_payloads(1).pop().unwrap();
    // A zstd frame that names a length no memory holds, and nothing after its header.
    let mut endless = vec![COMPRESSED, 0x28, 0xb5, 0x2f, 0xfd, 0xe0];
    endless.extend_from_slice(&(1u64 << 62).to_le_bytes());
    let longer = [&payload[..], b"more"].concat();
    let cuts = (0..payload.len()).map(|cut| payload[..cut].to_vec());
    for wrong in cuts.chain([longer, endless]) {
        let written = [&bytes[..last.start], &frame(&kept.key.seal(2, &wrong))].concat();
        fs::write(kept.journal(), &written).unwrap();
        assert_eq!(
            kept.refused(),
            words::DAMAGED,
            "{} of {} bytes",
            wrong.len(),
            payload.len()
        );
        assert!(
            fs::read(kept.journal()).unwrap() == written,
            "the journal is left as it was"
        );
    }

    // The image the same way: the head of the journal names the hash of what is sealed.
    fs::write(kept.journal(), &bytes).unwrap();
    let (_store, mut w) = kept.open();
    w.keep_compressed(true);
    w.compact().unwrap();
    drop((_store, w));
    let ((path, generation), payload) = (kept.image(), kept.image_payload());
    let sealed = fs::read(&path).unwrap()[FRAME_HEAD..].to_vec();
    let head = kept
        .key
        .open(0, &fs::read(kept.journal()).unwrap()[FRAME_HEAD..])
        .unwrap();
    let named = file_hash(&sealed);
    let at = head
        .windows(32)
        .position(|part| *part == named)
        .expect("the head names the image");
    for cut in 0..payload.len() {
        let sealed = kept.key.seal(image_piece(generation), &payload[..cut]);
        let mut head = head.clone();
        head[at..at + 32].copy_from_slice(&file_hash(&sealed));
        fs::write(&path, frame(&sealed)).unwrap();
        fs::write(kept.journal(), frame(&kept.key.seal(0, &head))).unwrap();
        assert_eq!(
            kept.refused(),
            words::DAMAGED,
            "{cut} of {} bytes",
            payload.len()
        );
    }
}
