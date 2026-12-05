//! Need G37, third reading: a read and an edit of a text document cost its LIVE text, not every character it ever
//! held. A place hidden by an edit of the old door that no operation names is dropped from the base, so a page
//! saved by a whole replace ten thousand times reads as one page. The measurement runs by a command:
//! `cargo test -p core-memory --test memory text_cost -- --ignored --nocapture`.

use super::body_moves::{Vault, human, page_kind};
use super::text_ops::{a_page, edit, read, replace};
use core_memory::text_ops::{Loaded, read_at};
use core_memory::*;
use core_rows::document::DocumentId;
use core_rows::store::{Batch, View};
use std::time::Instant;

/// `edits` edits of the old door put as rows, as a machine without operations carries them: edit `n` is
/// `make(n, live)` (offset, characters taken out, text put in) on a text of `live` characters. The live text after.
fn old_door_rows(v: &mut Vault, doc: DocumentId, edits: u64, make: impl Fn(u64, usize) -> (usize, usize, String)) -> String {
    let place = v.view().get(&entity_key(doc.entity)).expect("the page").place;
    let writer = human(10).writer;
    let mut live: Vec<char> = read(v, doc, None).text.chars().collect();
    let mut batch = Batch::new();
    for n in 1..=edits {
        let (offset, remove, insert) = make(n, live.len());
        let start = offset.min(live.len());
        live.splice(start..start.saturating_add(remove).min(live.len()), insert.chars());
        let edit = DocumentEdit { entity: doc.entity, offset, remove, insert, writer, source: Source::UserStated, follows: None };
        batch = batch.put(core_memory::stored::draft(document_key(doc.entity, n, writer.id), core_memory::shapes::KIND_DOCUMENT_EDIT, place, &edit));
    }
    v.apply(&human(11), batch);
    live.into_iter().collect()
}

/// A save of the page as the Gate writes it today: the whole text replaced by a new page of about 1,000 characters.
fn whole_save(n: u64, live: usize) -> (usize, usize, String) {
    (0, live, format!("save {n}: ").repeat(90))
}

/// Typing: a word put at the end, and every fourth edit five characters taken out of the middle.
fn typing(n: u64, live: usize) -> (usize, usize, String) {
    if n % 4 == 3 { (live / 2, 5, String::new()) } else { (live, 0, format!("w{n:05} ")) }
}

/// PROMISE: the base holds the live text and no place an edit of the old door hid that no operation names; the
/// text is the same as the splices give, so a document saved 2,000 times holds one page of places, not 2,000.
#[test]
fn a_page_saved_many_times_holds_its_live_places_only() {
    let mut v = Vault::new();
    let doc = a_page(&mut v, "act-1/page", "the first page");
    let live = old_door_rows(&mut v, doc, 2_000, whole_save);
    let loaded = Loaded::of(&v.view(), doc.entity);
    assert_eq!(loaded.base_places(), live.chars().count(), "one page of places, not every save's");
    assert_eq!(read(&v, doc, None).text, live, "the base reads as the splices give");
    // An operation anchored in the middle of the page keeps its place, and the saves that follow drop the rest.
    let r = read(&v, doc, None);
    let (v1, _) = edit(&mut v, 20, doc, &r.version, vec![replace(&r, 10, 10, "[note]")]);
    assert_eq!(read(&v, doc, Some(&v1)).text, format!("{}[note]{}", &live[..10], &live[10..]));
}

/// PROMISE: a read leaves out an operation that is hidden whole and that no run hangs on, and gives the same text and
/// places as the fold of every place a write uses; a run hung on a deleted operation still shows.
#[test]
fn a_read_skips_wholly_hidden_operations_and_reads_the_same() {
    let mut v = Vault::new();
    let doc = a_page(&mut v, "act-1/page", "the first page");
    for n in 0..30 {
        let r = read(&v, doc, None);
        edit(&mut v, 40 + n, doc, &r.version, vec![replace(&r, 0, r.text.chars().count(), &format!("save {n} of the page"))]);
    }
    let r = read(&v, doc, None);
    // An insert hung on the first character of the last save, then that save deleted under it.
    let (_, _) = edit(&mut v, 80, doc, &r.version, vec![replace(&r, 1, 1, "[kept]")]);
    let r = read(&v, doc, None);
    let (_, _) = edit(&mut v, 81, doc, &r.version, vec![replace(&r, 0, 1, ""), replace(&r, 7, r.text.chars().count(), "")]);
    let head = read(&v, doc, None);
    let whole = Loaded::of(&v.view(), doc.entity).folded_at(&v.view(), doc, &head.version).expect("the fold of every place");
    assert_eq!((head.text.as_str(), &head.places), (whole.text.as_str(), &whole.places), "the same text and places");
    assert_eq!(head.text, "[kept]");
    assert!(whole.order.len() > 30 * 10, "the write's fold keeps every place: {}", whole.order.len());
}

