//! A rented box: money can leave here. The Gate holds the amount of the frame on the payer's line before this
//! body runs and gives it back when the body refuses; the amount is the provider's quote, read with `gpu.box.quote`. A provider is asked only under an account that
//! `gpu.rent.accounts` names for the paying line, and only when it ends a box by itself.

pub(super) mod claim;

use super::{Call, answer, encode, not_answered, numbered, orders, part, refuse};
use crate::forms::all_in;
use crate::forms::{BoxDownRow, RentReport, UnknownBoxRow, UnknownBoxSeen, UnknownBoxState, is_key_label, key_label, AttemptRow, OpenRow, BoxOutcome, BoxQuote, BoxRef, BoxRow, BoxState, OrderRow, OutputStored, RentArgs, RentDown, RentQuoteAsk, RentState, RentTerms, RentUp, UpTold, WorkloadRow};
use crate::fleet::boxes;
use crate::forms::PlacementRow;
use crate::{keys, kinds, ports, purposes, quote, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Expected, RowKey};
use core_pack_api::{Amount, Answer, LineRead, PortAnswer, PortCall};

/// The provider's terms for the order's request and the quote of a box under them, asked now; or the answer that
/// waits on a held act of the provider's pack. A provider that cannot end a box by itself is not quoted. `left`: the
/// create of the box has left, and terms read again are not measured by the clock of the run that reads its answer.
fn quoted(call: &Call, args: &RentArgs, order: &OrderRow, left: bool) -> Result<Result<(RentTerms, quote::Quote), Answer>, Refusal> {
    let now = call.cx.at;
    // The order's `request` goes into the ask: the call is bound to the order's row as this act read it.
    let order_key = RowKey::by_id(kinds::ORDER, args.order);
    let cutoff_ms = order.cutoff_ms.ok_or_else(|| refuse(words::CUTOFF_NEEDED, "a rented attempt names its cutoff"))?;
    let terms: RentTerms = match call.ask_port(ports::RENT, ports::RENT_QUOTE, &args.provider, &RentQuoteAsk { account: args.account, request: order.request.clone(), class: args.class.clone(), region: args.region.clone() }, Some(&order_key)) {
        Ok(terms) => terms,
        Err(other) => return not_answered(other).map(Err),
    };
    if !terms.provider_ends_box {
        return Err(refuse(words::BOX_HAS_NO_END, "the provider does not end a box by itself at an asked end"));
    }
    if !left && quote::is_stale(&terms, now, call.setting_int(&keys::QUOTE_VALID_MS, 600_000)) {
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

/// The order a lead authorised, with his authority; `None` for any other order. Only such an order is rented for by
/// a claim, at one exact all-in offer: it takes the ordinary quote and the ordinary create in no call.
fn authorised(call: &Call, args: &RentArgs) -> Option<(OrderRow, orders::Binding)> {
    Some((
        call.row(&RowKey::by_id(kinds::ORDER, args.order))?,
        orders::order_binding(call, args.order)?,
    ))
}

/// `gpu.box.quote`: the provider's quote of a box for an order, read before the frame of the rent is made.
pub(super) fn quote_read(call: &Call) -> Result<Answer, Refusal> {
    let args: RentArgs = call.args()?;
    if let Some((order, bound)) = authorised(call, &args) {
        return claim::quote(call, &args, &order, &bound);
    }
    let order: OrderRow = call.row(&RowKey::by_id(kinds::ORDER, args.order)).ok_or_else(|| refuse(words::NO_SUCH_ORDER, "no order of this id is placed here"))?;
    Ok(match quoted(call, &args, &order, false)? {
        Ok((terms, quoted)) => answer(&BoxQuote { amount: quoted.amount, ends_at: quoted.ends_at, quoted_at: terms.quoted_at }),
        Err(waits) => waits,
    })
}

/// What a rent that may go on has read: the payer's line, the provider's terms and the quote of the box.
struct Wanted {
    line: Id,
    terms: RentTerms,
    quoted: quote::Quote,
}

/// The amount and the payer's line that the frame of a rent names.
fn framed(call: &Call) -> Option<(u64, Id)> {
    match call.input.money.as_ref().map(|money| (&money.amount, &money.line)) {
        Some((Amount::Given(amount), LineRead::Line(line))) => Some((*amount, *line)),
        _ => None,
    }
}

/// The carrier of an order saw a box of this account refuse a disk, or a start: what keeps work off its machine
/// keeps a new box from being rented, by a claim or without one, for the same reason and until the same moment.
fn not_held_off(call: &Call, args: &RentArgs) -> Result<(), Refusal> {
    let Some(held) = boxes::of_account(call, &args.provider, args.account).pop() else {
        return Ok(());
    };
    let until = held.hold_until.0;
    let why = format!("no box is rented under this account before the moment {until}");
    Err(refuse(held.refused.word(), why))
}

/// The rent's own checks and the provider's quote; or the answer that waits on a held act of the provider's pack.
/// `left`: the create has left. Such a box is judged by what it was asked with: the provider rented by the terms it
/// was handed (`RentUp.terms`) for the amount the frame held, so neither the age of terms read again nor a quote
/// that moved since (the provider's price, a Setting of the kept time) says anything of a box that exists. Only a
/// check that says the box is NOT WANTED refuses then: the order gone or closed, another box for the attempt, the
/// attempt taken, the account no longer named for the line.
fn wanted(call: &Call, args: &RentArgs, left: bool) -> Result<Result<Wanted, Answer>, Refusal> {
    let order: OrderRow = call.row(&RowKey::by_id(kinds::ORDER, args.order)).ok_or_else(|| refuse(words::NO_SUCH_ORDER, "no order of this id is placed here"))?;
    if order.cutoff_ms.is_none() || call.input.money.is_none() {
        return Err(refuse(words::CUTOFF_NEEDED, "a rented attempt names its cutoff, its amount and its payer's line"));
    }
    let Some((amount, line)) = framed(call) else { return Err(refuse(words::QUOTE_SHORT, "a rent names its amount and its payer's line in the frame")) };
    // What arrives is data, not proof. The order is open; the line that pays is the line the order named; attempt
    // `n` is the order's next one, and its last one has ended; no box stands for this attempt. Each is read here
    // from the rows, before a provider is asked: two rents of one attempt would be two boxes and twice the money.
    if call.row::<OpenRow>(&part(kinds::OPEN, args.order, &[])).is_none() {
        return Err(refuse(words::ORDER_CLOSED, "a box is rented for an open order only"));
    }
    if order.rent_from != Some(line) {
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
    // A box that was made is taken.
    if !left {
        not_held_off(call, args)?;
    }
    let (terms, quoted) = match quoted(call, args, &order, left)? {
        Ok(quoted) => quoted,
        Err(waits) => return Ok(Err(waits)),
    };
    // The amount of a rent's frame is the provider's quote for that rent, never a ceiling: the Gate held it before
    // this body ran, and a done rent spends it whole. An order's ceiling is compared with the quote by whoever
    // makes the frame, before it is made.
    if left {
        // The frame's amount was the quote the create was asked by, and it is spent whole on the box.
        return Ok(Ok(Wanted { line, terms, quoted: quote::Quote { amount, ..quoted } }));
    }
    if quoted.amount > amount {
        return Err(refuse(words::QUOTE_SHORT, "the amount held does not cover the quote of the box"));
    }
    if quoted.amount < amount {
        return Err(refuse(words::AMOUNT_NOT_THE_QUOTE, format!("the frame carries more than the provider's quote of {}: read the quote with {} and put that amount in the frame", quoted.amount, verbs::BOX_QUOTE)));
    }
    Ok(Ok(Wanted { line, terms, quoted }))
}

/// `gpu.box.rent`: a box for one attempt of one order. A create that has LEFT is always taken: a rent whose create
/// was held for an ask runs again after the Owner's answer, and it reads what became of its create BEFORE its own
/// checks. A box the provider made has its `gpu.box` row whatever those checks say by then: the rent ends done and the
/// amount held is spent on the box that was made. Only a check that says the box is no longer WANTED (the accounts
/// emptied, the order closed, another box rented for the attempt) writes it with its let-go owed, which the placing
/// loop sends; the clock and a quote that moved do not (`wanted`).
/// NOT DONE, need GPU-N5: the end the create was asked with is not at hand in the run that reads its answer (the
/// core tells no request of a kept fill, and nothing of a run that waits is applied), so the row of a create that
/// left after a hold ends later than the box by the time the yes took.
pub(super) fn rent(call: &Call) -> Result<Answer, Refusal> {
    let args: RentArgs = call.args()?;
    if let Some((order, bound)) = authorised(call, &args) {
        let (_, offer) = orders::exact::<(RentArgs, all_in::Offer)>(&call.input.args)?;
        return claim::rent(call, &args, &order, &bound, offer);
    }
    let box_id = Id::of(purposes::BOX, &[call.cx.act.as_bytes()]);
    let create = PortCall::new(ports::RENT, ports::RENT_UP).filled_by(args.provider.clone());
    let made = match call.core.fill_outcome(&create) {
        Some(PortAnswer::Held(held)) => return Ok(Answer::waiting_on(held)),
        Some(PortAnswer::Answered(bytes)) => match postcard::from_bytes::<RentState>(&bytes) {
            // The provider refused the box and made none: the checks below, and then its word, end the rent.
            Ok(RentState::Refused { .. }) => None,
            Ok(RentState::Up { resource, machine, .. }) => Some((BoxState::Up, Some(resource), machine)),
            // What became of the request is not known: the look-up settles the box.
            _ => Some((BoxState::Asked, None, None)),
        },
        Some(PortAnswer::DoneNotAtHand(_)) => Some((BoxState::Asked, None, None)),
        _ => None,
    };
    // CHOICE[GQ-3]: a box goes with its job: it is for one attempt, and is let go after it.
    let row = |line: Id, (state, resource, machine): (BoxState, Option<String>, Option<Id>), ends_at: Moment, rate: u64, quote: u64, let_go_owed: bool| BoxRow { provider: args.provider.clone(), account: args.account, line, order: args.order, n: args.n, state, resource, machine, ends_at, keep_until: None, rate, quote, hold: None, up_told: None, let_go_owed, rented_at: Some(call.cx.at), downs: 0, down_at: None };
    let row = match (wanted(call, &args, made.is_some()), made) {
        (Ok(Ok(wanted)), Some(made)) => row(wanted.line, made, wanted.quoted.ends_at, wanted.terms.rate, wanted.quoted.amount, false),
        (Ok(Ok(Wanted { line, terms, quoted })), None) => {
            let up = RentUp { key: box_id, account: args.account, class: terms.class.clone(), region: terms.region.clone(), ends_at: quoted.ends_at, link: Vec::new(), terms: Some(terms.clone()) };
            // The provider is handed the terms the frame's amount was quoted by: it rents by them, or refuses with the
            // port's word `gpu.rent_terms_changed` when it no longer gives them; the hold is then given back.
            // A box is made for an OPEN order: the call is bound to the order's `gpu.open` row as this act read it,
            // the one row that a cancel, any other close and the order's erase take away (the order's own row is
            // written once and changes with none of them). A create held for an ask leaves on the Owner's yes only
            // while the order is still open.
            let made = match call.ask::<_, RentState>(&create, &up, Some(&part(kinds::OPEN, args.order, &[]))) {
                Ok(RentState::Up { resource, machine, .. }) => (BoxState::Up, Some(resource), machine),
                Ok(RentState::Refused { word }) => return Err(refuse(word, "the provider refused the box")),
                // What became of the request is not known: the hold stays, and the look-up settles the box.
                Ok(_) | Err(PortAnswer::DoneNotAtHand(_)) => (BoxState::Asked, None, None),
                Err(other) => return not_answered(other),
            };
            row(line, made, quoted.ends_at, terms.rate, quoted.amount, false)
        }
        (Ok(Err(waits)), None) => return Ok(waits),
        (Err(refusal), None) => return Err(refusal),
        // The box stands at its provider and this rent no longer passes its own checks (or its quote waits): the
        // box has its row all the same, with its let-go owed. The end it was asked with is not at hand here, so the
        // row names this moment: the loop takes it down once the word on its create has come.
        (not_wanted, Some(made)) => match (framed(call), not_wanted) {
            (Some((amount, line)), _) => row(line, made, call.cx.at, 0, amount, true),
            (None, Err(refusal)) => return Err(refusal),
            (None, Ok(_)) => return Err(refuse(words::QUOTE_SHORT, "a rent names its amount and its payer's line in the frame")),
        },
    };
    let outcome = BoxOutcome { box_id, state: row.state, ends_at: row.ends_at };
    Ok(Answer { batch: Batch::new().put(call.draft(RowKey::by_id(kinds::BOX, box_id), &row)?), ..answer(&outcome) })
}

/// When attempt `n` of an order ended. `None` while it has not, or never was.
fn ended_at(call: &Call, order: Id, n: u16) -> Option<Moment> {
    let attempt: AttemptRow = call.row(&numbered(kinds::ATTEMPT, order, n))?;
    let end = attempt.end?;
    Some(Moment(attempt.started_at.0.saturating_add(end.occupied_ms)))
}

/// Until when a box is kept for the outputs of its attempt: the Setting's time from the attempt's end.
fn kept_until(call: &Call, row: &BoxRow) -> Option<Moment> {
    let ended = ended_at(call, row.order, row.n)?;
    let keep_ms = call.setting_int(&keys::RENT_KEEP_OUTPUT_MS, 43_200_000);
    Some(Moment(ended.0.saturating_add(keep_ms)))
}

/// When a box is let go, for the verb and for the placing loop alike: the outputs of its attempt are held in the
/// vault, or the attempt ended and the kept time has passed; its attempt never was (its order closed with no
/// attempt of this number); or the end it was asked with has passed, whatever its attempt does then: its provider
/// ended it at that moment by itself, so the request takes nothing from an attempt and only settles the row. No
/// box is kept for ever, and before that end none is let go under an attempt that runs. A box a claim paid for has
/// a rule of its own, which no passing of time meets (`claim::safe_to_let_go`).
pub(super) fn may_be_let_go(call: &Call, row: &BoxRow) -> bool {
    if claim::managed(row) {
        return claim::safe_to_let_go(call, row);
    }
    let attempt: Option<AttemptRow> = call.row(&numbered(kinds::ATTEMPT, row.order, row.n));
    let ended_at = ended_at(call, row.order, row.n);
    let kept_enough = kept_until(call, row).is_some_and(|until| call.cx.at >= until);
    let declared = call.row::<OrderRow>(&RowKey::by_id(kinds::ORDER, row.order)).and_then(|order| call.row::<WorkloadRow>(&RowKey::by_id(kinds::WORKLOAD, order.workload))).map(|pinned| pinned.pin.outputs).unwrap_or_default();
    let held = ended_at.is_some() && declared.iter().all(|name| call.row::<OutputStored>(&super::orders::output_key(row.order, row.n, name)).is_some_and(|output| output.refused.is_none()));
    let never_ran = attempt.is_none() && call.row::<OpenRow>(&part(kinds::OPEN, row.order, &[])).is_none();
    held || kept_enough || never_ran || call.cx.at >= row.ends_at
}

/// One request to the box's provider to take it down, through the port: the state the answer leaves the box in.
/// Every field of the request is read from the box's row, so the call is BOUND to that row at the version this act
/// read: a fill that is held for an ask leaves on the Owner's yes only while the box's row still stands so, and
/// the box's erase takes what was kept of the fill. The loop's request names the place where the box's row stands
/// (`Call::port_beside`); a person's let-go is judged where it was called.
pub(super) fn taken_down(call: &Call, box_id: Id, row: &BoxRow) -> Result<BoxState, PortAnswer> {
    let key = RowKey::by_id(kinds::BOX, box_id);
    let down = call.port_beside(ports::RENT, ports::RENT_DOWN, &row.provider, &key);
    match call.call_of(&down, &encode(&RentDown { key: box_id, account: row.account, resource: row.resource.clone(), up_told: row.up_told }), Some(&key)) {
        PortAnswer::Answered(bytes) if matches!(postcard::from_bytes::<RentState>(&bytes), Ok(RentState::Gone { .. } | RentState::NotThere)) => Ok(BoxState::Gone),
        // The request was made and its outcome is not known: the look-up of a later pass settles the box.
        PortAnswer::Answered(_) | PortAnswer::DoneNotAtHand(_) => Ok(BoxState::LettingGo),
        other => Err(other),
    }
}

/// The row of a box after one request to take it down went out and was answered: the state the answer leaves it
/// in, the request counted and its moment kept. The loop's requests and a person's are counted alike; the count
/// settles nothing.
pub(super) fn down_sent(row: &BoxRow, state: BoxState, now: Moment) -> BoxRow {
    BoxRow { state, let_go_owed: false, downs: row.downs.saturating_add(1), down_at: Some(now), ..row.clone() }
}

/// The key of the mark of a box's held request to take it down: beside the box, so the box's erase takes it.
pub(super) fn down_key(box_id: Id) -> RowKey {
    part(kinds::BOX_DOWN, box_id, &[])
}

/// `batch` with the mark of a box whose request to take it down is HELD for an ask (`gpu.box_down`), written where
/// the box's row stands. The request did not go out and is not counted. The box's own row is NOT written: the held
/// request is bound to it as this act read it, and the batch expects it so. ONE ask stands for a box: while the mark
/// stands (the wait of `gpu.rent.down_again_after_ms` from its moment) the placing loop reads the box as letting go
/// and sends nothing; a mark written again takes the place of the one this act read.
pub(super) fn down_held(call: &Call, batch: Batch, box_id: Id, now: Moment) -> Result<Batch, Refusal> {
    let key = RowKey::by_id(kinds::BOX, box_id);
    let stands = call.view.get(&key).map_or(Expected::Absent, |row| Expected::Version(row.version()));
    Ok(call.put_as_read(batch.expect(key.clone(), stands), call.draft_beside(&key, down_key(box_id), &BoxDownRow { at: now })?))
}

/// `batch` without the mark of a held request beside the box, when one stands. Every act that writes a box's row
/// passes its batch through here: a held request is bound to the box's row as it stood, and leaves no more once
/// that row is written, so its mark would stop the loop's next request for nothing.
pub(super) fn down_mark_gone(call: &Call, batch: Batch, box_id: Id) -> Batch {
    let mark = down_key(box_id);
    if call.row::<BoxDownRow>(&mark).is_some() { batch.delete(mark) } else { batch }
}

/// `gpu.box.let_go`: a box is not let go before the outputs of its attempt are held in the vault or the kept
/// time has passed. Each call for a box whose create was sent sends ONE request to its provider, at once: also for a
/// box that is letting go already, whose earlier request the provider refused or did not carry out.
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
    let after = match row.up_told {
        // The word on the box's create has not come: a request to take it down now would find no box, be answered
        // as gone, and the create could still leave afterwards. The let-go is owed on the row, nothing is sent,
        // and the placing loop sends it in the pass after the word.
        None => {
            let batch = call.put_as_read(Batch::new(), call.draft(key, &BoxRow { let_go_owed: true, ..row.clone() })?);
            return Ok(Answer { batch, ..answer(&BoxOutcome { box_id, state: row.state, ends_at: row.ends_at }) });
        }
        // The create was never sent: no box was made, and there is nothing to take down.
        Some(false) => BoxRow { state: BoxState::Gone, let_go_owed: false, ..row.clone() },
        Some(true) => match taken_down(call, box_id, &row) {
            Ok(state) => down_sent(&row, state, call.cx.at),
            Err(other) => return not_answered(other),
        },
    };
    // The box's row is expected as this call read it: the placing loop writes the same row at its look-up.
    let batch = down_mark_gone(call, call.put_as_read(Batch::new(), call.draft(key, &after)?), box_id);
    Ok(Answer { batch, ..answer(&BoxOutcome { box_id, state: after.state, ends_at: row.ends_at }) })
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

/// The most boxes of one report and the most bytes of one of its texts. They bound what a filler's report makes this
/// body read and store; they are no policy.
const REPORT_BOXES_CEILING: usize = 4_096;
const REPORT_TEXT_BYTES_CEILING: usize = 256;

/// The keys of the boxes the vault's rows know, by the label of each, wherever this act's view reaches them.
fn known_boxes(call: &Call) -> std::collections::BTreeMap<String, Id> {
    call.view.scan(&kinds::BOX, &[]).into_iter().filter_map(|(key, _)| Id::from_stored(&key)).map(|id| (key_label(id), id)).collect()
}

/// What the vault's rows say of a box that a provider shows under a label.
enum Known {
    /// No row holds a key of this label.
    No,
    /// A row a loop still looks at, or a row outside the place of the call, which this act does not read.
    LeftToItsLoop,
    /// A lost row whose let-go is owed: no loop looks at it until its create reads as sent.
    LetGoOwed(Id, BoxRow),
    /// A row that is gone, or lost with no let-go owed: no loop looks at it again.
    PastItsRow,
}

fn known(
    call: &Call,
    boxes: &std::collections::BTreeMap<String, Id>,
    label: &str,
    resource: &str,
) -> Known {
    let Some(id) = boxes.get(label) else {
        return Known::No;
    };
    match call.row::<BoxRow>(&RowKey::by_id(kinds::BOX, *id)) {
        // A report proves a label, not a box that was paid for: a claim's box takes nothing from it, and what does
        // not match its row is set apart as a box no row knows.
        Some(row) if claim::managed(&row) => match row.state {
            BoxState::Lost | BoxState::Gone => Known::PastItsRow,
            _ if row.resource.as_deref().is_some_and(|own| own != resource) => Known::PastItsRow,
            _ => Known::LeftToItsLoop,
        },
        Some(row) if row.state == BoxState::Lost && row.let_go_owed => Known::LetGoOwed(*id, row),
        Some(row) if matches!(row.state, BoxState::Lost | BoxState::Gone) => Known::PastItsRow,
        _ => Known::LeftToItsLoop,
    }
}

/// `gpu.box.report`, the entry that fills `gpu.rent.report`: a provider hands on what its sweep shows under the
/// vault's label at one account. What a report shows is recorded and NOTHING is sent. Only a provider the Owner
/// named for that account in `gpu.rent.accounts` is heard, in an act of its own, and only a report whose labels all
/// have the port's form (`key_label`): a label of another form proves nothing about any box, and nothing of such a
/// report is recorded. A report is the provider's own word that a box it shows STANDS, whole or not. A box whose
/// `gpu.box` row a loop still looks at is left to that loop. A lost row whose let-go is owed reads its create as
/// sent from then on, so the placing loop's next pass sends the let-go, once. Any other box (no row knows it, or its
/// row is gone or lost with nothing owed, so it stands past what the vault believed) becomes a `gpu.unknown_box`
/// row, which the Owner is shown and which only his verb lets go; one he let go and that is still shown is marked
/// so, and his verb asks again. A whole report that no longer shows an unknown box proves it gone; a report that is
/// not whole proves no absence.
pub(super) fn report(call: &Call) -> Result<Answer, Refusal> {
    let RentReport { account, whole, boxes } = call.args()?;
    if boxes.len() > REPORT_BOXES_CEILING || boxes.iter().any(|shown| [&shown.resource, &shown.key_label, &shown.status].iter().any(|text| text.len() > REPORT_TEXT_BYTES_CEILING)) {
        return Err(refuse(words::INPUT_UNREADABLE, format!("a report holds at most {REPORT_BOXES_CEILING} boxes, and each of a box's texts at most {REPORT_TEXT_BYTES_CEILING} bytes")));
    }
    let hex = account.to_hex();
    let named = call.setting(&keys::RENT_ACCOUNTS).and_then(Value::as_map).map(|entries| entries.keys().filter_map(|entry| entry.strip_suffix(hex.as_str())?.strip_suffix('/')).filter_map(|name| core_pack_api::base::register::Name::parse(name).ok()).collect::<Vec<_>>()).unwrap_or_default();
    let provider = named.into_iter().find(|provider| call.cx.is_own_act_of(provider)).ok_or_else(|| refuse(words::NO_ACCOUNT, format!("a report is heard only from a provider the Setting {} names for this account, in an act of its own", keys::RENT_ACCOUNTS)))?;
    if !boxes.iter().all(|shown| is_key_label(&shown.key_label)) {
        return Err(refuse(words::RENT_LABEL_MALFORMED, "a box's label in a report is the port's: its key's 32 bytes in base32, 52 characters; a report with a label of another form proves nothing about any box, and nothing of it is recorded"));
    }
    let rows = known_boxes(call);
    let unknown_id = |resource: &str| Id::of(purposes::UNKNOWN_BOX, &[provider.as_str().as_bytes(), account.as_bytes(), resource.as_bytes()]);
    let mut batch = boxes::swept(call, &provider, account, whole, &boxes, &rows)?;
    let mut shown_now = std::collections::BTreeSet::new();
    for shown in boxes {
        match known(call, &rows, &shown.key_label, &shown.resource) {
            Known::LeftToItsLoop => continue,
            // The provider's word that the box stands: its create did land. The row of this provider and account
            // reads the create as sent and holds the provider's name of the box; the placing loop then sends the
            // owed let-go.
            Known::LetGoOwed(box_id, row) => {
                let landed = BoxRow { up_told: Some(true), resource: row.resource.clone().or(Some(shown.resource)), ..row.clone() };
                if row.provider == provider && row.account == account && landed != row && shown_now.insert(box_id) {
                    let key = RowKey::by_id(kinds::BOX, box_id);
                    batch = down_mark_gone(call, call.put_as_read(batch, call.draft_beside(&key, key.clone(), &landed)?), box_id);
                }
                continue;
            }
            Known::No | Known::PastItsRow => {}
        }
        let id = unknown_id(&shown.resource);
        if !shown_now.insert(id) {
            continue;
        }
        let key = RowKey::by_id(kinds::UNKNOWN_BOX, id);
        let before: Option<UnknownBoxRow> = call.row(&key);
        let state = match before.as_ref().map(|row| row.state) {
            // The Owner let it go and it is still shown: the request did not take, and his verb asks again.
            Some(UnknownBoxState::LettingGoSince { since, .. }) => UnknownBoxState::LettingGoSince { since, still_shown: true },
            Some(UnknownBoxState::LettingGo) => UnknownBoxState::LettingGoSince { since: call.cx.at, still_shown: true },
            // A box that was gone is shown again.
            _ => UnknownBoxState::Shown,
        };
        let after = UnknownBoxRow { provider: provider.clone(), account, resource: shown.resource, key_label: shown.key_label, status: shown.status, since: before.as_ref().map_or(call.cx.at, |row| row.since), state };
        if before.as_ref() != Some(&after) {
            batch = call.put_as_read(batch, call.draft(key, &after)?);
        }
    }
    for (key, row) in call.rows::<UnknownBoxRow>(&kinds::UNKNOWN_BOX, &[]).into_iter().filter(|_| whole) {
        let Some(id) = Id::from_stored(&key) else { continue };
        if row.provider == provider && row.account == account && row.state != UnknownBoxState::Gone && !shown_now.contains(&id) {
            let key = RowKey::by_id(kinds::UNKNOWN_BOX, id);
            batch = call.put_as_read(batch, call.draft_beside(&key, key.clone(), &UnknownBoxRow { state: UnknownBoxState::Gone, ..row })?);
        }
    }
    Ok(Answer { batch, ..Answer::default() })
}

/// `gpu.box.history`: what was last said of the boxes in reach, and why no work goes to one.
pub(crate) fn history(call: &Call) -> Result<Answer, Refusal> {
    let kept = |row: &BoxRow| {
        let stands = !matches!(row.state, BoxState::Gone | BoxState::Lost);
        row.keep_until.or_else(|| kept_until(call, row)).filter(|_| stands)
    };
    boxes::history(call, kept)
}

/// What the carrier of a placed order saw refused at the machine of one of its attempts, and until when. Only the
/// carrier the lead's ticket assigned is heard, at the ticket's place and in a call of his own: not the lead, not the
/// Owner, not a pack. The machine is the one the attempt's placement names, and its account the one the provider's
/// own word binds it to; the input names neither.
pub(crate) fn refusal_seen(call: &Call) -> Result<Answer, Refusal> {
    let seen: boxes::RefusalSeen = call.args()?;
    let why = "only the carrier an attempt was assigned to says what its machine refused";
    let none = || refuse(words::INVALID_BINDING, why);
    let bound = super::orders::order_binding(call, seen.order).ok_or_else(none)?;
    let target = &bound.ticket.target;
    let direct = !call.core.called_by_a_body() && call.cx.place == target.place;
    if !direct || !bound.placed || super::orders::person(call)? != target.carrier {
        return Err(none());
    }
    let placed = numbered(kinds::PLACEMENT, seen.order, seen.n);
    let machine = call.row::<PlacementRow>(&placed).ok_or_else(none)?.machine;
    let account = super::place_exit::rented_from(call, machine)?;
    let over = ended_at(call, seen.order, seen.n);
    boxes::hold(call, machine, account, over.unwrap_or(call.cx.at), &seen)
}

/// `gpu.unknown_box.list`: the boxes a sweep showed that no row knows, inside the place of the call.
pub(super) fn unknown_list(call: &Call) -> Result<Answer, Refusal> {
    let rows = call.rows::<UnknownBoxRow>(&kinds::UNKNOWN_BOX, &[]).into_iter();
    Ok(answer(&rows.filter_map(|(key, row)| Some(UnknownBoxSeen { unknown: Id::from_stored(&key)?, row })).collect::<Vec<_>>()))
}

/// `gpu.unknown_box.let_go`: the Owner lets an unknown box go, with ONE request to its provider for each call that
/// sends. The provider takes it down by its own name of the box (`resource`); the key of the request is the unknown
/// box's id, since no row that a loop looks at holds the box's key. A shown box is asked for; a box in "letting go"
/// is asked for AGAIN only when a report showed it after the last request (that request did not take), and the state
/// keeps the moment of the first request. A box a `gpu.box` row still looks after is refused: its own verb and loop
/// let it go.
pub(super) fn let_go_unknown(call: &Call) -> Result<Answer, Refusal> {
    let BoxRef { box_id } = call.args()?;
    let key = RowKey::by_id(kinds::UNKNOWN_BOX, box_id);
    let row: UnknownBoxRow = call.row(&key).ok_or_else(|| refuse(words::NO_SUCH_BOX, "no unknown box of this id is shown here"))?;
    let since = match row.state {
        UnknownBoxState::Shown => call.cx.at,
        UnknownBoxState::LettingGoSince { since, still_shown: true } => since,
        _ => return Ok(answer(&row)),
    };
    if matches!(
        known(call, &known_boxes(call), &row.key_label, &row.resource),
        Known::LeftToItsLoop | Known::LetGoOwed(..)
    ) {
        return Err(refuse(
            words::BOX_STANDS,
            format!(
                "a row of the vault looks after this box: it is let go with {}",
                verbs::BOX_LET_GO
            ),
        ));
    }
    let down = RentDown { key: box_id, account: row.account, resource: Some(row.resource.clone()), up_told: Some(true) };
    // The account and the provider's name of the box are read from the unknown box's row: the request is bound to
    // that row as this act read it. A report that changes the row before a held request is answered (the box is
    // gone, or shown otherwise) ends the request, and the Owner's verb asks again for the row as it then stands.
    let state = match call.call_of(&PortCall::new(ports::RENT, ports::RENT_DOWN).filled_by(row.provider.clone()), &encode(&down), Some(&key)) {
        PortAnswer::Answered(bytes) => match postcard::from_bytes::<RentState>(&bytes) {
            Ok(RentState::Gone { .. } | RentState::NotThere) => UnknownBoxState::Gone,
            // The provider took no request: the box stays as it was, and the Owner may ask again.
            Ok(RentState::Refused { word }) => return Err(refuse(word, "the provider refused to take the box down: it is still shown")),
            _ => UnknownBoxState::LettingGoSince { since, still_shown: false },
        },
        // The request was made and its outcome is not known: the next report settles the box.
        PortAnswer::DoneNotAtHand(_) => UnknownBoxState::LettingGoSince { since, still_shown: false },
        other => return not_answered(other),
    };
    let after = UnknownBoxRow { state, ..row };
    Ok(Answer { batch: call.put_as_read(Batch::new(), call.draft_beside(&key, key.clone(), &after)?), ..answer(&after) })
}
