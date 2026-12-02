// PORTED FROM crates/oneiron/src/channel_identity_provider/stalwart/reputation.rs @ fc850abbb26
//! The rules a delivery report of the server's host meets before `signals` may tell of it: values, behind `signals`.
//! No road brings a report in yet (the old engine was handed it by its host; no request of the server's interface
//! reads one; `identity.signal` is not on `rebuild`), so `signals` still answers `identity.not_offered` and nothing
//! here is called by a body. The writer that keeps the told reports hands in what it holds as `Told`.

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
    /// The verified record of the host this report stands on (old `evidence_ref`).
    pub evidence: Id,
    pub address: String,
    pub delivered: u64,
    pub bounces: u64,
    pub complaints: u64,
    pub replies: u64,
    pub out_of_office: u64,
    pub at: Moment,
}

/// The identity's OWN facts, as the writer reads them from the identity's row (old `record_reputation` 158-169:
/// "channel and mailbox are the identity's facts; whether it is delegated is custody, on the local row"), never
/// from the report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnIdentity {
    pub id: Id,
    /// The platform of its address (`email` for a mailbox).
    pub platform: core_pack_api::base::register::Name,
    /// Its address as its row holds it.
    pub address: String,
    /// The account is the person's own, delegated to the vault: not a mailbox of this server.
    pub delegated: bool,
}

/// What the writer already holds for this identity when a report comes (old `record_reputation`, lines 178-245).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Told {
    /// The id of the record the writer FOUND for the report's evidence (old 178-184: the evidence record is looked up
    /// and must exist; none: not found). A record of another id is no record of this evidence.
    pub evidence_record: Option<Id>,
    /// The time of the newest report told and not erased (old 210-219).
    pub newest: Option<Moment>,
    /// The report told before under the same key (old 241-245).
    pub same_key: Option<Report>,
    /// The key was erased (old 236-240).
    pub erased: bool,
}

/// A report is told only when it is whole (old `project`, lines 71-75), of an identity whose OWN facts are an email
/// address, not delegated, that is its mailbox on the server's domain (old `record_reputation` 158-177), the report's
/// address being that one; when the evidence it names resolves to a record (old 178-184); when it is not older than
/// what is told, was not erased, and does not reuse its observation with other counts. `Ok(false)`: the same report
/// again, nothing to tell. Its key is `observation_key`.
pub fn report_fits(report: &Report, identity: &OwnIdentity, domain: &str, told: &Told) -> Result<bool, Fault> {
    let whole = !report.observation.trim().is_empty()
        && report.observation.len() <= OBSERVATION_AT_MOST
        && (report.delivered > 0 || report.bounces > 0)
        && report.complaints <= report.delivered
        && report.replies.saturating_add(report.out_of_office) <= report.delivered;
    if !whole {
        return Err(Fault::Unreadable);
    }
    let own_mailbox = |address: &str| wire::mailbox_parts(address, identity.id).ok();
    let mine = own_mailbox(&identity.address).filter(|(_, d)| d == domain);
    if identity.platform != crate::forms::PLATFORM_EMAIL || identity.delegated || mine.is_none() || own_mailbox(&report.address) != mine {
        return Err(Fault::AddressUnfit);
    }
    match told {
        Told { evidence_record, .. } if *evidence_record != Some(report.evidence) => Err(Fault::NoEvidence),
        Told { newest: Some(newest), .. } if *newest > report.at => Err(Fault::Stale),
        Told { erased: true, .. } => Err(Fault::Erased),
        Told { same_key: Some(before), .. } if before != report => Err(Fault::Reused),
        Told { same_key: Some(_), .. } => Ok(false),
        _ => Ok(true),
    }
}

/// The key of one observation of one identity (old lines 225-235: the claim's id from the identity and the
/// observation reference): a report handed in twice is one observation.
pub fn observation_key(identity: Id, observation: &str) -> Id {
    Id::of(crate::purposes::OBSERVATION, &[&identity.to_stored(), observation.as_bytes()])
}
