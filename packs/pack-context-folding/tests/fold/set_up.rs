//! The set-up of the pack's tests: a vault with context folding and the context board.

use proofs_host::{Build, Vault};

/// A rooted vault with context folding and the board installed.
pub fn vault() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(pack_context_folding::declaration(), pack_context_folding::body()).with_pack(pack_context_board::declaration(), pack_context_board::body()));
    vault.install(&pack_context_board::declaration());
    vault.install(&pack_context_folding::declaration());
    vault
}

#[test]
fn the_declaration_installs_beside_the_board() {
    let _vault = vault();
}
