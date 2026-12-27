use super::*;
use crate::state::{Record, State};
use crate::step_files::StopAfter;
use crate::tests::{BUILD, K, T, WORK, key, place, stamp};
use crate::{
    FolderFiles, KeeperPort, KindDecl, Op, ReaderRule, Row, RowKey, Shape, Store, Travel, View,
    WholeView,
};
use core_base::register::Name;
use core_rows::form::encode;
use core_rows::layout::DocumentLayout;
use core_rows::readers::Readers;
use crate::pages::PART_ROWS;
use crate::pages::file::PageFile;
use core_rows::scope::{Axis, Moment};

/// The counting pass and the writing pass agree, and the strict reader takes the bytes for the one form of the moment
/// they hold: every map in its order, every field in its place, nothing lost.
fn check_bytes(state: &State) {
    let expected = state.image();
    let read = State::read_image(&mut &expected[..]).unwrap();
    assert!(read.image() == expected);
    assert_eq!(state.stream_image(None).unwrap(), expected.len());
    let mut bytes = Vec::new();
    state.stream_image(Some(&mut bytes)).unwrap();
    assert_eq!(bytes.len(), expected.len());
    assert_eq!(bytes.iter().zip(&expected).position(|(a, b)| a != b), None);
}

#[test]
fn v1_parity_includes_optional_fields_and_non_lexical_keys() {
    check_bytes(&State::default());
    let mut kind = KindDecl::new(K, T, Shape::Table);
    kind.readers = ReaderRule::Holders;
    kind.travel = Travel::StaysOnOneMachine {
        reason: "x".repeat(256),
    };
    kind.keeper_port = Some(KeeperPort {
        port: WORK,
        operation: T,
    });
    kind.erased_with.push(K);
    kind.personal_export_setting = Some(K);
    kind.goes_with.push(T);
    kind.writer_admission.push(K);
    kind.document_layout = Some(DocumentLayout::Map);
    let z = Name::new("z");
    let mut state = State::default()
        .with_kinds([(K, kind), (z.clone(), KindDecl::new(z, T, Shape::Record))].into());
    let mut place = place();
    place.project = Axis::One(stamp().who);
    let readers = Readers::named([stamp().who]).meet(&Readers::roster(place.world));
    let hash = BlobHash::of(b"used");
    let mut ops = Vec::new();
    for n in [0, 1, 15, 16, 255, 256, 65535, 65536] {
        let bytes = vec![u8::MAX; n];
        let key = RowKey::new(T, bytes.clone());
        let row = Row::new(K, place, stamp(), bytes.clone()).with_readers(Some(readers.clone()));
        ops.push(Op::Put {
            key: key.clone(),
            row,
        });
        ops.push(Op::UseBlobFor { key, hash });
        ops.push(Op::Owe {
            work: WORK,
            key: bytes.clone(),
        });
        ops.push(Op::Resync {
            reader: bytes,
            through: 0,
            at: Moment(u64::MAX),
        });
    }
    ops.push(Op::Delete {
        key: RowKey::new(T, vec![255]),
    });
    let record = Record::Commit {
        seq: 1,
        ops,
        any_token: false,
    };
    state = state.replay(&encode(&record).unwrap(), 1).unwrap();
    check_bytes(&state);
}

#[test]
fn ordered_pages_match_the_reference_across_partitions() {
    let mut state = State::default();
    for n in 0..65_537u64 {
        let mut bytes = n.to_be_bytes().to_vec();
        bytes.resize(8 + n as usize % 3, 0);
        let row = Row::new(K, place(), stamp(), Vec::new());
        state.rows.put(None, &RowKey::new(T, bytes), row, n);
    }
    check_bytes(&state);
}

fn append(engine: &JournalEngine, seq: u64, name: &str, len: usize) -> Vec<u8> {
    let row = Row::new(K, place(), stamp(), vec![seq as u8; len]);
    let ops = vec![Op::Put {
        key: key(name),
        row,
    }];
    let plain = encode(&Record::Commit {
        seq,
        ops,
        any_token: false,
    })
    .unwrap();
    engine.append(seq, &plain).unwrap();
    plain
}