/// PROMISE: a write leaves out the wholly hidden operations, but never one its cursors name: a cursor on a character
/// of a save that a later save deleted whole still stands where it stood.
#[test]
fn a_cursor_on_a_wholly_deleted_operation_still_stands_in_a_write() {
    let mut v = Vault::new();
    let doc = a_page(&mut v, "act-1/page", "the first page");
    let r = read(&v, doc, None);
    edit(&mut v, 40, doc, &r.version, vec![replace(&r, 0, r.text.chars().count(), "old words")]);
    let old = read(&v, doc, None);
    let cursor = old.cursor(3);
    for n in 0..5 {
        let r = read(&v, doc, None);
        edit(&mut v, 50 + n, doc, &r.version, vec![replace(&r, 0, r.text.chars().count(), &format!("save {n}"))]);
    }
    let head = read(&v, doc, None);
    let change = core_rows::document::TextChange { from: cursor, to: cursor, insert: "[x]".into() };
    edit(&mut v, 90, doc, &head.version, vec![change]);
    // Each save hangs at the start, and a deeper run goes first: the old save's place stands after every later one.
    assert_eq!(read(&v, doc, None).text, "save 4[x]", "the cursor stands where its character stood, and the write is not refused");
}

/// A measurement, not a promise: a read of the head and one more edit of a document of many edits, by the old door
/// and by an operation, in milliseconds on this build.
#[test]
#[ignore = "a measurement of seconds: run with --ignored --nocapture"]
fn measure_a_document_of_many_edits() {
    for (name, edits, make) in [("typing", 10_000, typing as fn(u64, usize) -> (usize, usize, String)), ("whole saves", 1_000, whole_save), ("whole saves", 10_000, whole_save)] {
        let mut v = Vault::new();
        let doc = a_page(&mut v, "act-1/page", "the first page");
        let live = old_door_rows(&mut v, doc, edits, make);
        let started = Instant::now();
        let r = read_at(&v.view(), doc, None).expect("the head reads");
        let read_ms = started.elapsed().as_millis();
        assert_eq!(r.text, live);
        let started = Instant::now();
        let change = DocumentChange { offset: 3, remove: 2, insert: "xy".into(), source: Source::UserStated, written_from: vec![] };
        let batch = edit_document(&v.view(), &page_kind(), &human(30), doc.entity, change).expect("the old door's edit");
        let old_door_ms = started.elapsed().as_millis();
        v.apply(&human(30), batch);
        let r = read(&v, doc, None);
        let started = Instant::now();
        edit_text(&v.view(), &page_kind(), &human(31), doc, &r.version, vec![replace(&r, 5, 6, "z")], Source::UserStated, &[]).expect("an operation");
        let op_ms = started.elapsed().as_millis();
        println!("{name}: {edits} edits, {} live characters: read {read_ms} ms, old-door edit {old_door_ms} ms, operation {op_ms} ms", live.chars().count());
    }
    // The same page saved by operations: each save replaces the whole text at the head.
    let mut v = Vault::new();
    let doc = a_page(&mut v, "act-1/page", "the first page");
    let saves = 200;
    for n in 0..saves {
        let r = read(&v, doc, None);
        edit(&mut v, 40 + n, doc, &r.version, vec![replace(&r, 0, r.text.chars().count(), &whole_save(n, 0).2)]);
    }
    let started = Instant::now();
    let r = read_at(&v.view(), doc, None).expect("the head reads");
    let read_ms = started.elapsed().as_millis();
    let started = Instant::now();
    edit_text(&v.view(), &page_kind(), &human(300), doc, &r.version, vec![replace(&r, 5, 6, "z")], Source::UserStated, &[]).expect("an operation");
    println!("whole saves by operations: {saves} saves, {} live characters: read {read_ms} ms, operation {} ms", r.text.chars().count(), started.elapsed().as_millis());
}
