//! A rented box: money can leave here. The Gate holds the amount of the frame on the payer's line before this
//! body runs and gives it back when the body refuses; the amount is the provider's quote, read with `gpu.box.quote`. A provider is asked only under an account that
//! `gpu.rent.accounts` names for the paying line, and only when it ends a box by itself.

use super::{Call, answer, encode, not_answered, numbered, part, refuse};
use crate::forms::{AttemptRow, OpenRow, BoxOutcome, BoxQuote, BoxRef, BoxRow, BoxState, OrderRow, OutputRow, RentArgs, RentDown, RentQuoteAsk, RentState, RentTerms, RentUp, UpTold, WorkloadRow};
use crate::{keys, kinds, ports, purposes, quote, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, RowKey};
use core_pack_api::{Amount, Answer, LineRead, PortAnswer, PortCall};

/// The provider's terms for the order's request and the quote of a box under them, asked now; or the answer that
/// waits on a held act of the provider's pack. A provider that cannot end a box by itself is not quoted.
fn quoted(call: &Call, args: &RentArgs, order: &OrderRow) -> Result<Result<(RentTerms, quote::Quote), Answer>, Refusal> {
    let now = call.cx.at;
    let cutoff_ms = order.cutoff_ms.ok_or_else(|| refuse(words::CUTOFF_NEEDED, "a rented attempt names its cutoff"))?;
    let terms: RentTerms = match call.ask_port(ports::RENT, ports::RENT_QUOTE, &args.provider, &RentQuoteAsk { account: args.account, request: order.request.clone(), class: args.class.clone(), region: args.region.clone() }) {
        Ok(terms) => terms,
        Err(other) => return not_answered(other).map(Err),
    };
    if !terms.provider_ends_box {
        return Err(refuse(words::BOX_HAS_NO_END, "the provider does not end a box by itself at an asked end"));
    }
    if quote::is_stale(&terms, now, call.setting_int(&keys::QUOTE_VALID_MS, 600_000)) {
        return Err(refuse(words::QUOTE_STALE, format!("the provider's terms are older than the Setting {} allows", keys::QUOTE_VALID_MS)));
    }
    // CHOICE[GQ-4]: the disk is kept inside the quote: the kept time is part of the span that is held. A disk a stop
    // keeps bills at the provider (the terms' `kept_disk_rate`) until the vault lets the box go.
    let keep_ms = call.setting_int(&keys::RENT_KEEP_OUTPUT_MS, 43_200_000);
    // No quote: the cutoff is zero, or the sum leaves the range of the numbers. That is the order's cutoff to mend,
    // not an amount that is short.
    let quoted = quote::quote(&terms, cutoff_ms, keep_ms, now).ok_or_else(|| refuse(words::CUTOFF_NEEDED, "a rented attempt names a cutoff above zero whose quote can be counted"))?;
    Ok(Ok((terms, quoted)))
}

/// `gpu.box.quote`: the provider's quote of a box for an order, read before the frame of the rent is made.
pub(super) fn quote_read(call: &Call) -> Result<Answer, Refusal> {
    let args: RentArgs = call.args()?;
    let order: OrderRow = call.row(&RowKey::by_id(kinds::ORDER, args.order)).ok_or_else(|| refuse(words::NO_SUCH_ORDER, "no order of this id is placed here"))?;
    Ok(match quoted(call, &args, &order)? {
        Ok((terms, quoted)) => answer(&BoxQuote { amount: quoted.amount, ends_at: quoted.ends_at, quoted_at: terms.quoted_at }),
        Err(waits) => waits,
    })
}

