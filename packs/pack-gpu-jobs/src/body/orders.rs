//! The verbs a person or another pack calls: pin and withdraw a workload, place and cancel an order, and the reads.

use super::{Call, answer, encode, numbered, part, parted, refuse};
use crate::forms::{CallerKey, CancelArgs, CancelRow, DrainClearRow, MachineRef, MachineSeen, NETWORK_NONE, OfferRow, OpenRow, OrderFound, OrderListed, OrderOutcome, OrderRef, OrderRow, OrderSeen, OrderState, OrderStateRow, OutputAsk, OutputRow, OutputStored, OutputsSeen, PlaceArgs, Wait, WorkloadPin, WorkloadRef, WorkloadRow, WorkloadSeen};
use crate::pin::{PinBounds, check_pin_shape, check_request_shape, digest, request_within};
use crate::{kinds, purposes, verbs, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, Expected, RowKey};
use std::collections::BTreeMap;

/// A workload's id: its pin's digest at the place it is pinned at. The same pin at two places is two workloads,
/// so a pin never reaches a row outside the place of its call.
pub(super) fn workload_id_at(place: &Place, pin: &WorkloadPin) -> Id {
    Id::of(purposes::WORKLOAD, &[&encode(place), digest(pin).as_bytes()])
}

/// The most bytes of a caller's key. It bounds what a caller's frame makes this body hash; it is no policy.
const CALLER_KEY_BYTES_CEILING: usize = 256;

/// The arguments of `gpu.order.place`, and the caller's key when one follows them: the form's bytes, then the key as
/// bytes with their length. A frame with no key reads as it always did.
fn place_args(call: &Call) -> Result<(PlaceArgs, Option<Vec<u8>>), Refusal> {
    let (args, rest) = postcard::take_from_bytes::<PlaceArgs>(&call.input.args).map_err(|_| refuse(words::INPUT_UNREADABLE, "the arguments do not read as the verb's form"))?;
    if rest.is_empty() {
        return Ok((args, None));
    }
    let key: Vec<u8> = postcard::from_bytes(rest).map_err(|_| refuse(words::INPUT_UNREADABLE, "what follows the arguments does not read as a caller's key"))?;
    Ok((args, Some(key)))
}

/// The id of the order a caller's key names: a fingerprint of the place of the call, of the one the act is for, and
/// of the key; never of the key alone, so no caller meets another's order by a key. The key itself is stored
/// nowhere, and the pack keeps no row of a key with no order.
fn order_id_by_key(call: &Call, key: &[u8]) -> Result<Id, Refusal> {
    if key.is_empty() || key.len() > CALLER_KEY_BYTES_CEILING {
        return Err(refuse(words::INPUT_UNREADABLE, format!("a caller's key holds 1 to {CALLER_KEY_BYTES_CEILING} bytes")));
    }
    Ok(Id::of(purposes::ORDER_BY_KEY, &[&encode(&call.cx.place), call.cx.for_whom.id.as_bytes(), key]))
}

fn workload(call: &Call, id: Id) -> Result<WorkloadRow, Refusal> {
    call.row(&RowKey::by_id(kinds::WORKLOAD, id)).ok_or_else(|| refuse(words::NO_SUCH_WORKLOAD, "no workload is pinned under this digest here"))
}

fn order(call: &Call, id: Id) -> Result<OrderRow, Refusal> {
    call.row(&RowKey::by_id(kinds::ORDER, id)).ok_or_else(|| refuse(words::NO_SUCH_ORDER, "no order of this id is placed here"))
}

/// `gpu.workload.pin`: the shape is checked before the pin is hashed; the row is written once under its digest.
/// A pin that was withdrawn stands again (the undo of a withdraw).
pub(super) fn pin(call: &Call) -> Result<Answer, Refusal> {
    let pin: WorkloadPin = call.args()?;
    check_pin_shape(&pin, &PinBounds::of_settings(&call.cx.settings)).map_err(|why| refuse(words::WORKLOAD_SHAPE, why))?;
    let id = workload_id_at(&call.cx.place, &pin);
    let key = RowKey::by_id(kinds::WORKLOAD, id);
    let mut done = answer(&WorkloadRef { workload: id });
    if call.row::<WorkloadRow>(&key).is_none_or(|row| row.withdrawn) {
        done.batch = Batch::new().put(call.draft(key, &WorkloadRow { pin, withdrawn: false })?);
    }
    Ok(done)
}

