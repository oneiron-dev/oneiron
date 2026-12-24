//! Who has the next attempt of an order that may rent: a home machine or one box, never both. The claim on
//! (order, attempt) is one row that both branches write as they read it. The placing loop keeps in it since when
//! every home that could run the order has been busy, and proposes a box once that lasted `gpu.rent.overflow_after_secs`;
//! a proposal is no claim and costs nothing. `gpu.box.rent` turns a proposal into the claim of a box only for the
//! lead of the order's ticket, at one exact all-in offer, under a reservation the core shows for the effect id made
//! here. The create is bound to the row, and the core lets it leave only after this act's own commit. A claim nobody
//! has goes with its wait or its order, but never its round: money may still be reserved under it.

use super::super::{Call, answer, encode, numbered, orders, part, place_exit, refuse, results};
use crate::declaration::defaults;
use crate::fleet::cache::Warm;
use crate::fleet::disk::Book;
use crate::fleet::window::Terms;
use crate::forms::all_in::{self, Ask, Offer, Up, box_of, create_effect};
use crate::forms::{
    AttemptPhase, AttemptRow, Blocker, BoxOutcome, BoxQuote, BoxRow, BoxState, CancelRow,
    ClaimFacts, ClaimOver, ClaimRow, ClaimState, JobTicket, OfferRow, OpenRow, OrderRow,
    OutputStored, PlacementRow, RentArgs, RentLease, RentQuoteAsk, RentState, Rental, Wait,
    WorkloadRow,
};
use crate::{blocker, fit, keys, kinds, ports, words};
use core_pack_api::base::fingerprint::{Id, file_hash};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::gate_facts::{
    self, EffectMoney as Money, EffectMoneyAnswer, EffectMoneyRequest,
};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Expected, RowKey};
use core_pack_api::{Amount, Answer, LineRead, PortAnswer, PortCall};
use serde::Serialize;

fn money(call: &Call, effect: Id, place: Place) -> Result<Money, Refusal> {
    let ans: EffectMoneyAnswer = results::call_fact(
        call,
        gate_facts::EFFECT_MONEY,
        &EffectMoneyRequest {
            effect,
            place: Some(place),
        },
    )?;
    Ok(ans.money)
}

pub(in crate::body) fn key(order: Id, n: u16) -> RowKey {
    ClaimRow::key(order, n)
}

pub(in crate::body) fn read(call: &Call, order: Id, n: u16) -> Option<ClaimRow> {
    call.row(&key(order, n))
}

/// What a machine offers, without what every pass measures again.
fn revision(offer: &OfferRow) -> [u8; 32] {
    let facts = &offer.facts;
    let devices: Vec<_> = facts
        .devices
        .iter()
        .map(|d| (&d.id, &d.kind, d.memory_mib, &d.features))
        .collect();
    let machine = (
        facts.machine,
        &facts.scopes,
        &facts.bounds,
        &facts.tools,
        &facts.warm,
        devices,
    );
    let sizes = (
        facts.threads_total,
        facts.memory_total_mib,
        facts.ready,
        facts.drained_since,
    );
    let settings = (
        &offer.execution,
        &offer.network,
        &offer.roles,
        &offer.accepts,
        offer.keep_free,
        offer.rented,
    );
    file_hash(&encode(&(machine, sizes, settings)))
}

/// The machines among `blocked` that could run the order and are only busy with other work. A reason that names no
/// machine (a cap, a retry's wait, an order before it) or any other reason of a machine is no wait for capacity.
fn only_busy(blocked: &[Blocker]) -> Vec<Id> {
    let busy =
        |word: &Name| [words::DEVICE_BUSY, words::MEMORY_BUSY, words::THREADS_BUSY].contains(word);
    let mut machines: Vec<Id> = blocked.iter().filter_map(|reason| reason.machine).collect();
    machines.sort();
    machines.dedup();
    machines.retain(|m| {
        blocked
            .iter()
            .filter(|r| r.machine == Some(*m))
            .all(|r| busy(&r.word))
    });
    machines
}

