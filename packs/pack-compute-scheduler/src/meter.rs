//! One reading of an account's meter: put together from its pages, or refused whole. A reading that is in part, or
//! that says two things of one charge, says nothing.

use crate::forms::kit::{label, money};
use crate::forms::rent::{BoxObs, ComputeOffer, MeterPage, PostingObs, VolumeObs};
use crate::forms::{BoxUsageRow, Invoice, SettleBasis, V1};
use crate::names::words;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use std::collections::BTreeMap;

/// The most pages one reading is made of.
pub const PAGES_MAX: usize = 32;

/// A whole reading, each thing in it once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    /// The first page with everything but the lists of the others; its own lists are the whole ones.
    pub page: MeterPage,
}

/// Each thing once, by its id. Two that share one and differ are a conflict.
fn once<T: Clone + PartialEq, K: Ord>(
    all: impl Iterator<Item = T>,
    id: impl Fn(&T) -> K,
) -> Result<Vec<T>, Name> {
    let mut found: BTreeMap<K, T> = BTreeMap::new();
    for one in all {
        match found.get(&id(&one)) {
            Some(same) if *same == one => {}
            Some(_) => return Err(words::IN_DOUBT),
            None => {
                found.insert(id(&one), one);
            }
        }
    }
    Ok(found.into_values().collect())
}

impl Reading {
    /// The reading the pages make, in the order they were read. `after`: the sequence of the last one kept.
    pub fn of(pages: &[MeterPage], after: u64, now: Moment) -> Result<Reading, Name> {
        let first = pages.first().ok_or(words::PARTIAL_READING)?;
        let whole = pages.iter().all(|page| page.v == V1 && page.whole)
            && pages.last().is_some_and(|page| page.next.is_none());
        if !whole {
            return Err(words::PARTIAL_READING);
        }
        let of_one = pages.iter().all(|page| {
            (page.sequence, page.as_of, page.through, page.tariff)
                == (first.sequence, first.as_of, first.through, first.tariff)
                && (page.cash, page.auto_top_up) == (first.cash, first.auto_top_up)
        });
        if !of_one {
            return Err(words::IN_DOUBT);
        }
        if first.sequence < after || first.as_of > now || first.through > first.as_of {
            return Err(words::STALE_READING);
        }
        let mut flags: Vec<Name> = pages.iter().flat_map(|page| page.flags.clone()).collect();
        flags.sort();
        flags.dedup();
        let funds = pages.iter().flat_map(|page| page.funds.clone());
        let quota = pages.iter().flat_map(|page| page.quota.clone());
        Ok(Reading {
            page: MeterPage {
                funds: once(funds, |one| (one.tranche.clone(), one.unit.clone()))?,
                quota: once(quota, |one| one.name.clone())?,
                postings: once(
                    pages.iter().flat_map(|page| page.postings.clone()),
                    |one: &PostingObs| one.id.clone(),
                )?,
                boxes: once(
                    pages.iter().flat_map(|page| page.boxes.clone()),
                    |one: &BoxObs| (one.id.clone(), one.incarnation.clone()),
                )?,
                volumes: once(
                    pages.iter().flat_map(|page| page.volumes.clone()),
                    |one: &VolumeObs| (one.id.clone(), one.incarnation.clone()),
                )?,
                flags,
                ..first.clone()
            },
        })
    }

    /// What was posted for a create. It is the last word once the box is gone and every charge up to its end is final.
    pub fn invoice(&self, made: &BoxUsageRow) -> Option<Invoice> {
        let tag = label::key_label(&made.create_key);
        let of_it: Vec<&PostingObs> = self
            .page
            .postings
            .iter()
            .filter(|one| one.lease_tag == tag)
            .collect();
        let in_unit = of_it.iter().all(|one| one.unit == made.unit);
        let amount = money::sum(of_it.iter().map(|one| one.amount)).filter(|_| in_unit);
        let ended = made.gone_at.is_some_and(|gone| gone <= self.page.through);
        // Nothing was ever made: its hold is given back, and no charge of nothing stands for that.
        let never = made.resource.is_none() && made.billed_ms == Some(0);
        if of_it.is_empty() && (never || !ended) {
            return None;
        }
        Some(Invoice {
            // What cannot be added up, or is in another unit, is more than anything held.
            amount: amount.unwrap_or(u64::MAX),
            last: ended && of_it.iter().all(|one| one.settled),
            as_of: self.page.as_of,
            evidence: self.page.evidence,
        })
    }
}

/// What a box comes to where its provider posts nothing for it: the pinned tariff over the time it billed, rounded up,
/// and never above what was held.
pub fn by_tariff(
    offer: &ComputeOffer,
    made_at: Moment,
    gone_at: Moment,
    billed_ms: Option<u64>,
    evidence: Id,
) -> Option<Invoice> {
    if offer.settle != SettleBasis::TariffTimesProviderClock {
        return None;
    }
    let facts = &offer.facts;
    let stood = billed_ms.unwrap_or(gone_at.0.saturating_sub(made_at.0));
    let cost = money::for_time(
        facts.peak_per_hour,
        stood,
        facts.rounding_ms,
        facts.least_billed_ms,
    );
    Some(Invoice {
        amount: cost.unwrap_or(u64::MAX).min(offer.maximum),
        last: true,
        as_of: gone_at,
        evidence,
    })
}