/// `gpu.workload.withdraw`: no new order of it is placed; an order already placed goes on.
pub(super) fn withdraw(call: &Call) -> Result<Answer, Refusal> {
    let WorkloadRef { workload: id } = call.args()?;
    let row = workload(call, id)?;
    let mut done = answer(&WorkloadRef { workload: id });
    done.batch = Batch::new().put(call.draft(RowKey::by_id(kinds::WORKLOAD, id), &WorkloadRow { withdrawn: true, ..row })?);
    Ok(done)
}

pub(super) fn workload_read(call: &Call) -> Result<Answer, Refusal> {
    let WorkloadRef { workload: id } = call.args()?;
    Ok(answer(&WorkloadSeen { workload: id, row: workload(call, id)? }))
}

/// `gpu.order.place` and `gpu.order.place_open`: one order for one placing act. The order holds no device and no
/// money while it waits: the row says what it asks, and the placing loop decides.
pub(super) fn place(call: &Call, open_network: bool) -> Result<Answer, Refusal> {
    let (args, caller_key) = place_args(call)?;
    let id = match &caller_key {
        // A caller that tries again under a fresh act (after an interruption, or an answer that was not at hand)
        // names the same key, and meets its own order.
        Some(key) => order_id_by_key(call, key)?,
        None => Id::of(purposes::ORDER, &[call.cx.act.as_bytes()]),
    };
    // The same act again, or the same caller's key again, answers the order that stands, as it is now, whatever
    // changed since (a withdraw, its `Until` moment, a cancel): nothing is written.
    if let Some(state) = call.state(id) {
        // A key answers its own order only: the same key with another workload, request or limits is a caller's
        // mistake, and is told so instead of being answered an order it did not ask for.
        let differs = |standing: OrderRow| standing.workload != args.workload || standing.limits != args.limits || args.request.as_ref().is_some_and(|request| request != &standing.request);
        if caller_key.is_some() && call.row::<OrderRow>(&RowKey::by_id(kinds::ORDER, id)).is_some_and(differs) {
            return Err(refuse(words::KEY_OF_ANOTHER_ORDER, "the caller's key names an order that stands with another workload, request or limits: a new order takes a new key"));
        }
        return Ok(answer(&OrderOutcome { order: id, state: state.state }));
    }
    let pinned = workload(call, args.workload)?;
    if pinned.withdrawn {
        return Err(refuse(words::WORKLOAD_WITHDRAWN, "the workload was withdrawn: no new order of it is placed"));
    }
    if pinned.pin.network != NETWORK_NONE && !open_network {
        return Err(refuse(words::NEEDS_PLACE_OPEN, format!("the workload opens the network `{}`: place it with {}", pinned.pin.network, verbs::ORDER_PLACE_OPEN)));
    }
    let request = args.request.unwrap_or_else(|| pinned.pin.request.clone());
    check_request_shape(&request, &PinBounds::of_settings(&call.cx.settings)).map_err(|why| refuse(words::REQUEST_SHAPE, why))?;
    if !request_within(&request, &pinned.pin.request) {
        return Err(refuse(words::REQUEST_ABOVE_WORKLOAD, "the order asks more than its workload's pin allows"));
    }
    // CHOICE[GQ-1]: a cutoff is needed only where money can leave: an order that may rent names the most it runs.
    if args.rent_from.is_some() && args.cutoff_ms.is_none() {
        return Err(refuse(words::CUTOFF_NEEDED, "an order that may rent a box names its cutoff"));
    }
    if let Some(before) = args.after {
        order(call, before)?;
    }
    if matches!(args.wait, Wait::Until(until) if until <= call.cx.at) {
        return Err(refuse(words::WAIT_OVER, "an order that waits until a moment names one after now"));
    }
    let key = RowKey::by_id(kinds::ORDER, id);
    let row = OrderRow {
        workload: args.workload,
        request,
        cutoff_ms: args.cutoff_ms,
        limits: args.limits,
        wishes: args.wishes,
        class: args.class,
        wait: args.wait,
        retry_on: args.retry_on,
        rent_from: args.rent_from,
        after: args.after,
        output_to: args.output_to,
        network: pinned.pin.network,
        placed_at: call.cx.at,
    };
    let state = OrderState::Open { blocked: Vec::new(), earliest: None };
    let batch = Batch::new()
        .expect(key.clone(), Expected::Absent)
        .put(call.draft(key, &row)?)
        .put(call.draft(part(kinds::OPEN, id, &[]), &OpenRow { since: call.cx.at })?)
        .put(call.draft(part(kinds::ORDER_STATE, id, &[]), &OrderStateRow { state: state.clone(), tries_by_cause: BTreeMap::new(), retry_not_before: None })?);
    Ok(Answer { batch, ..answer(&OrderOutcome { order: id, state }) })
}

