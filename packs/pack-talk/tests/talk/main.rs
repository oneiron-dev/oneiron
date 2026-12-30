//! The pack `talk` in a real, rooted vault, through the base host and the real Gate: `open`, `call`, `tick`, every
//! row written through a verb. One binary; each test is named as the sentence it proves.
//!
//! This build waits for the core's keeper of a conversation's kinds: what is proved here is what stands without it
//! (a stream's own rows and its deadline, who reaches a stream, the scan of a saved part, the erase of a stream
//! with its writer, and that a verb whose turn cannot be written yet writes nothing).

#[path = "../laboratory/mod.rs"]
mod laboratory;

mod board;
mod gate;
mod keeper;
mod wake_threads_and_stop;