/// `gpu.box.rent`: a box for one attempt of one order.
pub(super) fn rent(call: &Call) -> Result<Answer, Refusal> {
    let args: RentArgs = call.args()?;
    let order: OrderRow = call.row(&RowKey::by_id(kinds::ORDER, args.order)).ok_or_else(|| refuse(words::NO_SUCH_ORDER, "no order of this id is placed here"))?;
    let (Some(_), Some(money)) = (order.cutoff_ms, call.input.money.as_ref()) else { return Err(refuse(words::CUTOFF_NEEDED, "a rented attempt names its cutoff, its amount and its payer's line")) };
    let (Amount::Given(amount), LineRead::Line(line)) = (&money.amount, &money.line) else { return Err(refuse(words::QUOTE_SHORT, "a rent names its amount and its payer's line in the frame")) };
    // What arrives is data, not proof. The order is open; the line that pays is the line the order named; attempt
    // `n` is the order's next one, and its last one has ended; no box stands for this attempt. Each is read here
    // from the rows, before a provider is asked: two rents of one attempt would be two boxes and twice the money.
    if call.row::<OpenRow>(&part(kinds::OPEN, args.order, &[])).is_none() {
        return Err(refuse(words::ORDER_CLOSED, "a box is rented for an open order only"));
    }
    if order.rent_from != Some(*line) {
        return Err(refuse(words::NOT_THE_ORDERS_LINE, "the line in the frame is not the line the order named for a rent"));
    }
    let last = call.placements(args.order).pop().map(|(n, _)| n);
    if last.is_some_and(|n| call.row::<AttemptRow>(&numbered(kinds::ATTEMPT, args.order, n)).is_none_or(|attempt| attempt.end.is_none())) {
        return Err(refuse(words::ATTEMPT_OPEN, "an attempt of the order is open: no box is rented for the next one yet"));
    }
    let next = last.map_or(1, |n| n.saturating_add(1));
    if args.n != next {
        return Err(refuse(words::NO_SUCH_ATTEMPT, format!("a box is rented for the order's next attempt, which is attempt {next}")));
    }
    let stands = |row: &BoxRow| row.order == args.order && row.n == args.n && matches!(row.state, BoxState::Asked | BoxState::Up | BoxState::Stopped | BoxState::LettingGo | BoxState::UpNotTold | BoxState::CreateNotKnown);
    if call.rows::<BoxRow>(&kinds::BOX, &[]).iter().any(|(_, row)| stands(row)) {
        return Err(refuse(words::BOX_STANDS, "a box already stands for this attempt of the order"));
    }
    // The account must be named for the paying line; with no entry, no account is used.
    let entry = format!("{}/{}", args.provider, args.account.to_hex());
    let lines = call.setting(&keys::RENT_ACCOUNTS).and_then(Value::as_map).and_then(|map| map.get(&entry)).and_then(Value::as_list).unwrap_or_default();
    if !lines.iter().any(|value| value.as_text() == Some(line.to_hex().as_str())) {
        return Err(refuse(words::NO_ACCOUNT, format!("the Setting {} names no entry `{entry}` for this line", keys::RENT_ACCOUNTS)));
    }
    let (terms, quoted) = match quoted(call, &args, &order)? {
        Ok(quoted) => quoted,
        Err(waits) => return Ok(waits),
    };
    // The amount of a rent's frame is the provider's quote for that rent, never a ceiling: the Gate held it before
    // this body ran, and a done rent spends it whole. An order's ceiling is compared with the quote by whoever
    // makes the frame, before it is made.
    if quoted.amount > *amount {
        return Err(refuse(words::QUOTE_SHORT, "the amount held does not cover the quote of the box"));
    }
    if quoted.amount < *amount {
        return Err(refuse(words::AMOUNT_NOT_THE_QUOTE, format!("the frame carries more than the provider's quote of {}: read the quote with {} and put that amount in the frame", quoted.amount, verbs::BOX_QUOTE)));
    }
    let box_id = Id::of(purposes::BOX, &[call.cx.act.as_bytes()]);
    let up = RentUp { key: box_id, account: args.account, class: terms.class.clone(), region: terms.region.clone(), ends_at: quoted.ends_at, link: Vec::new(), terms: Some(terms.clone()) };
    // The provider is handed the terms the frame's amount was quoted by: it rents by them, or refuses with the
    // port's word `gpu.rent_terms_changed` when it no longer gives them; the hold is then given back.
    let (state, resource, machine) = match call.ask_port::<_, RentState>(ports::RENT, ports::RENT_UP, &args.provider, &up) {
        Ok(RentState::Up { resource, machine, .. }) => (BoxState::Up, Some(resource), machine),
        Ok(RentState::Refused { word }) => return Err(refuse(word, "the provider refused the box")),
        // What became of the request is not known: the hold stays, and the look-up settles the box.
        Ok(_) | Err(PortAnswer::DoneNotAtHand(_)) => (BoxState::Asked, None, None),
        Err(other) => return not_answered(other),
    };
    // CHOICE[GQ-3]: a box goes with its job: it is for one attempt, and is let go after it.
    let row = BoxRow { provider: args.provider, account: args.account, line: *line, order: args.order, n: args.n, state, resource, machine, ends_at: quoted.ends_at, keep_until: None, rate: terms.rate, quote: quoted.amount, hold: None, up_told: None, let_go_owed: false, rented_at: Some(call.cx.at) };
    let batch = Batch::new().put(call.draft(RowKey::by_id(kinds::BOX, box_id), &row)?);
    Ok(Answer { batch, ..answer(&BoxOutcome { box_id, state, ends_at: quoted.ends_at }) })
}

