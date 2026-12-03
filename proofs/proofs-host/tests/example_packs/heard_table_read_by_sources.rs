//! A pack that hears ANOTHER PACK'S PLAIN TABLE READ BY THE READERS OF ITS SOURCES (`ReaderRule::ReadersOfSources`;
//! the packs' needs CHID-N4 and CRM-N1): `shelfwatch` hears the library's cards, each written from a page. A card is
//! told to the hearing pack only where its own act may read it by that rule (the card's place and every source of
//! it), as the entry's read of the card is judged. Install, call, tick.

use super::library::{self, PageArgs, card_key, verbs};
use super::memory_from_a_body::{card, elsewhere};
use super::shelf_watch::{self, HEARD, HEARD_CARD, KIND_SEEN};
use super::{home, vault_place};
use core_gate::types::{Receipt, ReceiptEnd};
use core_grant::fold::TakeBack;
use core_grant::{GrantId, Reach};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{HolderKind, powers};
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

/// A hearer that may read the card: its Grant reaches the card's place and its source's. The card is told at the
/// next tick, once, and the entry reads it through its own act's view.
#[test]
fn a_card_read_by_the_readers_of_its_sources_is_told_to_a_hearer_that_may_read_it() {
    let mut vault = vault();
    let page = card_of_a_page(&mut vault, home(), home());
    let receipts = vault.ticks(8);
    assert_eq!(own_acts(&receipts).len(), 1, "the entry that hears ran once for the card: {receipts:?}");
    assert_eq!(cards_seen(&mut vault), vec![card_key(page).key], "the card was told and read");
    assert!(own_acts(&vault.ticks(8)).is_empty(), "told once");
}

/// A hearer that may NOT read the card: the Owner narrows the pack's read to one world. A card at that world whose
/// source page sits at another world is not told (the hearer may read the card's place, not its source), and a
/// card at that world from a page there is.
#[test]
fn a_card_whose_source_the_hearer_may_not_read_is_not_told_to_it() {
    let mut vault = vault();
    let first = card_of_a_page(&mut vault, home(), home());
    let receipts = vault.ticks(8);
    let own_act = *own_acts(&receipts).first().expect("the pack's own act, which names the pack as its actor and its Grant");
    let (pack, grant) = (own_act.actor, GrantId(own_act.under[0]));
    let taken = vault.owner_answer(Name::new("grant.take_back"), &TakeBack { grant }, vault_place());
    vault.done_or_confirmed(taken, &Name::new("grant.take_back"));
    vault.give(pack, None, &[powers::WORK], Reach::Vault);
    vault.give(pack, None, &[powers::READ], Reach::At(home()));
    let hidden = card_of_a_page(&mut vault, elsewhere(), home());
    let second = card_of_a_page(&mut vault, home(), home());
    vault.ticks(8);
    let seen = cards_seen(&mut vault);
    assert!(!seen.contains(&card_key(hidden).key), "the card whose source the pack may not read is not told: {seen:?}");
    assert_eq!(seen, { let mut both = vec![card_key(first).key, card_key(second).key]; both.sort(); both }, "the cards whose sources it may read are told");
}
