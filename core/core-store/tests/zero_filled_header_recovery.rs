//! Torn journal headers on disk: a writer repairs once, a reader only observes the prefix.

use core_base::fingerprint::{Id, Purpose, file_hash};
use core_base::register::Name;
use core_rows::scope::{Moment, Place};
use core_secret::FileKey;
use core_store::{Batch, Change, Draft, Landed, RowKey, Stamp, Store, StoreFiles, words};
use std::fs;
use std::sync::Arc;
use tempfile::{TempDir, tempdir};

const BUILD: &str = "trial-build-1";
const JOURNAL: &str = "oneiron.journal";
const LENGTH_HEAD: usize = 8;
const FRAME_HEAD: usize = LENGTH_HEAD + 32;

fn key(name: &str) -> RowKey {
    RowKey::new(Name::new("test.thing"), name.as_bytes())
}

fn put(name: &str, value: &str) -> Change {
    let id = Id::of(Purpose::new("test.store"), &[b"x"]);
    let stamp = Stamp {
        who: id,
        when: Moment(1),
        basis: id,
        machine: id,
    };
    let draft = Draft::of(
        key(name),
        Name::new("test.kind"),
        Place::whole_world(id),
        &value.to_string(),
    );
    Change::from_batch(Batch::new().put(draft), &stamp)
}

fn valid_header(frame: &[u8]) -> bool {
    file_hash(&frame[..4])[..4] == frame[4..LENGTH_HEAD]
}

fn check_one_frame(frame: &[u8]) {
    assert!(valid_header(frame));
    let len = u32::from_le_bytes(frame[..4].try_into().unwrap()) as usize;
    assert_eq!(frame.len(), FRAME_HEAD + len);
    assert_eq!(
        file_hash(&frame[FRAME_HEAD..])[..],
        frame[LENGTH_HEAD..FRAME_HEAD]
    );
}

/// Three consecutive record frames, the middle one optionally carrying waiting reads.
struct Journal {
    key: Arc<FileKey>,
    prefix: Vec<u8>,
    frame: Vec<u8>,
    later: Vec<u8>,
}

impl Journal {
    fn written(reads: &[&str]) -> Self {
        let dir = tempdir().unwrap();
        let path = dir.path().join(JOURNAL);
        let key = Arc::new(FileKey::generate());
        let (store, mut writer) = Store::open(dir.path(), key.clone(), BUILD).unwrap();
        writer.apply(put("a", "1")).unwrap();
        let prefix = fs::read(&path).unwrap();
        for name in reads {
            assert!(matches!(
                writer.apply_or_wait(put(name, "read")).unwrap(),
                Landed::Waiting(_)
            ));
        }
        assert_eq!(store.durable_seq(), 1);
        writer.apply(put("w", "write")).unwrap();
        assert_eq!(store.durable_seq(), 2 + reads.len() as u64);
        let end = fs::metadata(&path).unwrap().len() as usize;
        writer.apply(put("later", "3")).unwrap();
        drop((store, writer));
        let mut bytes = fs::read(path).unwrap();
        let later = bytes.split_off(end);
        let frame = bytes.split_off(prefix.len());
        assert_eq!(bytes, prefix);
        check_one_frame(&frame);
        check_one_frame(&later);
        Self {
            key,
            prefix,
            frame,
            later,
        }
    }

    /// Make a fresh stamped folder for every open, with this exact journal on disk.
    fn copy(&self, bytes: &[u8]) -> TempDir {
        let dir = tempdir().unwrap();
        drop(Store::open(dir.path(), self.key.clone(), BUILD).unwrap());
        fs::write(dir.path().join(JOURNAL), bytes).unwrap();
        dir
    }

    fn cut(&self, k: usize) -> Vec<u8> {
        let mut frame = self.frame.clone();
        frame[k..].fill(0);
        assert_ne!(frame[..LENGTH_HEAD], [0; LENGTH_HEAD]);
        assert!(
            !valid_header(&frame),
            "cut {k}: {:?}",
            &frame[..LENGTH_HEAD]
        );
        [self.prefix.as_slice(), &frame].concat()
    }

    fn check_refused(&self, bytes: &[u8]) {
        let dir = self.copy(bytes);
        let refusal = Store::open(dir.path(), self.key.clone(), BUILD)
            .err()
            .expect("damaged journal opened");
        assert_eq!(refusal.word, words::DAMAGED);
        assert_eq!(fs::read(dir.path().join(JOURNAL)).unwrap(), bytes);
    }
}

#[test]
fn bad_header_followed_by_an_intact_frame_refuses() {
    let journal = Journal::written(&[]);
    let mut bytes = journal.cut(1);
    bytes.extend_from_slice(&journal.later);
    journal.check_refused(&bytes);
}

// A damaged head must refuse, not be rewritten over the records after it.
#[test]
fn a_damaged_journal_head_with_records_after_it_refuses_the_open() {
    let journal = Journal::written(&[]);
    let mut bytes = journal.prefix.clone();
    bytes[4..LENGTH_HEAD].fill(0);
    assert!(!valid_header(&bytes), "the head bytes are damaged");
    journal.check_refused(&bytes);
}

mod crash_recovery {
    use super::*;
    use core_store::{FolderFiles, OpenedAs, Relaxed, View};

    fn value(store: &Store, name: &str) -> Option<String> {
        store.snapshot().get(&key(name))?.read()
    }

