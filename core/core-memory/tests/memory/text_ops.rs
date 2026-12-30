//! Need G37: the text operations of a document. Three promises: two machines that took disconnected edits fold
//! alike once they hold each other's operations; a fork and an import land while the head moves, and the old door
//! writes the same head; an old version, a fork or a cursor never shows or brings back a word that is erased or
//! that the reader is not shown.

use super::body_moves::{Vault, everyone, human, id, page, page_kind};
use core_memory::shapes::TABLE_DOCUMENT;
use core_memory::text_ops::{KIND_DOCUMENT_OP, OpRow, op_key, read_at};
use core_memory::*;
use core_rows::document::{DocumentId, DocumentRead, TextChange, Version};
use core_rows::store::{Batch, View, Want};

/// A page whose document reads `text`, put through the old door (one edit of the old form).
pub(super) fn a_page(v: &mut Vault, origin: &str, text: &str) -> DocumentId {
    let (entity, batch) = put_entity_with_document(&v.view(), &|_| true, &page_kind(), &human(10), page(origin, Some(text), vec![])).expect("the page");
    v.apply(&human(10), batch);
    DocumentId::head(entity)
}

pub(super) fn read(v: &Vault, document: DocumentId, at: Option<&Version>) -> DocumentRead {
    read_at(&v.view(), document, at).expect("the document reads")
}

/// The change that replaces the characters `from..to` of a read with `insert`.
pub(super) fn replace(r: &DocumentRead, from: usize, to: usize, insert: &str) -> TextChange {
    TextChange { from: r.cursor(from), to: r.cursor(to), insert: insert.into() }
}

pub(super) fn edit(v: &mut Vault, at_moment: u64, document: DocumentId, at: &Version, changes: Vec<TextChange>) -> (Version, Batch) {
    let (version, batch) = edit_text(&v.view(), &page_kind(), &human(at_moment), document, at, changes, Source::UserStated, &[]).expect("the edit");
    v.apply(&human(at_moment), batch.clone());
    (version, batch)
}

/// The rows of `memory.document` a batch puts: what one machine carries to another for a document.
pub(super) fn op_rows_of(batch: &Batch) -> Batch {
    batch.wants.iter().fold(Batch::new(), |b, want| match want {
        Want::Put(d) if d.key.table == TABLE_DOCUMENT => b.put(d.clone()),
        _ => b,
    })
}

/// Two copies of one vault: the same page on both.
pub(super) fn two_machines(text: &str) -> (Vault, Vault, DocumentId) {
    let (mut a, mut b) = (Vault::new(), Vault::new());
    let doc = a_page(&mut a, "act-1/page", text);
    assert_eq!(a_page(&mut b, "act-1/page", text), doc);
    (a, b, doc)
}

/// An erase begun on an operation, its row then rewritten emptied (its words gone, its length kept), as an
/// erase that keeps the places of a document's later characters would leave it.
pub(super) fn empty_the_operation(v: &mut Vault, document: DocumentId, version: &Version) {
    let op = version.heads[0];
    let key = op_key(document.entity, op);
    let row = v.view().get(&key).expect("the operation's row");
    let mut body: OpRow = row.read().expect("an operation");
    body.op.emptied = body.op.insert.chars().count() as u32;
    body.op.insert.clear();
    let unmarked = core_memory::stored::draft(key.clone(), KIND_DOCUMENT_OP, row.place, &body);
    assert!(core_memory::text_ops::op_rows(&{ let mut w = Vault::new(); w.apply(&human(1), Batch::new().put(unmarked)); w.view() }, document.entity).is_empty(), "an emptied operation under no mark is no operation");
    let (_, begun) = erase_begin(&v.view(), &human(89), &key).expect("the erase begins");
    v.apply(&human(89), begun);
    let draft = core_memory::stored::draft(key, KIND_DOCUMENT_OP, row.place, &body);
    v.apply(&human(90), Batch::new().put(draft));
}

#[test]
fn siblings_at_one_anchor_read_deepest_then_highest_id_first_on_both_copies() {
    let (mut a, mut b, doc) = two_machines("甲乙");
    let base = read(&a, doc, None);
    let left = vec![replace(&base, 1, 1, "a")];
    let right = vec![replace(&base, 1, 1, "b")];
    let (x, here) = edit(&mut a, 20, doc, &base.version, left);
    let (y, there) = edit(&mut b, 21, doc, &base.version, right);
    let deeper = vec![replace(&read(&a, doc, None), 1, 1, "山")];
    let (_, later) = edit(&mut a, 22, doc, &x, deeper);
    a.apply(&human(21), op_rows_of(&there));
    b.apply(&human(20), op_rows_of(&here));
    b.apply(&human(22), op_rows_of(&later));
    let expected = if x.heads[0] > y.heads[0] { "甲山ab乙" } else { "甲山ba乙" };
    assert_eq!(read(&a, doc, None).text, expected);
    let text = read_document(&b.view(), &everyone(), doc.entity);
    assert_eq!(text.as_deref(), Some(expected));
}

