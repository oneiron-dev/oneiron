//! The core's verb declarations and bodies. The Gate checks the declared power
//! at the act's place before calling a body. A body can check narrower conditions
//! and propose a batch and signed acts in order. Only the Gate signs and commits.
//!
//! This crate depends on `core-gate-read`. Operations that need a key, a raw
//! snapshot or a signature before they can prepare rows run through `core-gate`.

pub mod core_body;
pub mod forms;

// CHOICE[bgc-1]: keep the paths shared with the Gate's read side.
pub(crate) use core_gate_read::{judge, types, verbs, words};

// CHOICE[bgc-3]: the Gate lends a key to the public custody and replica
// operations. No body holds on to the key.
