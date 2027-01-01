//! What may be drawn on one balance, and when everything on it must end. Nothing of it is stored: it is worked out
//! from the provider's last reading and from what this vault has under way ([`fold`]), along the order in which the
//! provider draws its tranches ([`chain`]).
//!
//! The one authority on money is the line of the core. What is worked out here only ever says no earlier.

pub mod chain;
pub mod fold;

use crate::forms::rent::{ComputeOffer, ResourceKind};
use crate::forms::seen::Blocked;
use crate::forms::{
    AttemptPhase, BoxUsageRow, BucketSnapshotRow, CashRisk, Closed, CreditBucketRow, DomainStatus,
    FundingPolicyRow, FundingTier, MeterSource, PermitRow, Switch, UnknownRow,
};
use crate::names::words;
use crate::spec::{blocked, short};
use chain::{Draw, Reached, Short, Tail, Tranche};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use fold::{Charge, Denial, Kind, Statement};
use std::collections::BTreeSet;

/// How an account is named on a hold of the core: the issuer writes this text, and the paid verb compares it.
pub fn account_name(account: &Id) -> String {
    account.to_hex()
}

/// One thing of ours that the balance pays for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Owed {
    /// What tells it from every other: its effect.
    pub effect: String,
    pub charge: Charge,
    /// What it may cost while nobody looks, where it runs.
    pub tail: Option<Tail>,
    pub slots: u32,
}

/// Everything of this vault that is not surely in a reading of the balance yet. `but` is the attempt that asks: its
/// own round is no debt of it.
pub fn owed(
    billing_domain: &Id,
    boxes: &[BoxUsageRow],
    permits: &[PermitRow],
    unknown: &[UnknownRow],
    now: Moment,
    but: Option<&PermitRow>,
) -> Vec<Owed> {
    let mut all = Vec::new();
    let mut seen = BTreeSet::new();
    for one in boxes
        .iter()
        .filter(|one| one.billing_domain == *billing_domain)
    {
        seen.insert(one.effect);
        let (charge, tail) = match one.closed {
            Some(Closed::Returned { .. }) => continue,
            Some(Closed::Charged { at, amount }) => (Charge::Settled { at, amount }, None),
            None => {
                let runs = one.gone_at.is_none();
                let tail = runs.then(|| Tail {
                    peak_per_hour: one.peak_per_hour,
                    exposed_ms: one.stop_by.0.saturating_sub(now.0),
                    covered: one.maximum,
                });
                let vcpus = if runs { one.vcpus } else { 0 };
                let held = Charge::Held {
                    kind: Kind::Own,
                    bound: one.maximum,
                    vcpus,
                };
                (held, tail)
            }
        };
        let slots = if tail.is_some() { one.slots } else { 0 };
        all.push(Owed {
            effect: one.effect.to_hex(),
            charge,
            tail,
            slots,
        });
    }
    // Chosen and not yet made: the issuer may be reserving it now.
    for one in permits {
        let (Some(offer), Some(effect)) = (&one.plan, &one.effect) else {
            continue;
        };
        let held = matches!(
            one.phase,
            AttemptPhase::Issuing | AttemptPhase::Requested | AttemptPhase::Doubt
        );
        let asks = but.is_some_and(|but| but.key == one.key);
        if !held || asks || seen.contains(effect) || !one.domains.contains(billing_domain) {
            continue;
        }
        let (bound, vcpus) = (offer.maximum, offer.facts.vcpus);
        all.push(Owed {
            effect: effect.to_hex(),
            charge: Charge::Held {
                kind: Kind::Own,
                bound,
                vcpus,
            },
            tail: None,
            slots: offer.facts.slots,
        });
    }
    // What nobody here made runs at a price nobody here knows.
    for one in unknown.iter().filter(|one| {
        one.billing_domain == *billing_domain && one.resource.kind == ResourceKind::Box
    }) {
        let charge = Charge::Unreadable {
            kind: Kind::Independent,
            cap: None,
            vcpus: 0,
        };
        let effect = format!("{}/{}", one.resource.id, one.resource.incarnation);
        all.push(Owed {
            effect,
            charge,
            tail: None,
            slots: 0,
        });
    }
    all
}

/// The tranches of one chain, each with its policy, and the last whole reading of their balance.
#[derive(Clone, Debug)]
pub struct Purse<'a> {
    pub tranches: Vec<(&'a CreditBucketRow, &'a FundingPolicyRow)>,
    pub reading: Option<&'a BucketSnapshotRow>,
    pub owed: Vec<Owed>,
}

