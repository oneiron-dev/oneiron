//! A pack that hears ANOTHER PACK'S PLAIN TABLE is told its rows (the packs' need C-2), from a pack's seat:
//! `shelfwatch` hears the library's shelves, a plain table read by anyone in the place. Install, call, tick.

use super::library::{self, BareArgs, verbs};
use super::memory_from_a_body::{card, elsewhere, page};
use super::shelf_watch::{self, HEARD, HEARD_SHELF, KIND_SEEN};
use super::{home, vault_place};
use core_gate::types::{Receipt, ReceiptEnd};
use core_grant::fold::TakeBack;
use core_grant::{GrantId, Reach};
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

/// The pack's own acts of the entry that hears among these receipts.
fn own_acts(receipts: &[Receipt]) -> Vec<&Receipt> {
    receipts.iter().filter(|receipt| receipt.verb == HEARD && receipt.end == ReceiptEnd::Applied && receipt.actor.kind == HolderKind::Pack).collect()
}

/// What the pack keeps: for each row it was told of and read, that row's key, its kind and its length in bytes.
fn seen(vault: &mut Vault) -> Vec<(Vec<u8>, Name, u64)> {
    let rows = vault.stored_rows();
    vault.reopen();
    rows.into_iter().filter(|(key, _)| key.table == KIND_SEEN).map(|(key, row)| row.read::<(Name, u64)>().map(|(kind, bytes)| (key.key, kind, bytes)).expect("a seen row reads")).collect()
}

fn shelf(vault: &mut Vault, key: &[u8], note: &str, place: Place) {
    let () = vault.owner(verbs::PUT_SHELF, &BareArgs { key: key.to_vec(), note: note.into() }, place);
}

/// The promise "a pack that hears a kind is told its rows, once": a shelf the Owner puts through the library's
/// verb is told to the hearing pack at the next tick, which READS it through its own act's view; a second tick
/// tells nothing again; the shelf dropped is told as gone. A card, a plain row read by the readers of its sources,
/// is told too where the pack may read it by that rule (need CHID-N4; `heard_table_read_by_sources`).
#[test]
fn a_row_of_another_packs_plain_table_read_by_anyone_in_the_place_is_told_once_to_the_pack_that_hears_it() {
    let mut vault = vault();
    let page = page(&mut vault, "a page at home");
    shelf(&mut vault, b"poetry", "three books", home());
    let () = vault.owner(verbs::MAKE_CARD, &card(page, "a card of the page"), home());
    let receipts = vault.ticks(8);
    assert_eq!(own_acts(&receipts).len(), 1, "the entry that hears ran once for the shelf and the card: {receipts:?}");
    let first = seen(&mut vault);
    assert!(first.iter().any(|(key, kind, bytes)| key == b"poetry" && *kind == HEARD_SHELF && *bytes > 0), "the shelf was told and read: {first:?}");
    assert!(first.iter().any(|(key, kind, bytes)| *key == library::card_key(page).key && *kind == shelf_watch::HEARD_CARD && *bytes > 0), "the card, whose page the pack may read, was told and read: {first:?}");
    assert_eq!(first.len(), 2, "nothing else: {first:?}");
    assert!(own_acts(&vault.ticks(8)).is_empty(), "told once: further ticks tell nothing again");

    let () = vault.owner(verbs::DROP_SHELF, &BareArgs { key: b"poetry".to_vec(), note: String::new() }, home());
    assert_eq!(own_acts(&vault.ticks(8)).len(), 1, "the shelf that went is told as gone");
    let left: Vec<Name> = seen(&mut vault).into_iter().map(|(_, kind, _)| kind).collect();
    assert_eq!(left, vec![shelf_watch::HEARD_CARD], "and the row kept for it goes; the card's stays");
}

/// The limit: the hearing pack's OWN Grant must reach the row's place. The Owner narrows the pack's read to one
/// world; a shelf put elsewhere is not told to it, a shelf put at that world is.
#[test]
fn a_shelf_at_a_place_the_hearing_packs_own_grant_does_not_reach_is_not_told_to_it() {
    let mut vault = vault();
    shelf(&mut vault, b"first", "at home", home());
    let receipts = vault.ticks(8);
    let own_act = *own_acts(&receipts).first().expect("the pack's own act, which names the pack as its actor and its Grant");
    // The Grant of an install reaches the whole vault: the Owner takes it back and gives the read at one world.
    let (pack, grant) = (own_act.actor, GrantId(own_act.under[0]));
    let taken = vault.owner_answer(Name::new("grant.take_back"), &TakeBack { grant }, vault_place());
    vault.done_or_confirmed(taken, &Name::new("grant.take_back"));
    vault.give(pack, None, &[powers::WORK], Reach::Vault);
    vault.give(pack, None, &[powers::READ], Reach::At(home()));
    shelf(&mut vault, b"hidden", "elsewhere", elsewhere());
    shelf(&mut vault, b"second", "at home again", home());
    vault.ticks(8);
    let keys: Vec<Vec<u8>> = seen(&mut vault).into_iter().map(|(key, _, _)| key).collect();
    assert_eq!(keys, vec![b"first".to_vec(), b"second".to_vec()], "the shelves at the world the pack reads are told, the one elsewhere is not");
}

