//! The verbs a person or another pack calls: pin and withdraw a workload, place and cancel an order, and the reads.

mod approved;
mod lane_kind;
pub(super) mod wake;

use super::{Call, answer, encode, numbered, part, parted, refuse};
use crate::fleet::window::{self, Authorisation, JobOptions};
use crate::forms::{
    Blocker, CallerKey, CancelRequest, CancelRow, DrainClearRow, MachineRef, MachineSeen,
    NETWORK_NONE, OfferRow, OpenRow, OrderFound, OrderListed, OrderOutcome, OrderRef, OrderRow,
    OrderSeen, OrderStands, OrderState, OrderStateRow, OutputAsk, OutputRow, OutputStored,
    OutputsSeen, PlaceArgs, SteerRow, Wait, WorkloadPin, WorkloadRef, WorkloadRow, WorkloadSeen,
};
use crate::forms::{
    BoundOrder, DispatchQuery, DispatchSeen, JobTicket, Redemption, ReturnPath, TicketSeen,
};
use crate::pin::{PinBounds, check_pin_shape, check_request_shape, digest, request_within};
use crate::{blocker, kinds, purposes, stop, verbs, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::fingerprint::file_hash;
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::grant::{GrantKind, Holder, Reach};
use core_pack_api::rows::memory::{EntityBody, EntityId, TABLE_ENTITY};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, Expected, RowKey};
use core_pack_api::{ActInput, InnerCall};
use forms_tasks::Brief;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::collections::BTreeMap;
use std::collections::BTreeSet;

/// A workload's id: its pin's digest at the place it is pinned at. The same pin at two places is two workloads,
/// so a pin never reaches a row outside the place of its call.
pub(super) fn workload_id_at(place: &Place, pin: &WorkloadPin) -> Id {
    Id::of(
        purposes::WORKLOAD,
        &[&encode(place), digest(pin).as_bytes()],
    )
}

/// The most bytes of a caller's key. It bounds what a caller's frame makes this body hash; it is no policy.
const CALLER_KEY_BYTES_CEILING: usize = 256;

/// The arguments of `gpu.order.place`, and the caller's key when one follows them: the form's bytes, then the key as
/// bytes with their length. A frame with no key reads as it always did. The options of a job bind with its lead's
/// ticket alone: a frame that carries them here is refused, never placed without them.
fn place_args(call: &Call) -> Result<(PlaceArgs, Option<Vec<u8>>), Refusal> {
    let (args, rest) = postcard::take_from_bytes::<PlaceArgs>(&call.input.args).map_err(|_| {
        refuse(
            words::INPUT_UNREADABLE,
            "the arguments do not read as the verb's form",
        )
    })?;
    if rest.is_empty() {
        return Ok((args, None));
    }
    let (key, tail) = postcard::take_from_bytes::<Vec<u8>>(rest).map_err(|_| {
        refuse(
            words::INPUT_UNREADABLE,
            "what follows the arguments does not read as a caller's key",
        )
    })?;
    if [rest, tail].iter().any(|b| b.starts_with(&window::TAG)) {
        return Err(refuse(
            words::INVALID_BINDING,
            "an order placed here is not put off and takes no job options: they bind with a lead's ticket",
        ));
    }
    Ok((args, Some(key)))
}

/// The id of the order a caller's key names: a fingerprint of the place of the call, of the one the act is for, and
/// of the key; never of the key alone, so no caller meets another's order by a key. The key itself is stored
/// nowhere, and the pack keeps no row of a key with no order.
pub(super) fn order_id_by_key(call: &Call, key: &[u8]) -> Result<Id, Refusal> {
    order_id_by_key_of(call, call.cx.for_whom.id, key)
}

/// The order that stands, or would, under a key of `person` at the place of the call.
pub(crate) fn order_id_by_key_of(call: &Call, person: Id, key: &[u8]) -> Result<Id, Refusal> {
    if key.is_empty() || key.len() > CALLER_KEY_BYTES_CEILING {
        return Err(refuse(
            words::INPUT_UNREADABLE,
            format!("a caller's key holds 1 to {CALLER_KEY_BYTES_CEILING} bytes"),
        ));
    }
    Ok(keyed_order(&call.cx.place, person, key))
}

fn keyed_order(place: &Place, person: Id, key: &[u8]) -> Id {
    Id::of(
        purposes::ORDER_BY_KEY,
        &[&encode(place), person.as_bytes(), key],
    )
}

pub(super) fn workload(call: &Call, id: Id) -> Result<WorkloadRow, Refusal> {
    call.row(&RowKey::by_id(kinds::WORKLOAD, id))
        .ok_or_else(|| {
            refuse(
                words::NO_SUCH_WORKLOAD,
                "no workload is pinned under this digest here",
            )
        })
}

pub(super) fn order(call: &Call, id: Id) -> Result<OrderRow, Refusal> {
    call.row(&RowKey::by_id(kinds::ORDER, id))
        .ok_or_else(|| refuse(words::NO_SUCH_ORDER, "no order of this id is placed here"))
}

/// `gpu.workload.pin`: the shape is checked before the pin is hashed; the row is written once under its digest.
/// A pin that was withdrawn stands again (the undo of a withdraw).
pub(super) fn pin(call: &Call) -> Result<Answer, Refusal> {
    let pin: WorkloadPin = call.args()?;
    check_pin_shape(&pin, &PinBounds::of_settings(&call.cx.settings))
        .map_err(|why| refuse(words::WORKLOAD_SHAPE, why))?;
    let id = workload_id_at(&call.cx.place, &pin);
    let key = RowKey::by_id(kinds::WORKLOAD, id);
    let mut done = answer(&WorkloadRef { workload: id });
    if call
        .row::<WorkloadRow>(&key)
        .is_none_or(|row| row.withdrawn)
    {
        done.batch = Batch::new().put(call.draft(
            key,
            &WorkloadRow {
                pin,
                withdrawn: false,
            },
        )?);
    }
    Ok(done)
}

/// `gpu.workload.withdraw`: no new order of it is placed; an order already placed goes on.
pub(super) fn withdraw(call: &Call) -> Result<Answer, Refusal> {
    let WorkloadRef { workload: id } = call.args()?;
    let row = workload(call, id)?;
    let mut done = answer(&WorkloadRef { workload: id });
    done.batch = Batch::new().put(call.draft(
        RowKey::by_id(kinds::WORKLOAD, id),
        &WorkloadRow {
            withdrawn: true,
            ..row
        },
    )?);
    Ok(done)
}

