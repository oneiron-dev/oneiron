//! What must hold before anything is answered, and before anything leaves.
//!
//! How a box ends: Daytona ends no sandbox at a moment of ours: it stops an idle one and deletes a stopped one at
//! once. The scheduler's own armed end stands beside it, and the offer's maximum covers the whole idle time and the
//! disk.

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
