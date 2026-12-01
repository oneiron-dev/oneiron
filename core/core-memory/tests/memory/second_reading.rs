//! The doors the second reading of the body's moves found open, each proved shut: an erase after a delete, a
//! body's view that hides a plain row's side rows, a delete judged by its statement, a row shown to no reader,
//! the boundary of a key's parts, and a document rewritten past an edit its reader is not shown.

use super::body_moves::{Vault, card_kind, everyone, human, id, record, whole, word};
use super::erased_with::{VOICEPRINT, declared, register, vault};
use core_base::register::Name;
use core_memory::narrowed::{NarrowedMemory, ScopeSeal, ScopedMemory};
use core_memory::words as w;
use core_memory::*;
use core_rows::memory::{MemoryCalls, NewRecord, Source, WriteContext, Writer, WriterClass};
use core_rows::scope::{Axis, Moment, Place, ReaderScope};
use core_rows::store::{Batch, Draft, Row, RowKey, View};
use core_store::Snapshot;

fn plain(key: &RowKey) -> Draft {
    Draft::of(key.clone(), key.table.clone(), whole(), &"bytes of the pack's own".to_string())
}
fn put(v: &mut Vault, at: u64, key: &RowKey) {
    v.apply(&human(at), Batch::new().put(plain(key)));
}

/// The door: a person is deleted, a row of a declared kind is written under the person's key afterwards, and
/// the person is then erased (here, and by a mark that arrives). The row's kind is no longer read from the
/// row, which is gone: the late row goes with the erase on both machines.
#[test]
fn an_erase_after_a_delete_takes_the_declared_rows_written_under_the_deleted_rows_key() {
    let kinds = register(declared());
    let late_under = |person: &RowKey| RowKey::new(VOICEPRINT, [person.key.as_slice(), b"/late"].concat());
    let deleted_then_written = || {
        let (mut v, r, _, _) = vault();
        let (_, batch) = delete_with(&v.view(), &kinds, &human(20), &r.person, DeleteCause::Asked).expect("the delete");
        v.apply(&human(20), batch);
        assert!(v.view().get(&r.person).is_none() && v.view().get(&r.voiceprint).is_none(), "the delete took the person and its voiceprint");
        put(&mut v, 21, &late_under(&r.person));
        (v, r)
    };

    let (mut sender, r) = deleted_then_written();
    let late = late_under(&r.person);
    let (statement, taken) = erase_taken_with(&sender.view(), &kinds, &human(30), &r.person).expect("the erase of a deleted row");
    assert!(statement.reach.iter().any(|x| x.key == late && x.why == Reach::PartOf(r.person.clone())), "the late row is in the statement");
    assert!(statement.keys().contains(&r.voiceprint), "and what the delete took, by its mark");
    assert!(!statement.keys().contains(&r.other_voiceprint), "nothing of another person");
    sender.apply(&human(30), taken);
    assert!(sender.view().get(&late).is_none(), "the late row did not outlive the erase");

    // The other machine: the person was deleted there too, a late row written there, and the erase's mark arrives.
    let (mut here, _) = deleted_then_written();
    let mark = (mark_key_of(&r.person), sender.view().get(&mark_key_of(&r.person)).expect("the erase's mark"));
    let arrived = erase_arrived_with(&here.view(), &kinds, &mark.0, &mark.1, MarkLanding::InBatch).expect("the erase arrives");
    here.apply(&human(40), arrived.batch);
    assert!(here.view().get(&late).is_none(), "nor the erase that arrived");
    assert!(here.view().get(&r.other_voiceprint).is_some(), "another person's row stays");
}

/// A body's view as the Gate narrows it: it gives no side row (a mark, a lineage row) of a row outside Memory's tables.
struct NoSideRowsOf<'a>(&'a Snapshot, &'a [RowKey]);

