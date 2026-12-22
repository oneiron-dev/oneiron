//! The door as the program serves it, each step taken by the real program.

mod caller_key;
mod path;

use proofs_host::program::{Home, program_is};

const PROGRAM: &str = env!("CARGO_BIN_EXE_host-node");

/// A vault of the base host's own program, served.
fn home() -> Home {
    program_is(PROGRAM);
    Home::with(&[])
}