#[test]
fn only_the_cut_switches_the_head_and_it_carries_every_durable_frame() {
    let dir = tempfile::tempdir().unwrap();
    let files: Arc<dyn StoreFiles> = Arc::new(FolderFiles::new(dir.path()));
    let fk = Arc::new(FileKey::generate());
    let (engine, opened) =
        JournalEngine::open(files.clone(), fk.clone(), BUILD, false, None).unwrap();
    let mut state = opened.state;
    for (seq, name) in [(1, "short"), (2, "b"), (3, "b")] {
        state = state.replay(&append(&engine, seq, name, 10), seq).unwrap();
    }
    engine.begin_image().unwrap();
    append(&engine, 4, "large", 200_000);
    let old = files.read(JOURNAL_FILE).unwrap().unwrap();
    let (_, written) = state.frozen().unwrap();
    let stand = state.stand().unwrap().clone();
    let names = [1, 2, 3].map(|n| FileName([n; 16]));
    let job = Flush {
        written: &written,
        words: &state.rows.words,
        stand: &stand,
        facts: paged::HeadFacts::of(&state),
        first_record: 4,
        names,
        beside: true,
        at_once: false,
        all: false,
    };
    let wrote = engine.write_files(&job).unwrap();
    assert_eq!(files.read(JOURNAL_FILE).unwrap().unwrap(), old);
    // The file of what changed lies whole under its name: each page opens under the file's
    // name and its own number, and they hold the rows of the moment, each with its commit.
    let file = PageFile::open(&*files, &fk, names[0]).unwrap();
    let on_disk = files.read(&names[0].on_disk()).unwrap().unwrap();
    assert_eq!(file.bytes(), on_disk.len() as u64);
    let held: Vec<_> = file.ahead(&*files, &fk, None).map(Result::unwrap).collect();
    let rows = held.iter().filter(|(slot, _)| slot.part == PART_ROWS);
    let rows: Vec<_> = rows.map(|(slot, entry)| (slot.key.clone(), entry.seq)).collect();
    assert_eq!(rows, [(key("b").key, 3), (key("short").key, 1)]);
    append(&engine, 5, "late", 4);
    engine.switch_files(job, wrote).unwrap();
    assert_eq!(plain_records(&*files, &fk).unwrap().len(), 2);
    drop((engine, state, stand, written));
    let (store, _) = Store::open(dir.path(), fk, BUILD).unwrap();
    let now = store.snapshot();
    assert_eq!(now.seq(), 5);
    for (name, seq) in [("short", 1), ("b", 3), ("large", 4), ("late", 5)] {
        assert_eq!(now.written_at(&key(name)), Some(seq));
        assert_eq!(now.get(&key(name)).unwrap().body[0], seq as u8);
    }
}

/// Row document-fork-keeps-the-tree: a kind that asks for frozen versions streams the bytes its image has.
#[test]
fn v1_parity_includes_a_kind_that_keeps_frozen_versions() {
    let kind = KindDecl::new(K, T, Shape::Table).laid_out_as(DocumentLayout::Tree);
    let kinds = [(K, kind.keeping_frozen_versions())];
    check_bytes(&State::default().with_kinds(kinds.into()));
}

/// An image is read as it streams by, so what is wrong with its file may show at any byte. A changed byte, a cut or a byte
/// too many refuses the open as damage, compressed or not, and leaves every file as it was.
#[test]
fn an_image_file_that_is_not_the_one_named_refuses_the_open() {
    for compressed in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let fk = Arc::new(FileKey::generate());
        let (store, mut w) = Store::open(dir.path(), fk.clone(), BUILD).unwrap();
        w.keep_compressed(compressed);
        for name in ["a", "b", "c"] {
            crate::tests::commit(&mut w, crate::tests::put(name, &"tea ".repeat(40)));
        }
        w.compact_as_before().unwrap();
        drop((store, w));
        let path = dir.path().join(image_file(1));
        let whole = std::fs::read(&path).unwrap();
        let refused = |bytes: &[u8], what: &str| {
            std::fs::write(&path, bytes).unwrap();
            let refusal = Store::open(dir.path(), fk.clone(), BUILD).err().unwrap_or_else(|| panic!("{what} opened"));
            assert_eq!(refusal.word, words::DAMAGED, "{what}");
            assert!(std::fs::read(&path).unwrap() == bytes);
        };
        for at in 0..whole.len() {
            let mut changed = whole.clone();
            changed[at] ^= 0x20;
            refused(&changed, &format!("byte {at} changed"));
            refused(&whole[..at], &format!("cut at {at}"));
        }
        refused(&[&whole[..], &[0]].concat(), "a byte too many");
        std::fs::remove_file(&path).unwrap();
        assert_eq!(Store::open(dir.path(), fk.clone(), BUILD).err().unwrap().word, words::DAMAGED);
        std::fs::write(&path, &whole).unwrap();
        let (store, _w) = Store::open(dir.path(), fk, BUILD).unwrap();
        assert_eq!(crate::tests::value(&store.snapshot(), "b"), Some("tea ".repeat(40)));
    }
}

