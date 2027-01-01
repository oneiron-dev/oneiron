//! What costs cash: one exact offer is asked for, explained to the Owner, and paid by him alone. The ask holds no money
//! and calls no provider; his yes to it is used up in the write that asks the provider, and is good for nothing else.

use super::book::Book;
use super::lease::Paid;
use super::offers::{Quotes, Work};
use super::place::in_time;
use super::{Cut, Entry, Settings, answer, not_found, refuse, stale, written};
use crate::forms::kit::idem;
use crate::forms::rent::ComputeOffer;
use crate::forms::seen::{
    AskExplained, Blocked, CashExplainArgs, CashRequest, FundingView, RentCashArgs,
};
use crate::forms::stored::{self, Kept};
use crate::forms::{
    AttemptPhase, BillUnitClass, CashYesRow, Closed, CreditBucketRow, FundingPolicyRow,
    FundingTier, PermitRow, TerminationMode, V1,
};
use crate::names::{unit, words};
use crate::spec::{blocked, short};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Batch, Expected};

fn no_yes(why: &str) -> Refusal {
    refuse(words::NO_YES, why)
}

/// The same terms at another moment: a provider that is asked again dates its answer anew.
fn same_terms(one: &ComputeOffer, other: &ComputeOffer) -> bool {
    let mut dated = other.clone();
    dated.quoted_at = one.quoted_at;
    dated.expires = one.expires;
    dated.latest_accept = one.latest_accept;
    dated.ends_at = one.ends_at;
    dated.facts.tariff_as_of = one.facts.tariff_as_of;
    dated == *one
}

