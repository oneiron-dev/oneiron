//! Child 2 §8.6, phase 2: who wrote the text of a document, by proof (`text_ops::document_authorship_scanned`). One
//! writer under one label is named only where EVERY operation of the text read says so and proves itself; every other
//! text names no writer.

use super::fixture::{Vault, human, id, page, page_kind, whole};
use super::text_ops::{a_page, read, replace};
use core_memory::shapes::{DocumentEdit, KIND_DOCUMENT_EDIT};
use core_memory::text_ops::{KIND_DOCUMENT_OP, OpRow, document_authorship_scanned, op_key};
use core_memory::*;
use core_rows::document::{DocumentId, Version};
use core_rows::scope::Moment;
use core_rows::store::{Batch, View};

fn alder() -> Writer {
    human(0).writer
}

/// An agent of the vault, as its rows name it.
fn scribe(at: u64) -> WriteContext {
    let writer = Writer { id: id("scribe"), class: WriterClass::Agent };
    WriteContext { writer, at: Moment(at) }
}

fn authorship(v: &Vault, document: DocumentId) -> Option<(Writer, Source)> {
    document_authorship_scanned(&v.view(), document.entity, None)
}

/// One edit of the head as it stands: `[from, to)` replaced by `insert`, by `cx` under `source`.
fn edit_as(v: &mut Vault, cx: &WriteContext, source: Source, document: DocumentId, span: (usize, usize), insert: &str) -> Version {
    let r = read(v, document, None);
    let change = vec![replace(&r, span.0, span.1, insert)];
    let (version, batch) = edit_text(&v.view(), &page_kind(), cx, document, &r.version, change, source, &[]).expect("the edit");
    v.apply(cx, batch);
    version
}

fn a_persons_page(v: &mut Vault) -> DocumentId {
    let head = a_page(v, "act-1/page", "Mira rows on Sundays.");
    assert_eq!(authorship(v, head), Some((alder(), Source::UserStated)), "one writer, one label");
    head
}

#[test]
fn a_text_one_writer_made_under_one_label_names_that_writer_and_that_label() {
    let mut v = Vault::new();
    let head = a_persons_page(&mut v);
    // The same writer's later edits under the same label keep it, a delete among them.
    edit_as(&mut v, &human(20), Source::UserStated, head, (0, 4), "Miriam");
    edit_as(&mut v, &human(21), Source::UserStated, head, (6, 7), "");
    assert_eq!(read(&v, head, None).text, "Miriamrows on Sundays.");
    assert_eq!(authorship(&v, head), Some((alder(), Source::UserStated)));

    // An agent's own page is the agent's, under the agent's own label.
    let cx = scribe(30);
    let new = NewEntity { source: Source::Generated, ..page("act-2/page", Some("The heron was counted twice."), vec![]) };
    let (entity, batch) = put_entity_with_document(&v.view(), &|_| true, &page_kind(), &cx, new).unwrap();
    v.apply(&cx, batch);
    assert_eq!(authorship(&v, DocumentId::head(entity)), Some((cx.writer, Source::Generated)));
}

#[test]
fn a_text_of_no_operation_and_a_document_that_is_not_there_name_no_writer() {
    let mut v = Vault::new();
    let empty = a_page(&mut v, "act-1/page", "");
    assert_eq!(read(&v, empty, None).text, "");
    assert_eq!(authorship(&v, empty), None, "nothing was written, so nobody wrote it");
    assert_eq!(document_authorship_scanned(&v.view(), EntityId(id("no such page")), None), None);
}

#[test]
fn a_second_writer_anywhere_in_the_text_names_no_writer() {
    // An agent adds words to a person's page.
    let mut v = Vault::new();
    let head = a_persons_page(&mut v);
    edit_as(&mut v, &scribe(20), Source::Generated, head, (21, 21), " She never rests.");
    assert_eq!(authorship(&v, head), None, "two writers made this text");
    // The person takes the agent's words out again: the text reads as it did, and it is still of two writers' making.
    edit_as(&mut v, &human(30), Source::UserStated, head, (21, 38), "");
    assert_eq!(read(&v, head, None).text, "Mira rows on Sundays.");
    assert_eq!(authorship(&v, head), None, "what was taken out of a text is part of how it came to read so");

    // An agent only deletes: "never" goes, and the sentence says the opposite under the person's name.
    let mut v = Vault::new();
    let head = a_page(&mut v, "act-1/page", "Mira never rows on Sundays.");
    edit_as(&mut v, &scribe(20), Source::Generated, head, (5, 11), "");
    assert_eq!(read(&v, head, None).text, "Mira rows on Sundays.");
    assert_eq!(authorship(&v, head), None, "a delete is an operation of the text");

    // The other way round: a person edits what an agent wrote.
    let mut v = Vault::new();
    let cx = scribe(10);
    let new = NewEntity { source: Source::Generated, ..page("act-1/page", Some("Mira rows on Sundays."), vec![]) };
    let (entity, batch) = put_entity_with_document(&v.view(), &|_| true, &page_kind(), &cx, new).unwrap();
    v.apply(&cx, batch);
    let head = DocumentId::head(entity);
    assert_eq!(authorship(&v, head), Some((cx.writer, Source::Generated)));
    edit_as(&mut v, &human(20), Source::UserStated, head, (0, 4), "Miriam");
    assert_eq!(authorship(&v, head), None);
}

