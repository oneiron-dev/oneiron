//! One attempt paid from credit or from a pool: every check the pack cannot make, the hold, and the act under it.

use crate::evidence::{Proven, kept, prove};
use crate::{Admitted, Prove, Taken, cash::said_yes, need, refuse};
use core_base::{fingerprint::Id, fingerprint::Purpose, register::Name, register::Refusal};
use core_gate::meter::{End, Mode, Quote, Restriction, Scope, Stage};
use core_gate::{Gate, types::CallAnswer, types::CallId, types::CallReq, types::Times};
use core_line::{HeldFor, HoldRequest, IssuerRequest};
use core_pack_api::{ActInput, decls::grant::Holder};
use forms_compute::names::{unit, verb, words};
use forms_compute::{AttemptKey, AttemptPhase, BillUnitClass, CashRisk, DenialAt, FundingTier, Revision, V1, encode};
use forms_compute::{kit::idem, rent::ComputeOffer, seen::RentCashArgs, seen::RentCreditArgs};
use pack_compute_scheduler::forms::{AccountRow, PermitRow, stored};
use pack_compute_scheduler::ledger::account_name;

/// Reserves what the offer in the attempt's permit may cost and runs the act that rents it. Cash is refused here.
pub fn admit(gate: &mut Gate, key: &AttemptKey, times: Times, prove: Prove) -> Taken {
    take_up(gate, key, None, times, prove)
}

/// `yes`: the Owner's, where the attempt is paid in cash. What is refused leaves no hold behind, and so does what was
/// held for it before a stop.
pub(crate) fn take_up(gate: &mut Gate, key: &AttemptKey, yes: Option<&Revision>, times: Times, by: Prove) -> Taken {
    let found = kept::<PermitRow>(&gate.store_snapshot(), &stored::permit(key))?;
    let permit = &found.1;
    let phase = yes.map_or(AttemptPhase::Issuing, |_| AttemptPhase::AwaitYes);
    let free = |of: &ComputeOffer| {
        let tier = matches!(of.funding, FundingTier::OnDemandCash { .. });
        of.cash == CashRisk::Impossible && of.unit.class != BillUnitClass::Cash && !tier
    };
    let free = yes.is_some() || permit.plan.as_ref().is_none_or(free);
    need(free, words::CASH_POSSIBLE, "it could cost money: the Owner alone pays that")?;
    need(permit.phase == phase && permit.cancel.is_none(), words::BUSY, "the attempt does not wait for this")?;
    let paid = prove(gate, &found, times).and_then(|ready| {
        let verb = yes.map_or_else(|| verb_of(&ready), |yes| said_yes(gate, &ready, yes, times))?;
        let (request, quote) = act(gate, &ready, (verb, yes), times, by);
        let held = gate.reserve_metered(&request, &quote, times)?;
        match gate.call_metered(request, &quote, &held, times) {
            CallAnswer::Done { .. } => Ok(Admitted::Claimed { effect: ready.effect }),
            CallAnswer::Held { held, .. } => Ok(Admitted::Asked { held }),
            CallAnswer::Refused { refusal, .. } => Err(refusal),
        }
    });
    paid.or_else(|refusal| denied(gate, permit, refusal, times))
}

/// The verb that pays in exactly this unit.
fn verb_of(ready: &Proven) -> Result<Name, Refusal> {
    let pays = [
        (BillUnitClass::Credit, unit::USD_MICRO, verb::LEASE_RENT_CREDIT_USD),
        (BillUnitClass::Credit, unit::JPY_MICRO, verb::LEASE_RENT_CREDIT_JPY),
        (BillUnitClass::ComputeSeconds, unit::SECOND, verb::LEASE_RENT_SECONDS),
    ];
    let of = &ready.offer.unit;
    let found = pays.into_iter().find(|(class, name, _)| (class, name) == (&of.class, &of.name));
    found.map(|one| one.2).ok_or_else(|| refuse(words::LINE_MISMATCH, "no verb pays in its unit"))
}

/// The one act that pays for the offer, and the hold it stands on.
fn act(gate: &Gate, of: &Proven, (verb, yes): (Name, Option<&Revision>), times: Times, by: Prove) -> (CallReq, Quote) {
    let Proven { permit, offer, line, .. } = of;
    let (v, key, round, effect, permit_rev) = (V1, permit.key, permit.round, of.effect, of.permit_rev.clone());
    let offer_digest = idem::offer_digest(offer);
    let args = match yes.cloned() {
        None => encode(&RentCreditArgs { v, key, round, effect, offer_digest, permit_rev }),
        Some(yes_rev) => encode(&RentCashArgs { v, key, round, effect, offer_digest, permit_rev, yes_rev }),
    };
    let call = CallId(idem::call_id(&verb, &effect, &args));
    let input = ActInput { payer: Some(line.line.0), amount: Some(offer.maximum), args, ..ActInput::default() };
    let request = CallReq {
        call,
        verb,
        input: input.encode(),
        presented: by(&gate.challenge_for(call, times)),
        // Credit is drawn for the one whose line pays, whoever holds the issuer's key. Cash its payer pays in person.
        for_whom: yes.is_none().then(|| Holder::person(line.payer)),
        place: key.place,
    };
    // The rows bind this one act. Tied to the account, they would bind every later act on it to this bucket for good.
    let (cap, pinned) = (offer.maximum, permit.approved.iter().cloned());
    let pinned = pinned.map(|Revision { row, version }| Restriction { scope: Scope::Tree(effect), row, version, cap });
    let (unit, held_for) = (line.unit.clone(), HeldFor::Act(call.0));
    let hold = HoldRequest { line: line.line, amount: offer.maximum, unit, held_for };
    let quote = Quote {
        request: IssuerRequest { issuer: line.issuer, generation: line.generation, hold },
        effect,
        client: line.issuer,
        person: line.payer,
        provider: offer.provider.to_string(),
        account: account_name(&offer.account),
        parents: vec![effect],
        mode: Mode::Measured,
        quantum_ms: 1_000,
        units: 1,
        restrictions: pinned.collect(),
    };
    (request, quote)
}

/// What is held for the attempt goes back, and the attempt is denied. Where nothing is, or where it may have been sent,
/// the refusal stands as it is.
fn denied(gate: &mut Gate, permit: &PermitRow, refusal: Refusal, times: Times) -> Taken {
    let back = permit.effect.map_or(Ok(None), |effect| give_back(gate, effect, times))?;
    let Some((offer, _)) = permit.plan.as_ref().zip(back) else { return Err(refusal) };
    let (provider, account) = (offer.provider.clone(), offer.account);
    let found = kept::<AccountRow>(&gate.store_snapshot(), &stored::account(&provider, &account));
    let domain = found.map_or(account, |(_, one)| one.billing_domain);
    let (round, word, at) = (permit.round, refusal.word, times.authority);
    Ok(Admitted::Denied(DenialAt { round, domain, provider, account, word, at, clears_at: None }))
}

/// Gives back what is held for the effect, if no request was ever journalled under it. Done twice it is the same end.
pub(crate) fn give_back(gate: &mut Gate, effect: Id, times: Times) -> Result<Option<End>, Refusal> {
    let read = gate.read_metered(effect, times)?;
    let Some(read) = read.filter(|read| read.stage == Stage::Held && read.intents.is_empty()) else { return Ok(None) };
    let lease = &read.admission.lease;
    let unsent = Purpose::new("compute.admission.unsent.v1");
    let end = End::NotSent { evidence: Id::of(unsent, &[&effect.to_stored(), &lease.hold.0.to_stored()]) };
    gate.finish_metered(lease, &end, times).map(|_| Some(end))
}
