//! The room pack in a real, rooted vault through the base host: what of its gate (the brief, section 6) holds
//! before the core's scoped roster read and `talk`'s real turns exist. Every row is written through a verb; nothing
//! is given or lifted by hand. Where a turn of `talk` will stand (the row a claim or a card is written from), a
//! note of the test client stands: a record of Memory's, as a turn is.

mod cards;
mod line;

use core_gate::CallAnswer;
use core_gate::types::{Receipt, ReceiptEnd};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_room_participation::forms::{Who, WhoArgs};
use pack_room_participation::{body, declaration, kinds, verbs};
use proofs_host::{Build, Vault, decode, done};
use proofs_test_client::forms::{PutArgs, PutOutput};
use serde::Serialize;
use serde::de::DeserializeOwned;

const TEST: Purpose = Purpose::new("room.real_vault_test");

/// The world the room of these tests is in.
pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another world"]))
}

/// The room's id (Scope's room; these tests need no row of it).
pub fn room() -> Id {
    Id::of(TEST, &[b"a room"])
}

/// A rooted vault with the test client (for the rows that stand where turns will) and this pack, each installed
/// by the core's verb and one tick.
pub fn vault() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(proofs_test_client::declaration(), proofs_test_client::body()).with_pack(declaration(), body()));
    vault.install(&proofs_test_client::declaration());
    vault.install(&declaration());
    vault
}

/// A row that stands where a turn of `talk` will: a note written by the Owner at `place`.
pub fn turn_at(vault: &mut Vault, text: &str, place: Place) -> RowKey {
    let put: PutOutput = vault.owner(proofs_test_client::verbs::PUT, &PutArgs { text: text.to_string() }, place);
    record_key(RecordId(put.note))
}

pub fn turn(vault: &mut Vault, text: &str) -> RowKey {
    turn_at(vault, text, home())
}

/// The frame of a verb that reads its place from the input: the room's place.
pub fn at<T: Serialize>(args: &T, place: Place) -> ActInput {
    ActInput { place: Some(place), args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() }
}

/// The Owner's call of a write of this pack at the room's place: the Gate's answer as it is.
pub fn answer_of<T: Serialize>(vault: &mut Vault, verb: Name, args: &T) -> CallAnswer {
    vault.owner_frame(verb, at(args, home()), home())
}

/// The Owner's call of a write of this pack at the room's place, which must be done: its output.
pub fn owner<T: Serialize, O: DeserializeOwned>(vault: &mut Vault, verb: Name, args: &T) -> O {
    decode(&done(answer_of(vault, verb.clone(), args), &verb).0)
}

pub fn who(vault: &mut Vault, turns: &[RowKey]) -> Who {
    vault.owner(verbs::WHO, &WhoArgs { room: room(), thread: None, turns: turns.to_vec() }, home())
}

/// How many rows of each of the pack's four tables the Store holds (claims, cards, answers, votes), after a close;
/// the vault is opened again.
pub fn rows_of_the_pack(vault: &mut Vault) -> [usize; 4] {
    let rows = vault.stored_rows();
    vault.reopen();
    [kinds::CLAIM, kinds::OFFER, kinds::OFFER_ANSWER, kinds::VOTE].map(|table| rows.iter().filter(|(key, _)| key.table == table).count())
}

/// The acts of the pack's own (a job's firing, the entry that hears) with this verb that were applied.
pub fn own_acts(receipts: &[Receipt], verb: &Name) -> usize {
    receipts.iter().filter(|receipt| &receipt.verb == verb && receipt.end == ReceiptEnd::Applied && receipt.actor.kind == HolderKind::Pack).count()
}
