//! Everything a choice rests on, read once: what the Owner enrolled, what the meters said and what is under way. A
//! pass of the loop writes into it as it goes, so that the second order it places sees what the first one took.

use super::{Cut, Entry};
use crate::forms::rent::{ComputeOffer, ResourceKind};
use crate::forms::seen::Blocked;
use crate::forms::stored::{self, Kept};
use crate::forms::{
    AccountRow, AttemptKey, AttemptPhase, BoxUsageRow, BucketSnapshotRow, ComputeSpec,
    CreditBucketRow, DomainRow, FundingPolicyRow, MeterFailRow, OfAccount, PermitRow, Revision,
    RouteRow, UnknownRow, VolumePhase, VolumeUsageRow,
};
use crate::leak::Stored;
use crate::ledger::{Purse, UnderWay};
use crate::names::words;
use crate::spec::blocked;
use crate::{leak, permit};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Row, RowKey};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

/// The tranches of one balance as one account draws them: one line, one chain.
pub(super) struct Chain<'a> {
    pub account: &'a AccountRow,
    /// In the order they are drawn.
    pub tranches: Vec<(&'a CreditBucketRow, &'a FundingPolicyRow)>,
}

/// The tranche an offer was made on, with its chain and its policy.
pub(super) fn drawn_on<'a, 'b>(
    chains: &'b [Chain<'a>],
    offer: &ComputeOffer,
) -> Option<(&'b Chain<'a>, &'a CreditBucketRow, &'a FundingPolicyRow)> {
    let all = chains.iter();
    let mut all = all.flat_map(|chain| chain.tranches.iter().map(move |one| (chain, one.0, one.1)));
    all.find(|(_, one, _)| Some((one.bucket, one.period)) == offer.bucket)
}

/// The rows of one kind, as they were read and as the pass leaves them.
pub(super) struct Rows<T> {
    all: Vec<(Row, T)>,
    changed: BTreeSet<RowKey>,
}

impl<T: Kept> Rows<T> {
    fn read(entry: &Entry<'_>) -> Rows<T> {
        let (all, changed) = (entry.all(&[], Cut::All), BTreeSet::new());
        Rows { all, changed }
    }

    /// Each with the row it was read from.
    pub fn rows(&self) -> impl Iterator<Item = &(Row, T)> {
        self.all.iter()
    }

    pub fn iter(&self) -> impl Iterator<Item = &T> {
        self.all.iter().map(|(_, one)| one)
    }

    /// Takes the place of the one that stands under its key; where none does, nothing is written.
    pub fn put(&mut self, new: T) {
        let key = new.row_key();
        if let Some((_, one)) = self.all.iter_mut().find(|(_, one)| one.row_key() == key) {
            *one = new;
            self.changed.insert(key);
        }
    }

    /// Every changed row, each once and over the version that was read.
    fn writes(&self, batch: Batch) -> Batch {
        let changed = self
            .rows()
            .filter(|(_, one)| self.changed.contains(&one.row_key()));
        changed.fold(batch, |batch, (row, new)| batch.and(new.again(row)))
    }
}

/// Every row: a balance is drawn from more than one place, and one that is read in part looks fuller than it is. What
/// is enrolled for a place is told apart by [`Book::chains`]; no row of another place is ever answered.
pub(super) struct Book {
    pub accounts: Rows<AccountRow>,
    pub buckets: Rows<CreditBucketRow>,
    policies: Rows<FundingPolicyRow>,
    /// The last reading of each balance.
    readings: BTreeMap<Id, BucketSnapshotRow>,
    /// How the reading of each account goes.
    meters: Vec<MeterFailRow>,
    pub boxes: Rows<BoxUsageRow>,
    unknown: Vec<UnknownRow>,
    volumes: Vec<VolumeUsageRow>,
    pub domains: Rows<DomainRow>,
    pub permits: Rows<PermitRow>,
    beside: Batch,
}

fn forms<T: Kept>(entry: &Entry<'_>) -> Vec<T> {
    let rows = entry.all(&[], Cut::All).into_iter();
    rows.map(|(_, form)| form).collect()
}

fn sum(all: impl Iterator<Item = u64>) -> u64 {
    all.fold(0, u64::saturating_add)
}

