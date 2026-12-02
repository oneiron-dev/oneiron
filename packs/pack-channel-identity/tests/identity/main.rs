//! The identity pack in a real, rooted vault, through the base host and the Gate: install, call and tick only.
//! One binary: `harness` (the set-up and the test provider, a pack that fills `identity.provider`), `gate` (one
//! test per sentence of the pack's gate, named as the sentence) and `owed` (what every pack owes).

mod gate;
mod harness;
mod owed;
