//! The doors the second reading of the body's moves found open, each proved shut: an erase after a delete, a
//! body's view that hides a plain row's side rows, a delete judged by its statement, a row shown to no reader,
//! the boundary of a key's parts, and a document rewritten past an edit its reader is not shown.

use super::body_moves::{Vault, card_kind, everyone, human, id, page, page_kind, record, whole, word};
use super::erased_with::{BADGE, VOICEPRINT, declared, register, vault};
use core_base::register::Name;
use core_memory::narrowed::{NarrowedMemory, ScopeSeal, ScopedMemory};
use core_memory::words as w;
use core_memory::*;
use core_rows::memory::{MemoryCalls, NewRecord, Source, WriteContext, Writer, WriterClass};
use core_rows::scope::{Axis, Moment, Place, ReaderScope, ScopeValue, Sight, Window, level};
use core_rows::store::{Batch, Draft, KEY_PART, Row, RowKey, View, key_in_parts};
use core_store::Snapshot;
use std::collections::BTreeSet;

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

/// The other side of that door (ME-10): a DELETE already applied changes nothing when its mark arrives again.
/// What every kind of the table declares is read for a gone row only by an erase; a repeat of a delete's mark
/// takes no row written under the deleted row's key since, so a second hearing changes nothing.
#[test]
fn a_delete_that_arrives_again_takes_no_row_written_under_the_deleted_rows_key_since() {
    let kinds = register(declared());
    let (mut sender, r, _, _) = vault();
    let (_, batch) = delete_with(&sender.view(), &kinds, &human(20), &r.person, DeleteCause::Asked).expect("the delete");
    sender.apply(&human(20), batch);
    let mark = (mark_key_of(&r.person), sender.view().get(&mark_key_of(&r.person)).expect("the delete's mark"));

    let (mut here, _, _, _) = vault();
    let arrived = delete_arrived_with(&here.view(), &kinds, &mark.0, &mark.1, MarkLanding::InBatch).expect("the delete arrives");
    here.apply(&human(30), arrived.batch);
    assert!(here.view().get(&r.person).is_none() && here.view().get(&r.voiceprint).is_none(), "the first hearing takes the person and its voiceprint");
    let late = RowKey::new(VOICEPRINT, [r.person.key.as_slice(), b"/late"].concat());
    put(&mut here, 31, &late);

    let again = delete_arrived_with(&here.view(), &kinds, &mark.0, &mark.1, MarkLanding::InBatch).expect("the delete arrives again");
    assert!(!again.reach.iter().any(|x| x.key == late), "the second hearing reaches no row written since");
    here.apply(&human(32), again.batch);
    assert!(here.view().get(&late).is_some(), "and takes none");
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
/// side rows the Gate hands in, and a door that was handed none refuses the move. A body is answered one word
/// for an erased row and a deleted one (`memory.not_shown`), and does not learn which.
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
    assert_eq!(word(body_puts(&v, 23, &cards[1])), w::NOT_SHOWN);
    let batch = delete(&v.view(), &human(22), &source, DeleteCause::Asked).expect("the delete of a record");
    let mut records = Vault::new();
    let again = || NewRecord { place: whole(), text: "a heron stood at the north pond".into(), fields: Default::default(), source: Source::UserStated, level: 0, written_from: vec![], origin: b"act-1/1".to_vec() };
    assert_eq!(record(&mut records, 10, "a heron stood at the north pond", "act-1/1"), source);
    records.apply(&human(22), batch);
    assert_eq!(word(put_record(&records.view(), &super::body_moves::record_kind(), &human(23), again())), w::ROW_DELETED, "the rule a record follows");

    // An erased plain row is never made again: its key answers the word of a key closed by an erase.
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
    let door = ScopedMemory::for_reader_with_side_rows(reader, SideRows(&vault), Name::new("test"));
    assert_eq!(word(through(&door, &cards[2])), w::NOT_SHOWN, "a reader whose floor is below the sealed band is not told of the erase");
    let mut owner = everyone();
    owner.sights[0].floor = core_rows::scope::level::SEALED;
    let owners = ScopedMemory::for_reader_with_side_rows(ReaderScope::sealed(owner), SideRows(&vault), Name::new("test"));
    assert_eq!(word(through(&owners, &cards[2])), w::ROW_ERASED, "the Owner's sight is");
    assert_eq!(word(through(&door, &cards[1])), w::NOT_SHOWN);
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

/// The door: the reach by key had no boundary, so under a row keyed `<id>/1` it also took the declared rows
/// keyed `<id>/10...`, which hang on a sibling, and deleted or erased them for good. A row hangs on another only
/// where a new part begins after that row's whole key, and a body's move refuses a key that is not in parts.
#[test]
fn a_row_hangs_on_another_by_its_key_only_where_a_new_part_begins() {
    let kinds = register(declared());
    let (mut v, r, _, _) = vault();
    let under = |table: Name, of: &RowKey, more: &[u8]| RowKey::new(table, [of.key.as_slice(), more].concat());
    let (one, ten) = (under(VOICEPRINT, &r.person, b"/1"), under(VOICEPRINT, &r.person, b"/10"));
    let (badge_of_one, badge_of_ten, badge_at_one) = (under(BADGE, &one, b"/badge"), under(BADGE, &ten, b"/badge"), under(BADGE, &one, b""));
    for key in [&one, &ten, &badge_of_one, &badge_of_ten, &badge_at_one] {
        put(&mut v, 12, key);
    }
    let (statement, batch) = delete_with(&v.view(), &kinds, &human(20), &one, DeleteCause::Asked).expect("the delete");
    let taken: BTreeSet<RowKey> = statement.keys().into_iter().collect();
    assert_eq!(taken, BTreeSet::from([one.clone(), badge_of_one.clone(), badge_at_one.clone()]), "the row, the badge at its key and the badge one part below");
    v.apply(&human(20), batch);
    assert!(v.view().get(&ten).is_some() && v.view().get(&badge_of_ten).is_some(), "the sibling and what hangs on it stay");

    // The person's key is a whole stored id: every row keyed by it and then a part hangs on it.
    let (statement, _) = erase_taken_with(&v.view(), &kinds, &human(30), &r.person).expect("the erase");
    assert!([&ten, &badge_of_ten, &r.voiceprint].into_iter().all(|key| statement.keys().contains(key)));
    assert!(!statement.keys().contains(&r.other_voiceprint));

    // A body's move refuses a key that starts with a stored id and then begins no part.
    assert!(core_base::fingerprint::Id::from_stored(&[KEY_PART; 33]).is_none(), "the byte of a part begins no stored id");
    let voiceprint_kind = declared().into_iter().find(|k| k.name == VOICEPRINT).expect("the kind");
    let body_puts = |key: RowKey| put_table_row(&v.view(), SideRows(&v.view()), &|_: &RowKey| true, &voiceprint_kind, &human(40), plain(&key), &[]);
    assert_eq!(word(body_puts(under(VOICEPRINT, &r.other_person, b"1"))), w::WRONG_SHAPE);
    assert_eq!(word(body_puts(under(VOICEPRINT, &r.other_person, &[r.person.key.as_slice(), b"1"].concat()))), w::WRONG_SHAPE);
    for kept in [under(VOICEPRINT, &r.other_person, b""), under(VOICEPRINT, &r.other_person, b"/1"), under(VOICEPRINT, &r.other_person, &[r.person.key.as_slice(), b"/1/2"].concat())] {
        assert!(key_in_parts(&kept.key) && body_puts(kept).is_ok());
    }
    assert!(body_puts(RowKey::new(VOICEPRINT, &b"a key that starts with no stored id"[..])).is_ok(), "it hangs on no row, and is free");
}

/// The door: a body's document write replaces the WHOLE text as the view reads it, so over the whole view it
/// took out text of an edit its reader was never shown, and wrote that text's length into its own edit. A
/// document with an edit the reader is not shown is not rewritten by that reader's body.
#[test]
fn a_body_does_not_replace_a_document_that_has_an_edit_its_reader_is_not_shown() {
    let mut v = Vault::new();
    let room = Place { relationship: Axis::One(id("the room")), ..whole() };
    let elsewhere = Place { relationship: Axis::One(id("another room")), ..whole() };
    let outside = {
        let new = NewRecord { place: elsewhere, text: "said in another room".into(), fields: Default::default(), source: Source::UserStated, level: 0, written_from: vec![], origin: b"act-1/1".to_vec() };
        let (rid, batch) = put_record(&v.view(), &super::body_moves::record_kind(), &human(10), new).expect("the record");
        v.apply(&human(10), batch);
        core_rows::memory::record_key(rid)
    };
    let in_the_room = ScopeValue { reader: id("reader"), at: Moment(1000), sights: vec![Sight { place: room, window: Window::ALWAYS, floor: level::RESTRICTED }] };
    let writes = |v: &Vault, reader: &ScopeValue, at: u64, text: &str| {
        let view = v.view();
        let door = ScopedMemory::for_reader(ReaderScope::sealed(reader.clone()));
        MemoryCalls::put_entity(&door, &view, &page_kind(), &human(at), NewEntity { place: room, ..page("act-2/1", Some(text), vec![]) })
    };
    let (entity, batch) = writes(&v, &in_the_room, 20, "notes of the room").expect("the page is put");
    v.apply(&human(20), batch);
    let (_, batch) = writes(&v, &in_the_room, 21, "notes of the room, rewritten").expect("every edit is shown: the document is replaced whole");
    v.apply(&human(21), batch);

    // Someone adds words that came from a row in another room: an edit this reader is not shown.
    let change = DocumentChange { offset: 0, remove: 0, insert: "from another room: ".into(), source: Source::UserStated, written_from: vec![outside] };
    let batch = edit_document(&v.view(), &page_kind(), &human(22), entity, change).expect("the edit");
    v.apply(&human(22), batch);
    assert!(read_document(&v.view(), &in_the_room, entity).is_none() && read_document(&v.view(), &everyone(), entity).is_some());

    assert_eq!(word(writes(&v, &in_the_room, 23, "replaced by a reader who was not shown it all")), w::NOT_SHOWN);
    let (_, batch) = writes(&v, &everyone(), 24, "replaced by a reader who is shown every edit").expect("shown every edit");
    v.apply(&human(24), batch);
    assert_eq!(document_text(&v.view(), entity), "replaced by a reader who is shown every edit");
}
