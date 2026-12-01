//! The doors the reading of the second mend found open, each proved shut: an erase that missed a row whose key
//! is not in parts, a door that answered a body what it read in Memory's side rows, a document rewritten through
//! the view-trusting door, an erase whose reach followed the order of two marks, and a row hung under an erased row.

use super::body_moves::{Vault, card_kind, human, id, page, page_kind, record_kind, whole, word};
use super::erased_with::{VOICEPRINT, declared, register, vault};
use core_base::register::{Name, Refusal};
use core_memory::narrowed::{NarrowedMemory, ScopeSeal, ScopedMemory};
use core_memory::words as w;
use core_memory::*;
use core_rows::memory::{MemoryCalls, NewRecord, Source};
use core_rows::scope::{Axis, Moment, Place, ReaderScope, ScopeValue, Sight, Window, level};
use core_rows::store::{Batch, Draft, KindDecl, Row, RowKey, Shape, View, Want, key_in_parts};
use core_store::Snapshot;

fn plain(key: &RowKey) -> Draft {
    Draft::of(key.clone(), key.table.clone(), super::body_moves::whole(), &"bytes of the pack's own".to_string())
}
fn put(v: &mut Vault, at: u64, key: &RowKey) {
    v.apply(&human(at), Batch::new().put(plain(key)));
}
fn under(of: &RowKey, more: &[u8]) -> RowKey {
    RowKey::new(VOICEPRINT, [of.key.as_slice(), more].concat())
}

/// The door: a pack's plain row with no sources is a bare draft in its body's batch, so no move of Memory's sees
/// its key. One keyed `<person id>` + `print`, or + a number, is not in parts, and the boundary of a part made
/// the erase of the person MISS it. A key that does not keep the rule of parts goes with every row whose key it
/// starts with, as before the boundary: too much is taken rather than too little.
#[test]
fn an_erase_takes_a_row_whose_key_is_under_the_erased_rows_key_and_is_not_in_parts() {
    let kinds = register(declared());
    let rows_not_in_parts = |person: &RowKey| [under(person, b"print"), under(person, &7u64.to_be_bytes())];

    let (mut v, r, _, _) = vault();
    let loose = rows_not_in_parts(&r.person);
    for key in &loose {
        assert!(!key_in_parts(&key.key), "the key keeps no rule of parts");
        put(&mut v, 12, key);
    }
    put(&mut v, 12, &rows_not_in_parts(&r.other_person)[0]);
    let (statement, taken) = erase_taken_with(&v.view(), &kinds, &human(30), &r.person).expect("the erase");
    assert!(loose.iter().all(|key| statement.reach.iter().any(|x| x.key == *key && x.why == Reach::PartOf(r.person.clone()))), "both rows are in the statement");
    v.apply(&human(30), taken);
    assert!(loose.iter().all(|key| v.view().get(key).is_none()), "no row under the person's key outlives the erase");
    assert!(v.view().get(&rows_not_in_parts(&r.other_person)[0]).is_some() && v.view().get(&r.other_voiceprint).is_some(), "another person's rows stay");

    // A delete takes them too, and a key in parts still hangs only where a part begins.
    let (mut v, r, _, _) = vault();
    let (one, ten) = (under(&r.person, b"/1"), under(&r.person, b"/10"));
    for key in rows_not_in_parts(&r.person).iter().chain([&one, &ten]) {
        put(&mut v, 12, key);
    }
    let (statement, _) = delete_with(&v.view(), &kinds, &human(20), &one, DeleteCause::Asked).expect("the delete of one part");
    assert_eq!(statement.keys(), vec![one.clone()], "a sibling in parts and a row of the person's that is not in parts stay");
    let (statement, _) = delete_with(&v.view(), &kinds, &human(21), &r.person, DeleteCause::Asked).expect("the delete of the person");
    assert!(rows_not_in_parts(&r.person).iter().chain([&one, &ten]).all(|key| statement.keys().contains(key)));
}

/// A body's view as the Gate narrows it: it gives no side row of Memory's, and not the rows listed as hidden.
struct BodysView<'a>(&'a Snapshot, &'a [RowKey]);