/// The accounts `gpu.rent.accounts` names for a line.
fn accounts(call: &Call, line: Id) -> Vec<(Name, Id)> {
    let line = line.to_hex();
    let entries = call
        .setting(&keys::RENT_ACCOUNTS)
        .and_then(Value::as_map)
        .into_iter()
        .flatten();
    let pays = |lines: &Value| {
        lines
            .as_list()
            .unwrap_or_default()
            .iter()
            .any(|v| v.as_text() == Some(line.as_str()))
    };
    entries
        .filter(|(_, lines)| pays(lines))
        .filter_map(|(entry, _)| {
            let (provider, account) = entry.rsplit_once('/')?;
            let account = Id::from_stored(&core_pack_api::base::hex::decode::<33>(account)?)?;
            Some((Name::parse(provider).ok()?, account))
        })
        .collect()
}

/// When the job of an order is over, whatever runs then: by its ticket's deadline, or by the sooner end its lead
/// bound beside the ticket.
fn over_at(terms: Option<&Terms>, ticket: &JobTicket) -> Moment {
    terms.and_then(Terms::end).unwrap_or(ticket.deadline)
}

/// The facts of an order that may rent, with the homes it waits for; `None` when it may not: it names no line, it is
/// limited to machines or devices (a box is another), it needs a storage (a box that is not made yet shows none), no
/// lead authorised it, its ticket no longer stands as it was dispatched, it was stopped, or a run of its whole
/// maximum would no longer end before the job is over.
fn facts(call: &Call, id: Id, order: &OrderRow, homes: Vec<(Id, [u8; 32])>) -> Option<ClaimFacts> {
    let line = order.rent_from?;
    let cutoff = order.cutoff_ms.filter(|ms| *ms > 0)?;
    let now = call.cx.at;
    let bound = orders::order_binding(call, id)?;
    let ticket = &bound.ticket;
    let terms = Terms::of(call, id);
    let deadline = over_at(terms.as_ref(), ticket);
    let ends_in_time = now
        .0
        .checked_add(cutoff)
        .is_some_and(|end| end <= deadline.0);
    let waits = matches!(order.wait, Wait::Until(until) if now < until);
    let needs_storage =
        matches!(&terms, Some(Terms::Bound { options, .. }) if options.storage.is_some());
    let stands = bound.placed
        && order.limits.machines.is_empty()
        && order.limits.devices.is_empty()
        && !needs_storage
        && ticket.budget > 0
        && ticket.order.rent_from == Some(line)
        && call
            .row::<CancelRow>(&part(kinds::CANCEL, id, &[]))
            .is_none()
        && call
            .row::<WorkloadRow>(&RowKey::by_id(kinds::WORKLOAD, order.workload))
            .is_some_and(|w| !w.withdrawn)
        && orders::dispatch_stands(call, &ticket.assignment);
    if !(ends_in_time && waits && stands) {
        return None;
    }
    let version = |key: RowKey| call.view.get(&key).map(|row| row.version());
    Some(ClaimFacts {
        ticket: ticket.ticket,
        dispatch: ticket.target.dispatch,
        deadline,
        line,
        pin: order.workload,
        order: version(RowKey::by_id(kinds::ORDER, id))?,
        open: version(part(kinds::OPEN, id, &[]))?,
        authority: version(orders::binding_key(id))?,
        workload: version(RowKey::by_id(kinds::WORKLOAD, order.workload))?,
        homes,
    })
}

fn homes(offers: &[(Id, OfferRow)], blocked: &[Blocker]) -> Vec<(Id, [u8; 32])> {
    let busy = only_busy(blocked);
    offers
        .iter()
        .filter(|(m, _)| busy.contains(m))
        .map(|(m, offer)| (*m, revision(offer)))
        .collect()
}

/// `batch` with the row at the claim's key put as this act read it, where the order's rows lie.
fn put<T: Serialize>(
    call: &Call,
    batch: Batch,
    order: Id,
    n: u16,
    row: &T,
) -> Result<Batch, Refusal> {
    Ok(call.put_as_read(
        batch,
        call.draft_beside(&RowKey::by_id(kinds::ORDER, order), key(order, n), row)?,
    ))
}

/// `batch` without a claim that nobody has: the wait for capacity was interrupted, or the order takes no more. Its
/// round stays, since the pack cannot tell that nothing is reserved under it: the account may be named no more.
fn forget(call: &Call, batch: Batch, order: Id, n: u16, last_round: u32) -> Result<Batch, Refusal> {
    put(call, batch, order, n, &ClaimOver { last_round })
}

/// The first round attempt `n` never came to.
fn new_round(call: &Call, order: Id, n: u16) -> u32 {
    ClaimRow::last_round(call.view, order, n).saturating_add(1)
}

