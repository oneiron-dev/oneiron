//! The doors the reading of the second mend found open, each proved shut: an erase that missed a row whose key
//! is not in parts, a door that answered a body what it read in Memory's side rows, a document rewritten through
//! the view-trusting door, an erase whose reach followed the order of two marks, and a row hung under an erased row.

use super::body_moves::{Vault, card_kind, human, id, page, page_kind, record_kind, whole, word};
use super::erased_with::{BADGE, PERSON, Rows, VOICEPRINT, declared, register, vault};
use core_base::register::{Name, Refusal, Register};
use core_memory::narrowed::{NarrowedMemory, ScopeSeal, ScopedMemory};
use core_memory::words as w;
use core_memory::*;
use core_rows::memory::{MemoryCalls, NewRecord, Source};
use core_rows::scope::{Axis, Moment, Place, ReaderScope, ScopeValue, Sight, Window, level};
use core_rows::store::{Batch, Draft, KindDecl, Row, RowKey, Shape, View, Want, key_in_parts};
use core_store::Snapshot;

pub(super) fn plain(key: &RowKey) -> Draft {
    Draft::of(key.clone(), key.table.clone(), super::body_moves::whole(), &"bytes of the pack's own".to_string())
}
pub(super) fn put(v: &mut Vault, at: u64, key: &RowKey) {
    v.apply(&human(at), Batch::new().put(plain(key)));
}
pub(super) fn under(of: &RowKey, more: &[u8]) -> RowKey {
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
pub(super) struct BodysView<'a>(pub &'a Snapshot, pub &'a [RowKey]);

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

/// A view of a body's own making: the vault's rows, and at chosen keys a row the body made up.
pub(super) struct MadeUpView<'a>(pub &'a Snapshot, pub Vec<(RowKey, Row)>);

impl View for MadeUpView<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.1.iter().find(|(made_up, _)| made_up == key).map(|(_, row)| row.clone()).or_else(|| self.0.get(key))
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.0.scan(table, prefix)
    }
    fn seq(&self) -> u64 {
        self.0.seq()
    }
}

