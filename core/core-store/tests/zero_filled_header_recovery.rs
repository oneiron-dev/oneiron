//! Torn journal headers on disk: a writer repairs once, a reader only observes the prefix.

use core_base::fingerprint::{Id, Purpose, file_hash};
use core_base::register::Name;
use core_rows::scope::{Moment, Place};
use core_secret::FileKey;
use core_store::{
    Batch, Change, Draft, FolderFiles, Landed, OpenedAs, Relaxed, RowKey, Stamp, Store, StoreFiles,
    View, words,
};
use std::fs;
use std::sync::Arc;
use tempfile::{TempDir, tempdir};

const BUILD: &str = "trial-build-1";
const JOURNAL: &str = "oneiron.journal";
const LENGTH_HEAD: usize = 8;
const FRAME_HEAD: usize = LENGTH_HEAD + 32;
const READS: [&str; 3] = ["r1", "r2", "r3"];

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

fn check_state(store: &Store, seq: u64) {
    let view = store.snapshot();
    assert_eq!(view.seq(), seq);
    assert_eq!(store.durable_seq(), seq);
    assert_eq!(
        view.get(&key("a")).unwrap().read::<String>().as_deref(),
        Some("1")
    );
    for name in READS.into_iter().chain(["w", "later"]) {
        assert!(view.get(&key(name)).is_none(), "unexpected {name}");
    }
    if seq == 1 {
        assert!(view.get(&key("next")).is_none());
    } else {
        assert_eq!(
            view.get(&key("next")).unwrap().read::<String>().as_deref(),
            Some("2")
        );
    }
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

fn check_writer(reads: &[&str]) {
    let journal = Journal::written(reads);
    let begins = journal.prefix.len();
    for k in 1..LENGTH_HEAD {
        let dir = journal.copy(&journal.cut(k));
        let path = dir.path().join(JOURNAL);
        let (store, mut writer) = Store::open(dir.path(), journal.key.clone(), BUILD).unwrap();
        assert_eq!(fs::read(&path).unwrap(), journal.prefix, "cut {k}");
        check_state(&store, 1);
        writer.apply(put("next", "2")).unwrap();
        let appended = fs::read(&path).unwrap();
        assert_eq!(appended[..begins], journal.prefix);
        check_one_frame(&appended[begins..]);
        check_state(&store, 2);
        drop((store, writer));

        let (reopened, _writer) = Store::open(dir.path(), journal.key.clone(), BUILD).unwrap();
        assert_eq!(fs::read(&path).unwrap(), appended);
        check_state(&reopened, 2);
    }
}

#[test]
fn writer_recovers_all_seven_plain_header_cuts() {
    check_writer(&[]);
}

#[test]
fn writer_recovers_all_seven_read_group_header_cuts() {
    check_writer(&READS);
}

#[test]
fn second_reader_leaves_the_torn_header_for_the_writer() {
    let journal = Journal::written(&READS);
    let cut = journal.cut(5);
    let dir = journal.copy(&cut);
    let path = dir.path().join(JOURNAL);
    let lock = FolderFiles::new(dir.path()).lock_writer().unwrap();
    let files = Arc::new(FolderFiles::new(dir.path()));
    let relaxed = Relaxed {
        second_reader: true,
        ..Relaxed::default()
    };
    let OpenedAs::Reader(reader) =
        Store::open_on_as(files, journal.key.clone(), BUILD, relaxed).unwrap()
    else {
        panic!("expected a reader beside the writer");
    };
    check_state(&reader, 1);
    assert_eq!(fs::read(&path).unwrap(), cut);
    drop(reader);
    drop(lock);
    assert_eq!(fs::read(&path).unwrap(), cut);

    let (store, _writer) = Store::open(dir.path(), journal.key, BUILD).unwrap();
    assert_eq!(fs::read(path).unwrap(), journal.prefix);
    check_state(&store, 1);
}

#[test]
fn bad_header_with_one_nonzero_byte_at_offset_eight_refuses() {
    let journal = Journal::written(&[]);
    let mut bytes = journal.cut(1);
    bytes[journal.prefix.len() + LENGTH_HEAD] = 1;
    journal.check_refused(&bytes);
}

#[test]
fn bad_header_with_one_nonzero_final_byte_refuses() {
    let journal = Journal::written(&[]);
    let mut bytes = journal.cut(1);
    *bytes.last_mut().unwrap() = 1;
    journal.check_refused(&bytes);
}

#[test]
fn bad_header_followed_by_an_intact_frame_refuses() {
    let journal = Journal::written(&[]);
    let mut bytes = journal.cut(1);
    bytes.extend_from_slice(&journal.later);
    journal.check_refused(&bytes);
}

#[test]
fn damaged_payload_followed_by_an_intact_frame_refuses() {
    let journal = Journal::written(&[]);
    let mut frame = journal.frame.clone();
    frame[FRAME_HEAD] ^= 1;
    assert!(valid_header(&frame));
    assert_ne!(
        file_hash(&frame[FRAME_HEAD..])[..],
        frame[LENGTH_HEAD..FRAME_HEAD]
    );
    journal.check_refused(&[journal.prefix.as_slice(), &frame, &journal.later].concat());
}

#[test]
fn damaged_payload_before_zero_padding_refuses() {
    let journal = Journal::written(&[]);
    let mut frame = journal.frame.clone();
    frame[LENGTH_HEAD..].fill(0);
    assert!(valid_header(&frame));
    assert_ne!(
        file_hash(&frame[FRAME_HEAD..])[..],
        frame[LENGTH_HEAD..FRAME_HEAD]
    );
    journal.check_refused(&[journal.prefix.as_slice(), &frame, &[0]].concat());
}