pub(super) fn workload_read(call: &Call) -> Result<Answer, Refusal> {
    let WorkloadRef { workload: id } = call.args()?;
    Ok(answer(&WorkloadSeen {
        workload: id,
        row: workload(call, id)?,
    }))
}

pub(super) fn order_verb(call: &Call, name: &Name) -> Result<Answer, Refusal> {
    match name {
        n if n == &verbs::ORDER_PLACE || n == &verbs::ORDER_PLACE_OPEN => {
            place(call, n == &verbs::ORDER_PLACE_OPEN)
        }
        n if n == &verbs::ORDER_AUTHORIZE => authorize(call),
        n if n == &verbs::ORDER_SUBMIT => approved::submit(call),
        n if n == &verbs::ORDER_PLACE_BOUND => place_bound(call),
        n if n == &verbs::ORDER_CANCEL => cancel(call),
        n if n == &verbs::ORDER_STEER => super::steer::steer(call),
        _ => order_query(call, name),
    }
}

fn order_query(call: &Call, name: &Name) -> Result<Answer, Refusal> {
    match name {
        n if n == &verbs::ORDER_BOUND => bound(call),
        n if n == &verbs::ORDER_FOR_TICKET => for_ticket(call),
        n if n == &verbs::ORDER_APPROVED => approved::look(call),
        n if n == &verbs::ORDER_READ => order_read(call),
        n if n == &verbs::ORDER_LIST => order_list(call),
        n if n == &verbs::ORDER_BY_KEY => order_by_key(call),
        n if n == &verbs::ORDER_STATUS => super::reports::order_status(call),
        _ => Err(refuse(
            words::NO_SUCH_ENTRY,
            format!("no order entry {name}"),
        )),
    }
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
    let binding = binding_key(id);
    if call.view.get(&binding).is_some() {
        return Err(conflict());
    }
    // The same act again, or the same caller's key again, answers the order that stands, as it is now, whatever
    // changed since (a withdraw, its `Until` moment, a cancel): nothing is written.
    if let Some(state) = visible_state(call, id) {
        // A key answers its own order only: the same key with another workload, request or limits is a caller's
        // mistake, and is told so instead of being answered an order it did not ask for.
        let differs = |standing: OrderRow| {
            standing.workload != args.workload
                || standing.limits != args.limits
                || args
                    .request
                    .as_ref()
                    .is_some_and(|request| request != &standing.request)
        };
        if caller_key.is_some()
            && call
                .row::<OrderRow>(&RowKey::by_id(kinds::ORDER, id))
                .is_some_and(differs)
        {
            return Err(refuse(
                words::KEY_OF_ANOTHER_ORDER,
                "the caller's key names an order that stands with another workload, request or limits: a new order takes a new key",
            ));
        }
        return Ok(answer(&OrderOutcome {
            order: id,
            state: state.state,
        }));
    }
    let pinned = workload(call, args.workload)?;
    let row = prepare_order(call, args, pinned, open_network)?;
    place_new(
        call,
        id,
        row,
        Batch::new().expect(binding, Expected::Absent),
        None,
    )
}

/// The order `args` describes, as a placing act made at this call would write it, and its workload:
/// every check of that act, and no row. The network is no question here, since nothing is placed.
pub(crate) fn unplaced(call: &Call, args: PlaceArgs) -> Result<(WorkloadRow, OrderRow), Refusal> {
    let pinned = workload(call, args.workload)?;
    let order = prepare_order(call, args, pinned.clone(), true)?;
    Ok((pinned, order))
}

fn prepare_order(
    call: &Call,
    args: PlaceArgs,
    pinned: WorkloadRow,
    open_network: bool,
) -> Result<OrderRow, Refusal> {
    if pinned.pin.scope_form == crate::fleet::wake::RESIDENT {
        return Err(invalid());
    }
    build_order(call, args, pinned, open_network)
}

fn build_order(
    call: &Call,
    args: PlaceArgs,
    pinned: WorkloadRow,
    open_network: bool,
) -> Result<OrderRow, Refusal> {
    if pinned.withdrawn {
        return Err(refuse(
            words::WORKLOAD_WITHDRAWN,
            "the workload was withdrawn: no new order of it is placed",
        ));
    }
    if pinned.pin.network != NETWORK_NONE && !open_network {
        return Err(refuse(
            words::NEEDS_PLACE_OPEN,
            format!(
                "the workload opens the network `{}`: place it with {}",
                pinned.pin.network,
                verbs::ORDER_PLACE_OPEN
            ),
        ));
    }
    let request = args.request.unwrap_or_else(|| pinned.pin.request.clone());
    check_request_shape(&request, &PinBounds::of_settings(&call.cx.settings))
        .map_err(|why| refuse(words::REQUEST_SHAPE, why))?;
    if !request_within(&request, &pinned.pin.request) {
        return Err(refuse(
            words::REQUEST_ABOVE_WORKLOAD,
            "the order asks more than its workload's pin allows",
        ));
    }
    // CHOICE[GQ-1]: a cutoff is needed only where money can leave: an order that may rent names the most it runs.
    if args.rent_from.is_some() && args.cutoff_ms.is_none() {
        return Err(refuse(
            words::CUTOFF_NEEDED,
            "an order that may rent a box names its cutoff",
        ));
    }
    if let Some(before) = args.after {
        order(call, before)?;
    }
    if matches!(args.wait, Wait::Until(until) if until <= call.cx.at) {
        return Err(refuse(
            words::WAIT_OVER,
            "an order that waits until a moment names one after now",
        ));
    }
    Ok(OrderRow {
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
    })
}

/// Every entrance publishes the same order, open marker and initial state in one commit. `closed`: why no pass places
/// it yet, when that is known already.
fn place_new(
    call: &Call,
    id: Id,
    row: OrderRow,
    batch: Batch,
    closed: Option<Blocker>,
) -> Result<Answer, Refusal> {
    let key = RowKey::by_id(kinds::ORDER, id);
    let blocked = Vec::from_iter(closed);
    let state = OrderState::Open {
        earliest: blocker::earliest(&blocked),
        blocked,
    };
    let batch = batch
        .expect(key.clone(), Expected::Absent)
        .put(call.draft(key, &row)?)
        .put(call.draft(part(kinds::OPEN, id, &[]), &OpenRow { since: call.cx.at })?)
        .put(call.draft(
            part(kinds::ORDER_STATE, id, &[]),
            &OrderStateRow {
                state: state.clone(),
                tries_by_cause: BTreeMap::new(),
                retry_not_before: None,
            },
        )?);
    Ok(Answer {
        batch,
        ..answer(&OrderOutcome { order: id, state })
    })
}

