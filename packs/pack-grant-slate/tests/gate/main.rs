//! The Grant slate in a real, rooted vault through the base host and the Gate: one test per sentence of its gate
//! that can pass on the core as it is (named as the sentence), and the four every pack owes. ONE test binary.

mod sentences;

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Place;
use pack_grant_slate::forms::*;
use pack_grant_slate::{body, declaration, verbs};
use proofs_host::{Build, Vault, decode, done};

const TEST: Purpose = Purpose::new("slate.gate_test");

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
pub fn with_slate() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

pub fn thing(name: &str, destroys: bool, sends: bool) -> Thing {
    Thing {
        name: name.into(),
        data_class: DataClass::Public,
        header_parameters: Vec::new(),
        read_only: !destroys && !sends,
        destroys,
        spends: false,
        sends_outward: sends,
        shape: Id::of(TEST, &[name.as_bytes()]),
        admitted_by_hand: false,
    }
}

pub fn server(things: Vec<Thing>) -> Description {
    Description { actor: Id::of(TEST, &[b"tool server one"]), kind: ActorKind::ToolServer, things, elicitation: false, powers: Vec::new() }
}

pub fn read_send_delete() -> Description {
    server(vec![thing("list_files", false, false), thing("send_message", false, true), thing("delete_file", true, false)])
}

/// A write of the Owner's that is done (or held for his ask and confirmed): its answer.
pub fn owner_write<A: serde::Serialize, O: serde::de::DeserializeOwned>(vault: &mut Vault, verb: pack_grant_slate_names::Verb, args: &A) -> O {
    let answer = vault.owner_answer(verb.clone(), args, home());
    decode(&done(answer, &verb).0)
}

pub fn slates(vault: &mut Vault, args: ReadArgs) -> Vec<SlateSeen> {
    match vault.owner::<_, ReadAnswer>(verbs::READ, &args, home()) {
        ReadAnswer::Slates(s) => s,
        other => panic!("a read of slates answers slates: {other:?}"),
    }
}

/// The type of a verb's name, without naming the crate of the register.
pub mod pack_grant_slate_names {
    pub type Verb = core_pack_api::base::register::Name;
}
