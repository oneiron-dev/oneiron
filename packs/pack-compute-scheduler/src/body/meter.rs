//! The meters: one account at a time, so that what one provider fails at stops no other. A reading is written whole or
//! not at all; what failed is a row beside the last one that was whole, which grows old by itself.

use super::book::Book;
use super::home_gpu::next_on;
use super::{Cut, Entry, Settings, answer, row_of};
use crate::forms::kit::label;
use crate::forms::rent::{
    BoxObs, BoxPhase, MeterAsk, MeterPage, RentState, ResourceKind, ResourceRef,
};
use crate::forms::stored::{self, Kept, vault_scope};
use crate::forms::{
    AccountRow, BoxUsageRow, BucketSnapshotRow, Closed, DomainRow, DomainStatus, LeaseStateRow,
    MeterFailRow, NoticeRow, OfAccount, UnknownRow, V1, VolumeUsageRow, read_whole,
};
use crate::leak;
use crate::meter::{BadPosting, PAGES_MAX, Reading};
use crate::names::{op, verb, words};
use crate::{offer, purposes};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Row, RowKey};
use core_pack_api::{Answer, armed_about};
use std::collections::{BTreeMap, BTreeSet};

/// The readings of a balance that are kept: the last one counts, the others are there to read.
const READINGS_KEPT: usize = 8;

/// One reading, and the account it is of.
#[derive(Clone, Copy)]
struct Of<'a> {
    row: &'a Row,
    account: &'a AccountRow,
    reading: &'a Reading,
}

impl Of<'_> {
    /// What the vault puts on its own things at the account.
    fn tag(&self) -> String {
        label::vault_tag(&vault_scope(&self.row.place), &self.account.account)
    }
}

/// What one reading changes, and the guards it wakes.
#[derive(Default)]
struct Found {
    batch: Batch,
    due: BTreeMap<RowKey, Moment>,
    notices: BTreeMap<RowKey, NoticeRow>,
    /// The provider asks for more than was held, or for what cannot be added up: the balance is shut.
    shut: bool,
    volumes: Vec<VolumeUsageRow>,
    unknown: Vec<UnknownRow>,
}

impl Found {
    fn put(&mut self, more: Batch) {
        self.batch = std::mem::take(&mut self.batch).and(more);
    }

