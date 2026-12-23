//! The room pack in a real, rooted vault through the base host: what of its gate (the brief, section 6) holds
//! before the core's scoped roster read exists. Every row is written through a verb; nothing is given or lifted by
//! hand. In `talk` the turns are the real ones, which the pack `talk` writes. In `cards` and `line` a note of the test
//! client stands for the row a claim or a card is written from: a record of Memory's and no turn. Such a row names
//! nobody, so an agent claims it on the door's second ground: it holds an open task made from that row, a real task
//! of the pack `tasks`.

mod cards;
mod line;
mod talk;

use core_gate::CallAnswer;
use core_gate::types::{Receipt, ReceiptEnd};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, HolderKind, Reach};
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_room_participation::forms::{Who, WhoArgs};
use pack_room_participation::{body, declaration, kinds, verbs};
use proofs_host::{Build, LetIn, Vault, decode, done};
use proofs_test_client::forms::{PutArgs, PutOutput};
use serde::Serialize;
use serde::de::DeserializeOwned;

const TEST: Purpose = Purpose::new("room.real_vault_test");

/// The world the room of these tests is in.
pub fn home() -> Place {
    Place::whole_world(home_world())
}

pub fn home_world() -> Id {
    Id::of(TEST, &[b"home world"])
}

pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another world"]))
}

/// The room's id (Scope's room; these tests need no row of it).
pub fn room() -> Id {
    Id::of(TEST, &[b"a room"])
}

/// A rooted vault with the test client (for the notes that stand for turns) and this pack, each installed by the
/// core's verb and one tick.
pub fn vault() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(proofs_test_client::declaration(), proofs_test_client::body()).with_pack(pack_tasks::declaration(), pack_tasks::body()).with_pack(declaration(), body()));
    vault.install(&proofs_test_client::declaration());
    vault.install(&pack_tasks::declaration());
    vault.install(&declaration());
    vault
}

/// The id a note's key is: the origin of a task made from that note.
pub fn id_of(turn: &RowKey) -> Id {
    Id::from_stored(&turn.key[..33]).expect("a note's key is its id")
}

/// The Owner makes a task from `turn` and assigns it to `holder`: the holder's ground to claim that turn.
pub fn task_from(vault: &mut Vault, turn: &RowKey, holder: &LetIn) -> Id {
    use pack_tasks::forms::{CreateArgs, Created};
    let made: Created = vault.owner(pack_tasks::verbs::CREATE, &CreateArgs { assignee: Some(holder.person.0), origin: Some(id_of(turn)), ..CreateArgs::line("look at the pump") }, home());
    made.task
}

/// A row that stands for a turn: a note written by the Owner at `place`.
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

/// An agent of the room: let in at the room's place, holding there the powers a resident agent's Grant holds
/// (the role preset of `delegate`): the line, a card, and the read of the tasks it is shown.
pub fn agent(vault: &mut Vault, label: &str) -> LetIn {
    let agent = vault.let_in_agent(label, Some(home()));
    vault.give(Holder::person(agent.person), None, &[verbs::CLAIM, verbs::OFFER_POST, pack_tasks::verbs::LIST], Reach::At(home()));
    agent
}

/// What a write of this pack at the room's place comes to when `who` calls it AS ITSELF. An agent's write is held
/// for a person's confirm, and its body runs after the yes: `Ok` when the act was applied, `Err` with the refusal
/// of the door or of the body.
pub fn write_as<T: Serialize>(vault: &mut Vault, who: &LetIn, verb: Name, args: &T) -> Result<(), Refusal> {
    write_as_at(vault, who, verb, args, home())
}

/// The same with the call, and the frame, at `place`.
pub fn write_as_at<T: Serialize>(vault: &mut Vault, who: &LetIn, verb: Name, args: &T, place: Place) -> Result<(), Refusal> {
    match vault.call(Some(who.key), verb.clone(), at(args, place), place) {
        CallAnswer::Done { .. } => Ok(()),
        CallAnswer::Refused { refusal, .. } => Err(refusal),
        _held => {
            let (receipts, refused) = vault.confirm_every_open_ask();
            match refused.into_iter().next() {
                Some(refusal) => Err(refusal),
                None => {
                    assert!(receipts.iter().any(|receipt| receipt.verb == verb && receipt.end == ReceiptEnd::Applied), "the confirmed {verb} was applied: {receipts:?}");
                    Ok(())
                }
            }
        }
    }
}

/// A person of the room who holds the line by name: a Grant by name holds on a paired machine too.
pub fn person(vault: &mut Vault, label: &str) -> LetIn {
    let person = vault.let_in(label, Some(home()));
    vault.give(Holder::person(person.person), None, &[verbs::CLAIM], Reach::At(home()));
    person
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
