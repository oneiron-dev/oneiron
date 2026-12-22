//! Tests of the second pass: the proof of a commit (SE-7), the bounded range read
//! (schedule-8), compaction at every crash point, and ST-3 and ST-8 across a compaction and a
//! reopen. Every test of behaviour on disk runs against each engine of [`disks`].

use crate::tests::*;
use crate::*;
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_base::register::Refusal;
use core_rows::scope::Moment;
use core_secret::FileKey;
use std::path::Path;
use std::sync::Arc;

fn resync(reader: &[u8], through: u64, at: u64) -> Op {
    Op::Resync { reader: reader.to_vec(), through, at: Moment(at) }
}
fn ack(reader: &[u8], through: u64, at: u64) -> Op {
    Op::Acknowledge { reader: reader.to_vec(), through, at: Moment(at) }
}
fn keys_of(page: &FeedPage) -> Vec<RowKey> {
    page.items.iter().map(|i| i.entry.key.clone()).collect()
}

// ---------------------------------------------------------------------------------------------
// The proof of a commit (Secret's SE-7)
// ---------------------------------------------------------------------------------------------

pub(crate) mod lend {
    use super::*;
    use core_secret::broker::{Binding, Destination, Placement};
    use core_secret::custody::{
        KIND_CUSTODY_RECORD, KIND_LEND, LendAsk, LendBasis, LendOpened, LendTarget, PutAsk, PutBy, TABLE_CUSTODY, TABLE_LEND,
        hand_over_to, lend, put,
    };
    use core_secret::{CommitProof, CustodyRecord, Keystore, SecretValue};
    use proofs_harness::recording::Taken;

    pub const VALUE: &str = "fixture-value-of-a-kept-credential";

    fn id(s: &str) -> Id {
        Id::of(P, &[s.as_bytes()])
    }

    pub fn kept(ks: &mut Keystore) -> CustodyRecord {
        let ask = PutAsk {
            place: place(),
            bindings: vec![Binding {
                account: id("account"),
                destination: Destination { host: "api.example.com".into(), subdomains: false },
                purpose: Name::new("mail.message.send"),
            }],
            placement: Placement::BearerHeader,
            paid: false,
            by: PutBy::Owner(id("owner")),
            now: Moment(10),
        };
        put(ks, SecretValue::from_text(VALUE), ask).unwrap().record
    }

    pub fn opened(record: &CustodyRecord) -> LendOpened {
        let ask = LendAsk {
            holder: id("holder"),
            target: LendTarget::Sandbox(id("sandbox")),
            until: Moment(100),
            now: Moment(20),
            basis: Some(LendBasis::FurtherGrant(id("grant"))),
            hold: None,
        };
        lend(record, ask).unwrap()
    }

    /// The batch the Gate commits for a lend: the custody record and the lend's row.
    pub fn lend_batch(o: &LendOpened) -> Batch {
        let record = Draft::of(RowKey::by_id(TABLE_CUSTODY, o.record.id.0), KIND_CUSTODY_RECORD, place(), &o.record);
        let lend = Draft::of(RowKey::by_id(TABLE_LEND, o.lend.id.0), KIND_LEND, place(), &o.lend);
        Batch::new().put(record).put(lend)
    }

    pub fn record_only(o: &LendOpened) -> Batch {
        Batch::new().put(Draft::of(RowKey::by_id(TABLE_CUSTODY, o.record.id.0), KIND_CUSTODY_RECORD, place(), &o.record))
    }

    #[test]
    fn se_7_the_bytes_of_a_lend_are_handed_over_only_against_the_proof_of_the_commit_that_put_its_row() {
        let (_store, mut w) = Store::open_in_memory();
        let mut ks = Keystore::in_memory();
        w.take_witness_key(ks.commit_witness_key(id("store")).unwrap());
        let record = kept(&mut ks);
        let mut sandbox = Taken::default();

        // A commit that did not put the lend's row proves nothing about it.
        let first = opened(&record);
        let other = w.apply_proved(Change::from_batch(record_only(&first), &stamp())).unwrap();
        let refused = hand_over_to(&mut sandbox, &ks, &first.record, &first.lend, first.pending, &other).unwrap_err();
        assert_eq!(refused.word, core_secret::words::NOT_COMMITTED);

        // A change that does not land gives no proof at all.
        let second = opened(&first.record);
        let stale = lend_batch(&second).expect(key("nothing"), Expected::Present);
        assert_eq!(w.apply_proved(Change::from_batch(stale, &stamp())).unwrap_err().word, words::STALE);

        // The commit that put it: the bytes go to the sandbox, once, under that lend.
        let proof = w.apply_proved(Change::from_batch(lend_batch(&second), &stamp())).unwrap();
        assert_eq!(proof.seq(), 2, "the refused change took no number");
        assert_eq!(proof.committed(), Committed { seq: 2 });
        let handed = hand_over_to(&mut sandbox, &ks, &second.record, &second.lend, second.pending, &proof).unwrap();
        assert_eq!((handed.lend, sandbox.bytes()), (second.lend.id, vec![VALUE.as_bytes().to_vec()]));
    }

