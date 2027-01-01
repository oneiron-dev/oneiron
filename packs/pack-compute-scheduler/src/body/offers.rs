//! What can be had for a piece of work now: each chain of credit the draw rule names, and what the provider behind it
//! offers. Whatever is known without asking a provider is checked before one is asked.

use super::book::{Book, Chain};
use super::{Entry, Settings};
use crate::forms::kit::idem;
use crate::forms::rent::{ComputeOffer, QuoteAsk, QuoteReply};
use crate::forms::seen::{Blocked, FundingView, Plan, Take};
use crate::forms::{
    CodeTrust, ComputeSpec, DenialAt, DomainStatus, DrawRuleRow, FundingTier, Limits, OrderClass,
    PermitRow, Preemptible, V1, encode, read_whole,
};
use crate::ledger::Purse;
use crate::names::{RENT, key, op, words};
use crate::offer::{self, Wanted};
use crate::plan::{Bid, decide};
use crate::rank::{self, Asked, Facts};
use crate::spec::{blocked, short};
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
    pub fn are_used_up(&self) -> bool {
        self.0.borrow().len() >= QUOTES_MAX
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

    fn quote(&self, ask: &QuoteAsk, quotes: &Quotes) -> Result<QuoteReply, Name> {
        let asked = encode(ask);
        if let Some(said) = quotes.0.borrow().get(&asked) {
            return said.clone();
        }
        if quotes.are_used_up() {
            return Err(words::BUSY);
        }
        let said = self
            .ask_provider(op::QUOTE, &ask.ctx.provider, &ask.ctx.place, ask)
            .map_err(|refusal| refusal.word)
            .and_then(|bytes| read_whole::<QuoteReply>(&bytes).ok_or(words::BAD_FORM));
        quotes.0.borrow_mut().insert(asked, said.clone());
        said
    }

    /// What would be chosen for the work now, and why. No row is written.
    pub(super) fn plan_for(
        &self,
        work: Work<'_>,
        book: &Book,
        view: FundingView,
        quotes: Option<&Quotes>,
    ) -> Plan {
        let settings = Settings(self.cx);
        let most = settings.candidates_max();
        let mut bids = self.bids(work, book, quotes, false);
        // Another pack is asked at the act's own place alone.
        if self.cx.place == *work.place {
            bids.extend(self.home_bids(work, book));
        }
        let free = decide(&bids, view, most, self.cx.at);
        // A cash price is asked for only where it will be shown.
        if free.pick.is_some() && view == FundingView::NonCash {
            return free;
        }
        bids.extend(self.bids(work, book, quotes, true));
        decide(&bids, view, most, self.cx.at)
    }

    fn bids(&self, work: Work<'_>, book: &Book, quotes: Option<&Quotes>, cash: bool) -> Vec<Bid> {
        let mut bids = Vec::new();
        for chain in book.chains(work.place, self.cx.at) {
            let purse = book.purse(&chain, self.cx.at, work.permit);
            if purse.is_cash() == cash {
                bids.extend(self.bids_of(work, book, &chain, &purse, quotes));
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
    ) -> Vec<Bid> {
        let (account, now) = (chain.account, self.cx.at);
        // The tranche a draw reaches is the first that has anything left: what is drawn there does not move it.
        let marginal = purse
            .standing(now)
            .ok()
            .and_then(|standing| standing.marginal());
        let (bucket, policy) = chain.tranches[marginal.unwrap_or(0)];
        let none = |blocked: Vec<Blocked>| Bid {
            provider: account.provider.clone(),
            account: account.account,
            class: String::new(),
            region: String::new(),
            funding: bucket.tier.clone(),
            unit: bucket.pay.as_ref().map(|pay| pay.unit.clone()),
            maximum: 0,
            take: None,
            key: None,
            blocked,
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
        let reply = match self.quote(&ask, quotes) {
            Ok(reply) => reply,
            Err(word) => return vec![none(vec![blocked(word)])],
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
            let mut bid = Bid {
                class: one.class.clone(),
                region: one.region.clone(),
                maximum: one.maximum,
                ..none(Vec::new())
            };
            let fit = offer::sound(&one, account, wanted, now).and_then(|_| {
                let ruled = work.rule.map_or(Ok(()), |rule| offer::ruled(&one, rule));
                ruled
                    .and_then(|()| purse.admit(&one, now))
                    .map_err(|why| vec![why])
            });
            let fit = fit.and_then(|fit| match purse.is_cash() {
                true => self
                    .cash_fits(&one, book, bucket, policy)
                    .map(|()| fit)
                    .map_err(|why| vec![why]),
                false => Ok(fit),
            });
            one.bucket = Some((bucket.bucket, bucket.period));
            one.pay = Some(pay.clone());
            match fit {
                Ok((_, reached)) => {
                    let burn_by = Some(reached.burn_by);
                    let left = reached.left_above_floor;
                    bid.key = rank::key(
                        facts(&one, chain, bucket.owner_pref, burn_by, left),
                        &asked(self, work),
                    );
                }
                Err(why) => bid.blocked = why,
            }
            bid.take = Some(Take::Remote {
                offer: Box::new(one),
            });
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
            let named = |bucket| {
                rule.buckets
                    .iter()
                    .any(|id| super::catalog::names(bucket, id))
            };
            if !chain.tranches.iter().all(|(bucket, _)| named(bucket)) {
                return no(words::DRAW_RULE);
            }
        }
        for domain in permit::domains_of(account) {
            let row = book
                .domain(&domain)
                .ok_or_else(|| blocked(words::NOT_BOUND))?;
            // A plan places nothing: that another order is being placed there now is nothing against it.
            match work.permit {
                Some(permit) => permit::may_lock(row, &permit.key)?,
                None => permit::is_open(row)?,
            }
        }
        let denied = work.permit.map_or(&[][..], |permit| &permit.rejected);
        if let Some(until) = cooling(denied, &account.provider, &account.account, now) {
            return Err(Blocked {
                clears_at: Some(until),
                ..blocked(words::COOLDOWN)
            });
        }
        let open = book.open_of(account, work.permit);
        if open >= account.max_open {
            return Err(short(
                words::ACCOUNT_FULL,
                u64::from(open) + 1,
                u64::from(account.max_open),
            ));
        }
        spec::well_formed(work.spec)?;
        if !work.spec.ext.volume_mounts.is_empty() {
            book.stores(account, work.spec, work.permit)?;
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
}

pub(super) fn without_needs(why: &mut Blocked) {
    (why.needs, why.has) = (None, None);
}

/// Until when a denial of this account holds for the attempt.
fn cooling(denied: &[DenialAt], provider: &Name, account: &Id, now: Moment) -> Option<Moment> {
    let of_it = denied
        .iter()
        .filter(|one| one.provider == *provider && one.account == *account);
    of_it
        .filter_map(|one| one.clears_at)
        .filter(|at| *at > now)
        .max()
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
    chain: &Chain<'a>,
    owner_pref: u16,
    burn_by: Option<Moment>,
    left_above_floor: u64,
) -> Facts<'a> {
    let tier: &FundingTier = &one.funding;
    let (bucket, period) = one.bucket.unwrap_or((one.account, one.account));
    Facts {
        tier,
        burn_by,
        owner_pref,
        start_bound_ms: one.start_bound_ms,
        preemptible: one.preemptible,
        provider: one.provider.clone(),
        billing_domain: chain.account.billing_domain,
        account: one.account,
        workspace: one.workspace,
        project: one.project,
        chain: chain.tranches[0].0.chain,
        bucket,
        period,
        unit: Some(&one.unit),
        maximum: one.maximum,
        left_above_floor,
        region: one.region.clone(),
        class: one.class.clone(),
        machine: one.account,
        devices: Vec::new(),
        offer_digest: idem::offer_digest(one),
    }
}
