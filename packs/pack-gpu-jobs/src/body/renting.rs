//! A rented box: money can leave here. The Gate holds the amount of the frame on the payer's line before this
//! body runs and gives it back when the body refuses. A provider is asked only under an account that
//! `gpu.rent.accounts` names for the paying line, and only when it ends a box by itself.

use super::{Call, answer, not_answered, numbered, refuse};
use crate::forms::{AttemptRow, BoxOutcome, BoxRef, BoxRow, BoxState, OrderRow, OutputRow, RentArgs, RentDown, RentQuoteAsk, RentState, RentTerms, RentUp, WorkloadRow};
use crate::{keys, kinds, ports, purposes, quote, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, RowKey};
use core_pack_api::{Amount, Answer, LineRead, PortAnswer};

/// `gpu.box.rent`: a box for one attempt of one order.
pub(super) fn rent(call: &Call) -> Result<Answer, Refusal> {
    let args: RentArgs = call.args()?;
    let now = call.cx.at;
    let order: OrderRow = call.row(&RowKey::by_id(kinds::ORDER, args.order)).ok_or_else(|| refuse(words::NO_SUCH_ORDER, "no order of this id is placed here"))?;
    let (Some(cutoff_ms), Some(money)) = (order.cutoff_ms, call.input.money.as_ref()) else { return Err(refuse(words::CUTOFF_NEEDED, "a rented attempt names its cutoff, its amount and its payer's line")) };
    let (Amount::Given(amount), LineRead::Line(line)) = (&money.amount, &money.line) else { return Err(refuse(words::QUOTE_SHORT, "a rent names its amount and its payer's line in the frame")) };
    // The account must be named for the paying line; with no entry, no account is used.
    let entry = format!("{}/{}", args.provider, args.account.to_hex());
    let lines = call.setting(&keys::RENT_ACCOUNTS).and_then(Value::as_map).and_then(|map| map.get(&entry)).and_then(Value::as_list).unwrap_or_default();
    if !lines.iter().any(|value| value.as_text() == Some(line.to_hex().as_str())) {
        return Err(refuse(words::NO_ACCOUNT, format!("the Setting {} names no entry `{entry}` for this line", keys::RENT_ACCOUNTS)));
    }
    let terms: RentTerms = match call.ask_port(ports::RENT, ports::RENT_QUOTE, &args.provider, &RentQuoteAsk { account: args.account, request: order.request.clone(), class: args.class, region: args.region }) {
        Ok(terms) => terms,
        Err(other) => return not_answered(other),
    };
    // A provider that cannot end a box by itself is not asked for one.
    if !terms.provider_ends_box {
        return Err(refuse(words::BOX_HAS_NO_END, "the provider does not end a box by itself at an asked end"));
    }
    if quote::is_stale(&terms, now, call.setting_int(&keys::QUOTE_VALID_MS, 600_000)) {
        return Err(refuse(words::QUOTE_STALE, format!("the provider's terms are older than the Setting {} allows", keys::QUOTE_VALID_MS)));
    }
    // CHOICE[GQ-4]: the disk is kept inside the quote: the kept time is part of the span that is held.
    let keep_ms = call.setting_int(&keys::RENT_KEEP_OUTPUT_MS, 43_200_000);
    // No quote: the cutoff is zero, or the sum leaves the range of the numbers. That is the order's cutoff to mend,
    // not an amount that is short.
    let quoted = quote::quote(&terms, cutoff_ms, keep_ms, now).ok_or_else(|| refuse(words::CUTOFF_NEEDED, "a rented attempt names a cutoff above zero whose quote can be counted"))?;
    if quoted.amount > *amount {
        return Err(refuse(words::QUOTE_SHORT, "the amount held does not cover the quote of the box"));
    }
    let box_id = Id::of(purposes::BOX, &[call.cx.act.as_bytes()]);
    let up = RentUp { key: box_id, account: args.account, class: terms.class.clone(), region: terms.region.clone(), ends_at: quoted.ends_at, link: Vec::new() };
    let (state, resource, machine) = match call.ask_port::<_, RentState>(ports::RENT, ports::RENT_UP, &args.provider, &up) {
        Ok(RentState::Up { resource, machine, .. }) => (BoxState::Up, Some(resource), machine),
        Ok(RentState::Refused { word }) => return Err(refuse(word, "the provider refused the box")),
        // What became of the request is not known: the hold stays, and the look-up settles the box.
        Ok(_) | Err(PortAnswer::DoneNotAtHand(_)) => (BoxState::Asked, None, None),
        Err(other) => return not_answered(other),
    };
    // CHOICE[GQ-3]: a box goes with its job: it is for one attempt, and is let go after it.
    let row = BoxRow { provider: args.provider, account: args.account, line: *line, order: args.order, n: args.n, state, resource, machine, ends_at: quoted.ends_at, keep_until: None, rate: terms.rate, quote: quoted.amount, hold: None };
    let batch = Batch::new().put(call.draft(RowKey::by_id(kinds::BOX, box_id), &row)?);
    Ok(Answer { batch, ..answer(&BoxOutcome { box_id, state, ends_at: quoted.ends_at }) })
}

