//! The row only named holders read (the first build run): Memory writes a held row's holders row at its birth (it
//! names its writer), keeps it through the holder's rewrite, judges the row by it on every read, takes it with the row,
//! and an erased person leaves every list; a held row enters no shared index.

use super::body_moves::{Vault, card_kind, id, page, page_kind, whole};
use core_memory::*;
use core_rows::memory::{Holder, Holders};
use core_rows::scope::{Moment, Window, level};
use core_rows::store::{KindDecl, ReaderRule, View};
use core_scope::reader::{Proved, reader_scope};
use core_scope::{ScopeValue, Sight};

fn person(name: &str, at: u64) -> WriteContext {
    WriteContext { writer: Writer { id: id(name), class: WriterClass::Human }, at: Moment(at) }
}
fn member(name: &str) -> ScopeValue {
    reader_scope(id(name), Moment(1000), Proved::Sights(&[Sight { place: whole(), window: Window::ALWAYS, floor: level::RESTRICTED }]))
}
fn owner() -> ScopeValue {
    reader_scope(id("owner"), Moment(1000), Proved::Owner { worlds: &[whole().world] })
}
fn held() -> KindDecl {
    page_kind().read_by(ReaderRule::Holders)
}
/// ann's held page, put by Memory's move through the whole view.
fn anns_page(v: &mut Vault, kind: &KindDecl) -> RowKey {
    let ann = person("ann", 10);
    let (eid, batch) = body_moves::put_entity_with_document(&v.view(), &|_| true, kind, &ann, page("diary", Some("a line about the harbour"), vec![])).expect("the page is put");
    v.apply(&ann, batch);
    entity_key(eid)
}
use core_rows::store::RowKey;

#[test]
fn a_held_rows_writer_is_its_first_holder_and_only_its_holders_read_it() {
    let mut v = Vault::new();
    let key = anns_page(&mut v, &held());
    assert_eq!(holders_of(&v.view(), &key), Some(Holders::of_writer(id("ann"))), "the list names its writer");
    let view = v.view();
    let eid = EntityId(core_base::fingerprint::Id::from_stored(&key.key).expect("an entity's key"));
    assert!(read_row(&view, &member("ann"), &key).is_some() && read_document(&view, &member("ann"), eid).is_some(), "ann reads her page and its words");
    let bo = member("bo");
    assert!(read_row(&view, &bo, &key).is_none() && read_row_by_one_reader(&view, &bo, &key).is_none(), "bo is given no row");
    assert!(read_document(&view, &bo, eid).is_none() && read_document_by_one_reader(&view, &bo, eid).is_none(), "bo is given no words");
    assert!(write_target(&view, &bo, &key, true).is_err() && erase_target(&view, &bo, &key).is_err(), "bo cannot write it nor erase it");
    assert!(read_row_by_one_reader(&view, &owner(), &key).is_some() && read_document_by_one_reader(&view, &owner(), eid).is_some(), "the Owner reads it (PERSONBAND-OWNER-READ)");
    assert!(write_target(&view, &owner(), &key, true).is_ok() && erase_target(&view, &owner(), &key).is_ok(), "the Owner writes and erases it");
    let hits = plain_search(&view, &member("ann"), &core_rows::memory::Query { words: Some("harbour".into()), ..Default::default() });
    assert!(hits.is_empty(), "a held row enters no shared index");
}

#[test]
fn the_owner_reads_every_held_row_and_no_other_member_does() {
    let mut v = Vault::new();
    let key = anns_page(&mut v, &held());
    assert!(read_row(&v.view(), &owner(), &key).is_some() && read_row(&v.view(), &member("bo"), &key).is_none());
}

#[test]
fn a_holders_rewrite_keeps_the_list_and_a_delete_takes_it_with_the_row() {
    let mut v = Vault::new();
    let kind = held();
    let key = anns_page(&mut v, &kind);
    let ann = person("ann", 20);
    let (_, again) = body_moves::put_entity_with_document(&v.view(), &|_| true, &kind, &ann, page("diary", None, vec![])).expect("ann rewrites her page");
    assert!(again.wants.iter().all(|want| !matches!(want, core_rows::store::Want::Put(d) if d.key == holders_key(&key))), "a rewrite writes no holders row");
    v.apply(&ann, again);
    assert_eq!(holders_of(&v.view(), &key), Some(Holders::of_writer(id("ann"))));
    let gone = delete(&v.view(), &person("ann", 30), &key, DeleteCause::Asked).expect("ann deletes her page");
    v.apply(&person("ann", 30), gone);
    assert!(v.view().get(&holders_key(&key)).is_none(), "the holders row goes with its row");
}

#[test]
fn an_erase_takes_the_holders_row_and_an_erased_person_leaves_every_list() {
    let mut v = Vault::new();
    let key = anns_page(&mut v, &held());
    let without = holders_without(&v.view(), id("ann"));
    v.apply(&person("owner", 40), without);
    assert_eq!(holders_of(&v.view(), &key).map(|h| h.named), Some(Vec::<Holder>::new()), "ann left the list");
    assert!(read_row(&v.view(), &member("ann"), &key).is_none() && read_row(&v.view(), &owner(), &key).is_some(), "a row no member holds is read by the Owner alone");
    let (_, erased) = erase_taken(&v.view(), &person("owner", 50), &key).expect("the Owner erases it");
    v.apply(&person("owner", 50), erased);
    assert!(v.view().get(&holders_key(&key)).is_none(), "the erase takes the holders row");
}

