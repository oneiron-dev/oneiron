//! The views pack in a real, rooted vault through the base host and the Gate: install, call and tick, nothing by
//! hand. Each test is named as the sentence of the brief's gate it proves (or the half of it the core lets it
//! prove; `NOTES.md` says which), then the four every pack owes.

mod board_caller;
mod gate;
mod lens;
mod owed;
mod section;

use core_gate::CallAnswer;
use core_gate::types::ReceiptEnd;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_vault_views::forms::{ActivityAddArgs, ActivityAdded, ActivityArgs, ViewPage};
use pack_vault_views::{body, declaration, verbs};
use proofs_host::{Build, Vault, decode};

pub const TEST: Purpose = Purpose::new("views.vault_test");

/// A world of the vault for content; any id names one.
pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another world"]))
}

/// One relationship inside the home world: a narrower place.
pub fn nook() -> Place {
    Place { relationship: core_pack_api::rows::scope::Axis::One(Id::of(TEST, &[b"a nook"])), ..home() }
}

/// A vault with this pack, the notes pack (whose notes the items are about) and the stand-in of the board's call,
/// each installed by the Owner.
pub fn vault() -> Vault {
    let mut vault = Vault::open(
        Build::default()
            .with_pack(declaration(), body())
            .with_pack(proofs_test_client::declaration(), proofs_test_client::body())
            .with_pack(board_caller::declaration(), board_caller::BoardCaller),
    );
    vault.install(&proofs_test_client::declaration());
    vault.install(&board_caller::declaration());
    vault.install(&declaration());
    vault
}

/// The Owner's note at `place`: the row an item is about.
pub fn note(vault: &mut Vault, text: &str, place: Place) -> RowKey {
    let put: proofs_test_client::forms::PutOutput = vault.owner(proofs_test_client::verbs::PUT, &proofs_test_client::forms::PutArgs { text: text.into() }, place);
    record_key(RecordId(put.note))
}

pub fn add_args(about: &RowKey, event: &[u8], line: &str, concerns: Vec<Id>) -> ActivityAddArgs {
    ActivityAddArgs { about: about.clone(), what: Name::new("notes.note_written"), event: Id::of(TEST, &[event]), line: line.into(), concerns }
}

/// The Owner adds one item at `place`.
pub fn add(vault: &mut Vault, args: &ActivityAddArgs, place: Place) -> ActivityAdded {
    vault.owner(verbs::ACTIVITY_ADD, args, place)
}

/// The item keys of a page, in its order.
pub fn keys_of(page: &ViewPage) -> Vec<RowKey> {
    page.groups.iter().flat_map(|g| g.items.iter().map(|i| i.key.clone())).collect()
}

/// The Owner's activity at `place`.
pub fn activity(vault: &mut Vault, place: Place) -> ViewPage {
    vault.owner(verbs::ACTIVITY, &ActivityArgs::default(), place)
}

/// An act that is done at once, or held for a person's confirm (an agent's write) and then confirmed: the ask the
/// Owner answers is the one of THIS held act (a held act with no ask open fails here), the act comes back applied
/// once in the ticks after, and a stored row must then be the one `stored` names by its key and its bytes. Nothing
/// by hand.
pub fn settle(vault: &mut Vault, answer: CallAnswer, stored: impl Fn(&RowKey, &[u8]) -> bool) {
    match answer {
        CallAnswer::Done { .. } => {}
        CallAnswer::Held { held, receipt } => {
            vault.answer_the_ask_of(held);
            let receipts = vault.ticks(8);
            let applied = receipts.iter().filter(|r| r.call == receipt.call && r.end == ReceiptEnd::Applied).count();
            assert_eq!(applied, 1, "the held act is applied once after the confirm: {receipts:?}");
        }
        other => panic!("the act is done or held: {other:?}"),
    }
    let rows = vault.stored_rows();
    vault.reopen();
    assert!(rows.iter().any(|(key, row)| stored(key, &row.body)), "the act that was settled left its row stored");
}

/// Whether `bytes` hold `part`.
pub fn holds(bytes: &[u8], part: &[u8]) -> bool {
    bytes.windows(part.len()).any(|window| window == part)
}

/// The stored mark of `reader` on `item`: a row of the marks' table whose key hangs on the reader's id and whose
/// body names the item.
pub fn mark_row(reader: Id, item: &RowKey) -> impl Fn(&RowKey, &[u8]) -> bool {
    let item = item.key.clone();
    move |key, body| key.table == pack_vault_views::kinds::MARK && key.key.starts_with(&reader.to_stored()) && holds(body, &item)
}

/// The stored value of the vault's Setting `key`: a row of a table of Settings whose key or body names it.
pub fn setting_row(key: Name) -> impl Fn(&RowKey, &[u8]) -> bool {
    move |row, body| row.table.as_str().starts_with("setting") && (holds(&row.key, key.as_str().as_bytes()) || holds(body, key.as_str().as_bytes()))
}

/// The stored rows of the pack's two tables, keys and bytes: every key that stands, whatever its body holds (a key
/// left with an emptied body is a row left).
pub fn pack_rows(vault: &mut Vault) -> Vec<(RowKey, Vec<u8>)> {
    let tables = [pack_vault_views::kinds::MARK, pack_vault_views::kinds::ACTIVITY_ITEM];
    let rows = vault.stored_rows().into_iter().filter(|(k, _)| tables.contains(&k.table)).map(|(k, row)| (k, row.body.to_vec())).collect();
    vault.reopen();
    rows
}

/// The output of a call that must be done, or the word it was refused with.
pub fn outcome<T: serde::de::DeserializeOwned>(answer: CallAnswer) -> Result<T, String> {
    match answer {
        CallAnswer::Done { output, .. } => Ok(decode(&output)),
        CallAnswer::Refused { refusal, .. } => Err(refusal.word.to_string()),
        other => Err(format!("{other:?}")),
    }
}
