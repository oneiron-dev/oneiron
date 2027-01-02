//! What can be had for a piece of work now: each chain of credit the draw rule names, and what the provider behind it
//! offers. Whatever is known without asking a provider is checked before one is asked.

use super::book::{Book, Chain};
use super::{Entry, Settings};
use crate::forms::kit::idem;
use crate::forms::rent::{ComputeOffer, QuoteAsk, QuoteReply};
use crate::forms::seen::{Blocked, FundingView, Plan, Take};
use crate::forms::{
    AccountRow, CodeTrust, ComputeSpec, DenialAt, DomainStatus, DrawRuleRow, Limits, OfAccount,
    OrderClass, PermitRow, Preemptible, V1, encode, read_whole,
};
use crate::ledger::{Purse, chain::Reached};
use crate::names::{RENT, key, op, words};
use crate::offer::{self, Wanted};
use crate::plan::{Bid, decide};
use crate::rank::{self, Asked, Facts};
use crate::spec::{Fit, at_most, blocked, short};
use crate::{permit, spec};
use core_pack_api::PortCall;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::{Moment, Place};
use serde::Serialize;
use std::cell::RefCell;
use std::collections::BTreeMap;

/// The most offers one provider is asked for at a time.
const OFFERS_MAX: u32 = 16;
/// The most requests for a quote one act makes: each may leave the vault.
pub(super) const QUOTES_MAX: usize = 32;

/// A piece of work that looks for a place.
#[derive(Clone, Copy)]
pub(super) struct Work<'a> {
    pub place: &'a Place,
    /// The pinned workload, where one is named.
    pub workload: Option<&'a Id>,
    pub spec: &'a ComputeSpec,
    pub trust: CodeTrust,
    pub class: OrderClass,
    pub limits: &'a Limits,
    pub rule: Option<&'a DrawRuleRow>,
    /// The attempt itself, when it is one.
    pub permit: Option<&'a PermitRow>,
}

/// The quotes of one act: one ask is made once, and no more than so many.
#[derive(Default)]
pub(super) struct Quotes(RefCell<BTreeMap<Vec<u8>, Result<QuoteReply, Name>>>);

impl Quotes {
    pub fn asked(&self) -> usize {
        self.0.borrow().len()
    }

    fn are_used_up(&self) -> bool {
        self.asked() >= QUOTES_MAX
    }

    /// The pass asked as many as it may, and this one was not among them.
    fn is_full(why: &Blocked) -> bool {
        why.word == words::BUSY && why.has == Some(QUOTES_MAX as u64)
    }
}

/// How far one act came with asking for one piece of work. The chains are counted in the order of [`Entry::bids`].
#[derive(Clone, Copy, Default)]
pub(super) struct Scan {
    /// The first chain of this act: those before it were asked in an earlier one.
    from: u32,
    /// The chain that is looked at.
    at: u32,
    /// Somebody was asked, or had been asked the very same in this act.
    quoted: bool,
    /// The chain from which the next pass goes on: 0 once all were asked, and `from` while nobody was.
    pub asked_to: u32,
    /// No quote was left for a chain that could be asked.
    pub hit_busy: bool,
    /// Every chain that could be asked was, and none will do.
    pub completed_scan: bool,
}

impl Scan {
    /// Nothing speaks against the chain it is at: it was asked, or no quote was left for it.
    fn saw(&mut self, full: bool) {
        if !full {
            self.quoted = true;
        } else if !self.hit_busy {
            self.hit_busy = true;
            // To pass over what cannot be asked is no step ahead.
            if self.quoted {
                self.asked_to = self.at;
            }
        }
    }

    fn ended(self, found: bool) -> Scan {
        if self.hit_busy || found {
            return self;
        }
        Scan {
            asked_to: 0,
            // One that was kept from everybody before a quote had no turn.
            completed_scan: self.quoted || self.from > 0,
            ..self
        }
    }
}