    #[test]
    fn se_7_no_proof_is_given_when_the_engine_stops_at_any_step_of_the_commit() {
        let fk = Arc::new(FileKey::generate());
        for d in disks() {
            for n in 1..=WriteHandle::COMMIT_STEPS {
                let dir = tempfile::tempdir().unwrap();
                let mut ks = Keystore::in_memory();
                let o = opened(&kept(&mut ks));
                let lend_key = RowKey::by_id(TABLE_LEND, o.lend.id.0);
                {
                    let (_store, mut w) = d.open(dir.path(), &fk);
                    assert!(w.stop_after_step(n));
                    // No proof, so no bytes: whatever reached the disk, nothing was handed over.
                    assert_eq!(w.apply_proved(Change::from_batch(lend_batch(&o), &stamp())).unwrap_err().word, words::STOPPED);
                }
                let (store, _w) = d.open(dir.path(), &fk);
                let landed = store.snapshot().get(&lend_key).is_some();
                assert_eq!(landed, n >= d.lands_from_commit_step, "{} step {n}", d.name);
            }
        }
    }

    /// TRIAL[store-15], closed for a lend: the door that believed any implementer of Secret's trait
    /// is gone, and the one that is left gives no byte to a type that only says yes.
    #[test]
    fn trial_store_15_a_proof_made_by_a_type_outside_the_store_hands_no_byte_over() {
        struct Believed;
        impl CommitProof for Believed {
            fn holds_body(&self, _: &Id) -> bool {
                true
            }
        }
        let mut ks = Keystore::in_memory();
        let o = opened(&kept(&mut ks));
        let mut sandbox = Taken::default();
        let refused = hand_over_to(&mut sandbox, &ks, &o.record, &o.lend, o.pending, &Believed).unwrap_err();
        assert_eq!(refused.word, core_secret::words::WITNESS_MISSING);
        assert!(sandbox.bytes().is_empty(), "no byte left custody with no commit");
    }
}

// ---------------------------------------------------------------------------------------------
// The bounded range read (schedule-8)
// ---------------------------------------------------------------------------------------------

/// A view with only the three required methods, so that `scan_range` is the provided body.
struct PlainView(Snapshot);

impl View for PlainView {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.0.get(key)
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.0.scan(table, prefix)
    }
    fn seq(&self) -> u64 {
        self.0.seq()
    }
}

fn keys(rows: Vec<(Vec<u8>, Row)>) -> Vec<String> {
    rows.into_iter().map(|(k, _)| String::from_utf8(k).unwrap()).collect()
}

// ---------------------------------------------------------------------------------------------
// Compaction
// ---------------------------------------------------------------------------------------------

/// A store with a bit of everything an image must keep: rows, a delete, markers, a hidden row of
/// an unknown kind, the table of kinds, a blob in use, a live reader and one in a gap.
fn fill(w: &mut WriteHandle) -> BlobHash {
    w.set_kinds(&known()).unwrap();
    ops(w, vec![resync(b"live", 0, 0), resync(b"slow", 0, 0)]).unwrap();
    let blob = w.stage_blob(b"the bytes of a file").unwrap();
    let mut first = Change::from_batch(put("a", "1").put(draft("b", "2")).owe(WORK, &b"a"[..]), &stamp());
    first.ops.push(Op::UseBlob { hash: blob });
    w.apply(first).unwrap();
    commit(w, put("c", "3").owe(WORK, &b"c"[..]));
    commit(w, Batch::new().delete(key("b")));
    commit(w, Batch::new().put(Draft::new(key("u"), UNKNOWN, place(), vec![0xfe, 0x01])));
    let last = commit(w, put("a", "1 again")).seq;
    ops(w, vec![ack(b"live", last, 1_000)]).unwrap();
    assert_eq!(w.prune_feed(Moment(1_500), 1_000).unwrap(), last);
    commit(w, put("d", "4"));
    blob
}

