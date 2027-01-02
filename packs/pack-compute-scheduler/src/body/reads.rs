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
    AccountRow, AttemptPhase, CashRisk, DomainStatus, DrawRuleRow, LeaseRow, OfAccount, Switch,
    UnknownRow, V1, VolumeUsageRow,
};
use crate::leak::Stored;
use crate::ledger::chain::drain;
use crate::names::words;
use crate::spec;
use crate::{leak, permit};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::Batch;
use std::collections::{BTreeMap, BTreeSet};

/// The leases of one page.
const LEASES_PAGE: usize = 64;

impl Entry<'_> {
    /// The rules that let the caller draw here now.
    fn his_rules(&self) -> Vec<DrawRuleRow> {
        let him = [self.cx.actor.id, self.cx.for_whom.id];
        let rules = self.rules_of(&self.cx.place, &him);
        rules.map(|(_, rule)| rule).collect()
    }

    /// `compute.plan`: where it would run now. An order of the same words is chosen for in the same way.
    pub(super) fn plan(&self) -> Result<Answer, Refusal> {
        Settings(self.cx).must_be_enabled()?;
        let a: ComputeAsk = self.args()?;
        let why = "the workload cannot run anywhere as it is written";
        spec::well_formed(&a.spec).map_err(|no| refuse(no.word, why))?;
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
            trust: self.trust_in(a.workload_pin.as_ref()),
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
        let rules = self.his_rules().into_iter();
        let named: Vec<Id> = rules.flat_map(|rule| rule.buckets).collect();
        let here = &self.cx.place;
        let wanted = |provider: &Name| a.provider.as_ref().is_none_or(|one| one == provider);
        let chains = match owner {
            true => book.chains_in_reach(here, self.cx.at),
            false => book.chains(here, self.cx.at),
        };
        let mut buckets = Vec::new();
        for chain in chains.iter().filter(|one| wanted(&one.account.provider)) {
            if owner || catalog::names_all(chain, &named) {
                self.bucket_lines(&book, chain, owner, &mut buckets);
            }
        }
        let accounts = book.accounts.rows().filter(|(row, one)| {
            let near = here.is_inside(&row.place) || row.place.is_inside(here);
            owner && near && wanted(&one.provider)
        });
        let accounts = accounts.map(|(_, one)| self.account_line(&book, one));
        let seen = CreditsSeen {
            v: V1,
            at: self.cx.at,
            buckets,
            accounts: accounts.collect(),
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
            into.push(made!(BucketLine: bucket => bucket period provider account;
                funding: bucket.tier.clone(),
                unit: bucket.pay.as_ref().map(|pay| pay.unit.clone()), granted: figure(bucket.granted),
                free_now: free.filter(|_| owner), stop_new_floor: figure(policy.stop_new_floor),
                end_all_floor: figure(policy.end_all_floor), burn_by: Some(bucket.closes_at), status,
                cash: reading.map_or(CashRisk::Unknown, |one| one.cash),
                auto_top_up: reading.map_or(Switch::Unknown, |one| one.auto_top_up),
                as_of: standing.as_ref().map(|one| one.as_of), through: standing.as_ref().map(|one| one.through),
                blocked: reasons.clone()));
        }
    }

    fn account_line(&self, book: &Book, one: &AccountRow) -> AccountLine {
        let meter = book.meter(one.at());
        let (failing_since, word) = meter.and_then(|one| one.failing.clone()).unzip();
        made!(AccountLine: one => provider account label enabled_for_create max_open;
            open: book.open_of(one, None), read_at: meter.and_then(|one| one.read_at), failing_since, word)
    }

    // ---- Leases ----

    fn lease_seen(&self, lease: &LeaseRow, it: &Leased) -> Option<LeaseSeen> {
        let row = self.view.get(&stored::lease_state(&lease.lease))?;
        let state = it.state.as_ref()?;
        // The attempt went on without it: nothing had been made, or it is paid.
        let phase = match (it.is_its_round(), it.is_given_back()) {
            (true, _) => it.permit.phase,
            (false, true) => AttemptPhase::Cancelled,
            (false, false) => AttemptPhase::Finished,
        };
        Some(
            made!(LeaseSeen: lease => lease key provider account class region isolation unit maximum stop_by,
            state => state started_at done; v: V1, lease_rev: state.rev(&row), phase),
        )
    }

    pub(super) fn read_lease(&self) -> Result<Answer, Refusal> {
        let a: LeaseRefArgs = self.args()?;
        let (lease, it) = self.his_lease(&a.lease, None)?;
        let seen = self.lease_seen(&lease, &it);
        let seen = seen.ok_or_else(|| not_found("lease"))?;
        Ok(answer(&seen, Batch::new()))
    }

    /// `compute.leases.list`: the caller's own here, and for the Owner everybody's, in the order of their ids.
    pub(super) fn list_leases(&self) -> Result<Answer, Refusal> {
        let a: LeasesAsk = self.args()?;
        let all = self.all::<LeaseRow>(&[], Cut::Inside).into_iter();
        let wanted = all.map(|(_, lease)| lease).filter(|lease| {
            a.after.is_none_or(|after| lease.lease > after)
                && a.provider.as_ref().is_none_or(|one| *one == lease.provider)
        });
        let his = wanted.filter_map(|lease| {
            let it = Leased::of(self, &lease.create_key)?;
            let his = self.holds(&it.permit.actor, &lease.holder);
            let open = !it.is_gone() && !matches!(it.state.as_ref()?.state, RentState::Gone { .. });
            (his && (open || !a.open_only)).then(|| self.lease_seen(&lease, &it))?
        });
        let mut his: Vec<LeaseSeen> = his.collect();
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
        for (row, one) in self.all::<VolumeUsageRow>(&[], Cut::Inside) {
            let made = book.made(&one.resource.create_key);
            let policy = made.and_then(|made| self.policy_of(made));
            let reaped_at = policy.and_then(|policy| leak::reaped_at(&one, &policy));
            let line = made!(VolumeLine: one => storage_domain peak_bytes mounted scratch
                last_used_at word resource; volume_rev: one.rev(&row), reaped_at);
            volumes.push(line);
        }
        for (row, one) in self.all::<UnknownRow>(&[], Cut::Inside) {
            volumes.push(made!(VolumeLine: one => storage_domain resource;
                volume_rev: one.rev(&row), peak_bytes: one.bytes, mounted: None, scratch: false, last_used_at: None, reaped_at: None,
                word: Some(words::UNKNOWN_RESOURCE)));
        }
        volumes.retain(|one| wanted(&one.storage_domain));
        let accounts = book.accounts.rows().filter(|(row, one)| {
            row.place.is_inside(&self.cx.place) && wanted(&one.storage_domain)
        });
        // What is counted, and against what, is what an order is held to.
        let mut stored = BTreeMap::<Id, Stored>::new();
        for (_, one) in accounts {
            let of_it = || book.stored(&one.storage_domain, self.cx.at, None);
            stored.entry(one.storage_domain).or_insert_with(of_it);
        }
        let whole = stored.values().all(|one| one.unknown.is_none());
        for one in volumes.iter_mut().filter(|one| one.word.is_none()) {
            let of_it = stored.get(&one.storage_domain);
            let over = of_it.is_some_and(|all| all.sum() >= all.cap);
            one.word = over.then_some(words::VOLUME_OVER_CAP);
        }
        let sum = |of: fn(&Stored) -> u64| stored.values().map(of).fold(0u64, u64::saturating_add);
        let seen = VolumesSeen {
            v: V1,
            volumes,
            counted_bytes: sum(Stored::sum),
            cap_bytes: sum(|all| all.cap),
            whole,
        };
        Ok(answer(&seen, Batch::new()))
    }

    /// `compute.providers.list`. The Owner is told what stands at each at this place and inside it, and that one is
    /// drained only when nothing of it stands in the whole vault; who is no Owner which ones may be used here, and how
    /// many leases of his own are there.
    pub(super) fn list_providers(&self) -> Result<Answer, Refusal> {
        let (book, owner, settings) = (Book::read(self), self.is_owner(), Settings(self.cx));
        let here = |place: &Place| {
            self.cx.place.is_inside(place) || (owner && place.is_inside(&self.cx.place))
        };
        let accounts = book.accounts.rows().filter(|(row, _)| here(&row.place));
        let accounts: Vec<&AccountRow> = accounts.map(|(_, one)| one).collect();
        let mut names: BTreeSet<Name> = accounts.iter().map(|one| one.provider.clone()).collect();
        if owner {
            names.extend(settings.providers_allowed());
        }
        let volumes = self.all::<VolumeUsageRow>(&[], Cut::Inside);
        let unknown = self.all::<UnknownRow>(&[], Cut::Inside);
        let count = |all: usize| u32::try_from(all).unwrap_or(u32::MAX);
        let line = |provider: Name| {
            let his = |key: &crate::forms::AttemptKey| {
                let permit = book.permit(key);
                permit.is_some_and(|one| {
                    one.key.place == self.cx.place && self.holds(&one.actor, &one.beneficiary)
                })
            };
            let open = book.boxes.iter().filter(|one| {
                let stands = one.gone_at.is_none() && one.closed.is_none();
                let near = owner && one.key.place.is_inside(&self.cx.place);
                one.provider == provider && stands && (near || his(&one.key))
            });
            let open = count(open.count());
            let of_it = |one: &&Name| owner && **one == provider;
            let volumes = volumes.iter().map(|(_, one)| &one.provider);
            let unknown = unknown.iter().map(|(_, one)| &one.provider);
            let (volumes, unknown) = (volumes.filter(of_it).count(), unknown.filter(of_it).count());
            let elsewhere = owner && self.stands_of(&provider, Cut::All);
            let under_way = book.permits.iter().any(|one| {
                let mut chosen = one.plan.iter();
                chosen.any(|one| one.provider == provider) && !permit::is_over(one.phase)
            });
            let of_it = accounts.iter().filter(|one| one.provider == provider);
            ProviderLine {
                allowed: settings.allows(&provider),
                accounts: count(of_it.count()),
                open_leases: open,
                volumes: count(volumes),
                unknown: count(unknown),
                drained: owner && !under_way && !elsewhere,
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
