//! Need G37, the second reading of the text layer: one arrived row never makes a document unreadable for every
//! reader, costs what its real size costs, and the two doors of the contract refuse a write on a document their
//! reader is not given whole (`MemoryCalls::edit`, `fork_at`, `import`: reader not shown, written_from not shown).

use super::body_moves::{Vault, everyone, human, id, page_kind};
use super::text_ops::{a_page, edit, op_rows_of, read, replace, two_machines};
use core_memory::narrowed::{NarrowedMemory, ScopeSeal, ScopedMemory};
use core_memory::shapes::TABLE_DOCUMENT;
use core_memory::text_ops::{KIND_DOCUMENT_OP, OpRow, op_id, op_key, op_of_key};
use core_memory::*;
use core_rows::document::{CharId, CharSpan, DocumentId, OpId, Version};
use core_rows::memory::MemoryCalls;
use core_rows::scope::{Place, ReaderScope, Window, level};
use core_rows::store::{Batch, RowKey, View, Want};
use core_scope::{ScopeValue, Sight};

/// A row of an operation another machine made from `row` (true hash, own key), as `receive` would land it.
fn arrive(v: &mut Vault, document: DocumentId, row: OpRow) -> OpId {
    let id = op_id(&row);
    let place = v.view().get(&entity_key(document.entity)).expect("the entity").place;
    v.apply(&human(60), Batch::new().put(core_memory::stored::draft(op_key(document.entity, id), KIND_DOCUMENT_OP, place, &row)));
    id
}

/// The operation row a batch puts first.
fn first_op(batch: &Batch) -> OpRow {
    batch.wants.iter().find_map(|want| match want {
        Want::Put(d) if op_of_key(&d.key).is_some() => postcard::from_bytes(&d.body).ok(),
        _ => None,
    }).expect("an operation in the batch")
}

/// HIGH of the second reading: an operation on A anchored on a character of the old door's text, and a replace of
/// the whole text through the old door on B, which holds no operation yet. Once both hold both rows, both read one
/// text, and the document still takes an edit.
#[test]
fn an_old_door_replace_made_apart_from_an_operation_leaves_the_document_readable_on_both() {
    let (mut a, mut b, doc) = two_machines("hello");
    let r = read(&a, doc, None);
    let (_, on_a) = edit(&mut a, 20, doc, &r.version, vec![replace(&r, 5, 5, " world")]);
    let change = DocumentChange { offset: 0, remove: 5, insert: "bye".into(), source: Source::UserStated, written_from: vec![] };
    let on_b = edit_document(&b.view(), &page_kind(), &human(21), doc.entity, change).expect("the old door's replace on B");
    assert!(on_b.wants.iter().all(|w| !matches!(w, Want::Put(d) if op_of_key(&d.key).is_some())), "B holds no operation: the old door writes its own form");
    b.apply(&human(21), on_b.clone());
    a.apply(&human(30), op_rows_of(&on_b));
    b.apply(&human(30), op_rows_of(&on_a));

    let (ra, rb) = (read(&a, doc, None), read(&b, doc, None));
    assert_eq!(ra, rb, "one fold of one set of rows on both machines");
    assert_eq!(ra.text, "bye world", "the replace and the operation both stand");
    assert_eq!(document_text(&a.view(), doc.entity), "bye world", "the old door reads the same head");
    edit(&mut a, 40, doc, &ra.version, vec![replace(&ra, 0, 3, "so long")]);
    assert_eq!(read(&a, doc, None).text, "so long world", "the document still takes an edit");
}

/// MED of the second reading: an arrived operation with a true hash whose anchor is no character is skipped and
/// named, never the end of the head; the reads before and after it, and the next edit, stand.
#[test]
fn an_unplaceable_operation_is_skipped_and_named_and_the_head_still_reads() {
    let mut v = Vault::new();
    let doc = a_page(&mut v, "act-1/page", "the plan");
    let r = read(&v, doc, None);
    let (v1, batch) = edit(&mut v, 20, doc, &r.version, vec![replace(&r, 8, 8, " holds")]);
    let mut stray = first_op(&batch);
    stray.op.cause = v1.clone();
    stray.op.after = Some(CharId { op: OpId::of(&[b"no such operation"]), index: 0 });
    stray.op.insert = "zebra".into();
    stray.at = core_rows::scope::Moment(55);
    let bad = arrive(&mut v, doc, stray);

    let head = read(&v, doc, None);
    assert_eq!(head.text, "the plan holds", "the head reads without the operation that cannot be placed");
    assert_eq!(head.version, Version::of([bad]), "the version names it: a pin is a pin");
    assert_eq!(head.skipped, vec![bad], "the read names the operation it could not place");
    let folded = core_memory::text_ops::Loaded::of(&v.view(), doc.entity).folded_at(&v.view(), doc, &head.version).expect("the set folds");
    assert_eq!(folded.skipped, vec![bad], "the fold names the operation it skipped");
    edit(&mut v, 70, doc, &head.version, vec![replace(&head, 0, 3, "a")]);
    assert_eq!(read(&v, doc, None).text, "a plan holds", "the document still takes an edit on top of it");
}

