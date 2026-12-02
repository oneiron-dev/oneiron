//! A row of a plain table written in the batch that puts its source, and one written from a row of the pack's own
//! derived table (the fan-out's needs ADEF-NEW-4, CRIT-DERIVED-SOURCE, C-6, SKILL-N1, BCACHE-N6): the row lands with
//! its lineage in that one batch, is read by the readers of the source as the batch wrote it, and goes with an
//! erase of the source here and where the erase's mark arrives. What stays refused is the last test.

use super::body_moves::{Vault, card_kind, human, id, page, page_kind, record, whole, word};
use core_base::register::Name;
use core_memory::narrowed::ScopedMemory;
use core_memory::words as w;
use core_memory::*;
use core_rows::memory::MemoryCalls;
use core_rows::scope::{Moment, Window, level};
use core_rows::store::{Batch, Draft, KindDecl, ReaderRule, RowKey, Shape, View};
use core_scope::{ScopeValue, Sight};

fn reader(floor: u8) -> ScopeValue {
    ScopeValue { reader: id("reader"), at: Moment(1000), sights: vec![Sight { place: whole(), window: Window::ALWAYS, floor }] }
}
/// A second plain table of the pack `test`, read by the readers of its sources.
fn triage_kind() -> KindDecl {
    KindDecl::new(Name::new("test.triage"), Name::new("test.triage"), Shape::Table).read_by(ReaderRule::ReadersOfSources)
}
fn own(kind: &Name) -> bool {
    kind.is_under(&Name::new("test"))
}
fn restricted_page(origin: &str) -> NewEntity {
    NewEntity { level: level::RESTRICTED, ..page(origin, None, vec![]) }
}
fn card(name: &[u8]) -> RowKey {
    RowKey::new(card_kind().table, name.to_vec())
}
fn card_draft(key: &RowKey) -> Draft {
    Draft::of(key.clone(), card_kind().name, whole(), &"a card".to_string())
}
/// One act at moment 20: a restricted page and a card written from it, applied as ONE batch.
fn page_and_card() -> (Vault, RowKey, RowKey) {
    let mut v = Vault::new();
    let view = v.view();
    let stands = |key: &RowKey| view.get(key).is_some();
    let (page_id, batch) = put_entity_with_document(&view, &stands, &page_kind(), &human(20), restricted_page("act-1/page")).expect("the page");
    let (source, key) = (entity_key(page_id), card(b"card-of-the-page"));
    let beside = put_table_row_in_batch(&view, SideRows(&view), &stands, &|_| true, &own, &card_kind(), &human(20), card_draft(&key), &[source.clone()], &batch).expect("the card is put beside its page");
    v.apply(&human(20), batch.and(beside));
    (v, source, key)
}

/// The promise of the five needs: the row lands with its lineage in the batch that puts its source, and its readers
/// are those of the source as that batch wrote it (its place, its stamp's moment, its band), no one below it.
#[test]
fn a_card_lands_in_the_batch_that_puts_its_page_and_is_read_by_the_readers_of_the_page_as_written() {
    let (v, source, key) = page_and_card();
    let view = v.view();
    let page_row = view.get(&source).expect("the page stands");
    let lineage = lineage_of(&view, &key).expect("the card's lineage landed with it");
    assert_eq!(lineage.written_from.iter().collect::<Vec<_>>(), [&source]);
    assert_eq!(lineage.sources.get(&source), Some(&SourceMark::Seen { place: page_row.place, written: page_row.stamp.when, level: level::RESTRICTED }), "the reading is the page as it stands");
    let card_row = view.get(&key).expect("the card stands");
    let reads = |floor: u8| plain_row_shown_to(&view, &card_kind(), &key, &card_row, [&reader(floor)]);
    assert!(reads(level::RESTRICTED), "who reads the page reads the card");
    assert!(!reads(level::UNSTAMPED), "and no one below the page's band");
}

/// The promise "an erase leaves nothing": the erase of the page takes the card with no body of the pack run, on
/// the machine that takes the erase and on one where the erase's mark arrives.
#[test]
fn an_erase_of_the_page_takes_the_card_here_and_where_the_mark_of_the_erase_arrives() {
    let (mut here, source, key) = page_and_card();
    let (mut peer, _, _) = page_and_card();
    let (statement, taken) = erase_taken(&here.view(), &human(30), &source).expect("the erase is taken");
    assert!(statement.keys().contains(&key), "the card is in the erase's reach by its lineage");
    here.apply(&human(30), taken);
    assert!(here.view().get(&key).is_none() && here.view().get(&source).is_none(), "neither outlives the erase here");
    let mark = here.view().get(&mark_key_of(&source)).expect("the erase mark stands");
    let arrived = erase_arrived(&peer.view(), &mark_key_of(&source), &mark, MarkLanding::InBatch).expect("the erase arrives");
    peer.apply(&human(31), arrived.batch);
    assert!(peer.view().get(&key).is_none() && peer.view().get(&source).is_none(), "nor on the machine the mark arrived at");
}