impl Book {
    pub fn read(entry: &Entry<'_>) -> Book {
        // A later key is a later reading: the last one of a balance is what is known of it.
        let readings = forms::<BucketSnapshotRow>(entry).into_iter();
        Book {
            accounts: Rows::read(entry),
            buckets: Rows::read(entry),
            policies: Rows::read(entry),
            readings: readings.map(|one| (one.billing_domain, one)).collect(),
            meters: forms(entry),
            boxes: Rows::read(entry),
            unknown: forms(entry),
            volumes: forms(entry),
            domains: Rows::read(entry),
            permits: Rows::read(entry),
            beside: Batch::new(),
        }
    }

    pub fn account(&self, at: (&Name, &Id)) -> Option<&AccountRow> {
        self.accounts.iter().find(|one| one.at() == at)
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
        let here = self.buckets.rows().filter(|(row, _)| enrolled(row));
        for (_, bucket) in here.filter(|(_, bucket)| bucket.pay.is_some()) {
            let (policy, account) = (self.policy(bucket), self.account(bucket.at()));
            let (Some((_, policy)), Some(account)) = (policy, account) else {
                continue;
            };
            if account.billing_domain != bucket.billing_domain {
                continue;
            }
            let of = (bucket.provider.clone(), bucket.account, bucket.chain);
            let tranches = Vec::new();
            let chain = found.entry(of).or_insert(Chain { account, tranches });
            chain.tranches.push((bucket, policy));
        }
        let mut chains: Vec<Chain<'_>> = found.into_values().collect();
        for Chain { tranches, .. } in &mut chains {
            // Of the periods of one tranche, the one that is open; where none is, the last one, which has nothing.
            tranches.sort_by_key(|(one, _)| {
                let open = one.opens_at <= now && now < one.closes_at;
                (one.drain_order, !open, Reverse(one.closes_at))
            });
            tranches.dedup_by_key(|(bucket, _)| bucket.drain_order);
        }
        chains
    }

    /// The policy a bucket is drawn under.
    fn policy(&self, bucket: &CreditBucketRow) -> Option<&(Row, FundingPolicyRow)> {
        let mut all = self.policies.rows();
        all.find(|(_, policy)| policy.row_key() == bucket.policy.row)
    }