/// The promise "a pack hears an optional neighbour" (the packs' need TRAIN-N2): the hearing pack is installed while
/// NO installed pack declares the kinds it hears. The install lands and the pack is told nothing. When the pack of
/// those kinds is installed later, a shelf put from then on is told to the hearing pack, once.
#[test]
fn a_pack_that_hears_a_kind_of_a_pack_not_yet_installed_installs_and_is_told_once_that_pack_is_there() {
    let mut vault = Vault::open(Build::default().with_pack(library::declaration(), library::body()).with_pack(shelf_watch::declaration(), shelf_watch::body()));
    vault.install(&shelf_watch::declaration());
    let idle = vault.ticks(3);
    assert!(own_acts(&idle).is_empty() && seen(&mut vault).is_empty(), "nothing is told while no pack declares the heard kinds");
    vault.install(&library::declaration());
    shelf(&mut vault, b"north", "atlases", home());
    let told = vault.ticks(3);
    assert_eq!(own_acts(&told).len(), 1, "the hearing entry ran once for the shelf: {told:?}");
    let kept = seen(&mut vault);
    assert!(kept.len() == 1 && kept[0].1 == HEARD_SHELF, "and the pack kept its one row for it: {kept:?}");
}

/// The same need where the neighbour is not in the build at all: a vault whose build holds the hearing pack ALONE
/// opens, the pack installs, and its hearing stays idle: no act of its entry, no row kept, nothing refused.
#[test]
fn a_pack_that_hears_a_kind_of_a_pack_that_is_not_in_the_build_installs_and_stays_idle() {
    let mut vault = Vault::open(Build::default().with_pack(shelf_watch::declaration(), shelf_watch::body()));
    vault.install(&shelf_watch::declaration());
    let (idle, refused) = vault.ticks_and_refusals(3);
    assert!(refused.is_empty(), "nothing is refused for the absent neighbour: {refused:?}");
    assert!(own_acts(&idle).is_empty() && seen(&mut vault).is_empty(), "and nothing is told");
}

/// The install TELLS what waits (the fan-out's ruling on the names that wait): the Owner installs the hearing pack
/// in a vault whose build does not hold the library, and the answer of `pack.install` itself names the heard kind
/// that waits for its pack, and who uses it. With the library installed first, the same install names nothing.
#[test]
fn the_answer_of_an_install_names_the_heard_kind_that_waits_for_a_pack_that_is_not_installed() {
    use core_gate::core_body::part_a::pack::{CatalogueAnswer, NameThatWaits};
    use core_pack_api::{ActInput, NameTable};
    let install = |vault: &mut Vault| -> CatalogueAnswer {
        let frame = ActInput { args: shelf_watch::declaration().encode(), ..ActInput::default() };
        let installed = vault.owner_frame(core_pack::verbs::INSTALL, frame, vault_place());
        proofs_host::decode(&proofs_host::done(installed, &core_pack::verbs::INSTALL).0)
    };
    let mut alone = Vault::open(Build::default().with_pack(shelf_watch::declaration(), shelf_watch::body()));
    let waits = install(&mut alone).waits;
    let declared = shelf_watch::declaration();
    let mut heard: Vec<NameThatWaits> = declared.hears.iter().map(|kind| NameThatWaits { table: NameTable::Kind, name: kind.clone(), by: declared.name.clone() }).collect();
    heard.sort_by(|a, b| a.name.cmp(&b.name));
    assert!(!heard.is_empty() && waits == heard, "every kind the pack hears waits for the library, each named with the pack that uses it: {waits:?}");

    let mut both = Vault::open(Build::default().with_pack(library::declaration(), library::body()).with_pack(shelf_watch::declaration(), shelf_watch::body()));
    both.install(&library::declaration());
    assert!(install(&mut both).waits.is_empty(), "with the neighbour installed nothing waits");
}