// ---- Lead-authorised orders ----

#[derive(Serialize, Deserialize)]
pub(super) struct Binding {
    pub(super) ticket: JobTicket,
    pub(super) authorised_by: Id,
    pub(super) placed: bool,
}

fn invalid() -> Refusal {
    refuse(
        words::INVALID_BINDING,
        "no valid job binding here for this caller",
    )
}

fn conflict() -> Refusal {
    refuse(
        words::KEY_OF_ANOTHER_ORDER,
        "this ticket or request already names another order",
    )
}

pub(super) fn exact<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, Refusal> {
    match postcard::take_from_bytes(bytes) {
        Ok((value, [])) => Ok(value),
        _ => Err(invalid()),
    }
}

pub(super) fn person(call: &Call) -> Result<Id, Refusal> {
    if call.cx.actor != call.cx.for_whom {
        return Err(invalid());
    }
    call.cx.actor.person_id().ok_or_else(invalid)
}

pub(super) fn ticket_key_at(place: Place, ticket: Id) -> RowKey {
    RowKey::new(kinds::TICKET, encode(&(place, ticket)))
}

fn ticket_key(call: &Call, ticket: Id) -> RowKey {
    ticket_key_at(call.cx.place, ticket)
}

pub(super) fn binding_key(order: Id) -> RowKey {
    part(kinds::BINDING, order, &[])
}

pub(super) fn order_binding(call: &Call, id: Id) -> Option<Binding> {
    call.row(&binding_key(id))
}

/// The ticket an order is bound to, redeemed or not.
pub(crate) fn bound_ticket(call: &Call, id: Id) -> Option<JobTicket> {
    order_binding(call, id).map(|bound| bound.ticket)
}

/// The same at whatever place the order lies, for an act that weighs the jobs of several companies.
pub(crate) fn ticket_anywhere(call: &Call, id: Id) -> Option<JobTicket> {
    let row = call.view.get(&binding_key(id))?;
    Some(row.read_in_form::<Binding>().ok()?.ticket)
}

pub(crate) fn can_access_bound(call: &Call, id: Id) -> Result<bool, Refusal> {
    let Some(authority) = order_binding(call, id) else {
        return Ok(wake::can_access(call, id)?.unwrap_or(true));
    };
    if call.own {
        return Ok(true);
    }
    if call.cx.actor == call.cx.for_whom && call.cx.actor_is_owner(&call.core.owners()?) {
        return Ok(true);
    }
    let Ok(caller) = person(call) else {
        return Ok(false);
    };
    Ok(super::reports::legacy_bound_lead_allowed(
        call, id, &authority, caller, true,
    ))
}

pub(super) fn ticket_order(ticket: &JobTicket) -> Id {
    let path = &ticket.target;
    keyed_order(&path.place, path.lead, &path.request.to_stored())
}

fn binding(call: &Call, id: Id) -> Result<Binding, Refusal> {
    let bound: Binding = call.row(&binding_key(id)).ok_or_else(invalid)?;
    if bound.ticket.target.place != call.cx.place || ticket_order(&bound.ticket) != id {
        return Err(invalid());
    }
    Ok(bound)
}

/// Grant.show's grants prefix, in the order Grant considers them. This is evidence
/// for the ticket's reference only: Gate judges the actual call and pins its Grant.
#[derive(Deserialize)]
enum Giver {
    Root,
    Build { _table: [u8; 32] },
    Person { _person: Id },
}
#[derive(Deserialize, PartialEq)]
enum GrantState {
    None,
    Standing,
    Ended,
}
#[derive(Deserialize)]
struct GrantSeen {
    id: Id,
    holder: Holder,
    _role: Option<Name>,
    powers: BTreeSet<Name>,
    reach: Reach,
    _giver: Giver,
    _parent: Option<Id>,
    kind: GrantKind,
    _maxima: BTreeMap<Id, u64>,
    narrowings: Vec<(Reach, BTreeSet<Name>)>,
}

fn covers(reach: Reach, place: &Place) -> bool {
    match reach {
        Reach::Vault => true,
        Reach::At(at) => place.is_inside(&at),
    }
}

impl GrantSeen {
    fn names_authority(&self, call: &Call) -> bool {
        let power = &verbs::ORDER_AUTHORIZE;
        self.holder == call.cx.actor
            && self.powers.contains(power)
            && covers(self.reach, &call.cx.place)
            && self.kind.ends().is_none_or(|at| at > call.cx.at)
            && !self
                .narrowings
                .iter()
                .any(|(at, removed)| covers(*at, &call.cx.place) && removed.contains(power))
    }
}

fn authorising_grant(call: &Call, bytes: &[u8]) -> Option<Id> {
    let (grants, _) = postcard::take_from_bytes::<Vec<(GrantSeen, GrantState)>>(bytes).ok()?;
    let (grant, _) = grants
        .into_iter()
        .find(|(grant, state)| *state == GrantState::Standing && grant.names_authority(call))?;
    // A direct, scoped Grant, not a vault-wide role or a delegate's claim.
    (grant.kind.is_ordinary() && matches!(grant.reach, Reach::At(_))).then_some(grant.id)
}

fn dispatch(bytes: &[u8]) -> Option<DispatchSeen> {
    let (body, len) = bytes.split_last_chunk::<4>()?;
    let start = body.len().checked_sub(u32::from_le_bytes(*len) as usize)?;
    exact::<Option<DispatchSeen>>(&body[start..]).ok()?
}

fn current_brief(bytes: &[u8], seen: &DispatchSeen) -> bool {
    let Ok((task, revision, newest, brief, _)) = exact::<(Id, u32, u32, Brief, Option<u8>)>(bytes)
    else {
        return false;
    };
    task == seen.task
        && revision == seen.revision
        && newest == revision
        && file_hash(&encode(&brief)) == seen.digest
}

/// One nested read under the real caller and this pack's Grant, on the encoded frame.
fn ask(call: &Call, verb: &Name, args: Vec<u8>) -> InnerCall {
    let frame = ActInput {
        args,
        ..Default::default()
    }
    .encode();
    call.core.call_verb(verb, &frame)
}