    /// What may be drawn through the chain now. `but`: the attempt that asks.
    pub fn purse<'a>(
        &'a self,
        chain: &Chain<'a>,
        now: Moment,
        but: Option<&PermitRow>,
    ) -> Purse<'a> {
        let (balance, quota) = (chain.account.billing_domain, chain.account.quota_domain);
        let retained = self.volumes.iter().filter_map(|one| {
            let account = self.account(one.at())?;
            let made = self.made(&one.resource.create_key);
            // What a box that stands made is under its hold.
            let apart = account.billing_domain == balance
                && one.phase != VolumePhase::Gone
                && made.is_none_or(|made| made.gone_at.is_some());
            apart.then(|| (one, made.map(|made| made.peak_per_hour)))
        });
        let others = |one: &&PermitRow| but.is_none_or(|but| but.key != one.key);
        let under_way = UnderWay {
            boxes: self.boxes.iter().collect(),
            permits: self.permits.iter().filter(others).collect(),
            unknown: self.unknown.iter().collect(),
            retained: retained.collect(),
        };
        let sharing = self.accounts.iter().filter(|one| one.quota_domain == quota);
        let sharing: BTreeSet<Id> = sharing.map(|one| one.billing_domain).collect();
        let counts = sharing.iter().filter_map(|one| self.readings.get(one));
        Purse {
            tranches: chain.tranches.clone(),
            reading: self.readings.get(&balance),
            owed: under_way.owed(&balance, now),
            counts: counts.collect(),
            takes: under_way.takes(&quota),
        }
    }

    /// What the Owner set that an offer is drawn under, each row at the version that stands: its account, its bucket
    /// and the policy of it.
    pub fn approved(&self, offer: &ComputeOffer) -> Option<Vec<Revision>> {
        let mut accounts = self.accounts.rows();
        let (at, account) = accounts.find(|(_, one)| one.at() == offer.at())?;
        let mut buckets = self.buckets.rows();
        let of_it = |one: &CreditBucketRow| Some((one.bucket, one.period)) == offer.bucket;
        let (bucket_at, bucket) = buckets.find(|(_, one)| of_it(one))?;
        let (policy_at, policy) = self.policy(bucket)?;
        let mut all = vec![
            account.rev(at),
            bucket.rev(bucket_at),
            policy.rev(policy_at),
        ];
        all.sort_by(|a, b| a.row.cmp(&b.row));
        Some(all)
    }

    /// How many boxes the account holds, or is about to. `but`: the attempt that asks.
    pub fn open_of(&self, account: &AccountRow, but: Option<&PermitRow>) -> u32 {
        let stands = |one: &&BoxUsageRow| one.gone_at.is_none() && one.closed.is_none();
        let made = self.boxes.iter().filter(stands);
        let made = made.filter(|one| one.at() == account.at());
        let coming = self.permits.iter().filter(|one| {
            matches!(one.phase, AttemptPhase::Issuing | AttemptPhase::Requested)
                && but.is_none_or(|but| but.key != one.key)
                && one
                    .plan
                    .as_ref()
                    .is_some_and(|one| one.at() == account.at())
        });
        let all: BTreeSet<Id> = made
            .map(|one| one.effect)
            .chain(coming.filter_map(|one| one.effect))
            .collect();
        u32::try_from(all.len()).unwrap_or(u32::MAX)
    }

    pub fn domain(&self, domain: &Id) -> Option<&DomainRow> {
        self.domains.iter().find(|one| one.domain == *domain)
    }

    /// Takes the attempt's lock off everything it holds one on.
    pub fn unlock(&mut self, by: &AttemptKey) {
        let held = self
            .domains
            .iter()
            .filter_map(|one| permit::unlock(one, by));
        for freed in held.collect::<Vec<_>>() {
            self.domains.put(freed);
        }
    }

    pub fn reading(&self, balance: &Id) -> Option<&BucketSnapshotRow> {
        self.readings.get(balance)
    }

    /// A reading that is being written: what is worked out after it rests on it.
    pub fn put_reading(&mut self, new: BucketSnapshotRow) {
        self.readings.insert(new.billing_domain, new);
    }

    /// Whether the volumes of a piece of work may be mounted, and grow as far as it says.
    pub fn stores(
        &self,
        account: &AccountRow,
        spec: &ComputeSpec,
        now: Moment,
        but: Option<&PermitRow>,
    ) -> Result<(), Blocked> {
        leak::mounts_fit(spec, account, self.volumes.iter())?;
        // One is written by one at a time, also by work that has not mounted it yet.
        let taken = self.under_way(but);
        let mut taken = taken.flat_map(|(one, _)| &one.work.spec.ext.volume_mounts);
        let mounts = &spec.ext.volume_mounts;
        if taken.any(|one| mounts.iter().any(|two| one.volume == two.volume)) {
            return Err(blocked(words::VOLUME_HELD));
        }
        let stored = self.stored(&account.storage_domain, now, but);
        stored.fits(leak::growth(spec))
    }

    /// Work that is under way mounts this volume, or is about to.
    pub fn mounts(&self, volume: &VolumeUsageRow) -> bool {
        self.under_way(None).any(|(one, at)| {
            let mut mounts = one.work.spec.ext.volume_mounts.iter();
            one.phase != AttemptPhase::AwaitInvoice
                && at.account == volume.account
                && mounts.any(|mount| leak::is_of(mount, volume))
        })
    }

    /// The attempts that may write to a volume now or soon, each with the account they are at.
    fn under_way(
        &self,
        but: Option<&PermitRow>,
    ) -> impl Iterator<Item = (&PermitRow, &AccountRow)> {
        let but = but.map(|one| one.key);
        let writes = move |one: &&PermitRow| {
            let now = one.phase == AttemptPhase::Issuing || permit::may_stand(one.phase);
            (now || permit::is_unsettled(one)) && but != Some(one.key)
        };
        let all = self.permits.iter().filter(writes);
        all.filter_map(|one| Some((one, self.account(one.plan.as_ref()?.at())?)))
    }

    /// What one storage domain holds and may come to hold, whichever of its accounts asks. `but`: the attempt that
    /// does.
    pub fn stored(&self, domain: &Id, now: Moment, but: Option<&PermitRow>) -> Stored {
        let accounts = self.accounts.iter();
        let accounts = accounts.filter(|one| one.storage_domain == *domain);
        let (mut cap, mut unknown) = (leak::STORAGE_BOUND, None);
        for account in accounts {
            let policies = self.policies_of(account);
            let caps = policies.iter().map(|one| one.volume_cap_bytes);
            cap = cap.min(caps.min().unwrap_or(0));
            let age = policies.iter().map(|one| one.max_age_ms).min();
            let read = self.meter(account.at());
            let read = read
                .filter(|one| one.failing.is_none())
                .and_then(|one| one.read_at);
            let fresh = read.is_some_and(|at| now.0.saturating_sub(at.0) <= age.unwrap_or(0));
            if !fresh {
                unknown = Some(blocked(words::STALE_READING));
            }
        }
        let volumes = self.volumes.iter();
        let volumes = volumes.filter(|one| one.storage_domain == *domain);
        let strange = self
            .unknown
            .iter()
            .filter(|one| one.storage_domain == *domain && one.resource.kind != ResourceKind::Box);
        let peaks = volumes.map(|one| one.peak_bytes);
        let pending = self.under_way(but);
        let pending = pending.filter(|(_, at)| at.storage_domain == *domain);
        // What ended since its account was listed wrote to it until then.
        let ended = self.boxes.iter().filter(|made| {
            let read = self.meter(made.at()).and_then(|one| one.read_at);
            made.storage_domain == *domain && made.gone_at.is_some_and(|gone| Some(gone) > read)
        });
        let ended = ended.filter_map(|made| self.permit(&made.key));
        let ended = ended.filter(|one| !self.under_way(but).any(|(other, _)| other.key == one.key));
        Stored {
            peaks: sum(peaks.chain(strange.map(|one| one.bytes))),
            pending: sum(pending.map(|(one, _)| leak::growth(&one.work.spec))),
            unseen: sum(ended.map(|one| leak::growth(&one.work.spec))),
            cap,
            unknown,
        }
    }

    /// The policies the buckets of an account are drawn under.
    fn policies_of(&self, account: &AccountRow) -> Vec<&FundingPolicyRow> {
        let of_it = self.buckets.iter().filter(|one| one.at() == account.at());
        let policies = of_it.filter_map(|one| self.policy(one));
        policies.map(|(_, policy)| policy).collect()
    }

    pub fn meter(&self, at: (&Name, &Id)) -> Option<&MeterFailRow> {
        self.meters.iter().find(|one| one.at() == at)
    }

    /// What a listing of the account showed: everything else of it is there no more.
    pub fn put_listing(
        &mut self,
        read: MeterFailRow,
        volumes: Vec<VolumeUsageRow>,
        unknown: Vec<UnknownRow>,
    ) {
        self.meters.retain(|one| one.at() != read.at());
        self.volumes.retain(|one| one.at() != read.at());
        self.unknown.retain(|one| one.at() != read.at());
        self.meters.push(read);
        self.volumes.extend(volumes);
        self.unknown.extend(unknown);
    }

    /// What one create may have made, by its key.
    pub fn made(&self, create_key: &Id) -> Option<&BoxUsageRow> {
        self.boxes.iter().find(|one| one.create_key == *create_key)
    }

    /// The same, by its effect.
    pub fn made_by(&self, effect: &Id) -> Option<&BoxUsageRow> {
        self.boxes.iter().find(|one| one.effect == *effect)
    }

    /// The attempt may go another way: nothing stands where it went.
    pub fn drop_route(&mut self, entry: &Entry<'_>, key: &AttemptKey) {
        let at = stored::route(key);
        if let Some((row, _)) = entry.find::<RouteRow>(&at, Cut::All) {
            self.put_beside(super::gone(at, &row));
        }
    }

    /// What is written with the rest of the pass.
    pub fn put_beside(&mut self, more: Batch) {
        self.beside = std::mem::take(&mut self.beside).and(more);
    }

    pub fn permit(&self, key: &AttemptKey) -> Option<&PermitRow> {
        self.permits.iter().find(|one| one.key == *key)
    }

    /// Every changed row: a pass whose ground moved writes nothing.
    pub fn writes(&self) -> Batch {
        let batch = self.domains.writes(self.beside.clone());
        self.boxes.writes(self.permits.writes(batch))
    }
}
