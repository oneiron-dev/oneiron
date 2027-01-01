//! `compute.rent.meter`: what the workspace used, what stands in it and what its credits have left, in one page.

use super::{Entry, answer, unreadable};
use crate::forms::Terms;
use crate::price::tariff_id;
use crate::wire::{BoxSeen, Meter, Spent, VolumeSeen};
use crate::{guard, words};
use core_pack_api::Answer;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::Batch;
use forms_compute::kit::money;
use forms_compute::names::{unit, words as said};
use forms_compute::rent::{
    BoxObs, BoxPhase, FundReading, MeterAsk, MeterPage, PostingObs, VolumeObs,
};
use forms_compute::{BillUnit, BillUnitClass, CashRisk, Switch, V1};

/// How far the clock of the control app may run before this one.
const SKEW_MS: u64 = 5_000;

fn dollars() -> BillUnit {
    BillUnit {
        class: BillUnitClass::Credit,
        name: unit::USD_MICRO,
    }
}

impl Entry<'_> {
    pub(super) fn meter(&self, ask: MeterAsk) -> Result<Answer, Refusal> {
        let (bound, now) = (self.bound(&ask.ctx)?, self.cx.at);
        // Everything stands on the one page: another cursor is none of ours.
        if !ask.cursor.is_empty() {
            return Err(unreadable("the cursor"));
        }
        let ours = self.is_ours(&bound)?;
        let (meter, evidence) = self.reading(&bound, ask.period_start)?;
        let in_time = meter.as_of.0 <= now.0.saturating_add(SKEW_MS);
        let whole = ours && in_time && meter.whole;
        let mut flags = guard::billed_flags(meter.billed);
        if !ours {
            flags.push(words::WRONG_CONTROL_APP);
        }
        if over_cap(&meter, &bound.terms) {
            flags.push(said::VOLUME_OVER_CAP);
        }
        if !whole {
            flags.push(said::PARTIAL_READING);
        }
        let mut postings: Vec<_> = meter.spent.iter().map(|one| lease(one, &meter)).collect();
        postings.push(beside(&meter));
        for posting in &mut postings {
            posting.settled &= whole;
        }
        let as_of = meter.as_of.min(now);
        let page = MeterPage {
            v: V1,
            sequence: as_of.0,
            as_of,
            through: meter.through.min(as_of),
            funds: funds(&meter, &bound.terms),
            postings,
            quota: Vec::new(),
            boxes: meter.boxes.iter().map(a_box).collect(),
            volumes: meter.volumes.iter().map(a_volume).collect(),
            flags,
            cash: match meter.billed {
                0 => CashRisk::Unknown,
                _ => CashRisk::Possible,
            },
            auto_top_up: Switch::Unknown,
            tariff: tariff_id(&meter.tariff),
            whole,
            next: None,
            evidence,
        };
        answer(&page, Batch::new())
    }
}

fn bytes(one: &VolumeSeen) -> u64 {
    let peak_mib = one.size_mib.unwrap_or(0).max(one.peak_mib);
    peak_mib.saturating_mul(guard::MIB)
}

/// Whether the volumes that stand are at the cap already.
fn over_cap(meter: &Meter, terms: &Terms) -> bool {
    let peaks: Vec<u64> = meter.volumes.iter().map(bytes).collect();
    !guard::volumes_fit(&peaks, 0, 0, 0, terms.volume_cap_bytes)
}

/// The credits in the order Modal draws them down. Modal says what was used and not what is left: of the month's own
/// credit that is its grant less everything metered, of one given once nobody here knows what other months drew.
fn funds(meter: &Meter, terms: &Terms) -> Vec<FundReading> {
    let used = meter.metered.max(meter.credits_applied);
    let fund = |tranche: &str, granted, remaining, drain_order, ends_at| FundReading {
        tranche: format!("{}/{tranche}", meter.workspace),
        unit: dollars(),
        granted,
        remaining,
        drain_order,
        ends_at,
    };
    let left = terms.monthly_credit.map(|all| all.saturating_sub(used));
    let month = fund(
        "monthly",
        terms.monthly_credit,
        left,
        1,
        Some(meter.cycle_end),
    );
    let promo = terms.promo_credit;
    let promo = promo.map(|(all, ends_at)| fund("promo", Some(all), None, 2, Some(ends_at)));
    std::iter::once(month).chain(promo).collect()
}

/// What one lease cost. It is final once its box ended within what is posted. Every box costs something: nothing at all
/// means that the report does not name the lease.
fn lease(one: &Spent, meter: &Meter) -> PostingObs {
    PostingObs {
        id: format!("lease/{}", one.lease_tag),
        lease_tag: one.lease_tag.clone(),
        unit: dollars(),
        amount: one.amount,
        at: one.ended.unwrap_or(meter.through).min(meter.through),
        settled: one.amount > 0 && one.ended.is_some_and(|ended| ended <= meter.through),
    }
}

/// What the cycle cost beside the leases: the control app's own time, and whatever else runs in the workspace. It
/// grows until the cycle ends.
fn beside(meter: &Meter) -> PostingObs {
    let leases = money::sum(meter.spent.iter().map(|one| one.amount)).unwrap_or(u64::MAX);
    PostingObs {
        id: format!("beside/{}", meter.cycle_start.0),
        lease_tag: String::new(),
        unit: dollars(),
        amount: meter.metered.saturating_sub(leases),
        at: meter.through,
        settled: false,
    }
}

fn a_box(one: &BoxSeen) -> BoxObs {
    BoxObs {
        id: one.id.clone(),
        incarnation: one.id.clone(),
        vault_tag: one.vault_tag.clone(),
        lease_tag: one.lease_tag.clone(),
        class: String::new(),
        region: String::new(),
        phase: one.phase.unwrap_or(BoxPhase::Deleting),
        created_at: one.created,
        last_activity: one.touched,
    }
}

fn a_volume(one: &VolumeSeen) -> VolumeObs {
    VolumeObs {
        id: one.name.clone(),
        incarnation: one.name.clone(),
        vault_tag: one.vault_tag.clone(),
        lease_tag: one.lease_tag.clone(),
        // The most it may be, and not what Modal holds it to: Modal holds a volume to nothing.
        bytes: bytes(one),
        bytes_max: None,
        mounted: one.mounted,
        scratch: one.scratch,
        created_at: one.created,
        last_used_at: one.used,
    }
}
