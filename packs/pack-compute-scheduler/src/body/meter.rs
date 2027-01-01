//! The meters: one account at a time, so that what one provider fails at stops no other. A reading is written whole or
//! not at all; what failed is a row beside the last one that was whole, which grows old by itself.

use super::book::Book;
use super::home_gpu::next_on;
use super::{Cut, Entry, Settings, answer};
use crate::forms::kit::label;
use crate::forms::rent::{
    BoxObs, BoxPhase, MeterAsk, MeterPage, RentState, ResourceKind, ResourceRef,
};
use crate::forms::seen::PassSeen;
use crate::forms::stored::{self, Kept, vault_scope};
use crate::forms::{
    AccountRow, BoxUsageRow, BucketSnapshotRow, DomainRow, DomainStatus, LeaseStateRow,
    MeterFailRow, NoticeRow, UnknownRow, V1, VolumeUsageRow, read_whole,
};
use crate::leak;
use crate::meter::{PAGES_MAX, Reading};
use crate::names::{op, verb, words};
use crate::{offer, purposes};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Expected, Row, RowKey};
use core_pack_api::{Answer, armed_about};
use std::collections::{BTreeMap, BTreeSet};

/// The readings of a balance that are kept: the last one counts, the others are there to read.
const READINGS_KEPT: usize = 8;

/// What one reading changes, and the guards it wakes.
#[derive(Default)]
struct Found {
    batch: Batch,
    due: BTreeMap<RowKey, Moment>,
    notices: BTreeMap<RowKey, NoticeRow>,
    /// The provider asks for more than was held.
    excess: bool,
}

impl Found {
    fn put(&mut self, more: Batch) {
        self.batch = std::mem::take(&mut self.batch).and(more);
    }

    /// One notice of a thing and a word, however often the reading shows it.
    fn notice(&mut self, new: NoticeRow) {
        self.notices.insert(new.row_key(), new);
    }

    fn wake(&mut self, about: RowKey, at: Moment) {
        let due = self.due.entry(about).or_insert(at);
        *due = (*due).min(at);
    }
}

