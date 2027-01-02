//! What costs cash: one exact offer is asked for, explained to the Owner, and paid by him alone. The ask holds no money
//! and calls no provider; his yes to it is used up in the write that asks the provider, and is good for nothing else.

use super::book::{Book, drawn_on};
use super::lease::Paid;
use super::offers::{Quotes, Work};
use super::place::in_time;
use super::{Cut, Entry, Settings, answer, not_found, refuse, stale, written};
use crate::forms::kit::idem;
use crate::forms::rent::ComputeOffer;
use crate::forms::seen::{
    AskExplained, Blocked, CashExplainArgs, CashOption, CashRequest, FundingView, RentCashArgs,
};
use crate::forms::stored::{self, Kept};
use crate::forms::{
    AttemptPhase, BillUnitClass, CashYesRow, Closed, CreditBucketRow, FundingPolicyRow, OfAccount,
    PermitRow, TerminationMode, V1,
};
use crate::names::{unit, words};
use crate::offer::is_cash;
use crate::spec::{at_most, blocked};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Expected};

fn no_yes(why: &str) -> Refusal {
    refuse(words::NO_YES, why)
}

/// The first moment of the month this moment is in, by the calendar of UTC: the one window the vault's own cap on cash
/// counts in, whichever bucket is drawn on.
pub fn month_of(now: Moment) -> Moment {
    const DAY_MS: u64 = 86_400_000;
    // Counted in eras of 400 years from a first of March, so that a leap day ends a year.
    let days = now.0 / DAY_MS + 719_468;
    let of_era = days % 146_097;
    let year = (of_era - of_era / 1_460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let of_month = of_year - (153 * month + 2) / 5;
    let first = (now.0 / DAY_MS).saturating_sub(of_month);
    Moment(first.saturating_mul(DAY_MS))
}

impl Entry<'_> {
    /// What the Owner's caps leave for cash: over the whole vault in this month, and under the bucket's policy since the
    /// bucket opened. What is not closed counts in full in both, however long ago it was made. The line has a cap of
    /// its own, which the core holds.
    pub(super) fn cash_left(
        &self,
        book: &Book,
        bucket: &CreditBucketRow,
        policy: &FundingPolicyRow,
    ) -> u64 {
        let spent = |since: Moment, on: Option<Id>| {
            let paid = book.boxes.iter().filter(|one| {
                one.unit.class == BillUnitClass::Cash
                    && on.is_none_or(|balance| one.billing_domain == balance)
            });
            let amounts = paid.map(|one| match one.closed {
                Some(Closed::Returned { .. }) => 0,
                Some(Closed::Charged { at, amount } | Closed::Disputed { at, amount }) => {
                    if at >= since { amount } else { 0 }
                }
                None => one.maximum.max(one.invoice.map_or(0, |asked| asked.amount)),
            });
            amounts.fold(0, u64::saturating_add)
        };
        let vault = Settings(self.cx).cash_cap();
        let vault = vault.saturating_sub(spent(month_of(self.cx.at), None));
        let own = spent(bucket.opens_at, Some(bucket.billing_domain));
        vault.min(policy.cash_cap.saturating_sub(own))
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
        at_most(words::CAP_REACHED, offer.maximum, left)
    }

    /// `compute.cash.request`: runs only once the Owner answered it, and then writes his yes to this one offer.
    pub(super) fn request_cash(&self) -> Result<Answer, Refusal> {
        let a: CashRequest = self.args()?;
        let owners = self.core.owners()?;
        let asker = [self.cx.actor.id, self.cx.for_whom.id];
        if asker[0] != asker[1] || owners.contains(&asker[0]) {
            let why = "an Owner does not ask himself, and nobody asks for another";
            return Err(no_yes(why));
        }
        let by = self.core.settled_by();
        let theirs = |one: &Id| owners.contains(one) && !asker.contains(one);
        if !by.contains(&a.owner) || !by.iter().all(theirs) {
            return Err(no_yes("the Owner it names did not answer it himself"));
        }
        let digest = idem::offer_digest(&a.offer);
        let paid = made!(Paid: a => key round effect permit_rev; offer_digest: digest);
        let due = self.due(&paid, AttemptPhase::AwaitYes, unit::USD_CENT)?;
        if due.offer.pay.as_ref().map(|pay| pay.payer) != Some(a.owner) {
            return Err(no_yes("the line is another Owner's"));
        }
        let before = self.find::<CashYesRow>(&stored::cash_yes(&a.key, a.round), Cut::All);
        if before.is_some() {
            return Err(refuse(words::YES_USED, "this offer had its answer"));
        }
        let yes = made!(CashYesRow: a => key round effect owner;
            offer_digest: digest, request_act: self.cx.act, answerers: by,
            expires: due.offer.expires.min(due.offer.latest_accept), consumed_by: None);
        let seen = Expected::Version(due.row.version());
        let batch = yes.over(due.row.place, None).expect(a.permit_rev.row, seen);
        Ok(written(a.key.order, words::RECORDED, batch))
    }

    /// `compute.lease.rent_cash_usd`: the Owner pays, in person, for the very offer he said yes to, once.
    pub(super) fn rent_cash(&self) -> Result<Answer, Refusal> {
        self.by_the_owner()?;
        let a: RentCashArgs = self.args()?;
        let paid = made!(Paid: a => key round effect offer_digest permit_rev;);
        let due = self.due(&paid, AttemptPhase::AwaitYes, unit::USD_CENT)?;
        let at = stored::cash_yes(&a.key, a.round);
        let found = self.find::<CashYesRow>(&at, Cut::Inside);
        let (row, yes) = found.ok_or_else(|| no_yes("nobody said yes to this offer"))?;
        if yes.consumed_by.is_some() {
            return Err(refuse(words::YES_USED, "the yes was used"));
        }
        if a.yes_rev != yes.rev(&row) {
            return Err(stale("the yes"));
        }
        let owner = self.cx.actor.id;
        let exact = (yes.offer_digest, yes.effect) == (a.offer_digest, a.effect)
            && yes.owner == owner
            && yes.answerers.contains(&owner)
            && self.cx.at < yes.expires
            && is_cash(&due.offer.funding);
        if !exact {
            return Err(no_yes(
                "the yes is to another offer, of another person, or over",
            ));
        }
        let used = CashYesRow {
            consumed_by: Some(self.cx.act),
            ..yes
        };
        self.rent(due, Some(a.yes_rev), used.again(&row))
    }

    /// `compute.cash.explain`: what the Owner reads before he answers. It shows the offer as it was frozen with the
    /// attempt when it was asked for, byte for byte the one his yes names and never a newer one, and says beside it
    /// whether that very offer could still be had. Nothing of it is the asker's word, but for the purpose the order was
    /// placed with.
    pub(super) fn explain_cash(&self) -> Result<Answer, Refusal> {
        let a: CashExplainArgs = self.args()?;
        let none = || not_found("offer that costs cash");
        let found = self.find::<PermitRow>(&stored::permit(&a.key), Cut::Inside);
        let (row, permit) = found.ok_or_else(none)?;
        let his = row.place == self.cx.place && self.holds(&permit.actor, &permit.beneficiary);
        let offer = permit.plan.clone().filter(|one| is_cash(&one.funding));
        let offer = offer.filter(|_| his && permit.round == a.round);
        let offer = offer.ok_or_else(none)?;
        let digest = idem::offer_digest(&offer);
        let frozen = Some(idem::effect_id(&permit.key, permit.round, &digest));
        if permit.effect != frozen {
            return Err(stale("the offer"));
        }

        let book = Book::read(self);
        let rule = self.rule_of(&permit);
        let work = Work::of(&permit, rule.as_ref());
        let quotes = Quotes::default();
        let mut plan = self.plan_for(work, &book, FundingView::ShowCash, Some(&quotes));
        // The whole of it is compared, its moments too: whatever drifted is another offer, and needs another ask.
        let waits = permit.phase == AttemptPhase::AwaitYes
            && in_time(&offer, self.cx.at)
            && book.approved(&offer).as_ref() == Some(&permit.approved);
        let still = |one: &CashOption| one.blocked.is_empty() && one.offer_digest == digest;
        let still_exact = waits && plan.cash.iter().any(still);
        if !self.is_owner() {
            super::offers::without_figures(&mut plan);
        }
        let account = book.account(offer.at()).ok_or_else(none)?;
        let owner = self.is_owner().then_some(&permit.key.place);
        let seen = AskExplained {
            v: V1,
            requester: permit.actor,
            purpose: permit.work.purpose.clone(),
            spec: permit.work.spec.clone(),
            offer_digest: digest,
            filler: account.trust,
            cap_left: owner.and_then(|place| self.cap_left(&offer, place, &book)),
            offer,
            why_not_free: plan.candidates,
            free_by: plan.free_by,
            still_exact,
        };
        Ok(answer(&seen, Batch::new()))
    }

    /// What the caps leave on the bucket this offer draws on.
    pub(super) fn cap_left(&self, offer: &ComputeOffer, place: &Place, book: &Book) -> Option<u64> {
        let chains = book.chains(place, self.cx.at);
        let (_, bucket, policy) = drawn_on(&chains, offer)?;
        Some(self.cash_left(book, bucket, policy))
    }
}
