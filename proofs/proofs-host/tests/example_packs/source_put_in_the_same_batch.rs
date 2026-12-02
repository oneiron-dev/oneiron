//! A row of a plain table written in the act that puts its source, through the Gate (the fan-out's needs
//! ADEF-NEW-4, C-6, SKILL-N1, BCACHE-N6): `MemoryCalls::put_table_row_in_batch` at the door of the `library` pack,
//! and the commit check that holds the act's batch to what the move read.

use super::home;
use super::library::{self, BesideItsPage, CARD_BESIDE_ITS_PAGE, verbs};
use super::memory_from_a_body::vault;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::store::RowKey;
use proofs_host::{Vault, refused};

/// True when a row stands at `key`. Reading the stored rows closes the vault: it is opened again.
fn stored(vault: &mut Vault, key: &RowKey) -> bool {
    let stands = vault.stored_rows().iter().any(|(at, _)| at == key);
    vault.reopen();
    stands
}

/// The door: one act puts a page and a card written from it. The promise: the commit check takes the batch as the
/// move read it, and the erase of the page takes the card by its lineage alone (the card's key hangs on no page).
#[test]
fn a_card_put_in_the_act_that_puts_its_page_lands_and_goes_with_the_erase_of_the_page() {
    let mut vault = vault();
    let page: Id = vault.owner(verbs::ADD_PAGE_WITH_CARD, &("a page and its card", BesideItsPage::AsHanded), home());
    let card = RowKey::new(library::kinds::CARD, CARD_BESIDE_ITS_PAGE.to_vec());
    assert!(stored(&mut vault, &card) && stored(&mut vault, &record_key(RecordId(page))), "the page and its card landed in one act");
    vault.erase(&record_key(RecordId(page)), home());
    assert!(!stored(&mut vault, &card), "the card went with the erase of its page");
}

/// The door: the same act, answered otherwise than the move read it. The promise (piece 1 of the run c-memory-5,
/// "never a guess, never a looser one", now at the Gate): a card whose page the act does not put as the move read
/// it, or read at a moment the Gate does not stamp, does not land; the body's word decides no reading of a source.
#[test]
fn a_card_whose_page_is_not_answered_as_the_move_read_it_does_not_land() {
    let mut vault = vault();
    let card = RowKey::new(library::kinds::CARD, CARD_BESIDE_ITS_PAGE.to_vec());
    for answer in [BesideItsPage::WithoutThePage, BesideItsPage::WithAnotherPage, BesideItsPage::AtAnotherMoment] {
        let word = refused(vault.owner_answer(verbs::ADD_PAGE_WITH_CARD, &("a page", answer), home())).word;
        assert_eq!(word.as_str(), "memory.source_not_shown", "{answer:?}");
        assert!(!stored(&mut vault, &card), "{answer:?}: no card landed");
    }
}