/// `gpu.order.cancel`: an order with no open attempt is closed in this write. While an attempt of it is open (or
/// its end is not known) the cancel is recorded and the order stays where that attempt's end can still land: the
/// machine that serves the attempt stops it at its next pass, and the placing loop closes the order as cancelled
/// once the end is in. It is never placed again.
pub(super) fn cancel(call: &Call) -> Result<Answer, Refusal> {
    let CancelArgs { order: id, why, key } = call.args()?;
    // By the caller's key the order is the one that stands under it. When none stands nothing is placed and nothing
    // is written: a later place under the same key is a new order.
    let id = match &key {
        Some(key) => Some(order_id_by_key(call, key)?).filter(|id| call.row::<OrderRow>(&RowKey::by_id(kinds::ORDER, *id)).is_some()).ok_or_else(|| refuse(words::NO_ORDER_UNDER_KEY, "no order stands under this caller's key here: nothing was cancelled and nothing was placed"))?,
        None => id,
    };
    order(call, id)?;
    let state = call.state(id).ok_or_else(|| refuse(words::NO_SUCH_ORDER, "no order of this id is placed here"))?;
    if matches!(state.state, OrderState::Done | OrderState::GivenUp { .. } | OrderState::Cancelled) {
        return Err(refuse(words::ORDER_CLOSED, "the order is closed already"));
    }
    if call.row::<CancelRow>(&part(kinds::CANCEL, id, &[])).is_some() {
        return Ok(answer(&OrderOutcome { order: id, state: state.state }));
    }
    let last = call.placements(id).last().map(|(n, _)| *n);
    let attempt_open = last.is_some_and(|n| call.attempts(id).into_iter().find(|(m, _)| *m == n).is_none_or(|(_, attempt)| attempt.end.is_none()));
    // The order is still open as this call read it: a pass that closed it since makes this write stale.
    let recorded = Batch::new().expect(part(kinds::OPEN, id, &[]), Expected::Present).put(call.draft(part(kinds::CANCEL, id, &[]), &CancelRow { why, at: call.cx.at })?);
    if attempt_open {
        return Ok(Answer { batch: recorded, ..answer(&OrderOutcome { order: id, state: state.state }) });
    }
    // The state is expected as this call read it: a placement the placing loop wrote meanwhile is not closed over.
    let batch = call.put_as_read(recorded.delete(part(kinds::OPEN, id, &[])), call.draft(part(kinds::ORDER_STATE, id, &[]), &OrderStateRow { state: OrderState::Cancelled, ..state })?);
    Ok(Answer { batch, ..answer(&OrderOutcome { order: id, state: OrderState::Cancelled }) })
}

pub(super) fn order_read(call: &Call) -> Result<Answer, Refusal> {
    let OrderRef { order: id } = call.args()?;
    Ok(answer(&order_seen(call, id)?))
}

fn order_seen(call: &Call, id: Id) -> Result<OrderSeen, Refusal> {
    let row = order(call, id)?;
    let state = call.state(id).ok_or_else(|| refuse(words::NO_SUCH_ORDER, "no order of this id is placed here"))?;
    Ok(OrderSeen { order: id, row, state, cancelled: call.row(&part(kinds::CANCEL, id, &[])), placements: call.placements(id), attempts: call.attempts(id), outputs: outputs_of(call, id) })
}

/// `gpu.order.by_key`: the order that stands under a caller's key, as `gpu.order.read` answers it, or nothing. It
/// places nothing. An order the call is not shown (another place, another caller's key) reads as nothing.
pub(super) fn order_by_key(call: &Call) -> Result<Answer, Refusal> {
    let key: CallerKey = call.args()?;
    let found: OrderFound = order_seen(call, order_id_by_key(call, &key)?).ok();
    Ok(answer(&found))
}

pub(super) fn order_list(call: &Call) -> Result<Answer, Refusal> {
    let orders = call.rows::<OrderRow>(&kinds::ORDER, &[]).into_iter();
    let listed: Vec<OrderListed> = orders.filter_map(|(key, row)| Id::from_stored(&key).and_then(|id| Some(OrderListed { order: id, class: row.class, state: call.state(id)?.state }))).collect();
    Ok(answer(&listed))
}

/// `gpu.machine.list`: every machine's offer. An offer holds no content and lies at the vault's level, so it is
/// given to every holder of the verb's power, wherever the call is made.
pub(super) fn machine_list(call: &Call) -> Result<Answer, Refusal> {
    let seen: Vec<MachineSeen> = call.offers().into_iter().map(|(machine, offer)| MachineSeen { machine, offer }).collect();
    Ok(answer(&seen))
}