impl BodysView<'_> {
    fn hides(&self, key: &RowKey) -> bool {
        key.table == mark_key_of(key).table || key.table == lineage_key(key).table || self.1.contains(key)
    }
}
impl View for BodysView<'_> {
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

fn room() -> Place {
    Place { relationship: Axis::One(id("the room")), ..whole() }
}
fn record_at(v: &mut Vault, place: Place, text: &str, origin: &str) -> RowKey {
    let new = NewRecord { place, text: text.into(), fields: Default::default(), source: Source::UserStated, level: 0, written_from: vec![], origin: origin.as_bytes().to_vec() };
    let (rid, batch) = put_record(&v.view(), &record_kind(), &human(10), new).expect("the record");
    v.apply(&human(10), batch);
    core_rows::memory::record_key(rid)
}
fn card(name: &str) -> RowKey {
    RowKey::new(card_kind().table, name.as_bytes())
}
fn card_draft(key: &RowKey) -> Draft {
    Draft::of(key.clone(), card_kind().name, room(), &"a card".to_string())
}
fn refusal(r: Result<Batch, Refusal>) -> Refusal {
    r.expect_err("the move is refused")
}

/// The door: the whole view sits inside the door a body is handed, and what the move read there was answered to
/// the body: the kind was the body's to hand in, the word told an erased row from a deleted one, and the old
/// lineage (the keys and marks of its sources, its seal) went into the batch. The door is made for ONE pack and
/// refuses a kind of another's; a row that was erased, one that was deleted, one that stands and is not shown,
/// and one whose lineage names a row its reader is not shown are ONE answer; and a batch that is answered holds
/// no source its reader is not shown.
#[test]
fn a_door_made_for_one_pack_answers_a_body_one_word_and_no_byte_of_what_it_read_in_the_side_rows() {
    let mut v = Vault::new();
    let elsewhere = Place { relationship: Axis::One(id("another room")), ..whole() };
    let inside = record_at(&mut v, room(), "said in the room", "act-1/1");
    let outside = record_at(&mut v, elsewhere, "said in another room", "act-1/2");
    let all = |_: &RowKey| true;
    let cards = [card("stands"), card("erased"), card("deleted"), card("stands unseen"), card("from another room")];
    for (key, source) in cards.iter().zip([&inside, &inside, &inside, &inside, &outside]) {
        let batch = put_table_row(&v.view(), SideRows(&v.view()), &all, &card_kind(), &human(20), card_draft(key), &[source.clone()]).expect("the row is put");
        v.apply(&human(20), batch);
    }
    let (_, batch) = erase_taken(&v.view(), &human(21), &cards[1]).expect("the erase");
    v.apply(&human(21), batch);
    let batch = delete(&v.view(), &human(22), &cards[2], DeleteCause::Asked).expect("the delete");
    v.apply(&human(22), batch);
    // Another pack's row, with a lineage: a kind and a key the body of the pack `test` hands in itself.
    let theirs = RowKey::new(VOICEPRINT, &b"a row of another pack"[..]);
    let their_kind = KindDecl::new(VOICEPRINT, VOICEPRINT, Shape::Table);
    let their_draft = || Draft::of(theirs.clone(), VOICEPRINT, room(), &"bytes of another pack".to_string());
    let batch = put_table_row(&v.view(), SideRows(&v.view()), &all, &their_kind, &human(23), their_draft(), &[outside.clone()]).expect("their row");
    v.apply(&human(23), batch);

    let vault = v.view();
    let hidden = [cards[3].clone()];
    let bodys = BodysView(&vault, &hidden);
    let in_the_room = ScopeValue { reader: id("reader"), at: Moment(1000), sights: vec![Sight { place: room(), window: Window::ALWAYS, floor: level::RESTRICTED }] };
    let door = ScopedMemory::for_reader_with_side_rows(ReaderScope::sealed(in_the_room), SideRows(&vault), Name::new("test"));
    let puts = |kind: &KindDecl, draft: Draft| door.put_table_row(&bodys, kind, &human(30), draft, &[inside.clone()]);

    // A kind that is not the calling pack's is refused, and the refusal is the same whatever stands at the key.
    let not_its_own = refusal(puts(&their_kind, their_draft()));
    assert_eq!(not_its_own.word, w::WRONG_SHAPE);
    let nothing_there = Draft::of(RowKey::new(VOICEPRINT, &b"no row"[..]), VOICEPRINT, room(), &"bytes".to_string());
    assert_eq!(refusal(puts(&their_kind, nothing_there)), not_its_own, "nothing of another pack's key is answered");

    // Erased, deleted, standing unseen, and a lineage that names a row the reader is not shown: one answer.
    let answers: Vec<Refusal> = cards[1..].iter().map(|key| refusal(puts(&card_kind(), card_draft(key)))).collect();
    assert_eq!(answers[0].word, w::NOT_SHOWN);
    assert!(answers.iter().all(|answer| *answer == answers[0]), "a body does not learn which: {answers:?}");

    // A row that stands, is given, and has a lineage of rows the reader is shown is rewritten, and its batch
    // names no row the reader is not shown.
    let batch = puts(&card_kind(), card_draft(&cards[0])).expect("a rewrite");
    let outside_bytes = outside.key.as_slice();
    for want in &batch.wants {
        let Want::Put(draft) = want else { panic!("a rewrite only puts") };
        assert!(!draft.body.windows(outside_bytes.len()).any(|bytes| bytes == outside_bytes));
    }
    assert!(batch.wants.iter().any(|want| matches!(want, Want::Put(d) if d.key == lineage_key(&cards[0]))), "the lineage only grows");
}