/// MED of the second reading: a stored span is never a loop bound. An arrived delete of `0..u32::MAX` costs the
/// characters that exist, and deletes exactly those.
#[test]
fn an_arrived_delete_span_costs_the_characters_that_exist() {
    let mut v = Vault::new();
    let doc = a_page(&mut v, "act-1/page", "the plan");
    let r = read(&v, doc, None);
    let (v1, batch) = edit(&mut v, 20, doc, &r.version, vec![replace(&r, 8, 8, " holds")]);
    let mut wide = first_op(&batch);
    wide.op.cause = v1.clone();
    wide.op.after = None;
    wide.op.insert = String::new();
    wide.op.delete = vec![CharSpan { op: v1.heads[0], from: 0, to: u32::MAX }];
    wide.at = core_rows::scope::Moment(55);
    arrive(&mut v, doc, wide);
    let started = std::time::Instant::now();
    assert_eq!(read(&v, doc, None).text, "the plan", "the span deletes the six characters its operation inserted");
    assert!(started.elapsed() < std::time::Duration::from_secs(2), "one read costs the real size: {:?}", started.elapsed());
}

/// The twin of the span: an emptied length under an erase's mark is not walked past the declared most characters
/// of one operation; such a row is skipped and named, and the rest of the document reads.
#[test]
fn an_emptied_length_past_the_most_of_one_operation_is_skipped() {
    let mut v = Vault::new();
    let doc = a_page(&mut v, "act-1/page", "the plan");
    let r = read(&v, doc, None);
    let (v1, batch) = edit(&mut v, 20, doc, &r.version, vec![replace(&r, 8, 8, " holds")]);
    let key = op_key(doc.entity, v1.heads[0]);
    let mut body = first_op(&batch);
    body.op.insert.clear();
    body.op.emptied = u32::MAX;
    let (_, begun) = erase_begin(&v.view(), &human(89), &key).expect("the erase begins");
    v.apply(&human(89), begun);
    let place = v.view().get(&key).expect("the row").place;
    v.apply(&human(90), Batch::new().put(core_memory::stored::draft(key, KIND_DOCUMENT_OP, place, &body)));
    let started = std::time::Instant::now();
    assert_eq!(read(&v, doc, None).text, "the plan");
    assert!(started.elapsed() < std::time::Duration::from_secs(2), "one read costs the real size: {:?}", started.elapsed());
    assert!(core_memory::text_ops::MOST_CHARS_OF_ONE_OP < u32::MAX);
}

/// An edit of more characters than one operation holds is written as a chain of operations, and reads whole.
#[test]
fn a_long_insert_is_written_as_a_chain_and_reads_whole() {
    let mut v = Vault::new();
    let doc = a_page(&mut v, "act-1/page", "ab");
    let r = read(&v, doc, None);
    let long: String = "xyz".repeat(core_memory::text_ops::MOST_CHARS_OF_ONE_OP as usize / 2);
    let (_, batch) = edit(&mut v, 20, doc, &r.version, vec![replace(&r, 1, 1, &long)]);
    let ops = batch.wants.iter().filter(|w| matches!(w, Want::Put(d) if op_of_key(&d.key).is_some())).count();
    assert_eq!(ops, 2, "two operations, each within the most of one");
    assert_eq!(read(&v, doc, None).text, format!("a{long}b"));
}

/// MED of the second reading: the old door asks for an operation (`Loaded::of_if_ops`), not for a row at an
/// operation's key length.
#[test]
fn a_row_that_is_no_operation_leaves_the_old_door_writing_its_own_form() {
    let mut v = Vault::new();
    let doc = a_page(&mut v, "act-1/page", "the plan");
    let key = op_key(doc.entity, OpId::of(&[b"no operation"]));
    let place = v.view().get(&entity_key(doc.entity)).expect("the entity").place;
    v.apply(&human(15), Batch::new().put(core_memory::stored::draft(key, KIND_DOCUMENT_OP, place, &"not an operation".to_string())));
    let change = DocumentChange { offset: 8, remove: 0, insert: " holds".into(), source: Source::UserStated, written_from: vec![] };
    let batch = edit_document(&v.view(), &page_kind(), &human(20), doc.entity, change).expect("the edit");
    let puts: Vec<_> = batch.wants.iter().filter_map(|w| match w { Want::Put(d) if d.key.table == TABLE_DOCUMENT => Some(d.key.clone()), _ => None }).collect();
    assert!(!puts.is_empty() && puts.iter().all(|k| op_of_key(k).is_none()), "the old door's edit row, not an operation");
    v.apply(&human(20), batch);
    assert_eq!(document_text(&v.view(), doc.entity), "the plan holds");
}

