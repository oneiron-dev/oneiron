//! One attempt paid from cash: only on the Owner's own yes to this exact offer, and only by the Owner.

use crate::evidence::{Proven, kept};
use crate::{Prove, Taken, admit::take_up, need, refuse};
use core_base::{register::Name, register::Refusal};
use core_checkin::{AskRow, AskState, Reply, SettledBy, TABLE_ASK};
use core_gate::{Gate, types::CallId, types::Times};
use core_gate_read::judge::{effect_of, held_of};
use core_pack_api::ActInput;
use core_people::{PersonKind, person::read_person};
use core_rows::store::View;
use core_setting::Value;
use forms_compute::names::{key as keys, unit, verb, words};
use forms_compute::{AttemptKey, BillUnitClass, FundingTier, Revision, TerminationMode, V1, encode};
use forms_compute::{kit::idem, seen::CashRequest};
use pack_compute_scheduler::forms::CashYesRow;
use pack_compute_scheduler::forms::stored::{self, Kept};

/// As [`crate::admit`], from cash. `yes` is the row of the Owner's one yes as they saw it, and `owner` the proof of the
/// Owner's device: a rule, a silence or a standing answer is no yes.
pub fn admit_cash(gate: &mut Gate, key: &AttemptKey, yes: &Revision, times: Times, owner: Prove) -> Taken {
    take_up(gate, key, Some(yes), times, owner)
}

/// Everything a payment in cash rests on beside the line, and the verb that makes it.
pub(crate) fn said_yes(gate: &Gate, of: &Proven, seen: &Revision, times: Times) -> Result<Name, Refusal> {
    let (view, permit, offer) = (gate.store_snapshot(), &of.permit, &of.offer);
    let on = gate.machine_setting_in_force(&keys::CASH_ENABLED) == Some(Value::Bool(true));
    need(on, words::CASH_OFF, "cash is off")?;
    let cap = gate.machine_setting_in_force(&keys::CASH_CAP);
    let fits = matches!(cap, Some(Value::Int(cap)) if i128::from(cap) >= offer.maximum.into());
    need(fits, words::CAP_REACHED, "the vault's cap on cash is less")?;
    let cash = (offer.unit.class, &offer.unit.name) == (BillUnitClass::Cash, &unit::USD_CENT)
        && matches!(offer.funding, FundingTier::OnDemandCash { .. });
    need(cash, words::LINE_MISMATCH, "the offer is not in cash")?;
    let ends = matches!(offer.termination, TerminationMode::ProviderHardEnd { .. });
    need(ends, words::UNSUPPORTED, "its provider does not surely end it")?;
    let (at, yes) = kept::<CashYesRow>(&view, &stored::cash_yes(&permit.key, permit.round))?;
    need(yes.consumed_by.is_none(), words::YES_USED, "the yes was used")?;
    need(*seen == yes.rev(&at), words::STALE_ROW, "it is not the yes that stands")?;
    let exact = (yes.key, yes.round, yes.effect) == (permit.key, permit.round, of.effect)
        && (yes.offer_digest, yes.owner) == (idem::offer_digest(offer), of.line.payer)
        && times.authority < yes.expires;
    need(exact, words::NO_YES, "the yes is to another offer, or over")?;

    let call = CallId(yes.request_act);
    let asks = asks_of(&view, call);
    let [ask] = asks.as_slice() else { return Err(refuse(words::NO_YES, "no one ask stands behind the yes")) };
    need(answered_in_person(gate, &view, ask, &yes), words::NO_YES, "the Owner did not answer this once, in person")?;
    // What was asked, byte for byte, under a limit of the Owner's that is still in force.
    let (key, round, effect, owner) = (permit.key, permit.round, of.effect, yes.owner);
    let asked_under = |auth_rev: &Revision| {
        let (offer, permit_rev, auth_rev) = (offer.clone(), of.permit_rev.clone(), auth_rev.clone());
        let args = encode(&CashRequest { v: V1, key, round, offer, effect, owner, permit_rev, auth_rev });
        let input = ActInput { args, ..ActInput::default() };
        effect_of(call, &verb::CASH_REQUEST, &input.encode(), &key.place) == ask.act.effect
    };
    need(of.authorities.iter().any(asked_under), words::NO_YES, "it was not asked under a signed limit in force")?;
    Ok(verb::LEASE_RENT_CASH_USD)
}

/// Whether the act of this call may still run on an answer: its ask waits, or has a go that is not used up.
pub(crate) fn may_run(view: &dyn View, call: CallId) -> bool {
    let over = |ask: &AskRow| ask.state.is_closed() || ask.state == AskState::Spent;
    let go = |ask: &AskRow| ask.settlement.as_ref().is_none_or(|said| said.reply.is_go());
    asks_of(view, call).iter().any(|ask| !over(ask) && go(ask))
}

/// Every ask that was opened for the act of this call.
fn asks_of(view: &dyn View, call: CallId) -> Vec<AskRow> {
    let rows = view.scan(&TABLE_ASK, b"").into_iter();
    rows.filter_map(|(_, row)| row.read()).filter(|ask: &AskRow| ask.act.held_act == held_of(call).0).collect()
}

/// One approval of this one act, used up by it: no standing answer, no silence, no window, and nobody against it. Who
/// gave it are Owners, each a human, and none of them asked.
fn answered_in_person(gate: &Gate, view: &dyn View, ask: &AskRow, yes: &CashYesRow) -> bool {
    let Some(said) = &ask.settlement else { return false };
    let in_person = said.by.iter().all(|one| {
        let human = read_person(view, one).is_some_and(|row| row.kind == PersonKind::Human);
        // A quorum counts a standing yes as well.
        let once = ask.votes.get(one) == Some(&Reply::ApproveOnce);
        human && once && gate.is_owner_person(one.0) && *one != ask.asker
    });
    let theirs = yes.answerers.contains(&yes.owner) && said.by.iter().map(|one| &one.0).eq(&yes.answerers);
    let alone = !ask.window_passed && ask.objections.is_empty() && said.proof.is_some();
    let once = (ask.state, said.reply, said.how) == (AskState::Spent, Reply::ApproveOnce, SettledBy::Answer);
    in_person && theirs && alone && once && said.effect == ask.act.effect
}