/// The outputs of an order that have a row, cut to the place of the call: the attempt's number, the name, the row.
fn outputs_of(call: &Call, order: Id) -> Vec<(u16, String, OutputRow)> {
    let prefix = part(kinds::OUTPUT, order, &[]).key;
    let rows = call.rows::<OutputStored>(&kinds::OUTPUT, &prefix).into_iter().map(|(key, row)| (key, row.seen()));
    rows.filter_map(|(key, row)| {
        let (n, name) = parted(&key)?.1.split_at_checked(2)?;
        Some((u16::from_be_bytes(n.try_into().ok()?), String::from_utf8(name.strip_prefix(b"/")?.to_vec()).ok()?, row))
    }).collect()
}

/// `gpu.output.read`: with a name, a stretch of that one output's bytes and its row, read by its key: no other row
/// of the order is scanned or answered, at any stretch. With no name, the outputs of the order that came home.
pub(super) fn output_read(call: &Call) -> Result<Answer, Refusal> {
    let ask: OutputAsk = call.args()?;
    order(call, ask.order)?;
    let Some(name) = ask.name else { return Ok(answer(&OutputsSeen { outputs: outputs_of(call, ask.order), bytes: Vec::new() })) };
    let key = output_key(ask.order, ask.n, &name);
    let stored: OutputStored = call.row(&key).ok_or_else(|| refuse(words::NO_SUCH_ATTEMPT, "the attempt returned no output of this name"))?;
    let (parts, row) = (stored.stretches.clone(), stored.seen());
    if let Some(word) = &row.refused {
        return Err(refuse(word.clone(), "this output did not come home: its payload is gone from the machine, or its bytes did not match what the machine stated"));
    }
    // A stretch that ends past the output's end is refused by the core; the row answered beside the bytes holds the length.
    let bytes = if parts.is_empty() { call.core.read_blob(call.view, &key, &row.hash, ByteRange { from: ask.from, len: ask.len })? } else { read_across(call, &key, &parts, ask.from, ask.len)? };
    Ok(answer(&OutputsSeen { outputs: vec![(ask.n, name, row)], bytes }))
}

/// A stretch of an output that came home in several staged parts, each but the last of the serving loop's stretch
/// length. A stretch that ends past the output's end reaches the last part past ITS end, and the core refuses it
/// with its own word, as for an output in one part.
fn read_across(call: &Call, key: &RowKey, parts: &[BlobHash], from: u64, len: u64) -> Result<Vec<u8>, Refusal> {
    let (size, end) = (super::serving::OUTPUT_STRETCH_BYTES, from.saturating_add(len));
    let (mut at, mut bytes) = (from, Vec::new());
    loop {
        let index = ((at / size) as usize).min(parts.len() - 1);
        let start = index as u64 * size;
        let part_end = if index + 1 == parts.len() { end } else { end.min(start + size) };
        bytes.extend(call.core.read_blob(call.view, key, &parts[index], ByteRange { from: at - start, len: part_end - at })?);
        at = part_end;
        if at >= end {
            return Ok(bytes);
        }
    }
}

/// The key of an output: the order, the attempt's number, `/`, the output's name.
pub(super) fn output_key(order: Id, n: u16, name: &str) -> RowKey {
    let mut key = numbered(kinds::OUTPUT, order, n);
    key.key.push(b'/');
    key.key.extend_from_slice(name.as_bytes());
    key
}

/// `gpu.machine.clear_drain`: one write records the moment a machine's drain was cleared. A drain that began
/// before that moment no longer blocks an order; one that begins later does.
pub(super) fn clear_drain(call: &Call) -> Result<Answer, Refusal> {
    let MachineRef { machine } = call.args()?;
    // An offer lies at the vault's level: the clear is called there, and a call at another place is refused by the
    // Gate, which holds a write to the place its act was judged at.
    let key = RowKey::by_id(kinds::OFFER, machine);
    let offer: OfferRow = call.offers().into_iter().find(|(offered, _)| *offered == machine).map(|(_, offer)| offer).ok_or_else(|| refuse(words::NO_SUCH_MACHINE, "no machine of this id offers work"))?;
    if offer.facts.drained_since.is_none() {
        return Err(refuse(words::DRAIN_NOT_CLEARABLE, "the machine is not drained: there is nothing to clear"));
    }
    // The offer has one writer, the serving loop on its machine: the clear writes a row of its own beside it, and
    // the loop's next pass reads the moment into its offer.
    let batch = Batch::new().put(call.draft_beside(&key, RowKey::by_id(kinds::DRAIN_CLEAR, machine), &DrainClearRow { at: call.cx.at })?);
    Ok(Answer { batch, ..answer(&MachineRef { machine }) })
}