impl Entry<'_> {
    /// What the Owner's caps leave for cash: over the whole vault and under the bucket's policy, of everything that was
    /// held or charged since the bucket opened. The line has a cap of its own, which the core holds.
    pub(super) fn cash_left(
        &self,
        book: &Book,
        bucket: &CreditBucketRow,
        policy: &FundingPolicyRow,
    ) -> u64 {
        let spent = |on: Option<Id>| {
            let paid = book.boxes().filter(|one| {
                one.unit.class == BillUnitClass::Cash
                    && one.made_at >= bucket.opens_at
                    && on.is_none_or(|balance| one.billing_domain == balance)
            });
            let amounts = paid.map(|one| match one.closed {
                Some(Closed::Returned { .. }) => 0,
                Some(Closed::Charged { amount, .. }) => amount,
                None => one.maximum,
            });
            amounts.fold(0, u64::saturating_add)
        };
        let vault = Settings(self.cx).cash_cap().saturating_sub(spent(None));
        vault.min(
            policy
                .cash_cap
                .saturating_sub(spent(Some(bucket.billing_domain))),
        )
    }

    /// Whether the Owner's bounds let this offer be paid in cash at all. They allow it; his yes alone pays it.
    pub(super) fn cash_fits(
        &self,
        offer: &ComputeOffer,
        book: &Book,
        bucket: &CreditBucketRow,
        policy: &FundingPolicyRow,
    ) -> Result<(), Blocked> {
        if !policy.cash_allowed {
            return Err(blocked(words::CASH_OFF));
        }
        // Nobody but the provider surely ends what runs up a bill.
        if !matches!(offer.termination, TerminationMode::ProviderHardEnd { .. }) {
            return Err(blocked(words::UNSUPPORTED));
        }
        let left = self.cash_left(book, bucket, policy);
        if offer.maximum > left {
            return Err(short(words::CAP_REACHED, offer.maximum, left));
        }
        Ok(())
    }

    /// `compute.cash.request`: runs only once the Owner answered it, and then writes his yes to this one offer.
    pub(super) fn request_cash(&self) -> Result<Answer, Refusal> {
        let a: CashRequest = self.args()?;
        let owners = self.core.owners()?;
        let asker = [self.cx.actor.id, self.cx.for_whom.id];
        if asker[0] != asker[1] || owners.contains(&asker[0]) {
            return Err(no_yes(
                "an Owner does not ask himself, and nobody asks for another",
            ));
        }
        let by = self.core.settled_by();
        let sound = by.contains(&a.owner)
            && by
                .iter()
                .all(|one| owners.contains(one) && !asker.contains(one));
        if !sound {
            return Err(no_yes("the Owner it names did not answer it himself"));
        }
        let digest = idem::offer_digest(&a.offer);
        let due = self.due(
            &paid_by_request(&a, &digest),
            AttemptPhase::AwaitYes,
            unit::USD_CENT,
        )?;
        if due.offer.pay.as_ref().map(|pay| pay.payer) != Some(a.owner) {
            return Err(no_yes("the line is another Owner's"));
        }
        let before = self.find::<CashYesRow>(&stored::cash_yes(&a.key, a.round), Cut::All);
        if before.is_some() {
            return Err(refuse(words::YES_USED, "this offer had its answer"));
        }
        let yes = CashYesRow {
            key: a.key,
            round: a.round,
            offer_digest: digest,
            effect: a.effect,
            owner: a.owner,
            request_act: self.cx.act,
            answerers: by,
            expires: due.offer.expires.min(due.offer.latest_accept),
            consumed_by: None,
        };
        let seen = Expected::Version(due.row.version());
        let batch = yes.over(due.row.place, None).expect(a.permit_rev.row, seen);
        Ok(written(a.key.order, words::RECORDED, batch))
    }

    /// `compute.lease.rent_cash_usd`: the Owner pays, in person, for the very offer he said yes to, once.
    pub(super) fn rent_cash(&self) -> Result<Answer, Refusal> {
        self.by_the_owner()?;
        let a: RentCashArgs = self.args()?;
        let paid = Paid {
            key: &a.key,
            round: a.round,
            effect: &a.effect,
            offer_digest: &a.offer_digest,
            permit_rev: &a.permit_rev,
        };
        let due = self.due(&paid, AttemptPhase::AwaitYes, unit::USD_CENT)?;
        let at = stored::cash_yes(&a.key, a.round);
        let found = self.find::<CashYesRow>(&at, Cut::Inside);
        let (row, yes) = found.ok_or_else(|| no_yes("nobody said yes to this offer"))?;
        if yes.consumed_by.is_some() {
            return Err(refuse(words::YES_USED, "the yes was used"));
        }
        if (&a.yes_rev.row, a.yes_rev.version) != (&at, row.version()) {
            return Err(stale("the yes"));
        }
        let owner = self.cx.actor.id;
        let exact = (yes.offer_digest, yes.effect) == (a.offer_digest, a.effect)
            && yes.owner == owner
            && yes.answerers.contains(&owner)
            && self.cx.at < yes.expires
            && matches!(due.offer.funding, FundingTier::OnDemandCash { .. });
        if !exact {
            return Err(no_yes(
                "the yes is to another offer, of another person, or over",
            ));
        }
        let used = CashYesRow {
            consumed_by: Some(self.cx.act),
            ..yes
        };
        let used = used.over(row.place, Some(&row));
        self.rent(due, Some(a.yes_rev), used)
    }

    /// `compute.cash.explain`: what the Owner reads before he answers. It is made from the attempt's own row and from
    /// what stands now; nothing of it is the asker's word, but for the purpose the order was placed with.
    pub(super) fn explain_cash(&self) -> Result<Answer, Refusal> {
        let a: CashExplainArgs = self.args()?;
        let none = || not_found("offer that costs cash");
        let found = self.find::<PermitRow>(&stored::permit(&a.key), Cut::Inside);
        let (row, permit) = found.ok_or_else(none)?;
        let his = row.place == self.cx.place && self.holds(&permit.actor, &permit.beneficiary);
        let cash = |offer: &ComputeOffer| matches!(offer.funding, FundingTier::OnDemandCash { .. });
        let offer = permit.plan.clone().filter(cash);
        let offer = offer
            .filter(|_| his && permit.round == a.round)
            .ok_or_else(none)?;

        let book = Book::read(self);
        let rule = self.rule_of(&permit);
        let work = Work {
            rule: rule.as_ref(),
            ..Work::of(&permit)
        };
        let quotes = Quotes::default();
        let mut plan = self.plan_for(work, &book, FundingView::ShowCash, Some(&quotes));
        let waits = permit.phase == AttemptPhase::AwaitYes && in_time(&offer, self.cx.at);
        let still = |one: &ComputeOffer| same_terms(&offer, one);
        let still_exact = waits
            && plan
                .cash
                .iter()
                .any(|one| one.blocked.is_empty() && still(&one.offer));
        if !self.is_owner() {
            super::offers::without_figures(&mut plan);
        }
        let account = book
            .account(&offer.provider, &offer.account)
            .ok_or_else(none)?;
        let seen = AskExplained {
            v: V1,
            requester: permit.actor,
            purpose: permit.work.purpose.clone(),
            spec: permit.work.spec.clone(),
            offer_digest: idem::offer_digest(&offer),
            filler: account.trust,
            cap_left: self
                .is_owner()
                .then(|| self.cap_left(&offer, &permit, &book))
                .flatten(),
            offer,
            why_not_free: plan.candidates,
            free_by: plan.free_by,
            still_exact,
        };
        Ok(answer(&seen, Batch::new()))
    }

    /// What the caps leave on the bucket this offer draws on.
    pub(super) fn cap_left(
        &self,
        offer: &ComputeOffer,
        permit: &PermitRow,
        book: &Book,
    ) -> Option<u64> {
        let chains = book.chains(&permit.key.place, self.cx.at);
        let mut all = chains.iter().flat_map(|chain| &chain.tranches);
        let drawn = all.find(|(one, _)| Some((one.bucket, one.period)) == offer.bucket);
        drawn.map(|(bucket, policy)| self.cash_left(book, bucket, policy))
    }
}

fn paid_by_request<'a>(a: &'a CashRequest, digest: &'a Id) -> Paid<'a> {
    Paid {
        key: &a.key,
        round: a.round,
        effect: &a.effect,
        offer_digest: digest,
        permit_rev: &a.permit_rev,
    }
}
