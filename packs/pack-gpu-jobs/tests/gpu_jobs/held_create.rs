//! A rent whose create is HELD for an ask (the provider's entry that makes a box asks): what the Owner's yes sends
//! after the order changed meanwhile, and what the rent that waited writes when its create left.

use super::money::{asked};
use proofs_host::{Vault};

fn ups(vault: &mut Vault) -> u32 {
    asked(vault).iter().map(|one| one.ups).sum()
}
