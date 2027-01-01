//! What must hold before anything is answered, and before anything leaves.
//!
//! How a box ends: Google deletes the machine at the end of its run (`maxRunDuration` with
//! `instanceTerminationAction: DELETE`), its disk with it; both go with the create.

use crate::price::Listed;
use crate::words;
use core_pack_api::CoreCalls;
use core_pack_api::base::register::{Name, Refusal};
use forms_compute::names::PACK_COMPUTE;
use forms_compute::rent::QuoteAsk;
use forms_compute::{FundingTier, IsolationTier, Preemptible};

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

/// Google takes a `maxRunDuration` from 30 seconds to 120 days.
pub const RUN_MS: std::ops::RangeInclusive<u64> = 30_000..=120 * 24 * 3_600_000;

/// A run as Google can end it: in whole seconds, for a part of one would be cut off what was quoted.
pub fn runs(ms: u64) -> bool {
    RUN_MS.contains(&ms) && ms.is_multiple_of(1_000)
}

/// What a credit pays for.
pub mod policy {
    use core_pack_api::base::register::Name;
    /// The credit of a new customer: no device, nothing Google may take back, small machines of three families, and
    /// only where the Owner checked Google's list.
    pub const FREE_TRIAL: Name = Name::new("gcp_free_trial");
    /// The credit of an account that was upgraded: whatever is listed.
    pub const CREDIT: Name = Name::new("gcp_credit");
    pub const ALL: [Name; 2] = [FREE_TRIAL, CREDIT];
}

const TRIAL_FAMILIES: [&str; 3] = ["e2", "n2", "n2d"];
/// Google runs no more than this many vCPUs at a time for a trial.
const TRIAL_VCPUS: u32 = 8;

/// Whether the free trial pays: the account's row says so, or the bucket the ask would draw on. Either binds.
pub fn on_trial(account_policy: &Name, funding: &FundingTier) -> bool {
    let bucket = match funding {
        FundingTier::PromoGrant { sku_policy, .. } => Some(sku_policy),
        _ => None,
    };
    [Some(account_policy), bucket].contains(&Some(&policy::FREE_TRIAL))
}

/// The trial pays for nothing of this kind, whatever class it would be.
pub fn trial_never_pays(ask: &QuoteAsk) -> bool {
    let (ext, res) = (&ask.spec.ext, &ask.spec.resources);
    !res.devices.is_empty() || ext.preemptible == Preemptible::Required
}

/// The trial pays for this class in this region.
pub fn trial_pays(one: &Listed) -> bool {
    !one.spot()
        && one.devices == 0
        && TRIAL_FAMILIES.contains(&one.family())
        && one.threads <= TRIAL_VCPUS
        && one.trial_covers
}
