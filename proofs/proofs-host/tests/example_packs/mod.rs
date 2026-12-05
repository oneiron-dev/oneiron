//! Example packs for the two things most packs lean on, each built from a pack's seat (the contract and nothing
//! of the Gate) and proved through the base host in a rooted vault, by install, call and tick:
//!
//! - a PORT BETWEEN PACKS (need G1): [`platforms`] offers one, [`platform_filler`] fills it (`port_between_packs`);
//! - a HELD FILL BOUND TO A ROW: [`platforms`] sends a page's words; the page's erase ends the held fill and takes
//!   its kept request with it (`held_fill_of_an_erased_row`);
//! - a HELD ACT THAT READ A ROW: [`platforms`] quotes a page's words and names no row; the page's erase or
//!   redaction still ends the held fill at every depth (`held_act_that_read_an_erased_row`);
//! - a HELD INNER ACT ENDS WITH ITS OUTER ACT: [`platforms`] has two verbs that do not wait on a held filler; the
//!   held entry and its ask go when the verb ends refused, and stand for the Owner when it ends done
//!   (`held_inner_act_ends_with_its_outer_act`);
//! - A PACK'S ROWS GO BY ITS OWN VERBS: the core's delete, delete of one's own and archive leave a row of the
//!   [`library`]'s kinds alone (`packs_row_and_the_cores_delete`);
//! - THE SOURCES OF A ROW AND THE ROWS WRITTEN FROM ONE, and A PERSON OPENS THEIR OWN SEALED ROW: [`library`] reads
//!   both ways through the door to Memory, and the writer of a sealed topic still reads it
//!   (`sources_door_and_own_sealed_row`);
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
//!   another pack's Setting by nested calls with the forms the contract names (`owners_and_the_cores_verbs_from_a_body`);
//! - THE PACK TAP: [`scouts`] brings two agents; the Owner's install names them, and its body admits them with no key
//!   of its own (`pack_tap`);
//! - THE ROWS A HELD CALL NAMES, ON ITS ASK: [`relay`] names a row of another pack it cannot read; the ask shows each
//!   named row as its caller was shown it (`named_rows_on_the_ask`).
//!
//! Each test is named as the sentence it proves.

pub mod label_maker;
pub mod model_hub;
pub mod library;
pub mod labels;
pub mod platform_filler;
pub mod platforms;
pub mod shelf_watch;
pub mod usher;
pub mod scouts;
pub mod relay;

mod bodyless_build_keys;
mod repeated_notes_in_one_partition;
mod held_firing_and_refused_work;
mod job_armed_again_by_its_own_firing;
mod both_together;
mod heard_change;
mod heard_plain_table;
mod heard_table_read_by_sources;
mod memory_from_a_body;
mod memory_read_back;
mod memory_only_by_its_moves;
mod receipt_word;
mod delete_of_another_notions_row;
mod admit_of_act;
mod large_bytes_on_two_machines;
mod setting_at_a_row;
mod setting_reads_beside_the_act;
mod setting_at_the_open_on_two_machines;
mod entity_at_an_erased_origin;
mod source_put_in_the_same_batch;
mod role_preset_on_a_joining_machine;
mod sealed_formats;
mod sealed_edit_then_erase;
mod document_with_a_hidden_edit;
mod claim_indexed_by_words_withdrawn;
mod claims_and_sources_from_a_body;
mod writer_from_the_proved_actor;
mod row_that_goes_with_a_person;
mod claims_about_a_subject;
mod port_between_packs;
mod held_fill_of_an_erased_row;
mod held_act_that_read_an_erased_row;
mod yes_between_an_erase_and_its_tick;
mod yes_in_a_redactions_window;
mod scan_of_a_held_acts_input;
mod scan_of_a_waiting_act;
mod held_inner_act_ends_with_its_outer_act;
mod own_kind_dropped_by_a_person;
mod act_facts_from_the_gate;
mod pack_tap_narrowed;
mod packs_row_and_the_cores_delete;
mod sources_door_and_own_sealed_row;
mod owners_and_the_cores_verbs_from_a_body;
pub mod shelf_reader;
mod heard_row_asked_for_at_its_place;
mod erase_of_a_row_never_told;
mod held_acts_in_depth;
mod fill_outcome;
mod claim_kind_door;
mod erase_word_by_reader;
mod import_admission;
mod held_bound_keys;
mod held_cover_limits;
mod idle_reader_keeps_its_place;
mod id_taken_by_a_row_not_given;
mod pack_tap;
mod named_rows_on_the_ask;
mod delete_that_travels;
mod grove;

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
