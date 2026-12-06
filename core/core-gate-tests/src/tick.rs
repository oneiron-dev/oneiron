//! The tests of core-gate's `tick` that lean on G1 or the walk, under the module path they had there.

pub(crate) use core_gate::tick::*;
#[allow(unused_imports)]
use crate::commit;
#[allow(unused_imports)]
use crate::types::{ActHeader, CallId, CommitDone, CommitPlan, Origin, Receipt, ReceiptEnd, Times};
#[allow(unused_imports)]
use crate::Gate;
#[allow(unused_imports)]
use core_base::fingerprint::{Id, Purpose};
#[allow(unused_imports)]
use core_base::register::{Name, Refusal};
#[allow(unused_imports)]
use core_decls::grant::Holder;
#[allow(unused_imports)]
use core_rows::scope::{Moment, Place};
#[allow(unused_imports)]
use core_rows::store::{Batch, Marker, Op};
#[allow(unused_imports)]
use core_vault::SignedAct;

/// The tick as a process that dies right after the firing's commit named `step` (`b"claim"`,
/// `b"start"` or `b"act"`): nothing after it runs. A test then drops the Gate and opens the store
/// again (the crash cases of `NOTES-J2.md`).
pub(crate) fn tick_until(gate: &mut Gate, times: Times, core_jobs: &[CoreJob], step: &'static [u8]) -> TickReport {
    core_gate::tick::run_steps(gate, times, TickBudget::default(), core_jobs, Some(step))
}

#[cfg(test)]
mod armed_tests;
#[cfg(test)]
pub(crate) mod declared_call_tests;
#[cfg(test)]
pub(crate) mod hear_tests;
#[cfg(test)]
mod joined;
#[cfg(test)]
pub(crate) mod made_with_tests;
#[cfg(test)]
pub(crate) mod pack_work_tests;
#[cfg(test)]
mod paid_line_of_place;
