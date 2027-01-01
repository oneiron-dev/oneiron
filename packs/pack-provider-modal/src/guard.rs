//! What must hold before anything is answered, and before anything leaves.
//!
//! How a box ends: Modal ends a sandbox at the time it was made with (`timeout`), which goes with the create.

use crate::price::{self, Tariff};
use crate::words;
use core_pack_api::CoreCalls;
use core_pack_api::base::register::{Name, Refusal};
use forms_compute::kit::money;
use forms_compute::names::PACK_COMPUTE;
use forms_compute::names::words as said;
use forms_compute::{IsolationTier, TerminationMode};

/// The fence of a box here (gVisor). It is offered for no other, a small machine of its own least of all.
pub const ISOLATION: IsolationTier = IsolationTier::Container;

/// A box with no command, no input and no open connection for so long is ended.
pub const IDLE_S: u64 = 900;

/// The bytes of a workspace's volumes stay strictly under it.
pub const VOLUME_CAP_BYTES: u64 = 1 << 40;
/// What the volumes may grow by unseen: one that is not ours since its size was added up, and one of ours between two
/// looks of the process that ends its box.
pub const UNSEEN_MARGIN_BYTES: u64 = 1 << 34;

/// The most one call to the control app may cost, in millionths of a dollar. Nothing is offered under a dearer one.
pub const CONTROL_CALL_MAX: u64 = 2_000;

pub fn termination(run_ms: u64) -> TerminationMode {
    TerminationMode::ProviderHardEnd { run_ms }
}

/// The cap in force: the Owner's own, and never above the workspace's.
pub fn cap(owner_cap_bytes: u64) -> u64 {
    owner_cap_bytes.min(VOLUME_CAP_BYTES)
}

/// Whether `growth` more bytes may be made beside the volumes at their peaks, those that were asked for and not seen
/// yet, and the margin. Exactly the cap is over it, and so is a sum that does not fit a number. The control app adds up
/// the same again (`check_cap`) before it makes one.
pub fn volumes_fit(
    peaks: &[u64],
    pending: u64,
    growth: u64,
    margin: u64,
    owner_cap_bytes: u64,
) -> bool {
    let parts = peaks.iter().copied().chain([pending, growth, margin]);
    money::sum(parts).is_some_and(|total| total < cap(owner_cap_bytes))
}

/// What a meter says once Modal billed the workspace money: every box on it is ended.
pub fn billed_flags(billed: u64) -> Vec<Name> {
    let all = [words::BILLED, said::UNCOVERED_COST, said::END_ALL];
    all.into_iter().filter(|_| billed > 0).collect()
}

/// Whether what a call to the control app costs is bounded, and small.
pub fn control_app_bounded(tariff: &Tariff) -> bool {
    price::control_app(tariff, 1).is_some_and(|cost| cost <= CONTROL_CALL_MAX)
}

/// The port is answered to the scheduler's pack alone, its reads too.
pub fn from_the_scheduler(core: &dyn CoreCalls) -> Result<(), Refusal> {
    if core.calling_pack() == Some(PACK_COMPUTE) {
        return Ok(());
    }
    let why = format!("the port is answered to the pack {PACK_COMPUTE} alone");
    Err(Refusal::new(words::NOT_THE_SCHEDULER, why))
}
