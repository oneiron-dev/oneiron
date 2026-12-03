//! The identity pack in a real, rooted vault, through the base host and the Gate: install, call and tick only.
//! One binary: `harness` (the set-up and the test provider, a pack that fills `identity.provider`), `gate` (one
//! test per sentence of the pack's gate, named as the sentence), `owed` (what every pack owes), `real_filler`
//! (one request against the pack that fills the port for mailboxes) and `open_make` (no account at a provider
//! that no row knows, and no second one made).

mod gate;
mod harness;
mod heard;
mod open_make;
mod owed;
mod real_filler;
