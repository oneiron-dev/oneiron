//! Example packs for the two things most packs lean on, each built from a pack's seat (the contract and nothing
//! of the Gate) and proved through the base host in a rooted vault, by install, call and tick:
//!
//! - a PORT BETWEEN PACKS (need G1): [`platforms`] offers one, [`platform_filler`] fills it (`port_between_packs`);
//! - a HELD FILL BOUND TO A ROW: [`platforms`] sends a page's words; the page's erase ends the held fill and takes
//!   its kept request with it (`held_fill_of_an_erased_row`);
//! - a HEARD CHANGE (need G2): [`labels`] hears the notes pack's kind (`heard_change`);
//! - both together: the entry that hears asks a filler, [`label_maker`] (`both_together`);
//! - a HEARD ROW OF ANOTHER PACK'S PLAIN TABLE (the packs' need C-2): [`shelf_watch`] hears the library's shelves,
//!   read by anyone in the place (`heard_plain_table`);
//! - MEMORY WRITTEN FROM A BODY: [`library`] makes a plain row, an Entity with a document and a Claim from a page
//!   it is shown (`memory_from_a_body`), and its key takes a value at one of its rows (`setting_at_a_row`);
//! - MEMORY READ BACK BY A BODY: [`library`] decodes a Claim by its stored form, reads an Entity's whole document,
//!   and keeps a card fresh over an Entity that is put again (`memory_read_back`);
//! - MEMORY ONLY BY ITS MOVES: an Entity put again from no source lands (the move's own expectation passes the
//!   commit), and a Claim a body drafts by hand is refused (`memory_only_by_its_moves`);
//! - A DONE ACT'S RECEIPT WORD: [`library`] names the declared word its receipt ends in (`receipt_word`);
//! - THE WRITER IS THE PROVED ACTOR: [`library`] writes "a human" into every move, and an agent's call of its verb
//!   neither accepts a claim held for a person nor is stored as a person's (`writer_from_the_proved_actor`);
//! - A SEALED EDIT THAT GOES: a leaflet of [`library`] is found again by the words that stand after the source of
//!   one of its edits was redacted and then erased (`sealed_edit_then_erase`);
//! - THE OWNERS, AND THE CORE'S OWN VERBS FROM A BODY: [`usher`] asks who the vault's Owners are, and sets and reads
//!   another pack's Setting by nested calls with the forms the contract names (`owners_and_the_cores_verbs_from_a_body`).
//!
//! Each test is named as the sentence it proves.

pub mod label_maker;
pub mod library;
pub mod labels;
pub mod platform_filler;
pub mod platforms;
pub mod shelf_watch;
pub mod usher;

mod held_firing_and_refused_work;
mod both_together;
mod heard_change;
mod heard_plain_table;
mod memory_from_a_body;
mod memory_read_back;
mod memory_only_by_its_moves;
mod receipt_word;
mod delete_of_another_notions_row;
mod large_bytes_on_two_machines;
mod setting_at_a_row;
mod sealed_formats;
mod sealed_edit_then_erase;
mod document_with_a_hidden_edit;
mod claims_and_sources_from_a_body;
mod writer_from_the_proved_actor;
mod row_that_goes_with_a_person;
mod claims_about_a_subject;
mod port_between_packs;
mod held_fill_of_an_erased_row;
mod owners_and_the_cores_verbs_from_a_body;

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use proofs_host::Vault;
use serde::Serialize;
use serde::de::DeserializeOwned;

/// A world of the vault for content.
pub fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("proofs.example_packs"), &[b"home"]))
}

/// The place of the vault's own rows, where the core's own verbs are called.
pub fn vault_place() -> Place {
    core_vault::log::log_place()
}

/// The rows of one table that were written in the stored form by name, after a close.
pub fn rows_in_form<T: Serialize + DeserializeOwned>(vault: &mut Vault, table: &Name) -> Vec<T> {
    vault.stored_rows().into_iter().filter(|(key, _)| &key.table == table).filter_map(|(_, row)| row.read_in_form::<T>().ok()).collect()
}
