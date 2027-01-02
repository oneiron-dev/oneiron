//! The paid act of one attempt. The issuer holds the money first and calls it; the body reads the hold back from the
//! Gate, compares every part of it with the offer that was chosen, and asks that one provider, once. The write that
//! says so and the provider's own request are one commit: a refusal leaves neither.

use super::book::Book;
use super::offers::Work;
use super::place::in_time;
use super::{Cut, Entry, Settings, lease_id, refuse, stale, written};
use crate::forms::kit::idem;
use crate::forms::rent::{ComputeOffer, RentState, Up};
use crate::forms::seen::{Blocked, RentCreditArgs};
use crate::forms::stored::{self, Kept};
use crate::forms::{
    AccountRow, AttemptKey, AttemptPhase, BillUnit, BillUnitClass, BoxUsageRow, CashRisk,
    CreditBucketRow, FundingPolicyRow, LeaseRow, LeaseStateRow, MeterLink, OfAccount, PayerBinding,
    PermitRow, Revision, Route, RouteRow, V1, encode, read_exact,
};
use crate::ledger::{self, account_name};
use crate::names::{RENT, op, unit, verb, words};
use crate::offer::{self, Wanted};
use crate::permit::{self, Move};
use crate::{leak, spec::blocked};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::gate_facts::{EffectMoney, LeaseSeen};
use core_pack_api::rows::store::{Batch, Row};
use core_pack_api::{Amount, Answer, BoundEnvelope, LineRead, PortCall};

/// What a paid act names: the attempt, the round and the offer, and the row it saw them in.
pub(super) struct Paid {
    pub key: AttemptKey,
    pub round: u32,
    pub effect: Id,
    pub offer_digest: Id,
    pub permit_rev: Revision,
}

