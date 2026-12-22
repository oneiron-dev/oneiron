//! Need G4 on two machines of one vault, walked through the entries: a piece of a pack's own work is run by ONE
//! machine. The pack and its body are those of `tick::pack_work_tests`; the two machines are the walk's own bench
//! (a second machine that holds the vault, paired through the Gate's entries).

use super::bench::*;
use crate::tick::TickBudget;
use crate::Gate;

fn ticks(gate: &mut Gate, from: u64) {
    for n in 0..3 {
        gate.tick(at(from + n * 10), TickBudget::default());
    }
}