/// A folder as a build of before format 8 left it: three rows in its one image, a fourth in the journal after it,
/// and the stamp of format 7. Gives the moment it holds.
fn folder_of_before(dir: &std::path::Path, fk: &Arc<FileKey>) -> Vec<u8> {
    let (store, mut w) = Store::open(dir, fk.clone(), BUILD).unwrap();
    for name in ["a", "b", "c"] {
        crate::tests::commit(&mut w, crate::tests::put(name, &"tea ".repeat(40)));
    }
    w.compact_as_before().unwrap();
    crate::tests::commit(&mut w, crate::tests::put("d", "in the journal after the image"));
    let moment = store.now().image();
    drop((store, w));
    let stamp = format!("core-store journal 7\nbuild {BUILD}\n");
    std::fs::write(dir.join(crate::files::FORMAT_FILE), stamp).unwrap();
    moment
}

#[test]
fn a_folder_of_before_stopped_at_any_step_of_its_carrying_over_opens_with_every_committed_row() {
    let fk = Arc::new(FileKey::generate());
    for n in 0..=crate::WriteHandle::COMPACTION_STEPS {
        let what = format!("stopped after step {n}");
        let dir = tempfile::tempdir().unwrap();
        let moment = folder_of_before(dir.path(), &fk);
        let old = dir.path().join(image_file(1));
        let pages = || {
            let names = std::fs::read_dir(dir.path()).unwrap();
            let names = names.map(|entry| entry.unwrap().file_name().into_string().unwrap());
            names.filter(|name| name.starts_with("oneiron.pages.")).collect::<Vec<String>>()
        };
        assert!(old.exists() && pages().is_empty(), "{what}: the one image, and no file of pages");
        {
            let files = Arc::new(crate::StepFiles::new(dir.path()));
            let (store, mut w) = Store::open_on(files, fk.clone(), BUILD).unwrap();
            assert!(store.now().image() == moment, "{what}: read once by the reader of before");
            let stamp = std::fs::read(dir.path().join(crate::files::FORMAT_FILE)).unwrap();
            assert_eq!(stamp, format!("{ENGINE_FORMAT}\nbuild {BUILD}\n").as_bytes(), "{what}");
            // A program of before reads that stamp and refuses the folder.
            let files = FolderFiles::new(dir.path());
            let of_before = ("core-store journal 7", ["core-store journal 6"]);
            let refusal = check_format_stamp(&files, of_before.0, &of_before.1, BUILD, true, false);
            assert_eq!(refusal.unwrap_err().word, words::FORMAT_MISMATCH, "{what}");
            if n == 0 {
                w.compact().unwrap();
                assert!(!old.exists(), "{what}: the image goes when the list is in place");
            } else {
                assert!(w.stop_after_compaction_step(n));
                assert_eq!(w.compact().unwrap_err().word, words::STOPPED, "{what}");
            }
            assert!(store.now().image() == moment, "{what}");
        }
        let (store, mut w) = Store::open(dir.path(), fk.clone(), BUILD).unwrap();
        assert!(store.now().image() == moment, "{what}: every committed row");
        let switched = n == 0 || n >= 6;
        assert_eq!(old.exists(), !switched, "{what}: the image whole, or the list in its place");
        let left = pages();
        assert!(!left.iter().any(|name| name.ends_with(".tmp")), "{what}: {left:?}");
        assert_eq!(left.is_empty(), !switched, "{what}: no file that no head names: {left:?}");
        // The store goes on: the carrying over begun again ends, and the image is gone.
        crate::tests::commit(&mut w, crate::tests::put("e", "5"));
        w.compact().unwrap();
        assert!(!old.exists() && !pages().is_empty(), "{what}");
        let moment = store.now().image();
        drop((store, w));
        let (store, _w) = Store::open(dir.path(), fk.clone(), BUILD).unwrap();
        assert!(store.now().image() == moment, "{what}");
        assert_eq!(
            crate::tests::value(&store.snapshot(), "d").as_deref(),
            Some("in the journal after the image")
        );
    }
}

