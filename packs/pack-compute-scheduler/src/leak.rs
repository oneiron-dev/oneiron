//! What is left behind at a provider and costs: when a lease is ended, and why.

use crate::forms::FundingPolicyRow;
use core_pack_api::rows::scope::Moment;

/// The latest moment the end of a lease may be asked for, so that it is gone in time.
pub fn latest_end(stop_by: Moment, policy: &FundingPolicyRow) -> Moment {
    let lead = policy.teardown_ms_max.saturating_add(policy.skew_ms);
    Moment(stop_by.0.saturating_sub(lead))
}

/// When a lease is ended by itself: its time is nearly over, or nobody used it for as long as the policy allows.
pub fn ends_at(stop_by: Moment, last_used: Moment, policy: &FundingPolicyRow) -> Moment {
    let idle = Moment(last_used.0.saturating_add(policy.max_idle_ms));
    latest_end(stop_by, policy).min(idle)
}
