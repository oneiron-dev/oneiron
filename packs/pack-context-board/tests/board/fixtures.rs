use core_pack_api::CompiledBody;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_context_board::forms::{BuildArgs, Part};
use proofs_host::{Build, Vault};
use proofs_test_client::forms::{PutArgs, PutOutput};

pub fn build(board: impl CompiledBody + Send + Sync + 'static) -> Build {
    Build::default()
        .with_pack(pack_context_board::declaration(), board)
        .with_pack(
            proofs_test_client::declaration(),
            proofs_test_client::body(),
        )
}

pub const TEST: Purpose = Purpose::new("board.real_vault_test");

pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

pub fn note(vault: &mut Vault, text: &str, place: Place) -> RowKey {
    let put: PutOutput = vault.owner(
        proofs_test_client::verbs::PUT,
        &PutArgs {
            text: text.to_string(),
        },
        place,
    );
    record_key(RecordId(put.note))
}

pub fn run() -> Id {
    Id::of(TEST, &[b"run"])
}

pub fn step(step: &str, part: Part, filler: Option<Name>) -> BuildArgs {
    BuildArgs {
        run: run(),
        step: Id::of(TEST, &[b"step", step.as_bytes()]),
        turn: None,
        part,
        message: (part == Part::Query).then(|| "what about the seeds?".to_string()),
        budget_tokens: None,
        base: None,
        filler,
    }
}