/// A held proof suspends intake. It never writes a reservation or an order.
fn confirm(
    call: &Call,
    verb: Name,
    args: Vec<u8>,
    agrees: impl FnOnce(&[u8]) -> bool,
) -> Result<Option<Answer>, Refusal> {
    match ask(call, &verb, args) {
        InnerCall::Done(bytes) if agrees(&bytes) => Ok(None),
        InnerCall::Held(held) => Ok(Some(Answer::waiting_on(held))),
        InnerCall::Refused(r) if !r.word.is_under(&Name::new("tasks")) => Err(r),
        _ => Err(invalid()),
    }
}

/// A room as `scope.read_rooms` answers it, mirrored by field order.
#[derive(Deserialize)]
struct RoomSeen {
    room: Id,
    place: Place,
    in_now: bool,
}

/// The return room is one `scope.make_room` made at the ticket's place, and the lead
/// is in it now, as the lead's own `scope.read_rooms` shows; never an axis of a place.
fn confirm_room(call: &Call, path: &ReturnPath) -> Result<Option<Answer>, Refusal> {
    match ask(call, &Name::new("scope.read_rooms"), encode(&())) {
        InnerCall::Done(bytes) if room_stands(&bytes, path) => Ok(None),
        InnerCall::Held(held) => Ok(Some(Answer::waiting_on(held))),
        _ => Err(invalid()),
    }
}

/// Reads the rooms at the head of the answer. What describes a room and its status follow them,
/// and decide nothing here: an archived room is written to as before.
fn room_stands(bytes: &[u8], path: &ReturnPath) -> bool {
    postcard::take_from_bytes::<Vec<RoomSeen>>(bytes).is_ok_and(|(rooms, _)| {
        rooms
            .iter()
            .any(|seen| seen.room == path.room && seen.place == path.place && seen.in_now)
    })
}

fn confirm_task(call: &Call, seen: &DispatchSeen) -> Result<Option<Answer>, Refusal> {
    let query = DispatchQuery {
        task: seen.task,
        dispatch_view: true,
    };
    if let Some(wait) = confirm(call, Name::new("tasks.get"), encode(&query), |bytes| {
        dispatch(bytes).as_ref() == Some(seen)
    })? {
        return Ok(Some(wait));
    }
    confirm(
        call,
        Name::new("tasks.brief"),
        encode(&(seen.task, 0u32)),
        |bytes| current_brief(bytes, seen),
    )
}

fn matches_dispatch(ticket: &JobTicket) -> bool {
    let path = &ticket.target;
    let seen = &ticket.assignment;
    path.place == seen.place
        && path.task == seen.task
        && path.dispatch == seen.given
        && path.lead == seen.by
        && path.attempt == seen.attempt
}

fn well_addressed(ticket: &JobTicket) -> bool {
    let path = &ticket.target;
    ticket.recipient == path.lead
        && ticket.order.output_to == Some(path.request)
        && matches_dispatch(ticket)
}

/// A ticket's money and time are bounded: a positive most, a cutoff, and a deadline that the whole cutoff fits
/// before, however long the order waits. One that names a line to rent from says its most in a line's unit; that
/// allows no rent by itself (`renting::claim`).
fn within_budget(ticket: &JobTicket, now: Moment) -> bool {
    let order = &ticket.order;
    let Some(cutoff) = order.cutoff_ms else {
        return false;
    };
    let latest = match order.wait {
        Wait::No => now,
        Wait::Until(until) => until,
        Wait::Open => return false,
    };
    ticket.budget > 0
        && cutoff > 0
        && (order.rent_from.is_none() || Name::parse(&ticket.unit).is_ok())
        && ticket.deadline.0.saturating_sub(latest.0) >= cutoff
}

fn specified(ticket: &JobTicket) -> bool {
    let text = [
        &ticket.need,
        &ticket.prompt,
        &ticket.deliverable,
        &ticket.unit,
        &ticket.entry,
        &ticket.revision,
        &ticket.rule,
        &ticket.verdict_file,
    ];
    let mut names = BTreeSet::new();
    text.iter().all(|value| !value.trim().is_empty())
        && lane_kind::names_its_model(ticket)
        && ticket.need.trim() != ticket.prompt.trim()
        && !ticket.inputs.is_empty()
        && ticket
            .inputs
            .iter()
            .all(|(name, _)| !name.trim().is_empty() && names.insert(name))
}

/// The ticket agrees with its pinned workload: `entry`, `model`, `revision` and `rule` are each
/// one whole element of the pin's `args`, every input is its name directly followed by its hash
/// in lower-case hex, and `verdict_file` is one of the pin's outputs. `spec` is the scope's own.
/// Machine-only work names no model, and its pin names that route.
fn pin_agrees(call: &Call, ticket: &JobTicket, pin: &WorkloadPin) -> bool {
    if super::detached::is_plan_v1(&ticket.rule) {
        return super::detached::pin_agrees_plan_v1(call, ticket, pin);
    }
    let args = &pin.args;
    let named = lane_kind::named(ticket);
    let input_pinned = |(name, hash): &(String, [u8; 32])| {
        let hash = hex::encode(hash);
        args.windows(2)
            .any(|pair| pair[0] == *name && pair[1] == hash)
    };
    named.iter().all(|part| args.iter().any(|arg| arg == part))
        && ticket.inputs.iter().all(input_pinned)
        && pin.outputs.contains(&ticket.verdict_file)
        && pin.network == NETWORK_NONE
        && workload_id_at(&call.cx.place, pin) == ticket.order.workload
}

fn request_note(call: &Call, ticket: &JobTicket) -> Result<Batch, Refusal> {
    let path = &ticket.target;
    let key = RowKey::by_id(TABLE_ENTITY, path.request);
    let memory = call.core.memory();
    let note = memory.read_row(call.view, &key).ok_or_else(invalid)?;
    if note.kind.as_str() != "notes.note" || note.place != path.place || note.stamp.who != path.lead
    {
        return Err(invalid());
    }
    let body = note.read::<EntityBody>().ok_or_else(invalid)?;
    let reference = format!("ticket:{}", ticket.ticket.to_hex());
    let text = memory
        .read_document(call.view, EntityId(path.request))
        .ok_or_else(invalid)?;
    if text != reference || !request_label(&body, &reference) {
        return Err(invalid());
    }
    let mut batch = Batch::new().expect(key, Expected::Version(note.version()));
    let table = Name::new("memory.document");
    for (key, row) in call.view.scan(&table, &path.request.to_stored()) {
        batch = batch.expect(
            RowKey::new(table.clone(), key),
            Expected::Version(row.version()),
        );
    }
    Ok(batch)
}

