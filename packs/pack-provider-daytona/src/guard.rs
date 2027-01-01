//! What must hold before anything is answered, and before anything leaves.
//!
//! How a box ends: Daytona ends no sandbox at a moment of ours: it stops an idle one, and is asked to delete a stopped
//! one at once. That it does so at once is not proved, so the offer's maximum covers the whole idle time and, after
//! that, the disk for as long as the vault's own armed delete may take.

use crate::words;
use core_pack_api::CoreCalls;
use core_pack_api::base::register::Refusal;
use forms_compute::kit::money;
use forms_compute::names::PACK_COMPUTE;
use forms_compute::{IsolationTier, TerminationMode};

/// The fence of a box here. It is offered for no other.
pub const ISOLATION: IsolationTier = IsolationTier::Container;

const MINUTE_MS: u64 = 60_000;
/// A box nobody touched from outside for so long is stopped. A process inside it is no touch.
pub const IDLE_STOP_MS: u64 = 15 * MINUTE_MS;
/// The longest a stopped box may stand before it is surely deleted: Daytona is told to delete it at its stop, and when
/// it does not, the scheduler's armed end asks for the delete until the box is gone. Its disk is paid for so long, and
/// one that stands for longer is told of as a cost nobody holds.
pub const DELETED_WITHIN_MS: u64 = 24 * 60 * MINUTE_MS;
pub const TERMINATION: TerminationMode = TerminationMode::IdleStopPlusArmedGuard {
    idle_stop_ms: IDLE_STOP_MS,
    delete_after_stop_ms: DELETED_WITHIN_MS,
};

/// How far the meter trails what was used.
pub const METER_LAG_MS: u64 = 3_600_000;
/// Floors for an account here, in millionths of a dollar: at the first nothing new starts, under the second every box
/// is ended. They are a proposal to the Owner, who sets the bucket's own.
pub const STOP_NEW_FLOOR: u64 = 30_000_000;
pub const END_ALL_FLOOR: u64 = 15_000_000;

/// The minutes to send as `autoStopInterval`. None for any end but this pack's: 0 would switch the stop off, and the
/// disk of a stopped box is priced for this pack's own bound alone.
pub fn stop_minutes(termination: &TerminationMode) -> Option<u64> {
    match termination {
        TerminationMode::IdleStopPlusArmedGuard {
            idle_stop_ms,
            delete_after_stop_ms: DELETED_WITHIN_MS,
        } if *idle_stop_ms >= IDLE_STOP_MS && idle_stop_ms.is_multiple_of(MINUTE_MS) => {
            Some(idle_stop_ms / MINUTE_MS)
        }
        _ => None,
    }
}

/// What boxes that bill so much an hour can use before the meter shows any of it.
pub fn unseen(per_hour: &[u64]) -> Option<u64> {
    money::for_time(money::sum(per_hour.iter().copied())?, METER_LAG_MS, 1, 0)
}

/// Whether the room between two floors holds what the meter does not show yet of these boxes.
pub fn floors_hold(stop_new: u64, end_all: u64, per_hour: &[u64]) -> bool {
    let room = stop_new.checked_sub(end_all);
    matches!((room, unseen(per_hour)), (Some(room), Some(unseen)) if unseen <= room)
}

/// The port is answered to the scheduler's pack alone, its reads too.
pub fn from_the_scheduler(core: &dyn CoreCalls) -> Result<(), Refusal> {
    if core.calling_pack() == Some(PACK_COMPUTE) {
        return Ok(());
    }
    let why = format!("the port is answered to the pack {PACK_COMPUTE} alone");
    Err(Refusal::new(words::NOT_THE_SCHEDULER, why))
}
