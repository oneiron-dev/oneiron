//! The paid act of one attempt. The issuer holds the money first and calls it; the body reads the hold back from the
//! Gate, compares every part of it with the offer that was chosen, and asks that one provider, once. The write that
//! says so and the provider's own request are one commit: a refusal leaves neither.

use super::book::Book;
use super::offers::Work;
use super::place::in_time;
use super::{Cut, Entry, Settings, lease_id, refuse, stale, written};
use crate::forms::kit::idem;
use crate::forms::rent::{ComputeOffer, RentState, Up};
use crate::forms::seen::RentCreditArgs;
use crate::forms::stored::{self, Kept};
use crate::forms::{
    AccountRow, AttemptKey, AttemptPhase, BillUnit, BillUnitClass, BoxUsageRow, CashRisk,
    CreditBucketRow, FundingPolicyRow, FundingTier, LeaseRow, LeaseStateRow, MeterLink,
    PayerBinding, PermitRow, Revision, Route, RouteRow, V1, encode, read_exact,
};
use crate::ledger::account_name;
use crate::names::{RENT, op, unit, verb, words};
use crate::permit::{self, Move};
use crate::{leak, offer};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::gate_facts::{EffectMoney, LeaseSeen};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Row};
use core_pack_api::{Amount, Answer, BoundEnvelope, LineRead, PortCall};

/// What a paid act names: the attempt, the round and the offer, and the row it saw them in.
pub(super) struct Paid<'a> {
    pub key: &'a AttemptKey,
    pub round: u32,
    pub effect: &'a Id,
    pub offer_digest: &'a Id,
    pub permit_rev: &'a Revision,
}

/// What a paid act rests on, every part of it compared.
pub(super) struct Due {
    pub row: Row,
    pub permit: PermitRow,
    pub offer: ComputeOffer,
    pub account: AccountRow,
    pub bucket: CreditBucketRow,
    pub policy: FundingPolicyRow,
}

/// The class of a unit of this pack. Each paid verb takes one unit, so the class is no caller's to say.
fn class_of(unit: &Name) -> BillUnitClass {
    match unit {
        unit if *unit == unit::SECOND => BillUnitClass::ComputeSeconds,
        unit if *unit == unit::USD_CENT => BillUnitClass::Cash,
        _ => BillUnitClass::Credit,
    }
}

fn changed(why: &str) -> Refusal {
    refuse(words::OFFER_CHANGED, why)
}

