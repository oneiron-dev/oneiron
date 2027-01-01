mod caller;
mod gate;

use core_pack_api::rows::scope::Place;
use core_pack_api::runner::FENCE_IN_PROGRAM;
use pack_sandbox_runner::{InProgram, SandboxBody};
use proofs_host::{Build, Vault, models::id};
use std::sync::Arc;

fn home() -> Place {
    Place::whole_world(id("sandbox.gate_tests.home"))
}

fn vault_with(body: SandboxBody) -> Vault {
    let build = Build::default()
        .with_pack(pack_sandbox_runner::declaration(), body)
        .with_pack(caller::declaration(), caller::Caller)
        .with_in_program_runner(FENCE_IN_PROGRAM, Arc::new(InProgram::default()));
    let mut vault = Vault::open(build);
    vault.install(&pack_sandbox_runner::declaration());
    vault.install(&caller::declaration());
    vault
}

fn vault() -> Vault {
    vault_with(pack_sandbox_runner::body())
}