/// The promise of CRIT-DERIVED-SOURCE: the source may be a row of the pack's own derived table, put by the same
/// batch or standing, and an erase of that row OR of the row it was made from takes the row written from it.
#[test]
fn a_row_written_from_a_row_of_the_packs_own_derived_table_goes_with_an_erase_at_either_step() {
    for (in_one_batch, erase_the_evidence) in [(true, false), (true, true), (false, false), (false, true)] {
        let mut v = Vault::new();
        let evidence = record(&mut v, 10, "the evidence", "act-1/1");
        let (finding, triage) = (card(b"finding"), RowKey::new(triage_kind().table, b"triage".to_vec()));
        let draft = Draft::of(triage.clone(), triage_kind().name, whole(), &"a triage".to_string());
        let view = v.view();
        let stands = |key: &RowKey| view.get(key).is_some();
        let found = put_table_row(&view, SideRows(&view), &stands, &card_kind(), &human(20), card_draft(&finding), &[evidence.clone()]).expect("the finding");
        if in_one_batch {
            let triaged = put_table_row_in_batch(&view, SideRows(&view), &stands, &|_| true, &own, &triage_kind(), &human(20), draft, &[finding.clone()], &found).expect("the triage row, in the finding's batch");
            v.apply(&human(20), found.and(triaged));
        } else {
            v.apply(&human(20), found);
            let view = v.view();
            let stands = |key: &RowKey| view.get(key).is_some();
            assert_eq!(word(put_table_row(&view, SideRows(&view), &stands, &triage_kind(), &human(21), draft.clone(), &[finding.clone()])), w::SOURCE_NOT_MEMORY, "the move that names no pack takes no plain row, as before");
            let triaged = put_table_row_in_batch(&view, SideRows(&view), &stands, &|_| true, &own, &triage_kind(), &human(21), draft, &[finding.clone()], &Batch::new()).expect("the triage row, from a finding that stands");
            v.apply(&human(21), triaged);
        }
        let view = v.view();
        let (lineage, finding_row) = (lineage_of(&view, &triage).expect("the triage row's lineage"), view.get(&finding).expect("the finding stands"));
        assert_eq!(lineage.sources.get(&finding), Some(&SourceMark::Seen { place: finding_row.place, written: finding_row.stamp.when, level: level::UNSTAMPED }), "the finding at the band of a plain row");
        assert_eq!(lineage.sources.get(&evidence), lineage_of(&view, &finding).expect("the finding's lineage").sources.get(&evidence), "and the evidence as the finding read it");
        let asked = if erase_the_evidence { &evidence } else { &finding };
        let (_, taken) = erase_taken(&view, &human(30), asked).expect("the erase is taken");
        v.apply(&human(30), taken);
        assert!(v.view().get(&triage).is_none(), "the triage row went with the erase (one batch: {in_one_batch}, of the evidence: {erase_the_evidence})");
    }
}

/// The contract's item through the door of one pack: the same put, by the door's own reader; a door that was
/// handed no side rows makes no such move.
#[test]
fn the_door_of_one_pack_puts_a_card_beside_the_page_its_body_put_in_this_act() {
    let v = Vault::new();
    let view = v.view();
    let door = ScopedMemory::for_reader_with_side_rows(ReaderScope::sealed(reader(level::RESTRICTED)), SideRows(&view), Name::new("test"));
    let (page_id, batch) = door.put_entity(&view, &page_kind(), &human(20), restricted_page("act-1/page")).expect("the page");
    let key = card(b"card-of-the-page");
    let beside = door.put_table_row_in_batch(&view, &card_kind(), &human(20), card_draft(&key), &[entity_key(page_id)], &batch).expect("the card beside its page");
    assert_eq!(beside.wants.len(), 2, "the card and its lineage row");
    let bare = ScopedMemory::for_reader(ReaderScope::sealed(reader(level::RESTRICTED)));
    assert_eq!(word(bare.put_table_row_in_batch(&view, &card_kind(), &human(20), card_draft(&key), &[entity_key(page_id)], &batch)), w::SIDE_ROWS_NOT_HANDED);
}

