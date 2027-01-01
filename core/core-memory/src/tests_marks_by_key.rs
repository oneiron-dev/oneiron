//! An index and a scan of all erase marks must agree, even during migration.

use crate::body_moves::hangs_on_an_erased_row_by_scan;
use crate::life::PresenceState;
use crate::marks::{
    Mark, erase_marks_all_by_key, erase_marks_at, erase_marks_by_key, mark_batch, mark_draft,
    mark_key_of, mark_of,
};
use crate::shapes::{
    KIND_RECORD, Source, TABLE_ERASED_BY_KEY, TABLE_MARK, WriteContext, Writer, WriterClass,
    record_key,
};
use crate::{
    DeleteCause, MarkLanding, NewRecord, SideRows, WayIn, admit_way_in, delete, erase_arrived,
    erase_begin, erase_taken, kept_out_by_a_mark, kinds, purge, put_record, words,
};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Change, Draft, RowKey, Stamp, View};
use core_store::{Store, WriteHandle};
use proptest::prelude::*;

const P: Purpose = Purpose::new("test.memory.marks_by_key");
const PRINT: Name = Name::new("voice.print");
const NOTE: Name = Name::new("notes.row");

fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}
fn cx(at: u64) -> WriteContext {
    WriteContext { writer: Writer { id: id("w"), class: WriterClass::Human }, at: Moment(at) }
}
fn apply(handle: &mut WriteHandle, at: u64, batch: Batch) {
    let stamp = Stamp { who: id("w"), when: Moment(at), basis: id("act"), machine: id("m") };
    handle.apply(Change::from_batch(batch, &stamp)).expect("the batch applies");
}
fn record(store: &Store, handle: &mut WriteHandle, origin: &str) -> RowKey {
    let kind = kinds().into_iter().find(|k| k.name == KIND_RECORD).expect("Memory's record kind");
    let new = NewRecord {
        place: Place::whole_world(id("world")),
        text: format!("the words of {origin}"),
        fields: Default::default(),
        source: Source::Observed,
        level: 0,
        written_from: vec![],
        origin: origin.as_bytes().to_vec(),
        occurred: None,
    };
    let (rid, batch) = put_record(&store.snapshot(), &kind, &cx(10), new).expect("the record is put");
    apply(handle, 10, batch);
    record_key(rid)
}
fn under(table: Name, row: &[u8], rest: &[u8]) -> RowKey {
    RowKey::new(table, [row, rest].concat())
}
fn erased(asked: &RowKey) -> Mark {
    Mark::Erased { at: Moment(20), case: asked.clone(), stage: PresenceState::ErasedSweepOwed, detail: None, kind: None }
}

fn probes() -> Vec<RowKey> {
    let ids = ["a", "b", "c", "d", "e", "f", "g"].map(|name| id(name).to_stored());
    let mut keys = Vec::new();
    for table in [PRINT, NOTE, crate::TABLE_ENTITY] {
        for free in ["free-0", "free-1", "free-2"] {
            keys.push(RowKey::new(table.clone(), free.as_bytes()));
        }
        for first in &ids {
            for end in ["", "/p", "/p/2", "/p1", "/p10", "print", "print/2"] {
                keys.push(under(table.clone(), first, end.as_bytes()));
            }
            for second in &ids {
                keys.push(under(table.clone(), first, second));
                keys.push(under(
                    table.clone(),
                    first,
                    &[second.as_slice(), b"/x"].concat(),
                ));
            }
        }
    }
    keys
}

fn change(key: RowKey, kind: u8) -> (RowKey, Mark) {
    let at = Moment(20);
    let mark = match kind {
        0 => Mark::Deleted {
            at,
            by_retention: false,
            parts: vec![],
            kind: None,
        },
        1 => Mark::Redacted { at },
        _ => erased(&key),
    };
    (key, mark)
}
fn mark_change() -> impl Strategy<Value = (RowKey, Mark)> {
    // Reserve one prefix whose children must stay readable under every history.
    let reserved = id("g").to_stored();
    let mut keys = probes();
    keys.retain(|k| !k.key.starts_with(&reserved));
    (prop::sample::select(keys), 0u8..4).prop_map(|(key, kind)| change(key, kind))
}

