//! Everything a choice rests on, read once: what the Owner enrolled, what the meters said and what is under way. A
//! pass of the loop writes into it as it goes, so that the second order it places sees what the first one took.

use super::{Cut, Entry};
use crate::forms::stored::Kept;
use crate::forms::{
    AccountRow, AttemptKey, AttemptPhase, BoxUsageRow, BucketSnapshotRow, CreditBucketRow,
    DomainRow, FundingPolicyRow, PermitRow, UnknownRow,
};
use crate::ledger::{self, Purse};
use crate::permit;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Row};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

/// The tranches of one balance as one account draws them: one line, one chain.
pub(super) struct Chain<'a> {
    pub account: &'a AccountRow,
    /// In the order they are drawn.
    pub tranches: Vec<(&'a CreditBucketRow, &'a FundingPolicyRow)>,
}

pub(super) struct Book {
    pub accounts: Vec<(Row, AccountRow)>,
    buckets: Vec<(Row, CreditBucketRow)>,
    policies: Vec<(Row, FundingPolicyRow)>,
    /// The last reading of each balance.
    readings: BTreeMap<Id, BucketSnapshotRow>,
    boxes: Vec<BoxUsageRow>,
    unknown: Vec<UnknownRow>,
    domains: BTreeMap<Id, (Row, DomainRow)>,
    permits: Vec<(Row, PermitRow)>,
    changed_domains: BTreeSet<Id>,
    changed_permits: BTreeSet<AttemptKey>,
}

fn forms<T>(rows: Vec<(Row, T)>) -> Vec<T> {
    rows.into_iter().map(|(_, form)| form).collect()
}

impl Book {
    /// What holds at `place`, and for a job of the whole vault every row.
    pub fn read(entry: &Entry<'_>, place: &Place) -> Book {
        let cut = if entry.own() {
            Cut::Inside
        } else {
            Cut::Around(place)
        };
        // A later key is a later reading: the last one of a balance is what is known of it.
        let mut readings = BTreeMap::new();
        for (_, one) in entry.all::<BucketSnapshotRow>(&[], cut) {
            readings.insert(one.billing_domain, one);
        }
        let domains = entry.all::<DomainRow>(&[], cut).into_iter();
        Book {
            accounts: entry.all(&[], cut),
            buckets: entry.all(&[], cut),
            policies: entry.all(&[], cut),
            readings,
            boxes: forms(entry.all(&[], cut)),
            unknown: forms(entry.all(&[], cut)),
            domains: domains.map(|(row, one)| (one.domain, (row, one))).collect(),
            permits: entry.all(&[], Cut::Inside),
            changed_domains: BTreeSet::new(),
            changed_permits: BTreeSet::new(),
        }
    }

    pub fn permits(&self) -> impl Iterator<Item = &(Row, PermitRow)> {
        self.permits.iter()
    }

    pub fn account(&self, provider: &Name, account: &Id) -> Option<&AccountRow> {
        let same =
            |one: &&(Row, AccountRow)| one.1.provider == *provider && one.1.account == *account;
        self.accounts.iter().find(same).map(|(_, one)| one)
    }

