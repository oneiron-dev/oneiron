//! The affect pack in a real, rooted vault through the base host and the Gate: ONE test binary. Every row is
//! written through a verb; nothing is given or lifted by hand (install is the core's verb and one tick).

mod gate;
mod stand_ins;

use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_affect::forms::{AnnotateArgs, AnnotateOutput, Vad};
use proofs_host::{Build, Vault, decode, done};
use serde::Serialize;
use serde::de::DeserializeOwned;
use stand_ins::{LandArgs, StandIn, TAG_LAND, TURN_PUT, TurnArgs, PERSON_PUT};

const TEST: Purpose = Purpose::new("affect.real_vault_test");

pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another world"]))
}

/// A vault with the stand-ins of `talk` and `tagging` and the affect pack, each installed by the core's verb.
pub fn with_affect() -> Vault {
    let build = Build::default()
        .with_pack(stand_ins::talk(), StandIn(stand_ins::talk()))
        .with_pack(stand_ins::tag(), StandIn(stand_ins::tag()))
        .with_pack(pack_affect::declaration(), pack_affect::body());
    let mut vault = Vault::open(build);
    vault.install(&stand_ins::talk());
    vault.install(&stand_ins::tag());
    vault.install(&pack_affect::declaration());
    vault
}

pub fn vad(valence: f32, arousal: f32, dominance: f32) -> Vad {
    Vad { valence, arousal, dominance }
}

/// The Owner's call of a verb that must be done; its output.
pub fn owner_done<T: Serialize, O: DeserializeOwned>(vault: &mut Vault, verb: Name, args: &T, place: Place) -> O {
    let answer = vault.owner_answer(verb.clone(), args, place);
    decode(&done(answer, &verb).0)
}

/// A turn put through the stand-in of `talk`, at `place`.
pub fn turn(vault: &mut Vault, number: u32, words: &str, place: Place) -> RowKey {
    owner_done(vault, TURN_PUT, &TurnArgs { number, words: words.into(), sealed: false }, place)
}

/// A turn of the Owner's alone (sealed), at `place`.
pub fn sealed_turn(vault: &mut Vault, number: u32, words: &str, place: Place) -> RowKey {
    owner_done(vault, TURN_PUT, &TurnArgs { number, words: words.into(), sealed: true }, place)
}

/// A person's entity put through the stand-in of `talk`.
pub fn person(vault: &mut Vault, label: &str, place: Place) -> Id {
    owner_done(vault, PERSON_PUT, &label.to_string(), place)
}

/// A reading by hand, the Owner's, on a turn.
pub fn annotate(vault: &mut Vault, target: &RowKey, reading: Vad, place: Place) -> RowKey {
    let out: AnnotateOutput = owner_done(vault, pack_affect::verbs::ANNOTATE, &AnnotateArgs { target: target.clone(), vad: reading }, place);
    out.row
}

/// The tagger's observation of a turn, landed through the stand-in of `tagging`.
pub fn observe(vault: &mut Vault, turn: &RowKey, reading: Vad, place: Place) {
    let _: () = owner_done(vault, TAG_LAND, &LandArgs { turn: turn.clone(), vad: reading, stale: false }, place);
}

/// The input frame of a call at the call's own place.
pub fn frame<T: Serialize>(args: &T) -> ActInput {
    ActInput { args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() }
}

/// Every stored row of one of this pack's tables, read in its stored form by name (`Draft::in_form`).
pub fn rows_in_form<T: DeserializeOwned + Serialize>(vault: &mut Vault, table: &Name) -> Vec<T> {
    vault.stored_rows().into_iter().filter(|(key, _)| &key.table == table).filter_map(|(_, row)| row.read_in_form::<T>().ok()).collect()
}

/// The input frame of a call at the call's own place, from encoded arguments.
pub fn frame_bytes(args: Vec<u8>) -> ActInput {
    ActInput { args, ..ActInput::default() }
}