/// A balance as it stands at one moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    pub chain: Vec<Tranche>,
    /// Everything that is not in the reading yet, and the margin while nobody looks.
    pub debits: u64,
    /// What was posted since the reading.
    pub posted: u64,
    pub stop_new: u64,
    pub end_all: u64,
    pub used_vcpus: u32,
    pub used_slots: u32,
    pub as_of: Moment,
    pub through: Moment,
}

impl Standing {
    pub fn headroom(&self) -> i128 {
        chain::headroom(&self.chain, self.debits)
    }

    /// The tranche a new draw reaches first: the first one that what is owed does not use up.
    pub fn marginal(&self) -> Option<usize> {
        let has: Vec<u64> = self.chain.iter().map(|t| t.has).collect();
        let (owed, _) = chain::drain(&has, u128::from(self.debits));
        has.iter().zip(&owed).position(|(has, owed)| has > owed)
    }

    /// What a new draw could take.
    pub fn free(&self) -> u64 {
        u64::try_from((self.headroom() - i128::from(self.stop_new)).max(0)).unwrap_or(u64::MAX)
    }
}

fn denied(why: Denial) -> Blocked {
    blocked(match why {
        Denial::Stale => words::STALE_READING,
        Denial::Conflict => words::IN_DOUBT,
        Denial::Unbounded => words::UNKNOWN_RESOURCE,
        Denial::Overflow => words::UNPRICED,
        Denial::End => words::EXPIRING,
        Denial::Scope | Denial::Unit => words::LINE_MISMATCH,
    })
}

fn part(name: &Name) -> &str {
    name.as_str().rsplit('.').next().unwrap_or_default()
}

/// The cap on a quota the provider counts in: its own count, or ours where ours is higher, with the draw on top.
fn quota_fits(
    reading: &BucketSnapshotRow,
    sort: &str,
    ours: u32,
    more: u32,
) -> Result<(), Blocked> {
    for quota in reading
        .quota
        .iter()
        .filter(|quota| part(&quota.name) == sort)
    {
        let used = quota
            .used
            .max(u64::from(ours))
            .saturating_add(u64::from(more));
        if used > quota.limit {
            return Err(short(words::QUOTA_EXHAUSTED, used, quota.limit));
        }
    }
    Ok(())
}

