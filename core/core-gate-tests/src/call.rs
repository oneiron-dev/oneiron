pub(crate) use core_gate::call::*;

mod bytes_tests;
mod fill_tests;
mod hook_narrower_tests;
mod hook_reach_tests;
pub(crate) mod secret_scan_tests;

use crate::laboratory::{Lab, Pack, Rooting};

// Install every declaration before the first tick, leaving the default check-in modes in force.
fn installed(packs: Vec<Pack>) -> Lab {
    let mut lab = Lab::bare(Rooting::Rooted, packs.clone());
    assert!(lab.gate.folded.rooted);
    for Pack(declaration, _) in packs {
        lab.install_without_tick(&declaration);
    }
    lab.tick_ok();
    lab
}