fn request_label(body: &EntityBody, reference: &str) -> bool {
    let Some(tags) = body.fields.get("tags") else {
        return false;
    };
    body.label == format!("request job: {reference}")
        && body
            .fields
            .get("kind")
            .is_some_and(|kind| kind == "observation")
        && ["request", "request-job"]
            .iter()
            .all(|want| tags.lines().any(|tag| tag == *want))
}

/// Facts append rather than replacing their predecessors. Compare membership too,
/// so even an earlier inner answer cannot hide a new assignment or try. The Gate
/// is the single writer through this act; pin each row in its commit as well.
fn guard_task(call: &Call, seen: &DispatchSeen, mut batch: Batch) -> Result<Batch, Refusal> {
    let mut keys = BTreeSet::from([RowKey::by_id(TABLE_ENTITY, seen.task)]);
    for table in [
        "tasks.fact",
        "tasks.result",
        "tasks.report",
        "memory.document",
    ]
    .map(Name::new)
    {
        let rows = call.view.scan(&table, &seen.task.to_stored());
        keys.extend(
            rows.into_iter()
                .map(|(key, _)| RowKey::new(table.clone(), key)),
        );
    }
    if keys.iter().ne(seen.versions.iter().map(|(key, _)| key)) {
        return Err(invalid());
    }
    for (key, version) in &seen.versions {
        let row = call.view.get(key).ok_or_else(invalid)?;
        if row.version() != *version {
            return Err(invalid());
        }
        batch = batch.expect(key.clone(), Expected::Version(*version));
    }
    Ok(batch)
}

/// The task still stands exactly as the lead dispatched it with this ticket.
pub(super) fn dispatch_stands(call: &Call, seen: &DispatchSeen) -> bool {
    guard_task(call, seen, Batch::new()).is_ok()
}

fn prepare_bound(call: &Call, ticket: &JobTicket) -> Result<(OrderRow, Batch), Refusal> {
    let batch = request_note(call, ticket)?;
    prepare_beside(call, ticket, batch)
}

/// The same but for the request note: `batch` is what the write expects of that one.
fn prepare_beside(
    call: &Call,
    ticket: &JobTicket,
    batch: Batch,
) -> Result<(OrderRow, Batch), Refusal> {
    if !well_addressed(ticket) || !specified(ticket) || !within_budget(ticket, call.cx.at) {
        return Err(invalid());
    }
    let batch = guard_task(call, &ticket.assignment, batch)?;
    let key = RowKey::by_id(kinds::WORKLOAD, ticket.order.workload);
    let pinned = call.view.get(&key).ok_or_else(invalid)?;
    let workload: WorkloadRow = pinned.read_in_form().map_err(|_| invalid())?;
    if pinned.place != call.cx.place || !pin_agrees(call, ticket, &workload.pin) {
        return Err(invalid());
    }
    let batch = lane_kind::admit(call, ticket, &workload.pin, batch)?;
    let row = prepare_order(call, ticket.order.clone(), workload, false).map_err(|_| invalid())?;
    Ok((row, batch.expect(key, Expected::Version(pinned.version()))))
}

/// A direct call always has to stand under the ticket's Grant, even when the
/// task no longer has to stand. Gate uses an Owner's vault Grant in preference
/// to any named power, so that cannot prove a scoped lead Grant.
fn direct_lead(call: &Call, ticket: &JobTicket) -> Result<(), Refusal> {
    let path = &ticket.target;
    if person(call)? != path.lead
        || path.place != call.cx.place
        || call.core.called_by_a_body()
        || call.cx.actor_is_owner(&call.core.owners()?)
    {
        return Err(invalid());
    }
    Ok(())
}

/// The Grant that the ticket names authorises its lead now, who is in the return room now.
fn authority(call: &Call, path: &ReturnPath) -> Result<Option<Answer>, Refusal> {
    if let Some(wait) = confirm(call, Name::new("grant.show"), encode(&()), |bytes| {
        authorising_grant(call, bytes) == Some(path.grant)
    })? {
        return Ok(Some(wait));
    }
    confirm_room(call, path)
}

fn authorize(call: &Call) -> Result<Answer, Refusal> {
    let asked = Authorisation::decode(&call.input.args).ok_or_else(invalid)?;
    let (ticket, options) = asked.into_parts();
    direct_lead(call, &ticket)?;
    let key = ticket_key(call, ticket.ticket);
    let existing = call.row::<Id>(&key);
    // The same ticket with other options, with new ones or with none is not the same authority.
    if let Some(id) = existing
        && (binding(call, id)?.ticket != ticket || !window::same(call, id, options.as_ref()))
    {
        return Err(conflict());
    }
    if let Some(wait) = authority(call, &ticket.target)? {
        return Ok(wait);
    }
    if existing.is_some() {
        return Ok(answer(&ticket.ticket));
    }
    reserve(call, key, ticket, options)
}

fn reserve(
    call: &Call,
    key: RowKey,
    ticket: JobTicket,
    options: Option<JobOptions>,
) -> Result<Answer, Refusal> {
    let mut done = answer(&ticket.ticket);
    let id = ticket_order(&ticket);
    let order = RowKey::by_id(kinds::ORDER, id);
    let reserved = binding_key(id);
    if call.view.get(&reserved).is_some() || call.view.get(&order).is_some() {
        return Err(conflict());
    }
    if let Some(wait) = confirm_task(call, &ticket.assignment)? {
        return Ok(wait);
    }
    if super::detached::is_plan_v1(&ticket.rule)
        && let Some(wait) = super::detached::verify_authorize_plan_v1(call, &ticket)?
    {
        return Ok(wait);
    }
    let (_, mut batch) = prepare_bound(call, &ticket)?;
    if let Some(options) = options {
        batch = window::bind(call, id, &ticket, options, batch)?;
    }
    let authority = Binding {
        ticket,
        authorised_by: call.cx.act,
        placed: false,
    };
    done.batch = batch
        .expect(order, Expected::Absent)
        .expect(key.clone(), Expected::Absent)
        .expect(reserved.clone(), Expected::Absent)
        .put(call.draft(key, &id)?)
        .put(call.draft(reserved, &authority)?);
    Ok(done)
}

