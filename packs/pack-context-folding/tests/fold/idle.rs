//! The idle rule's rows through the base host: one deadline for each parked run, `fold.idle.lead_ms` before its
//! cache ends, moved by a second park, dropped when the run comes back first (old `idle_fold/tables.rs`).

use crate::set_up::{home, run};
use pack_context_folding::forms::{IdleNoteArgs, IdleNoted};
use pack_context_folding::{verbs};
use proofs_host::Vault;

fn note(vault: &mut Vault, parked: bool, cache_expires_ms: u64) -> IdleNoted {
    vault.owner(verbs::IDLE_NOTE, &IdleNoteArgs { run: run(), parked, class: "user".into(), session: "connected".into(), cache_expires_ms }, home())
}