impl NoSideRowsOf<'_> {
    fn hides(&self, key: &RowKey) -> bool {
        self.1.iter().any(|row| *key == mark_key_of(row) || *key == lineage_key(row))
    }
}
impl View for NoSideRowsOf<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        if self.hides(key) { None } else { self.0.get(key) }
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.0.scan(table, prefix).into_iter().filter(|(k, _)| !self.hides(&RowKey::new(table.clone(), k.clone()))).collect()
    }
    fn seq(&self) -> u64 {
        self.0.seq()
    }
}

/// The door: a body's view shows no mark and no lineage row of a plain row, so a move that read them there made
/// an erased or deleted plain row again and refused every rewrite as stale. The move reads them through the
/// side rows the Gate hands in, and a door that was handed none refuses the move.
#[test]
fn a_body_whose_view_hides_a_plain_rows_side_rows_rewrites_it_and_never_makes_a_removed_one_again() {
    let mut v = Vault::new();
    let source = record(&mut v, 10, "a heron stood at the north pond", "act-1/1");
    let all = |_: &RowKey| true;
    let card = |name: &str| RowKey::new(card_kind().table, name.as_bytes());
    let cards = [card("kept"), card("deleted"), card("erased")];
    let draft = |key: &RowKey| Draft::of(key.clone(), card_kind().name, whole(), &"a card".to_string());
    let body_puts = |v: &Vault, at: u64, key: &RowKey| {
        let vault = v.view();
        put_table_row(&NoSideRowsOf(&vault, &cards), SideRows(&vault), &all, &card_kind(), &human(at), draft(key), &[source.clone()])
    };
    for key in &cards {
        let batch = body_puts(&v, 20, key).expect("the row is put");
        v.apply(&human(20), batch);
    }
    // A rewrite of a row that named sources expects its lineage as the vault holds it: the batch applies.
    let rewrite = body_puts(&v, 21, &cards[0]).expect("a rewrite");
    v.apply(&human(21), rewrite);

    // A deleted plain row follows the rule of Memory's records: a later write does not make it again.
    let batch = delete(&v.view(), &human(22), &cards[1], DeleteCause::Asked).expect("the delete");
    v.apply(&human(22), batch);
    assert_eq!(word(body_puts(&v, 23, &cards[1])), w::ROW_DELETED);
    let batch = delete(&v.view(), &human(22), &source, DeleteCause::Asked).expect("the delete of a record");
    let mut records = Vault::new();
    let again = || NewRecord { place: whole(), text: "a heron stood at the north pond".into(), fields: Default::default(), source: Source::UserStated, level: 0, written_from: vec![], origin: b"act-1/1".to_vec() };
    assert_eq!(record(&mut records, 10, "a heron stood at the north pond", "act-1/1"), source);
    records.apply(&human(22), batch);
    assert_eq!(word(put_record(&records.view(), &super::body_moves::record_kind(), &human(23), again())), w::ROW_DELETED, "the rule a record follows");

    // An erased plain row is never made again.
    let (_, batch) = erase_taken(&v.view(), &human(24), &cards[2]).expect("the erase");
    v.apply(&human(24), batch);
    assert_eq!(word(body_puts(&v, 25, &cards[2])), w::ROW_ERASED);

    // Through the doors a body is handed: one that was handed no side rows refuses the move; one that was reads them.
    let vault = v.view();
    let narrowed = NoSideRowsOf(&vault, &cards);
    let reader = ReaderScope::sealed(everyone());
    let through = |door: &dyn MemoryCalls, key: &RowKey| door.put_table_row(&narrowed, &card_kind(), &human(26), draft(key), &[source.clone()]);
    assert_eq!(word(through(&ScopedMemory::for_reader(reader.clone()), &cards[0])), w::SIDE_ROWS_NOT_HANDED);
    assert_eq!(word(through(&NarrowedMemory, &cards[0])), w::SIDE_ROWS_NOT_HANDED);
    let door = ScopedMemory::for_reader_with_side_rows(reader, SideRows(&vault));
    assert_eq!(word(through(&door, &cards[2])), w::ROW_ERASED);
    assert_eq!(word(through(&door, &cards[1])), w::ROW_DELETED);
    assert!(through(&door, &cards[0]).is_ok(), "a row that stands is rewritten");
}

