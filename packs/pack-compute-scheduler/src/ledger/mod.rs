//! What may be drawn on one balance, and when everything on it must end. Nothing of it is stored: it is worked out
//! from the provider's last reading and from what this vault has under way ([`fold`]), along the order in which the
//! provider draws its tranches ([`chain`]).
//!
//! The one authority on money is the line of the core. What is worked out here only ever says no earlier.

pub mod chain;
pub mod fold;

use crate::forms::rent::{ComputeOffer, ResourceKind, ResourceRef};
use crate::forms::seen::Blocked;
use crate::forms::{
    AttemptPhase, BoxUsageRow, BucketSnapshotRow, CashRisk, Closed, CreditBucketRow, DomainStatus,
    FundingPolicyRow, FundingTier, MeterSource, PermitRow, Revision, Switch, UnknownRow,
    VolumeUsageRow,
};
use crate::names::words;
use crate::permit;
use crate::spec::{at_most, blocked, short};
use chain::{Draw, Reached, Short, Tail, Tranche};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::GrantBasis;
use core_pack_api::gate_facts::LeaseSeen;
use core_pack_api::rows::scope::Moment;
use fold::{Charge, Denial, Kind};
use std::collections::BTreeSet;

/// How an account is named on a hold of the core: the issuer writes this text, and the paid verb compares it.
pub fn account_name(account: &Id) -> String {
    account.to_hex()
}

/// The hold stands under what the choice was made under and under no more: the grant of the act itself, and the very
/// rows of the Owner's that were approved, each at its version and none beside them.
pub fn held_under(held: &LeaseSeen, basis: &GrantBasis, approved: &[Revision]) -> bool {
    let grant = basis.grant().map(|one| one.0);
    let mut rows: Vec<_> = held.restrictions.iter().collect();
    rows.sort();
    let pinned = approved.iter().map(|one| (&one.row, &one.version));
    held.under.iter().all(|one| Some(*one) == grant)
        && (basis.is_direct_owner() || grant.is_none_or(|one| held.under.contains(&one)))
        && !approved.is_empty()
        && rows.iter().map(|(row, version)| (row, version)).eq(pinned)
}

/// One thing of ours that the balance pays for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Owed {
    /// What tells it from every other: its effect.
    pub effect: String,
    pub charge: Charge,
    /// What it may cost while nobody looks, where it runs or may be made.
    pub tail: Option<Tail>,
}

/// What one thing of ours takes of a quota.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Takes {
    pub vcpus: u32,
    pub slots: u32,
    /// Since when a count of the provider holds it; `None`: nobody knows that one does.
    pub since: Option<Moment>,
}

/// Everything of this vault that is under way or was left behind.
#[derive(Clone, Debug, Default)]
pub struct UnderWay<'a> {
    pub boxes: Vec<&'a BoxUsageRow>,
    /// Every attempt but the one that asks: its own round is no debt of it.
    pub permits: Vec<&'a PermitRow>,
    pub unknown: Vec<&'a UnknownRow>,
    /// The volumes the balance pays for that no hold covers, each with the most that what made it bills in an hour: it
    /// bills no more by itself. `None`: nobody knows.
    pub retained: Vec<(&'a VolumeUsageRow, Option<u64>)>,
}

/// What a box of this offer may cost while nobody looks, above its hold.
pub fn tail_of(offer: &ComputeOffer, now: Moment) -> Tail {
    Tail {
        peak_per_hour: offer.facts.peak_per_hour,
        exposed_ms: offer.ends_at.0.saturating_sub(now.0),
        covered: offer.maximum,
    }
}

fn held(bound: u64) -> Charge {
    Charge::Held {
        kind: Kind::Own,
        bound,
    }
}

