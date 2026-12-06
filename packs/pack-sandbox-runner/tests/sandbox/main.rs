//! The sandbox pack in a real, rooted vault through the base host and the Gate (`proofs-host`), with this pack's
//! own fence (`InProgram`) handed to the host under `runner::FENCE_IN_PROGRAM` and a small test caller of the runner
//! port (`caller`): the sentences of its gate the core can pass today, each one test named as the sentence. This
//! pack's fence admits no guest in this build (it fails closed, SBX-N2); a door that needs a guest to run through
//! the host runs one of the test's own kind (`gate::OneImport`) and says so. ONE test binary.

mod caller;
mod gate;

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Place;
use pack_sandbox_runner::InProgram;
use proofs_host::{Build, Vault};
use std::sync::Arc;

const TEST: Purpose = Purpose::new("sandbox.gate_tests");

/// A world of the vault.
pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home"]))
}

/// The build: the sandbox pack and the test caller, the host handing the vault its in-program runner with
/// `interpreter` behind the contract's fence.
pub fn build_running(interpreter: Arc<dyn core_pack_api::runner::InProgramFence>) -> Build {
    Build::default()
        .with_pack(pack_sandbox_runner::declaration(), pack_sandbox_runner::body())
        .with_pack(caller::declaration(), caller::body())
        .with_in_program_runner(core_pack_api::runner::FENCE_IN_PROGRAM, interpreter)
}

/// A rooted vault of `build`, each pack installed with the core's verb and a tick.
pub fn vault_of(build: Build) -> Vault {
    let mut vault = Vault::open(build);
    vault.install(&pack_sandbox_runner::declaration());
    vault.install(&caller::declaration());
    vault
}

/// A rooted vault running the pack's own interpreter.
pub fn vault() -> Vault {
    vault_of(build_running(Arc::new(InProgram::default())))
}
