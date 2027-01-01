//! What is asked and changes nothing. A reader is told what is at his place and his own; what is left on a balance, and
//! what others run, is the Owner's to know. Nothing here is stored.

use super::book::{Book, Chain};
use super::leased::Leased;
use super::offers::{Quotes, Work, without_figures, without_needs};
use super::{Cut, Entry, Settings, answer, catalog, not_found, refuse};
use crate::forms::rent::RentState;
use crate::forms::seen::{
    AccountLine, BucketLine, ComputeAsk, CreditsAsk, CreditsSeen, LeaseRefArgs, LeaseSeen,
    LeasesAsk, LeasesSeen, ProviderLine, ProvidersSeen, VolumeLine, VolumesAsk, VolumesSeen,
};
use crate::forms::stored::{self, Kept};
use crate::forms::{
    AccountRow, AttemptPhase, CashRisk, DomainStatus, DrawRuleRow, LeaseRow, MeterFailRow,
    Revision, Switch, UnknownRow, V1, VolumeUsageRow,
};
use crate::ledger::chain::drain;
use crate::names::words;
use crate::spec;
use crate::{leak, permit};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{Batch, Row};
use std::collections::{BTreeMap, BTreeSet};

/// The leases of one page.
const LEASES_PAGE: usize = 64;

