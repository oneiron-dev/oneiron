use super::*;
use crate::state::{Record, State};
use crate::tests::{BUILD, K, T, WORK, key, place, stamp};
use crate::{
    FolderFiles, KeeperPort, KindDecl, Op, ReaderRule, Row, RowKey, Shape, Store, Travel, View,
    WholeView,
};
use core_base::register::Name;
use core_rows::form::encode;
use core_rows::layout::DocumentLayout;
use core_rows::readers::Readers;
use core_rows::scope::{Axis, Moment};

fn check_bytes(state: &State) {
    let expected = state.image();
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
        state.commit_of_row.insert(RowKey::new(T, bytes), n);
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
    let files = Arc::new(FolderFiles::new(dir.path()));
    let fk = Arc::new(FileKey::generate());
    let (engine, _) = JournalEngine::open(files.clone(), fk.clone(), BUILD, false).unwrap();
    let mut state = State::default();
    for (seq, name) in [(1, "short"), (2, "b"), (3, "b")] {
        state = state.replay(&append(&engine, seq, name, 10), seq).unwrap();
    }
    engine.begin_image().unwrap();
    append(&engine, 4, "large", 200_000);
    let old = files.read(JOURNAL_FILE).unwrap().unwrap();
    let written = engine.write_image(&state).unwrap();
    assert_eq!(files.read(JOURNAL_FILE).unwrap().unwrap(), old);
    let bytes = files.read(&image_file(1)).unwrap().unwrap();
    let Frame::Whole { sealed, end } = frame_at(&bytes, 0) else {
        panic!("incomplete image")
    };
    let expected = state.image();
    assert_eq!(end, bytes.len());
    assert_eq!(written.plain_bytes, expected.len() as u64);
    assert_eq!(sealed.len(), fk.seal(image_piece(1), &expected).len());
    assert_eq!(fk.open(image_piece(1), sealed).unwrap(), expected);
    assert_eq!(written.hash, core_base::fingerprint::file_hash(sealed));
    append(&engine, 5, "late", 4);
    engine.cut_log(written, 4).unwrap();
    assert_eq!(plain_records(&*files, &fk).unwrap().len(), 2);
    drop(engine);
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
