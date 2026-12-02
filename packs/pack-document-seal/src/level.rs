// PORTED FROM crates/oneiron-server/src/api/esign/seal_worker.rs @ fc850abbb26
//! The level a seal is made at. Ported from the old seal loop's rule (`crates/oneiron-server/src/api/esign/
//! seal_worker.rs` lines 194 to 260): plain with no time stamp service, trusted time with one, revocation proofs
//! when revocation origins are set too. The level asked (`esign`'s request) and `seal.level` can only lower it.
use crate::levels;
use crate::seal_port::{SealDegrade, SealDegradeReason, SealProfile};
use core_pack_api::base::register::Name;

/// The highest level the set services allow: today's rule.
pub fn allowed_by_services(timestamp_services: bool, revocation_origins: bool) -> SealProfile {
    match (timestamp_services, revocation_origins) {
        (false, _) => SealProfile::BaselineB,
        (true, false) => SealProfile::BaselineT,
        (true, true) => SealProfile::BaselineLt,
    }
}

/// The cap `seal.level` names; `seal.level.highest` (and a name it does not know) caps nothing.
pub fn cap_of(level: &Name) -> SealProfile {
    match level {
        level if level == &levels::BASELINE_B => SealProfile::BaselineB,
        level if level == &levels::BASELINE_T => SealProfile::BaselineT,
        level if level == &levels::BASELINE_LT => SealProfile::BaselineLt,
        _ => SealProfile::BaselineLta,
    }
}

/// The level the seal is planned at, and why it is lower than the level asked. The archive level (a document
/// time stamp, LTA) is not built (brief section 9): asked, it is planned at most at LT and says so.
pub fn planned(requested: SealProfile, level: &Name, timestamp_services: bool, revocation_origins: bool) -> (SealProfile, Vec<SealDegrade>) {
    let allowed = allowed_by_services(timestamp_services, revocation_origins).min(cap_of(level));
    let achieved = requested.min(allowed);
    let mut degraded = Vec::new();
    let mut lowered = |at: SealProfile, reason| {
        if requested >= at && achieved < at {
            degraded.push(SealDegrade { requested, achieved, reason });
        }
    };
    lowered(SealProfile::BaselineT, SealDegradeReason::TimestampUnavailable);
    lowered(SealProfile::BaselineLt, SealDegradeReason::ValidationMaterialUnavailable);
    lowered(SealProfile::BaselineLta, SealDegradeReason::DocumentTimestampUnavailable);
    (achieved, degraded)
}

/// When every time stamp service failed: the seal is made without trusted time and says so, as if none were set.
// CHOICE[SEAL-5]: when every time stamp service fails the seal is made without trusted time.
pub fn without_time(requested: SealProfile) -> (SealProfile, Vec<SealDegrade>) {
    planned(requested, &levels::HIGHEST, false, false)
}
