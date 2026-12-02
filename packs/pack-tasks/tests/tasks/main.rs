//! The tasks pack through the Gate and the base host, in ONE test binary. `harness` is the rooted vault with the
//! pack installed by the core's verb and one tick; `gate` holds one test per sentence of the pack's gate, named as
//! the sentence; `owed` what every pack owes (the reopen, the second reader, the erase with the body switched off).
//! The board half of sentence 5 runs against the board pack itself (a dev-dependency): its `board.frame.build` calls
//! this pack's entry through the port `board.section`. `tracker_filler` is a fixture: a pack that fills
//! `tasks.tracker` as this pack's names tell a filler to; `report_hearer` one that hears `tasks.report`. `two_machines` holds what only two
//! machines that have not met can show: two takes, and two settlements of one ask. `bound_to_a_row`: a task or an
//! ask bound to a row of Memory goes with that row's erase.

mod bound_to_a_row;
mod gate;
mod harness;
mod owed;
mod report_hearer;
mod tracker_filler;
mod two_machines;