pub(super) fn room() -> Place {
    Place { relationship: Axis::One(id("the room")), ..whole() }
}
pub(super) fn record_at(v: &mut Vault, place: Place, text: &str, origin: &str) -> RowKey {
    let new = NewRecord { place, text: text.into(), fields: Default::default(), source: Source::UserStated, level: 0, written_from: vec![], origin: origin.as_bytes().to_vec() };
    let (rid, batch) = put_record(&v.view(), &record_kind(), &human(10), new).expect("the record");
    v.apply(&human(10), batch);
    core_rows::memory::record_key(rid)
}
pub(super) fn card(name: &str) -> RowKey {
    RowKey::new(card_kind().table, name.as_bytes())
}
pub(super) fn card_draft(key: &RowKey) -> Draft {
    Draft::of(key.clone(), card_kind().name, room(), &"a card".to_string())
}
pub(super) fn refusal(r: Result<Batch, Refusal>) -> Refusal {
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

    // Erased, deleted, standing unseen, and a lineage that names a row the reader is not shown: one answer. A key
    // closed by an erase answers its own word only to a reader whose place holds the whole world its mark keeps
    // (the chief's ruling of 2 Dec 2026); this reader sees one room.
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

    // The view is the body's to hand in. One of its own making, which answers a row of the room at the key of the
    // row in another room, does not make that row shown: the answer is the same one.
    let made_up = MadeUpView(&vault, vec![(outside.clone(), vault.get(&inside).expect("the row of the room"))]);
    let through_a_made_up_view = door.put_table_row(&made_up, &card_kind(), &human(31), card_draft(&cards[4]), &[inside.clone()]);
    assert_eq!(refusal(through_a_made_up_view), answers[1]);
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

/// The kinds in force and one more pair: a kind of the person's table (`pets.pet`) that names `tags.tag`, which
/// the person's own kind does not name.
fn kinds_with_a_tag() -> (Register<KindDecl>, Name) {
    let tag = Name::new("tags.tag");
    let mut pet = KindDecl::new(Name::new("pets.pet"), TABLE_ENTITY, Shape::Entity { document: None });
    pet.erased_with = vec![tag.clone()];
    (register(declared().into_iter().chain([pet, KindDecl::new(tag.clone(), tag.clone(), Shape::Table)]).collect()), tag)
}
/// A machine that holds the two persons and their rows, and a tag keyed under the first person.
fn machine_with_a_tag(tag: &Name) -> (Vault, Rows, RowKey) {
    let (mut v, r, _, _) = vault();
    let tagged = RowKey::new(tag.clone(), [r.person.key.as_slice(), b"/tag"].concat());
    put(&mut v, 12, &tagged);
    (v, r, tagged)
}

/// The door: for a row that is gone an erase took what EVERY kind of the row's table declares. Where the
/// delete's mark was heard before the erase's, a row went that stayed where the erase arrived while the row was
/// held, and two machines ended with different rows. The delete's mark keeps the name of the row's kind and the
/// erase reads it there: the asking machine and both orders of the two marks end with the same rows.
#[test]
fn a_delete_and_an_erase_heard_in_either_order_end_with_the_same_rows() {
    let (kinds, tag) = kinds_with_a_tag();
    let machine = || machine_with_a_tag(&tag);
    let rows = |v: &Vault| -> Vec<RowKey> {
        let view = v.view();
        [TABLE_ENTITY, VOICEPRINT, BADGE, tag.clone()].into_iter().flat_map(|table| view.scan(&table, b"").into_iter().map(move |(k, _)| RowKey::new(table.clone(), k))).collect()
    };

    let (mut asking, r, tagged) = machine();
    let mark = |v: &Vault| (mark_key_of(&r.person), v.view().get(&mark_key_of(&r.person)).expect("the mark"));
    let (_, batch) = delete_with(&asking.view(), &kinds, &human(20), &r.person, DeleteCause::Asked).expect("the delete");
    asking.apply(&human(20), batch);
    let deleted = mark(&asking);
    let (_, batch) = erase_taken_with(&asking.view(), &kinds, &human(30), &r.person).expect("the erase");
    asking.apply(&human(30), batch);
    let erased = mark(&asking);

    let hears_the_delete = |v: &mut Vault, at: u64| {
        let arrived = delete_arrived_with(&v.view(), &kinds, &deleted.0, &deleted.1, MarkLanding::InBatch).expect("the delete arrives");
        v.apply(&human(at), arrived.batch);
    };
    let hears_the_erase = |v: &mut Vault, at: u64| {
        let arrived = erase_arrived_with(&v.view(), &kinds, &erased.0, &erased.1, MarkLanding::InBatch).expect("the erase arrives");
        v.apply(&human(at), arrived.batch);
    };
    let (mut delete_first, _, _) = machine();
    hears_the_delete(&mut delete_first, 40);
    hears_the_erase(&mut delete_first, 41);
    let (mut erase_first, _, _) = machine();
    hears_the_erase(&mut erase_first, 40);
    hears_the_delete(&mut erase_first, 41);

    assert_eq!(rows(&delete_first), rows(&erase_first), "both orders of the two marks end with the same rows");
    assert_eq!(rows(&asking), rows(&erase_first), "and with the rows of the machine that asked");
    let left = rows(&erase_first);
    assert!(left.contains(&tagged) && left.contains(&r.other_voiceprint), "a row the person's kind does not name stays");
    assert!(!left.contains(&r.person) && !left.contains(&r.voiceprint), "the person and what its kind names are gone");

    // The erase is walked again whenever a later form of its mark arrives (a stage, a confirmation). Its own mark
    // keeps the kind the delete's mark kept, so a second hearing takes nothing more on any of the three.
    assert!(matches!(mark_of(&asking.view(), &r.person), Some(Mark::Erased { kind: Some(kind), .. }) if kind == PERSON), "the erase's mark keeps the kind");
    for machine in [&mut delete_first, &mut erase_first, &mut asking] {
        hears_the_erase(machine, 50);
        assert_eq!(rows(machine), left, "the erase heard again changes no row");
    }
}

/// The promise of the field the delete's mark gained: a mark written before it (its bytes end where the field
/// would begin) still reads, as "kind not kept"; a mark with no kind is written as those same bytes; and then,
/// and only then, an erase of the gone row takes what every kind of its table declares.
#[test]
fn a_delete_mark_written_before_the_kind_was_kept_still_reads_and_every_kind_of_its_table_then_counts() {
    let (kinds, tag) = kinds_with_a_tag();
    let (mut v, r, tagged) = machine_with_a_tag(&tag);
    let (_, batch) = delete_with(&v.view(), &kinds, &human(20), &r.person, DeleteCause::Asked).expect("the delete");
    v.apply(&human(20), batch);
    assert!(matches!(mark_of(&v.view(), &r.person), Some(Mark::Deleted { kind: Some(kind), .. }) if kind == PERSON), "the mark keeps the name of the row's kind");
    assert!(matches!(mark_of(&v.view(), &r.voiceprint), Some(Mark::Deleted { kind: Some(kind), .. }) if kind == VOICEPRINT), "and the mark of each row that went with it");
    let (statement, _) = erase_taken_with(&v.view(), &kinds, &human(30), &r.person).expect("the erase");
    assert!(!statement.keys().contains(&tagged), "the kind was kept: only what it declares");

    // The same mark as it was written before the field: deleted, at 20, not by retention, no parts, and no more bytes.
    let before = vec![1u8, 20, 0, 0];
    let not_kept = Mark::Deleted { at: Moment(20), by_retention: false, parts: Vec::new(), kind: None };
    assert_eq!(core_memory::stored::bytes(&not_kept), before, "a mark with no kind is written as before the field");
    let standing = v.view().get(&mark_key_of(&r.person)).expect("the delete's mark");
    v.apply(&human(21), Batch::new().put(Draft::new(mark_key_of(&r.person), standing.kind.clone(), standing.place, before)));
    assert_eq!(mark_of(&v.view(), &r.person), Some(not_kept), "it reads, as kind not kept");
    let (statement, _) = erase_taken_with(&v.view(), &kinds, &human(30), &r.person).expect("the erase");
    assert!(statement.keys().contains(&tagged), "no kind kept: every kind of the row's table counts");
}

/// The door: a row hung by its KEY under an erased row was accepted after the erase, and nothing ever took it: a
/// second erase of that row is refused as begun. A body's move refuses a key that hangs on a key which carries an
/// erase mark, in whatever table that row was, with the one answer of a row that cannot be made.
#[test]
fn a_body_puts_no_row_under_the_key_of_an_erased_row() {
    let kinds = register(declared());
    let (mut v, r, _, _) = vault();
    let voiceprint_kind = declared().into_iter().find(|k| k.name == VOICEPRINT).expect("the kind");
    let body_puts = |v: &Vault, key: &RowKey| {
        let view = v.view();
        put_table_row(&view, SideRows(&view), &|_: &RowKey| true, &voiceprint_kind, &human(40), plain(key), &[])
    };
    // Under the person; under the person's voiceprint; and under the person and one more stored id.
    let late = [under(&r.person, b"/late"), under(&r.voiceprint, b"/2"), under(&r.person, &[r.other_person.key.as_slice(), b"/x"].concat())];
    assert!(late.iter().all(|key| body_puts(&v, key).is_ok()), "while the person stands, each is put");

    let (statement, batch) = erase_taken_with(&v.view(), &kinds, &human(30), &r.person).expect("the erase");
    assert!(statement.keys().contains(&r.voiceprint));
    v.apply(&human(30), batch);
    // The voiceprint went with the person: its own key, and a key of its table under it, answer the word of a key
    // closed by an erase. A key that only hangs on the erased person (another table) answers the one word of before.
    let erased_itself = refusal(body_puts(&v, &r.voiceprint));
    assert_eq!(erased_itself.word, w::ROW_ERASED);
    assert_eq!(refusal(body_puts(&v, &late[1])), erased_itself, "one answer, for the erased row and for a row of its table under it");
    let under_it = refusal(body_puts(&v, &late[0]));
    assert_eq!(under_it.word, w::NOT_SHOWN);
    assert_eq!(refusal(body_puts(&v, &late[2])), under_it, "one answer for every row under the erased person");
    assert!(body_puts(&v, &under(&r.other_person, b"/late")).is_ok(), "a row under another person's key is put as before");
    assert_eq!(word(erase_taken_with(&v.view(), &kinds, &human(50), &r.person)), w::ERASE_BEGUN, "no second erase would have taken a late row");

    // What the Gate's commit check asks for a bare draft, which passes no move of Memory's: the same answer.
    let view = v.view();
    let kept_out = |key: &RowKey| kept_out_by_a_mark(SideRows(&view), key);
    assert!(late.iter().chain([&r.voiceprint]).all(kept_out) && !kept_out(&under(&r.other_person, b"/late")));

    // Through the door a body is handed, made for the pack of that kind.
    let door = ScopedMemory::for_reader_with_side_rows(ReaderScope::sealed(super::body_moves::everyone()), SideRows(&view), Name::new("voice"));
    assert_eq!(refusal(door.put_table_row(&BodysView(&view, &[]), &voiceprint_kind, &human(51), plain(&late[0]), &[])), under_it);
}

/// The first reading's last line on the erased key's word: a voiceprint put under an erased person the reader was
/// NEVER shown was answered `memory.row_erased`, so a body learned that the person was erased. It is answered as for
/// a row that stands unseen: the one word, and nothing of the person.
#[test]
fn a_voiceprint_under_an_erased_person_the_reader_was_never_shown_is_answered_as_unseen() {
    let kinds = register(declared());
    let (mut v, r, _, _) = vault();
    let voiceprint_kind = declared().into_iter().find(|k| k.name == VOICEPRINT).expect("the kind");
    let (statement, batch) = erase_taken_with(&v.view(), &kinds, &human(30), &r.person).expect("the erase");
    assert!(statement.keys().contains(&r.voiceprint));
    v.apply(&human(30), batch);
    let view = v.view();
    // A reader shown nobody, through the door made for the voiceprint's pack.
    let door = ScopedMemory::for_reader_with_side_rows(ReaderScope::sealed(ScopeValue { reader: id("reader"), at: Moment(1000), sights: Vec::new() }), SideRows(&view), Name::new("voice"));
    let answer = refusal(door.put_table_row(&BodysView(&view, &[]), &voiceprint_kind, &human(40), plain(&under(&r.person, b"/late")), &[]));
    assert_eq!((answer.word, answer.why.as_str()), (w::NOT_SHOWN, "no row can be made at this key by this reader"), "the answer of a row that stands unseen or was deleted");
}

/// The promise: whose walk it is is the caller's word, never read from the reading of ME-7. Under EITHER reading of
/// what an erase does to a row derived before it, the erase of a row that is gone takes the declared rows under
/// its key; a delete's walk takes none (a delete already applied changes nothing).
#[test]
fn an_erase_under_either_reading_takes_the_declared_rows_of_a_row_that_is_gone() {
    let kinds = register(declared());
    let (mut v, r, _, _) = vault();
    let (_, batch) = delete_with(&v.view(), &kinds, &human(20), &r.person, DeleteCause::Asked).expect("the delete");
    v.apply(&human(20), batch);
    let late = under(&r.person, b"/late");
    put(&mut v, 21, &late);
    let reach = |walk: Walk| erased_with(&v.view(), &kinds, &|_: &RowKey| Vec::new(), &r.person, walk).statement.keys();
    for reading in [DerivedOnErase::ErasedWithSource, DerivedOnErase::KeepsWhatItHad] {
        assert!(reach(Walk::Erase(reading)).contains(&late), "an erase under {reading:?}");
    }
    assert!(!reach(Walk::Delete).contains(&late), "a delete takes nothing declared with a row that is gone");
}

/// The promise of the one constant, over every table Memory declares and not three of them by name: the table of
/// each kind of Memory's, its side rows and its index included, is under `core_rows::memory::MEMORY`, and a
/// pack's table whose name only begins with the same letters is not.
#[test]
fn the_table_of_every_kind_memory_declares_is_under_the_one_prefix() {
    let tables: std::collections::BTreeSet<Name> = kinds().into_iter().map(|kind| kind.table).collect();
    for content_or_side in [TABLE_ENTITY, core_memory::shapes::TABLE_DOCUMENT, core_memory::shapes::TABLE_LINEAGE, mark_key_of(&card("any")).table] {
        assert!(tables.contains(&content_or_side), "{content_or_side} is declared");
    }
    assert!(tables.iter().all(|table| table.is_under(&core_rows::memory::MEMORY)), "{tables:?}");
    assert!(!Name::new("memories.card").is_under(&core_rows::memory::MEMORY));
}

/// The door: a machine that never held the erased row, and holds no mark of it, had no kind to read at the first
/// hearing of the erase, so every kind of the row's table counted there and it took a row the other machines
/// keep. The erase's mark carries the kind, and the walk of an arriving erase reads it from the mark that arrives.
#[test]
fn an_erase_that_arrives_where_the_row_was_never_held_reads_the_kind_its_mark_carries() {
    let (kinds, tag) = kinds_with_a_tag();
    let (mut asking, r, tagged) = machine_with_a_tag(&tag);
    let (_, batch) = erase_taken_with(&asking.view(), &kinds, &human(30), &r.person).expect("the erase");
    asking.apply(&human(30), batch);
    let erased = (mark_key_of(&r.person), asking.view().get(&mark_key_of(&r.person)).expect("the erase's mark"));

    // This machine holds two rows keyed under the person and never held the person.
    let mut never_held = Vault::new();
    let voiceprint = under(&r.person, b"/print");
    for key in [&tagged, &voiceprint] {
        put(&mut never_held, 12, key);
    }
    let arrived = erase_arrived_with(&never_held.view(), &kinds, &erased.0, &erased.1, MarkLanding::InBatch).expect("the erase arrives");
    never_held.apply(&human(40), arrived.batch);
    assert!(never_held.view().get(&voiceprint).is_none(), "what the person's kind names goes");
    assert!(never_held.view().get(&tagged).is_some() && asking.view().get(&tagged).is_some(), "what it does not name stays, as on the asking machine");
}
