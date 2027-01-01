//! Whether an offer is one that can be taken at all: about the account that was asked, whole, in time, priced to its
//! end, and ended by somebody. What a provider writes is checked here and never taken on its word.

use crate::forms::kit::money;
use crate::forms::rent::{ComputeOffer, RequestCtx};
use crate::forms::seen::Blocked;
use crate::forms::stored::vault_scope;
use crate::forms::{
    AccountRow, BillUnit, CodeTrust, ComputeSpec, DrawRuleRow, FundingTier, IsolationTier,
    TerminationMode, V1,
};
use crate::names::words;
use crate::spec::{Fit, Site, blocked, fits, short};
use core_pack_api::rows::scope::{Moment, Place};

/// Whom a request to the account's provider is about.
pub fn ctx(place: &Place, account: &AccountRow) -> RequestCtx {
    RequestCtx {
        v: V1,
        place: *place,
        provider: account.provider.clone(),
        account: account.account,
        workspace: account.workspace,
        project: account.project,
        binding_commit: account.provider_binding_commit,
        scope: vault_scope(place),
    }
}

/// What was asked of a provider.
#[derive(Clone, Copy, Debug)]
pub struct Wanted<'a> {
    pub spec: &'a ComputeSpec,
    pub trust: CodeTrust,
    pub unit: &'a BillUnit,
    pub funding: &'a FundingTier,
    /// The provider said it mounts volumes.
    pub volumes: bool,
}

/// The offer is exactly about what was asked, and the work fits what it offers.
pub fn sound(
    offer: &ComputeOffer,
    account: &AccountRow,
    wanted: Wanted<'_>,
    now: Moment,
) -> Result<Fit, Vec<Blocked>> {
    let one = |word| Err(vec![blocked(word)]);
    let of_it = offer.v == V1
        && offer.provider == account.provider
        && offer.provider_pin == account.provider_pin
        && (offer.account, offer.workspace, offer.project)
            == (account.account, account.workspace, account.project)
        && offer.unit == *wanted.unit
        && offer.funding == *wanted.funding
        && offer.bucket.is_none()
        && offer.pay.is_none();
    if !of_it {
        return one(words::OFFER_CHANGED);
    }
    if now < offer.quoted_at || now >= offer.expires || now >= offer.latest_accept {
        return one(words::OFFER_EXPIRED);
    }
    let parts = [
        offer.facts.run_max,
        offer.facts.startup_max,
        offer.facts.storage_max,
        offer.facts.teardown_max,
    ];
    let priced = offer.maximum > 0 && money::sum(parts).is_some_and(|sum| sum <= offer.maximum);
    if !priced {
        return one(words::UNPRICED);
    }
    let ext = &wanted.spec.ext;
    let runs = offer.ends_at.0.saturating_sub(now.0);
    if runs < ext.run_ms || offer.ends_at > ext.deadline {
        return Err(vec![short(words::DEADLINE, ext.run_ms, runs)]);
    }
    if !ends_by_itself(offer, account, ext.run_ms) {
        return one(words::UNSUPPORTED);
    }
    if !account.regions.is_empty() && !account.regions.contains(&offer.region) {
        return one(words::REGION);
    }
    let site = Site {
        capacity: &offer.capacity,
        isolation: offer.isolation,
        // A rented machine says nothing of a fence inside it.
        inner: None::<IsolationTier>,
        egress: &offer.egress,
        preemptible: offer.preemptible,
        image: &offer.image,
        start_bound_ms: offer.start_bound_ms,
        volumes: wanted.volumes,
    };
    fits(wanted.spec, wanted.trust, &site, now)
}

/// Somebody ends it when nobody else does: the provider, or this vault where the Owner allowed that for the account.
fn ends_by_itself(offer: &ComputeOffer, account: &AccountRow, run_ms: u64) -> bool {
    let allowed = |tag: u8| account.termination_optin.contains(&tag);
    match offer.termination {
        TerminationMode::ProviderHardEnd { run_ms: ends } => ends == run_ms,
        TerminationMode::IdleStopPlusArmedGuard { idle_stop_ms, .. } => {
            idle_stop_ms > 0 && allowed(1)
        }
        TerminationMode::ArmedGuardOptIn { guard_every_ms } => {
            let cash = matches!(offer.funding, FundingTier::OnDemandCash { .. });
            !cash && guard_every_ms > 0 && allowed(2)
        }
    }
}

/// Whether a draw rule lets this offer through.
pub fn ruled(offer: &ComputeOffer, rule: &DrawRuleRow) -> Result<(), Blocked> {
    if offer.maximum > rule.per_act_max {
        return Err(short(words::DRAW_RULE, offer.maximum, rule.per_act_max));
    }
    let one_of = |allowed: &[String], is: &String| allowed.is_empty() || allowed.contains(is);
    if !one_of(&rule.classes, &offer.class) || !one_of(&rule.regions, &offer.region) {
        return Err(blocked(words::DRAW_RULE));
    }
    Ok(())
}