fn unclaimed(state: &ClaimState) -> bool {
    matches!(
        state,
        ClaimState::Waiting | ClaimState::Proposed | ClaimState::CapReached { .. }
    )
}

/// The order starts no attempt `n` by waiting any longer (a hold of its caller): what was only waited for is gone.
pub(in crate::body) fn interrupted(
    call: &Call,
    batch: Batch,
    order: Id,
    n: u16,
) -> Result<Batch, Refusal> {
    match read(call, order, n) {
        Some(row) if unclaimed(&row.state) => forget(call, batch, order, n, row.round),
        _ => Ok(batch),
    }
}

/// The order is stopped or closed. A proposal goes; the claim of a box that ran nothing yet is written as stopped,
/// so a create of it that has not left is bound to a row that changed.
pub(in crate::body) fn stop(call: &Call, mut batch: Batch, order: Id) -> Result<Batch, Refusal> {
    for (n, row) in call.numbered_rows::<ClaimRow>(&kinds::CLAIM, order) {
        match row.state {
            ref state if unclaimed(state) => batch = forget(call, batch, order, n, row.round)?,
            ClaimState::Rented(rental)
                if !rental.stopped
                    && call
                        .row::<PlacementRow>(&numbered(kinds::PLACEMENT, order, n))
                        .is_none() =>
            {
                let state = ClaimState::Rented(Box::new(Rental {
                    stopped: true,
                    ..*rental
                }));
                batch = put(call, batch, order, n, &ClaimRow { state, ..row })?;
            }
            _ => {}
        }
    }
    Ok(batch)
}

/// One election of attempt `n`, which no home starts now for the reasons `blocked`: how long every home that could
/// run it has been busy, and whether that is long enough. Every condition is read again. The answer is the reason to
/// add to the order's own when a limit refused the reservation of a box.
pub(in crate::body) fn elect(
    call: &Call,
    batch: Batch,
    (id, n, order): (Id, u16, &OrderRow),
    offers: &[(Id, OfferRow)],
    blocked: &[Blocker],
) -> Result<(Batch, Option<Blocker>), Refusal> {
    let before = read(call, id, n);
    if before
        .as_ref()
        .is_some_and(|row| matches!(row.state, ClaimState::Rented(_)) && !released(call, row))
    {
        return Ok((batch, None));
    }
    let homes = homes(offers, blocked);
    let named = order
        .rent_from
        .map(|line| accounts(call, line))
        .unwrap_or_default();
    let facts = if homes.is_empty() || named.is_empty() {
        None
    } else {
        facts(call, id, order, homes)
    };
    let Some(facts) = facts else {
        let batch = match &before {
            Some(row) => forget(call, batch, id, n, row.round)?,
            None => batch,
        };
        return Ok((batch, None));
    };
    let now = call.cx.at;
    let after_ms = call
        .setting_int(
            &keys::RENT_OVERFLOW_AFTER_SECS,
            defaults::RENT_OVERFLOW_AFTER_SECS,
        )
        .saturating_mul(1_000);
    let long = |since: Moment| now.0.saturating_sub(since.0) >= after_ms;
    // Where no wait stands (none yet, a claim that is gone, a box that was never made or that ran nothing) a new one
    // starts, under a round the attempt never came to.
    let (busy_since, round, state) = match &before {
        Some(row) if unclaimed(&row.state) => (row.busy_since, row.round, row.state.clone()),
        _ => (now, new_round(call, id, n), ClaimState::Waiting),
    };
    let due = long(busy_since);
    let (round, state) = match state {
        ClaimState::CapReached { at, .. } if long(at) => {
            (round.saturating_add(1), ClaimState::Proposed)
        }
        capped @ ClaimState::CapReached { .. } => (round, capped),
        ClaimState::Proposed if due => drawn(call, id, n, round, &named)?,
        _ if due => (round, ClaimState::Proposed),
        _ => (round, ClaimState::Waiting),
    };
    let reason = matches!(state, ClaimState::CapReached { .. })
        .then(|| blocker::because(words::RENTED_CAP_REACHED, None));
    let after = ClaimRow {
        facts,
        busy_since,
        round,
        state,
    };
    let batch = if before.as_ref() == Some(&after) {
        batch
    } else {
        put(call, batch, id, n, &after)?
    };
    Ok((batch, reason))
}

