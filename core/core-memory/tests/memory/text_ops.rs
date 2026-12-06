//! Need G37: the text operations of a document. Three promises: two machines that took disconnected edits fold
//! alike once they hold each other's operations; a fork and an import land while the head moves, and the old door
//! writes the same head; an old version, a fork or a cursor never shows or brings back a word that is erased or
//! that the reader is not shown.

use super::body_moves::{Vault, everyone, human, id, page, page_kind};
use core_memory::shapes::TABLE_DOCUMENT;
use core_memory::text_ops::{KIND_DOCUMENT_OP, OpRow, op_key, read_at};
use core_memory::*;
use core_rows::document::{DocumentId, DocumentRead, TextChange, Version};
use core_rows::scope::{Place, Window, level};
use core_rows::store::{Batch, View, Want};
use core_scope::Sight;
use proptest::prelude::*;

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

#[test]
fn disconnected_non_overlapping_edits_on_two_machines_fold_alike() {
    let (mut a, mut b, doc) = two_machines("the heron stands at the pond");
    // A first operation on both, so both machines hold operations and the same version.
    let r = read(&a, doc, None);
    let (v1, first) = edit(&mut a, 20, doc, &r.version, vec![replace(&r, 0, 3, "a")]);
    b.apply(&human(20), op_rows_of(&first));
    assert_eq!(read(&b, doc, None), read(&a, doc, None), "the same operations read the same on both machines");

    // Apart: A edits the start, B the end, each at v1.
    let r = read(&a, doc, Some(&v1));
    let (_, on_a) = edit(&mut a, 30, doc, &v1, vec![replace(&r, 2, 7, "grey heron")]);
    let (_, on_b) = edit(&mut b, 31, doc, &v1, vec![replace(&r, r.text.len() - 4, r.text.len(), "lake")]);
    assert_eq!(read(&a, doc, None).text, "a grey heron stands at the pond");
    assert_eq!(read(&b, doc, None).text, "a heron stands at the lake");

    // They meet: each takes the other's rows, in its own order.
    a.apply(&human(40), op_rows_of(&on_b));
    b.apply(&human(40), op_rows_of(&on_a));
    let (on_a_read, on_b_read) = (read(&a, doc, None), read(&b, doc, None));
    assert_eq!(on_a_read, on_b_read, "one fold of one set of operations: the same text, version and places");
    assert_eq!(on_a_read.text, "a grey heron stands at the lake", "both edits stand");
    assert_eq!(on_a_read.version.heads.len(), 2, "the head joins both lines of edits");
    assert_eq!(document_text(&a.view(), doc.entity), on_a_read.text, "the old door reads the same head");
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 48, ..ProptestConfig::default() })]
    /// Any two disjoint spans replaced apart on two machines: once both hold both operations, they read the text both
    /// replacements make, and the same on both.
    #[test]
    fn two_disjoint_replacements_made_apart_read_as_both_made(text in "[a-z ]{4,24}", cut in prop::collection::btree_set(0usize..24, 4), left in "[A-Z]{0,4}", right in "[0-9]{0,4}") {
        let n = text.chars().count();
        let cuts: Vec<usize> = cut.into_iter().map(|c| c % (n + 1)).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
        prop_assume!(cuts.len() == 4);
        let (s1, e1, s2, e2) = (cuts[0], cuts[1], cuts[2], cuts[3]);
        let (mut a, mut b, doc) = two_machines(&text);
        let r = read(&a, doc, None);
        let (v1, first) = edit(&mut a, 20, doc, &r.version, vec![]);
        b.apply(&human(20), op_rows_of(&first));
        let r = read(&a, doc, Some(&v1));
        let (_, on_a) = edit(&mut a, 30, doc, &v1, vec![replace(&r, s1, e1, &left)]);
        let (_, on_b) = edit(&mut b, 31, doc, &v1, vec![replace(&r, s2, e2, &right)]);
        a.apply(&human(40), op_rows_of(&on_b));
        b.apply(&human(40), op_rows_of(&on_a));
        let chars: Vec<char> = text.chars().collect();
        let want: String = chars[..s1].iter().collect::<String>() + &left + &chars[e1..s2].iter().collect::<String>() + &right + &chars[e2..].iter().collect::<String>();
        prop_assert_eq!(read(&a, doc, None).text, want);
        prop_assert_eq!(read(&a, doc, None), read(&b, doc, None));
    }
}