/// When a box is let go, for the verb and for the placing loop alike: the outputs of its attempt are held in the
/// vault, or the attempt ended and the kept time has passed; its attempt never was (its order closed with no
/// attempt of this number); or the end it was asked with has passed, whatever its attempt does then: its provider
/// ended it at that moment by itself, so the request takes nothing from an attempt and only settles the row. No
/// box is kept for ever, and before that end none is let go under an attempt that runs.
pub(super) fn may_be_let_go(call: &Call, row: &BoxRow) -> bool {
    let attempt: Option<AttemptRow> = call.row(&numbered(kinds::ATTEMPT, row.order, row.n));
    let ended_at = attempt.as_ref().filter(|attempt| attempt.end.is_some()).map(|attempt| attempt.started_at.0.saturating_add(attempt.end.as_ref().map_or(0, |end| end.occupied_ms)));
    let kept_enough = ended_at.is_some_and(|at| call.cx.at >= Moment(at.saturating_add(call.setting_int(&keys::RENT_KEEP_OUTPUT_MS, 43_200_000))));
    let declared = call.row::<OrderRow>(&RowKey::by_id(kinds::ORDER, row.order)).and_then(|order| call.row::<WorkloadRow>(&RowKey::by_id(kinds::WORKLOAD, order.workload))).map(|pinned| pinned.pin.outputs).unwrap_or_default();
    let held = ended_at.is_some() && declared.iter().all(|name| call.row::<OutputRow>(&super::orders::output_key(row.order, row.n, name)).is_some_and(|output| output.refused.is_none()));
    let never_ran = attempt.is_none() && call.row::<OpenRow>(&part(kinds::OPEN, row.order, &[])).is_none();
    held || kept_enough || never_ran || call.cx.at >= row.ends_at
}

/// One request to the box's provider to take it down, through the port: the state the answer leaves the box in.
/// Only the pack's own act names a place for the fill: the placing loop, judged at the vault's level, names the
/// place where the box's row stands, read through its view in this act (the provider keeps its own row of the box
/// there). A person's let-go is judged where it was called.
pub(super) fn taken_down(call: &Call, box_id: Id, row: &BoxRow) -> Result<BoxState, PortAnswer> {
    let down = PortCall::new(ports::RENT, ports::RENT_DOWN).filled_by(row.provider.clone());
    let down = match call.view.get(&RowKey::by_id(kinds::BOX, box_id)) {
        Some(stands) if call.own => down.at(stands.place),
        _ => down,
    };
    match call.core.call_port(&down, &encode(&RentDown { key: box_id, account: row.account, resource: row.resource.clone(), up_told: row.up_told }), None) {
        PortAnswer::Answered(bytes) if matches!(postcard::from_bytes::<RentState>(&bytes), Ok(RentState::Gone { .. } | RentState::NotThere)) => Ok(BoxState::Gone),
        // The request was made and its outcome is not known: the look-up of a later pass settles the box.
        PortAnswer::Answered(_) | PortAnswer::DoneNotAtHand(_) => Ok(BoxState::LettingGo),
        other => Err(other),
    }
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
    if !may_be_let_go(call, &row) {
        return Err(refuse(words::OUTPUTS_NOT_HELD, format!("the outputs of the box's attempt are not held in the vault yet, and the time of the Setting {} has not passed", keys::RENT_KEEP_OUTPUT_MS)));
    }
    let state = match row.up_told {
        // The word on the box's create has not come: a request to take it down now would find no box, be answered
        // as gone, and the create could still leave afterwards. The let-go is owed on the row, nothing is sent,
        // and the placing loop sends it in the pass after the word.
        None => {
            let batch = call.put_as_read(Batch::new(), call.draft(key, &BoxRow { let_go_owed: true, ..row.clone() })?);
            return Ok(Answer { batch, ..answer(&BoxOutcome { box_id, state: row.state, ends_at: row.ends_at }) });
        }
        // The create was never sent: no box was made, and there is nothing to take down.
        Some(false) => BoxState::Gone,
        Some(true) => match taken_down(call, box_id, &row) {
            Ok(state) => state,
            Err(other) => return not_answered(other),
        },
    };
    // The box's row is expected as this call read it: the placing loop writes the same row at its look-up.
    let batch = call.put_as_read(Batch::new(), call.draft(key, &BoxRow { state, let_go_owed: false, ..row.clone() })?);
    Ok(Answer { batch, ..answer(&BoxOutcome { box_id, state, ends_at: row.ends_at }) })
}

