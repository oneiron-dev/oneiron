//! Whether an offer is one that can be taken at all: about the account that was asked, whole, in time, priced to its
//! end, and ended by somebody. What a provider writes is checked here and never taken on its word.

use crate::forms::kit::money;
use crate::forms::rent::{ComputeOffer, RequestCtx};
use crate::forms::seen::Blocked;
use crate::forms::stored::vault_scope;
use crate::forms::{
    AccountRow, BillUnit, BoxUsageRow, CodeTrust, ComputeSpec, DrawRuleRow, FundingTier,
    IsolationTier, OfAccount, TerminationMode, V1, WorkloadKind,
};
use crate::names::words;
use crate::spec::{Fit, Site, at_most, blocked, fits, short};
use core_pack_api::rows::scope::{Moment, Place};

/// Whom a request to the account's provider is about.
pub fn ctx(place: &Place, account: &AccountRow) -> RequestCtx {
    made!(RequestCtx: account => provider account workspace project;
        v: V1, place: *place, binding_commit: account.provider_binding_commit, scope: vault_scope(place))
}

/// Whom a request about what a create made goes to: the very place at the provider it was asked for at, whatever the
/// account is bound to by now.
pub fn ctx_of(made: &BoxUsageRow) -> RequestCtx {
    made!(RequestCtx: made => provider account workspace project binding_commit, made.key => place;
        v: V1, scope: vault_scope(&made.key.place))
}

pub fn is_cash(tier: &FundingTier) -> bool {
    matches!(tier, FundingTier::OnDemandCash { .. })
}

/// When credit of this sort is over by itself.
pub fn credit_ends(tier: &FundingTier) -> Option<Moment> {
    match tier {
        FundingTier::GrantPool { period_end: end }
        | FundingTier::FreeMonthly {
            period_end: end, ..
        }
        | FundingTier::PromoGrant {
            expires_at: end, ..
        } => Some(*end),
        _ => None,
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

/// When what is taken now is gone: the offer ends so much after the last moment it can be taken, and taken sooner it
/// ends sooner. What was held pays for no more.
pub fn stop_by(offer: &ComputeOffer, now: Moment) -> Moment {
    let span = offer.ends_at.0.saturating_sub(offer.latest_accept.0);
    Moment(now.0.saturating_add(span)).min(offer.ends_at)
}

/// Where code may run at a provider at all. The open host is for machines of the vault's own; a fence inside a program
/// holds a program and no machine, so nothing native, no device and no mount goes there.
fn placed(offer: &ComputeOffer, spec: &ComputeSpec) -> Result<(), Blocked> {
    let program = spec.ext.workload_kind != WorkloadKind::BatchJob
        && spec.resources.devices.is_empty()
        && offer.capacity.devices.is_empty()
        && spec.ext.volume_mounts.is_empty();
    match offer.isolation {
        IsolationTier::Host => Err(blocked(words::ISOLATION)),
        IsolationTier::InProgram if !program => Err(blocked(words::ISOLATION)),
        _ => Ok(()),
    }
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
        && offer.at() == account.at()
        && (offer.provider_pin, offer.workspace, offer.project)
            == (account.provider_pin, account.workspace, account.project)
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
    let facts = &offer.facts;
    let once = [facts.startup_max, facts.storage_max, facts.teardown_max];
    let parts = once.into_iter().chain([facts.run_max]);
    let priced = offer.maximum > 0 && money::sum(parts).is_some_and(|sum| sum <= offer.maximum);
    if !priced {
        return one(words::UNPRICED);
    }
    let ext = &wanted.spec.ext;
    let until = stop_by(offer, now);
    let runs = until.0.saturating_sub(now.0);
    if runs < ext.run_ms || offer.ends_at > ext.deadline {
        return Err(vec![short(words::DEADLINE, ext.run_ms, runs)]);
    }
    placed(offer, wanted.spec).map_err(|why| vec![why])?;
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
        until,
    };
    fits(wanted.spec, wanted.trust, &site, now)
}

/// Somebody ends it when nobody else does: the provider, or this vault where the Owner allowed that for the account.
fn ends_by_itself(offer: &ComputeOffer, account: &AccountRow, run_ms: u64) -> bool {
    let allowed = |tag: u8| account.termination_optin.contains(&tag);
    match offer.termination {
        TerminationMode::ProviderHardEnd { run_ms: ends } => ends == run_ms,
        TerminationMode::IdleStopPlusArmedGuard {
            idle_stop_ms: ms, ..
        } => ms > 0 && allowed(1),
        TerminationMode::ArmedGuardOptIn { guard_every_ms } => {
            !is_cash(&offer.funding) && guard_every_ms > 0 && allowed(2)
        }
    }
}

/// Whether a draw rule lets this offer through.
pub fn ruled(offer: &ComputeOffer, rule: &DrawRuleRow) -> Result<(), Blocked> {
    at_most(words::DRAW_RULE, offer.maximum, rule.per_act_max)?;
    let one_of = |allowed: &[String], is: &String| allowed.is_empty() || allowed.contains(is);
    if !one_of(&rule.classes, &offer.class) || !one_of(&rule.regions, &offer.region) {
        return Err(blocked(words::DRAW_RULE));
    }
    Ok(())
}
