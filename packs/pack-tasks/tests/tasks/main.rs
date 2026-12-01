//! The tasks pack through the Gate and the base host, in ONE test binary. `harness` is the rooted vault with the
//! pack installed by the core's verb and one tick; `gate` holds one test per sentence of the pack's gate, named as
//! the sentence; `owed` what every pack owes (the reopen, the second reader, the erase with the body switched off).
//! `board_caller` is a fixture: a pack that offers the port `board.section` by the board pack's published names and
//! calls its filler, until the board pack itself has landed and can be a dev-dependency. `tracker_filler` is a fixture
//! too: a pack that fills `tasks.tracker` as this pack's names tell a filler to. `two_machines` holds what only two
//! machines that have not met can show: two takes, and two settlements of one ask.

mod board_caller;
mod gate;
mod harness;
mod owed;
mod tracker_filler;
mod two_machines;
