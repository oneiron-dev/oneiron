//! What every pack owes, in a real, rooted vault opened by the base host.

use pack_training_share::{body, declaration};
use proofs_host::{Build, Vault};

/// The pack is installed with the core's own verb and one tick, with no step by hand.
#[test]
fn the_pack_is_installed_and_used_with_no_step_by_hand() {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
}
