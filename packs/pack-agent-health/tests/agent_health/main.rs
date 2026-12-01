//! agent-health in a real, rooted vault through the base host and the Gate: one test per sentence of its gate that
//! can pass on the core as it is (named as the sentence), and the four every pack owes. ONE test binary.

mod sentences;

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use pack_agent_health::forms::*;
use pack_agent_health::{body, declaration};
use proofs_host::{Build, Vault, decode, done};

const TEST: Purpose = Purpose::new("health.gate_test");

pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home"]))
}

pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"elsewhere"]))
}

pub fn vault_place() -> Place {
    core_vault::log::log_place()
}

/// A rooted vault with the pack installed by the core's verb and one tick.
pub fn with_health() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

pub fn a_try(name: &str) -> Id {
    Id::of(TEST, &[b"try", name.as_bytes()])
}

/// A seal of three objectives: one met, one with a flaw admitted, one with a doubt when `doubt` is true.
pub fn confession(try_name: &str, doubt: bool) -> ConfessArgs {
    let said = |objective: &str, flaw: Option<&str>, doubt: Option<&str>| ObjectiveSaid {
        objective: objective.into(),
        flaw: flaw.map(Into::into),
        doubt: doubt.map(Into::into),
    };
    let objectives = if doubt {
        vec![said("render the zephyrquill chart", None, None), said("cite each source", None, Some("one zephyrquill source may be stale"))]
    } else {
        vec![said("render the zephyrquill chart", None, None)]
    };
    ConfessArgs { try_id: a_try(try_name), objectives, result: Id::of(TEST, &[b"result", try_name.as_bytes()]) }
}

/// A write of the Owner's that is done: its answer.
pub fn owner_write<A: serde::Serialize, O: serde::de::DeserializeOwned>(vault: &mut Vault, verb: Name, args: &A, place: Place) -> O {
    let answer = vault.owner_answer(verb.clone(), args, place);
    decode(&done(answer, &verb).0)
}

/// One day and a little: the next firing of both jobs.
pub const NEXT_DAY_MS: u64 = 86_400_000 + 1_000;
