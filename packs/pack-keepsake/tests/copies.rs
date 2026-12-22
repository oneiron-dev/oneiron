//! A copy is a direct answer. Only an answered read leaves an id-only release receipt.

mod support;

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Place;
use pack_keepsake::forms::{ReadReply, Reply, ReplyState, WhichArgs};
use pack_keepsake::{body, declaration, verbs};
use proofs_host::{Build, Vault};
use support::{gguf_v3, proposal};

fn place() -> Place {
    core_vault::log::log_place()
}

fn open() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault.never_ask_for_reversible_work();
    vault
}

fn file() -> Vec<u8> {
    gguf_v3(b"whole model\0\xff")
}

fn propose(vault: &mut Vault, parent: Id, state: ReplyState) -> WhichArgs {
    let args = proposal("Snowdrop", vec![parent], file());
    let reply: Reply = vault.owner(verbs::PROPOSE, &args, place());
    assert_eq!(reply.state, state);
    WhichArgs { id: reply.id }
}

fn read(vault: &mut Vault, which: &WhichArgs) -> ReadReply {
    vault.owner(verbs::READ, which, place())
}
