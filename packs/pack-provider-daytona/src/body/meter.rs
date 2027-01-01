//! `compute.rent.meter`: what the organization used, what stands in it and what is left of its limits, in one page.
//!
//! Daytona certifies no moment up to which every charge is posted, and shows no balance: the page says neither, and
//! `through` stays where the period starts. A charge is final when Daytona itself says so and never because time passed:
//! until then the hold of its box stands, and the scheduler counts the whole time since `through` as not shown. Any part
//! that does not read makes the page not whole, and what it would have said is left out of it.

use super::account::Bound;
use super::quote::{READS_LIMITS, dollars};
use super::{Entry, answer};
use crate::forms::{About, RequestRow};
use crate::price;
use crate::wire::{self, BoxSeen, Limit, RegionLimits, Spent};
use crate::{PACK, words};
use core_pack_api::Answer;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::Batch;
use forms_compute::kit::label;
use forms_compute::names::words as said;
use forms_compute::rent::{
    BoxObs, BoxPhase, FundReading, MeterAsk, MeterPage, PostingObs, QuotaReading,
};
use forms_compute::{CashRisk, Switch, V1};

impl Entry<'_> {
    pub(super) fn meter(&self, ask: MeterAsk) -> Result<Answer, Refusal> {
        let (bound, now) = (self.bound(&ask.ctx)?, self.cx.at);
        // Everything stands on the one page: another cursor is none of ours.
        if !ask.cursor.is_empty() {
            return Err(super::unreadable("the cursor"));
        }
        let key = self.key_of(&bound)?;
        let mut digest = Vec::new();
        let mut read = |request| {
            let far = self.read(&bound, request)?;
            digest.extend_from_slice(wire::evidence(&far.body).as_bytes());
            Ok::<_, Refusal>(far)
        };
        let mut flags = Vec::new();
        let quota = match key.may(READS_LIMITS) {
            true => wire::limits_seen(&read(wire::limits(&bound.organization))?)
                .and_then(|regions| quota(&regions)),
            false => {
                flags.push(words::QUOTA_UNKNOWN);
                Some(Vec::new())
            }
        };
        let listed = wire::boxes_seen(&read(wire::boxes())?);
        let spent = match wire::spent(&bound.organization, ask.period_start, now) {
            Some(request) => wire::spent_seen(&read(request)?),
            None => None,
        };
        let whole =
            quota.is_some() && spent.is_some() && listed.as_ref().is_some_and(|all| all.whole);
        let boxes = listed.map_or_else(Vec::new, |all| all.boxes);
        let kept = |one: &BoxSeen| {
            let bills = one.size.and_then(price::stopped_per_hour) != Some(0);
            one.vault_tag == bound.tag && one.phase == BoxPhase::Stopped && bills
        };
        if boxes.iter().any(kept) {
            flags.push(words::STOPPED_DISK_BILLS);
        }
        // It stands after the last moment its hold pays for.
        let late = |(_, _, row): &(_, _, RequestRow)| {
            let About::Create {
                create_key,
                gone_by,
                ..
            } = &row.about
            else {
                return false;
            };
            let its = label::key_label(create_key);
            let stands = |one: &BoxSeen| one.vault_tag == bound.tag && one.lease_tag == its;
            *gone_by <= now && boxes.iter().any(stands)
        };
        if self.requests().iter().any(late) {
            flags.push(said::UNCOVERED_COST);
        }
        if !whole {
            flags.push(said::PARTIAL_READING);
        }
        let spent = spent.unwrap_or_default();
        let postings = spent
            .iter()
            .map(|one| self.posting(&bound, one, &boxes, whole));
        let page = MeterPage {
            v: V1,
            sequence: now.0,
            as_of: now,
            through: ask.period_start,
            funds: vec![FundReading {
                tranche: bound.organization.clone(),
                unit: dollars(),
                granted: None,
                remaining: None,
                drain_order: 1,
                ends_at: None,
            }],
            postings: postings.collect(),
            quota: quota.unwrap_or_default(),
            boxes: boxes.iter().map(observed).collect(),
            volumes: Vec::new(),
            flags,
            cash: CashRisk::Unknown,
            auto_top_up: Switch::Unknown,
            tariff: price::tariff(),
            whole,
            next: None,
            evidence: wire::evidence(&digest),
        };
        answer(&page, Batch::new())
    }

    /// What one box cost. The meter names it by its id: its lease is read from the box while it stands, and from the
    /// row of its create or its end after that, when that left under the same account.
    fn posting(&self, bound: &Bound, one: &Spent, boxes: &[BoxSeen], whole: bool) -> PostingObs {
        let stands = boxes.iter().find(|seen| seen.id == one.id);
        let lease_tag = match stands {
            Some(seen) => seen.lease_tag.clone(),
            None => {
                let mut rows = self.requests().into_iter();
                let row = rows.find(|(_, _, row)| {
                    row.about.account() == bound.account && row.sandbox.as_ref() == Some(&one.id)
                });
                row.map_or_else(String::new, |(_, _, row)| {
                    label::key_label(&row.about.create_key())
                })
            }
        };
        PostingObs {
            id: format!("{}/{}", one.id, one.from.0),
            lease_tag,
            unit: dollars(),
            amount: one.amount,
            at: one.to,
            settled: whole && stands.is_none() && one.is_final,
        }
    }
}

/// The limits under names of this pack; `None` when a region or a class has no name here.
fn quota(regions: &[RegionLimits]) -> Option<Vec<QuotaReading>> {
    let reading = |region: &RegionLimits, what: &str, limit: &Limit| {
        let plain = |text: &str| text.to_ascii_lowercase().replace('-', "_");
        let (place, class) = (plain(&region.region), plain(&region.class));
        Some(QuotaReading {
            name: Name::parse(&format!("{PACK}.quota.{place}.{class}.{what}")).ok()?,
            used: limit.used,
            limit: limit.limit,
        })
    };
    let all = regions.iter().flat_map(|region| {
        [
            reading(region, "vcpus", &region.cpu),
            reading(region, "memory_gib", &region.memory),
            reading(region, "disk_gib", &region.disk),
        ]
    });
    all.collect()
}

fn observed(one: &BoxSeen) -> BoxObs {
    BoxObs {
        id: one.id.clone(),
        incarnation: one.id.clone(),
        vault_tag: one.vault_tag.clone(),
        lease_tag: one.lease_tag.clone(),
        class: String::new(),
        region: one.region.clone(),
        phase: one.phase,
        created_at: one.created,
        last_activity: one.touched,
    }
}