/// The plain bytes of a journal's head of FORMAT 8 that names what `head` names, in that format's own form (the
/// `ListHead` and the `pages::Listed` of the build before large files were entries of the list): of a copy it said
/// only that it lies here, and it named no large file.
fn head_of_format_8(head: &paged::ListHead) -> Vec<u8> {
    use serde::Serialize;
    #[derive(Serialize)]
    enum Site {
        Here,
    }
    #[derive(Serialize)]
    struct CopyAt {
        site: Site,
    }
    #[derive(Serialize)]
    struct Listed {
        name: FileName,
        made_from_rows: bool,
        bytes: u64,
        entries: u64,
        oldest: u64,
        newest: u64,
        copies: Vec<CopyAt>,
    }
    #[derive(Serialize)]
    struct List {
        files: Vec<Listed>,
    }
    #[derive(Serialize)]
    struct ListHead {
        generation: u64,
        first_record: u64,
        seq: u64,
        pruned_through: u64,
        cursors: Vec<(Vec<u8>, crate::Cursor)>,
        kinds: Option<Vec<u8>>,
        rows: List,
        made: List,
        words: Option<Listed>,
        indexes: Vec<(String, String)>,
        superseded: bool,
    }
    let listed = |file: &crate::pages::Listed| Listed {
        name: file.name,
        made_from_rows: file.made_from_rows,
        bytes: file.bytes,
        entries: file.entries,
        oldest: file.oldest,
        newest: file.newest,
        copies: vec![CopyAt { site: Site::Here }],
    };
    let list = |list: &crate::pages::List| List {
        files: list.files().iter().map(listed).collect(),
    };
    let of_8 = ListHead {
        generation: head.generation,
        first_record: head.first_record,
        seq: head.seq,
        pruned_through: head.pruned_through,
        cursors: head.cursors.clone(),
        kinds: head.kinds.clone(),
        rows: list(&head.rows),
        made: list(&head.made),
        words: head.words.as_ref().map(listed),
        indexes: head.indexes.clone(),
        superseded: head.superseded,
    };
    let mut plain = b"core-store list head".to_vec();
    plain.extend(postcard::to_allocvec(&of_8).unwrap());
    plain
}

#[test]
fn a_folder_of_format_8_opens_as_it_lies_and_a_program_of_format_8_refuses_it_from_then_on() {
    let fk = Arc::new(FileKey::generate());
    let dir = tempfile::tempdir().unwrap();
    let bytes = b"LARGE-BYTES-OF-A-FILE".repeat(4096);
    // A store with a list of files, a large file as it was staged, and a record in the journal after the head.
    let (store, mut w) = Store::open(dir.path(), fk.clone(), BUILD).unwrap();
    let hash = w.stage_blob(&bytes).unwrap();
    let mut filed = crate::Change::from_batch(crate::tests::put("film", "has a file"), &stamp());
    filed.ops.push(Op::UseBlob { hash });
    w.apply(filed).unwrap();
    w.compact().unwrap();
    crate::tests::commit(&mut w, crate::tests::put("d", "in the journal after the head"));
    let moment = store.now().image();
    drop((store, w));
    // As a build of format 8 left it: the head in that format's form, and that format's stamp.
    let journal_file = dir.path().join(JOURNAL_FILE);
    let journal = std::fs::read(&journal_file).unwrap();
    let Frame::Whole { sealed, end } = frame_at(&journal, 0) else {
        panic!("the head of the journal is whole");
    };
    let head = paged::ListHead::read(&fk.open(0, sealed).unwrap()).unwrap();
    assert!(head.large.is_empty() && !head.rows.files().is_empty());
    let mut of_8 = frame_of(&fk.seal(0, &head_of_format_8(&head)));
    of_8.extend_from_slice(&journal[end..]);
    std::fs::write(&journal_file, of_8).unwrap();
    let stamp_file = dir.path().join(crate::files::FORMAT_FILE);
    std::fs::write(&stamp_file, format!("core-store journal 8\nbuild {BUILD}\n")).unwrap();

    // This build opens it as it lies, with no conversion by hand: every row, and the large file sealed whole.
    let (store, mut w) = Store::open(dir.path(), fk.clone(), BUILD).unwrap();
    assert!(store.now().image() == moment);
    assert_eq!(store.blob(&hash).unwrap().as_deref(), Some(&bytes[..]));
    let kept = store.large_kept(&hash).unwrap();
    assert!(!kept.listed, "{kept:?}");
    // The folder is of this build's format from that open on, and a program of format 8 refuses it.
    let stamped = std::fs::read(&stamp_file).unwrap();
    assert_eq!(stamped, format!("{ENGINE_FORMAT}\nbuild {BUILD}\n").as_bytes());
    let files = FolderFiles::new(dir.path());
    let of_before = (
        "core-store journal 8",
        ["core-store journal 6", "core-store journal 7"],
    );
    let refusal = check_format_stamp(&files, of_before.0, &of_before.1, BUILD, true, false);
    assert_eq!(refusal.unwrap_err().word, words::FORMAT_MISMATCH);
    // Its large file moves by the one way, and the head, of this build's format now, names its copy.
    let packing = crate::CopyPacking::new(crate::PackCodec::Zstd, 9, 1 << 20, false).unwrap();
    let cool = crate::CopyPair {
        packing,
        place: crate::CopyPlace::Folder,
    };
    w.move_large(&hash, &[cool], Moment(2)).unwrap();
    drop((store, w));
    let (store, _w) = Store::open(dir.path(), fk.clone(), BUILD).unwrap();
    assert!(store.now().image() == moment);
    let kept = store.large_kept(&hash).unwrap();
    assert!(kept.listed, "{kept:?}");
    let pairs: Vec<_> = kept.copies.iter().map(|copy| copy.pair).collect();
    assert_eq!(pairs, [cool]);
    assert_eq!(store.blob(&hash).unwrap().as_deref(), Some(&bytes[..]));
}