#[test]
fn a_fork_and_an_import_land_while_the_head_moves() {
    let mut v = Vault::new();
    let head = a_page(&mut v, "act-1/page", "alpha beta");
    let r0 = read(&v, head, None);
    let (v1, _) = edit(&mut v, 20, head, &r0.version, vec![]);
    let (fork, batch) = fork_document(&v.view(), &page_kind(), &human(21), head, &v1).expect("the fork");
    v.apply(&human(21), batch);
    assert_eq!(read(&v, fork, None).text, "alpha beta", "the fork starts at its version");

    // The fork is edited while the head moves.
    let rf = read(&v, fork, None);
    edit(&mut v, 30, fork, &rf.version, vec![replace(&rf, 6, 10, "gamma")]);
    let rh = read(&v, head, None);
    edit(&mut v, 31, head, &rh.version, vec![replace(&rh, 0, 0, "zero ")]);
    assert_eq!(read(&v, fork, None).text, "alpha gamma", "the head's later edit is not in the fork");
    let fork_now = read(&v, fork, None);
    let joined_by_an_edit = edit_text(&v.view(), &page_kind(), &human(33), head, &fork_now.version, vec![replace(&fork_now, 0, 0, "x")], Source::UserStated, &[]);
    assert!(joined_by_an_edit.is_err(), "an edit of the head at the fork's version would join the fork without an import's check");
    assert_eq!(read(&v, head, None).text, "zero alpha beta", "the fork's edit is not in the head");

    // The old door edits the head too: one head, written as an operation beside the others.
    let edits_before = v.view().scan(&TABLE_DOCUMENT, &head.entity.0.to_stored()).len();
    let change = DocumentChange { offset: 15, remove: 0, insert: "!".into(), source: Source::UserStated, written_from: vec![] };
    let batch = edit_document(&v.view(), &page_kind(), &human(32), head.entity, change).expect("the old door's edit");
    assert!(batch.wants.iter().any(|w| matches!(w, Want::Put(d) if d.kind == KIND_DOCUMENT_OP)), "the splice is written as an operation");
    v.apply(&human(32), batch);
    assert_eq!(v.view().scan(&TABLE_DOCUMENT, &head.entity.0.to_stored()).len(), edits_before + 1);
    assert_eq!(read(&v, head, None).text, "zero alpha beta!");

    // An accept by merge: the head holds the fork's edit and every edit made on the head since the fork.
    let at = read(&v, fork, None).version;
    let (merged, batch) = import_document(&v.view(), &page_kind(), &human(40), head, fork, &at).expect("the import");
    v.apply(&human(40), batch);
    assert_eq!(read(&v, head, None).text, "zero alpha gamma!");
    assert_eq!(read(&v, head, None).version, merged);
    assert_eq!(document_text(&v.view(), head.entity), "zero alpha gamma!", "the old door reads the merged head");
    assert_eq!(read(&v, head, Some(&r0.version)).text, "alpha beta", "an old version still reads as it was");

    // An import is checked on its source: a version that is not of the fork, or another entity's line, is refused.
    let other = a_page(&mut v, "act-1/other", "other text");
    let ro = read(&v, other, None);
    let (other_v, _) = edit(&mut v, 50, other, &ro.version, vec![replace(&ro, 0, 0, "x")]);
    assert!(import_document(&v.view(), &page_kind(), &human(51), head, other, &other_v).is_err(), "another entity's line is no source");
    let head_now = read(&v, head, None).version;
    assert!(import_document(&v.view(), &page_kind(), &human(51), fork, fork, &head_now).is_err(), "a version the source line does not hold is no source");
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

#[test]
fn a_hidden_operation_withholds_every_version_and_a_forged_one_reads_as_none() {
    let mut v = Vault::new();
    let head = a_page(&mut v, "act-1/page", "the plan");
    let r = read(&v, head, None);
    let (before, _) = edit(&mut v, 20, head, &r.version, vec![]);
    // A word written from a record in a place this reader does not see.
    let elsewhere = Place::whole_world(id("another-world"));
    let new = NewRecord { place: elsewhere, text: "the secret source".into(), fields: Default::default(), source: Source::UserStated, level: 0, written_from: vec![], origin: b"act-2/record".to_vec() };
    let record_kind = kinds().into_iter().find(|k| k.name == core_memory::shapes::KIND_RECORD).expect("the record kind");
    let (rid, batch) = put_record(&v.view(), &record_kind, &human(25), new).expect("the record");
    v.apply(&human(25), batch);
    let rb = read(&v, head, Some(&before));
    let (hidden, batch) = edit_text(&v.view(), &page_kind(), &human(30), head, &before, vec![replace(&rb, 8, 8, " zebra-quartz")], Source::UserStated, &[record_key(rid)]).expect("the edit");
    v.apply(&human(30), batch);

    let narrow = everyone();
    let mut wide = everyone();
    wide.sights.push(Sight { place: elsewhere, window: Window::ALWAYS, floor: level::RESTRICTED });
    assert!(read_document_at(&v.view(), &wide, head, Some(&hidden)).is_some_and(|r| r.text.contains("zebra-quartz")), "a reader of both worlds is given it");
    for at in [None, Some(&before), Some(&hidden)] {
        assert_eq!(read_document_at(&v.view(), &narrow, head, at), None, "one hidden operation withholds every version from this reader");
    }

    // A row whose id is not its content's hash is no operation: a version naming it is missing.
    let key = op_key(head.entity, hidden.heads[0]);
    let row = v.view().get(&key).expect("the row");
    let mut forged: OpRow = row.read().expect("an operation");
    forged.op.insert = " other-words".into();
    v.apply(&human(40), Batch::new().put(core_memory::stored::draft(key, KIND_DOCUMENT_OP, row.place, &forged)));
    assert_eq!(read_at(&v.view(), head, Some(&hidden)), None);
    assert_eq!(read_at(&v.view(), head, Some(&before)).map(|r| r.text), Some("the plan".into()));
}

#[test]
fn an_erase_of_the_entity_takes_every_line_of_its_document_in_the_erase_commit() {
    let kinds = super::erased_with::register(kinds().into_iter().chain([page_kind()]).collect());
    let mut v = Vault::new();
    let head = a_page(&mut v, "act-1/page", "alpha beta");
    let r = read(&v, head, None);
    let (v1, _) = edit(&mut v, 20, head, &r.version, vec![replace(&r, 0, 0, "zebra-quartz ")]);
    let (fork, batch) = fork_document(&v.view(), &page_kind(), &human(21), head, &v1).expect("the fork");
    v.apply(&human(21), batch);
    let rf = read(&v, fork, None);
    edit(&mut v, 22, fork, &rf.version, vec![replace(&rf, 0, 0, "heron-onyx ")]);

    let (statement, batch) = erase_taken_with(&v.view(), &kinds, &human(50), &entity_key(head.entity)).expect("the erase");
    let ops: Vec<_> = v.view().scan(&TABLE_DOCUMENT, &head.entity.0.to_stored()).into_iter().map(|(k, _)| core_rows::store::RowKey::new(TABLE_DOCUMENT, k)).collect();
    assert_eq!(ops.iter().filter(|k| core_memory::text_ops::op_of_key(k).is_some()).count(), 3, "an edit of the head, the fork's opening and an edit of the fork");
    assert!(ops.iter().all(|k| statement.keys().contains(k)), "the erase reaches every row of every line");
    v.apply(&human(50), batch);
    assert_eq!(read_at(&v.view(), head, None), None);
    assert_eq!(read_at(&v.view(), fork, None), None);
    let holds = |word: &[u8]| v.view().raw_rows().any(|(_, row)| row.body.windows(word.len()).any(|w| w == word));
    assert!(!holds(b"zebra-quartz") && !holds(b"heron-onyx"), "no row keeps a word of the head or of the fork after the erase's commit");
}