/// What a paid act rests on, every part of it compared.
pub(super) struct Due {
    pub row: Row,
    pub permit: PermitRow,
    pub offer: ComputeOffer,
    pub account: AccountRow,
    pub bucket: CreditBucketRow,
    pub policy: FundingPolicyRow,
    /// What is written with the attempt: the volumes it mounts.
    pub beside: Batch,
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
        let paid = made!(Paid: a => key round effect offer_digest permit_rev;);
        let due = self.due(&paid, AttemptPhase::Issuing, unit)?;
        let costs = offer::is_cash(&due.offer.funding)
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
    pub(super) fn due(&self, paid: &Paid, phase: AttemptPhase, unit: Name) -> Result<Due, Refusal> {
        Settings(self.cx).must_be_enabled()?;
        if self.core.called_by_a_body() {
            let why = "a program does not pay";
            return Err(refuse(words::NOT_OWN_ACT, why));
        }
        let at = stored::permit(&paid.key);
        let found = self.find::<PermitRow>(&at, Cut::Inside);
        let (row, permit) = found.ok_or_else(|| super::not_found("attempt"))?;
        if row.place != self.cx.place || permit.key.place != self.cx.place {
            return Err(super::not_found("attempt"));
        }
        if paid.permit_rev != permit.rev(&row) {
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
        let same = (digest, effect) == (paid.offer_digest, paid.effect);
        if !same || permit.effect != Some(effect) {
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
        let why = "what the offer rests on no longer lets it through";
        let no = |blocked: Blocked| refuse(blocked.word, why);
        let book = Book::read(self);
        let chains = book.chains(&permit.key.place, now);
        let drawn = super::book::drawn_on(&chains, &offer);
        let drawn = drawn.filter(|(chain, ..)| chain.account.at() == offer.at());
        let (chain, bucket, policy) =
            drawn.ok_or_else(|| changed("the bucket it draws on is not enrolled here"))?;
        let account = chain.account;
        // Any of it enrolled anew since the choice, and what was chosen is not what would be paid for.
        let same = book.approved(&offer).as_ref() == Some(&permit.approved)
            && (permit.domains.is_empty() || permit.domains == permit::domains_of(account))
            && bucket.pay == offer.pay;
        if !same {
            return Err(changed("the account or its bucket was enrolled anew"));
        }
        let rule = self.rule_of(&permit);
        let work = Work::of(&permit, rule.as_ref());
        let purse = book.purse(chain, now, Some(&permit));
        let may = self.before_the_quote(work, &book, chain, &purse);
        may.map_err(no)?;
        if let (Some(rule), false) = (&rule, purse.is_cash()) {
            offer::ruled(&offer, rule).map_err(no)?;
        }
        // Time went by since: it is asked anew whether the offer is sound, and ready and over in time.
        let quoted = ComputeOffer {
            bucket: None,
            pay: None,
            ..offer.clone()
        };
        let wanted = Wanted {
            spec: work.spec,
            trust: work.trust,
            unit: &offer.unit,
            funding: &bucket.tier,
            volumes: true,
        };
        offer::sound(&quoted, account, wanted, now).map_err(|why| {
            let first = why.into_iter().next();
            no(first.unwrap_or_else(|| blocked(words::OFFER_CHANGED)))
        })?;
        let admitted = purse.admit(&offer, work.spec.ext.keep_ms, now);
        let (_, reached) = admitted.map_err(no)?;
        // A reading since may have used a tranche up: the draw would reach another than the one it was ranked by.
        if purse.reaches(&reached) != offer.bucket {
            return Err(changed("the draw reaches another tranche by now"));
        }
        if purse.is_cash() {
            self.cash_fits(&offer, &book, bucket, policy).map_err(no)?;
        }
        Ok(Due {
            account: account.clone(),
            beside: self.mounting(&permit),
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
            && held.account == account_name(&due.offer.account)
            && ledger::held_under(&held, &self.core.grant_basis(), &due.permit.approved);
        let why = "the hold is not exactly what the offer needs";
        let held = exact.then_some(held);
        held.ok_or_else(|| refuse(words::LINE_MISMATCH, why))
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
        let (at, version) = (permit.row_key(), due.row.version());
        let bound = BoundEnvelope::of_row(at, version, self.cx.actor.id);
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
            meter: made!(MeterLink: held => line generation hold take; effect),
            yes,
            domains: domains.clone(),
        };
        let next = permit::step(permit, asked, now).map_err(|_| busy())?;
        let mut batch = beside.and(due.beside.clone()).and(next.again(&due.row));
        // What is shared is written over the version the checks read: of two draws on it one is refused.
        for id in &domains {
            let found = self.find(&stored::domain(id), Cut::All);
            let (row, domain) = found.ok_or_else(busy)?;
            let taken = permit::lock(&domain, &permit.key).map_err(|_| busy())?;
            let freed = permit::unlock(&taken, &permit.key).ok_or_else(busy)?;
            batch = batch.and(freed.again(&row));
        }
        let to = Route::RemoteCompute {
            permit_round: permit.round,
        };
        let route = RouteRow {
            key: permit.key,
            to,
        };
        let stop_by = offer::stop_by(offer, now);
        let lease = made!(LeaseRow: permit => key round, permit.work => purpose,
            offer => provider account class region isolation unit maximum;
            lease: lease_id(&effect), effect, create_key, holder: permit.beneficiary,
            made_at: now, stop_by);
        let state = LeaseStateRow {
            lease: lease.lease,
            state: RentState::Requested,
            started_at: None,
            last_used: now,
            done: false,
            ending: None,
        };
        let made = made!(BoxUsageRow: permit => key, lease => lease, offer => provider account unit maximum,
            account => billing_domain storage_domain quota_domain workspace project,
            offer.facts => peak_per_hour vcpus slots, due.bucket => policy;
            create_key, effect, made_at: now, stop_by, binding_commit: account.provider_binding_commit,
            resource: None, machine: None, gone_at: None, billed_ms: None, invoice: None, bad_posting: None,
            no_send: None, looked_at: None, closed: None);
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
