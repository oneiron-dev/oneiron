//! The history of one item of a source across runs, erases and undos: an undo brings back no word an erase took,
//! batches undone in order walk back one version at a time, and a source that returns to earlier words lands no
//! new document while the earlier one is still stored.

use crate::fixtures::{document, documents_of, folder, home, installed, run, stored_documents, zip_of};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use pack_source_import::forms::{BatchNamed, Counts, Undone};
use pack_source_import::verbs;
use proofs_host::Vault;

const MARCH: &[u8] = b"---\ntitle: Godwit ledger\n---\nThe sandpiper count was forty.\n";
const APRIL: &[u8] = b"---\ntitle: Godwit ledger\n---\nThe sandpiper count was forty-two.\n";
const MAY: &[u8] = b"---\ntitle: Godwit ledger\n---\nThe sandpiper count was fifty-one.\n";

fn ledger(words: &[u8]) -> Vec<u8> {
    zip_of(&[("ledgers/curlew.md", words)], &[])
}

fn undo(vault: &mut Vault, batch: Id) -> Undone {
    vault.owner(verbs::BATCH_UNDO, &BatchNamed { batch }, home())
}

/// The one document a batch's items name that a read is given, by its text.
fn standing(vault: &mut Vault, batch: Id) -> Vec<String> {
    documents_of(vault, batch).into_iter().map(|id| document(vault, id).text).collect()
}

/// An undo never restores words an erase took, and never opens the way for them: March lands, April supersedes
/// it, April is erased, April's batch is undone. The item keeps its erased version as its fence, so a run that
/// brings April's words again lands nothing.
#[test]
fn an_undo_after_an_erase_of_the_superseding_version_keeps_the_items_fence_and_the_erased_words_do_not_land_again() {
    let mut vault = installed();
    let source = folder(&mut vault, true);
    run(&mut vault, source, &ledger(MARCH), None);
    let april = run(&mut vault, source, &ledger(APRIL), None);
    assert_eq!(april.counts, Counts { seen: 1, superseded: 1, ..Counts::default() });
    let erased = documents_of(&mut vault, april.batch)[0];
    vault.erase(&RowKey::by_id(TABLE_ENTITY, erased), home());
    assert_eq!(undo(&mut vault, april.batch).archived, 0, "nothing of the erased version is left to archive");
    let again = run(&mut vault, source, &ledger(APRIL), None);
    assert_eq!(again.counts, Counts { seen: 1, known: 1, ..Counts::default() }, "the erased words do not land again from this source");
    let held = vault.tables_holding(b"forty-two");
    vault.reopen();
    assert!(held.is_empty(), "rows that hold a word of the erased version: {held:?}");
    assert_eq!(stored_documents(&mut vault), ["Godwit ledger"], "March's version is the one stored row, archived");
}

/// Undo walks the chain: March, April and May land one over the other; May's batch undone gives April back, then
/// April's batch undone gives March back. And an undo of a retraction gives the row back to the batch that landed
/// it, whose own undo then finds it.
#[test]
fn batches_undone_in_order_give_back_one_version_at_a_time_and_an_undone_retraction_gives_the_row_back_to_the_batch_that_landed_it() {
    let mut vault = installed();
    let source = folder(&mut vault, true);
    let march = run(&mut vault, source, &ledger(MARCH), None);
    let april = run(&mut vault, source, &ledger(APRIL), None);
    let may = run(&mut vault, source, &ledger(MAY), None);
    assert!(standing(&mut vault, may.batch)[0].contains("fifty-one"));
    undo(&mut vault, may.batch);
    assert!(standing(&mut vault, april.batch).iter().any(|text| text.contains("forty-two")), "May undone: April's version stands, as April's batch's");
    undo(&mut vault, april.batch);
    assert!(standing(&mut vault, march.batch).iter().any(|text| text.contains("was forty.")), "April undone: March's version stands, as March's batch's");
    assert_eq!(stored_documents(&mut vault).len(), 3, "three versions, none erased and none twice");

    // A retraction and its undo, then the undo of the first landing.
    let other = folder(&mut vault, true);
    let both = run(&mut vault, other, &zip_of(&[("a.md", b"The avocet page."), ("b.md", b"The bunting page.")], &[]), None);
    let fewer = run(&mut vault, other, &zip_of(&[("a.md", b"The avocet page.")], &[]), None);
    assert_eq!(fewer.counts, Counts { seen: 1, known: 1, retracted: 1, ..Counts::default() });
    undo(&mut vault, fewer.batch);
    assert_eq!(standing(&mut vault, both.batch).len(), 2, "the retraction undone: both pages stand, as the first batch's");
    assert_eq!(undo(&mut vault, both.batch).archived, 2, "the first batch's undo finds both of its rows");
    assert!(standing(&mut vault, both.batch).is_empty());
}

