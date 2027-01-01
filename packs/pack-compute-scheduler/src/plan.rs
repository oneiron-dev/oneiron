//! What is chosen of everything that was offered, and what is said of the rest. What is blocked never stands in the
//! way of what is not, cash is listed apart and never chosen, and the order in which the offers came changes nothing.

use crate::forms::kit::idem;
use crate::forms::seen::{
    Blocked, Candidate, CashOption, FundingView, Pick, Plan, RankKey, Take, Why, WhyKind,
};
use crate::forms::{BillUnit, FundingTier, V1};
use crate::offer::is_cash;
use crate::rank;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;

/// One thing that could be taken, or that could not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bid {
    pub provider: Name,
    pub account: Id,
    pub class: String,
    pub region: String,
    pub funding: FundingTier,
    pub unit: Option<BillUnit>,
    pub maximum: u64,
    /// What it would be; `None`: it did not get as far as an offer.
    pub take: Option<Take>,
    /// Its place in the order; read only while nothing blocks it.
    pub key: Option<RankKey>,
    pub blocked: Vec<Blocked>,
}

impl Bid {
    /// Nothing that could be taken there, for these reasons.
    pub fn none((provider, account): (&Name, &Id), blocked: Vec<Blocked>) -> Bid {
        Bid {
            provider: provider.clone(),
            account: *account,
            class: String::new(),
            region: String::new(),
            funding: FundingTier::FreeLocal,
            unit: None,
            maximum: 0,
            take: None,
            key: None,
            blocked,
        }
    }

    fn is_cash(&self) -> bool {
        is_cash(&self.funding)
    }

    /// Its key, if it may be taken.
    fn open(&self) -> Option<&RankKey> {
        let may = self.blocked.is_empty() && self.take.is_some() && !self.is_cash();
        self.key.as_ref().filter(|_| may)
    }

    fn candidate(&self) -> Candidate {
        made!(Candidate: self => provider account class region funding unit maximum blocked;
            key: self.open().cloned())
    }
}

/// An offer that costs cash, as it is shown.
fn cash_option(bid: &Bid) -> Option<CashOption> {
    let Some(Take::Remote { offer }) = &bid.take else {
        return None;
    };
    Some(CashOption {
        offer: (**offer).clone(),
        offer_digest: idem::offer_digest(offer),
        cap_left: None,
        blocked: bid.blocked.clone(),
    })
}

/// Chooses. `most` bounds what is listed, and never what is looked at.
pub fn decide(bids: &[Bid], view: FundingView, most: usize, now: Moment) -> Plan {
    let (cash, free): (Vec<&Bid>, Vec<&Bid>) = bids.iter().partition(|bid| bid.is_cash());
    let open = free.iter().filter_map(|bid| Some((bid.open()?, *bid)));
    let mut open: Vec<(&RankKey, &Bid)> = open.collect();
    open.sort_by(|a, b| a.0.cmp(b.0));
    open.dedup_by(|a, b| a.0 == b.0);
    let best = open.first();
    let pick = best.and_then(|(key, bid)| {
        let (key, take) = ((*key).clone(), bid.take.clone()?);
        Some(Pick { key, take })
    });
    let shut = free.iter().filter(|bid| bid.open().is_none());
    let mut shut: Vec<Candidate> = shut.map(|bid| bid.candidate()).collect();
    shut.sort_by_key(crate::forms::encode);
    shut.dedup();
    let waits = shut.iter().filter(|_| pick.is_none());
    let waits = waits.flat_map(|one| &one.blocked);
    let clears = waits.filter_map(|why| why.clears_at);
    let free_by = clears.filter(|at| *at > now).min();
    let mut options: Vec<CashOption> = Vec::new();
    if view == FundingView::ShowCash || pick.is_none() {
        options = cash.iter().filter_map(|bid| cash_option(bid)).collect();
        options.sort_by_key(|one| (!one.blocked.is_empty(), one.offer.maximum, one.offer_digest));
        options.dedup();
    }
    let mut why = Vec::new();
    let owned = |bid: &Bid| bid.funding == FundingTier::FreeLocal;
    if !open.iter().any(|(_, bid)| owned(bid)) {
        why.push(Why {
            kind: WhyKind::NoOwnedFit,
            over: None,
            picked: 0,
            other: 0,
        });
    }
    if let Some((first, _)) = best {
        let rest = open.iter().skip(1).take(most);
        why.extend(rest.map(|(key, _)| rank::why(first, key)));
    }
    let all = open.iter().map(|(_, bid)| bid.candidate()).chain(shut);
    let mut candidates: Vec<Candidate> = all.take(most.saturating_add(1)).collect();
    let more = candidates.len() > most || options.len() > most;
    candidates.truncate(most);
    options.truncate(most);
    Plan {
        v: V1,
        at: now,
        pick,
        candidates,
        why,
        cash: options,
        free_by,
        more,
    }
}