/// The door: a person's delete of their own row takes rows of declared kinds with it, and those may be another
/// writer's, in another place. The delete answers the statement of what it takes, each row with its writer and
/// its place, so that the Gate judges every row before the batch commits; the statement is what the batch takes.
#[test]
fn a_delete_with_the_kinds_in_force_answers_whose_rows_it_takes_and_where_they_sit() {
    let kinds = register(declared());
    let (mut v, r, _, _) = vault();
    let another = WriteContext { writer: Writer { id: id("birch"), class: WriterClass::Human }, at: Moment(15) };
    let elsewhere = Place { relationship: Axis::One(id("another room")), ..whole() };
    let theirs = RowKey::new(VOICEPRINT, [r.person.key.as_slice(), b"/theirs"].concat());
    v.apply(&another, Batch::new().put(Draft::of(theirs.clone(), VOICEPRINT, elsewhere, &"bytes of another writer".to_string())));

    let (statement, batch) = delete_with(&v.view(), &kinds, &human(20), &r.person, DeleteCause::Asked).expect("the delete");
    assert_eq!((&statement.asked, &statement.reach[0].key, &statement.reach[0].why), (&r.person, &r.person, &Reach::Asked));
    let reached = |key: &RowKey| statement.reach.iter().find(|x| x.key == *key).expect("the row is in the statement");
    assert_eq!((reached(&theirs).writer, reached(&theirs).place, reached(&theirs).kind.clone()), (Some(id("birch")), Some(elsewhere), Some(VOICEPRINT)));
    assert_eq!((reached(&r.person).writer, reached(&r.person).place), (Some(id("alder")), Some(whole())));
    assert!(!statement.keys().contains(&r.other_voiceprint) && !statement.keys().contains(&r.card), "nothing of another person, and no other lineage");
    let stored = core_rows::form::encode(&statement).expect("the statement is written");
    let holds = |word: &[u8]| stored.windows(word.len()).any(|bytes| bytes == word);
    assert!(holds(b"why") && !holds(b"writer") && !holds(b"place"), "who and where are for the judgement, and are not kept");

    let before: Vec<RowKey> = statement.keys().into_iter().filter(|key| v.view().get(key).is_some()).collect();
    assert_eq!(before, statement.keys(), "every row of the statement stood");
    v.apply(&human(20), batch);
    assert!(statement.keys().iter().all(|key| v.view().get(key).is_none()), "the batch takes exactly the statement's rows");
    assert!(v.view().get(&r.other_voiceprint).is_some() && v.view().get(&r.other_person).is_some());

    // A delete already applied changes nothing, and says so: it takes no row.
    let (again, batch) = delete_with(&v.view(), &kinds, &human(21), &r.person, DeleteCause::Asked).expect("a delete applied twice");
    assert!(again.reach.is_empty() && batch.wants.is_empty());
}

/// The door: an answer that reaches NO reader was "shown to every reader" of an empty list, also for a sealed
/// row and for sources nobody can prove. With no reader handed in, a plain row is shown to no one.
#[test]
fn a_plain_row_is_shown_to_no_one_when_no_reader_was_handed_in() {
    let mut v = Vault::new();
    let source = record(&mut v, 10, "a heron stood at the north pond", "act-1/1");
    let card = RowKey::new(card_kind().table, &b"card-1"[..]);
    let draft = Draft::of(card.clone(), card_kind().name, whole(), &"a card".to_string());
    let batch = put_table_row(&v.view(), SideRows(&v.view()), &|_: &RowKey| true, &card_kind(), &human(20), draft, &[source]).expect("the row is put");
    v.apply(&human(20), batch);
    let view = v.view();
    let row = view.get(&card).expect("the card");
    let undeclared = core_rows::store::KindDecl::new(card_kind().name, card_kind().table, core_rows::store::Shape::Table);
    for kind in [card_kind(), undeclared] {
        assert!(plain_row_shown_to(&view, &kind, &card, &row, [&everyone()]), "a reader who may read it");
        assert!(!plain_row_shown_to(&view, &kind, &card, &row, []), "no reader, no row");
    }
}