/// Every holders list on a row's way is judged: a record ann writes FROM her held page, and a claim ann states ABOUT
/// it, are of kinds that hold nothing, yet they carry its words, so only the page's holders and the Owner read them.
#[test]
fn a_row_written_from_a_held_row_and_a_claim_about_it_are_read_by_its_holders_and_the_owner_alone() {
    let mut v = Vault::new();
    let key = anns_page(&mut v, &held());
    let ann = person("ann", 60);
    let record_kind = kinds().into_iter().find(|k| k.name == core_memory::shapes::KIND_RECORD).expect("Memory's record kind");
    let summary = NewRecord { place: whole(), text: "a summary of the diary".into(), fields: Default::default(), source: Source::Inferred, level: 0, written_from: vec![key.clone()], origin: b"summary".to_vec() };
    let (rid, batch) = put_record(&v.view(), &record_kind, &ann, summary).expect("ann writes a summary of her page");
    v.apply(&ann, batch);
    let claim_kind = kinds().into_iter().find(|k| k.name == core_base::register::Name::new("memory.claim")).expect("Memory's claim kind");
    let eid = EntityId(core_base::fingerprint::Id::from_stored(&key.key).expect("an entity's key"));
    let about = NewClaim { subject: eid, predicate: core_base::register::Name::new("test.mentions"), value: "the harbour".into(), holds: Window::ALWAYS, place: whole(), source: Source::UserStated, stake: Stake::Ordinary, level: 0, written_from: vec![], origin: b"mention".to_vec() };
    let (cid, batch) = state_claim(&v.view(), &claim_kind, &person("ann", 70), about).expect("ann states a claim about her page");
    v.apply(&person("ann", 70), batch);
    let view = v.view();
    for row in [record_key(rid), claim_key(eid, cid)] {
        assert!(read_row(&view, &member("ann"), &row).is_some(), "ann reads {row:?}");
        assert!(read_row(&view, &member("bo"), &row).is_none(), "bo does not read {row:?}");
        assert!(read_row(&view, &owner(), &row).is_some(), "the Owner reads {row:?}");
        assert!(write_target(&view, &member("bo"), &row, true).is_err(), "bo cannot write {row:?}");
    }
    assert!(claims_about(&view, &member("bo"), eid).is_empty(), "bo is told no claim about ann's page");
}

/// A row of a plain table written from a held page (its kind read by the readers of its sources) is read by the
/// page's holders alone: the Gate's view asks `plain_row_shown_to`, which judges the holders on the row's way.
#[test]
fn a_plain_row_written_from_a_held_row_is_shown_to_its_holders_alone() {
    let mut v = Vault::new();
    let key = anns_page(&mut v, &held());
    let card = RowKey::new(card_kind().table, b"a card".to_vec());
    let draft = core_rows::store::Draft::of(card.clone(), card_kind().name, whole(), &"a card from the diary".to_string());
    let batch = body_moves::put_table_row(&v.view(), body_moves::SideRows(&v.view()), &|_: &RowKey| true, &card_kind(), &person("ann", 80), draft, &[key]).expect("ann's card");
    v.apply(&person("ann", 80), batch);
    let view = v.view();
    let row = view.get(&card).expect("the card stands");
    assert!(plain_row_shown_to(&view, &card_kind(), &card, &row, [&member("ann")]), "ann, the page's holder, is shown the card");
    assert!(!plain_row_shown_to(&view, &card_kind(), &card, &row, [&member("bo")]), "bo is not");
}

/// A row of a `Holders` kind whose holders row is not there (written before its kind's upgrade, or its list taken out
/// of the store directly, as here) is held by NO member: the one judge reads the kind in force (`View::kind_of`), and
/// the row is given to the Owner alone, never open to every reader its band admits.
#[test]
fn a_held_kinds_row_with_no_list_is_read_by_the_owner_alone() {
    let mut v = Vault::new();
    let mut kinds = core_base::register::RegisterBuilder::new("kind");
    kinds.declare(&core_base::register::Name::new("test"), held().name.clone(), held()).expect("one kind");
    v.handle.set_kinds(&kinds.close()).expect("the store takes the kinds in force");
    let key = anns_page(&mut v, &held());
    v.apply(&person("owner", 90), core_rows::store::Batch::new().delete(holders_key(&key)));
    let view = v.view();
    assert!(holders_of(&view, &key).is_none(), "the list is gone");
    for who in ["ann", "bo"] {
        assert!(read_row(&view, &member(who), &key).is_none() && read_row_by_one_reader(&view, &member(who), &key).is_none(), "{who} is given nothing of a held row no list names");
        assert!(write_target(&view, &member(who), &key, true).is_err(), "{who} cannot write it");
    }
    assert!(read_row_by_one_reader(&view, &owner(), &key).is_some(), "the Owner reads it");
}
