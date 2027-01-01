//! What must hold before anything is answered, and before anything leaves.
//!
//! How a box ends: Agent37 ends no instance at a moment of ours. `auto_delete_seconds` deletes an instance that has
//! been asleep or stopped for that long, an hour at the least, so the scheduler's own armed end stands beside it.

use crate::words;
use core_pack_api::CoreCalls;
use core_pack_api::base::register::Refusal;
use forms_compute::IsolationTier;
use forms_compute::names::PACK_COMPUTE;

/// The fence of a box here. It is offered for no other.
pub const ISOLATION: IsolationTier = IsolationTier::Container;

/// The port is answered to the scheduler's pack alone, its reads too.
pub fn from_the_scheduler(core: &dyn CoreCalls) -> Result<(), Refusal> {
    if core.calling_pack() == Some(PACK_COMPUTE) {
        return Ok(());
    }
    let why = format!("the port is answered to the pack {PACK_COMPUTE} alone");
    Err(Refusal::new(words::NOT_THE_SCHEDULER, why))
}
