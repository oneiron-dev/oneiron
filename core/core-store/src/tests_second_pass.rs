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

#[test]
fn a_proof_of_commit_lists_the_bodies_the_commit_put_and_nothing_else() {
    let (store, mut w) = Store::open_in_memory();
    commit(&mut w, put("gone", "old"));
    let batch = put("a", "1")
        .put(draft("b", "first"))
        .put(draft("b", "second"))
        .delete(key("gone"))
        .owe(WORK, &b"a"[..]);
    let proof = w.apply_proved(Change::from_batch(batch, &stamp())).unwrap();
    let digest = |k: &str| core_secret::committed_body_digest(&store.snapshot().get(&key(k)).unwrap().body);
    let listed: Vec<Id> = proof.bodies().copied().collect();
    let mut expected = vec![digest("a"), digest("b")];
    expected.sort();
    assert_eq!(listed, expected, "a put overwritten in the same change, a delete and a marker are not listed");
    assert_eq!(value(&store.snapshot(), "b").as_deref(), Some("second"));
    // `apply` and `apply_proved` number commits alike.
    assert_eq!(commit(&mut w, put("c", "3")).seq, proof.seq() + 1);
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

/// Old-fix property ST21 of brief 06 (the table in `NOTES.md`).
#[test]
fn a_bounded_scan_reads_from_a_start_key_to_an_end_key_in_key_order_up_to_a_limit() {
    let (store, mut w) = Store::open_in_memory();
    w.set_kinds(&known()).unwrap();
    let mut batch = Batch::new();
    for k in ["a", "ab", "abc", "abd", "b", "ba", "bb", "c", "d"] {
        batch = batch.put(draft(k, k));
    }
    // A row of another table right after, and a row of an unknown kind inside the range.
    batch = batch.put(Draft::of(RowKey::new(Name::new("test.thinh"), &b"a"[..]), K, place(), &"x".to_string()));
    batch = batch.put(Draft::new(key("abe"), UNKNOWN, place(), vec![1, 2]));
    commit(&mut w, batch);
    let raw = store.snapshot();
    let shown = store.shown();

    assert_eq!(keys(raw.scan_range(&T, b"ab", Some(b"b"), 10)), ["ab", "abc", "abd", "abe"]);
    assert_eq!(keys(shown.scan_range(&T, b"ab", Some(b"b"), 10)), ["ab", "abc", "abd"], "a hidden row is not counted");
    assert_eq!(keys(shown.scan_range(&T, b"ab", Some(b"b"), 2)), ["ab", "abc"]);
    assert_eq!(keys(shown.scan_range(&T, b"b", None, 10)), ["b", "ba", "bb", "c", "d"], "to the end of the table only");
    assert_eq!(keys(shown.scan_range(&T, b"", Some(b"ab"), 10)), ["a"]);
    assert!(shown.scan_range(&T, b"c", Some(b"b"), 10).is_empty(), "an end before the start is an empty range");
    assert!(shown.scan_range(&T, b"a", None, 0).is_empty());

    // The provided body, the Snapshot's range read and the overlay's give the same answer.
    let mut overlay = Overlay::go_off_the_record(store.shown()).unwrap();
    overlay.write(key("abz"), Row::new(K, place(), stamp(), vec![])).unwrap();
    let plain = PlainView(store.shown());
    let ends: [&[u8]; 9] = [b"", b"a", b"ab", b"abd", b"abz", b"b", b"bz", b"c", b"zz"];
    for from in ends {
        for to in ends.iter().map(|t| Some(*t)).chain([None]) {
            for limit in [0, 1, 2, 3, 100] {
                let by_snapshot = shown.scan_range(&T, from, to, limit);
                assert_eq!(plain.scan_range(&T, from, to, limit), by_snapshot, "{from:?} {to:?} {limit}");
                let mut with_overlay: Vec<_> = by_snapshot.into_iter().map(|(k, _)| k).collect();
                let in_range = from <= &b"abz"[..] && to.is_none_or(|t| &b"abz"[..] < t);
                if in_range {
                    with_overlay.push(b"abz".to_vec());
                    with_overlay.sort();
                }
                with_overlay.truncate(limit);
                let got: Vec<_> = overlay.scan_range(&T, from, to, limit).into_iter().map(|(k, _)| k).collect();
                assert_eq!(got, with_overlay, "overlay {from:?} {to:?} {limit}");
            }
        }
    }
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

#[test]
fn a_compaction_runs_when_the_caller_s_limit_is_passed() {
    let fk = Arc::new(FileKey::generate());
    let dir = tempfile::tempdir().unwrap();
    let opened: Vec<(&str, (Store, WriteHandle))> = std::iter::once(("memory", Store::open_in_memory()))
        .chain(disks().into_iter().map(|d| (d.name, d.open(&dir.path().join(d.name), &fk))))
        .collect();
    for (name, (_store, mut w)) in opened {
        assert_eq!(w.compact_when_larger(0).unwrap(), None, "{name}: nothing to compact");
        commit(&mut w, put("a", "1"));
        commit(&mut w, put("b", "2"));
        let size = w.log_bytes();
        assert!(size > 0, "{name}");
        assert_eq!(w.compact_when_larger(size).unwrap(), None, "{name}: not larger than the limit");
        let done = w.compact_when_larger(size - 1).unwrap().unwrap();
        assert_eq!((done.log_bytes_before, done.seq, w.log_bytes()), (size, 2, 0), "{name}");
    }
}

/// The tick's compaction waits for a log as large as the last image (m3-write-flat-in-old-vault): with the
/// Setting alone as the limit an old vault wrote its whole image again every 64 MB of log. The image's bytes are
/// known again after an open, and the Setting stays the floor.
#[test]
fn the_tick_s_compaction_waits_for_a_log_as_large_as_the_image() {
    let fk = Arc::new(FileKey::generate());
    let dir = tempfile::tempdir().unwrap();
    for d in disks() {
        let path = dir.path().join(d.name);
        let name = d.name;
        let image = {
            let (_store, mut w) = d.open(&path, &fk);
            assert_eq!(w.image_bytes(), 0, "{name}: no image yet");
            for i in 0..40 {
                commit(&mut w, put(&format!("k{i}"), "a value of some length to fill the image"));
            }
            let floor = w.log_bytes() - 1;
            let done = w.compact_past_image(floor).unwrap().expect("no image yet: the floor alone");
            assert_eq!(w.image_bytes(), done.image_bytes, "{name}");
            commit(&mut w, put("x", "1"));
            assert!(w.log_bytes() < done.image_bytes, "{name}: one row is less than the image");
            assert_eq!(w.compact_past_image(0).unwrap(), None, "{name}: a log under the image waits");
            done.image_bytes
        };
        let (_store, mut w) = d.open(&path, &fk);
        assert_eq!(w.image_bytes(), image, "{name}: the image's bytes after an open");
        assert_eq!(w.compact_past_image(0).unwrap(), None, "{name}: still under the image after an open");
        let mut i = 0;
        while w.log_bytes() <= image {
            commit(&mut w, put(&format!("y{i}"), "a value of some length to fill the image"));
            i += 1;
        }
        assert_eq!(w.compact_past_image(u64::MAX).unwrap(), None, "{name}: the floor holds");
        assert!(w.compact_past_image(0).unwrap().is_some(), "{name}: a log past the image compacts");
        assert_eq!(w.compact_when_larger(0).unwrap(), None, "{name}: an erase's compaction is unchanged");
    }
}

/// Old-fix property ST24 of brief 06 (the table in `NOTES.md`).
#[test]
fn a_compacted_journal_follows_the_image_it_names_and_no_other() {
    let fk = Arc::new(FileKey::generate());
    let dir = tempfile::tempdir().unwrap();
    let image = |g: u64| dir.path().join(crate::journal::image_file(g));
    let head_only = {
        let other = tempfile::tempdir().unwrap();
        drop(JOURNAL.open(other.path(), &fk));
        journal_len(other.path())
    };
    let older_image_bytes = {
        let (_store, mut w) = JOURNAL.open(dir.path(), &fk);
        commit(&mut w, put("a", "1"));
        w.compact().unwrap();
        assert!(image(1).exists());
        // The head of a first journal names no image; this one names the image's hash.
        assert_eq!(journal_len(dir.path()), head_only + 32, "the fresh journal is its head alone");
        assert_eq!(w.log_bytes(), 0);
        commit(&mut w, put("b", "2"));
        w.compact().unwrap();
        assert!(image(2).exists() && !image(1).exists(), "the old image goes with the switch");
        let older = std::fs::read(image(2)).unwrap();
        commit(&mut w, put("c", "3"));
        w.compact().unwrap();
        older
    };
    // An image that is not the one the head names refuses the open; so does a missing one.
    let named = std::fs::read(image(3)).unwrap();
    std::fs::write(image(3), &older_image_bytes).unwrap();
    assert_eq!(JOURNAL.open_refused(dir.path(), &fk, BUILD).word, words::DAMAGED);
    std::fs::remove_file(image(3)).unwrap();
    assert_eq!(JOURNAL.open_refused(dir.path(), &fk, BUILD).word, words::DAMAGED);
    std::fs::write(image(3), &named).unwrap();
    // What an interrupted compaction leaves is removed at open.
    for leftover in ["oneiron.journal.tmp", "oneiron.image.4.tmp", "oneiron.image.9"] {
        std::fs::write(dir.path().join(leftover), b"left over").unwrap();
    }
    let (store, _w) = JOURNAL.open(dir.path(), &fk);
    assert_eq!(value(&store.snapshot(), "c").as_deref(), Some("3"));
    for leftover in ["oneiron.journal.tmp", "oneiron.image.4.tmp", "oneiron.image.9"] {
        assert!(!dir.path().join(leftover).exists(), "{leftover}");
    }
    // The image is sealed like every record.
    assert!(!any_file_holds(dir.path(), b"test.thing"));
}

// ---------------------------------------------------------------------------------------------
// ST-3 and ST-8 across a compaction and a reopen
// ---------------------------------------------------------------------------------------------

/// Old-fix property ST4 of brief 06 (the table in `NOTES.md`).
#[test]
fn st_3_a_marker_keeps_its_token_across_a_compaction_and_a_reopen() {
    let fk = Arc::new(FileKey::generate());
    for d in disks() {
        let dir = tempfile::tempdir().unwrap();
        let clear = |token| vec![Op::Clear { work: WORK, key: b"a".to_vec(), token }];
        let taken = {
            let (store, mut w) = d.open(dir.path(), &fk);
            commit(&mut w, put("a", "1").owe(WORK, &b"a"[..]));
            w.compact().unwrap();
            store.markers(&WORK).pop().unwrap()
        };
        let newer = {
            let (store, mut w) = d.open(dir.path(), &fk);
            assert_eq!(store.markers(&WORK), vec![taken.clone()], "{}: the same marker, the same token", d.name);
            commit(&mut w, put("a", "2").owe(WORK, &b"a"[..]));
            let newer = store.markers(&WORK).pop().unwrap();
            assert_ne!(newer.token, taken.token, "{}: commit numbers go on, so tokens never repeat", d.name);
            w.compact().unwrap();
            newer
        };
        let (store, mut w) = d.open(dir.path(), &fk);
        assert_eq!(ops(&mut w, clear(taken.token)).unwrap_err().word, words::MARKER_NOT_YOURS, "{}", d.name);
        ops(&mut w, clear(newer.token)).unwrap();
        w.compact().unwrap();
        drop((store, w));
        let (store, _w) = d.open(dir.path(), &fk);
        assert!(store.markers(&WORK).is_empty(), "{}", d.name);
    }
}

/// Old-fix property ST23 of brief 06 (the table in `NOTES.md`).
#[test]
fn st_8_a_cursor_never_moves_back_and_the_feed_keeps_its_order_and_its_gaps_across_a_compaction_and_a_reopen() {
    let fk = Arc::new(FileKey::generate());
    for d in disks() {
        let dir = tempfile::tempdir().unwrap();
        {
            let (store, mut w) = d.open(dir.path(), &fk);
            w.set_kinds(&known()).unwrap();
            ops(&mut w, vec![resync(b"r", 0, 0), resync(b"slow", 0, 0)]).unwrap(); // 1
            commit(&mut w, put("a", "1")); // 2
            commit(&mut w, put("b", "2")); // 3
            ops(&mut w, vec![ack(b"r", 2, 4_500)]).unwrap(); // 4
            // "slow" lay idle past retention: the feed is pruned to r's place, and slow is in a gap.
            assert_eq!(w.prune_feed(Moment(5_000), 1_000).unwrap(), 2);
            let before = store.read_feed(b"r", 10).unwrap();
            w.compact().unwrap();
            assert_eq!(store.read_feed(b"r", 10).unwrap(), before, "{}", d.name);
        }
        let (store, mut w) = d.open(dir.path(), &fk);
        assert_eq!(store.cursor(b"r"), Some(Cursor { through: 2, at: Moment(4_500) }), "{}", d.name);
        assert_eq!(store.feed_pruned_through(), 2, "{}: the prune floor is in the image", d.name);
        assert_eq!(store.read_feed(b"slow", 10).unwrap_err().word, words::FEED_GAP, "{}: the gap is kept", d.name);
        let page = store.read_feed(b"r", 10).unwrap();
        assert_eq!((keys_of(&page), page.through), (vec![key("b")], 4), "{}: what follows the cursor, once", d.name);
        ops(&mut w, vec![ack(b"r", page.through, 4_600)]).unwrap(); // 5
        commit(&mut w, put("c", "3")); // 6
        commit(&mut w, Batch::new().delete(key("a"))); // 7
        w.compact().unwrap();
        drop((store, w));

        let (store, mut w) = d.open(dir.path(), &fk);
        assert_eq!(ops(&mut w, vec![ack(b"r", 3, 4_700)]).unwrap_err().word, words::CURSOR_BACK, "{}", d.name);
        let page = store.read_feed(b"r", 10).unwrap();
        let seen: Vec<_> = page.items.iter().map(|i| (i.entry.seq, i.entry.key.clone(), i.entry.deleted)).collect();
        assert_eq!(seen, vec![(6, key("c"), false), (7, key("a"), true)], "{}: in commit order", d.name);
        let kept: Vec<u64> = store.feed_since(0).iter().map(|e| e.seq).collect();
        assert_eq!(kept, vec![3, 6, 7], "{}: the kept feed, in commit order", d.name);
        // The reader in the gap takes a fresh state and resyncs; nothing falls between.
        let fresh = store.snapshot();
        ops(&mut w, vec![resync(b"slow", fresh.seq(), 4_800)]).unwrap();
        commit(&mut w, put("d", "4"));
        assert_eq!(keys_of(&store.read_feed(b"slow", 10).unwrap()), vec![key("d")], "{}", d.name);
    }
}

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
