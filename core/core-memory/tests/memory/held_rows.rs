//! The row only named holders read (the first build run): Memory writes a held row's holders row at its birth (its
//! writer alone), keeps it through the holder's rewrite, judges the row by it on every read, takes it with the row,
//! and an erased person leaves every list; a held row enters no shared index.

use super::body_moves::{Vault, id, page, page_kind, whole};
use core_memory::*;
use core_rows::memory::{Holder, Holders};
use core_rows::scope::{Moment, Window, level};
use core_rows::store::{KindDecl, OwnerReads, ReaderRule, View};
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
fn held(owner: OwnerReads) -> KindDecl {
    page_kind().read_by(ReaderRule::Holders { owner })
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
    let key = anns_page(&mut v, &held(OwnerReads::No));
    assert_eq!(holders_of(&v.view(), &key), Some(Holders::of_writer(id("ann"), OwnerReads::No)), "the writer alone, and the kind's word on the Owner");
    let view = v.view();
    let eid = EntityId(core_base::fingerprint::Id::from_stored(&key.key).expect("an entity's key"));
    assert!(read_row(&view, &member("ann"), &key).is_some() && read_document(&view, &member("ann"), eid).is_some(), "ann reads her page and its words");
    for (who, scope) in [("bo", member("bo")), ("the Owner", owner())] {
        assert!(read_row(&view, &scope, &key).is_none() && read_row_by_one_reader(&view, &scope, &key).is_none(), "{who} is given no row");
        assert!(read_document(&view, &scope, eid).is_none() && read_document_by_one_reader(&view, &scope, eid).is_none(), "{who} is given no words");
        assert!(write_target(&view, &scope, &key, true).is_err(), "{who} cannot write it");
    }
    assert!(erase_target(&view, &owner(), &key).is_ok() && erase_target(&view, &member("bo"), &key).is_err(), "the erase is the Owner's, not bo's");
    let hits = plain_search(&view, &member("ann"), &core_rows::memory::Query { words: Some("harbour".into()), ..Default::default() });
    assert!(hits.is_empty(), "a held row enters no shared index");
}

#[test]
fn a_kind_that_says_the_owner_reads_gives_him_the_row() {
    let mut v = Vault::new();
    let key = anns_page(&mut v, &held(OwnerReads::Yes));
    assert!(read_row(&v.view(), &owner(), &key).is_some() && read_row(&v.view(), &member("bo"), &key).is_none());
}

#[test]
fn a_holders_rewrite_keeps_the_list_and_a_delete_takes_it_with_the_row() {
    let mut v = Vault::new();
    let kind = held(OwnerReads::No);
    let key = anns_page(&mut v, &kind);
    let ann = person("ann", 20);
    let (_, again) = body_moves::put_entity_with_document(&v.view(), &|_| true, &kind, &ann, page("diary", None, vec![])).expect("ann rewrites her page");
    assert!(again.wants.iter().all(|want| !matches!(want, core_rows::store::Want::Put(d) if d.key == holders_key(&key))), "a rewrite writes no holders row");
    v.apply(&ann, again);
    assert_eq!(holders_of(&v.view(), &key), Some(Holders::of_writer(id("ann"), OwnerReads::No)));
    let gone = delete(&v.view(), &person("ann", 30), &key, DeleteCause::Asked).expect("ann deletes her page");
    v.apply(&person("ann", 30), gone);
    assert!(v.view().get(&holders_key(&key)).is_none(), "the holders row goes with its row");
}

#[test]
fn an_erase_takes_the_holders_row_and_an_erased_person_leaves_every_list() {
    let mut v = Vault::new();
    let key = anns_page(&mut v, &held(OwnerReads::No));
    let without = holders_without(&v.view(), id("ann"));
    v.apply(&person("owner", 40), without);
    assert_eq!(holders_of(&v.view(), &key).map(|h| h.named), Some(Vec::<Holder>::new()), "ann left the list");
    assert!(read_row(&v.view(), &member("ann"), &key).is_none() && read_row(&v.view(), &owner(), &key).is_none(), "nobody reads a row nobody holds, when its kind says `owner: No`");
    let (_, erased) = erase_taken(&v.view(), &person("owner", 50), &key).expect("the Owner erases it");
    v.apply(&person("owner", 50), erased);
    assert!(v.view().get(&holders_key(&key)).is_none(), "the erase takes the holders row");
}