/// A source that goes March, April, March lands no third document while March's is still stored: it comes back
/// from the archive (the old ledger checked every still-stored revision's hash, not only the current one).
#[test]
fn a_source_that_returns_to_earlier_words_brings_the_stored_version_back_and_lands_no_third_document() {
    let mut vault = installed();
    let source = folder(&mut vault, true);
    let march = run(&mut vault, source, &ledger(MARCH), None);
    let first = documents_of(&mut vault, march.batch)[0];
    run(&mut vault, source, &ledger(APRIL), None);
    let back = run(&mut vault, source, &ledger(MARCH), None);
    assert_eq!(back.counts, Counts { seen: 1, superseded: 1, ..Counts::default() });
    assert_eq!(documents_of(&mut vault, back.batch), [first], "March's own row stands again");
    assert_eq!(stored_documents(&mut vault).len(), 2, "no third document");
    // And once more round: April again is April's stored row, not a fourth.
    let april_again = run(&mut vault, source, &ledger(APRIL), None);
    assert_eq!(stored_documents(&mut vault).len(), 2);
    // The undo of a return gives back the version it had put away.
    let returned = run(&mut vault, source, &ledger(MARCH), None);
    undo(&mut vault, returned.batch);
    assert!(standing(&mut vault, april_again.batch).iter().any(|text| text.contains("forty-two")), "the return undone: April's version stands again");
    assert_eq!(stored_documents(&mut vault).len(), 2);
}

/// Of two items one export gives under one id, the first stands (`LeftOutWhy::Twice` says so): a later one that
/// has no words does not push the earlier, readable one out.
#[test]
fn of_two_items_an_export_gives_under_one_id_the_first_stands_and_a_later_one_with_no_words_does_not_push_it_out() {
    use pack_source_import::forms::{Adapter, Format, LeftOutWhy};
    let export = r#"[{"conversation_id":"c-1","title":"A trip","create_time":1757840000.0,"mapping":{
        "root":{"id":"root","parent":null,"children":["u1"],"message":null},
        "u1":{"id":"u1","parent":"root","children":["a1"],"message":{"id":"u1","author":{"role":"user"},"create_time":1757840010.0,"content":{"content_type":"text","parts":["Is the coast a good day trip?"]},"recipient":"all"}},
        "a1":{"id":"a1","parent":"u1","children":[],"message":{"id":"a1","author":{"role":"assistant"},"create_time":1757840015.0,"content":{"content_type":"text","parts":["Yes, fifteen minutes by train."]},"recipient":"all"}}}},
      {"conversation_id":"c-1","title":"A trip","create_time":1757850000.0,"mapping":{"root":{"id":"root","parent":null,"children":[],"message":null}}}]"#;
    let mut vault = installed();
    let source = crate::fixtures::attach(&mut vault, Adapter::Shipped(Format::ChatgptExport), false);
    let ran = run(&mut vault, source, export.as_bytes(), None);
    assert_eq!(ran.counts, Counts { seen: 1, landed: 1, left_out: 1, ..Counts::default() }, "the first, readable one lands");
    assert_eq!(ran.left_out.iter().map(|left| left.why).collect::<Vec<_>>(), [LeftOutWhy::Twice]);
}

fn handbook(path: &str, text: &str) -> Vec<u8> {
    serde_json::json!({"corpus_id": "handbook", "project_id": "0123456789abcdef0123456789abcdef", "registry": {}, "pages": [{"page_id": "p-1", "path": path, "text": text}]}).to_string().into_bytes()
}

