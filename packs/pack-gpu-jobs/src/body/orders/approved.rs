//! An order that the operator approved for a lead, given by its name (`gpu.order.approved`, `gpu.order.submit`). The
//! host that keeps the approvals says what was approved: a caller that is a program names an order and brings no word
//! of one, so it can submit nothing else. The ticket is made here, of those words and of the offers as they stand now,
//! and every rule of a ticket that its lead brings itself (`gpu.order.authorize`) judges it.

use super::{
    authority, binding, confirm_task, conflict, exact, invalid, person, prepare_beside, reserve,
    ticket_key, visible_state,
};
use crate::body::{Call, answer, detached, encode, refuse};
use crate::forms::{ApprovedAsk, ApprovedOrder, LeadOrder, OrderNamed, OrderOutcome, SubmitArgs};
use crate::{ports, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::Batch;
use core_pack_api::{Answer, PortAnswer, PortCall};
use std::ops::ControlFlow;

/// The order of this name that is approved for the caller, a lead, at the place of the call.
fn approved(call: &Call, name: String) -> Result<ApprovedOrder, Refusal> {
    let (lead, place) = (person(call)?, call.cx.place);
    let ask = ApprovedAsk { lead, place, name };
    let port = PortCall::new(ports::APPROVED, ports::APPROVED_ORDER);
    let found: Option<ApprovedOrder> = match call.ask(&port, &ask, None) {
        Ok(found) => found,
        Err(PortAnswer::Refused(refusal)) => return Err(refusal),
        Err(_) => return Err(invalid()),
    };
    let order = found.ok_or_else(|| {
        let why = format!("no order {:?} is approved: nothing was ordered", ask.name);
        refuse(words::ORDER_NOT_APPROVED, why)
    })?;
    let path = &order.ticket.target;
    if path.lead != lead
        || path.place != place
        || path.carrier == lead
        || call.cx.actor_is_owner(&call.core.owners()?)
    {
        return Err(invalid());
    }
    Ok(order)
}

/// What stands of the order, when its ticket does. Another order that stands under that ticket is a fault.
fn standing(call: &Call, order: &ApprovedOrder) -> Result<Option<LeadOrder>, Refusal> {
    let ticket = order.ticket.ticket;
    let Some(id) = call.row::<Id>(&ticket_key(call, ticket)) else {
        return Ok(None);
    };
    let bound = binding(call, id)?;
    if !detached::is_of(&bound.ticket, order) {
        return Err(conflict());
    }
    let placed = bound
        .placed
        .then(|| visible_state(call, id).ok_or_else(invalid));
    let placed = placed.transpose()?.map(|row| OrderOutcome {
        order: id,
        state: row.state,
    });
    Ok(Some(LeadOrder {
        ticket,
        request: Some(bound.ticket.target.request),
        order: placed,
    }))
}

/// What stands of the order; where nothing does, its ticket is reserved for the note `request`. With no note yet it is
/// tried by every other rule and nothing is written: one that would be refused leaves no note behind.
fn give(call: &Call, name: String, request: Option<Id>) -> Result<Answer, Refusal> {
    let order = approved(call, name)?;
    let stands = standing(call, &order)?;
    let is_placed = stands.as_ref().is_some_and(|seen| seen.order.is_some());
    if !is_placed && let Some(wait) = authority(call, &order.ticket.target)? {
        return Ok(wait);
    }
    if let Some(seen) = stands {
        return Ok(answer(&seen));
    }
    let note = request.unwrap_or(order.ticket.ticket);
    let ticket = match detached::planned(call, order, note)? {
        ControlFlow::Continue(ticket) => ticket,
        ControlFlow::Break(wait) => return Ok(wait),
    };
    let seen = LeadOrder {
        ticket: ticket.ticket,
        request,
        order: None,
    };
    if request.is_none() {
        if let Some(wait) = confirm_task(call, &ticket.assignment)? {
            return Ok(wait);
        }
        prepare_beside(call, &ticket, Batch::new())?;
        return Ok(answer(&seen));
    }
    let reserved = reserve(call, ticket_key(call, ticket.ticket), ticket, None)?;
    if reserved.waits_on.is_some() {
        return Ok(reserved);
    }
    Ok(Answer {
        output: encode(&seen),
        ..reserved
    })
}

/// `gpu.order.approved`: what stands of an approved order, or that it can be submitted now.
pub(super) fn look(call: &Call) -> Result<Answer, Refusal> {
    let OrderNamed { name } = exact(&call.input.args)?;
    give(call, name, None)
}

/// `gpu.order.submit`: gives an approved order once. Given again it finds what stands of it, and changes nothing.
pub(super) fn submit(call: &Call) -> Result<Answer, Refusal> {
    let SubmitArgs { name, request } = exact(&call.input.args)?;
    give(call, name, Some(request))
}
