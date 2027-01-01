//! Everything a choice rests on, read once: what the Owner enrolled, what the meters said and what is under way. A
//! pass of the loop writes into it as it goes, so that the second order it places sees what the first one took.

use super::{Cut, Entry};
use crate::forms::rent::ResourceKind;
use crate::forms::seen::Blocked;
use crate::forms::stored::{self, Kept};
use crate::forms::{
    AccountRow, AttemptKey, AttemptPhase, BoxUsageRow, BucketSnapshotRow, ComputeSpec,
    CreditBucketRow, DomainRow, FundingPolicyRow, PermitRow, RouteRow, UnknownRow, VolumeUsageRow,
};
use crate::ledger::{self, Purse};
use crate::{leak, permit};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Expected, Row, RowKey};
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
    boxes: Vec<(Row, BoxUsageRow)>,
    unknown: Vec<UnknownRow>,
    volumes: Vec<VolumeUsageRow>,
    domains: BTreeMap<Id, (Row, DomainRow)>,
    permits: Vec<(Row, PermitRow)>,
    changed_domains: BTreeSet<Id>,
    changed_permits: BTreeSet<AttemptKey>,
    changed_boxes: BTreeSet<Id>,
    /// The routes of attempts that may go another way after all.
    dropped_routes: Vec<(RowKey, Id)>,
    new_routes: Vec<RouteRow>,
}

fn forms<T>(rows: Vec<(Row, T)>) -> Vec<T> {
    rows.into_iter().map(|(_, form)| form).collect()
}

impl Book {
    /// Every row: a balance is drawn from more than one place, and one that is read in part looks fuller than it is.
    /// What is enrolled for a place is told apart by [`Book::chains`]; no row of another place is ever answered.
    pub fn read(entry: &Entry<'_>) -> Book {
        let cut = Cut::All;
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
            boxes: entry.all(&[], cut),
            unknown: forms(entry.all(&[], cut)),
            volumes: forms(entry.all(&[], cut)),
            domains: domains.map(|(row, one)| (one.domain, (row, one))).collect(),
            permits: entry.all(&[], cut),
            changed_domains: BTreeSet::new(),
            changed_permits: BTreeSet::new(),
            changed_boxes: BTreeSet::new(),
            dropped_routes: Vec::new(),
            new_routes: Vec::new(),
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
        self.chains_where(|row| place.is_inside(&row.place), now)
    }