fn redeemable(call: &Call, redemption: &Redemption) -> Result<(Id, Binding), Refusal> {
    let key = ticket_key(call, redemption.ticket);
    let id = call.row::<Id>(&key).ok_or_else(invalid)?;
    let authority = binding(call, id)?;
    let ticket = &authority.ticket;
    if person(call)? != ticket.target.carrier
        || ticket.ticket != redemption.ticket
        || redemption.request != ticket.target.request
    {
        return Err(invalid());
    }
    // While no order stands at the lead's request key every fault is an invalid binding;
    // once one stands, a different expected ticket names another order at that key.
    if redemption
        .expected
        .as_ref()
        .is_some_and(|expected| expected != ticket)
    {
        let stands = call.view.get(&RowKey::by_id(kinds::ORDER, id)).is_some();
        return Err(if stands { conflict() } else { invalid() });
    }
    Ok((id, authority))
}

/// The order a ticket of this place names, for the one its lead named as its carrier and under the request it answers.
/// It gives what redeeming the ticket would check, and redeems nothing.
pub(crate) fn of_its_carrier(
    call: &Call,
    ticket: Id,
    request: Id,
) -> Result<(Id, JobTicket), Refusal> {
    let redemption = Redemption {
        ticket,
        request,
        expected: None,
    };
    let (order, authority) = redeemable(call, &redemption)?;
    Ok((order, authority.ticket))
}

fn place_bound(call: &Call) -> Result<Answer, Refusal> {
    use crate::fleet::wake::BoundInput;
    let redemption = match BoundInput::decode(&call.input.args).ok_or_else(invalid)? {
        BoundInput::Ticket(ticket) => ticket,
        BoundInput::Wake(want) => return wake::enqueue(call, want),
    };
    let (id, mut authority) = redeemable(call, &redemption)?;
    if authority.placed {
        let state = visible_state(call, id).ok_or_else(invalid)?.state;
        return Ok(answer(&OrderOutcome { order: id, state }));
    }
    if call.view.get(&RowKey::by_id(kinds::ORDER, id)).is_some() {
        return Err(conflict());
    }
    if let Some(wait) = confirm_task(call, &authority.ticket.assignment)? {
        return Ok(wait);
    }
    if super::detached::is_plan_v1(&authority.ticket.rule) {
        super::detached::verify_place_bound_plan_v1(call, &authority.ticket)?;
    }
    let (mut row, batch) = prepare_bound(call, &authority.ticket)?;
    // The carrier's frame names no options, so it can not leave them out either: they stand beside the binding.
    let closed = window::redeem(call, id, &mut row)?;
    let batch = window::record(call, batch, id, closed.as_ref())?;
    authority.placed = true;
    let batch = call.put_as_read(batch, call.draft(binding_key(id), &authority)?);
    place_new(call, id, row, batch, closed)
}

fn bound(call: &Call) -> Result<Answer, Refusal> {
    let OrderRef { order: id } = exact(&call.input.args)?;
    let authority = binding(call, id)?;
    if !authority.placed || person(call)? != authority.ticket.target.lead {
        return Err(invalid());
    }
    let mut seen = order_seen(call, id)?;
    if matches!(seen.state.state, OrderState::Placed { .. })
        && seen.cancelled.is_none()
        && let Some((n, placement)) = seen.placements.last()
        && !seen.attempts.iter().any(|(m, _)| m == n)
        && let Some(super::serving::MeterSuspension::NoRoom { machine }) =
            call.row(&super::serving::meter_suspension_key(id, *n))
        && machine == placement.machine
    {
        seen.state.state = OrderState::Open {
            blocked: vec![Blocker {
                word: words::CAP_FULL,
                machine: Some(machine),
                key: None,
                clears_at: None,
            }],
            earliest: None,
        };
    }
    Ok(answer(&BoundOrder {
        order: seen,
        ticket: authority.ticket,
        authorised_by: authority.authorised_by,
    }))
}

fn stored_row<T: Serialize + DeserializeOwned>(
    call: &Call,
    key: &RowKey,
) -> Result<(Moment, T), Refusal> {
    let row = call
        .view
        .get(key)
        .filter(|row| row.kind == key.table && row.place == call.cx.place)
        .ok_or_else(invalid)?;
    Ok((row.stamp.when, row.read_in_form().map_err(|_| invalid())?))
}

fn for_ticket(call: &Call) -> Result<Answer, Refusal> {
    let ticket: Id = exact(&call.input.args)?;
    let caller = person(call)?;
    let (authorised_at, id) = stored_row::<Id>(call, &ticket_key(call, ticket))?;
    let (_, authority) = stored_row::<Binding>(call, &binding_key(id))?;
    if authority.ticket.target.place != call.cx.place
        || ticket_order(&authority.ticket) != id
        || authority.ticket.ticket != ticket
        || caller != authority.ticket.target.lead
    {
        return Err(invalid());
    }
    Ok(answer(&TicketSeen {
        authorised_at,
        order: authority.placed.then_some(id),
    }))
}