/// The doors that stay shut: a source the batch does not put and the vault does not hold; a row of another pack's
/// table, standing or put by the batch; a row the reader is not shown; a source the same batch deletes; a ring.
#[test]
fn a_source_that_is_nowhere_another_packs_deleted_by_the_batch_or_in_a_ring_stays_refused() {
    let mut v = Vault::new();
    let evidence = record(&mut v, 10, "the evidence", "act-1/1");
    let theirs = |name: &[u8]| RowKey::new(Name::new("other.note"), name.to_vec());
    let their_draft = |key: &RowKey| Draft::of(key.clone(), Name::new("other.note"), whole(), &"theirs".to_string());
    v.apply(&human(11), Batch::new().put(their_draft(&theirs(b"standing"))).put(card_draft(&card(b"standing"))));
    let view = v.view();
    let stands = |key: &RowKey| view.get(key).is_some();
    let put = |key: &RowKey, from: &[RowKey], batch: &Batch, shown: &dyn Fn(&RowKey) -> bool| put_table_row_in_batch(&view, SideRows(&view), shown, &|_| true, &own, &card_kind(), &human(20), card_draft(key), from, batch);
    let (a, b) = (card(b"a"), card(b"b"));

    let never_put = entity_key(entity_id(&page_kind().name, b"never put"));
    assert_eq!(word(put(&a, &[never_put], &Batch::new(), &stands)), w::SOURCE_NOT_SHOWN, "a row of Memory's that is nowhere");
    assert_eq!(word(put(&a, std::slice::from_ref(&b), &Batch::new(), &stands)), w::SOURCE_NOT_SHOWN, "a row of the pack's own table that is nowhere");

    assert_eq!(word(put(&a, &[theirs(b"standing")], &Batch::new(), &stands)), w::SOURCE_NOT_MEMORY, "another pack's row that stands");
    assert_eq!(word(put(&a, &[theirs(b"standing")], &Batch::new(), &|_| false)), w::SOURCE_NOT_SHOWN, "and one the act may not read");
    assert_eq!(word(put(&a, &[theirs(b"new")], &Batch::new().put(their_draft(&theirs(b"new"))), &stands)), w::SOURCE_NOT_SHOWN, "another pack's row the batch says it puts");
    assert_eq!(word(put(&a, std::slice::from_ref(&evidence), &Batch::new().put(card_draft(&b)), &|_| false)), w::SOURCE_NOT_SHOWN, "a row that stands and is not shown, beside a batch that puts another");

    let standing = card(b"standing");
    assert_eq!(word(put(&a, std::slice::from_ref(&standing), &Batch::new().put(card_draft(&standing)), &|_| false)), w::SOURCE_NOT_SHOWN, "a put over a row that stands and is not shown");
    let (with_a_card, _, carded) = page_and_card();
    let (held, side_row) = (with_a_card.view(), lineage_key(&carded));
    let from_a_side_row = put_table_row_in_batch(&held, SideRows(&held), &|_| true, &|_| true, &|_| true, &card_kind(), &human(40), card_draft(&a), std::slice::from_ref(&side_row), &Batch::new());
    assert_eq!(word(from_a_side_row), w::SOURCE_NOT_MEMORY, "a side row of Memory's that stands is no source, whoever says the kind is its own");

    let deleting = delete(&view, &human(20), &evidence, DeleteCause::Asked).expect("the delete of the evidence");
    assert_eq!(word(put(&a, std::slice::from_ref(&evidence), &deleting, &stands)), w::SOURCE_NOT_SHOWN, "a source the batch deletes");
    assert_eq!(word(put(&a, std::slice::from_ref(&b), &Batch::new().put(card_draft(&b)).delete(b.clone()), &stands)), w::SOURCE_NOT_SHOWN, "a source the batch puts and deletes");

    let first = put(&a, std::slice::from_ref(&b), &Batch::new().put(card_draft(&b)), &stands).expect("a card from a card the batch puts");
    assert_eq!(word(put(&b, std::slice::from_ref(&a), &first, &stands)), w::SOURCE_NOT_SHOWN, "two rows of one batch naming each other");
    assert_eq!(word(put(&a, std::slice::from_ref(&a), &Batch::new().put(card_draft(&a)), &stands)), w::SOURCE_NOT_SHOWN, "a row naming its own put");
}

/// The door for the Gate's commit check: a body that hands Memory one draft of the source and answers with another
/// (the page at a higher band than the card's lineage read), or that named another moment than the act's, lands
/// no looser reading; the batch as Memory's moves made it passes.
#[test]
fn a_batch_whose_lineage_reads_a_source_otherwise_than_the_batch_writes_it_is_refused_at_the_commit() {
    let v = Vault::new();
    let view = v.view();
    let stands = |key: &RowKey| view.get(key).is_some();
    let page_at = |band: u8| put_entity_with_document(&view, &stands, &page_kind(), &human(20), NewEntity { level: band, ..page("act-1/page", None, vec![]) }).expect("the page");
    let (page_id, handed) = page_at(level::PUBLIC);
    let key = card(b"card-of-the-page");
    let beside = put_table_row_in_batch(&view, SideRows(&view), &stands, &|_| true, &own, &card_kind(), &human(20), card_draft(&key), &[entity_key(page_id)], &handed).expect("the card");
    assert!(sources_read_as_the_batch_writes(&view, &handed.clone().and(beside.clone()), Moment(20)).is_ok(), "the batch as the moves made it");
    assert_eq!(word(sources_read_as_the_batch_writes(&view, &page_at(level::RESTRICTED).1.and(beside.clone()), Moment(20))), w::SOURCE_NOT_SHOWN, "the page answered at a higher band than the card read");
    assert_eq!(word(sources_read_as_the_batch_writes(&view, &handed.and(beside), Moment(21))), w::SOURCE_NOT_SHOWN, "a moment the Gate does not stamp");
}
