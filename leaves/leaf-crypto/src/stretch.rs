// PORTED FROM crates/oneiron-crypto/src/stretch.rs @ fc850abbb26
//! A stretched passphrase as raw key material, for constructions that are not envelope
//! wraps: the recovery kit rebuilds a Shamir point from the owner's passphrase.

use crate::error::Result;
use crate::keys::{Argon2Cost, Passphrase, StretchedPassphrase};

/// Argon2id v0x13 over `passphrase` with `salt`, 32-byte output: the same stretch a
/// passphrase envelope runs, in work memory this crate allocates and wipes. `cost` must
/// pass the format bounds (19 MiB..=2 GiB, 1..=64 passes, 1..=16 lanes); a caller with a
/// stricter floor checks it first. The output is written by reference into the
/// holder's heap storage: no copy of it is returned by value.
pub fn stretch_passphrase(
    passphrase: &Passphrase,
    cost: &Argon2Cost,
    salt: &[u8; 32],
) -> Result<StretchedPassphrase> {
    cost.check()?;
    let mut stretched = StretchedPassphrase(Box::default());
    crate::envelope::argon2id(passphrase, cost, salt, &mut stretched.0)?;
    Ok(stretched)
}

#[cfg(all(
    test,
    any(target_arch = "x86_64", target_arch = "aarch64"),
    any(target_os = "linux", target_os = "macos")
))]
mod tests;