impl Entry<'_> {
    /// Asks one provider's pack, at the place the work is for. Only the pack's own act may name that place.
    pub(super) fn ask_provider(
        &self,
        operation: Name,
        provider: &Name,
        place: &Place,
        ask: &impl Serialize,
    ) -> Result<Vec<u8>, Refusal> {
        let mut call = PortCall::new(RENT, operation).filled_by(provider.clone());
        if self.own() {
            call = call.at(*place);
        }
        self.core.call_port(&call, &encode(ask), None).answered()
    }

    fn quote(&self, ask: &QuoteAsk, quotes: &Quotes) -> Result<QuoteReply, Blocked> {
        let asked = encode(ask);
        if let Some(said) = quotes.0.borrow().get(&asked) {
            return said.clone().map_err(blocked);
        }
        if quotes.are_used_up() {
            let most = QUOTES_MAX as u64;
            return Err(short(words::BUSY, most + 1, most));
        }
        let said = self.ask_provider(op::QUOTE, &ask.ctx.provider, &ask.ctx.place, ask);
        let read = |bytes: Vec<u8>| read_whole::<QuoteReply>(&bytes).ok_or(words::BAD_FORM);
        let said = said.map_err(|refusal| refusal.word).and_then(read);
        quotes.0.borrow_mut().insert(asked, said.clone());
        said.map_err(blocked)
    }

    /// What would be chosen for the work now, and why. No row is written.
    pub(super) fn plan_for(
        &self,
        work: Work<'_>,
        book: &Book,
        view: FundingView,
        quotes: Option<&Quotes>,
    ) -> Plan {
        self.plan_from(work, book, view, quotes, 0).0
    }

    /// The same of the chains from this one on, and how far it came with them.
    pub(super) fn plan_from(
        &self,
        work: Work<'_>,
        book: &Book,
        view: FundingView,
        quotes: Option<&Quotes>,
        from: u32,
    ) -> (Plan, Scan) {
        let settings = Settings(self.cx);
        let most = settings.candidates_max();
        let mut scan = Scan {
            from,
            asked_to: from,
            ..Scan::default()
        };
        let mut bids = self.bids(work, book, quotes, false, &mut scan);
        // Another pack is asked at the act's own place alone.
        if self.cx.place == *work.place {
            bids.extend(self.home_bids(work, book));
        }
        let mut plan = decide(&bids, view, most, self.cx.at);
        // A cash price is asked for only where it will be shown, and once all that costs none was asked for.
        if view != FundingView::NonCash || (plan.pick.is_none() && !scan.hit_busy) {
            bids.extend(self.bids(work, book, quotes, true, &mut scan));
            plan = decide(&bids, view, most, self.cx.at);
        }
        let scan = scan.ended(plan.pick.is_some());
        (plan, scan)
    }

    /// What the chains that cost cash come to, or those that cost none. One count goes through them all, those that
    /// cost none first, so that an attempt that goes on in another pass leaves none out.
    fn bids(
        &self,
        work: Work<'_>,
        book: &Book,
        quotes: Option<&Quotes>,
        cash: bool,
        scan: &mut Scan,
    ) -> Vec<Bid> {
        let mut bids = Vec::new();
        let chains = book.chains(work.place, self.cx.at);
        let mut turn: Vec<_> = chains
            .iter()
            .map(|chain| (chain, book.purse(chain, self.cx.at, work.permit)))
            .collect();
        turn.sort_by_key(|(_, purse)| purse.is_cash());
        // Where fewer stand than were counted, it starts anew.
        let first = Some(scan.from as usize).filter(|first| *first < turn.len());
        for (n, (chain, purse)) in (0..).zip(&turn).skip(first.unwrap_or(0)) {
            if purse.is_cash() == cash {
                scan.at = n;
                bids.extend(self.bids_of(work, book, chain, purse, quotes, scan));
            }
        }
        bids
    }

    /// What one chain of one account comes to for the work.
    fn bids_of(
        &self,
        work: Work<'_>,
        book: &Book,
        chain: &Chain<'_>,
        purse: &Purse<'_>,
        quotes: Option<&Quotes>,
        scan: &mut Scan,
    ) -> Vec<Bid> {
        let (account, now) = (chain.account, self.cx.at);
        // The tranche a draw reaches is the first that has anything left: what is drawn there does not move it.
        let standing = purse.standing(now).ok();
        let marginal = standing.and_then(|standing| standing.marginal());
        let (bucket, policy) = chain.tranches[marginal.unwrap_or(0)];
        let unit = bucket.pay.as_ref().map(|pay| pay.unit.clone());
        let none = |blocked| Bid {
            funding: bucket.tier.clone(),
            unit: unit.clone(),
            ..Bid::none(account.at(), blocked)
        };
        if let Err(why) = self.before_the_quote(work, book, chain, purse) {
            return vec![none(vec![why])];
        }
        let (Some(quotes), Some(pay)) = (quotes, &bucket.pay) else {
            return Vec::new();
        };
        let ask = QuoteAsk {
            v: V1,
            ctx: offer::ctx(work.place, account),
            spec: work.spec.clone(),
            trust: work.trust,
            class: String::new(),
            region: String::new(),
            unit: pay.unit.clone(),
            funding: bucket.tier.clone(),
            offers_max: OFFERS_MAX,
        };
        let reply = self.quote(&ask, quotes);
        scan.saw(reply.as_ref().err().is_some_and(Quotes::is_full));
        let reply = match reply {
            Ok(reply) => reply,
            Err(why) => return vec![none(vec![why])],
        };
        let wanted = Wanted {
            spec: work.spec,
            trust: work.trust,
            unit: &pay.unit,
            funding: &bucket.tier,
            volumes: reply.capabilities.volumes,
        };
        let mut bids: Vec<Bid> = Vec::new();
        for mut one in reply.offers.into_iter().take(OFFERS_MAX as usize) {
            let mut bid = made!(Bid: one => class region maximum; ..none(Vec::new()));
            let drawn = || {
                work.rule.map_or(Ok(()), |rule| offer::ruled(&one, rule))?;
                let (_, reached) = purse.admit(&one, work.spec.ext.keep_ms, now)?;
                if purse.is_cash() {
                    self.cash_fits(&one, book, bucket, policy)?;
                }
                Ok(reached)
            };
            let fit = offer::sound(&one, account, wanted, now)
                .and_then(|fit| Ok((fit, drawn().map_err(|why| vec![why])?)));
            one.bucket = Some((bucket.bucket, bucket.period));
            one.pay = Some(pay.clone());
            match fit {
                Ok((fit, reached)) => {
                    let facts = facts(&one, fit, chain, bucket.owner_pref, &reached);
                    bid.key = rank::key(facts, &asked(self, work));
                }
                Err(why) => bid.blocked = why,
            }
            let offer = Box::new(one);
            bid.take = Some(Take::Remote { offer });
            bids.push(bid);
        }
        if !reply.denials.is_empty() {
            bids.push(none(reply.denials));
        }
        bids
    }

    /// Everything that speaks against the account before its provider is asked.
    pub(super) fn before_the_quote(
        &self,
        work: Work<'_>,
        book: &Book,
        chain: &Chain<'_>,
        purse: &Purse<'_>,
    ) -> Result<(), Blocked> {
        let (settings, account, now) = (Settings(self.cx), chain.account, self.cx.at);
        let no = |word: Name| Err(blocked(word));
        let set = |word: Name, key: Name| {
            Err(Blocked {
                key: Some(key),
                ..blocked(word)
            })
        };
        if !settings.allows(&account.provider) {
            return set(words::PROVIDER_NOT_ALLOWED, key::PROVIDERS_ALLOWED);
        }
        if !account.enabled_for_create {
            return no(words::ACCOUNT_OFF);
        }
        if !account.data_classes.contains(&work.spec.ext.data_class) {
            return no(words::DATA_CLASS);
        }
        if !account.egress.contains(&work.spec.ext.network_egress) {
            return no(words::EGRESS);
        }
        // An order bound to a machine, a device or a cap of the vault's own is one for an owned machine.
        let limits = work.limits;
        if !(limits.machines.is_empty() && limits.devices.is_empty() && limits.caps.is_empty()) {
            return no(words::UNSUPPORTED);
        }
        if purse.is_cash() {
            if !settings.cash_enabled() {
                return set(words::CASH_OFF, key::CASH_ENABLED);
            }
            if !settings.trusted_with_cash(&account.provider, &account.provider_pin, account.trust)
            {
                return set(words::CASH_OFF, key::RENT_FILLED_BY_TRUSTED);
            }
        } else {
            let rule = work.rule.ok_or_else(|| blocked(words::NO_DRAW_RULE))?;
            if !super::catalog::names_all(chain, &rule.buckets) {
                return no(words::DRAW_RULE);
            }
        }
        for domain in permit::domains_of(account) {
            let row = book.domain(&domain);
            let row = row.ok_or_else(|| blocked(words::NOT_BOUND))?;
            // A plan places nothing: that another order is being placed there now is nothing against it.
            match work.permit {
                Some(permit) => permit::may_lock(row, &permit.key)?,
                None => permit::is_open(row)?,
            }
        }
        let denied = work.permit.map_or(&[][..], |permit| &permit.rejected);
        if let Some(until) = cooling(denied, account, now) {
            return Err(Blocked {
                clears_at: Some(until),
                ..blocked(words::COOLDOWN)
            });
        }
        let open = u64::from(book.open_of(account, work.permit)) + 1;
        at_most(words::ACCOUNT_FULL, open, account.max_open.into())?;
        spec::well_formed(work.spec)?;
        if !work.spec.ext.volume_mounts.is_empty() {
            book.stores(account, work.spec, now, work.permit)?;
        }
        match purse.status(now) {
            (DomainStatus::Open, _) => Ok(()),
            (_, why) => Err(why.unwrap_or_else(|| blocked(words::STOP_NEW))),
        }
    }
}