const TIDES: &str = "# Tides\n\nThe tide table hangs by the door.\n\n# Boats\n\nThe skiff is moored at the quay.\n";

/// What the source gave is its title too: a page that moves with the same text is a new version under its new
/// title, not called known; the same page again is known.
#[test]
fn a_page_that_moves_with_the_same_text_is_a_new_version_under_its_new_title_and_the_same_page_again_is_known() {
    use pack_source_import::forms::{Adapter, Format};
    let mut vault = installed();
    let source = crate::fixtures::attach(&mut vault, Adapter::Shipped(Format::DocsExport), true);
    assert_eq!(run(&mut vault, source, &handbook("guides/tides.md", TIDES), None).counts.landed, 1);
    let moved = run(&mut vault, source, &handbook("handbook/tides.md", TIDES), None);
    assert_eq!(moved.counts, Counts { seen: 1, superseded: 1, ..Counts::default() }, "the moved page is not called known");
    let now = documents_of(&mut vault, moved.batch)[0];
    assert_eq!(document(&mut vault, now).title, "handbook/tides.md");
    assert_eq!(run(&mut vault, source, &handbook("handbook/tides.md", TIDES), None).counts, Counts { seen: 1, known: 1, ..Counts::default() });
}

/// A segment's id is made from the item (the source and the source's own id of the page), not from the version:
/// a segment that did not change keeps its id when another part of its page changes.
#[test]
fn a_segment_that_did_not_change_keeps_its_id_when_another_part_of_its_page_changes() {
    use pack_source_import::forms::{Adapter, Format};
    let mut vault = installed();
    let source = crate::fixtures::attach(&mut vault, Adapter::Shipped(Format::DocsExport), true);
    let first = run(&mut vault, source, &handbook("guides/tides.md", TIDES), None);
    let old = documents_of(&mut vault, first.batch)[0];
    let before = document(&mut vault, old).segments;
    let second = run(&mut vault, source, &handbook("guides/tides.md", &TIDES.replace("moored at the quay", "hauled up on the slip")), None);
    assert_eq!(second.counts.superseded, 1);
    let new = documents_of(&mut vault, second.batch)[0];
    let after = document(&mut vault, new).segments;
    let tides = |segments: &[pack_source_import::forms::SegmentSeen]| segments.iter().find(|segment| segment.text.contains("tide table")).map(|segment| segment.id.clone()).expect("the segment about the tides");
    assert!(before.len() >= 2 && new != old, "two segments, two versions: {before:?}");
    assert_eq!(tides(&before), tides(&after), "the unchanged segment keeps its id across the versions");
}

/// A batch's items are the items that batch wrote, whatever a later batch did to them: after April superseded
/// March's version, March's batch still names its item, as superseded, and its counts still match.
#[test]
fn the_items_of_a_batch_are_still_named_after_a_later_batch_superseded_or_retracted_them() {
    use pack_source_import::forms::{ItemState, Read, ReadAnswer};
    let items = |vault: &mut Vault, batch: Id| match crate::fixtures::read(vault, Read::Items { batch }) {
        ReadAnswer::Items(items) => items.into_iter().map(|item| (item.state, item.document.is_some())).collect::<Vec<_>>(),
        other => panic!("items: {other:?}"),
    };
    let mut vault = installed();
    let source = folder(&mut vault, true);
    let march = run(&mut vault, source, &zip_of(&[("ledgers/curlew.md", MARCH), ("ledgers/dunlin.md", b"The dunlin count was nine.\n")], &[]), None);
    assert_eq!(march.counts.landed, 2);
    let april = run(&mut vault, source, &ledger(APRIL), None);
    assert_eq!(april.counts, Counts { seen: 1, superseded: 1, retracted: 1, ..Counts::default() });
    let mut of_march = items(&mut vault, march.batch);
    of_march.sort();
    assert_eq!(of_march, [(ItemState::Retracted, false), (ItemState::Superseded, false)], "March's batch still names its two items: one superseded, one retracted, neither given to a read");
    let mut of_april = items(&mut vault, april.batch);
    of_april.sort();
    assert_eq!(of_april, [(ItemState::Landed, true), (ItemState::Retracted, false)]);
}