impl Purse<'_> {
    /// The policy that is strictest in each bound: a balance is held to all of them.
    fn strictest(&self, of: impl Fn(&FundingPolicyRow) -> u64, least: bool) -> u64 {
        let all = self.tranches.iter().map(|(_, policy)| of(policy));
        let found = if least { all.min() } else { all.max() };
        found.unwrap_or(0)
    }

    fn attested(&self) -> bool {
        self.tranches
            .iter()
            .all(|(bucket, _)| bucket.meter == MeterSource::Attested)
    }

    pub fn is_cash(&self) -> bool {
        let cash = |(b, _): &(&CreditBucketRow, &FundingPolicyRow)| {
            matches!(b.tier, FundingTier::OnDemandCash { .. })
        };
        self.tranches.iter().any(cash)
    }

    /// Since when the count is ours: the moments of the reading, or of the Owner's word where he vouches for it.
    fn reading(&self, now: Moment) -> Result<(Moment, Moment), Blocked> {
        if self.attested() {
            let since = self.tranches.iter().map(|(b, _)| b.attested_at).min();
            return Ok((now, since.unwrap_or(Moment(0))));
        }
        let reading = self.reading.ok_or_else(|| blocked(words::STALE_READING))?;
        if !reading.whole {
            return Err(blocked(words::PARTIAL_READING));
        }
        // A provider that is late says so: what may still be posted before its word counts as not posted.
        let late = self.tranches.iter().map(|(b, _)| match b.meter {
            MeterSource::Lagging { lag_ms } => lag_ms,
            _ => 0,
        });
        let sure = reading.as_of.0.saturating_sub(late.max().unwrap_or(0));
        Ok((reading.as_of, reading.through.min(Moment(sure))))
    }

    fn tranche(
        &self,
        bucket: &CreditBucketRow,
        policy: &FundingPolicyRow,
        now: Moment,
    ) -> Result<Tranche, Blocked> {
        let open = bucket.opens_at <= now && now < bucket.closes_at;
        let mut has = bucket.granted;
        let mut ends_at = bucket.closes_at;
        // A reading says nothing of a tranche that is over, or not open yet: it has nothing.
        if open && bucket.meter != MeterSource::Attested {
            let unit = bucket.pay.as_ref().map(|pay| &pay.unit);
            let of_unit = self
                .reading
                .iter()
                .flat_map(|r| &r.observed)
                .filter(|f| Some(&f.unit) == unit);
            let of_unit: Vec<_> = of_unit.collect();
            let mut named = of_unit
                .iter()
                .filter(|fund| fund.drain_order == bucket.drain_order);
            let fund = match (named.next(), named.next()) {
                (Some(fund), None) => fund,
                // One tranche and one reading of it: there is nothing to take it for.
                _ if self.tranches.len() == 1 && of_unit.len() == 1 => &of_unit[0],
                _ => return Err(blocked(words::PARTIAL_READING)),
            };
            has = fund
                .remaining
                .ok_or_else(|| blocked(words::PARTIAL_READING))?;
            ends_at = ends_at.min(fund.ends_at.unwrap_or(ends_at));
        }
        if !open || now >= ends_at {
            has = 0;
        }
        Ok(Tranche {
            bucket: bucket.bucket,
            period: bucket.period,
            order: bucket.drain_order,
            has,
            floor: if self.tranches.len() == 1 {
                0
            } else {
                policy.stop_new_floor
            },
            ends_at,
            margin_ms: policy.margin_ms,
            sku: bucket.sku_policy.clone(),
        })
    }

    /// The balance as it stands, or why nobody can say.
    pub fn standing(&self, now: Moment) -> Result<Standing, Blocked> {
        let (as_of, through) = self.reading(now)?;
        let lag = now
            .0
            .checked_sub(through.0)
            .ok_or_else(|| blocked(words::STALE_READING))?;
        let (most, age) = (
            self.strictest(|p| p.max_lag_ms, true),
            self.strictest(|p| p.max_age_ms, true),
        );
        if lag > most && !self.attested() {
            return Err(short(words::STALE_READING, lag, most));
        }
        let of = self
            .tranches
            .iter()
            .map(|(bucket, policy)| self.tranche(bucket, policy, now));
        let mut chain = of.collect::<Result<Vec<_>, _>>()?;
        chain.sort_by_key(|tranche| tranche.order);
        let stop_new = self.strictest(|p| p.stop_new_floor, false);
        let credit = chain
            .iter()
            .try_fold(0u64, |sum, tranche| sum.checked_add(tranche.has));
        let scope = fold::Scope {
            project: "balance",
            account: "one",
            period: "now",
            unit: "one",
        };
        let snapshot = fold::Snapshot {
            scope,
            as_of,
            through,
            ends_at: chain.iter().map(|t| t.ends_at).max().unwrap_or(now),
            credit: credit.ok_or_else(|| blocked(words::UNPRICED))?,
            vcpu_cap: u32::MAX,
        };
        let entries: Vec<fold::Entry<'_>> = self
            .owed
            .iter()
            .map(|one| fold::Entry {
                scope,
                effect: &one.effect,
                charge: one.charge,
            })
            .collect();
        let policy = fold::Policy {
            max_age_ms: age,
            margin_ms: 0,
            floor: 0,
        };
        let stmt: Statement = fold::statement(&snapshot, &entries, policy, now).map_err(denied)?;
        let unseen = [
            lag,
            self.strictest(|p| p.guard_interval_ms, false),
            self.strictest(|p| p.skew_ms, false),
            self.strictest(|p| p.teardown_ms_max, false),
        ];
        let unseen = unseen.into_iter().fold(0, u64::saturating_add);
        let tails: Vec<Tail> = self.owed.iter().filter_map(|one| one.tail).collect();
        let debits = chain::margin(&tails, unseen)
            .zip(stmt.owed())
            .and_then(|(m, d)| d.checked_add(m));
        let slots = self
            .owed
            .iter()
            .fold(0u32, |sum, one| sum.saturating_add(one.slots));
        Ok(Standing {
            chain,
            debits: debits.ok_or_else(|| blocked(words::UNPRICED))?,
            posted: stmt.spent,
            stop_new,
            end_all: self.strictest(|p| p.end_all_floor, false),
            used_vcpus: stmt.used_vcpus,
            used_slots: slots,
            as_of,
            through,
        })
    }

    /// What the provider's own word says against drawing credit here at all.
    fn cost_risk(&self) -> Option<Blocked> {
        let reading = self.reading.filter(|_| !self.is_cash())?;
        if reading.cash != CashRisk::Impossible {
            return Some(blocked(words::CASH_POSSIBLE));
        }
        let prepaid = |(b, _): &(&CreditBucketRow, &FundingPolicyRow)| {
            matches!(b.tier, FundingTier::PrepaidCredit { .. })
        };
        let tops_up = reading.auto_top_up != Switch::Off && self.tranches.iter().any(prepaid);
        tops_up.then(|| blocked(words::AUTO_TOP_UP))
    }

    /// What may happen on the balance now. Every lease on it ends when it nears the floor that ends all, when it may
    /// cost money, or when the last of it is about to run out; nothing new starts on one nobody can vouch for.
    pub fn status(&self, now: Moment) -> (DomainStatus, Option<Blocked>) {
        let end = |why: Blocked| (DomainStatus::EndAll, Some(why));
        if let Some(reading) = self.reading.filter(|_| !self.is_cash()) {
            let word = [words::BILLING_OFF, words::UNCOVERED_COST];
            if let Some(flag) = reading
                .flags
                .iter()
                .find(|flag| word.iter().any(|w| part(w) == part(flag)))
            {
                return end(blocked(flag.clone()));
            }
            if reading.cash == CashRisk::Possible {
                return end(blocked(words::CASH_POSSIBLE));
            }
        }
        let standing = match self.standing(now) {
            Ok(standing) => standing,
            Err(why) => return (DomainStatus::StopNew, Some(why)),
        };
        let has: i128 = standing.chain.iter().map(|t| i128::from(t.has)).sum();
        let (room, floor) = (standing.headroom(), i128::from(standing.end_all));
        if room < floor || has - i128::from(standing.posted) <= floor {
            return end(short(
                words::END_ALL,
                standing.end_all,
                u64::try_from(room).unwrap_or(0),
            ));
        }
        let to_end = self.strictest(|p| p.teardown_ms_max.saturating_add(p.skew_ms), false);
        let last = standing
            .chain
            .iter()
            .filter(|t| t.has > 0)
            .map(|t| t.ends_at)
            .max();
        if last.is_some_and(|last| now.0.saturating_add(to_end) >= last.0) {
            return end(blocked(words::EXPIRING));
        }
        let stop = |why: Blocked| (DomainStatus::StopNew, Some(why));
        if let Some(why) = self.cost_risk() {
            return stop(why);
        }
        let full = self
            .reading
            .iter()
            .flat_map(|r| &r.quota)
            .find(|quota| quota.used >= quota.limit);
        if let Some(quota) = full {
            return stop(short(words::QUOTA_EXHAUSTED, quota.used, quota.limit));
        }
        if room <= i128::from(standing.stop_new) {
            return stop(short(
                words::STOP_NEW,
                standing.stop_new,
                u64::try_from(room).unwrap_or(0),
            ));
        }
        (DomainStatus::Open, None)
    }

    /// Whether this exact offer may be drawn here now, and what it reaches. The line of the core decides after it.
    pub fn admit(&self, offer: &ComputeOffer, now: Moment) -> Result<(Standing, Reached), Blocked> {
        if let Some((_, _)) = self.tranches.iter().find(|(_, policy)| !policy.enabled) {
            return Err(blocked(words::ACCOUNT_OFF));
        }
        if !self.is_cash() && offer.cash != CashRisk::Impossible {
            return Err(blocked(words::CASH_POSSIBLE));
        }
        if let (DomainStatus::StopNew | DomainStatus::EndAll, Some(why)) = self.status(now) {
            return Err(why);
        }
        let standing = self.standing(now)?;
        let most = self.strictest(|p| p.per_act_max, true);
        if offer.maximum > most {
            return Err(short(words::CAP_REACHED, offer.maximum, most));
        }
        let span = offer.ends_at.0.saturating_sub(now.0);
        let longest = self.strictest(|p| p.max_span_ms, true);
        if span > longest {
            return Err(short(words::DEADLINE, span, longest));
        }
        if let Some(reading) = self.reading {
            quota_fits(reading, "vcpus", standing.used_vcpus, offer.facts.vcpus)?;
            quota_fits(reading, "slots", standing.used_slots, offer.facts.slots)?;
        }
        let asked = Draw {
            amount: offer.maximum,
            beside: 0,
            class: &offer.class,
            until: offer.ends_at,
        };
        let reached = chain::draw(&standing.chain, standing.debits, standing.stop_new, &asked);
        let reached = reached.map_err(|why| match why {
            Short::Floor => short(words::STOP_NEW, standing.stop_new, standing.free()),
            Short::Funds | Short::TrancheFloor => {
                short(words::NO_ROOM, offer.maximum, standing.free())
            }
            Short::Ends => blocked(words::EXPIRING),
            Short::Sku => blocked(words::UNSUPPORTED),
            Short::Order => blocked(words::PARTIAL_READING),
        })?;
        Ok((standing, reached))
    }
}