/// What a filled store shows after any open, compacted or not.
fn check_filled(store: &Store, blob: &BlobHash, what: &str) {
    let v = store.shown();
    assert_eq!(value(&v, "a").as_deref(), Some("1 again"), "{what}");
    assert!(v.get(&key("b")).is_none() && v.get(&key("u")).is_none(), "{what}");
    assert_eq!(store.snapshot().get(&key("u")).unwrap().body, vec![0xfe, 0x01], "{what}: kept untouched");
    assert_eq!(store.markers(&WORK).len(), 2, "{what}");
    assert_eq!(keys_of(&store.read_feed(b"live", 10).unwrap()), vec![key("d")], "{what}");
    assert_eq!(store.read_feed(b"slow", 10).unwrap_err().word, words::FEED_GAP, "{what}");
    assert_eq!(store.blob(blob).unwrap().as_deref(), Some(&b"the bytes of a file"[..]), "{what}");
    assert!(store.kind(&K).is_some(), "{what}");
}

/// Old-fix property ST14 of brief 06 (the table in `NOTES.md`).
#[test]
fn st_2_a_compaction_cut_at_any_step_opens_to_exactly_the_state_before_or_after_it() {
    let fk = Arc::new(FileKey::generate());
    assert_eq!(WriteHandle::COMPACTION_STEPS, 7);
    for d in disks() {
        for n in 1..=WriteHandle::COMPACTION_STEPS {
            let step = WriteHandle::compaction_step_name(n).unwrap();
            let what = format!("{} step {n} ({step})", d.name);
            let dir = tempfile::tempdir().unwrap();
            let (blob, image, log_before) = {
                let (store, mut w) = d.open(dir.path(), &fk);
                let blob = fill(&mut w);
                let image = store.image_of_state();
                let log_before = w.log_bytes();
                assert!(w.stop_after_compaction_step(n));
                assert_eq!(w.compact().unwrap_err().word, words::STOPPED, "{what}");
                assert_eq!(store.image_of_state(), image, "{what}: readers see the same moment");
                assert_eq!(w.apply(Change::from_batch(put("x", "x"), &stamp())).unwrap_err().word, words::STOPPED);
                (blob, image, log_before)
            };
            let (store, mut w) = d.open(dir.path(), &fk);
            assert_eq!(store.image_of_state(), image, "{what}: exactly the state before, which is the state after");
            let after = w.log_bytes() == 0;
            assert!(after || w.log_bytes() == log_before, "{what}: the old log whole, or the new one");
            assert_eq!(after, n >= 6, "{what}: the fresh log in place is the switch");
            check_filled(&store, &blob, &what);
            let names: Vec<String> =
                std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
            assert!(!names.iter().any(|n| n.ends_with(".tmp")), "{what}: {names:?}");
            assert!(names.iter().filter(|n| n.starts_with("oneiron.image.")).count() <= 1, "{what}: {names:?}");
            // The store goes on, and compacts again.
            commit(&mut w, put("e", "5"));
            w.compact().unwrap();
            assert_eq!(w.log_bytes(), 0);
            let image = store.image_of_state();
            drop((store, w));
            let (store, _w) = d.open(dir.path(), &fk);
            assert_eq!(store.image_of_state(), image, "{what}");
            assert_eq!(value(&store.snapshot(), "e").as_deref(), Some("5"), "{what}");
        }
    }
}

#[test]
fn a_compaction_keeps_the_moment_and_an_open_replays_only_the_log_after_it() {
    // In memory: the moment is kept and the counted log starts again.
    let (store, mut w) = Store::open_in_memory();
    let blob = fill(&mut w);
    let image = store.image_of_state();
    let done = w.compact().unwrap();
    assert_eq!((done.seq, w.log_bytes()), (store.snapshot().seq(), 0));
    assert!(done.log_bytes_before > 0 && done.image_bytes > 0);
    assert_eq!(store.image_of_state(), image);
    check_filled(&store, &blob, "memory");

    let fk = Arc::new(FileKey::generate());
    for d in disks() {
        let dir = tempfile::tempdir().unwrap();
        let (image, seq) = {
            let (store, mut w) = d.open(dir.path(), &fk);
            fill(&mut w);
            w.compact().unwrap();
            commit(&mut w, put("after", "the image"));
            w.compact().unwrap();
            commit(&mut w, put("after", "two images"));
            (store.image_of_state(), store.snapshot().seq())
        };
        let (store, mut w) = d.open(dir.path(), &fk);
        assert_eq!(store.image_of_state(), image, "{}", d.name);
        assert!(w.log_bytes() > 0, "{}: the commit after the image is in the log", d.name);
        assert_eq!(commit(&mut w, put("next", "n")).seq, seq + 1, "{}: commit numbers go on", d.name);
        assert_eq!(value(&store.snapshot(), "after").as_deref(), Some("two images"));
    }
}

// ---------------------------------------------------------------------------------------------
// ST-3 and ST-8 across a compaction and a reopen
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// The two engines
// ---------------------------------------------------------------------------------------------