    /// Every chain that draws on the balance, wherever it is enrolled.
    pub fn chains_on(&self, balance: &Id, now: Moment) -> Vec<Chain<'_>> {
        let mut all = self.chains_where(|_| true, now);
        all.retain(|chain| chain.account.billing_domain == *balance);
        all
    }

    /// Every chain enrolled around the place or inside it.
    pub fn chains_in_reach(&self, place: &Place, now: Moment) -> Vec<Chain<'_>> {
        let near = |row: &Row| place.is_inside(&row.place) || row.place.is_inside(place);
        self.chains_where(near, now)
    }

    fn chains_where(&self, enrolled: impl Fn(&Row) -> bool, now: Moment) -> Vec<Chain<'_>> {
        let mut found: BTreeMap<(Name, Id, Id), Chain<'_>> = BTreeMap::new();
        let here = self
            .buckets
            .iter()
            .filter(|(row, bucket)| enrolled(row) && bucket.pay.is_some());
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
        let boxes: Vec<BoxUsageRow> = self.boxes.iter().map(|(_, one)| one.clone()).collect();
        Purse {
            tranches: chain.tranches.clone(),
            reading: self.readings.get(balance),
            owed: ledger::owed(balance, &boxes, &permits, &self.unknown, now, but),
        }
    }

    /// How many boxes the account holds, or is about to. `but`: the attempt that asks.
    pub fn open_of(&self, account: &AccountRow, but: Option<&PermitRow>) -> u32 {
        let same =
            |provider: &Name, id: &Id| *provider == account.provider && *id == account.account;
        let mut made: BTreeSet<Id> = self
            .boxes
            .iter()
            .map(|(_, one)| one)
            .filter(|one| one.gone_at.is_none() && one.closed.is_none())
            .filter(|one| same(&one.provider, &one.account))
            .map(|one| one.effect)
            .collect();
        made.extend(self.permits.iter().filter_map(|(_, one)| {
            let offer = one.plan.as_ref()?;
            if but.is_some_and(|but| but.key == one.key) {
                return None;
            }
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

    pub fn boxes(&self) -> impl Iterator<Item = &BoxUsageRow> {
        self.boxes.iter().map(|(_, one)| one)
    }

    pub fn buckets(&self) -> impl Iterator<Item = &CreditBucketRow> {
        self.buckets.iter().map(|(_, one)| one)
    }

    pub fn domains(&self) -> impl Iterator<Item = &DomainRow> {
        self.domains.values().map(|(_, one)| one)
    }

    pub fn reading(&self, balance: &Id) -> Option<&BucketSnapshotRow> {
        self.readings.get(balance)
    }

    /// A reading that is being written: what is worked out after it rests on it.
    pub fn put_reading(&mut self, new: BucketSnapshotRow) {
        self.readings.insert(new.billing_domain, new);
    }

    /// Whether the volumes of a piece of work may grow as far as it says, beside all that the storage of the account
    /// holds and all that others under way may still write. What is under way counts in full until it is over.
    pub fn stores(
        &self,
        account: &AccountRow,
        spec: &ComputeSpec,
        but: Option<&PermitRow>,
    ) -> Result<(), Blocked> {
        let domain = account.storage_domain;
        let volumes = self
            .volumes
            .iter()
            .filter(|one| one.storage_domain == domain);
        let strange = self
            .unknown
            .iter()
            .filter(|one| one.storage_domain == domain && one.resource.kind != ResourceKind::Box);
        let peaks = volumes
            .map(|one| one.peak_bytes)
            .chain(strange.map(|one| one.bytes));
        let pending = self.pending_but(&domain, but);
        leak::storage_fits(
            peaks,
            pending,
            leak::growth(spec),
            self.storage_cap(account),
        )
    }

    /// What everything under way may still write to what is stored there.
    pub fn pending_in(&self, domain: &Id) -> u64 {
        self.pending_but(domain, None)
    }

    fn pending_but(&self, domain: &Id, but: Option<&PermitRow>) -> u64 {
        let others = self.permits.iter().map(|(_, one)| one).filter(|one| {
            let asks = but.is_some_and(|but| but.key == one.key);
            let under_way = one.phase == AttemptPhase::Issuing || permit::may_stand(one.phase);
            let offer = one.plan.as_ref().filter(|_| !asks && under_way);
            let drawn = offer.and_then(|offer| self.account(&offer.provider, &offer.account));
            drawn.is_some_and(|drawn| drawn.storage_domain == *domain)
        });
        let pending = others.map(|one| leak::growth(&one.work.spec));
        pending.fold(0u64, u64::saturating_add)
    }

    /// The strictest cap on storage among the policies of the account.
    pub fn storage_cap(&self, account: &AccountRow) -> u64 {
        let of_it = self
            .buckets()
            .filter(|one| (&one.provider, &one.account) == (&account.provider, &account.account));
        let caps = of_it.filter_map(|bucket| {
            let policy = self.policies.iter().map(|(_, policy)| policy);
            let mut policy = policy.filter(|policy| policy.row_key() == bucket.policy.row);
            policy.next().map(|policy| policy.volume_cap_bytes)
        });
        caps.min().unwrap_or(0)
    }

    /// What one create may have made.
    pub fn made_by(&self, effect: &Id) -> Option<&BoxUsageRow> {
        let mut made = self.boxes.iter().map(|(_, one)| one);
        made.find(|one| one.effect == *effect)
    }

    pub fn put_box(&mut self, new: BoxUsageRow) {
        let same = |one: &&mut (Row, BoxUsageRow)| one.1.create_key == new.create_key;
        if let Some((_, one)) = self.boxes.iter_mut().find(same) {
            self.changed_boxes.insert(new.create_key);
            *one = new;
        }
    }

    /// The attempt may go another way: nothing stands where it went.
    pub fn drop_route(&mut self, entry: &Entry<'_>, key: &AttemptKey) {
        let at = stored::route(key);
        let route = entry.find::<RouteRow>(&at, Cut::All);
        self.dropped_routes
            .extend(route.map(|(row, _)| (at, row.version())));
    }

    pub fn put_route(&mut self, new: RouteRow) {
        self.new_routes.push(new);
    }

    pub fn permit(&self, key: &AttemptKey) -> Option<&PermitRow> {
        self.permits()
            .map(|(_, one)| one)
            .find(|one| one.key == *key)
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
        let boxes = self.boxes.iter();
        for (row, new) in boxes.filter(|(_, one)| self.changed_boxes.contains(&one.create_key)) {
            batch = batch.and(new.over(row.place, Some(row)));
        }
        for (at, version) in &self.dropped_routes {
            let is = Expected::Version(*version);
            batch = batch.expect(at.clone(), is).delete(at.clone());
        }
        for new in &self.new_routes {
            batch = batch.and(new.over(new.key.place, None));
        }
        batch
    }
}
