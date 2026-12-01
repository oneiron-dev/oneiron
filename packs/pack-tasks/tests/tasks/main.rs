//! The tasks pack through the Gate and the base host, in ONE test binary. `harness` is the rooted vault with the
//! pack installed by the core's verb and one tick; `gate` holds one test per sentence of the pack's gate, named as
//! the sentence; `owed` what every pack owes (the reopen, the second reader, the erase with the body switched off).

mod gate;
mod harness;
mod owed;
