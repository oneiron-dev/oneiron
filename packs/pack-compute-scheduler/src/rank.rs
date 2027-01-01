//! The one order of everything that may be taken: a key compared field by field, from the first. Nothing is weighed
//! against anything else, two amounts are compared only within one unit, and cash has no place in it at all.

use crate::forms::seen::{RankKey, Why, WhyKind};
use crate::forms::{BillUnit, FundingTier, OrderClass};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;

/// How long one step of a start is, for work somebody waits for.
const START_STEP_MS: u64 = 5_000;
const OWNED: u8 = 1;

/// What the order depends on beside the candidates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Asked {
    pub class: OrderClass,
    /// The work allows an interruption; where it asks for one, or forbids it, nothing is left to rank.
    pub allows_interruption: bool,
    pub burn_window_ms: u64,
    pub now: Moment,
}

/// What is compared of one candidate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Facts<'a> {
    pub tier: &'a FundingTier,
    /// The end of the tranche the draw would reach.
    pub burn_by: Option<Moment>,
    pub owner_pref: u16,
    pub start_bound_ms: Option<u64>,
    pub preemptible: bool,
    pub provider: Name,
    pub billing_domain: Id,
    pub account: Id,
    pub workspace: Id,
    pub project: Id,
    pub chain: Id,
    pub bucket: Id,
    pub period: Id,
    pub unit: Option<&'a BillUnit>,
    pub maximum: u64,
    pub left_above_floor: u64,
    pub region: String,
    pub class: String,
    pub machine: Id,
    pub devices: Vec<String>,
    pub offer_digest: Id,
}

/// The band of a tier. `None`: cash, which is never chosen here.
pub fn band(tier: &FundingTier, burn_by: Option<Moment>, asked: &Asked) -> Option<u8> {
    let free = matches!(
        tier,
        FundingTier::FreeMonthly { .. } | FundingTier::PromoGrant { .. }
    );
    let left = burn_by.and_then(|end| end.0.checked_sub(asked.now.0));
    let burns = left.is_some_and(|left| left > 0 && left <= asked.burn_window_ms);
    Some(match tier {
        _ if free && burns && asked.class != OrderClass::Interactive => 0,
        FundingTier::FreeLocal => OWNED,
        FundingTier::GrantPool { .. } => 2,
        FundingTier::FreeMonthly { .. } | FundingTier::PromoGrant { .. } => 3,
        FundingTier::PrepaidCredit { .. } => 4,
        FundingTier::OnDemandCash { .. } => return None,
    })
}

/// The place of a candidate in the order. `None`: it has none, as it costs cash.
pub fn key(facts: Facts<'_>, asked: &Asked) -> Option<RankKey> {
    let band = band(facts.tier, facts.burn_by, asked)?;
    let burns = matches!(band, 0 | 3);
    let waits = asked.class == OrderClass::Interactive;
    let bound = facts.start_bound_ms.unwrap_or(u64::MAX);
    let steps = u32::try_from(bound.div_ceil(START_STEP_MS)).unwrap_or(u32::MAX);
    let mut devices = facts.devices.clone();
    devices.sort();
    let burn_by = facts.burn_by.filter(|_| burns);
    Some(
        made!(RankKey: facts => owner_pref provider billing_domain account workspace project chain period maximum
            region class offer_digest;
        band, burn_by_ms: burn_by.map_or(u64::MAX, |end| end.0), interactive_start_step: if waits { steps } else { 0 },
        interruption_penalty: u8::from(asked.allows_interruption && facts.preemptible), ready_bound_ms: bound,
        marginal_bucket: facts.bucket, unit_class_tag: facts.unit.map_or(0, |unit| unit.class as u8 + 1),
        unit_name: facts.unit.map_or(crate::PACK, |unit| unit.name.clone()),
        leftover_above_floor: facts.left_above_floor, machine_or_slot: facts.machine, sorted_device_ids: devices),
    )
}

/// The first part in which the pick and one that lost to it differ.
pub fn why(pick: &RankKey, other: &RankKey) -> Why {
    // In the order of the key.
    let parts = |key: &RankKey| {
        let (pref, step) = (key.owner_pref.into(), key.interactive_start_step.into());
        let (stops, bound) = (key.interruption_penalty.into(), key.ready_bound_ms);
        [key.band.into(), key.burn_by_ms, pref, step, stops, bound]
    };
    use WhyKind::{BurnsFirst, NotInterruptible, OwnerPref, StartsSooner, Tier};
    let kinds = [
        Tier,
        BurnsFirst,
        OwnerPref,
        StartsSooner,
        NotInterruptible,
        StartsSooner,
    ];
    let pairs = parts(pick).into_iter().zip(parts(other));
    let mut first = kinds
        .into_iter()
        .zip(pairs)
        .map(|(kind, (one, two))| (kind, one, two));
    let differs = first.find(|(_, picked, other)| picked != other);
    let (kind, picked, than) = differs.unwrap_or_else(|| {
        // From here on the order only has to be one: a name decides, unless nothing but the price is left.
        let at_price = |key: &RankKey| RankKey {
            maximum: 0,
            leftover_above_floor: 0,
            region: String::new(),
            class: String::new(),
            machine_or_slot: pick.machine_or_slot,
            sorted_device_ids: Vec::new(),
            offer_digest: pick.offer_digest,
            ..key.clone()
        };
        let by_price = at_price(pick) == at_price(other) && pick.maximum != other.maximum;
        let kind = match by_price {
            true => WhyKind::CheaperSameUnit,
            false => WhyKind::Tie,
        };
        (kind, pick.maximum, other.maximum)
    });
    let kind = match kind {
        WhyKind::Tier if pick.band == 0 => WhyKind::BurnWindow,
        WhyKind::Tier if pick.band == OWNED => WhyKind::OwnedFits,
        kind => kind,
    };
    Why {
        kind,
        over: Some(other.offer_digest),
        picked,
        other: than,
    }
}