    // Observe the same bytes twice: once without the writer lock, then as the
    // repairing writer. A subsequent append must start at the cut, not at EOF.
    fn recover_group(j: &Journal, tail: &[u8]) {
        let bytes = [j.prefix.as_slice(), tail].concat();
        let dir = j.copy(&bytes);
        let path = dir.path().join(JOURNAL);
        let lock = FolderFiles::new(dir.path()).lock_writer().unwrap();
        let mode = Relaxed {
            second_reader: true,
            ..Relaxed::default()
        };
        let opened = Store::open_on_as(
            Arc::new(FolderFiles::new(dir.path())),
            j.key.clone(),
            BUILD,
            mode,
        )
        .unwrap();
        let OpenedAs::Reader(reader) = opened else {
            panic!("expected a reader")
        };
        assert_eq!(reader.durable_seq(), 1);
        assert_eq!(value(&reader, "a").as_deref(), Some("1"));
        assert!(reader.feed_since(1).is_empty());
        assert_eq!(fs::read(&path).unwrap(), bytes);
        drop((reader, lock));

        let (store, mut writer) = Store::open(dir.path(), j.key.clone(), BUILD).unwrap();
        assert_eq!(fs::read(&path).unwrap(), j.prefix);
        assert_eq!(store.durable_seq(), 1);
        assert_eq!(writer.apply(put("next", "2")).unwrap().seq, 2);
        drop((store, writer));
        let repaired = fs::read(&path).unwrap();
        let (store, _writer) = Store::open(dir.path(), j.key.clone(), BUILD).unwrap();
        assert_eq!(store.durable_seq(), 2);
        assert_eq!(store.feed_since(1).len(), 1);
        assert_eq!(value(&store, "a").as_deref(), Some("1"));
        assert_eq!(value(&store, "next").as_deref(), Some("2"));
        for name in ["r1", "r2", "w"] {
            assert_eq!(value(&store, name), None);
        }
        assert_eq!(fs::read(&path).unwrap(), repaired);
    }

    #[test]
    fn truncated_group_at_each_frame_boundary_is_cut_only_by_the_writer() {
        let j = Journal::written(&["r1", "r2"]);
        for n in [
            1,
            LENGTH_HEAD - 1,
            LENGTH_HEAD,
            FRAME_HEAD - 1,
            FRAME_HEAD,
            j.frame.len() - 1,
        ] {
            recover_group(&j, &j.frame[..n]);
        }
    }

    #[test]
    fn zero_filled_group_tail_including_the_length_is_repaired_once() {
        let j = Journal::written(&["r1", "r2"]);
        recover_group(&j, &vec![0; j.frame.len()]);
        recover_group(&j, &j.cut(4)[j.prefix.len()..]);
    }

    #[test]
    fn bad_payload_is_discarded_only_at_eof() {
        let mut j = Journal::written(&["r1", "r2"]);
        j.frame[FRAME_HEAD] ^= 1;
        recover_group(&j, &j.frame);
        let mut bytes = [j.prefix.as_slice(), &j.frame].concat();
        // Even a torn next frame means the bad record was not the last append.
        bytes.push(j.later[0]);
        j.check_refused(&bytes);
        bytes.extend_from_slice(&j.later[1..]);
        j.check_refused(&bytes);
    }

    #[test]
    fn zero_length_header_with_surviving_record_bytes_is_not_empty_space() {
        let mut j = Journal::written(&[]);
        j.frame[..LENGTH_HEAD].fill(0);
        j.check_refused(&[j.prefix.as_slice(), &j.frame].concat());
    }

    #[test]
    fn an_intact_but_repeated_or_skipped_frame_is_not_a_torn_append() {
        let j = Journal::written(&[]);
        j.check_refused(&[j.prefix.as_slice(), &j.frame, &j.frame].concat());
        j.check_refused(&[j.prefix.as_slice(), &j.later].concat());
    }

    #[test]
    fn a_zeroed_first_head_can_restart_an_empty_store() {
        let dir = tempdir().unwrap();
        let path = dir.path().join(JOURNAL);
        let fk = Arc::new(FileKey::generate());
        drop(Store::open(dir.path(), fk.clone(), BUILD).unwrap());
        let mut head = fs::read(&path).unwrap();
        check_one_frame(&head);
        head.fill(0);
        fs::write(&path, head).unwrap();
        let (store, mut writer) = Store::open(dir.path(), fk.clone(), BUILD).unwrap();
        assert_eq!(store.durable_seq(), 0);
        check_one_frame(&fs::read(&path).unwrap());
        assert_eq!(writer.apply(put("a", "first")).unwrap().seq, 1);
        drop((store, writer));
        let (store, _writer) = Store::open(dir.path(), fk, BUILD).unwrap();
        assert_eq!(value(&store, "a").as_deref(), Some("first"));
    }

    #[test]
    fn a_stale_compaction_candidate_cannot_roll_back_a_replaced_row() {
        let dir = tempdir().unwrap();
        let path = dir.path().join(JOURNAL);
        let tmp = dir.path().join("oneiron.journal.tmp");
        let fk = Arc::new(FileKey::generate());
        let (store, mut writer) = Store::open(dir.path(), fk.clone(), BUILD).unwrap();
        writer.apply(put("a", "old")).unwrap();
        writer.compact().unwrap();
        let old = fs::read(&path).unwrap();
        writer.apply(put("a", "current")).unwrap();
        writer.compact().unwrap();
        writer.apply(put("b", "tail")).unwrap();
        drop((store, writer));
        let published = fs::read(&path).unwrap();
        fs::write(&tmp, old).unwrap();
        let (store, _writer) = Store::open(dir.path(), fk, BUILD).unwrap();
        assert_eq!(store.durable_seq(), 3);
        assert_eq!(value(&store, "a").as_deref(), Some("current"));
        assert_eq!(value(&store, "b").as_deref(), Some("tail"));
        assert_eq!(fs::read(path).unwrap(), published);
        assert!(!tmp.exists());
    }
}