impl UnderWay<'_> {
    /// Chosen or asked for, and no box stands for it yet: the issuer may be reserving it now.
    fn coming(&self, domain: &Id) -> impl Iterator<Item = (&Id, &ComputeOffer)> {
        let made: BTreeSet<Id> = self.boxes.iter().map(|one| one.effect).collect();
        let held = self.permits.iter().filter(|one| {
            let held = matches!(
                one.phase,
                AttemptPhase::Issuing | AttemptPhase::Requested | AttemptPhase::Doubt
            );
            (held || permit::is_unsettled(one)) && one.domains.contains(domain)
        });
        held.filter_map(|one| Some((one.effect.as_ref()?, one.plan.as_ref()?)))
            .filter(move |(effect, _)| !made.contains(effect))
    }

    /// Everything the balance pays for that is not surely in a reading of it yet.
    pub fn owed(&self, balance: &Id, now: Moment) -> Vec<Owed> {
        let boxes = self.boxes.iter();
        let boxes = boxes.filter(|one| one.billing_domain == *balance);
        let of_box = |one: &&BoxUsageRow| {
            let (charge, tail) = match one.closed {
                Some(Closed::Returned { .. }) => return None,
                Some(Closed::Charged { at, amount } | Closed::Disputed { at, amount, .. }) => {
                    (Charge::Settled { at, amount }, None)
                }
                None => {
                    let tail = one.gone_at.is_none().then(|| Tail {
                        peak_per_hour: one.peak_per_hour,
                        exposed_ms: one.stop_by.0.saturating_sub(now.0),
                        covered: one.maximum,
                    });
                    (held(one.maximum), tail)
                }
            };
            let effect = one.effect.to_hex();
            Some(Owed {
                effect,
                charge,
                tail,
            })
        };
        let mut all: Vec<Owed> = boxes.filter_map(of_box).collect();
        all.extend(self.coming(balance).map(|(effect, offer)| Owed {
            effect: effect.to_hex(),
            charge: held(offer.maximum),
            tail: Some(tail_of(offer, now)),
        }));
        // What nobody here made costs what nobody here knows; what was kept of ours, no more than what made it.
        let strange = self.unknown.iter();
        let strange = strange
            .filter(|one| one.billing_domain == *balance)
            .map(|one| (&one.resource, None));
        let kept = self
            .retained
            .iter()
            .map(|(one, peak)| (&one.resource, *peak));
        let beside = |(it, peak): (&ResourceRef, Option<u64>)| Owed {
            effect: format!("{:?}/{}/{}", it.kind, it.id, it.incarnation),
            charge: Charge::Unreadable {
                kind: match it.kind {
                    ResourceKind::Box => Kind::Independent,
                    _ => Kind::Retained,
                },
                // What it bills up to the reading is in it; what comes after is its tail.
                cap: peak.map(|_| 0),
            },
            tail: peak.map(|peak_per_hour| Tail {
                peak_per_hour,
                exposed_ms: u64::MAX,
                covered: 0,
            }),
        };
        all.extend(strange.chain(kept).map(beside));
        all
    }

    /// What everything of ours takes of a quota, whichever balance pays for it.
    pub fn takes(&self, quota: &Id) -> Vec<Takes> {
        let run = |one: &&&BoxUsageRow| {
            one.quota_domain == *quota && one.gone_at.is_none() && one.closed.is_none()
        };
        let boxes = self.boxes.iter().filter(run).map(|one| Takes {
            vcpus: one.vcpus,
            slots: one.slots,
            since: one.resource.as_ref().map(|_| one.made_at),
        });
        let coming = self.coming(quota).map(|(_, offer)| Takes {
            vcpus: offer.facts.vcpus,
            slots: offer.facts.slots,
            since: None,
        });
        boxes.chain(coming).collect()
    }
}

/// The tranches of one chain, each with its policy, and the last whole reading of their balance.
#[derive(Clone, Debug)]
pub struct Purse<'a> {
    pub tranches: Vec<(&'a CreditBucketRow, &'a FundingPolicyRow)>,
    pub reading: Option<&'a BucketSnapshotRow>,
    pub owed: Vec<Owed>,
    /// The last reading of every balance that shares the quota of the account.
    pub counts: Vec<&'a BucketSnapshotRow>,
    pub takes: Vec<Takes>,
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
    /// For how long a cost may go unseen.
    pub unseen_ms: u64,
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
    })
}

fn part(name: &Name) -> &str {
    name.as_str().rsplit('.').next().unwrap_or_default()
}