/// What became of the reservations of a proposal, read from the issuer's own record: one that did not fit a limit
/// holds the order at that account; one that was given back leaves the proposal to a new round.
fn drawn(
    call: &Call,
    id: Id,
    n: u16,
    round: u32,
    named: &[(Name, Id)],
) -> Result<(u32, ClaimState), Refusal> {
    let Some(place) = call
        .view
        .get(&RowKey::by_id(kinds::ORDER, id))
        .map(|row| row.place)
    else {
        return Ok((round, ClaimState::Proposed));
    };
    let mut returned = false;
    for (provider, account) in named {
        match money(call, create_effect(id, n, round, provider, *account), place)? {
            Money::NoRoom => {
                let state = ClaimState::CapReached {
                    provider: provider.clone(),
                    account: *account,
                    at: call.cx.at,
                };
                return Ok((round, state));
            }
            Money::Returned => returned = true,
            Money::None | Money::Reserved(_) | Money::Settled(_) => {}
        }
    }
    Ok((
        round.saturating_add(u32::from(returned)),
        ClaimState::Proposed,
    ))
}

/// The box of the claim was never made, on the core's own word that its create did not leave or did not take, or it is
/// over and nothing was ever placed on it: the attempt is open to a home and to a new round again. No other end of a
/// box gives the attempt back.
fn released(call: &Call, row: &ClaimRow) -> bool {
    let ClaimState::Rented(rental) = &row.state else {
        return true;
    };
    let made: Option<BoxRow> = call.row(&RowKey::by_id(kinds::BOX, rental.box_id));
    made.is_some_and(|row| {
        let placed = numbered(kinds::PLACEMENT, row.order, row.n);
        is_over(&row) && row.up_told.is_some() && call.view.get(&placed).is_none()
    })
}

/// The box went, or its provider took it away.
fn is_over(row: &BoxRow) -> bool {
    matches!(row.state, BoxState::Gone | BoxState::Lost)
}

/// The box an attempt was placed on is over: nothing runs there any more.
pub(in crate::body) fn box_is_over(call: &Call, placement: &PlacementRow) -> bool {
    let key = placement.box_id.map(|id| RowKey::by_id(kinds::BOX, id));
    key.and_then(|key| call.row(&key))
        .is_some_and(|row| is_over(&row))
}

/// The box that has attempt `n`, when one has it.
pub(in crate::body) fn rental(call: &Call, order: Id, n: u16) -> Option<Rental> {
    let row = read(call, order, n)?;
    match &row.state {
        ClaimState::Rented(rental) if !released(call, &row) => Some((**rental).clone()),
        _ => None,
    }
}

/// The machine the box of `rental` is, once its provider showed it up under its key and the machine's own scope
/// offered it as that box; and only while the box is to be used. Nothing is placed on a box that was only asked for.
pub(in crate::body) fn paired(
    call: &Call,
    rental: &Rental,
    offers: &[(Id, OfferRow)],
) -> Option<Id> {
    let row: BoxRow = call.row(&RowKey::by_id(kinds::BOX, rental.box_id))?;
    let up = row.state == BoxState::Up
        && row.up_told == Some(true)
        && row.resource.is_some()
        && row.hold == Some(rental.lease.hold)
        && !row.let_go_owed
        && !rental.stopped
        && call.cx.at < row.ends_at;
    let machine = row.machine.filter(|_| up)?;
    let offered = offers
        .iter()
        .any(|(m, offer)| *m == machine && offer.rented == Some(rental.box_id));
    offered.then_some(machine)
}

/// The box paid for by a claim that the machine `machine` is, by its provider's word: the serving loop writes it
/// into the machine's own offer.
pub(in crate::body) fn box_here(call: &Call, machine: Id) -> Option<Id> {
    let boxes = call.rows::<BoxRow>(&kinds::BOX, &[]).into_iter();
    let is_here =
        |row: &BoxRow| managed(row) && row.state == BoxState::Up && row.machine == Some(machine);
    boxes
        .filter(|(_, row)| is_here(row))
        .find_map(|(key, _)| Id::from_stored(&key))
}

/// Whether an offer is that of a box a claim paid for (`box_here` alone writes it): no order but the claim's runs
/// there, since every use of the box is inside that one reservation.
pub(crate) fn is_paid_box(offer: &OfferRow) -> bool {
    offer.rented.is_some()
}

/// The provider shows another box, or another machine, under the key of a box a claim paid for: neither is taken.
pub(in crate::body) fn mismatched(row: &BoxRow, told: &RentState) -> bool {
    let RentState::Up {
        resource, machine, ..
    } = told
    else {
        return false;
    };
    let other = |own: &Id| machine.is_some_and(|machine| machine != *own);
    managed(row)
        && (row.resource.as_ref().is_some_and(|own| own != resource)
            || row.machine.as_ref().is_some_and(other))
}