/// `gpu.order.cancel`: an order with no open attempt is closed in this write. While an attempt of it is open (or
/// its end is not known) the cancel is recorded and the order stays where that attempt's end can still land: the
/// machine that serves the attempt stops it at its next pass, and the placing loop closes the order as cancelled
/// once the end is in. It is never placed again.
///
/// The request names the kind of the stop, or none: then it is graceful. The strongest kind asked for is in force: a
/// force takes the place of a graceful stop under way, and any other request after the first changes nothing.
pub(super) fn cancel(call: &Call) -> Result<Answer, Refusal> {
    let CancelRequest {
        order: id,
        why,
        key,
        kind,
    } = call.args()?;
    // By the caller's key the order is the one that stands under it. When none stands nothing is placed and nothing
    // is written: a later place under the same key is a new order.
    let id = match &key {
        Some(key) => Some(order_id_by_key(call, key)?).filter(|id| call.row::<OrderRow>(&RowKey::by_id(kinds::ORDER, *id)).is_some()).ok_or_else(|| refuse(words::NO_ORDER_UNDER_KEY, "no order stands under this caller's key here: nothing was cancelled and nothing was placed"))?,
        None => id,
    };
    order(call, id)?;
    if !can_access_bound(call, id)? {
        return Err(refuse(
            words::NO_SUCH_ORDER,
            "no order of this id is placed here",
        ));
    }
    let state = call
        .state(id)
        .ok_or_else(|| refuse(words::NO_SUCH_ORDER, "no order of this id is placed here"))?;
    if matches!(
        state.state,
        OrderState::Done | OrderState::GivenUp { .. } | OrderState::Cancelled
    ) {
        return Err(refuse(words::ORDER_CLOSED, "the order is closed already"));
    }
    let last = call.placements(id).last().map(|(n, _)| *n);
    // An order that the pool has is open in the same way until its booking is over.
    let attempt_open = crate::fleet::card::stands(call, id)?
        || last.is_some_and(|n| {
            call.attempts(id)
                .into_iter()
                .find(|(m, _)| *m == n)
                .is_none_or(|(_, attempt)| attempt.end.is_none())
        });
    let cancel_key = part(kinds::CANCEL, id, &[]);
    let standing = call.row::<CancelRow>(&cancel_key);
    // Once the job ended there is nothing left to end: a stronger request changes nothing either.
    let asked = stop::asked(standing.as_ref(), why, kind.unwrap_or_default(), call.cx.at)
        .filter(|_| standing.is_none() || attempt_open);
    let Some(mut cancel) = asked else {
        return Ok(answer(&OrderOutcome {
            order: id,
            state: state.state,
        }));
    };
    if !attempt_open {
        cancel.ended_by = Some(cancel.kind);
    }
    // The order is still open as this call read it: a pass that closed it since makes this write stale. So does another
    // request or a pass that wrote the cancel: a graceful stop is never written over a force. The row lies where the
    // order lies, so whoever may stop the order may ask for the stronger kind.
    let recorded = call.put_as_read(
        Batch::new().expect(part(kinds::OPEN, id, &[]), Expected::Present),
        call.draft_beside(&RowKey::by_id(kinds::ORDER, id), cancel_key, &cancel)?,
    );
    // A box that is only proposed, or whose create has not left, is given up in the same write.
    let recorded = super::renting::claim::stop(call, recorded, id)?;
    if attempt_open {
        return Ok(Answer {
            batch: recorded,
            ..answer(&OrderOutcome {
                order: id,
                state: state.state,
            })
        });
    }
    // The state is expected as this call read it: a placement the placing loop wrote meanwhile is not closed over.
    let batch = call.put_as_read(
        recorded.delete(part(kinds::OPEN, id, &[])),
        call.draft(
            part(kinds::ORDER_STATE, id, &[]),
            &OrderStateRow {
                state: OrderState::Cancelled,
                ..state
            },
        )?,
    );
    Ok(Answer {
        batch,
        ..answer(&OrderOutcome {
            order: id,
            state: OrderState::Cancelled,
        })
    })
}

pub(super) fn order_read(call: &Call) -> Result<Answer, Refusal> {
    let OrderRef { order: id } = call.args()?;
    let seen = order_seen(call, id)?;
    let mut read = answer(&seen);
    if let Some(stands) = where_it_stands(call, id, &seen.state.state) {
        read.output.extend(encode(&stands));
    }
    Ok(read)
}

/// Where a waiting order stands, as the last placing pass that saw it in the line left it. An order that waits no more
/// stands in no line, and one that its caller holds since is out of it at once.
fn where_it_stands(call: &Call, id: Id, state: &OrderState) -> Option<OrderStands> {
    let steering: Option<SteerRow> = call.row(&part(kinds::STEER, id, &[]));
    let waits = matches!(state, OrderState::Open { .. }) && !steering.is_some_and(|row| row.held);
    call.row(&part(kinds::STANDS, id, &[])).filter(|_| waits)
}

/// An order's state as the reads answer it: the placing side's snapshot with the caller's latest disposition
/// (`gpu.order.steer`) laid over its blockers, so a steer shows at once, before the next pass. An order never
/// steered reads exactly as before.
pub(crate) fn visible_state(call: &Call, id: Id) -> Option<OrderStateRow> {
    let state = call.state(id)?;
    Some(match call.row(&part(kinds::STEER, id, &[])) {
        Some(row) => super::steer::seen_state(state, &row),
        None => state,
    })
}

pub(super) fn order_seen(call: &Call, id: Id) -> Result<OrderSeen, Refusal> {
    let row = order(call, id)?;
    if !can_access_bound(call, id)? {
        return Err(refuse(
            words::NO_SUCH_ORDER,
            "no order of this id is placed here",
        ));
    }
    let state = visible_state(call, id)
        .ok_or_else(|| refuse(words::NO_SUCH_ORDER, "no order of this id is placed here"))?;
    Ok(OrderSeen {
        order: id,
        row,
        state,
        cancelled: call
            .row::<CancelRow>(&part(kinds::CANCEL, id, &[]))
            .map(CancelRow::seen),
        placements: call.placements(id),
        attempts: call.attempts(id),
        outputs: outputs_of(call, id),
    })
}

/// `gpu.order.by_key`: the order that stands under a caller's key, as `gpu.order.read` answers it but for where it
/// stands in the line, or nothing. It places nothing. An order the call is not shown (another place, another caller's
/// key) reads as nothing.
pub(super) fn order_by_key(call: &Call) -> Result<Answer, Refusal> {
    let key: CallerKey = call.args()?;
    let found: OrderFound = order_seen(call, order_id_by_key(call, &key)?).ok();
    Ok(answer(&found))
}

pub(super) fn order_list(call: &Call) -> Result<Answer, Refusal> {
    let orders = call.rows::<OrderRow>(&kinds::ORDER, &[]).into_iter();
    let mut listed: Vec<OrderListed> = Vec::new();
    for (key, row) in orders {
        let Some(id) = Id::from_stored(&key) else {
            continue;
        };
        if !can_access_bound(call, id)? {
            continue;
        }
        if let Some(state) = visible_state(call, id) {
            listed.push(OrderListed {
                order: id,
                class: row.class,
                state: state.state,
            });
        }
    }
    Ok(answer(&listed))
}

/// `gpu.machine.list`: every machine's offer. An offer holds no content and lies at the vault's level, so it is
/// given to every holder of the verb's power, wherever the call is made.
pub(super) fn machine_list(call: &Call) -> Result<Answer, Refusal> {
    let allowed = call.own
        || (call.cx.actor == call.cx.for_whom && call.cx.actor_is_owner(&call.core.owners()?))
        || super::reports::has_explicit_machine_list(call);
    if !allowed {
        return Err(refuse(
            words::REPORT_DENIED,
            "full machine list requires Owner or an explicit gpu.machine.list grant",
        ));
    }
    let seen: Vec<MachineSeen> = call
        .offers()
        .into_iter()
        .map(|(machine, offer)| MachineSeen { machine, offer })
        .collect();
    Ok(answer(&seen))
}