#[test]
fn one_writer_under_two_labels_names_no_writer() {
    let mut v = Vault::new();
    let head = a_persons_page(&mut v);
    // What the person pasted from a tool is not the person's own statement, and it is in the text now.
    edit_as(&mut v, &human(20), Source::ToolOutput, head, (21, 21), " Fetched: the tide is at six.");
    assert_eq!(authorship(&v, head), None, "one label for the whole text, or none");

    // A text that is a tool's output whole keeps that label: it names no person's statement.
    let mut v = Vault::new();
    let new = NewEntity { source: Source::ToolOutput, ..page("act-1/page", Some("The tide is at six."), vec![]) };
    let entity = v.open_page(10, new);
    assert_eq!(authorship(&v, DocumentId::head(entity)), Some((alder(), Source::ToolOutput)));
}

#[test]
fn a_fork_another_writer_worked_on_brings_that_writer_into_the_head_it_is_joined_to() {
    let mut v = Vault::new();
    let head = a_persons_page(&mut v);
    let at = read(&v, head, None).version;
    let (fork, opened) = fork_document(&v.view(), &page_kind(), &human(20), head, &at).expect("a fork");
    v.apply(&human(20), opened);
    assert_eq!(authorship(&v, head), Some((alder(), Source::UserStated)), "a fork beside the head is not the head's text");
    edit_as(&mut v, &scribe(21), Source::Generated, fork, (21, 21), " She never rests.");
    assert_eq!(authorship(&v, head), Some((alder(), Source::UserStated)), "nor is what an agent writes on the fork");
    let worked = read(&v, fork, None).version;
    let (_, joined) = import_document(&v.view(), &page_kind(), &human(30), head, fork, &worked).expect("the join");
    v.apply(&human(30), joined);
    assert!(read(&v, head, None).text.ends_with("She never rests."));
    assert_eq!(authorship(&v, head), None, "the person joined it, and the agent's words are in the head");
}

#[test]
fn an_operation_that_does_not_prove_itself_names_no_writer() {
    // A body whose hash is not its key's: here the class was raised to a person's in place.
    let mut v = Vault::new();
    let cx = scribe(10);
    let new = NewEntity { source: Source::Generated, ..page("act-1/page", Some("Mira rows on Sundays."), vec![]) };
    let (entity, batch) = put_entity_with_document(&v.view(), &|_| true, &page_kind(), &cx, new).unwrap();
    v.apply(&cx, batch);
    let head = DocumentId::head(entity);
    let edited = edit_as(&mut v, &cx, Source::Generated, head, (0, 4), "Miriam");
    assert_eq!(authorship(&v, head), Some((cx.writer, Source::Generated)), "the agent's page and the agent's edit of it");
    let key = op_key(entity, edited.heads[0]);
    let row = v.view().get(&key).expect("the operation's row");
    let mut forged: OpRow = row.read().expect("an operation");
    (forged.writer.class, forged.source) = (WriterClass::Human, Source::UserStated);
    v.apply(&cx, Batch::new().put(core_memory::stored::draft(key, KIND_DOCUMENT_OP, row.place, &forged)));
    assert_eq!(authorship(&v, head), None, "a row another hand rewrote is no operation, and says nothing of its writer");

    // A forged row that is in no version of the head (no version names it): the document still proves nobody.
    let mut v = Vault::new();
    let head = a_persons_page(&mut v);
    let edited = edit_as(&mut v, &human(15), Source::UserStated, head, (0, 4), "Miriam");
    assert_eq!(authorship(&v, head), Some((alder(), Source::UserStated)));
    let real = op_key(head.entity, edited.heads[0]);
    let stray = op_key(head.entity, core_rows::document::OpId(id("a stray operation")));
    let row = v.view().get(&real).expect("the operation's row");
    let body: OpRow = row.read().expect("an operation");
    v.apply(&human(20), Batch::new().put(core_memory::stored::draft(stray, KIND_DOCUMENT_OP, row.place, &body)));
    assert_eq!(read(&v, head, None).text, "Miriam rows on Sundays.", "the text reads without it");
    assert_eq!(authorship(&v, head), None, "one row of the document that does not prove itself, and none is answered");

    // An operation the Gate stamped for another than the writer its body names.
    let mut v = Vault::new();
    let head = a_persons_page(&mut v);
    let r = read(&v, head, None);
    let change = vec![replace(&r, 0, 4, "Miriam")];
    let (_, batch) = edit_text(&v.view(), &page_kind(), &human(20), head, &r.version, change, Source::UserStated, &[]).expect("the edit");
    v.apply(&scribe(20), batch);
    assert_eq!(read(&v, head, None).text, "Miriam rows on Sundays.");
    assert_eq!(authorship(&v, head), None, "the stamp is the Gate's word for who wrote a row");
}

