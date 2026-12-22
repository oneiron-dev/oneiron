//! A pack that hears ANOTHER PACK'S PLAIN TABLE READ BY THE READERS OF ITS SOURCES (`ReaderRule::ReadersOfSources`;
//! the packs' needs CHID-N4 and CRM-N1): `shelfwatch` hears the library's cards, each written from a page. A card is
//! told to the hearing pack only where its own act may read it by that rule (the card's place and every source of
//! it), as the entry's read of the card is judged. Install, call, tick.

use super::library::{self, CardArgs, PageArgs, card_key, verbs};
use super::memory_from_a_body::{card, elsewhere};
use super::shelf_watch::{self, HEARD, HEARD_CARD, KIND_SEEN};
use super::{home, vault_place};
use core_gate::types::{CallAnswer, Receipt, ReceiptEnd};
use core_grant::fold::TakeBack;
use core_grant::{GrantId, Reach};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{HolderKind, powers};
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::Place;
use proofs_host::{Build, Vault};

fn vault() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(library::declaration(), library::body()).with_pack(shelf_watch::declaration(), shelf_watch::body()));
    vault.install(&library::declaration());
    vault.install(&shelf_watch::declaration());
    vault
}

fn own_acts(receipts: &[Receipt]) -> Vec<&Receipt> {
    receipts.iter().filter(|receipt| receipt.verb == HEARD && receipt.end == ReceiptEnd::Applied && receipt.actor.kind == HolderKind::Pack).collect()
}

/// The keys of the rows the pack keeps for the cards it was told of and read.
fn cards_seen(vault: &mut Vault) -> Vec<Vec<u8>> {
    let rows = vault.stored_rows();
    vault.reopen();
    rows.into_iter().filter(|(key, row)| key.table == KIND_SEEN && row.read::<(Name, u64)>().is_some_and(|(kind, bytes)| kind == HEARD_CARD && bytes > 0)).map(|(key, _)| key.key).collect()
}

/// A page at `place` and a card at `at` written from it, both by the Owner.
fn card_of_a_page(vault: &mut Vault, place: Place, at: Place) -> Id {
    let page: Id = vault.owner(verbs::ADD_PAGE, &PageArgs { text: "a page".into() }, place);
    let () = vault.owner(verbs::MAKE_CARD, &card(page, "a card of the page"), at);
    page
}

/// The told marks the pack keeps (`gate.heard`), counted.
fn told_marks(vault: &mut Vault) -> usize {
    let marks = vault.stored_rows().into_iter().filter(|(key, _)| key.table.as_str() == "gate.heard").count();
    vault.reopen();
    marks
}