/// A box a claim paid for: only such a box's row names the hold it is paid from.
pub(in crate::body) fn managed(row: &BoxRow) -> bool {
    row.hold.is_some()
}

/// When a box a claim paid for may be let go: every output its run declares is held in the vault, or it never had a
/// run and the order starts none. A workload whose pin cannot be read proves nothing. Time that passed lets a box go in
/// two cases alone. Nobody reaches it ([`out_of_reach`]). Or its card is unused for as long as a box is kept for what is
/// on it (`gpu.rent.keep_output_ms`): nothing was ever placed there ([`unused`]), or its attempt ended without an output
/// it declares (`kept_until`), and none comes any more, since an end is written once every output the machine still
/// stated was settled.
pub(in crate::body) fn safe_to_let_go(call: &Call, row: &BoxRow) -> bool {
    let attempt: Option<AttemptRow> = call.row(&numbered(kinds::ATTEMPT, row.order, row.n));
    let placed = call
        .row::<PlacementRow>(&numbered(kinds::PLACEMENT, row.order, row.n))
        .is_some();
    let open = call
        .row::<OpenRow>(&part(kinds::OPEN, row.order, &[]))
        .is_some();
    if attempt.is_none() && !placed {
        return !open || unused(call, row);
    }
    if attempt.as_ref().is_some_and(|own| out_of_reach(call, own)) {
        return true;
    }
    if super::kept_until(call, row).is_some_and(|until| call.cx.at >= until) {
        return true;
    }
    let ended = attempt.is_some_and(|attempt| attempt.end.is_some());
    let pinned = call
        .row::<OrderRow>(&RowKey::by_id(kinds::ORDER, row.order))
        .and_then(|order| call.row::<WorkloadRow>(&RowKey::by_id(kinds::WORKLOAD, order.workload)));
    let held = |name: &String| {
        call.row::<OutputStored>(&orders::output_key(row.order, row.n, name))
            .is_some_and(|output| output.refused.is_none())
    };
    ended && pinned.is_some_and(|pinned| pinned.pin.outputs.iter().all(held))
}

/// The box is up, nothing was placed on it, and its row was written so longer ago than the time a box is kept for what
/// is on it.
fn unused(call: &Call, row: &BoxRow) -> bool {
    let rental = rental(call, row.order, row.n).filter(|_| row.state == BoxState::Up);
    let up = rental.and_then(|own| call.view.get(&RowKey::by_id(kinds::BOX, own.box_id)));
    let keep_ms = call.setting_int(&keys::RENT_KEEP_OUTPUT_MS, defaults::RENT_KEEP_OUTPUT_MS);
    up.is_some_and(|up| call.cx.at.0 >= up.stamp.when.0.saturating_add(keep_ms))
}

/// The machine of the attempt's box offers itself no more, and nobody could tell of the attempt for as long as the Owner
/// waits before he writes one off (`gpu.write_off.wait_ms`).
fn out_of_reach(call: &Call, attempt: &AttemptRow) -> bool {
    let wait_ms = call.setting_int(&keys::WRITE_OFF_WAIT_MS, defaults::WRITE_OFF_WAIT_MS);
    let now = call.cx.at;
    let since = attempt
        .unconfirmed_since
        .filter(|_| attempt.phase == AttemptPhase::Unconfirmed);
    since.is_some_and(|since| now.0 >= since.0.saturating_add(wait_ms))
        && call
            .offer(attempt.machine)
            .is_none_or(|offer| fit::window_passed(offer.seen_at, now, call.window_ms()))
}

