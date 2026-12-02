//! The pack's tests through the Gate and the base host, in ONE test binary. `harness` is the vault they share;
//! `real_vault` holds what every pack owes; `gate` the parts of the brief's section 6 that can pass on the core as it
//! is, each named as what it proves.

mod gate;
mod harness;
mod real_vault;