impl Entry<'_> {
    pub(super) fn rent_credit(&self, unit: Name) -> Result<Answer, Refusal> {
        let a: RentCreditArgs = self.args()?;
        let paid = Paid {
            key: &a.key,
            round: a.round,
            effect: &a.effect,
            offer_digest: &a.offer_digest,
            permit_rev: &a.permit_rev,
        };
        let due = self.due(&paid, AttemptPhase::Issuing, unit)?;
        let costs = matches!(due.offer.funding, FundingTier::OnDemandCash { .. })
            || due.offer.unit.class == BillUnitClass::Cash
            || due.offer.cash != CashRisk::Impossible;
        if costs {
            let why = "the offer could cost money: the Owner alone pays that";
            return Err(refuse(words::CASH_POSSIBLE, why));
        }
        self.rent(due, None, Batch::new())
    }

    /// The attempt as the act names it, exactly as it was chosen, with everything it rests on as it stands now: what
    /// was taken back or tightened since lets nothing through.
    pub(super) fn due(
        &self,
        paid: &Paid<'_>,
        phase: AttemptPhase,
        unit: Name,
    ) -> Result<Due, Refusal> {
        Settings(self.cx).must_be_enabled()?;
        if self.core.called_by_a_body() {
            let why = "a program does not pay";
            return Err(refuse(words::NOT_OWN_ACT, why));
        }
        let at = stored::permit(paid.key);
        let found = self.find::<PermitRow>(&at, Cut::Inside);
        let (row, permit) = found.ok_or_else(|| super::not_found("attempt"))?;
        if row.place != self.cx.place || permit.key.place != self.cx.place {
            return Err(super::not_found("attempt"));
        }
        let seen = Revision {
            row: at,
            version: row.version(),
        };
        if *paid.permit_rev != seen {
            return Err(stale("the attempt"));
        }
        if permit.phase != phase || permit.cancel.is_some() || permit.round != paid.round {
            let why = "the attempt does not wait for this act";
            return Err(refuse(words::BUSY, why));
        }
        let offer = permit.plan.clone();
        let offer = offer.ok_or_else(|| changed("nothing was chosen for the attempt"))?;
        let digest = idem::offer_digest(&offer);
        let effect = idem::effect_id(&permit.key, permit.round, &digest);
        let same = digest == *paid.offer_digest
            && effect == *paid.effect
            && permit.effect.as_ref() == Some(&effect);
        if !same {
            return Err(changed("the act is about another offer"));
        }
        if !in_time(&offer, self.cx.at) {
            let why = "the offer can no longer be taken up";
            return Err(refuse(words::OFFER_EXPIRED, why));
        }
        let unit = BillUnit {
            class: class_of(&unit),
            name: unit,
        };
        let pays = offer.pay.as_ref();
        if offer.unit != unit || pays.is_none_or(|pay| pay.unit != unit) {
            let why = "the offer is priced in another unit than this verb pays in";
            return Err(refuse(words::LINE_MISMATCH, why));
        }
        self.still_stands(row, permit, offer)
    }

    /// Everything the choice was made on, read again.
    fn still_stands(
        &self,
        row: Row,
        permit: PermitRow,
        offer: ComputeOffer,
    ) -> Result<Due, Refusal> {
        let now = self.cx.at;
        let no = |why: crate::forms::seen::Blocked| {
            refuse(
                why.word,
                "what the offer rests on no longer lets it through",
            )
        };
        let book = Book::read(self);
        let chains = book.chains(&permit.key.place, now);
        let mut drawn = chains.iter().filter(|chain| {
            (&chain.account.provider, &chain.account.account) == (&offer.provider, &offer.account)
        });
        let of_it = drawn.find_map(|chain| {
            let mut tranches = chain.tranches.iter();
            let drawn = tranches.find(|(one, _)| Some((one.bucket, one.period)) == offer.bucket);
            drawn.map(|(bucket, policy)| (chain, *bucket, *policy))
        });
        let (chain, bucket, policy) =
            of_it.ok_or_else(|| changed("the bucket it draws on is not enrolled here"))?;
        let account = chain.account;
        let same = account.provider_pin == offer.provider_pin
            && (account.workspace, account.project) == (offer.workspace, offer.project)
            && bucket.pay == offer.pay
            && bucket.tier == offer.funding;
        if !same {
            return Err(changed("the account or its bucket was enrolled anew"));
        }
        let rule = self.rule_of(&permit);
        let work = Work {
            rule: rule.as_ref(),
            ..Work::of(&permit)
        };
        let purse = book.purse(chain, now, Some(&permit));
        self.before_the_quote(work, &book, chain, &purse)
            .map_err(no)?;
        if let (Some(rule), false) = (&rule, purse.is_cash()) {
            offer::ruled(&offer, rule).map_err(no)?;
        }
        purse.admit(&offer, now).map_err(no)?;
        if purse.is_cash() {
            self.cash_fits(&offer, &book, bucket, policy).map_err(no)?;
        }
        Ok(Due {
            account: account.clone(),
            bucket: bucket.clone(),
            policy: policy.clone(),
            row,
            permit,
            offer,
        })
    }

    /// The hold this very act stands on, every part of it as the offer says. The Gate alone knows it.
    fn held_for(&self, due: &Due, effect: Id) -> Result<LeaseSeen, Refusal> {
        let EffectMoney::Reserved(held) = self.money_of(effect, &self.cx.place)? else {
            let why = "no money is held for this act";
            return Err(refuse(words::NO_LINE, why));
        };
        let PayerBinding {
            line,
            unit,
            payer,
            generation,
            issuer: _,
        } = due.offer.pay.as_ref().ok_or_else(|| changed("no line"))?;
        let framed = self.input.money.as_ref().is_some_and(|money| {
            money.amount == Amount::Given(due.offer.maximum)
                && money.unit == unit.name
                && money.line == LineRead::Line(*line)
        });
        let exact = held.own
            && framed
            && (held.line, held.generation) == (*line, *generation)
            && (held.amount, &held.unit) == (due.offer.maximum, &unit.name)
            && (held.payer, held.person) == (*payer, *payer)
            && held.provider == due.offer.provider.as_str()
            && held.account == account_name(&due.offer.account);
        let why = "the hold is not exactly what the offer needs";
        exact
            .then_some(held)
            .ok_or_else(|| refuse(words::LINE_MISMATCH, why))
    }

    /// Asks the provider, once, and writes what then may stand. `yes` is the Owner's yes that `beside` uses up.
    pub(super) fn rent(
        &self,
        due: Due,
        yes: Option<Revision>,
        beside: Batch,
    ) -> Result<Answer, Refusal> {
        let (now, place) = (self.cx.at, due.row.place);
        let (permit, offer, account) = (&due.permit, &due.offer, &due.account);
        let effect = permit.effect.ok_or_else(|| changed("no effect"))?;
        let held = self.held_for(&due, effect)?;
        let create_key = idem::create_key(&effect);
        let up = Up {
            v: V1,
            ctx: offer::ctx(&place, account),
            create_key,
            effect,
            // Byte for byte the one its digest and its effect name.
            offer: offer.clone(),
            spec: permit.work.spec.clone(),
            link: Vec::new(),
        };
        let bound = BoundEnvelope::of_row(
            stored::permit(&permit.key),
            due.row.version(),
            self.cx.actor.id,
        );
        let call = PortCall::new(RENT, op::UP).filled_by(offer.provider.clone());
        let said = self.core.call_port(&call, &encode(&up), Some(&bound));
        let said = read_exact::<RentState>(&said.answered()?);
        if said != Some(RentState::Requested) {
            let why = format!("the provider did not take the create: {said:?}");
            return Err(refuse(words::DENIED_BY_PROVIDER, why));
        }

        let busy = || refuse(words::BUSY, "the attempt is elsewhere");
        let domains = permit::domains_of(account);
        let asked = Move::Request {
            meter: MeterLink {
                line: held.line,
                generation: held.generation,
                hold: held.hold,
                take: held.take,
                effect,
            },
            yes,
            domains: domains.clone(),
        };
        let next = permit::step(permit, asked, now).map_err(|_| busy())?;
        let mut batch = beside.and(next.over(place, Some(&due.row)));
        // What is shared is written over the version the checks read: of two draws on it one is refused.
        for id in &domains {
            let found = self.find(&stored::domain(id), Cut::All);
            let (row, domain) = found.ok_or_else(busy)?;
            let taken = permit::lock(&domain, &permit.key).map_err(|_| busy())?;
            let freed = permit::unlock(&taken, &permit.key).ok_or_else(busy)?;
            batch = batch.and(freed.over(row.place, Some(&row)));
        }
        let route = RouteRow {
            key: permit.key,
            to: Route::RemoteCompute {
                permit_round: permit.round,
            },
        };
        // The offer ends so much after the last moment it can be taken: taken sooner, it ends sooner. What was held pays
        // for no more.
        let span = offer.ends_at.0.saturating_sub(offer.latest_accept.0);
        let stop_by = Moment(now.0.saturating_add(span)).min(offer.ends_at);
        let lease = LeaseRow {
            lease: lease_id(&effect),
            key: permit.key,
            round: permit.round,
            effect,
            create_key,
            holder: permit.beneficiary,
            provider: offer.provider.clone(),
            account: offer.account,
            class: offer.class.clone(),
            region: offer.region.clone(),
            isolation: offer.isolation,
            unit: offer.unit.clone(),
            maximum: offer.maximum,
            purpose: permit.work.purpose.clone(),
            made_at: now,
            stop_by,
        };
        let state = LeaseStateRow {
            lease: lease.lease,
            state: RentState::Requested,
            started_at: None,
            last_used: now,
            done: false,
            ending: None,
        };
        let made = BoxUsageRow {
            create_key,
            effect,
            lease: lease.lease,
            key: permit.key,
            provider: offer.provider.clone(),
            account: offer.account,
            billing_domain: account.billing_domain,
            storage_domain: account.storage_domain,
            quota_domain: account.quota_domain,
            unit: offer.unit.clone(),
            maximum: offer.maximum,
            peak_per_hour: offer.facts.peak_per_hour,
            vcpus: offer.facts.vcpus,
            slots: offer.facts.slots,
            resource: None,
            machine: None,
            made_at: now,
            stop_by,
            policy: due.bucket.policy.clone(),
            gone_at: None,
            billed_ms: None,
            invoice: None,
            closed: None,
        };
        batch = batch
            .and(route.over(place, None))
            .and(lease.over(place, None))
            .and(state.over(place, None))
            .and(made.over(place, None));
        // The guard is about what may stand there, which no erase of the lease takes away.
        let made_key = made.row_key();
        let ends = leak::ends_at(stop_by, now, &due.policy);
        Ok(written(lease.lease, words::ASKED, batch).arming(verb::LEASE_EXPIRE, made_key, ends))
    }
}
