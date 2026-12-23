//! The tasktype pack in a real, rooted vault through the base host and the real Gate (`proofs-host`'s set-up):
//! one test per sentence of the gate (the brief's section 6), named as the sentence, and the four every pack owes.
//! Every row is written through a verb: the placed row is a record put with Memory's own verb, the way a task's
//! row would be.

mod gate;

use core_gate::CallAnswer;
use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::RowKey;
use core_secret::KeyHandle;
use pack_task_types::{body, declaration};
use proofs_host::{Build, Vault, decode, done};
use serde::Serialize;
use serde::de::DeserializeOwned;

const TEST: Purpose = Purpose::new("tasktype.real_vault_test");

/// The world of the vault's content (no notion makes worlds; any id names one) and its whole.
pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

/// The whole of a second world of the same vault.
pub fn other_world() -> Place {
    Place::whole_world(Id::of(TEST, &[b"other world"]))
}

/// A narrower place of that world: a facet. It is NOT a project: `proofs-host` has no helper that starts one (its
/// birth is a revision signed with a device key of the Owner's), and the Gate refuses every call at a place whose
/// project no birth made (`project.unknown_project`; tried with `tasktype.tree.read`, `tasktype.tree.propose` and
/// `memory.put_record`). So no test here makes a fork: a fork is a project's, and one asked for here is refused.
pub fn project(name: &str) -> Place {
    Place { facet: Axis::One(Id::of(TEST, &[name.as_bytes()])), ..home() }
}

/// A vault of its own with the pack installed by the core's verb and one tick: nothing by hand.
pub fn installed() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

/// One call with the place in the frame (the verbs that act where the input says) and at the call.
pub fn at<T: Serialize>(vault: &mut Vault, who: Option<KeyHandle>, verb: &Name, args: &T, place: Place) -> CallAnswer {
    let frame = ActInput { place: Some(place), args: postcard::to_allocvec(args).expect("a test's form encodes"), ..ActInput::default() };
    vault.call(who, verb.clone(), frame, place)
}

/// One call that acts at the call's place.
pub fn here<T: Serialize>(vault: &mut Vault, who: Option<KeyHandle>, verb: &Name, args: &T, place: Place) -> CallAnswer {
    let frame = ActInput { args: postcard::to_allocvec(args).expect("a test's form encodes"), ..ActInput::default() };
    vault.call(who, verb.clone(), frame, place)
}

/// The output of a call that must be done.
pub fn done_as<O: DeserializeOwned>(answer: CallAnswer, verb: &Name) -> O {
    decode(&done(answer, verb).0)
}

/// A row to place: a record put by the Owner with Memory's own verb at `place`; its key.
pub fn a_task(vault: &mut Vault, text: &str, place: Place) -> RowKey {
    a_task_at_level(vault, text, place, 0)
}

/// The same at a level of its own (a sealed row is read by the Owner alone).
pub fn a_task_at_level(vault: &mut Vault, text: &str, place: Place, level: u8) -> RowKey {
    let input = PutRecordInput {
        kind: Name::new("memory.record"),
        text: text.into(),
        fields: Default::default(),
        source: Source::UserStated,
        level,
        written_from: Vec::new(),
        // An origin of its own, never the content (Memory's rule of ids).
        origin: Id::of(TEST, &[text.as_bytes(), b"origin"]).to_stored().to_vec(),
        occurred: None,
    };
    done_as(at(vault, None, &PUT_RECORD, &input, place), &PUT_RECORD)
}
