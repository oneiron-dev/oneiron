#[path = "../support/fleet/wire.rs"]
mod wire;

use pack_gpu_jobs::{body, declaration};
use proofs_host::{Build, Vault};
pub use wire::{forms, frame};

pub fn home() -> Vault {
    let jobs = declaration();
    let mut home = Vault::open(Build::default().with_pack(jobs.clone(), body()));
    home.install(&jobs);
    home.never_ask_for_reversible_work();
    home
}