/// `batch` with attempt `n` claimed by the home machine that starts it, for an order that could have rented.
pub(in crate::body) fn home_takes(
    call: &Call,
    batch: Batch,
    id: Id,
    n: u16,
    order: &OrderRow,
    machine: Id,
) -> Result<Batch, Refusal> {
    let before = read(call, id, n);
    // An order that names no line, or that no lead authorised, is never rented for by a claim.
    if order.rent_from.is_none() || (before.is_none() && orders::order_binding(call, id).is_none())
    {
        return Ok(batch);
    }
    // The round this home finds is over with whoever had it: what a proposal reserved, gone by now or not, or a box
    // that was never made, is an earlier round's from here on, and the issuer gives it back.
    let busy_since = before.as_ref().map_or(call.cx.at, |row| row.busy_since);
    let round = match &before {
        Some(row) if matches!(row.state, ClaimState::Home { .. }) => row.round,
        _ => new_round(call, id, n),
    };
    let facts = facts(call, id, order, Vec::new()).or(before.map(|row| row.facts));
    let Some(facts) = facts else {
        // Not one that may rent, and nothing stands to take from: the rent finds no proposal.
        return Ok(call.expect_as_read(batch, key(id, n)));
    };
    put(
        call,
        batch,
        id,
        n,
        &ClaimRow {
            facts,
            busy_since,
            round,
            state: ClaimState::Home { machine },
        },
    )
}

fn invalid(why: &str) -> Refusal {
    refuse(words::INVALID_BINDING, why)
}

/// What the lead asks one box for, from the rows: the order's request and maximum, the ticket's unit, and that nothing
/// of the box is paid for once the job is over.
fn ask(
    call: &Call,
    args: &RentArgs,
    order: &OrderRow,
    bound: &orders::Binding,
) -> Result<Ask, Refusal> {
    let ticket = &bound.ticket;
    let span = order
        .cutoff_ms
        .filter(|ms| *ms > 0)
        .ok_or_else(|| refuse(words::CUTOFF_NEEDED, "a rented attempt names its cutoff"))?;
    let currency =
        Name::parse(&ticket.unit).map_err(|_| invalid("the ticket's unit is no unit of a line"))?;
    let candidates = if args.class.is_empty() {
        Vec::new()
    } else {
        vec![args.class.clone()]
    };
    Ok(Ask {
        rent: RentQuoteAsk {
            account: args.account,
            request: order.request.clone(),
            class: args.class.clone(),
            region: args.region.clone(),
        },
        order: args.order,
        count: 1,
        span,
        currency,
        limit: over_at(Terms::of(call, args.order).as_ref(), ticket),
        scope: ticket.ticket,
        job: super::super::placing::attempt_key(args.order, args.n),
        candidates,
    })
}

/// The proposal this call goes on, with every condition read again: the lead's carrier asks for the lead, the order
/// is open and its next attempt is `args.n`, no home can start it now and those that could are the ones the claim
/// names, and the account is named for the line.
fn proposal(
    call: &Call,
    args: &RentArgs,
    order: &OrderRow,
    bound: &orders::Binding,
) -> Result<ClaimRow, Refusal> {
    let path = &bound.ticket.target;
    let person = |holder: &Holder| holder.person_id();
    if person(&call.cx.for_whom) != Some(path.lead)
        || person(&call.cx.actor) != Some(path.carrier)
        || path.place != call.cx.place
    {
        return Err(invalid(
            "a box is rented by the ticket's carrier for its lead, at the ticket's place",
        ));
    }
    let Some(line) = order.rent_from else {
        return Err(refuse(
            words::NOT_THE_ORDERS_LINE,
            "the order names no line to rent from: it never rents",
        ));
    };
    if call
        .row::<OpenRow>(&part(kinds::OPEN, args.order, &[]))
        .is_none()
    {
        return Err(refuse(
            words::ORDER_CLOSED,
            "a box is rented for an open order only",
        ));
    }
    let row = read(call, args.order, args.n)
        .ok_or_else(|| invalid("no box is proposed for this attempt"))?;
    match &row.state {
        ClaimState::Proposed => {}
        ClaimState::Home { .. } => {
            return Err(refuse(
                words::ORDER_CLAIMED,
                "a home machine has the attempt",
            ));
        }
        ClaimState::Rented(_) => return Err(refuse(words::BOX_STANDS, "a box has the attempt")),
        ClaimState::CapReached { .. } => {
            return Err(refuse(
                words::RENTED_CAP_REACHED,
                "the last reservation did not fit a limit of its account",
            ));
        }
        ClaimState::Waiting => {
            return Err(invalid("the homes were not busy long enough for a box"));
        }
    }
    let last = call.placements(args.order).pop().map(|(n, _)| n);
    let ended = |n: u16| {
        call.row::<AttemptRow>(&numbered(kinds::ATTEMPT, args.order, n))
            .is_some_and(|a| a.end.is_some())
    };
    if last.is_some_and(|n| !ended(n)) || args.n != last.map_or(1, |n| n.saturating_add(1)) {
        return Err(refuse(
            words::ATTEMPT_OPEN,
            "the attempt is not the order's next one",
        ));
    }
    if !accounts(call, line).contains(&(args.provider.clone(), args.account)) {
        let why = format!(
            "the Setting {} names no such account for this line",
            keys::RENT_ACCOUNTS
        );
        return Err(refuse(words::NO_ACCOUNT, why));
    }
    super::not_held_off(call, args)?;
    let pinned: WorkloadRow = call
        .row(&RowKey::by_id(kinds::WORKLOAD, order.workload))
        .ok_or_else(|| invalid("the order's workload is not here"))?;
    let mut offers: Vec<(Id, OfferRow)> = call
        .offers()
        .into_iter()
        .filter(|(_, offer)| !is_paid_box(offer))
        .collect();
    // The homes are judged as the placing loop judges them: with what stands leased on each scratch taken off, with the
    // warm trees each one holds, and by what the lead bound.
    let book = Book::read(call);
    book.charge_scalars(&mut offers);
    let (warm, terms) = (Warm::of(call), Terms::of(call, args.order));
    let mut blocked = Vec::new();
    for (machine, offer) in &offers {
        let reasons = place_exit::blockers(
            call,
            &book,
            args.order,
            order,
            terms.as_ref(),
            &pinned,
            *machine,
            &warm.meets(call, args.order, order, offer),
            None,
        )?;
        if reasons.is_empty() {
            return Err(refuse(
                words::ORDER_CLAIMED,
                "a home machine can start the attempt now",
            ));
        }
        blocked.extend(reasons);
    }
    if facts(call, args.order, order, homes(&offers, &blocked)).as_ref() != Some(&row.facts) {
        return Err(invalid(
            "what the proposal stands on changed since it was made",
        ));
    }
    Ok(row)
}

