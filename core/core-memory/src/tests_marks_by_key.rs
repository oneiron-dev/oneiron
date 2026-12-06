//! The erase marks found by a row's key (`crate::marks::erase_marks_at`): the look-up answers as the scan of
//! every mark did, reads no more rows than the keys a put hangs on, and no path that makes an erase mark leaves
//! its row by the key out. Here, not in the integration tests: the scan is private to the crate.

use crate::body_moves::hangs_on_an_erased_row_by_scan;
use crate::life::PresenceState;
use crate::marks::{Mark, erase_marks_all_by_key, erase_marks_at, erase_marks_by_key, mark_batch, mark_draft, mark_key_of, mark_of};
use crate::shapes::{KIND_RECORD, Source, TABLE_ERASED_BY_KEY, TABLE_MARK, WriteContext, Writer, WriterClass, record_key};
use crate::{
    DeleteCause, MarkLanding, NewRecord, SideRows, WayIn, admit_way_in, delete, delete_of_table_row, erase_arrived, erase_begin, erase_taken, kept_out_by_a_mark,
    kinds, purge, put_record, words,
};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Register, RegisterBuilder};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Change, Draft, KindDecl, ReaderRule, Row, RowKey, Shape, Stamp, View};
use core_store::{Store, WriteHandle};
use std::cell::Cell;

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

/// A view that counts the rows it gives.
struct Counted<'a>(&'a dyn View, Cell<usize>);
impl View for Counted<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        let row = self.0.get(key);
        self.1.set(self.1.get() + usize::from(row.is_some()));
        row
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        let rows = self.0.scan(table, prefix);
        self.1.set(self.1.get() + rows.len());
        rows
    }
    fn seq(&self) -> u64 {
        self.0.seq()
    }
}

/// The next number of a fixed sequence: the same marks and keys in every run.
fn next(state: &mut u64) -> usize {
    *state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    (*state >> 33) as usize
}

/// A key made of few parts, so that many of the keys drawn hang on one another: one of four stored ids, then
/// nothing, a free part, two, one more stored id (and a part), or bytes that keep no rule of parts; or no id at all.
fn drawn_key(state: &mut u64) -> RowKey {
    let ids = ["a", "b", "c", "d"].map(|name| id(name).to_stored().to_vec());
    let first = &ids[next(state) % 4];
    let second = &ids[next(state) % 4];
    let rests: [Vec<u8>; 9] = [
        vec![],
        b"/p".to_vec(),
        b"/p/2".to_vec(),
        b"/p1".to_vec(),
        b"/p10".to_vec(),
        second.clone(),
        [second.as_slice(), b"/x"].concat(),
        b"print".to_vec(),
        b"print/2".to_vec(),
    ];
    let table = [PRINT, NOTE, crate::TABLE_ENTITY][next(state) % 3].clone();
    if next(state) % 12 == 0 {
        return RowKey::new(table, format!("free-{}", next(state) % 3).into_bytes());
    }
    under(table, first, &rests[next(state) % 9])
}

/// The promise: `kept_out_by_a_mark` keeps its answers. Over one generated set of marks (erase, delete and
/// redaction marks at keys that hang on one another, in three tables) and a few hundred keys, the look-up by the
/// rows beside the marks answers what the scan of every mark answers: in a vault of BEFORE those rows (the marks
/// alone: the scan is the way), after the rows are built from the marks, and for marks made after that.
#[test]
fn the_look_up_by_the_key_answers_as_the_scan_of_every_mark() {
    let (store, mut handle) = Store::open_in_memory();
    let world = id("world");
    let mut state = 7;
    let probes: Vec<RowKey> = (0..400).map(|_| drawn_key(&mut state)).collect();
    let mark_of_draw = |state: &mut u64, row: &RowKey| match next(state) % 4 {
        0 => Mark::Deleted { at: Moment(20), by_retention: false, parts: vec![], kind: None },
        1 => Mark::Redacted { at: Moment(20) },
        _ => erased(row),
    };
    let same = |store: &Store, built: bool| {
        let view = store.snapshot();
        let (mut kept_out, mut let_in) = (0, 0);
        for key in &probes {
            let by_scan = mark_of(&view, key).is_some_and(|mark| mark.keeps_out()) || hangs_on_an_erased_row_by_scan(SideRows(&view), key, &|_| true);
            assert_eq!(kept_out_by_a_mark(SideRows(&view), key), by_scan, "the look-up and the scan differ at {key:?}");
            assert_eq!(erase_marks_all_by_key(&view), built, "which way answered");
            if by_scan { kept_out += 1 } else { let_in += 1 }
        }
        assert!(kept_out > 20 && let_in > 20, "both answers are met: {kept_out} kept out, {let_in} let in");
    };
    // A vault of before the rows by the key: marks alone, as they were written then.
    for _ in 0..12 {
        let row = drawn_key(&mut state);
        let mark = mark_of_draw(&mut state, &row);
        if let Some(draft) = mark_draft(&store.snapshot(), &row, world, &mark) {
            apply(&mut handle, 20, Batch::new().put(draft));
        }
    }
    assert!(store.snapshot().scan(&TABLE_ERASED_BY_KEY, b"").is_empty());
    same(&store, false);
    // The rows are built from the marks, in one commit; a second build has nothing left to write.
    apply(&mut handle, 21, erase_marks_by_key(&store.snapshot(), world));
    assert!(erase_marks_by_key(&store.snapshot(), world).is_empty());
    same(&store, true);
    // Marks made after it, each with its row in its own batch.
    for _ in 0..25 {
        let row = drawn_key(&mut state);
        let mark = mark_of_draw(&mut state, &row);
        if let Some(batch) = mark_batch(&store.snapshot(), &row, world, &mark) {
            apply(&mut handle, 22, batch);
        }
        same(&store, true);
    }
    // Every stored mark is where it was and reads as it did: the rows by the key stand beside, in their own table.
    let view = store.snapshot();
    let erase_marks = view.scan(&TABLE_MARK, b"").into_iter().filter(|(_, row)| matches!(row.read::<Mark>(), Some(Mark::Erased { .. }))).count();
    assert_eq!(view.scan(&TABLE_ERASED_BY_KEY, b"").len(), erase_marks + 1, "one row beside each erase mark, and the row that says so");
}