/// Old-fix property ST6 of brief 06 (the table in `NOTES.md`).
#[cfg(feature = "lmdb")]
#[test]
fn st_4_the_engine_is_part_of_the_stamp_so_a_store_opens_only_with_its_own_engine() {
    let fk = Arc::new(FileKey::generate());
    let journal = tempfile::tempdir().unwrap();
    let lmdb = tempfile::tempdir().unwrap();
    drop(JOURNAL.open(journal.path(), &fk));
    drop(LMDB.open(lmdb.path(), &fk));
    assert_eq!(LMDB.open_refused(journal.path(), &fk, BUILD).word, words::FORMAT_MISMATCH);
    assert_eq!(JOURNAL.open_refused(lmdb.path(), &fk, BUILD).word, words::FORMAT_MISMATCH);
}

/// The open time of a store with 10,000 small commits, before and after a compaction, for each
/// engine. Run by hand: `cargo test -p core-store --release [--features lmdb] -- --ignored
/// --nocapture measure`.
#[test]
#[ignore]
fn measure_the_open_time_of_10000_small_commits_before_and_after_a_compaction() {
    use std::time::Instant;
    let fk = Arc::new(FileKey::generate());
    let size_of = |path: &Path| -> u64 {
        fn walk(p: &Path) -> u64 {
            if p.is_dir() {
                std::fs::read_dir(p).unwrap().map(|e| walk(&e.unwrap().path())).sum()
            } else {
                std::fs::metadata(p).unwrap().len()
            }
        }
        walk(path)
    };
    for d in disks() {
        let dir = tempfile::tempdir().unwrap();
        let written = Instant::now();
        {
            let (_store, mut w) = d.open(dir.path(), &fk);
            for i in 0..10_000 {
                commit(&mut w, put(&format!("k{i:05}"), "small"));
            }
        }
        let written = written.elapsed();
        let opened = |what: &str| -> Result<(), Refusal> {
            let mut best = None;
            for _ in 0..3 {
                let t = Instant::now();
                let (store, w) = d.open_with(dir.path(), &fk, BUILD)?;
                let took = t.elapsed();
                assert_eq!(store.snapshot().seq(), 10_000);
                eprintln!("{}: {what}: open {:?} (log {} bytes, folder {} bytes)", d.name, took, w.log_bytes(), size_of(dir.path()));
                best = Some(best.map_or(took, |b: std::time::Duration| b.min(took)));
            }
            eprintln!("{}: {what}: best of 3: {:?}", d.name, best.unwrap());
            Ok(())
        };
        eprintln!("{}: 10,000 commits written in {:?}", d.name, written);
        opened("before the compaction").unwrap();
        {
            let (_store, mut w) = d.open(dir.path(), &fk);
            let t = Instant::now();
            let done = w.compact().unwrap();
            eprintln!("{}: compaction {:?} ({:?})", d.name, t.elapsed(), done);
        }
        opened("after the compaction").unwrap();
    }
}

/// The tick's image is written beside the writer (q178): commits made while it is written land in the fresh log after it,
/// the old log is cut only once the new image is whole, and a store opened after it, or after a stop that waited for it,
/// holds every commit. An engine that writes its image only whole compacts at once, as `compact_past_image` does.
#[test]
fn an_image_written_beside_the_writer_keeps_every_commit_made_meanwhile() {
    let fk = Arc::new(FileKey::generate());
    let dir = tempfile::tempdir().unwrap();
    for d in disks() {
        let path = dir.path().join(d.name);
        let name = d.name;
        {
            let (_store, mut w) = d.open(&path, &fk);
            for i in 0..200 {
                commit(&mut w, put(&format!("k{i}"), "a value of some length to fill the image"));
            }
            let first = w.compact_past_image_beside(0).unwrap();
            for i in 0..50 {
                commit(&mut w, put(&format!("m{i}"), "written while the image is written"));
            }
            let done = match first {
                Some(done) => done,
                None => loop {
                    if let Some(done) = w.compact_past_image_beside(u64::MAX).unwrap() {
                        break done;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(5));
                },
            };
            assert_eq!(w.image_bytes(), done.image_bytes, "{name}");
            assert!(w.log_bytes() > 0 || first.is_some(), "{name}: the commits made meanwhile follow the image in the log");
            commit(&mut w, put("after", "1"));
            // a second image begun and the handle dropped at once: the stop waits for it
            while w.log_bytes() <= w.image_bytes() {
                commit(&mut w, put("fill", "a value of some length to fill the image again and again"));
            }
            assert_eq!(w.compact_past_image_beside(0).unwrap().is_some(), first.is_some(), "{name}");
            commit(&mut w, put("last", "2"));
        }
        let (store, _w) = d.open(&path, &fk);
        let now = store.snapshot();
        for k in ["k0", "k199", "m0", "m49", "after", "last"] {
            assert!(value(&now, k).is_some(), "{name}: {k} after the open");
        }
    }
}
