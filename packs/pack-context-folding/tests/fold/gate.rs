//! The sentences of the gate (the brief's section 6), each proved once through the base host. A sentence or a part
//! of one that cannot pass on the core as it is, or before a pack this one waits for, is in NOTES.md with its id.

use crate::set_up::{home, run};
use pack_context_folding::forms::{Window, WindowArgs};
use pack_context_folding::{verbs};
use proofs_host::{Vault};

fn window_of(vault: &mut Vault, turns: &[core_pack_api::rows::store::RowKey], used: u64) -> Window {
    vault.owner(verbs::WINDOW, &WindowArgs { run: run(), turns: turns.to_vec(), step: turns.len() as u64, used_tokens: used, window_tokens: 1000 }, home())
}