/// The promise: a put is not a scan. In a vault that keeps a thousand erase marks, the question the Gate asks for
/// every put into a plain table reads the rows at the keys the put hangs on and no more; the scan read them all.
#[test]
fn a_put_in_a_vault_with_a_thousand_marks_reads_a_handful_of_rows() {
    let (store, mut handle) = Store::open_in_memory();
    let world = id("world");
    let row_of = |n: usize| RowKey::new(NOTE, id(&format!("row-{n}")).to_stored().to_vec());
    // One erase taken by Memory's move writes that the rows by the key are all there; then a thousand marks.
    let asked = record(&store, &mut handle, "act-10/1");
    let (_, batch) = erase_taken(&store.snapshot(), &cx(20), &asked).expect("the erase");
    apply(&mut handle, 20, batch);
    let mut batch = Batch::new();
    let view = store.snapshot();
    for n in 0..1000 {
        batch = batch.and(mark_batch(&view, &row_of(n), world, &erased(&row_of(n))).expect("a new mark"));
    }
    apply(&mut handle, 21, batch);

    let view = store.snapshot();
    let rows_read = |key: &RowKey, by_scan: bool| {
        let counted = Counted(&view, Cell::new(0));
        let answer = if by_scan { hangs_on_an_erased_row_by_scan(SideRows(&counted), key, &|_| true) } else { kept_out_by_a_mark(SideRows(&counted), key) };
        (answer, counted.1.get())
    };
    // Under an erased row (in another table than the erased row's), under a row that stands, and under no row.
    let under_erased = under(PRINT, &row_of(500).key, b"/print/2");
    let under_none = under(PRINT, &id("never").to_stored(), b"/print/2");
    assert_eq!(rows_read(&under_erased, true).0, true);
    assert!(rows_read(&under_none, true).1 >= 1001, "the scan read every mark: {}", rows_read(&under_none, true).1);
    // The row that says "all there", the row beside the mark above, and that mark.
    assert_eq!(rows_read(&under_erased, false), (true, 3));
    assert_eq!(rows_read(&under_none, false), (false, 1));
    assert_eq!(rows_read(&RowKey::new(PRINT, b"free".to_vec()), false), (false, 0), "a key that starts with no stored id hangs on no row");
}

/// The door: no path makes an erase mark without its row by the key. An erase taken here in one commit, one begun
/// and purged, and one that ARRIVES where the caller lands the mark row itself: after each, a row keyed under the
/// erased row is kept out by the look-up alone, and one that arrives is not admitted by either way in. A delete
/// mark keeps its own key out and no key under it, as before.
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

/// The door (the join builder's FOUND-1): a body's bare delete of a plain row its act's view did not give. A row
/// that stands, of a kind with a reader rule, is deleted only where the view gave it; the refusal is the one
/// answer of a put there. A kind without a rule, and a key where nothing stands, pass as before.
#[test]
fn a_bare_delete_of_a_plain_row_the_view_did_not_give_is_refused_as_the_put_is() {
    let (store, mut handle) = Store::open_in_memory();
    let ruled = KindDecl { readers: ReaderRule::ReadersOfSources, ..KindDecl::new(PRINT, PRINT, Shape::Table) };
    let free = KindDecl::new(NOTE, NOTE, Shape::Table);
    let mut declared = RegisterBuilder::new("kind");
    for (owner, kind) in [(Name::new("voice"), &ruled), (Name::new("notes"), &free)] {
        declared.declare(&owner, kind.name.clone(), kind.clone()).expect("a kind declared once");
    }
    let kinds: Register<KindDecl> = declared.close();
    let (print, note) = (under(PRINT, &id("a").to_stored(), b"/print"), under(NOTE, &id("a").to_stored(), b"/note"));
    let plain = |key: &RowKey, kind: &KindDecl| Draft { key: key.clone(), kind: kind.name.clone(), place: Place::whole_world(id("world")), body: b"bytes".to_vec(), readers: None };
    apply(&mut handle, 10, Batch::new().put(plain(&print, &ruled)).put(plain(&note, &free)));
    let view = store.snapshot();
    let judged = |given: bool, key: &RowKey| delete_of_table_row(SideRows(&view), &|_: &RowKey| given, &kinds, key);
    assert_eq!(judged(false, &print).expect_err("not given, not deleted").word, words::NOT_SHOWN);
    assert!(judged(true, &print).is_ok(), "a row the view gave is the body's to delete");
    assert!(judged(false, &note).is_ok(), "a kind that declares no reader rule is judged by its table alone");
    assert!(judged(false, &under(PRINT, &id("b").to_stored(), b"/print")).is_ok(), "nothing stands there: a delete of nothing tells nothing");
}