impl Entry<'_> {
    /// `compute.loop.meter`: each account is read by a firing of its own, which arms the next one. This only finds the
    /// accounts nobody read of late, says so in their row, and has them read now.
    pub(super) fn meter_pass(&self) -> Result<Answer, Refusal> {
        let (book, now) = (Book::read(self), self.cx.at);
        let late = Settings(self.cx).meter_every_ms().saturating_mul(2);
        let mut said = Answer::default();
        for (at, account) in self.all::<AccountRow>(&[], Cut::All) {
            let failed = stored::meter_fail(&account.provider, &account.account);
            let failed = self.find::<MeterFailRow>(&failed, Cut::All);
            let tried = failed.as_ref().map(|(_, one)| one.last_at);
            let read = book.reading(&account.billing_domain).map(|one| one.as_of);
            if tried
                .max(read)
                .is_some_and(|last| now.0.saturating_sub(last.0) < late)
            {
                continue;
            }
            let new = self.failing(&account, failed.as_ref(), words::STALE_READING);
            let batch = new.over(at.place, failed.as_ref().map(|(row, _)| row));
            said.batch = std::mem::take(&mut said.batch).and(batch);
            said = said.arming(verb::METER_ACCOUNT, new.row_key(), now);
        }
        Ok(said)
    }

    fn failing(
        &self,
        account: &AccountRow,
        before: Option<&(Row, MeterFailRow)>,
        word: Name,
    ) -> MeterFailRow {
        MeterFailRow {
            provider: account.provider.clone(),
            account: account.account,
            failed_since: before.map_or(self.cx.at, |(_, old)| old.failed_since),
            last_at: self.cx.at,
            word,
        }
    }

    /// `compute.meter.account`: reads one account whole, or writes that it could not. Either way it is read again a
    /// period later, and on one that takes nothing new too: what stands there still costs.
    pub(super) fn meter_account(&self) -> Result<Answer, Refusal> {
        let about = armed_about(self.raw)?;
        let late = self
            .find::<MeterFailRow>(&about, Cut::All)
            .map(|(_, one)| stored::account(&one.provider, &one.account));
        let of_it = late.unwrap_or(about);
        let Some((row, account)) = self.find::<AccountRow>(&of_it, Cut::All) else {
            return Ok(Answer::default());
        };
        let next = Settings(self.cx).meter_every_ms();
        let next = next_on(next, self.cx.at);
        let said = if Settings(self.cx).enabled() {
            self.read_account(&row, &account)
        } else {
            Answer::default()
        };
        Ok(said.arming(verb::METER_ACCOUNT, of_it, next))
    }

    fn read_account(&self, row: &Row, account: &AccountRow) -> Answer {
        let mut seen = PassSeen {
            v: V1,
            looked_at: 1,
            moved: 0,
            missed: Vec::new(),
        };
        let mut book = Book::read(self);
        let failed = stored::meter_fail(&account.provider, &account.account);
        let failed = self.find::<MeterFailRow>(&failed, Cut::All);
        let reading = match self.reading_of(&row.place, account, &book) {
            Ok(reading) => reading,
            Err(word) => {
                let new = self.failing(account, failed.as_ref(), word.clone());
                seen.missed.push((account.account, word));
                let batch = new.over(row.place, failed.as_ref().map(|(row, _)| row));
                return answer(&seen, batch);
            }
        };
        let mut found = Found::default();
        if let Some((row, old)) = &failed {
            let (key, is) = (old.row_key(), Expected::Version(row.version()));
            found.put(Batch::new().expect(key.clone(), is).delete(key));
        }
        self.keep_reading(row, account, &reading, &mut book, &mut found);
        self.keep_boxes(row, account, &reading, &book, &mut found);
        self.keep_volumes(row, account, &reading, &book, &mut found);

        // The balances as they stand with what was read, and the evidence of it on all that the account shares.
        let (judged, ended) = self.judged_with(
            &book,
            &[account.billing_domain].into(),
            Some((account, reading.page.evidence)),
            found.excess,
        );
        for one in std::mem::take(&mut found.notices).into_values() {
            found.put(self.notice(one));
        }
        found.put(judged);
        for key in ended {
            found.wake(stored::box_usage(&key), self.cx.at);
        }
        seen.moved = 1;
        let said = answer(&seen, found.batch);
        found.due.into_iter().fold(said, |said, (about, at)| {
            said.arming(verb::LEASE_EXPIRE, about, at)
        })
    }

    /// Every page of the account's meter, as one reading.
    fn reading_of(
        &self,
        place: &Place,
        account: &AccountRow,
        book: &Book,
    ) -> Result<Reading, Name> {
        let now = self.cx.at;
        let of_it =
            |provider: &Name, id: &Id| (provider, id) == (&account.provider, &account.account);
        let open = book.buckets().filter(|one| {
            of_it(&one.provider, &one.account) && one.opens_at <= now && now < one.closes_at
        });
        let open: Vec<_> = open.collect();
        // A create of an older period is posted under it: nothing that is not closed is left out.
        let made = book
            .boxes()
            .filter(|one| of_it(&one.provider, &one.account) && one.closed.is_none())
            .map(|one| one.made_at);
        let since = open.iter().map(|one| one.opens_at).chain(made).min();
        let after = book.reading(&account.billing_domain);
        let after = after.filter(|one| of_it(&one.provider, &one.account));
        let after = after.map_or(0, |one| one.sequence);
        let mut ask = MeterAsk {
            v: V1,
            ctx: offer::ctx(place, account),
            period: open.first().map_or(account.account, |one| one.period),
            period_start: since.unwrap_or(now),
            after_sequence: after,
            cursor: String::new(),
        };
        let (mut pages, mut cursors) = (Vec::new(), BTreeSet::new());
        loop {
            let said = self
                .ask_provider(op::METER, &account.provider, place, &ask)
                .map_err(|refusal| refusal.word)?;
            let page = read_whole::<MeterPage>(&said).ok_or(words::BAD_FORM)?;
            let next = page.next.clone();
            pages.push(page);
            let Some(next) = next else { break };
            // A listing that leads back to where it was has no end.
            if pages.len() >= PAGES_MAX || next.is_empty() || !cursors.insert(next.clone()) {
                return Err(words::PARTIAL_READING);
            }
            ask.cursor = next;
        }
        Reading::of(&pages, after, now)
    }

    fn keep_reading(
        &self,
        at: &Row,
        account: &AccountRow,
        reading: &Reading,
        book: &mut Book,
        found: &mut Found,
    ) {
        let (page, balance) = (&reading.page, &account.billing_domain);
        // Two accounts of one balance are read one after the other: the later reading is the one that counts.
        let last = book.reading(balance).map(|one| (one.sequence, one.as_of));
        if last.is_some_and(|(sequence, as_of)| page.sequence <= sequence || page.as_of < as_of) {
            return;
        }
        let cap = |sort: &str| {
            let of_it = |name: &Name| name.as_str().rsplit('.').next() == Some(sort);
            let quota = page.quota.iter().find(|one| of_it(&one.name))?;
            u32::try_from(quota.limit).ok()
        };
        let new = BucketSnapshotRow {
            billing_domain: *balance,
            sequence: page.sequence,
            provider: account.provider.clone(),
            account: account.account,
            as_of: page.as_of,
            through: page.through,
            ends_at: page.funds.iter().filter_map(|fund| fund.ends_at).max(),
            observed: page.funds.clone(),
            quota: page.quota.clone(),
            vcpu_cap: cap("vcpus"),
            slots_cap: cap("slots"),
            cash: page.cash,
            auto_top_up: page.auto_top_up,
            whole: page.whole,
            flags: page.flags.clone(),
            tariff: page.tariff,
            source_evidence: page.evidence,
        };
        found.put(new.over(at.place, None));
        let old = self.all::<BucketSnapshotRow>(&balance.to_stored(), Cut::All);
        let over = (old.len() + 1).saturating_sub(READINGS_KEPT);
        for (row, one) in old.into_iter().take(over) {
            let (key, is) = (one.row_key(), Expected::Version(row.version()));
            found.put(Batch::new().expect(key.clone(), is).delete(key));
        }
        book.put_reading(new);
    }

    fn keep_boxes(
        &self,
        at: &Row,
        account: &AccountRow,
        reading: &Reading,
        book: &Book,
        found: &mut Found,
    ) {
        let tag = label::vault_tag(&vault_scope(&at.place), &account.account);
        let of_it = |one: &&BoxUsageRow| {
            (&one.provider, &one.account) == (&account.provider, &account.account)
        };
        let ours: BTreeMap<String, &BoxUsageRow> = book
            .boxes()
            .filter(of_it)
            .map(|one| (label::key_label(&one.create_key), one))
            .collect();
        let mut strange = Vec::new();
        for seen in &reading.page.boxes {
            if seen.vault_tag != tag {
                // Somebody else uses an account that is enrolled as the vault's alone: its balance is not what the
                // vault thinks.
                if account.exclusive {
                    let word = words::UNMANAGED_OVERLAP;
                    found.notice(self.notice_of(at, account, account.account, word));
                }
                continue;
            }
            match ours.get(&seen.lease_tag) {
                Some(made) if same_box(made, seen) => {
                    if seen.phase == BoxPhase::Stopped {
                        self.stopped(made, seen, reading.page.as_of, found);
                    }
                }
                _ => strange.push(strange_thing(
                    (ResourceKind::Box, &seen.id, &seen.incarnation),
                    (&seen.vault_tag, &seen.lease_tag),
                    0,
                )),
            }
        }
        for made in ours.values().filter(|one| one.closed.is_none()) {
            self.keep_invoice(at, account, made, reading, found);
        }
        self.keep_unknown(at, account, reading, ResourceKind::Box, strange, found);
    }

    /// A box that stopped bills on for its disk: its guard ends it now.
    fn stopped(&self, made: &BoxUsageRow, seen: &BoxObs, since: Moment, found: &mut Found) {
        let at = stored::lease_state(&made.lease);
        let state = self.find::<LeaseStateRow>(&at, Cut::All);
        let Some((row, state)) = state.filter(|(_, one)| {
            one.ending.is_none() && !matches!(one.state, RentState::Stopped { .. })
        }) else {
            return;
        };
        let Some(resource) = &made.resource else {
            return;
        };
        debug_assert_eq!(resource.id, seen.id);
        let new = LeaseStateRow {
            state: RentState::Stopped {
                resource: resource.clone(),
                since,
            },
            ..state
        };
        found.put(new.over(row.place, Some(&row)));
        found.wake(made.row_key(), self.cx.at);
    }

    /// What the provider asks for a create so far. One it asks more for than was held shuts the balance: the Owner
    /// settles the rest, and no other account pays for it.
    fn keep_invoice(
        &self,
        at: &Row,
        account: &AccountRow,
        made: &BoxUsageRow,
        reading: &Reading,
        found: &mut Found,
    ) {
        // Where nothing is posted for a create, its tariff said what it comes to.
        let Some(invoice) = reading.invoice(made) else {
            return;
        };
        let before = made.invoice;
        let nothing_posted = invoice.amount == 0 && before.is_some();
        let same = before.is_some_and(|old| {
            old.last && (old.amount, old.last) == (invoice.amount, invoice.last)
        });
        if nothing_posted || same {
            return;
        }
        let Some(row) = self.view.get(&made.row_key()) else {
            return;
        };
        if invoice.amount > made.maximum {
            found.notice(self.notice_of(at, account, made.lease, words::EXCESS));
            found.excess = true;
        }
        let new = BoxUsageRow {
            invoice: Some(invoice),
            ..made.clone()
        };
        found.put(new.over(row.place, Some(&row)));
    }

    fn keep_volumes(
        &self,
        at: &Row,
        account: &AccountRow,
        reading: &Reading,
        book: &Book,
        found: &mut Found,
    ) {
        let (page, domain) = (&reading.page, account.storage_domain);
        let tag = label::vault_tag(&vault_scope(&at.place), &account.account);
        let old = self.all::<VolumeUsageRow>(&domain.to_stored(), Cut::All);
        let old = old.into_iter().filter(|(_, one)| {
            (&one.provider, &one.account) == (&account.provider, &account.account)
        });
        let mut old: BTreeMap<RowKey, (Row, VolumeUsageRow)> =
            old.map(|(row, one)| (one.row_key(), (row, one))).collect();
        let (mut strange, mut peaks) = (Vec::new(), Vec::new());
        for seen in page.volumes.iter().filter(|seen| seen.vault_tag == tag) {
            let key = stored::volume_usage(&domain, &seen.id, &seen.incarnation);
            let before = old.remove(&key);
            let made = book
                .boxes()
                .find(|one| label::key_label(&one.create_key) == seen.lease_tag);
            let Some(made) = made else {
                let thing = (ResourceKind::Volume, &*seen.id, &*seen.incarnation);
                let labels = (&*seen.vault_tag, &*seen.lease_tag);
                strange.push(strange_thing(thing, labels, leak::peak(seen, 0)));
                continue;
            };
            let was = before.as_ref().map(|(_, one)| one);
            let new = VolumeUsageRow {
                storage_domain: domain,
                provider: account.provider.clone(),
                account: account.account,
                resource: ResourceRef {
                    kind: ResourceKind::Volume,
                    id: seen.id.clone(),
                    incarnation: seen.incarnation.clone(),
                    owner_tag: seen.vault_tag.clone(),
                    create_key: made.create_key,
                    original_effect: made.effect,
                },
                peak_bytes: leak::peak(seen, was.map_or(0, |one| one.peak_bytes)),
                phase: leak::phase(seen, was.map(|one| one.phase)),
                // What was once no scratch is not made so by a later word.
                scratch: seen.scratch && was.is_none_or(|one| one.scratch),
                mounted: seen.mounted,
                made_at: seen.created_at,
                last_used_at: seen.last_used_at.max(was.and_then(|one| one.last_used_at)),
                seen_at: page.as_of,
                word: None,
            };
            peaks.push(new.peak_bytes);
            let policy = self.policy_of(made);
            if let Some(due) = policy.and_then(|policy| leak::reaped_at(&new, &policy)) {
                found.wake(made.row_key(), due.max(self.cx.at));
            }
            found.put(new.over(at.place, before.as_ref().map(|(row, _)| row)));
        }
        // A whole listing shows it no more: it is gone.
        for (key, (row, _)) in old {
            let is = Expected::Version(row.version());
            found.put(Batch::new().expect(key.clone(), is).delete(key));
        }
        peaks.extend(strange.iter().map(|one| one.bytes));
        // The bound is the domain's: what its other accounts store counts too.
        let others = self.all::<VolumeUsageRow>(&domain.to_stored(), Cut::All);
        let others = others
            .into_iter()
            .map(|(_, one)| one)
            .filter(|one| (&one.provider, &one.account) != (&account.provider, &account.account));
        peaks.extend(others.map(|one| one.peak_bytes));
        let cap = book.storage_cap(account);
        if leak::storage_fits(peaks, 0, 0, cap).is_err() {
            found.notice(self.notice_of(at, account, domain, words::VOLUME_OVER_CAP));
        }
        self.keep_unknown(at, account, reading, ResourceKind::Volume, strange, found);
    }

    /// What carries the vault's tag and is in no row: it is told and counted, and nobody takes it up or deletes it by
    /// himself.
    fn keep_unknown(
        &self,
        at: &Row,
        account: &AccountRow,
        reading: &Reading,
        kind: ResourceKind,
        strange: Vec<Strange>,
        found: &mut Found,
    ) {
        let (domain, seen_at) = (account.storage_domain, reading.page.as_of);
        let old = self.all::<UnknownRow>(&domain.to_stored(), Cut::All);
        let old = old.into_iter().filter(|(_, one)| {
            one.resource.kind == kind
                && (&one.provider, &one.account) == (&account.provider, &account.account)
        });
        let mut old: BTreeMap<RowKey, (Row, UnknownRow)> =
            old.map(|(row, one)| (one.row_key(), (row, one))).collect();
        for Strange { resource, bytes } in strange {
            let key = stored::unknown(&domain, &resource.id, &resource.incarnation);
            let before = old.remove(&key);
            let was = before.as_ref().map(|(_, one)| one);
            let new = UnknownRow {
                provider: account.provider.clone(),
                account: account.account,
                billing_domain: account.billing_domain,
                storage_domain: domain,
                resource,
                bytes: bytes.max(was.map_or(0, |one| one.bytes)),
                first_seen: was.map_or(seen_at, |one| one.first_seen),
                last_seen: seen_at,
                let_go: was.is_some_and(|one| one.let_go),
            };
            if was.is_none() {
                let about = Id::of(purposes::SCOPE, &[b"unknown", &key.key]);
                found.notice(self.notice_of(at, account, about, words::UNKNOWN_RESOURCE));
            }
            found.put(new.over(at.place, before.as_ref().map(|(row, _)| row)));
        }
        for (key, (row, _)) in old {
            let is = Expected::Version(row.version());
            found.put(Batch::new().expect(key.clone(), is).delete(key));
        }
    }

    fn notice_of(&self, at: &Row, account: &AccountRow, about: Id, word: Name) -> NoticeRow {
        NoticeRow {
            about,
            place: at.place,
            word,
            provider: Some(account.provider.clone()),
            account: Some(account.account),
            first_at: self.cx.at,
            last_at: self.cx.at,
        }
    }

    /// The balances on which every lease ends now, written as such, and the guards of what stands on them. One that is
    /// shut so is opened by the Owner alone.
    pub(super) fn judged(&self, book: &Book, balances: &BTreeSet<Id>) -> (Batch, Vec<Id>) {
        self.judged_with(book, balances, None, false)
    }

    fn judged_with(
        &self,
        book: &Book,
        balances: &BTreeSet<Id>,
        read: Option<(&AccountRow, Id)>,
        excess: bool,
    ) -> (Batch, Vec<Id>) {
        let now = self.cx.at;
        let mut batch = Batch::new();
        let mut ended = Vec::new();
        let shared = read.map_or_else(Vec::new, |(account, _)| crate::permit::domains_of(account));
        let all: BTreeSet<Id> = balances.iter().copied().chain(shared.clone()).collect();
        for id in all {
            let Some((row, domain)) = self.find::<DomainRow>(&stored::domain(&id), Cut::All) else {
                continue;
            };
            let chains = book.chains_on(&id, now);
            let ends = chains.iter().find_map(|chain| {
                let purse = book.purse(chain, now, None);
                match purse.status(now) {
                    (DomainStatus::EndAll, why) if !purse.is_cash() => Some(why),
                    _ => None,
                }
            });
            let mut new = domain.clone();
            if let Some((_, evidence)) = read.filter(|_| shared.contains(&id)) {
                new.latest_inventory = evidence;
            }
            // The Owner settles the rest first; no other account pays for it.
            let open = matches!(domain.status, DomainStatus::Open | DomainStatus::StopNew);
            if excess && open && balances.contains(&id) {
                new.status = DomainStatus::Quarantined;
            }
            if ends.is_some() && domain.status != DomainStatus::Retired {
                new.status = DomainStatus::EndAll;
            }
            if new.status == DomainStatus::EndAll && domain.status != DomainStatus::EndAll {
                let word = ends.flatten().map_or(words::END_ALL, |why| why.word);
                batch = batch.and(self.notice(NoticeRow {
                    about: id,
                    place: row.place,
                    word,
                    provider: None,
                    account: None,
                    first_at: now,
                    last_at: now,
                }));
                let on_it = book.boxes().filter(|one| one.billing_domain == id);
                ended.extend(
                    on_it
                        .filter(|one| one.gone_at.is_none())
                        .map(|one| one.create_key),
                );
            }
            if new != domain {
                new.epoch = domain.epoch.saturating_add(1);
                batch = batch.and(new.over(row.place, Some(&row)));
            }
        }
        (batch, ended)
    }
}

/// A thing under the vault's tag that no create of it explains.
struct Strange {
    resource: ResourceRef,
    bytes: u64,
}

fn strange_thing(
    (kind, id, incarnation): (ResourceKind, &str, &str),
    (vault_tag, lease_tag): (&str, &str),
    bytes: u64,
) -> Strange {
    // Nobody knows its create: what stands for it is made from the label it carries.
    let of_it = Id::of(purposes::SCOPE, &[b"unknown create", lease_tag.as_bytes()]);
    Strange {
        resource: ResourceRef {
            kind,
            id: id.to_owned(),
            incarnation: incarnation.to_owned(),
            owner_tag: vault_tag.to_owned(),
            create_key: of_it,
            original_effect: of_it,
        },
        bytes,
    }
}

/// The box that is listed is the one of this create: the one it was told as, and not one that came after its end. One
/// that nobody named yet is looked up by its key before it counts as the create's.
fn same_box(made: &BoxUsageRow, seen: &BoxObs) -> bool {
    made.gone_at.is_none()
        && made
            .resource
            .as_ref()
            .is_none_or(|known| (&known.id, &known.incarnation) == (&seen.id, &seen.incarnation))
}