/// `gpu.box.up_told`, the entry that fills `gpu.rent.up_told`: the box's provider hands on, from the outcome entry
/// of its create, what the core told it. The word is written on the box's row, expected as read, and nothing else
/// is done here: the placing loop's next pass sends an owed let-go or ends a box that was never made. Only the
/// provider of the box is heard, in an act of its own, and only for a box that waits for the word: a second word
/// changes nothing. A create told "not confirmed" may have made a box: it is no word that settles the box, which is
/// written `CreateNotKnown` (the placing loop then asks its provider what it shows) and still waits for a word; a
/// box the Owner wrote off stays as his word left it.
pub(super) fn up_told(call: &Call) -> Result<Answer, Refusal> {
    let UpTold { key: box_id, sent, not_confirmed, .. } = call.args()?;
    let key = RowKey::by_id(kinds::BOX, box_id);
    let none = || refuse(words::NO_SUCH_BOX, "no box of this key waits here for the word on its create");
    let row: BoxRow = call.row(&key).ok_or_else(none)?;
    if !call.cx.is_own_act_of(&row.provider) {
        return Err(none());
    }
    if row.up_told.is_some() {
        return Ok(Answer::default());
    }
    let told = match (sent, not_confirmed) {
        (false, true) if matches!(row.state, BoxState::Lost | BoxState::CreateNotKnown) => return Ok(Answer::default()),
        (false, true) => BoxRow { state: BoxState::CreateNotKnown, ..row },
        _ => BoxRow { up_told: Some(sent), ..row },
    };
    let batch = call.put_as_read(Batch::new(), call.draft_beside(&key, key.clone(), &told)?);
    Ok(Answer { batch, ..Answer::default() })
}

/// `gpu.box.write_off`: the Owner ends a box whose create's word never came, or came as "not confirmed" and whose
/// provider shows no box, as he writes off an attempt whose end cannot be confirmed: not before the wait of `gpu.write_off.wait_ms` has passed since the rent. Nothing is asked
/// of the provider, whose answer before the create left proves nothing: the box is written lost by his word. Its
/// let-go stays owed: should the word "sent" still come, the placing loop sends it.
pub(super) fn write_off(call: &Call) -> Result<Answer, Refusal> {
    let BoxRef { box_id } = call.args()?;
    let key = RowKey::by_id(kinds::BOX, box_id);
    let row: BoxRow = call.row(&key).ok_or_else(|| refuse(words::NO_SUCH_BOX, "no box of this id is rented here"))?;
    if !matches!(row.state, BoxState::UpNotTold | BoxState::CreateNotKnown) || row.up_told.is_some() {
        return Err(refuse(words::BOX_STANDS, "only a box whose create's word did not come is written off: this box stands, or its word came"));
    }
    let from = row.rented_at.map_or(0, |at| at.0).saturating_add(call.setting_int(&keys::WRITE_OFF_WAIT_MS, crate::declaration::defaults::WRITE_OFF_WAIT_MS));
    if call.cx.at < Moment(from) {
        return Err(refuse(words::WRITE_OFF_TOO_EARLY, format!("the box may be written off from the moment {from}: the wait is the Setting {}", keys::WRITE_OFF_WAIT_MS)));
    }
    let batch = call.put_as_read(Batch::new(), call.draft_beside(&key, key.clone(), &BoxRow { state: BoxState::Lost, let_go_owed: true, ..row.clone() })?);
    Ok(Answer { batch, ..answer(&BoxOutcome { box_id, state: BoxState::Lost, ends_at: row.ends_at }) })
}
