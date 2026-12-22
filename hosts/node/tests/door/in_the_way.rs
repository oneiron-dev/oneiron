//! What stands at the door's path when a host starts: only a socket that no host answers is taken over.

use super::{Folders, PROGRAM};
use proofs_host::output_of;
use std::process::Command;

fn run(f: &Folders, extra: &[&str]) -> std::process::Output {
    output_of(Command::new(PROGRAM).arg("run").arg(f.data()).arg(f.keys()).args(extra))
}
