//! What must hold before anything is answered, and before anything leaves.
//!
//! How a box ends: Google deletes the machine at the end of its run (`maxRunDuration` with
//! `instanceTerminationAction: DELETE`), its disk with it; both go with the create.

use crate::words;
use core_pack_api::CoreCalls;
use core_pack_api::base::register::Refusal;
use forms_compute::IsolationTier;
use forms_compute::names::PACK_COMPUTE;

/// The fence of a box here. It is offered for no other.
pub const ISOLATION: IsolationTier = IsolationTier::DedicatedVm;

/// The port is answered to the scheduler's pack alone, its reads too.
pub fn from_the_scheduler(core: &dyn CoreCalls) -> Result<(), Refusal> {
    if core.calling_pack() == Some(PACK_COMPUTE) {
        return Ok(());
    }
    let why = format!("the port is answered to the pack {PACK_COMPUTE} alone");
    Err(Refusal::new(words::NOT_THE_SCHEDULER, why))
}