#[test]
fn a_redacted_operation_proves_its_writer_no_more() {
    let mut v = Vault::new();
    let head = a_persons_page(&mut v);
    let with_word = edit_as(&mut v, &human(20), Source::UserStated, head, (4, 4), " zebra-quartz");
    assert_eq!(authorship(&v, head), Some((alder(), Source::UserStated)));
    super::text_ops::empty_the_operation(&mut v, head, &with_word);
    assert_eq!(read(&v, head, None).text, "Mira rows on Sundays.", "the emptied words are gone and the rest reads");
    assert_eq!(authorship(&v, head), None, "an emptied row can no longer prove its id, nor who wrote it");
}

/// An edit of the old door, put at its own key as that door wrote it.
fn old_edit(v: &mut Vault, stamped_by: &WriteContext, entity: EntityId, number: u64, edit: DocumentEdit) {
    let key = document_key(entity, number, edit.writer.id);
    v.apply(stamped_by, Batch::new().put(core_memory::stored::draft(key, KIND_DOCUMENT_EDIT, whole(), &edit)));
}

#[test]
fn the_old_doors_edits_are_read_by_the_same_rule() {
    let mut v = Vault::new();
    let entity = v.open_page(10, page("act-1/page", None, vec![]));
    let head = DocumentId::head(entity);
    let first = DocumentEdit { entity, offset: 0, remove: 0, insert: "Mira rows.".into(), writer: alder(), source: Source::UserStated, follows: None };
    old_edit(&mut v, &human(11), entity, 0, first.clone());
    assert_eq!(read(&v, head, None).text, "Mira rows.");
    assert_eq!(authorship(&v, head), Some((alder(), Source::UserStated)));
    let more = DocumentEdit { offset: 10, insert: " On Sundays.".into(), follows: Some(0), ..first.clone() };
    old_edit(&mut v, &human(12), entity, 1, more.clone());
    assert_eq!(authorship(&v, head), Some((alder(), Source::UserStated)), "the same writer and label again");

    // An agent's edit of the old door beside them.
    let theirs = DocumentEdit { offset: 0, insert: "Perhaps ".into(), writer: scribe(0).writer, source: Source::Generated, follows: None, ..first.clone() };
    let mut mixed = Vault::new();
    let same = mixed.open_page(10, page("act-1/page", None, vec![]));
    assert_eq!(same, entity);
    old_edit(&mut mixed, &human(11), entity, 0, first.clone());
    old_edit(&mut mixed, &scribe(12), entity, 0, theirs);
    assert!(read(&mixed, head, None).text.contains("Perhaps"));
    assert_eq!(authorship(&mixed, head), None, "two writers");

    // An edit whose body names another writer than its key, and one stamped for another than its writer.
    let mut forged = Vault::new();
    forged.open_page(10, page("act-1/page", None, vec![]));
    let key = document_key(entity, 0, id("scribe"));
    forged.apply(&scribe(11), Batch::new().put(core_memory::stored::draft(key, KIND_DOCUMENT_EDIT, whole(), &first)));
    assert_eq!(authorship(&forged, head), None, "the key names the writer of an old edit");
    let mut stamped = Vault::new();
    stamped.open_page(10, page("act-1/page", None, vec![]));
    old_edit(&mut stamped, &scribe(11), entity, 0, first.clone());
    assert_eq!(read(&stamped, head, None).text, "Mira rows.");
    assert_eq!(authorship(&stamped, head), None, "and the stamp is the Gate's word for it");

    // The CLASS of the writer is not Memory's to prove: it reads no People. An edit that names its own writer a
    // person is answered as it stands, and the Gate's door refuses it where the vault's People hold that writer as
    // an agent (`core_gate_read::memory_door`, and its test).
    let mut raised = Vault::new();
    raised.open_page(10, page("act-1/page", None, vec![]));
    let as_a_person = Writer { id: id("scribe"), class: WriterClass::Human };
    old_edit(&mut raised, &scribe(11), entity, 0, DocumentEdit { writer: as_a_person, ..first });
    assert_eq!(authorship(&raised, head), Some((as_a_person, Source::UserStated)));
}