fn door(scope: ScopeValue) -> ScopedMemory<'static> {
    ScopedMemory::for_reader(ReaderScope::sealed(scope))
}

/// A page with a fork, then one operation written from a record in a world the plain reader does not see.
fn a_page_with_a_hidden_operation(v: &mut Vault) -> (DocumentId, DocumentId, Version, Version, RowKey) {
    let head = a_page(v, "act-1/page", "the plan");
    let r = read(v, head, None);
    let (before, _) = edit(v, 20, head, &r.version, vec![replace(&r, 0, 3, "a")]);
    let (fork, batch) = fork_document(&v.view(), &page_kind(), &human(21), head, &before).expect("the fork");
    v.apply(&human(21), batch);
    let fork_at = read(v, fork, None).version;
    let elsewhere = Place::whole_world(id("another-world"));
    let new = NewRecord { place: elsewhere, text: "the secret source".into(), fields: Default::default(), source: Source::UserStated, level: 0, written_from: vec![], origin: b"act-2/record".to_vec() };
    let record_kind = kinds().into_iter().find(|k| k.name == core_memory::shapes::KIND_RECORD).expect("the record kind");
    let (rid, batch) = put_record(&v.view(), &record_kind, &human(25), new).expect("the record");
    v.apply(&human(25), batch);
    (head, fork, before, fork_at, record_key(rid))
}

fn wide() -> ScopeValue {
    let mut wide = everyone();
    wide.sights.push(Sight { place: Place::whole_world(id("another-world")), window: Window::ALWAYS, floor: level::RESTRICTED });
    wide
}

/// The doors' refusals of `MemoryCalls` (reader not shown, written_from not shown), proved through ScopedMemory.
#[test]
fn the_scoped_door_refuses_a_write_its_reader_is_not_given_whole() {
    let mut v = Vault::new();
    let (head, fork, before, fork_at, hidden_source) = a_page_with_a_hidden_operation(&mut v);
    let (plain, both) = (door(everyone()), door(wide()));
    let r = read(&v, head, Some(&before));
    let words = core_memory::words::NOT_SHOWN;

    // written_from not shown: the plain reader may not write from the record; the reader of both worlds may.
    let from_hidden = |d: &ScopedMemory| d.edit(&v.view(), &page_kind(), &human(30), head, &before, vec![replace(&r, 0, 0, "x")], Source::UserStated, std::slice::from_ref(&hidden_source));
    assert_eq!(from_hidden(&plain).unwrap_err().word, core_memory::words::SOURCE_NOT_SHOWN, "a source the reader is not shown is refused, as by every body move");
    let (hidden, batch) = from_hidden(&both).expect("a reader of both worlds writes from it");
    v.apply(&human(30), batch);

    // reader not shown: one operation from the hidden world withholds every line from the plain reader.
    let rh = read(&v, head, Some(&hidden));
    assert_eq!(plain.edit(&v.view(), &page_kind(), &human(40), head, &hidden, vec![replace(&rh, 0, 0, "y")], Source::UserStated, &[]).unwrap_err().word, words, "edit");
    assert_eq!(plain.fork_at(&v.view(), &page_kind(), &human(40), head, &before).unwrap_err().word, words, "fork_at");
    assert_eq!(plain.import(&v.view(), &page_kind(), &human(40), head, fork, &fork_at).unwrap_err().word, words, "import");
    assert!(both.fork_at(&v.view(), &page_kind(), &human(40), head, &before).is_ok(), "the reader of both worlds is given it");
    assert!(both.import(&v.view(), &page_kind(), &human(40), head, fork, &fork_at).is_ok());
}