impl Purse<'_> {
    /// The policy that is strictest in each bound: a balance is held to all of them.
    fn strictest(&self, of: impl Fn(&FundingPolicyRow) -> u64, least: bool) -> u64 {
        let all = self.tranches.iter().map(|(_, policy)| of(policy));
        if least { all.min() } else { all.max() }.unwrap_or(0)
    }

    fn attested(&self) -> bool {
        let mut all = self.tranches.iter();
        all.all(|(bucket, _)| bucket.meter == MeterSource::Attested)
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
        if reading.through > reading.as_of {
            return Err(blocked(words::STALE_READING));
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
        (through, now): (Moment, Moment),
    ) -> Result<Tranche, Blocked> {
        let open = bucket.opens_at <= now && now < bucket.closes_at;
        let mut has = bucket.granted;
        let mut ends_at = bucket.closes_at;
        // A reading says nothing of a tranche that is over, or not open yet: it has nothing.
        if open && bucket.meter != MeterSource::Attested {
            // One from before the tranche opened tells of the tranche before it.
            if through < bucket.opens_at {
                return Err(blocked(words::STALE_READING));
            }
            let unit = bucket.pay.as_ref().map(|pay| &pay.unit);
            let funds = self.reading.iter().flat_map(|one| &one.observed);
            let of_unit: Vec<_> = funds.filter(|fund| Some(&fund.unit) == unit).collect();
            let order = bucket.drain_order;
            let mut named = of_unit.iter().filter(|fund| fund.drain_order == order);
            let fund = match (named.next(), named.next()) {
                (Some(fund), None) => fund,
                // One tranche and one reading of it: there is nothing to take it for.
                _ if self.tranches.len() == 1 && of_unit.len() == 1 => &of_unit[0],
                _ => return Err(blocked(words::PARTIAL_READING)),
            };
            let remaining = fund.remaining;
            has = remaining.ok_or_else(|| blocked(words::PARTIAL_READING))?;
            ends_at = ends_at.min(fund.ends_at.unwrap_or(ends_at));
        }
        if !open || now >= ends_at {
            has = 0;
        }
        // Where there is but one, its floor is that of the whole.
        let floor = [0, policy.stop_new_floor][usize::from(self.tranches.len() > 1)];
        Ok(
            made!(Tranche: bucket => bucket period, policy => margin_ms; has, floor, ends_at,
            order: bucket.drain_order, sku: bucket.sku_policy.clone()),
        )
    }

    /// The balance as it stands, or why nobody can say.
    pub fn standing(&self, now: Moment) -> Result<Standing, Blocked> {
        let (as_of, through) = self.reading(now)?;
        let lag = now.0.checked_sub(through.0);
        let lag = lag.ok_or_else(|| blocked(words::STALE_READING))?;
        let most = self.strictest(|p| p.max_lag_ms, true);
        let age = self.strictest(|p| p.max_age_ms, true);
        if lag > most && !self.attested() {
            return Err(short(words::STALE_READING, lag, most));
        }
        let all = self.tranches.iter();
        let all = all.map(|(bucket, policy)| self.tranche(bucket, policy, (through, now)));
        let mut chain = all.collect::<Result<Vec<_>, _>>()?;
        chain.sort_by_key(|tranche| tranche.order);
        let stop_new = self.strictest(|p| p.stop_new_floor, false);
        let entries = self.owed.iter().map(|one| (&*one.effect, one.charge));
        let entries: Vec<_> = entries.collect();
        let stmt = fold::statement((as_of, through), &entries, age, now).map_err(denied)?;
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
        Ok(Standing {
            chain,
            debits: debits.ok_or_else(|| blocked(words::UNPRICED))?,
            posted: stmt.spent,
            stop_new,
            end_all: self.strictest(|p| p.end_all_floor, false),
            unseen_ms: unseen,
            as_of,
            through,
        })
    }

    /// What speaks against drawing credit here at all. That it can cost no money is said by a reading that is current,
    /// or by the Owner where he vouches for the whole balance; silence is no such word.
    fn cost_risk(&self, now: Moment) -> Option<Blocked> {
        if self.is_cash() {
            return None;
        }
        let all = |of: fn(&CreditBucketRow) -> bool| self.tranches.iter().all(|(b, _)| of(b));
        if let Some(reading) = self.reading {
            if reading.cash != CashRisk::Impossible {
                return Some(blocked(words::CASH_POSSIBLE));
            }
            if reading.auto_top_up != Switch::Off {
                return Some(blocked(words::AUTO_TOP_UP));
            }
            let age = now.0.checked_sub(reading.as_of.0);
            if age.is_some_and(|age| age <= self.strictest(|p| p.max_age_ms, true)) {
                return None;
            }
        }
        let vouched = self.attested();
        if !vouched || !all(|b| b.owner_attests.no_card_on_file) {
            return Some(blocked(words::CASH_POSSIBLE));
        }
        (!all(|b| b.owner_attests.auto_top_up_off)).then(|| blocked(words::AUTO_TOP_UP))
    }

    /// Whether the quota holds as much again. What the provider counts and what it cannot have counted yet are two
    /// things and add up; where its count is below all that is ours, ours holds.
    fn quota_fits(&self, vcpus: u32, slots: u32) -> Result<(), Blocked> {
        let counts = self.counts.iter();
        for (reading, quota) in counts.flat_map(|r| r.quota.iter().map(move |q| (r, q))) {
            let of = |one: &Takes| match part(&quota.name) {
                "vcpus" => u64::from(one.vcpus),
                "slots" => u64::from(one.slots),
                _ => 0,
            };
            let asked = Takes {
                vcpus,
                slots,
                since: None,
            };
            let sum = |unseen: bool| {
                let counted =
                    |one: &&Takes| unseen && one.since.is_some_and(|at| at <= reading.as_of);
                let these = self.takes.iter().filter(|one| !counted(one));
                these.map(of).fold(0, u64::saturating_add)
            };
            let used = quota.used.saturating_add(sum(true)).max(sum(false));
            let used = used.saturating_add(of(&asked));
            if of(&asked) > 0 && used > quota.limit {
                return Err(short(words::QUOTA_EXHAUSTED, used, quota.limit));
            }
        }
        Ok(())
    }

    /// The tranche a draw reaches first, by its bucket and period.
    pub fn reaches(&self, reached: &Reached) -> Option<(Id, Id)> {
        let mut orders: Vec<_> = self.tranches.iter().map(|(one, _)| one).collect();
        orders.sort_by_key(|one| one.drain_order);
        let one = orders.get(reached.marginal)?;
        Some((one.bucket, one.period))
    }

    /// What may happen on the balance now. Every lease on it ends when it nears the floor that ends all, when it may
    /// cost money, or when the last of it is about to run out; nothing new starts on one nobody can vouch for.
    pub fn status(&self, now: Moment) -> (DomainStatus, Option<Blocked>) {
        let end = |why: Blocked| (DomainStatus::EndAll, Some(why));
        if let Some(reading) = self.reading.filter(|_| !self.is_cash()) {
            let word = [words::BILLING_OFF, words::UNCOVERED_COST];
            let ends = |flag: &&Name| word.iter().any(|w| part(w) == part(flag));
            if let Some(flag) = reading.flags.iter().find(ends) {
                return end(blocked(flag.clone()));
            }
            if reading.cash == CashRisk::Possible {
                return end(blocked(words::CASH_POSSIBLE));
            }
        }
        let (standing, doubt) = match self.standing(now) {
            Ok(standing) => (standing, None),
            Err(why) => {
                // What has no price starts nothing new, and still hides no floor from what runs.
                let mut priced = self.clone();
                let known =
                    |one: &Owed| !matches!(one.charge, Charge::Unreadable { cap: None, .. });
                priced.owed.retain(known);
                match priced.standing(now) {
                    Ok(standing) => (standing, Some(why)),
                    Err(_) => return (DomainStatus::StopNew, Some(why)),
                }
            }
        };
        let has: i128 = standing.chain.iter().map(|t| i128::from(t.has)).sum();
        let (room, floor) = (standing.headroom(), i128::from(standing.end_all));
        let left = u64::try_from(room).unwrap_or(0);
        if room < floor || has - i128::from(standing.posted) <= floor {
            return end(short(words::END_ALL, standing.end_all, left));
        }
        let to_end = self.strictest(|p| p.teardown_ms_max.saturating_add(p.skew_ms), false);
        let last = standing.chain.iter().filter(|t| t.has > 0);
        let last = last.map(|t| t.ends_at).max();
        if last.is_some_and(|last| now.0.saturating_add(to_end) >= last.0) {
            return end(blocked(words::EXPIRING));
        }
        let stop = |why: Blocked| (DomainStatus::StopNew, Some(why));
        if let Some(why) = doubt.or_else(|| self.cost_risk(now)) {
            return stop(why);
        }
        let mut quotas = self.counts.iter().flat_map(|r| &r.quota);
        if let Some(quota) = quotas.find(|quota| quota.used >= quota.limit) {
            return stop(short(words::QUOTA_EXHAUSTED, quota.used, quota.limit));
        }
        if room <= i128::from(standing.stop_new) {
            return stop(short(words::STOP_NEW, standing.stop_new, left));
        }
        (DomainStatus::Open, None)
    }

    /// Whether this exact offer may be drawn here now, and what it reaches. What it leaves is kept for `keep_ms` after
    /// its end, and credit pays for that too. The line of the core decides after it.
    pub fn admit(
        &self,
        offer: &ComputeOffer,
        keep_ms: u64,
        now: Moment,
    ) -> Result<(Standing, Reached), Blocked> {
        if self.tranches.iter().any(|(_, policy)| !policy.enabled) {
            return Err(blocked(words::ACCOUNT_OFF));
        }
        if !self.is_cash() && offer.cash != CashRisk::Impossible {
            return Err(blocked(words::CASH_POSSIBLE));
        }
        if let (DomainStatus::StopNew | DomainStatus::EndAll, Some(why)) = self.status(now) {
            return Err(why);
        }
        let standing = self.standing(now)?;
        at_most(
            words::CAP_REACHED,
            offer.maximum,
            self.strictest(|p| p.per_act_max, true),
        )?;
        let span = offer.ends_at.0.saturating_sub(now.0);
        at_most(
            words::DEADLINE,
            span,
            self.strictest(|p| p.max_span_ms, true),
        )?;
        self.quota_fits(offer.facts.vcpus, offer.facts.slots)?;
        let kept_until = offer.ends_at.0.checked_add(keep_ms).map(Moment);
        let beside = chain::margin(&[tail_of(offer, now)], standing.unseen_ms);
        let asked = Draw {
            amount: offer.maximum,
            beside: beside.ok_or_else(|| blocked(words::UNPRICED))?,
            class: &offer.class,
            until: kept_until.ok_or_else(|| blocked(words::EXPIRING))?,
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