    fn drop(&mut self, key: RowKey, row: &Row) {
        self.put(super::gone(key, row));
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
    /// accounts nobody read of late, says so in their row, and has them read now. That another account of the same
    /// balance was read is no reading of it.
    pub(super) fn meter_pass(&self) -> Result<Answer, Refusal> {
        let now = self.cx.at;
        let late = Settings(self.cx).meter_every_ms().saturating_mul(2);
        let mut said = Answer::default();
        for (at, account) in self.all::<AccountRow>(&[], Cut::All) {
            let before = self.meter_of(&account);
            let tried = before.as_ref().map(|(_, one)| one.last_at);
            if tried.is_some_and(|last| now.0.saturating_sub(last.0) < late) {
                continue;
            }
            let new = self.tried(&account, before.as_ref(), Err(words::STALE_READING));
            let batch = new.over(at.place, row_of(&before));
            said.batch = std::mem::take(&mut said.batch).and(batch);
            said = said.arming(verb::METER_ACCOUNT, new.row_key(), now);
        }
        Ok(said)
    }

    pub(super) fn meter_of(&self, account: &AccountRow) -> Option<(Row, MeterFailRow)> {
        let at = stored::meter_fail(&account.provider, &account.account);
        self.find::<MeterFailRow>(&at, Cut::All)
    }

    /// How the reading of the account goes after this try: its moment, or why there is none.
    fn tried(
        &self,
        account: &AccountRow,
        before: Option<&(Row, MeterFailRow)>,
        read: Result<Moment, Name>,
    ) -> MeterFailRow {
        let old = before.map(|(_, old)| old);
        let since = old.and_then(|old| Some(old.failing.as_ref()?.0));
        let last = old.and_then(|old| old.read_at);
        MeterFailRow {
            provider: account.provider.clone(),
            account: account.account,
            read_at: read.as_ref().ok().copied().or(last),
            last_at: self.cx.at,
            failing: read.err().map(|word| (since.unwrap_or(self.cx.at), word)),
        }
    }

    /// `compute.meter.account`: reads one account whole, or writes that it could not. Either way it is read again a
    /// period later, and on one that takes nothing new too: what stands there still costs.
    pub(super) fn meter_account(&self) -> Result<Answer, Refusal> {
        let about = armed_about(self.raw)?;
        let late = self.find::<MeterFailRow>(&about, Cut::All);
        let late = late.map(|(_, one)| stored::account(&one.provider, &one.account));
        let of_it = late.unwrap_or(about);
        let Some((row, account)) = self.find::<AccountRow>(&of_it, Cut::All) else {
            return Ok(Answer::default());
        };
        let next = next_on(Settings(self.cx).meter_every_ms(), self.cx.at);
        let said = match Settings(self.cx).enabled() {
            true => self.read_account(&row, &account),
            false => Answer::default(),
        };
        Ok(said.arming(verb::METER_ACCOUNT, of_it, next))
    }

    fn read_account(&self, row: &Row, account: &AccountRow) -> Answer {
        let mut seen = super::pass(1);
        let mut book = Book::read(self);
        let before = self.meter_of(account);
        let status = |read| {
            let new = self.tried(account, before.as_ref(), read);
            let batch = new.over(row.place, row_of(&before));
            (new, batch)
        };
        let reading = match self.reading_of(&row.place, account, &book) {
            Ok(reading) => reading,
            Err(word) => {
                seen.missed.push((account.account, word.clone()));
                return answer(&seen, status(Err(word)).1);
            }
        };
        let mut found = Found::default();
        let (read, batch) = status(Ok(reading.page.as_of));
        found.put(batch);
        let of = Of {
            row,
            account,
            reading: &reading,
        };
        self.keep_reading(of, &mut book, &mut found);
        self.keep_boxes(of, &book, &mut found);
        self.keep_volumes(of, &book, &mut found);
        let volumes = std::mem::take(&mut found.volumes);
        book.put_listing(read, volumes, std::mem::take(&mut found.unknown));
        // The bound is the domain's: what its other accounts store, and what is under way, counts too.
        let stored = book.stored(&account.storage_domain, self.cx.at, None);
        if stored.sum() >= stored.cap {
            let (about, word) = (account.storage_domain, words::VOLUME_OVER_CAP);
            found.notice(self.notice_on(about, &row.place, word, Some(account.at())));
        }

        // The balances as they stand with what was read, and the evidence of it on all that the account shares.
        let (balance, read) = ([account.billing_domain].into(), reading.page.evidence);
        let (judged, ended) = self.judged_with(&book, &balance, Some((account, read)), found.shut);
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
    pub(super) fn reading_of(
        &self,
        place: &Place,
        account: &AccountRow,
        book: &Book,
    ) -> Result<Reading, Name> {
        let now = self.cx.at;
        let open = book.buckets.iter().filter(|one| one.at() == account.at());
        let open: Vec<_> = open
            .filter(|one| one.opens_at <= now && now < one.closes_at)
            .collect();
        // A create of an older period is posted under it: nothing that is not closed is left out.
        let made = book.boxes.iter().filter(|one| one.at() == account.at());
        let made = made.filter(|one| one.closed.is_none());
        let made = made.map(|one| one.made_at);
        let since = open.iter().map(|one| one.opens_at).chain(made).min();
        // The last one of this very account: another of the same balance counts in a sequence of its own.
        let kept = self.all::<BucketSnapshotRow>(&account.billing_domain.to_stored(), Cut::All);
        let mut kept = kept.into_iter().rev().map(|(_, one)| one);
        let after = kept.find(|one| one.at() == account.at());
        let after = after.map_or((0, Moment(0)), |one| (one.sequence, one.through));
        let mut ask = MeterAsk {
            v: V1,
            ctx: offer::ctx(place, account),
            period: open.first().map_or(account.account, |one| one.period),
            period_start: since.unwrap_or(now),
            after_sequence: after.0,
            cursor: String::new(),
        };
        let (mut pages, mut cursors) = (Vec::new(), BTreeSet::new());
        loop {
            let said = self.ask_provider(op::METER, &account.provider, place, &ask);
            let said = said.map_err(|refusal| refusal.word)?;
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

    fn keep_reading(&self, of: Of<'_>, book: &mut Book, found: &mut Found) {
        let (page, balance) = (&of.reading.page, &of.account.billing_domain);
        // Two accounts of one balance are read one after the other: the later reading is the one that counts.
        let goes_back = |last: &BucketSnapshotRow| {
            page.sequence <= last.sequence || page.as_of < last.as_of || page.through < last.through
        };
        if book.reading(balance).is_some_and(goes_back) {
            return;
        }
        let cap = |sort: &str| {
            let of_it = |name: &Name| name.as_str().rsplit('.').next() == Some(sort);
            let quota = page.quota.iter().find(|one| of_it(&one.name))?;
            u32::try_from(quota.limit).ok()
        };
        let new = made!(BucketSnapshotRow: of.account => billing_domain provider account,
            page => sequence as_of through quota cash auto_top_up whole flags tariff;
            ends_at: page.funds.iter().filter_map(|fund| fund.ends_at).max(), observed: page.funds.clone(),
            vcpu_cap: cap("vcpus"), slots_cap: cap("slots"), source_evidence: page.evidence);
        found.put(new.over(of.row.place, None));
        let old = self.all::<BucketSnapshotRow>(&balance.to_stored(), Cut::All);
        let over = (old.len() + 1).saturating_sub(READINGS_KEPT);
        for (row, one) in old.into_iter().take(over) {
            found.drop(one.row_key(), &row);
        }
        book.put_reading(new);
    }

    fn keep_boxes(&self, of: Of<'_>, book: &Book, found: &mut Found) {
        let (account, page) = (of.account, &of.reading.page);
        let ours = book.boxes.iter().filter(|one| one.at() == account.at());
        let ours = ours.map(|one| (label::key_label(&one.create_key), one));
        let ours: BTreeMap<String, &BoxUsageRow> = ours.collect();
        let mut strange = Vec::new();
        for seen in &page.boxes {
            if seen.vault_tag != of.tag() {
                // Somebody else uses an account that is enrolled as the vault's alone: its balance is not what the
                // vault thinks.
                if account.exclusive {
                    self.tell(of, account.account, words::UNMANAGED_OVERLAP, found);
                }
                continue;
            }
            match ours.get(&seen.lease_tag) {
                Some(made) if same_box(made, seen) => {
                    if seen.phase == BoxPhase::Stopped {
                        self.stopped(made, page.as_of, found);
                    }
                }
                _ => strange.push(strange_thing(
                    (ResourceKind::Box, &seen.id, &seen.incarnation),
                    (&seen.vault_tag, &seen.lease_tag),
                    0,
                )),
            }
        }
        for made in ours.values() {
            self.keep_invoice(of, made, found);
        }
        self.keep_unknown(of, ResourceKind::Box, strange, found);
    }

    /// A box that stopped bills on for its disk: its guard ends it now.
    fn stopped(&self, made: &BoxUsageRow, since: Moment, found: &mut Found) {
        let at = stored::lease_state(&made.lease);
        let state = self.find::<LeaseStateRow>(&at, Cut::All);
        let state = state.filter(|(_, one)| {
            one.ending.is_none() && !matches!(one.state, RentState::Stopped { .. })
        });
        let (Some((row, state)), Some(resource)) = (state, made.resource.clone()) else {
            return;
        };
        let stopped = RentState::Stopped { resource, since };
        let new = LeaseStateRow {
            state: stopped,
            ..state
        };
        found.put(new.again(&row));
        found.wake(made.row_key(), self.cx.at);
    }

    /// What the provider asks for a create so far. One it asks more for than was held, or for what is no amount of its
    /// unit, shuts the balance: the Owner settles that, and no other account pays for it. What was closed is looked at
    /// too: a charge that comes later is told, and never charged by itself.
    fn keep_invoice(&self, of: Of<'_>, made: &BoxUsageRow, found: &mut Found) {
        let paid = match made.closed {
            None => None,
            Some(Closed::Returned { .. }) => Some(0),
            Some(Closed::Charged { amount, .. } | Closed::Disputed { amount, .. }) => Some(amount),
        };
        let mut new = made.clone();
        let wrong = match of.reading.invoice(made) {
            // Where nothing is posted for a create, its tariff said what it comes to.
            Ok(None) => made.bad_posting.map(|_| words::UNPRICED),
            Ok(Some(invoice)) => {
                new.bad_posting = None;
                let before = made.invoice;
                let same = before.is_some_and(|old| {
                    old.last && (old.amount, true) == (invoice.amount, invoice.last)
                });
                // That nothing is posted takes back no charge that was; that a charge of nothing is final is news.
                let silent = invoice.amount == 0 && before.is_some_and(|old| old.amount > 0);
                let closed = paid.is_some_and(|paid| invoice.amount <= paid);
                if !(same || silent || closed) {
                    new.invoice = Some(invoice);
                }
                let most = paid.unwrap_or(made.maximum);
                (new.invoice != before && invoice.amount > most).then_some(words::EXCESS)
            }
            Err(bad) => {
                new.bad_posting = Some(of.reading.page.evidence);
                Some(match bad {
                    BadPosting::Unit => words::LINE_MISMATCH,
                    BadPosting::Overflow => words::UNPRICED,
                })
            }
        };
        if let Some(word) = wrong {
            self.tell(of, made.lease, word, found);
            found.shut = true;
        }
        if let Some(row) = self.view.get(&made.row_key()).filter(|_| new != *made) {
            found.put(new.again(&row));
        }
    }

    fn keep_volumes(&self, of: Of<'_>, book: &Book, found: &mut Found) {
        let (page, account) = (&of.reading.page, of.account);
        let domain = account.storage_domain;
        let mut old = self.kept_of::<VolumeUsageRow>(account);
        let (tag, mut strange) = (of.tag(), Vec::new());
        for seen in page.volumes.iter().filter(|seen| seen.vault_tag == tag) {
            let key = stored::volume_usage(&domain, &seen.id, &seen.incarnation);
            let before = old.remove(&key);
            let label = |one: &&BoxUsageRow| label::key_label(&one.create_key) == seen.lease_tag;
            let Some(made) = book.boxes.iter().find(label) else {
                let thing = (ResourceKind::Volume, &*seen.id, &*seen.incarnation);
                let labels = (&*seen.vault_tag, &*seen.lease_tag);
                strange.push(strange_thing(thing, labels, leak::peak(seen, 0)));
                continue;
            };
            let was = before.as_ref().map(|(_, one)| one);
            let resource = made!(ResourceRef: seen => id incarnation, made => create_key;
                kind: ResourceKind::Volume, owner_tag: seen.vault_tag.clone(),
                original_effect: made.effect);
            let new = made!(VolumeUsageRow: account => storage_domain provider account,
                seen => bytes_max mounted;
                resource, peak_bytes: leak::peak(seen, was.map_or(0, |one| one.peak_bytes)),
                phase: leak::phase(seen, was.map(|one| one.phase)), made_at: seen.created_at,
                // What was once no scratch is not made so by a later word.
                scratch: seen.scratch && was.is_none_or(|one| one.scratch),
                last_used_at: seen.last_used_at.max(was.and_then(|one| one.last_used_at)),
                seen_at: page.as_of, word: None);
            // While the box stands its guard has an earlier end to keep: what it leaves is looked at once it is gone.
            let policy = self.policy_of(made).filter(|_| made.gone_at.is_some());
            if let Some(due) = policy.and_then(|policy| leak::reaped_at(&new, &policy)) {
                found.wake(made.row_key(), due.max(self.cx.at));
            }
            found.put(new.over(of.row.place, row_of(&before)));
            found.volumes.push(new);
        }
        // A whole listing shows it no more: it is gone.
        for (key, (row, _)) in old {
            found.drop(key, &row);
        }
        self.keep_unknown(of, ResourceKind::Volume, strange, found);
    }

    /// What carries the vault's tag and is in no row: it is told and counted, and nobody takes it up or deletes it by
    /// himself.
    fn keep_unknown(
        &self,
        of: Of<'_>,
        kind: ResourceKind,
        strange: Vec<Strange>,
        found: &mut Found,
    ) {
        let (account, seen_at) = (of.account, of.reading.page.as_of);
        let domain = account.storage_domain;
        let mut old = self.kept_of::<UnknownRow>(account);
        old.retain(|_, (_, one)| one.resource.kind == kind);
        for Strange { resource, bytes } in strange {
            let key = stored::unknown(&domain, &resource.id, &resource.incarnation);
            let before = old.remove(&key);
            let was = before.as_ref().map(|(_, one)| one);
            let new = made!(UnknownRow: account => provider account billing_domain storage_domain;
                resource, bytes: bytes.max(was.map_or(0, |one| one.bytes)), last_seen: seen_at,
                first_seen: was.map_or(seen_at, |one| one.first_seen),
                let_go: was.is_some_and(|one| one.let_go));
            if was.is_none() {
                let about = Id::of(purposes::SCOPE, &[b"unknown", &key.key]);
                self.tell(of, about, words::UNKNOWN_RESOURCE, found);
            }
            found.put(new.over(of.row.place, row_of(&before)));
            found.unknown.push(new);
        }
        for (key, (row, _)) in old {
            found.drop(key, &row);
        }
    }

    /// What is kept of the account's things of one sort, by where each stands.
    fn kept_of<T: Kept + OfAccount>(&self, account: &AccountRow) -> BTreeMap<RowKey, (Row, T)> {
        let all = self.all::<T>(&account.storage_domain.to_stored(), Cut::All);
        let of_it = all.into_iter().filter(|(_, one)| one.at() == account.at());
        of_it
            .map(|(row, one)| (one.row_key(), (row, one)))
            .collect()
    }

    fn tell(&self, of: Of<'_>, about: Id, word: Name, found: &mut Found) {
        let at = Some(of.account.at());
        found.notice(self.notice_on(about, &of.row.place, word, at));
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
        shut: bool,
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
            if shut && open && balances.contains(&id) {
                new.status = DomainStatus::Quarantined;
            }
            if ends.is_some() && domain.status != DomainStatus::Retired {
                new.status = DomainStatus::EndAll;
            }
            if new.status == DomainStatus::EndAll && domain.status != DomainStatus::EndAll {
                let word = ends.flatten().map_or(words::END_ALL, |why| why.word);
                batch = batch.and(self.notice(self.notice_on(id, &row.place, word, None)));
                let on_it = book.boxes.iter().filter(|one| one.billing_domain == id);
                let on_it = on_it.filter(|one| one.gone_at.is_none());
                ended.extend(on_it.map(|one| one.create_key));
            }
            if new != domain {
                new.epoch = domain.epoch.saturating_add(1);
                batch = batch.and(new.again(&row));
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
    let same =
        |known: &ResourceRef| (&known.id, &known.incarnation) == (&seen.id, &seen.incarnation);
    made.gone_at.is_none() && made.resource.as_ref().is_none_or(same)
}