/// Leaves the reasons and takes the figures: how much is left on a balance is the Owner's to know.
pub(super) fn without_figures(plan: &mut Plan) {
    let candidates = plan.candidates.iter_mut().map(|one| &mut one.blocked);
    let cash = plan.cash.iter_mut().map(|one| {
        one.cap_left = None;
        &mut one.blocked
    });
    candidates.chain(cash).flatten().for_each(without_needs);
    let keys = plan.candidates.iter_mut();
    let keys = keys.filter_map(|one| one.key.as_mut());
    keys.chain(plan.pick.as_mut().map(|one| &mut one.key))
        .for_each(|key| key.leftover_above_floor = 0);
}

pub(super) fn without_needs(why: &mut Blocked) {
    (why.needs, why.has) = (None, None);
}

/// Until when a denial holds for the account: one of its own, or one of the balance it shares with others.
fn cooling(denied: &[DenialAt], account: &AccountRow, now: Moment) -> Option<Moment> {
    let of_it = denied.iter();
    let of_it =
        of_it.filter(|one| one.domain == account.billing_domain || one.at() == account.at());
    let until = of_it.filter_map(|one| one.clears_at);
    until.filter(|at| *at > now).max()
}

pub(super) fn asked(entry: &Entry<'_>, work: Work<'_>) -> Asked {
    Asked {
        class: work.class,
        allows_interruption: work.spec.ext.preemptible == Preemptible::Allowed,
        burn_window_ms: Settings(entry.cx).burn_window_ms(),
        now: entry.cx.at,
    }
}

fn facts<'a>(
    one: &'a ComputeOffer,
    fit: Fit,
    chain: &Chain<'a>,
    owner_pref: u16,
    reached: &Reached,
) -> Facts<'a> {
    let (bucket, period) = one.bucket.unwrap_or((one.account, one.account));
    made!(Facts: one => start_bound_ms preemptible provider account workspace project maximum region class,
        chain.account => billing_domain, reached => left_above_floor;
        tier: &one.funding, burn_by: Some(reached.burn_by), owner_pref, chain: chain.tranches[0].0.chain, bucket,
        period, unit: Some(&one.unit), machine: one.account, devices: fit.devices,
        offer_digest: idem::offer_digest(one))
}