#[test]
fn an_old_version_a_fork_or_a_cursor_never_shows_an_erased_word() {
    let mut v = Vault::new();
    let head = a_page(&mut v, "act-1/page", "meet at noon");
    let r = read(&v, head, None);
    let (with_word, _) = edit(&mut v, 20, head, &r.version, vec![replace(&r, 8, 8, "zebra-quartz ")]);
    let at_word = read(&v, head, Some(&with_word));
    let cursor_on_word = at_word.cursor(14);
    assert_eq!(at_word.text, "meet at zebra-quartz noon");
    let rl = read(&v, head, None);
    let (later, _) = edit(&mut v, 30, head, &rl.version, vec![replace(&rl, 0, 4, "see")]);

    empty_the_operation(&mut v, head, &with_word);
    for at in [None, Some(&with_word), Some(&later)] {
        let r = read(&v, head, at);
        assert!(!r.text.contains("zebra"), "no version shows the erased word: {:?}", r.text);
    }
    assert_eq!(read(&v, head, None).text, "see at noon", "the words around it stand where they stood");
    assert_eq!(read(&v, head, Some(&with_word)).offset(&cursor_on_word), None, "a cursor on an erased word has no place in a read");
    let (fork, batch) = fork_document(&v.view(), &page_kind(), &human(40), head, &with_word).expect("a fork at the old version");
    v.apply(&human(40), batch);
    assert!(!read(&v, fork, None).text.contains("zebra"), "a fork at the old version does not bring the word back");
    let rf = read(&v, fork, None);
    let refused = edit_text(&v.view(), &page_kind(), &human(41), fork, &rf.version, vec![TextChange { from: cursor_on_word, to: cursor_on_word, insert: "x".into() }], Source::UserStated, &[]);
    assert!(refused.is_ok_and(|(_, b)| { v.apply(&human(41), b); !read(&v, fork, None).text.contains("zebra") }), "an edit at the erased word's place writes beside it and shows nothing of it");

    // An operation whose row is gone (purged, or never carried here): every version that holds it is missing.
    let key = op_key(head.entity, with_word.heads[0]);
    v.handle.apply(core_rows::store::Change::from_batch(Batch::new().delete(key), &core_rows::store::Stamp { who: id("alder"), when: core_rows::scope::Moment(95), basis: id("act"), machine: id("machine") })).expect("the row goes");
    assert_eq!(read_at(&v.view(), head, Some(&with_word)), None, "an erased version answers missing, never in part");
    assert_eq!(read_at(&v.view(), head, None), None, "the head that holds it answers missing too");
    assert_eq!(read_document(&v.view(), &everyone(), head.entity), None, "the old door's read answers missing too, never an empty text");
    assert!(fork_document(&v.view(), &page_kind(), &human(96), head, &with_word).is_err(), "no fork at a missing version");
    assert_eq!(read_at(&v.view(), head, Some(&r.version)).map(|r| r.text), Some("meet at noon".into()), "a version before it still reads");
}

// A forged operation must not insert words a writer never wrote into a document.
#[test]
fn a_document_operation_whose_id_is_not_its_content_s_hash_reads_as_missing() {
    let mut v = Vault::new();
    let head = a_page(&mut v, "act-1/page", "the plan");
    let before = read(&v, head, None);
    let (version, _) = edit(&mut v, 20, head, &before.version, vec![replace(&before, 8, 8, " zebra-quartz")]);
    assert_eq!(read_at(&v.view(), head, Some(&version)).map(|r| r.text), Some("the plan zebra-quartz".into()), "the writer's operation reads");
    let key = op_key(head.entity, version.heads[0]);
    let row = v.view().get(&key).expect("the operation's row");
    let mut forged: OpRow = row.read().expect("an operation");
    forged.op.insert = " other-words".into();
    v.apply(&human(40), Batch::new().put(core_memory::stored::draft(key, KIND_DOCUMENT_OP, row.place, &forged)));
    assert_eq!(read_at(&v.view(), head, Some(&version)), None, "a forged operation is no operation");
    assert_eq!(read_at(&v.view(), head, Some(&before.version)).map(|r| r.text), Some("the plan".into()), "the version before it still reads");
}
