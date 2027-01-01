//! Native v1 Unix worker: chat reference and CPU keepsake pipelines.
#![recursion_limit = "512"]
use sha2::{Digest, Sha256};

#[cfg(test)]
#[path = "../tests/support/xorshift.rs"]
mod xorshift;
mod activity;
pub mod backend;
pub mod client;
pub mod device;
pub mod eval;
pub mod exact_memory;
pub mod exact_memory_wire;
pub mod execution;
pub mod frame;
pub mod identity;
pub mod index;
pub mod index_wire;
#[cfg(feature = "keepsake")]
pub mod keepsake;
pub mod prompt;
#[cfg(feature = "qwen35")]
pub mod qwen35;
pub mod reference;
mod schedule;
pub mod server;
pub mod session;
pub mod snapshot;
pub mod transport;

#[cfg(feature = "mini")]
pub mod mini;
#[cfg(feature = "lean")]
pub mod lean;

pub type Result<T> = std::result::Result<T, String>;

pub fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub fn ids_sha256(ids: &[u32]) -> String {
    let mut h = Sha256::new();
    for id in ids {
        h.update(id.to_le_bytes());
    }
    format!("{:x}", h.finalize())
}

pub(crate) fn hex(s: &str, n: usize) -> bool {
    s.len() == n && s.bytes().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

pub(crate) fn nonce() -> Result<String> {
    use std::io::Read;
    let mut bytes = [0u8; 16];
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut bytes))
        .map_err(|e| format!("incarnation: {e}"))?;
    Ok(format!("{:032x}", u128::from_be_bytes(bytes)))
}
