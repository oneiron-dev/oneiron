//! What is chosen of everything that was offered, and what is said of the rest. What is blocked never stands in the
//! way of what is not, cash is listed apart and never chosen, and the order in which the offers came changes nothing.

use crate::forms::kit::idem;
use crate::forms::seen::{
    Blocked, Candidate, CashOption, FundingView, Pick, Plan, RankKey, Take, Why, WhyKind,
};
use crate::forms::{BillUnit, FundingTier, V1};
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
    fn is_cash(&self) -> bool {
        matches!(self.funding, FundingTier::OnDemandCash { .. })
    }

    /// Its key, if it may be taken.
    fn open(&self) -> Option<&RankKey> {
        let may = self.blocked.is_empty() && self.take.is_some() && !self.is_cash();
        self.key.as_ref().filter(|_| may)
    }

    fn candidate(&self) -> Candidate {
        Candidate {
            provider: self.provider.clone(),
            account: self.account,
            class: self.class.clone(),
            region: self.region.clone(),
            funding: self.funding.clone(),
            unit: self.unit.clone(),
            maximum: self.maximum,
            key: self.open().cloned(),
            blocked: self.blocked.clone(),
        }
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
    let mut open: Vec<(&RankKey, &Bid)> = free
        .iter()
        .filter_map(|bid| Some((bid.open()?, *bid)))
        .collect();
    open.sort_by(|a, b| a.0.cmp(b.0));
    open.dedup_by(|a, b| a.0 == b.0);
    let best = open.first();
    let pick = best.and_then(|(key, bid)| {
        let take = bid.take.clone()?;
        Some(Pick {
            key: (*key).clone(),
            take,
        })
    });
    let mut shut: Vec<Candidate> = free
        .iter()
        .filter(|bid| bid.open().is_none())
        .map(|bid| bid.candidate())
        .collect();
    shut.sort_by_key(|one| crate::forms::encode(one));
    shut.dedup();
    let free_by = shut
        .iter()
        .filter(|_| pick.is_none())
        .flat_map(|one| &one.blocked);
    let free_by = free_by
        .filter_map(|why| why.clears_at)
        .filter(|at| *at > now)
        .min();
    let mut options: Vec<CashOption> = Vec::new();
    if view == FundingView::ShowCash || pick.is_none() {
        options = cash.iter().filter_map(|bid| cash_option(bid)).collect();
        options.sort_by_key(|one| (!one.blocked.is_empty(), one.offer.maximum, one.offer_digest));
        options.dedup();
    }
    let mut why = Vec::new();
    if !open
        .iter()
        .any(|(_, bid)| bid.funding == FundingTier::FreeLocal)
    {
        why.push(Why {
            kind: WhyKind::NoOwnedFit,
            over: None,
            picked: 0,
            other: 0,
        });
    }
    if let Some((first, _)) = best {
        why.extend(
            open.iter()
                .skip(1)
                .take(most)
                .map(|(key, _)| rank::why(first, key)),
        );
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
