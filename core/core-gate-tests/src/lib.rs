//! Exercise the Gate through the same module paths used in the trial ledger.
#![cfg(test)]

pub(crate) use core_gate::*;

#[path = "../tests/laboratory/mod.rs"]
mod laboratory;

mod call;
mod carried_call;
mod carried_probe;
mod commit;
mod g1;
mod personband_probe;
mod tick;
mod walk;
