//! A copy is a direct answer. Only an answered read leaves an id-only release receipt.

mod support;

use core_gate::core_body::part_a::setting;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use pack_keepsake::forms::{CopyReply, ReadReply, Reply, ReplyState, WhichArgs};
use pack_keepsake::{NO_PARENT_COPY, body, declaration, verbs, words};
use proofs_host::{Build, Vault, refused};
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

// Guards against a named parent releasing the kept bytes while the live block is on.
#[test]
fn while_no_parent_copy_is_on_a_parent_copy_of_a_kept_model_is_refused() {
    let mut vault = open();
    let owner = vault.owner_person().0;
    let which = propose(&mut vault, owner, ReplyState::Kept);
    let before: CopyReply = vault.owner(verbs::PARENT_COPY, &which, place());
    assert_eq!(
        before.bytes,
        file(),
        "the named parent takes the whole file while the block is off"
    );
    let change = vault.set(None, NO_PARENT_COPY, Value::Bool(true));
    vault.done_or_confirmed(change, &setting::SET);
    let denial = refused(vault.owner_answer(verbs::PARENT_COPY, &which, place()));
    assert_eq!(denial.word, words::UNAVAILABLE, "{denial:?}");
    assert!(denial.why.contains(NO_PARENT_COPY.as_str()), "{denial:?}");
    assert_eq!(
        read(&mut vault, &which).copies.len(),
        1,
        "only the release before the block stands"
    );
}