impl Entry<'_> {
    /// The rules that let the caller draw here now.
    fn his_rules(&self) -> Vec<DrawRuleRow> {
        let him = [self.cx.actor.id, self.cx.for_whom.id];
        let rules = self.all::<DrawRuleRow>(&[], Cut::Around(&self.cx.place));
        let rules = rules.into_iter().map(|(_, rule)| rule);
        rules
            .filter(|rule| {
                him.contains(&rule.subject) && !rule.revoked && rule.expires > self.cx.at
            })
            .collect()
    }

    /// `compute.plan`: where it would run now. An order of the same words is chosen for in the same way.
    pub(super) fn plan(&self) -> Result<Answer, Refusal> {
        Settings(self.cx).must_be_enabled()?;
        let a: ComputeAsk = self.args()?;
        spec::well_formed(&a.spec).map_err(|why| {
            let text = "the workload cannot run anywhere as it is written";
            refuse(why.word, text)
        })?;
        let rules = self.his_rules();
        let mut rules = rules.iter();
        let rule = match a.draw_rule {
            Some(id) => rules.find(|rule| rule.id == id),
            None => rules.next(),
        };
        let work = Work {
            place: &self.cx.place,
            workload: a.workload_pin.as_ref(),
            spec: &a.spec,
            trust: spec::trust_of(self.by_the_owner().is_ok()),
            class: a.class,
            limits: &a.limits,
            rule,
            permit: None,
        };
        let book = Book::read(self);
        let mut plan = self.plan_for(work, &book, a.funding, Some(&Quotes::default()));
        if self.is_owner() {
            for one in &mut plan.cash {
                one.cap_left = self.cap_left(&one.offer, &self.cx.place, &book);
            }
        } else {
            without_figures(&mut plan);
        }
        Ok(answer(&plan, Batch::new()))
    }

    /// `compute.credits.status`. Who is no Owner sees the buckets a rule of his names, and no figure of them.
    pub(super) fn credits_status(&self) -> Result<Answer, Refusal> {
        let a: CreditsAsk = self.args()?;
        let (book, owner) = (Book::read(self), self.is_owner());
        let rules = self.his_rules();
        let here = &self.cx.place;
        let wanted = |provider: &Name| a.provider.as_ref().is_none_or(|one| one == provider);
        let chains = match owner {
            true => book.chains_in_reach(here, self.cx.at),
            false => book.chains(here, self.cx.at),
        };
        let mut buckets = Vec::new();
        for chain in chains.iter().filter(|one| wanted(&one.account.provider)) {
            let named = |one| {
                let mut ids = rules.iter().flat_map(|rule| &rule.buckets);
                ids.any(|id| catalog::names(one, id))
            };
            if owner || chain.tranches.iter().all(|(bucket, _)| named(bucket)) {
                self.bucket_lines(&book, chain, owner, &mut buckets);
            }
        }
        let accounts = book.accounts.iter().filter(|(row, one)| {
            let near = here.is_inside(&row.place) || row.place.is_inside(here);
            owner && near && wanted(&one.provider)
        });
        let seen = CreditsSeen {
            v: V1,
            at: self.cx.at,
            buckets,
            accounts: accounts
                .map(|(_, one)| self.account_line(&book, one))
                .collect(),
        };
        Ok(answer(&seen, Batch::new()))
    }

    fn bucket_lines(
        &self,
        book: &Book,
        chain: &Chain<'_>,
        owner: bool,
        into: &mut Vec<BucketLine>,
    ) {
        let now = self.cx.at;
        let purse = book.purse(chain, now, None);
        let standing = purse.standing(now);
        let (mut status, why) = purse.status(now);
        let mut reasons: Vec<_> = standing.as_ref().err().cloned().into_iter().collect();
        reasons.extend(why);
        if let Some(domain) = book.domain(&chain.account.billing_domain)
            && let Err(why) = permit::is_open(domain)
        {
            // The worse of the two: what was ended is not merely stopped.
            if status != DomainStatus::EndAll {
                status = domain.status;
            }
            reasons.push(why);
        }
        reasons.dedup();
        if !owner {
            reasons.iter_mut().for_each(without_needs);
        }
        let standing = standing.ok();
        let reading = book.reading(&chain.account.billing_domain);
        // What is owed is drawn from the first tranche on; each keeps the rest, and all of them the floor of the whole.
        let left = standing.as_ref().map(|one| {
            let has: Vec<u64> = one.chain.iter().map(|tranche| tranche.has).collect();
            let (given, _) = drain(&has, u128::from(one.debits));
            let free = one.free();
            let mut left = BTreeMap::new();
            for (tranche, given) in one.chain.iter().zip(given) {
                let rest = tranche.has.saturating_sub(given);
                let rest = rest.saturating_sub(tranche.floor).min(free);
                left.insert((tranche.bucket, tranche.period), rest);
            }
            left
        });
        for (bucket, policy) in &chain.tranches {
            let figure = |n: u64| if owner { n } else { 0 };
            let is = (bucket.bucket, bucket.period);
            let free = left.as_ref().and_then(|left| left.get(&is).copied());
            into.push(BucketLine {
                bucket: bucket.bucket,
                period: bucket.period,
                provider: bucket.provider.clone(),
                account: bucket.account,
                funding: bucket.tier.clone(),
                unit: bucket.pay.as_ref().map(|pay| pay.unit.clone()),
                granted: figure(bucket.granted),
                free_now: free.filter(|_| owner),
                stop_new_floor: figure(policy.stop_new_floor),
                end_all_floor: figure(policy.end_all_floor),
                burn_by: Some(bucket.closes_at),
                status,
                cash: reading.map_or(CashRisk::Unknown, |one| one.cash),
                auto_top_up: reading.map_or(Switch::Unknown, |one| one.auto_top_up),
                as_of: standing.as_ref().map(|one| one.as_of),
                through: standing.as_ref().map(|one| one.through),
                blocked: reasons.clone(),
            });
        }
    }

    fn account_line(&self, book: &Book, one: &AccountRow) -> AccountLine {
        let at = stored::meter_fail(&one.provider, &one.account);
        let failed = self.find::<MeterFailRow>(&at, Cut::All);
        let failed = failed.map(|(_, failed)| failed);
        AccountLine {
            provider: one.provider.clone(),
            account: one.account,
            label: one.label.clone(),
            enabled_for_create: one.enabled_for_create,
            open: book.open_of(one, None),
            max_open: one.max_open,
            read_at: book.reading(&one.billing_domain).map(|one| one.as_of),
            failing_since: failed.as_ref().map(|one| one.failed_since),
            word: failed.map(|one| one.word),
        }
    }

    // ---- Leases ----

    fn lease_seen(&self, lease: LeaseRow, it: &Leased) -> Option<LeaseSeen> {
        let at = stored::lease_state(&lease.lease);
        let row = self.view.get(&at)?;
        let state = it.state.as_ref()?;
        // The attempt went on without it: nothing had been made, or it is paid.
        let phase = match (it.is_its_round(), it.is_given_back()) {
            (true, _) => it.permit.phase,
            (false, true) => AttemptPhase::Cancelled,
            (false, false) => AttemptPhase::Finished,
        };
        Some(LeaseSeen {
            v: V1,
            lease: lease.lease,
            lease_rev: Revision {
                row: at,
                version: row.version(),
            },
            key: lease.key,
            provider: lease.provider,
            account: lease.account,
            class: lease.class,
            region: lease.region,
            isolation: lease.isolation,
            phase,
            state: state.state.clone(),
            unit: lease.unit,
            maximum: lease.maximum,
            started_at: state.started_at,
            stop_by: lease.stop_by,
            done: state.done,
        })
    }

    pub(super) fn read_lease(&self) -> Result<Answer, Refusal> {
        let a: LeaseRefArgs = self.args()?;
        let (lease, it) = self.his_lease(&a.lease, None)?;
        let seen = self.lease_seen(lease, &it);
        let seen = seen.ok_or_else(|| not_found("lease"))?;
        Ok(answer(&seen, Batch::new()))
    }

    /// `compute.leases.list`: the caller's own here, and for the Owner everybody's, in the order of their ids.
    pub(super) fn list_leases(&self) -> Result<Answer, Refusal> {
        let a: LeasesAsk = self.args()?;
        let all = self.all::<LeaseRow>(&[], Cut::Inside).into_iter();
        let mut his = all
            .map(|(_, lease)| lease)
            .filter(|lease| a.after.is_none_or(|after| lease.lease > after))
            .filter(|lease| a.provider.as_ref().is_none_or(|one| *one == lease.provider))
            .filter_map(|lease| {
                let it = Leased::of(self, &lease.create_key)?;
                let his = self.holds(&it.permit.actor, &lease.holder);
                let open =
                    !it.is_gone() && !matches!(it.state.as_ref()?.state, RentState::Gone { .. });
                (his && (open || !a.open_only)).then(|| self.lease_seen(lease, &it))?
            })
            .collect::<Vec<_>>();
        his.sort_by_key(|one| one.lease);
        let more = his.len() > LEASES_PAGE;
        his.truncate(LEASES_PAGE);
        let seen = LeasesSeen {
            v: V1,
            leases: his,
            more,
        };
        Ok(answer(&seen, Batch::new()))
    }

    // ---- What stands at the providers ----

    /// `compute.volumes.audit`: everything that is stored, and everything there that no row knows. A volume belongs to
    /// an account and to no person, so it is the Owner's to read.
    pub(super) fn audit_volumes(&self) -> Result<Answer, Refusal> {
        let a: VolumesAsk = self.args()?;
        if !self.is_owner() {
            let why = "what an account stores is its Owner's to read";
            return Err(refuse(words::NOT_OWNER, why));
        }
        let book = Book::read(self);
        let wanted = |domain: &Id| a.storage_domain.is_none_or(|one| one == *domain);
        let mut volumes = Vec::new();
        let mut counted: BTreeMap<Id, u64> = BTreeMap::new();
        let mut count = |domain: Id, bytes: u64| {
            let sum = counted.entry(domain).or_default();
            *sum = sum.saturating_add(bytes);
        };
        let rev = |row: &Row, key| Revision {
            row: key,
            version: row.version(),
        };
        for (row, one) in self.all::<VolumeUsageRow>(&[], Cut::Inside) {
            if !wanted(&one.storage_domain) {
                continue;
            }
            count(one.storage_domain, one.peak_bytes);
            let made = book
                .boxes()
                .find(|made| made.create_key == one.resource.create_key);
            let policy = made.and_then(|made| self.policy_of(made));
            volumes.push(VolumeLine {
                storage_domain: one.storage_domain,
                volume_rev: rev(&row, one.row_key()),
                peak_bytes: one.peak_bytes,
                mounted: one.mounted,
                scratch: one.scratch,
                last_used_at: one.last_used_at,
                reaped_at: policy.and_then(|policy| leak::reaped_at(&one, &policy)),
                word: one.word.clone(),
                resource: one.resource,
            });
        }
        for (row, one) in self.all::<UnknownRow>(&[], Cut::Inside) {
            if !wanted(&one.storage_domain) {
                continue;
            }
            count(one.storage_domain, one.bytes);
            volumes.push(VolumeLine {
                storage_domain: one.storage_domain,
                volume_rev: rev(&row, one.row_key()),
                peak_bytes: one.bytes,
                mounted: None,
                scratch: false,
                last_used_at: None,
                reaped_at: None,
                word: Some(words::UNKNOWN_RESOURCE),
                resource: one.resource,
            });
        }
        let accounts = book.accounts.iter().filter(|(row, one)| {
            row.place.is_inside(&self.cx.place) && wanted(&one.storage_domain)
        });
        let (mut caps, mut whole) = (BTreeMap::<Id, u64>::new(), true);
        for (_, one) in accounts {
            let cap = book.storage_cap(one);
            let of_it = caps.entry(one.storage_domain).or_insert(cap);
            *of_it = cap.min(*of_it);
            // A domain is opened with its own id in the place of a listing.
            let domain = book.domain(&one.storage_domain);
            whole &= domain.is_some_and(|row| row.latest_inventory != row.domain);
            let failed = stored::meter_fail(&one.provider, &one.account);
            whole &= self.find::<MeterFailRow>(&failed, Cut::All).is_none();
        }
        for (domain, _) in caps.iter() {
            count(*domain, book.pending_in(domain));
        }
        for one in volumes.iter_mut().filter(|one| one.word.is_none()) {
            let (has, cap) = (
                counted.get(&one.storage_domain),
                caps.get(&one.storage_domain),
            );
            let over = has.zip(cap).is_some_and(|(has, cap)| has >= cap);
            one.word = over.then_some(words::VOLUME_OVER_CAP);
        }
        let sum =
            |all: &BTreeMap<Id, u64>| all.values().fold(0u64, |sum, n| sum.saturating_add(*n));
        let seen = VolumesSeen {
            v: V1,
            volumes,
            counted_bytes: sum(&counted),
            cap_bytes: sum(&caps),
            whole,
        };
        Ok(answer(&seen, Batch::new()))
    }

    /// `compute.providers.list`. The Owner is told what stands at each in the whole vault; who is no Owner which ones
    /// may be used here, and how many leases of his own are there.
    pub(super) fn list_providers(&self) -> Result<Answer, Refusal> {
        let (book, owner, settings) = (Book::read(self), self.is_owner(), Settings(self.cx));
        let here = |place| owner || self.cx.place.is_inside(place);
        let accounts = book.accounts.iter().filter(|(row, _)| here(&row.place));
        let accounts: Vec<&AccountRow> = accounts.map(|(_, one)| one).collect();
        let mut names: BTreeSet<Name> = accounts.iter().map(|one| one.provider.clone()).collect();
        if owner {
            names.extend(settings.providers_allowed());
        }
        let volumes = self.all::<VolumeUsageRow>(&[], Cut::All);
        let unknown = self.all::<UnknownRow>(&[], Cut::All);
        let count = |all: usize| u32::try_from(all).unwrap_or(u32::MAX);
        let line = |provider: Name| {
            let his = |key: &crate::forms::AttemptKey| {
                let permit = book.permit(key);
                permit.is_some_and(|one| {
                    one.key.place == self.cx.place && self.holds(&one.actor, &one.beneficiary)
                })
            };
            let open = book.boxes().filter(|one| {
                let stands = one.gone_at.is_none() && one.closed.is_none();
                one.provider == provider && stands && (owner || his(&one.key))
            });
            let open = count(open.count());
            let of_it = |one: &&Name| owner && **one == provider;
            let volumes = volumes.iter().map(|(_, one)| &one.provider);
            let unknown = unknown.iter().map(|(_, one)| &one.provider);
            let (volumes, unknown) = (volumes.filter(of_it).count(), unknown.filter(of_it).count());
            let under_way = book.permits().any(|(_, one)| {
                let chosen = one
                    .plan
                    .as_ref()
                    .is_some_and(|offer| offer.provider == provider);
                chosen && !permit::is_over(one.phase)
            });
            ProviderLine {
                allowed: settings.allows(&provider),
                accounts: count(
                    accounts
                        .iter()
                        .filter(|one| one.provider == provider)
                        .count(),
                ),
                open_leases: open,
                volumes: count(volumes),
                unknown: count(unknown),
                drained: owner && !under_way && open == 0 && volumes == 0 && unknown == 0,
                provider,
            }
        };
        let seen = ProvidersSeen {
            v: V1,
            providers: names.into_iter().map(line).collect(),
        };
        Ok(answer(&seen, Batch::new()))
    }
}
