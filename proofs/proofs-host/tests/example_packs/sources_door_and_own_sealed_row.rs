//! Two reads through the Gate's door to Memory that packs waited for (the Memory builder's fourth run), each from
//! a pack's seat, through the base host in a rooted vault: install, call.
//!
//! - the sources of a row, and the rows of the pack's own kinds that were written from a row
//!   (`MemoryCalls::sources_of`, `MemoryCalls::rows_written_from`), over the act's own view;
//! - a person opens their OWN sealed row: the writer of a row stamped at the sealed band is given it by a pack's
//!   body that runs for them, and another member is not.

use super::library::{CardArgs, PageArgs, card_key, kinds, verbs};
use super::memory_from_a_body::{card, vault};
use super::home;
use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_gate::types::CallAnswer;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::{RecordId, Source, record_key};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::RowKey;
use proofs_host::{decode, done};

/// A member's card is written from their page. The pack's body is told the card's sources by key, and, the other
/// way round, the rows of its own kinds written from the page. A member who is not shown the page is told neither
/// its key nor the card that came from it.
#[test]
fn a_packs_body_reads_the_sources_of_its_row_and_the_rows_written_from_a_source_through_the_door() {
    let mut vault = vault();
    let bob = vault.let_in("Bob", Some(home()));
    let page: Id = vault.done_by(Some(bob.key), verbs::ADD_PAGE, &PageArgs { text: "the member's own page".into() }, home());
    let _: () = vault.done_by(Some(bob.key), verbs::MAKE_CARD, &card(page, "from the page"), home());
    let sources: Option<(Vec<RowKey>, u64)> = vault.done_by(Some(bob.key), verbs::CARD_SOURCES_OF, &page, home());
    assert_eq!(sources, Some((vec![record_key(RecordId(page))], 0)), "the card's one source, by its key");
    let written: Vec<RowKey> = vault.done_by(Some(bob.key), verbs::CARDS_FROM, &page, home());
    assert_eq!(written, vec![card_key(page)], "the pack's own row that was written from the page");
    let never: Id = vault.done_by(Some(bob.key), verbs::ADD_PAGE, &PageArgs { text: "a page no card came from".into() }, home());
    let none: Vec<RowKey> = vault.done_by(Some(bob.key), verbs::CARDS_FROM, &never, home());
    assert!(none.is_empty(), "no row was written from the other page");
}

/// A member writes a page at the SEALED band with the core's own verb: it is sealed from everyone else. The pack's
/// body, running for its WRITER, is given the page (a card is made from it); running for a second member of the
/// same place it is not (the card is refused, as from a page that is not there). Not opened this way: a row
/// sealed by its lineage (a source redacted or erased), which the Owner alone opens.
#[test]
fn the_writer_of_a_sealed_row_is_given_it_by_a_packs_body_and_another_member_is_not() {
    let mut vault = vault();
    let bob = vault.let_in("Bob", Some(home()));
    let carol = vault.let_in("Carol", Some(home()));
    let sealed = PutRecordInput { kind: kinds::PAGE, text: "the member's sealed page".into(), fields: Default::default(), source: Source::UserStated, level: level::SEALED, written_from: Vec::new(), origin: b"sealed/own".to_vec() };
    let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(&sealed).expect("plain data"), ..ActInput::default() };
    let key: RowKey = decode(&done(vault.call(Some(bob.key.clone()), PUT_RECORD, frame, home()), &PUT_RECORD).0);
    let page = Id::from_stored(&key.key).expect("a record's key is its id");

    let others = vault.call_as(&carol.key, verbs::MAKE_CARD, &CardArgs { filed_under: Some(b"carol".to_vec()), ..card(page, "from a page sealed by another") }, home());
    assert!(matches!(others, CallAnswer::Refused { .. }), "a second member's act is not given the sealed page: {others:?}");
    // The writer's act is given the page: the card written from it lands.
    let _: () = vault.done_by(Some(bob.key), verbs::MAKE_CARD, &card(page, "from my own sealed page"), home());
    assert!(vault.stored_rows().into_iter().any(|(stored, _)| stored == card_key(page)), "the writer's card stands");
}