fn compare(view: &dyn View, probes: &[RowKey], built: bool) {
    let side = SideRows(view);
    assert_eq!(erase_marks_all_by_key(view), built);
    let mut denied = 0;
    for key in probes {
        let scan = mark_of(view, key).is_some_and(|mark| mark.keeps_out())
            || hangs_on_an_erased_row_by_scan(side, key, &|_| true);
        assert_eq!(kept_out_by_a_mark(side, key), scan, "{key:?}");
        denied += usize::from(scan);
    }
    assert!(denied > 20 && probes.len() - denied > 20);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(8))]
    #[test]
    fn the_look_up_by_the_key_answers_as_the_scan_of_every_mark(
        before in prop::collection::vec(mark_change(), 9),
        after in prop::collection::vec(mark_change(), 25),
    ) {
        let (store, mut handle) = Store::open_in_memory();
        let world = id("world");
        let keys = probes();
        let first = [
            change(under(PRINT, &id("a").to_stored(), b""), 2),
            change(under(NOTE, &id("b").to_stored(), b"/p1"), 0),
            change(under(PRINT, &id("c").to_stored(), b"/p"), 1),
        ];
        for (row, mark) in first.into_iter().chain(before) {
            if let Some(draft) = mark_draft(&store.snapshot(), &row, world, &mark) {
                apply(&mut handle, 20, Batch::new().put(draft));
            }
        }
        assert!(store.snapshot().scan(&TABLE_ERASED_BY_KEY, b"").is_empty());
        compare(&store.snapshot(), &keys, false);
        apply(&mut handle, 21, erase_marks_by_key(&store.snapshot(), world));
        assert!(erase_marks_by_key(&store.snapshot(), world).is_empty());
        compare(&store.snapshot(), &keys, true);
        for (row, mark) in after {
            if let Some(batch) = mark_batch(&store.snapshot(), &row, world, &mark) {
                apply(&mut handle, 22, batch);
            }
            compare(&store.snapshot(), &keys, true);
        }
        let view = store.snapshot();
        let erased = view.scan(&TABLE_MARK, b"").into_iter()
            .filter(|(_, row)| matches!(row.read::<Mark>(), Some(Mark::Erased { .. })))
            .count();
        assert_eq!(view.scan(&TABLE_ERASED_BY_KEY, b"").len(), erased + 1);
    }
}

#[test]
fn every_way_an_erase_mark_is_made_keeps_out_a_row_under_its_key() {
    let (store, mut handle) = Store::open_in_memory();
    let taken = record(&store, &mut handle, "act-10/1");
    let begun = record(&store, &mut handle, "act-10/2");
    let deleted = record(&store, &mut handle, "act-10/3");
    let (_, batch) = erase_taken(&store.snapshot(), &cx(20), &taken).expect("the erase");
    apply(&mut handle, 20, batch);
    let (_, batch) = erase_begin(&store.snapshot(), &cx(21), &begun).expect("the erase begins");
    apply(&mut handle, 21, batch);
    apply(&mut handle, 22, purge(&store.snapshot(), &cx(22), &begun).expect("the purge"));
    apply(&mut handle, 23, delete(&store.snapshot(), &cx(23), &deleted, DeleteCause::Asked).expect("the delete"));

    // Another machine, which never held the row: the mark arrives, and the caller lands the mark row itself.
    let (far, mut far_handle) = Store::open_in_memory();
    let mark_key = mark_key_of(&taken);
    let mark_row = store.snapshot().get(&mark_key).expect("the erase mark");
    let arrived = erase_arrived(&far.snapshot(), &mark_key, &mark_row, MarkLanding::ByCaller).expect("the mark is taken in");
    let landed = Draft { key: mark_key.clone(), kind: mark_row.kind.clone(), place: mark_row.place, body: mark_row.body.clone(), readers: None };
    apply(&mut far_handle, 30, arrived.batch.put(landed));

    let late = |row: &RowKey| under(PRINT, &row.key, b"/print");
    for (view, rows) in [(store.snapshot(), vec![&taken, &begun]), (far.snapshot(), vec![&taken])] {
        for row in rows {
            assert!(erase_marks_all_by_key(&view));
            assert_eq!(erase_marks_at(&view, &row.key), vec![row.clone()], "the mark is found by the row's bare key");
            assert!(kept_out_by_a_mark(SideRows(&view), &late(row)));
            let names_it = |bytes: &[u8]| bytes.windows(row.key.len()).any(|part| part == row.key.as_slice());
            let beside = view.scan(&TABLE_ERASED_BY_KEY, b"");
            assert!(!beside.iter().any(|(key, held)| names_it(key) || names_it(&held.body)), "the row beside the mark names no id of the erased row");
            for way in [WayIn::Arrival, WayIn::RestoreFromBackup] {
                assert_eq!(admit_way_in(&view, &late(row), way).expect_err("a plain row under an erased row is not admitted").word, words::ROW_ERASED);
            }
        }
        assert!(admit_way_in(&view, &late(&deleted), WayIn::Arrival).is_ok(), "a row under a deleted row, or under no row, is admitted");
    }
    let view = store.snapshot();
    assert!(kept_out_by_a_mark(SideRows(&view), &deleted) && !kept_out_by_a_mark(SideRows(&view), &late(&deleted)));
    assert!(erase_marks_at(&view, &deleted.key).is_empty(), "a delete mark has no row by the key");
}
