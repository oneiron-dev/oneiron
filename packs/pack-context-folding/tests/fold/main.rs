//! Context folding in a real, rooted vault, through the base host and the real Gate: `open`, `call`, `tick`, every
//! row written through a verb. One binary; each test is named as the sentence it proves.
//!
//! The log's turns are notes of the notes pack: `talk` has published no names, so a turn is a row of the test
//! set-up's kind (waits for the pack talk).

mod board;
mod default_policy;
mod gate;
mod idle;
mod levels;
mod owed;
mod owed_work;
mod set_up;
mod writer;