    /// Every chain that is enrolled around the place, with the policy each tranche is held to.
    pub fn chains(&self, place: &Place, now: Moment) -> Vec<Chain<'_>> {
        let mut found: BTreeMap<(Name, Id, Id), Chain<'_>> = BTreeMap::new();
        let here = self
            .buckets
            .iter()
            .filter(|(row, bucket)| place.is_inside(&row.place) && bucket.pay.is_some());
        for (_, bucket) in here {
            let policy = self.policies.iter().map(|(_, policy)| policy);
            let policy = policy
                .filter(|policy| policy.row_key() == bucket.policy.row)
                .last();
            let account = self.account(&bucket.provider, &bucket.account);
            let (Some(policy), Some(account)) = (policy, account) else {
                continue;
            };
            if account.billing_domain != bucket.billing_domain {
                continue;
            }
            let of = (bucket.provider.clone(), bucket.account, bucket.chain);
            let chain = found.entry(of).or_insert_with(|| Chain {
                account,
                tranches: Vec::new(),
            });
            chain.tranches.push((bucket, policy));
        }
        let mut chains: Vec<Chain<'_>> = found.into_values().collect();
        for chain in &mut chains {
            // Of the periods of one tranche, the one that is open; where none is, the last one, which has nothing.
            let open = |one: &CreditBucketRow| one.opens_at <= now && now < one.closes_at;
            let order =
                |one: &CreditBucketRow| (one.drain_order, !open(one), Reverse(one.closes_at));
            chain.tranches.sort_by_key(|(bucket, _)| order(bucket));
            chain
                .tranches
                .dedup_by_key(|(bucket, _)| bucket.drain_order);
        }
        chains
    }

    /// What may be drawn through the chain now. `but`: the attempt that asks.
    pub fn purse<'a>(
        &'a self,
        chain: &Chain<'a>,
        now: Moment,
        but: Option<&PermitRow>,
    ) -> Purse<'a> {
        let balance = &chain.account.billing_domain;
        let permits: Vec<PermitRow> = self.permits.iter().map(|(_, one)| one.clone()).collect();
        Purse {
            tranches: chain.tranches.clone(),
            reading: self.readings.get(balance),
            owed: ledger::owed(balance, &self.boxes, &permits, &self.unknown, now, but),
        }
    }

    /// How many boxes the account holds, or is about to.
    pub fn open_of(&self, account: &AccountRow) -> u32 {
        let same =
            |provider: &Name, id: &Id| *provider == account.provider && *id == account.account;
        let mut made: BTreeSet<Id> = self
            .boxes
            .iter()
            .filter(|one| one.gone_at.is_none() && one.closed.is_none())
            .filter(|one| same(&one.provider, &one.account))
            .map(|one| one.effect)
            .collect();
        made.extend(self.permits.iter().filter_map(|(_, one)| {
            let offer = one.plan.as_ref()?;
            let coming = matches!(one.phase, AttemptPhase::Issuing | AttemptPhase::Requested);
            (coming && same(&offer.provider, &offer.account)).then_some(one.effect)?
        }));
        u32::try_from(made.len()).unwrap_or(u32::MAX)
    }

    pub fn domain(&self, domain: &Id) -> Option<&DomainRow> {
        self.domains.get(domain).map(|(_, one)| one)
    }

    pub fn put_domain(&mut self, new: DomainRow) {
        let id = new.domain;
        if let Some((_, one)) = self.domains.get_mut(&id) {
            *one = new;
            self.changed_domains.insert(id);
        }
    }

    /// Takes the attempt's lock off everything it holds one on.
    pub fn unlock(&mut self, by: &AttemptKey) {
        let held = self
            .domains
            .values()
            .filter_map(|(_, one)| permit::unlock(one, by));
        for freed in held.collect::<Vec<_>>() {
            self.put_domain(freed);
        }
    }

    pub fn put_permit(&mut self, new: PermitRow) {
        if let Some((_, one)) = self.permits.iter_mut().find(|(_, one)| one.key == new.key) {
            self.changed_permits.insert(new.key);
            *one = new;
        }
    }

    /// Every changed row, each once and over the version that was read: a pass whose ground moved writes nothing.
    pub fn writes(&self) -> Batch {
        let mut batch = Batch::new();
        for id in &self.changed_domains {
            let (row, new) = &self.domains[id];
            batch = batch.and(new.over(row.place, Some(row)));
        }
        let changed = self
            .permits
            .iter()
            .filter(|(_, one)| self.changed_permits.contains(&one.key));
        for (row, new) in changed {
            batch = batch.and(new.over(row.place, Some(row)));
        }
        batch
    }
}
