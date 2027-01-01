//! What must hold before anything is answered, and before anything leaves.
//!
//! How a box ends: Amazon ends no machine at a moment that goes with its create: a schedule made after it is a
//! second request, and may fail alone.

use crate::words;
use core_pack_api::CoreCalls;
use core_pack_api::base::register::Refusal;
use forms_compute::names::PACK_COMPUTE;
use forms_compute::{FundingTier, IsolationTier, TerminationMode};

/// The fence of a box here. It is offered for no other.
pub const ISOLATION: IsolationTier = IsolationTier::DedicatedVm;

/// The scheduler's own end stands alone.
pub const TERMINATION: TerminationMode = TerminationMode::ArmedGuardOptIn {
    guard_every_ms: 60_000,
};

/// A run as long as this pack offers; Amazon names no longest.
pub const RUN_MS: std::ops::RangeInclusive<u64> = 1_000..=30 * 24 * 3_600_000;

/// A box that nothing but the scheduler ends is never paid in cash, in whatever unit the ask counts.
pub fn is_cash(funding: &FundingTier) -> bool {
    matches!(funding, FundingTier::OnDemandCash { .. })
}

/// The port is answered to the scheduler's pack alone, its reads too.
pub fn from_the_scheduler(core: &dyn CoreCalls) -> Result<(), Refusal> {
    if core.calling_pack() == Some(PACK_COMPUTE) {
        return Ok(());
    }
    let why = format!("the port is answered to the pack {PACK_COMPUTE} alone");
    Err(Refusal::new(words::NOT_THE_SCHEDULER, why))
}

/// The number of a real account of AWS is twelve digits. A stand-in's is `acct-` and four, which no real account has.
///
/// TRIAL[seam-G5]: AWS takes no request without a signature (Signature Version 4), and the core signs none. The stand-in
/// takes a made-up bearer. NOT PASSED: every_request_is_signed. Until it is, no account but a stand-in's is connected, and
/// none is used: a login of a real one never leaves the vault by this pack. Where a host's name leads is the host's network
/// table, which a pack cannot read (COMPUTE-N6): so before an offer and before a create the far side must also say that it is
/// a stand-in ([`wire::is_stand_in`](crate::wire::is_stand_in)), which no service of Amazon's does.
pub fn stand_in_alone(owner_id: &str) -> Result<(), Refusal> {
    let number = owner_id.strip_prefix("acct-");
    let digits = |number: &str| number.len() == 4 && number.bytes().all(|b| b.is_ascii_digit());
    if number.is_some_and(digits) {
        return Ok(());
    }
    let why = "a real account of AWS needs signed requests, and the core signs none yet (need G5)";
    Err(Refusal::new(words::NOT_SIGNED, why))
}