/// The outputs of an order that have a row, cut to the place of the call: the attempt's number, the name, the row.
pub(super) fn outputs_of(call: &Call, order: Id) -> Vec<(u16, String, OutputRow)> {
    let prefix = part(kinds::OUTPUT, order, &[]).key;
    let rows = call
        .rows::<OutputStored>(&kinds::OUTPUT, &prefix)
        .into_iter()
        .map(|(key, row)| (key, row.seen()));
    rows.filter_map(|(key, row)| {
        let (n, name) = parted(&key)?.1.split_at_checked(2)?;
        Some((
            u16::from_be_bytes(n.try_into().ok()?),
            String::from_utf8(name.strip_prefix(b"/")?.to_vec()).ok()?,
            row,
        ))
    })
    .collect()
}

/// `gpu.output.read`: with a name, a stretch of that one output's bytes and its row, read by its key: no other row
/// of the order is scanned or answered, at any stretch. With no name, the outputs of the order that came home, what
/// the attempt of the number asked for ran on, and what its host said when it failed to make or start its unit. What a run on a rented box has written so far is read the same way
/// while it runs, and after it was lost: its row says `gpu.attempt_open`, and its length is what there is to read.
pub(super) fn output_read(call: &Call) -> Result<Answer, Refusal> {
    let ask: OutputAsk = call.args()?;
    order(call, ask.order)?;
    if !can_access_bound(call, ask.order)? {
        return Err(refuse(
            words::NO_SUCH_ORDER,
            "no order of this id is placed here",
        ));
    }
    let Some(name) = ask.name else {
        return Ok(answer(&OutputsSeen {
            outputs: outputs_of(call, ask.order),
            bytes: Vec::new(),
            ran_on: call.row(&numbered(kinds::RAN_ON, ask.order, ask.n)),
            said: call.row(&numbered(kinds::SAID, ask.order, ask.n)),
        }));
    };
    let key = output_key(ask.order, ask.n, &name);
    let stored: OutputStored = call.row(&key).ok_or_else(|| {
        refuse(
            words::NO_SUCH_ATTEMPT,
            "the attempt returned no output of this name",
        )
    })?;
    let so_far = stored.is_so_far();
    let (parts, row) = (stored.stretches.clone(), stored.seen());
    if let Some(word) = row.refused.as_ref().filter(|_| !so_far) {
        return Err(refuse(
            word.clone(),
            "this output did not come home: its payload is gone from the machine, or its bytes did not match what the machine stated",
        ));
    }
    // A stretch that ends past the output's end is refused by the core; the row answered beside the bytes holds the length.
    let bytes = if parts.is_empty() {
        call.core.read_blob(
            call.view,
            &key,
            &row.hash,
            ByteRange {
                from: ask.from,
                len: ask.len,
            },
        )?
    } else {
        read_across(call, &key, &parts, ask.from, ask.len)?
    };
    Ok(answer(&OutputsSeen {
        outputs: vec![(ask.n, name, row)],
        bytes,
        ran_on: None,
        said: None,
    }))
}

/// A stretch of an output that came home in several staged parts, each but the last of the serving loop's stretch
/// length. A stretch that ends past the output's end reaches the last part past ITS end, and the core refuses it
/// with its own word, as for an output in one part.
pub(super) fn read_across(
    call: &Call,
    key: &RowKey,
    parts: &[BlobHash],
    from: u64,
    len: u64,
) -> Result<Vec<u8>, Refusal> {
    let (size, end) = (
        super::serving::OUTPUT_STRETCH_BYTES,
        from.saturating_add(len),
    );
    let (mut at, mut bytes) = (from, Vec::new());
    loop {
        let index = ((at / size) as usize).min(parts.len() - 1);
        let start = index as u64 * size;
        let part_end = if index + 1 == parts.len() {
            end
        } else {
            end.min(start + size)
        };
        bytes.extend(call.core.read_blob(
            call.view,
            key,
            &parts[index],
            ByteRange {
                from: at - start,
                len: part_end - at,
            },
        )?);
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

/// Shared drain-clear write reused by both `gpu.machine.clear_drain` and `gpu.machine.clear_incident`.
pub(crate) fn clear_drain_at(call: &Call, machine: Id, at: Moment) -> Result<Batch, Refusal> {
    // An offer lies at the vault's level: the clear is called there, and a call at another place is refused by the
    // Gate, which holds a write to the place its act was judged at.
    let key = RowKey::by_id(kinds::OFFER, machine);
    let offer: OfferRow = call
        .offers()
        .into_iter()
        .find(|(offered, _)| *offered == machine)
        .map(|(_, offer)| offer)
        .ok_or_else(|| refuse(words::NO_SUCH_MACHINE, "no machine of this id offers work"))?;
    if offer.facts.drained_since.is_none() {
        return Err(refuse(
            words::DRAIN_NOT_CLEARABLE,
            "the machine is not drained: there is nothing to clear",
        ));
    }
    // The offer has one writer, the serving loop on its machine: the clear writes a row of its own beside it, and
    // the loop's next pass reads the moment into its offer.
    Ok(Batch::new().put(call.draft_beside(
        &key,
        RowKey::by_id(kinds::DRAIN_CLEAR, machine),
        &DrainClearRow { at },
    )?))
}

/// `gpu.machine.clear_drain`: one write records the moment a machine's drain was cleared. A drain that began
/// before that moment no longer blocks an order; one that begins later does.
pub(super) fn clear_drain(call: &Call) -> Result<Answer, Refusal> {
    let MachineRef { machine } = call.args()?;
    let batch = clear_drain_at(call, machine, call.cx.at)?;
    Ok(Answer {
        batch,
        ..answer(&MachineRef { machine })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::fingerprint::Purpose;

    #[test]
    fn the_return_room_stands_whatever_the_answer_says_after_the_rooms() {
        let id = |name: &str| Id::of(Purpose::new("gpu.test_return_room"), &[name.as_bytes()]);
        let place = Place::whole_world(id("home"));
        let path = ReturnPath {
            place,
            lead: id("lead"),
            carrier: id("carrier"),
            room: id("room"),
            request: id("request"),
            task: id("task"),
            dispatch: id("dispatch"),
            attempt: None,
            grant: id("grant"),
        };
        let active = encode(&vec![(path.room, place, true)]);
        assert!(room_stands(&active, &path));
        // As Scope answers once the room is archived: no description, and its status.
        let archived = |room: Id, in_now: bool| {
            let rooms = vec![(room, place, in_now)];
            encode(&(rooms, 1u8, vec![None::<u8>], 2u8, vec![1u8]))
        };
        assert!(room_stands(&archived(path.room, true), &path));
        assert!(!room_stands(&archived(path.room, false), &path));
        assert!(!room_stands(&archived(id("another room"), true), &path));
        assert!(!room_stands(&[], &path));
    }
}
