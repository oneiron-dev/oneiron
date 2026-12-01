//! The views pack in a real, rooted vault through the base host and the Gate: install, call and tick, nothing by
//! hand. Each test is named as the sentence of the brief's gate it proves (or the half of it the core lets it
//! prove; `NOTES.md` says which), then the four every pack owes.

mod board_caller;
mod gate;
mod owed;
mod section;

use core_gate::CallAnswer;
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
            .with_pack(pack_notes::declaration(), pack_notes::body())
            .with_pack(board_caller::declaration(), board_caller::BoardCaller),
    );
    vault.install(&pack_notes::declaration());
    vault.install(&board_caller::declaration());
    vault.install(&declaration());
    vault
}

/// The Owner's note at `place`: the row an item is about.
pub fn note(vault: &mut Vault, text: &str, place: Place) -> RowKey {
    let put: pack_notes::forms::PutOutput = vault.owner(pack_notes::verbs::PUT, &pack_notes::forms::PutArgs { text: text.into() }, place);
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

/// An act that is done at once, or held for the Owner's confirm (an agent's write) and then confirmed: nothing by
/// hand, the Owner answers the ask and the ticks apply it.
pub fn settle(vault: &mut Vault, answer: CallAnswer) {
    match answer {
        CallAnswer::Done { .. } => {}
        CallAnswer::Held { .. } => {
            let (_, refused) = vault.confirm_every_open_ask();
            assert!(refused.is_empty(), "the held act is applied after the confirm: {refused:?}");
        }
        other => panic!("the act is done or held: {other:?}"),
    }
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
