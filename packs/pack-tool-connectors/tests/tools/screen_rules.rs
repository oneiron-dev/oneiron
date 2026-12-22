//! The screen's input and its honesty: the Owner's known-bad patterns are a Setting the screen reads, and no
//! answer calls a tool clean of a rule that did not run (the secret-shape rule waits for the core, TOOLS-N2; with
//! the screen off no rule runs).

use crate::harness::*;
use core_pack_api::decls::setting::Value;

fn set(vault: &mut Vault, key: core_pack_api::base::register::Name, value: Value) {
    vault.reopen();
    let set = vault.set(None, key, value);
    vault.done_or_confirmed(set, &core_gate::core_body::part_a::setting::SET);
    vault.reopen();
}