fn offered(call: &Call, offer: &Offer, args: &RentArgs, ask: &Ask) -> Result<(), Refusal> {
    let now = call.cx.at;
    if offer.pack != args.provider {
        return Err(refuse(
            words::RENT_TERMS_CHANGED,
            "the offer is another provider's",
        ));
    }
    if let Some(why) = offer.refuses(ask, now) {
        return Err(refuse(
            words::RENT_TERMS_CHANGED,
            format!("the offer is not one to take now: {why}"),
        ));
    }
    if now.0
        > offer
            .read_at
            .0
            .saturating_add(call.setting_int(&keys::QUOTE_VALID_MS, defaults::QUOTE_VALID_MS))
    {
        return Err(refuse(
            words::QUOTE_STALE,
            "the offer's price is older than the Setting allows",
        ));
    }
    Ok(())
}

/// `gpu.box.quote` for an order a lead authorised: the provider's exact offer, after the answer every quote has.
pub(super) fn quote(
    call: &Call,
    args: &RentArgs,
    order: &OrderRow,
    bound: &orders::Binding,
) -> Result<Answer, Refusal> {
    proposal(call, args, order, bound)?;
    let ask = ask(call, args, order, bound)?;
    let port = PortCall::new(ports::RENT, ports::RENT_QUOTE).filled_by(args.provider.clone());
    let bytes = match call.call_of(
        &port,
        &all_in::encode(&ask),
        Some(&RowKey::by_id(kinds::ORDER, args.order)),
    ) {
        PortAnswer::Answered(bytes) => bytes,
        other => return super::super::not_answered(other),
    };
    let offer: Offer = all_in::decode(&bytes).ok_or_else(|| {
        refuse(
            words::PORT_ANSWER_UNREADABLE,
            "the provider's answer is no all-in offer",
        )
    })?;
    offered(call, &offer, args, &ask)?;
    let quoted = BoxQuote {
        amount: offer.maximum,
        ends_at: offer.ends_at,
        quoted_at: offer.read_at,
    };
    Ok(Answer {
        output: encode(&(quoted, offer)),
        ..Answer::default()
    })
}