/// `gpu.box.let_go`: a box is not let go before the outputs of its attempt are held in the vault or the kept
/// time has passed.
pub(super) fn let_go(call: &Call) -> Result<Answer, Refusal> {
    let BoxRef { box_id } = call.args()?;
    let key = RowKey::by_id(kinds::BOX, box_id);
    let row: BoxRow = call.row(&key).ok_or_else(|| refuse(words::NO_SUCH_BOX, "no box of this id is rented here"))?;
    if row.state == BoxState::Gone {
        return Ok(answer(&BoxOutcome { box_id, state: row.state, ends_at: row.ends_at }));
    }
    let attempt: Option<AttemptRow> = call.row(&numbered(kinds::ATTEMPT, row.order, row.n));
    let ended_at = attempt.as_ref().filter(|attempt| attempt.end.is_some()).map(|attempt| attempt.started_at.0.saturating_add(attempt.end.as_ref().map_or(0, |end| end.occupied_ms)));
    let kept_enough = ended_at.is_some_and(|at| call.cx.at >= Moment(at.saturating_add(call.setting_int(&keys::RENT_KEEP_OUTPUT_MS, 43_200_000))));
    let declared = call.row::<OrderRow>(&RowKey::by_id(kinds::ORDER, row.order)).and_then(|order| call.row::<WorkloadRow>(&RowKey::by_id(kinds::WORKLOAD, order.workload))).map(|pinned| pinned.pin.outputs).unwrap_or_default();
    let held = ended_at.is_some() && declared.iter().all(|name| call.row::<OutputRow>(&super::orders::output_key(row.order, row.n, name)).is_some_and(|output| output.refused.is_none()));
    if !held && !kept_enough {
        return Err(refuse(words::OUTPUTS_NOT_HELD, format!("the outputs of the box's attempt are not held in the vault yet, and the time of the Setting {} has not passed", keys::RENT_KEEP_OUTPUT_MS)));
    }
    let state = match call.ask_port::<_, RentState>(ports::RENT, ports::RENT_DOWN, &row.provider, &RentDown { key: box_id, account: row.account, resource: row.resource.clone() }) {
        Ok(RentState::Gone { .. } | RentState::NotThere) => BoxState::Gone,
        Ok(_) | Err(PortAnswer::DoneNotAtHand(_)) => BoxState::LettingGo,
        Err(other) => return not_answered(other),
    };
    let batch = Batch::new().put(call.draft(key, &BoxRow { state, ..row.clone() })?);
    Ok(Answer { batch, ..answer(&BoxOutcome { box_id, state, ends_at: row.ends_at }) })
}
