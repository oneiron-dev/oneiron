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