/// The door that trusts the body's view refuses the three writes, as it refuses a put that carries a document:
/// through it a withheld document reads as an empty one.
#[test]
fn the_trusted_door_refuses_every_write_on_a_document() {
    let mut v = Vault::new();
    let (head, fork, before, fork_at, _) = a_page_with_a_hidden_operation(&mut v);
    let r = read(&v, head, Some(&before));
    let word = core_memory::words::SIDE_ROWS_NOT_HANDED;
    let view = v.view();
    assert_eq!(NarrowedMemory.edit(&view, &page_kind(), &human(40), head, &before, vec![replace(&r, 0, 0, "y")], Source::UserStated, &[]).unwrap_err().word, word);
    assert_eq!(NarrowedMemory.fork_at(&view, &page_kind(), &human(40), head, &before).unwrap_err().word, word);
    assert_eq!(NarrowedMemory.import(&view, &page_kind(), &human(40), head, fork, &fork_at).unwrap_err().word, word);
}

/// The twin through the cause: an arrived operation whose cause names no operation here (and no erase took one)
/// waits, left out of its line; the head reads and takes an edit. Only a version that names it is missing.
#[test]
fn an_operation_whose_cause_is_not_here_waits_and_the_head_still_reads() {
    let mut v = Vault::new();
    let doc = a_page(&mut v, "act-1/page", "the plan");
    let r = read(&v, doc, None);
    let (v1, batch) = edit(&mut v, 20, doc, &r.version, vec![replace(&r, 8, 8, " holds")]);
    let mut dangling = first_op(&batch);
    dangling.op.cause = Version::of([v1.heads[0], OpId::of(&[b"never carried here"])]);
    dangling.op.after = None;
    dangling.op.insert = "zebra ".into();
    dangling.op.delete = vec![];
    dangling.at = core_rows::scope::Moment(55);
    let waiting = arrive(&mut v, doc, dangling);

    let head = read(&v, doc, None);
    assert_eq!(head.text, "the plan holds", "the head reads without the operation that waits for its cause");
    assert_eq!(head.version, v1);
    assert_eq!(core_memory::text_ops::read_at(&v.view(), doc, Some(&Version::of([waiting]))), None, "a version that names it is missing");
    edit(&mut v, 70, doc, &head.version, vec![replace(&head, 0, 3, "a")]);
    assert_eq!(read(&v, doc, None).text, "a plan holds", "the document still takes an edit");
    assert_eq!(document_text(&v.view(), doc.entity), "a plan holds", "the old door reads the same head");
}

/// MED of the second reading of run 2: a head that leaves out an operation waiting for its cause says so, by the
/// operation's id; a read at a pinned version names none.
#[test]
fn a_head_that_leaves_out_a_waiting_operation_names_it() {
    let mut v = Vault::new();
    let doc = a_page(&mut v, "act-1/page", "the plan");
    let r = read(&v, doc, None);
    let (v1, batch) = edit(&mut v, 20, doc, &r.version, vec![replace(&r, 8, 8, " holds")]);
    assert!(read(&v, doc, None).waiting.is_empty(), "nothing waits");
    let mut dangling = first_op(&batch);
    dangling.op.cause = Version::of([v1.heads[0], OpId::of(&[b"never carried here"])]);
    dangling.op.insert = "zebra ".into();
    dangling.at = core_rows::scope::Moment(55);
    let waiting = arrive(&mut v, doc, dangling);
    let head = read(&v, doc, None);
    assert_eq!((head.text.as_str(), head.waiting.clone()), ("the plan holds", vec![waiting]), "the older text, with the operation that waits named");
    assert!(read(&v, doc, Some(&v1)).waiting.is_empty(), "a pinned read names none");
}

/// HALF of the second reading of run 2: a pinned version's text never changes after its pin. An edit of the old door
/// that arrives later from a machine without operations moves the head, never a version read before it.
#[test]
fn a_late_edit_of_the_old_door_leaves_a_pinned_version_as_it_was() {
    let (mut a, mut b, doc) = two_machines("the heron stands");
    let r = read(&a, doc, None);
    let (v1, _) = edit(&mut a, 20, doc, &r.version, vec![replace(&r, 0, 3, "a")]);
    let pinned = read(&a, doc, Some(&v1));
    assert_eq!(pinned.text, "a heron stands");
    let change = DocumentChange { offset: 16, remove: 0, insert: " still".into(), source: Source::UserStated, written_from: vec![] };
    let late = edit_document(&b.view(), &page_kind(), &human(30), doc.entity, change).expect("the old door on a machine without operations");
    b.apply(&human(30), late.clone());
    a.apply(&human(40), op_rows_of(&late));
    assert_eq!(read(&a, doc, Some(&v1)), pinned, "the pinned version reads as it did: its text, places and all");
    assert_eq!(read(&a, doc, None).text, "a heron stands still", "the head takes the late edit");
    let before_the_late_edit = read(&b, doc, None);
    assert_eq!(before_the_late_edit.text, "the heron stands still", "the machine without operations reads its own edit");
}