/// Objective 52, piece A3: a file of bodies may have several copies, each a file of its own, and a build of
/// format 10 knows one file of each entry of the list. It reads this build's stamp and refuses the folder.
#[test]
fn a_program_of_format_10_refuses_a_folder_this_build_wrote_and_its_own_folder_opens_here() {
    let fk = Arc::new(FileKey::generate());
    let dir = tempfile::tempdir().unwrap();
    let (store, mut w) = Store::open(dir.path(), fk.clone(), BUILD).unwrap();
    crate::tests::commit(&mut w, crate::tests::put("d", "kept by this build"));
    w.compact().unwrap();
    let moment = store.now().image();
    drop((store, w));
    let stamp_file = dir.path().join(crate::files::FORMAT_FILE);
    let of_this_build = format!("{ENGINE_FORMAT}\nbuild {BUILD}\n");
    assert_eq!(std::fs::read(&stamp_file).unwrap(), of_this_build.as_bytes());
    let files = FolderFiles::new(dir.path());
    let of_before = (
        "core-store journal 10",
        [
            "core-store journal 6",
            "core-store journal 7",
            "core-store journal 8",
            "core-store journal 9",
        ],
    );
    let refusal = check_format_stamp(&files, of_before.0, &of_before.1, BUILD, true, true);
    assert_eq!(refusal.unwrap_err().word, words::FORMAT_MISMATCH);
    assert_eq!(std::fs::read(&stamp_file).unwrap(), of_this_build.as_bytes());
    // A folder of format 10 opens here as it lies, and is this build's from that open on.
    let of_10 = format!("core-store journal 10\nbuild {BUILD}\n");
    std::fs::write(&stamp_file, of_10).unwrap();
    let (store, _w) = Store::open(dir.path(), fk.clone(), BUILD).unwrap();
    assert!(store.now().image() == moment);
    assert_eq!(std::fs::read(&stamp_file).unwrap(), of_this_build.as_bytes());
}

mod frames {
    use super::*;
    use proofs_harness::proptest::{self, prelude::*};

    proptest! {
        #[test]
        fn an_interrupted_append_preserves_the_preceding_frame(
            first in prop::collection::vec(any::<u8>(), 1..64),
            last in prop::collection::vec(any::<u8>(), 1..256),
            cut in any::<proptest::sample::Index>(),
        ) {
            let mut log = frame_of(&first);
            let boundary = log.len();
            let frame = frame_of(&last);
            let split = cut.index(frame.len());
            log.extend_from_slice(&frame[..split]);
            let Frame::Whole { sealed, end } = frame_at(&log, 0) else {
                return Err(TestCaseError::fail("the first frame was complete"));
            };
            prop_assert_eq!(sealed, first.as_slice());
            prop_assert_eq!(end, boundary);
            prop_assert!(matches!(frame_at(&log, end), Frame::Torn));

            log.extend_from_slice(&frame[split..]);
            let Frame::Whole { sealed, end } = frame_at(&log, boundary) else {
                return Err(TestCaseError::fail("the append is now complete"));
            };
            prop_assert_eq!(sealed, last.as_slice());
            prop_assert_eq!(end, log.len());
            prop_assert_eq!(frame_of(sealed), frame);
        }
    }

    #[test]
    fn a_damaged_record_is_a_discardable_tail_only_at_eof() {
        let mut log = frame_of(b"first");
        let at = log.len();
        log.extend(frame_of(b"second"));
        log[at + FRAME_HEAD] ^= 1;
        let Frame::Damaged { end } = frame_at(&log, at) else {
            panic!("the payload no longer matches its check");
        };
        assert_eq!(end, Some(log.len()));
        assert!(is_tail(&log, at, end));
        log.extend(frame_of(b"third"));
        assert!(!is_tail(&log, at, end));
    }
}