/// The door: through the door that trusts the body's view (`NarrowedMemory`, the one the Gate hands today) the
/// guard of a document was empty. The Gate's view gives every edit of a document or none, so for a reader who is
/// not shown the document it read as empty, and the write landed one more edit numbered 0 into it. That door
/// cannot know what its reader is not shown, and makes no write that carries a document.
#[test]
fn the_door_that_trusts_the_bodys_view_writes_no_document() {
    let mut v = Vault::new();
    let all = |_: &RowKey| true;
    let (entity, batch) = put_entity_with_document(&v.view(), &all, &page_kind(), &human(20), page("act-2/1", Some("notes its reader is not shown"), vec![])).expect("the page");
    v.apply(&human(20), batch);
    let vault = v.view();
    let edits: Vec<RowKey> = vault.scan(&core_memory::shapes::TABLE_DOCUMENT, &entity.0.to_stored()).into_iter().map(|(k, _)| RowKey::new(core_memory::shapes::TABLE_DOCUMENT, k)).collect();
    assert_eq!(edits.len(), 1, "the document has one edit");
    // The Gate's view for a reader who is shown the entity and not its document: the entity, and no edit.
    let bodys = BodysView(&vault, &edits);
    let door: &dyn MemoryCalls = &NarrowedMemory;
    assert!(door.read_row(&bodys, &entity_key(entity)).is_some() && core_memory::narrowed::read_document(&bodys, entity) == Some(String::new()));

    let over_it = || page("act-2/1", Some("written over a document its reader was not shown"), vec![]);
    assert_eq!(word(door.put_entity(&bodys, &page_kind(), &human(21), over_it())), w::SIDE_ROWS_NOT_HANDED);
    assert_eq!(word(door.put_entity_with_claims(&bodys, &page_kind(), &human(21), over_it(), Vec::new())), w::SIDE_ROWS_NOT_HANDED);
    assert_eq!(word(door.put_entity(&vault, &page_kind(), &human(21), page("act-2/2", Some("a new page"), vec![]))), w::SIDE_ROWS_NOT_HANDED, "nor a first document");
    assert!(door.put_entity(&bodys, &page_kind(), &human(21), page("act-2/1", None, vec![])).is_ok(), "the small facts are written as before");

    // The door that knows its reader writes it where the reader is shown every edit (`second_reading`).
    let everyone = ReaderScope::sealed(super::body_moves::everyone());
    assert!(ScopedMemory::for_reader(everyone).put_entity(&vault, &page_kind(), &human(21), over_it()).is_ok());
}
