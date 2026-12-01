// PORTED FROM crates/oneiron/src/skill_hub/doors/sync_query.rs @ fc850abbb26
//! The proposal of an update (`hubs.update`) and its answer: an update that needs more than the version in use
//! changes nothing until its ask is answered; one that needs the same or less goes by the ref's policy. Also
//! ported here: `check_proposed_package` of crates/oneiron/src/skill_hub/doors/update_settlement.rs, and
//! `is_same_or_narrower_than` of the capability surface (crates/oneiron/src/store/skill_package/package.rs).
//! The advisory lookup the old sync made for a local hub (update_settlement.rs lines 74 to 96) is not carried.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::ref_policy::{HubPin, HubSyncPolicy};

/// What a package says it needs of the host.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilitySurface {
    pub bins: BTreeSet<String>,
    pub env: BTreeSet<String>,
    pub mcp: BTreeSet<String>,
    pub allowed_tools: BTreeSet<String>,
}

impl CapabilitySurface {
    /// Each part a subset of the same part of `prior`: the update needs nothing more.
    #[must_use]
    pub fn is_same_or_narrower_than(&self, prior: &Self) -> bool {
        self.bins.is_subset(&prior.bins)
            && self.env.is_subset(&prior.env)
            && self.mcp.is_subset(&prior.mcp)
            && self.allowed_tools.is_subset(&prior.allowed_tools)
    }
}

/// One proposed update: a newer hash seen at a followed ref for something in use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateProposal {
    pub hub: String,
    pub ref_string: String,
    pub pin: HubPin,
    pub content_hash: String,
    pub version: String,
    pub capabilities: CapabilitySurface,
    /// The taker said the newer body must win a held-out comparison before it is used.
    pub requires_held_out: bool,
}

impl UpdateProposal {
    /// The same update (hub, ref, pin, bytes, version, surface), the held-out mark apart: what a taken update
    /// makes moot.
    #[must_use]
    pub fn same_update(&self, other: &Self) -> bool {
        (&self.hub, &self.ref_string, &self.pin, &self.content_hash, &self.version, &self.capabilities)
            == (&other.hub, &other.ref_string, &other.pin, &other.content_hash, &other.version, &other.capabilities)
    }
}

/// What a newer hash at a followed ref comes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdatePlan {
    /// Nothing changes: the policy takes no update without a person, the thing in use came through another ref,
    /// or the bytes are held by another thing and the update needs nothing the ask would answer.
    RefusedByPolicy,
    /// Taken by the ref's policy. With `propose_if_refused`, a taker that refuses it (the held-out comparison
    /// lost) leaves the version in use and the update is proposed instead.
    Take { propose_if_refused: bool },
    /// Proposed: nothing changes until the ask is answered.
    Propose,
}

/// The plan for one newer hash, in the old order: the policy first; then the origins of the thing in use
/// (`origin_matches`: `None` when it has no origin row, else whether one names this hub and ref); then an update
/// that needs more (`widens`) or whose bytes another thing holds is proposed; else it is taken.
#[must_use]
pub fn plan_update(
    policy: HubSyncPolicy,
    origin_matches: Option<bool>,
    widens: bool,
    hash_held_elsewhere: bool,
    requires_held_out: bool,
) -> UpdatePlan {
    if !policy.allows_automatic_update() || origin_matches == Some(false) {
        return UpdatePlan::RefusedByPolicy;
    }
    if !widens && !hash_held_elsewhere {
        return UpdatePlan::Take { propose_if_refused: requires_held_out };
    }
    if !widens && !requires_held_out {
        return UpdatePlan::RefusedByPolicy;
    }
    UpdatePlan::Propose
}

/// Whether the job `hubs.update` may settle an update without a person: only where the ref says so and the
/// newer one needs nothing more.
#[must_use]
pub fn job_may_take(policy: HubSyncPolicy, widens: bool) -> bool {
    policy.allows_automatic_update() && !widens
}

/// The package fetched again when a proposal is accepted must be the one proposed: the same bytes, version and
/// surface.
///
/// # Errors
/// Any of them differs.
pub fn check_refetched_package(
    proposal: &UpdateProposal,
    content_hash: &str,
    version: &str,
    capabilities: &CapabilitySurface,
) -> Result<(), &'static str> {
    if proposal.content_hash != content_hash || proposal.version != version || proposal.capabilities != *capabilities {
        return Err("refetched package differs from the hub update proposal");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn surface(env: &[&str]) -> CapabilitySurface {
        CapabilitySurface { env: env.iter().map(|s| (*s).to_owned()).collect(), ..CapabilitySurface::default() }
    }

    #[test]
    fn needing_more_is_any_part_beyond_the_version_in_use() {
        assert!(surface(&[]).is_same_or_narrower_than(&surface(&["HOME"])));
        assert!(surface(&["HOME"]).is_same_or_narrower_than(&surface(&["HOME"])));
        assert!(!surface(&["HOME", "TOKEN"]).is_same_or_narrower_than(&surface(&["HOME"])));
    }

    #[test]
    fn the_policy_and_the_origin_come_first() {
        assert_eq!(plan_update(HubSyncPolicy::PinnedCommit, None, false, false, false), UpdatePlan::RefusedByPolicy);
        assert_eq!(plan_update(HubSyncPolicy::ContentHashFrozen, None, true, false, false), UpdatePlan::RefusedByPolicy);
        assert_eq!(plan_update(HubSyncPolicy::PinnedRef, Some(false), false, false, false), UpdatePlan::RefusedByPolicy);
    }

    #[test]
    fn an_update_that_needs_more_is_proposed_and_one_that_needs_nothing_is_taken() {
        assert_eq!(plan_update(HubSyncPolicy::MirrorOfHub, Some(true), true, false, false), UpdatePlan::Propose);
        assert_eq!(plan_update(HubSyncPolicy::PinnedRef, None, false, false, false), UpdatePlan::Take { propose_if_refused: false });
        assert_eq!(plan_update(HubSyncPolicy::PinnedRef, None, false, false, true), UpdatePlan::Take { propose_if_refused: true });
        assert_eq!(plan_update(HubSyncPolicy::PinnedRef, None, false, true, true), UpdatePlan::Propose);
        assert_eq!(plan_update(HubSyncPolicy::PinnedRef, None, false, true, false), UpdatePlan::RefusedByPolicy);
        assert!(job_may_take(HubSyncPolicy::PinnedRef, false));
        assert!(!job_may_take(HubSyncPolicy::PinnedRef, true));
        assert!(!job_may_take(HubSyncPolicy::PinnedCommit, false));
    }

    #[test]
    fn an_accepted_proposal_takes_only_the_bytes_proposed() {
        let proposal = UpdateProposal {
            hub: "h".into(),
            ref_string: "skills/a".into(),
            pin: HubPin::Tag("v2".into()),
            content_hash: "h2".into(),
            version: "2".into(),
            capabilities: surface(&["HOME"]),
            requires_held_out: false,
        };
        assert!(check_refetched_package(&proposal, "h2", "2", &surface(&["HOME"])).is_ok());
        assert!(check_refetched_package(&proposal, "h3", "2", &surface(&["HOME"])).is_err());
        assert!(check_refetched_package(&proposal, "h2", "3", &surface(&["HOME"])).is_err());
        assert!(check_refetched_package(&proposal, "h2", "2", &surface(&[])).is_err());
        let held_out = UpdateProposal { requires_held_out: true, ..proposal.clone() };
        assert!(proposal.same_update(&held_out) && proposal != held_out);
    }
}
