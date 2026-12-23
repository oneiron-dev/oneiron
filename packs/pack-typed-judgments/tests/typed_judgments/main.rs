//! The judge pack in a real, rooted vault through the base host (`proofs-host`): open, install, call, tick. One
//! binary. The sentences of the gate's second half are NOT PASSED (needs G1, G9, G176, G15; `NOTES.md`). Of the four
//! every pack owes, one is proved here (installed and used with no step by hand); the other three are NOT PASSED and
//! have no test: each needs a fit row that exists, and no label row can exist until the core's typed decision lands
//! (G9). The fit's read is the real `standq.labels` (`real_standing_questions`); the fit on rows is proved as values
//! in `src/tests.rs`. `ask_up` is the Setting by which the walk asks a person.

mod ask_up;
mod installed;
mod real_hub;
mod real_standing_questions;