/// `gpu.box.rent` for an order a lead authorised. The frame holds the offer's whole maximum on the order's line, the
/// core shows a reservation of this very act under the id made here, and the create carries the offer as it is. Its
/// answer proves nothing yet, since it leaves only once this act is in the store: the box is written as asked for,
/// with the end it was offered with, and its provider's look-up says what became of it.
pub(super) fn rent(
    call: &Call,
    args: &RentArgs,
    order: &OrderRow,
    bound: &orders::Binding,
    offer: Offer,
) -> Result<Answer, Refusal> {
    let row = proposal(call, args, order, bound)?;
    offered(call, &offer, args, &ask(call, args, order, bound)?)?;
    let framed = call
        .input
        .money
        .as_ref()
        .map(|money| (&money.amount, &money.line));
    let Some((Amount::Given(amount), LineRead::Line(line))) = framed else {
        return Err(refuse(
            words::QUOTE_SHORT,
            "a rent names its amount and its payer's line in the frame",
        ));
    };
    if order.rent_from != Some(*line) {
        return Err(refuse(
            words::NOT_THE_ORDERS_LINE,
            "the line in the frame is not the line the order named for a rent",
        ));
    }
    if *amount != offer.maximum {
        return Err(refuse(
            words::AMOUNT_NOT_THE_QUOTE,
            "the frame holds another amount than the offer's whole maximum",
        ));
    }
    if offer.maximum > bound.ticket.budget {
        return Err(refuse(
            words::QUOTE_SHORT,
            "the offer's maximum is above the ticket's budget",
        ));
    }
    let effect = create_effect(args.order, args.n, row.round, &args.provider, args.account);
    let lease = match money(call, effect, call.cx.place)? {
        Money::Reserved(lease) if lease.own => lease,
        _ => return Err(invalid("no reservation of this act stands for the box")),
    };
    let reserved = (
        lease.line,
        lease.amount,
        &lease.unit,
        lease.person,
        lease.provider.as_str(),
        lease.account.as_str(),
    );
    let account = args.account.to_hex();
    if reserved
        != (
            *line,
            offer.maximum,
            &offer.ask.currency,
            bound.ticket.target.lead,
            args.provider.as_str(),
            account.as_str(),
        )
    {
        return Err(invalid(
            "the reservation is for another line, amount, person or account",
        ));
    }
    let box_id = box_of(args.order, args.n, row.round);
    let claim = key(args.order, args.n);
    let create = PortCall::new(ports::RENT, ports::RENT_UP).filled_by(args.provider.clone());
    let told = match call.core.fill_outcome(&create) {
        Some(answered) => answered,
        None => call.call_of(
            &create,
            &all_in::encode(&Up {
                key: box_id,
                offer: offer.clone(),
            }),
            Some(&claim),
        ),
    };
    match told {
        PortAnswer::Answered(bytes) => {
            if let Ok(RentState::Refused { word }) = postcard::from_bytes(&bytes) {
                return Err(refuse(word, "the provider refused the box"));
            }
        }
        PortAnswer::DoneNotAtHand(_) => {}
        other => return super::super::not_answered(other),
    }
    let made = BoxRow {
        provider: args.provider.clone(),
        account: args.account,
        line: *line,
        order: args.order,
        n: args.n,
        state: BoxState::Asked,
        resource: None,
        machine: None,
        ends_at: offer.ends_at,
        keep_until: Some(offer.custody_until),
        // The offer is one amount for everything: there is no rate by the second to multiply.
        rate: 0,
        quote: offer.maximum,
        hold: Some(lease.hold),
        up_told: None,
        let_go_owed: false,
        rented_at: Some(call.cx.at),
        downs: 0,
        down_at: None,
    };
    let outcome = BoxOutcome {
        box_id,
        state: made.state,
        ends_at: made.ends_at,
    };
    let rental = Rental {
        box_id,
        attempt: offer.ask.job,
        lease: RentLease {
            line: lease.line,
            generation: lease.generation,
            hold: lease.hold,
            take: lease.take,
            effect,
            amount: lease.amount,
            payer: lease.payer,
        },
        offer,
        under: lease.under,
        restrictions: lease.restrictions,
        stopped: false,
    };
    let mut batch = put(
        call,
        Batch::new(),
        args.order,
        args.n,
        &ClaimRow {
            state: ClaimState::Rented(Box::new(rental)),
            ..row
        },
    )?;
    for key in [
        RowKey::by_id(kinds::ORDER, args.order),
        RowKey::by_id(kinds::WORKLOAD, order.workload),
        orders::binding_key(args.order),
        part(kinds::OPEN, args.order, &[]),
        part(kinds::CANCEL, args.order, &[]),
    ] {
        batch = call.expect_as_read(batch, key);
    }
    let key = RowKey::by_id(kinds::BOX, box_id);
    let batch = batch
        .expect(key.clone(), Expected::Absent)
        .put(call.draft(key, &made)?);
    Ok(Answer {
        batch,
        ..answer(&outcome)
    })
}
