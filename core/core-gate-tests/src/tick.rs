pub(crate) use core_gate::tick::*;
use crate::{Gate, Times};

/// Stop immediately after the given commit so a test can reopen the store as after a crash.
pub(crate) fn tick_until(gate: &mut Gate, times: Times, core_jobs: &[CoreJob], step: &'static [u8]) -> TickReport {
    core_gate::tick::run_steps(gate, times, TickBudget::default(), core_jobs, Some(step))
}

pub(crate) mod declared_call_tests;
pub(crate) mod hear_tests;
mod joined;
pub(crate) mod made_with_tests;
mod paid_line_of_place;
