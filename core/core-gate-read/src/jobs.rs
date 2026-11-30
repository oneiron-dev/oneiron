//! The names of the jobs the Gate declares for notions that sit below Schedule and cannot name `JobDecl`
//! (NOTES-G7-TICK, "Every marker and due job": declared by NOBODY). Each is a one-time deadline
//! that its notion's move names (`When::Deadline`). Names only: `core-gate` declares the jobs
//! (`tables.rs`) and runs them (`tick`); a body of the core's verbs arms and disarms a due row by these names.

use core_base::register::Name;
/// People's way back by sign-in lands when its wait is over (`WayBackStart::due`, `land_way_back`).
pub const WAY_BACK_LANDING: Name = Name::new("people.way_back_landing");
/// An invitation runs out at its end (`Invitation::ends_at`, `run_out`).
pub const INVITATION_END: Name = Name::new("people.invitation_end");
/// Memory's erase sweep, owed by the purge (`memory.erase.sweep`; memory-7: Memory sits below
/// Schedule).
pub const ERASE_SWEEP: Name = Name::new("memory.erase_sweep");
