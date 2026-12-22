//! Memory written from a pack's body, through the Gate: the doors of the `library` example pack.

use super::library::{self, BareArgs, Card, CardArgs, FactArgs, PageArgs, TopicArgs, card_key, verbs};
use super::home;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Place;
use core_pack_api::base::register::Name;
use core_gate::core_body::part_a::memory::{EraseReport, READ_ERASE};
use core_pack_api::rows::memory::{RecordId, TABLE_CLAIM, TABLE_ENTITY, record_key};
use core_pack_api::rows::store::{BlobHash, RowKey};
use proofs_host::{Build, Vault, refused};

/// A rooted vault with the library pack installed with the core's verb and one tick.
pub fn vault() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(library::declaration(), library::body()));
    vault.install(&library::declaration());
    vault
}

pub fn page(vault: &mut Vault, text: &str) -> Id {
    vault.owner(verbs::ADD_PAGE, &PageArgs { text: text.to_string() }, home())
}

pub fn card(page: Id, note: &str) -> CardArgs {
    CardArgs { page, note: note.to_string(), made_up_view: false, scan: Vec::new(), filed_under: None }
}

/// A world the member of these tests does not reach.
pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(Purpose::new("proofs.example_packs"), &[b"elsewhere"]))
}

fn topic(name: &str, text: &str, page: Id, made_up_view: bool) -> TopicArgs {
    TopicArgs { name: name.into(), text: text.into(), page, made_up_view }
}

#[test]
fn a_bare_draft_at_an_erased_rows_key_and_one_under_it_are_refused() {
    let mut vault = vault();
    let page = page(&mut vault, "a page that is erased");
    let () = vault.owner(verbs::MAKE_CARD, &card(page, "its card"), home());
    vault.erase(&card_key(page), home());
    let at_the_key = refused(vault.owner_answer(verbs::BARE_CARD, &BareArgs { key: card_key(page).key, note: "again".into() }, home()));
    // The erase's word (the run c-memory-6b's ruling, at the Gate's commit check since `closed_by_a_mark`): before, `memory.not_shown`.
    assert_eq!(at_the_key.word.as_str(), "memory.row_erased", "a bare draft at the key of an erased row");
    let under_it = refused(vault.owner_answer(verbs::BARE_CARD, &BareArgs { key: [card_key(page).key, b"/2".to_vec()].concat(), note: "under".into() }, home()));
    assert_eq!(under_it.word.as_str(), "memory.row_erased", "a bare draft under the key of an erased row");
    // The second reading's door: a bare draft of a NEW card names no source, and a card is read by the readers of
    // its sources. Before the mend it landed with no lineage row and was shown to every reader of its place.
    let other = self::page(&mut vault, "another page");
    let no_source = refused(vault.owner_answer(verbs::BARE_CARD, &BareArgs { key: card_key(other).key, note: "a card by hand".into() }, home()));
    assert_eq!(no_source.word.as_str(), "memory.no_source_named", "a bare draft of a new row of a kind read by its sources: {}", no_source.why);
    let () = vault.owner(verbs::MAKE_CARD, &card(other, "the same card through Memory's move"), home());
}
