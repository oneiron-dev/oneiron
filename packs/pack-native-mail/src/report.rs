// PORTED FROM crates/oneiron/src/channel_identity_provider/stalwart/reputation.rs @ fc850abbb26
//! The rules a delivery report of the server's host meets before `signals` may tell of it: values, behind `signals`.
//! No road brings a report in yet (the old engine was handed it by its host; no request of the server's interface
//! reads one), so `signals` still answers `identity.not_offered` and nothing here is called by a body.

use crate::wire::{self, Fault};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;

/// The longest observation reference a report may carry (old: 256 bytes).
const OBSERVATION_AT_MOST: usize = 256;

/// One report of the server's host about one address: cumulative counts (old `NativeMailReputationReport`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// The host's own reference of this observation.
    pub observation: String,
    pub address: String,
    pub delivered: u64,
    pub bounces: u64,
    pub complaints: u64,
    pub replies: u64,
    pub out_of_office: u64,
    pub at: Moment,
}

/// A report is told only when it is whole and names this identity's own mailbox (old `project`, lines 71-75: a
/// reference of 1 to 256 bytes, some traffic, no more complaints or answers than deliveries; old `record_reputation`,
/// lines 170-184: an email address of the identity, `mailbox_local_part`). Its key is `observation_key`.
pub fn report_fits(report: &Report, identity: Id) -> Result<(), Fault> {
    let whole = !report.observation.trim().is_empty()
        && report.observation.len() <= OBSERVATION_AT_MOST
        && (report.delivered > 0 || report.bounces > 0)
        && report.complaints <= report.delivered
        && report.replies.saturating_add(report.out_of_office) <= report.delivered;
    if !whole {
        return Err(Fault::Unreadable);
    }
    wire::mailbox_parts(&report.address, identity).map(|_| ())
}

/// The key of one observation of one identity (old lines 225-245: the claim's id from the identity and the
/// observation reference): a report handed in twice is one observation.
pub fn observation_key(identity: Id, observation: &str) -> Id {
    Id::of(crate::purposes::OBSERVATION, &[&identity.to_stored(), observation.as_bytes()])
}
