//! The crate's four proofs in ONE test binary (`cargo test -p proofs-gate --test twins`): one link where there were
//! four, and the proofs run side by side. Every change in the core reaches this crate, so its build and run time are
//! part of the time from an edit to green tests for every change (measured in the core wave: the four binaries ran
//! one after the other, about 19 s on the measuring host).

mod commit_number;
mod every_read_verb;
mod owner_standing;
mod receipt;
mod removal;
