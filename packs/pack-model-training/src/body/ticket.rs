//! A run whose one order a ticket places. `train.start` pins the workload and answers it with the lead (the run's
//! starter) and the request. The lead names them in a ticket at `gpu-jobs`, which only their own direct call
//! authorises, and a carrier places its order. From then on every act of the run follows the ticket to that order:
//! `gpu.order.for_ticket` tells its lead which order it became, and `gpu.order.bound` shows it.

use super::gpu_order::Behind;
use super::{
    TrainBody, build, decode, done, nested, nested_bound, receipt, recipe, refuse, run_key,
};
use crate::forms::{
    Destination, PinDispatchArgs, RunDetails, RunOutcome, RunRow, RunState, gpu, request_of,
};
use crate::{gpu as gpu_names, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{Batch, Row, View};
use core_pack_api::{ActContext, Answer, CoreCalls, InnerCall};

/// The ticket and the request a run's plan names, when a ticket places its order.
fn ticket_of(body: &RunRow) -> Option<(Id, Id)> {
    match recipe::plan_of(body)?.plan.destination {
        Destination::Ticket { ticket, request } => Some((ticket, request)),
        _ => None,
    }
}

/// What the run's order stands under at `gpu-jobs`: its ticket's request, or else the run's own id.
pub(super) fn order_key(run: Id, body: &RunRow) -> Id {
    ticket_of(body).map_or(run, |(_, request)| request)
}

/// The state a pin leaves a run in. A ticket's workload is ordered by its carrier, any other dispatch by the start.
pub(super) fn state_pinned(pin: &PinDispatchArgs, lead: Id) -> RunState {
    let destination = pin.plan.as_ref().map(|pinned| &pinned.plan.destination);
    match (destination, pin.workload) {
        (Some(Destination::Ticket { request, .. }), Some(workload)) => RunState::Ticketed {
            workload,
            lead,
            request: *request,
        },
        (_, workload) => RunState::Dispatching {
            key: pin.run,
            workload,
        },
    }
}

impl TrainBody {
    /// `gpu-jobs` takes a ticket from a person alone, in an act of their own, and answers anyone else as if there were
    /// none. So a run is started at a ticket, followed to its order and cancelled in such an act alone: in another, "no
    /// ticket" would not say that no order stands.
    pub(super) fn leads_tickets(cx: &ActContext) -> Result<(), Refusal> {
        if cx.actor != cx.for_whom || cx.actor.person_id().is_none() {
            return refuse(
                words::DISPATCH_NOT_SETTLED,
                "a ticket is led by a person, in an act of their own",
            );
        }
        Ok(())
    }

    /// The run's own lead, who alone is told of its ticket: its starter, in an act of their own.
    fn for_the_lead(cx: &ActContext, row: &Row, body: &RunRow) -> Result<(), Refusal> {
        Self::for_the_starter(cx, row, body)?;
        Self::leads_tickets(cx)
    }

    /// `train.start` of a run that waits for its ticket: ordered once the ticket's order stands, and answered as the
    /// first start left it until then.
    pub(super) fn start_ticketed(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        run: Id,
        row: &Row,
        mut body: RunRow,
    ) -> Result<Answer, Refusal> {
        if let Some(wait) = Self::follow_ticket(cx, view, core, run, row, &mut body)? {
            return Ok(wait);
        }
        if let state @ RunState::Ticketed { .. } = body.state {
            return done(&RunOutcome { run, state }, Batch::new());
        }
        self.outcome(run, row, body)
    }

    /// The order the run's ticket became, as its lead reads it ([`Self::for_the_lead`]); `None` while none is placed.
    /// `gpu-jobs` says of a ticket that is not authorised yet what it says of another's, so that is `None` too.
    fn order_of_ticket(
        core: &dyn CoreCalls,
        run: Id,
        row: &Row,
        body: &RunRow,
    ) -> Result<Result<Option<gpu::OrderSeen>, Answer>, Refusal> {
        let Some((ticket, _)) = ticket_of(body) else {
            return refuse(words::WRONG_STATE, "the run's plan names no ticket");
        };
        let untold = |verb: &Name, told: InnerCall| {
            refuse(
                words::DISPATCH_NOT_SETTLED,
                format!("{verb} did not tell of the run's ticket: {told:?}"),
            )
        };
        let for_ticket = &gpu_names::ORDER_FOR_TICKET;
        let placed: gpu::TicketSeen = match nested(core, for_ticket, &ticket) {
            InnerCall::Done(bytes) => decode(&bytes, "gpu.order.for_ticket's answer")?,
            InnerCall::Held(held) => return Ok(Err(Answer::waiting_on(held))),
            InnerCall::Refused(refusal) if refusal.word == gpu_names::INVALID_BINDING => {
                return Ok(Ok(None));
            }
            other => return untold(for_ticket, other),
        };
        let Some(order) = placed.order else {
            return Ok(Ok(None));
        };
        if order != Self::keyed_order(row, body, run) {
            return refuse(
                words::ORDER_REFUSED,
                "the ticket's order answers another request than the one the run named",
            );
        }
        let bound = &gpu_names::ORDER_BOUND;
        match nested(core, bound, &gpu::OrderRef { order }) {
            // The order as `gpu.order.read` answers it, then its ticket and who authorised it, which are not read.
            InnerCall::Done(bytes) => Ok(Ok(Some(decode(&bytes, "gpu.order.bound's answer")?))),
            InnerCall::Held(held) => Ok(Err(Answer::waiting_on(held))),
            other => untold(bound, other),
        }
    }

    /// Follows the ticket of a run that waits for it: the run is ordered once the ticket's order stands, and stays as
    /// it is until then. The order has to be the one the run pinned: its workload, its resources (with the tools of the
    /// build steps that run in its unit) and its placement. `Some`: the answer of an act that waits.
    pub(super) fn follow_ticket(
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        run: Id,
        row: &Row,
        body: &mut RunRow,
    ) -> Result<Option<Answer>, Refusal> {
        Self::for_the_lead(cx, row, body)?;
        let seen = match Self::order_of_ticket(core, run, row, body)? {
            Ok(Some(seen)) => seen,
            Ok(None) => return Ok(None),
            Err(wait) => return Ok(Some(wait)),
        };
        let steps = build::beside(view, run).map(|build| build.steps);
        let steps = steps.unwrap_or_default();
        let resources =
            recipe::plan_of(body).map(|pinned| request_of(&pinned.plan.resources, &steps));
        let as_pinned = matches!(body.state, RunState::Ticketed { workload, request, .. }
            if seen.row.workload == workload && seen.row.output_to == Some(request))
            && resources.as_ref() == Some(&seen.row.request)
            && seen.row.limits.machines == recipe::limits_of(body).machines;
        if !as_pinned {
            return refuse(
                words::ORDER_REFUSED,
                "the ticket's order is not of the workload, the resources and the placement the run pinned",
            );
        }
        body.state = RunState::Ordered { order: seen.order };
        let ordered = RunDetails {
            order: Some(seen.order),
            ..RunDetails::default()
        };
        receipt::add_launch(body, ordered);
        Ok(None)
    }

    /// The order a cancel of a run dispatched here has to cancel, if one stands: the one its row names, or the one READ
    /// under its key or its ticket (a cancel never places one). A ticket's workload is withdrawn first: from then on the
    /// ticket places no order, and what it shows is final. The ticket is in the workload's spec, so the workload is this
    /// run's alone, and an order of another one under the ticket is another job's.
    pub(super) fn order_to_cancel(
        cx: &ActContext,
        core: &dyn CoreCalls,
        run: Id,
        row: &Row,
        body: &RunRow,
    ) -> Result<Result<Option<Id>, Answer>, Refusal> {
        let workload = match body.state {
            RunState::Ordered { order } => return Ok(Ok(Some(order))),
            RunState::Ticketed { workload, .. } => workload,
            _ => {
                Self::for_the_starter(cx, row, body)?;
                let found = Self::order_under_key(core, run)?;
                return Ok(found.map(|found| found.map(|(order, _)| order)));
            }
        };
        Self::for_the_lead(cx, row, body)?;
        if let Some(wait) = Self::withdraw(core, run, workload)? {
            return Ok(Err(wait));
        }
        let seen = Self::order_of_ticket(core, run, row, body)?;
        let closed = |state: &gpu::OrderState| {
            matches!(
                state,
                gpu::OrderState::GivenUp { .. } | gpu::OrderState::Cancelled
            )
        };
        let own =
            |seen: &gpu::OrderSeen| seen.row.workload == workload && !closed(&seen.state.state);
        Ok(seen.map(|seen| seen.filter(own).map(|seen| seen.order)))
    }

    /// What stands behind a run that is given up while it waits for its ticket. That is the Owner's alone (`opened`), in
    /// an act of his own at the run's place: its starter cancels it. The workload is withdrawn first, as by a cancel,
    /// and then the order that stands under the ticket's request is read and cancelled by its id.
    pub(super) fn behind_ticket(
        cx: &ActContext,
        core: &dyn CoreCalls,
        opened: bool,
        run: Id,
        row: &Row,
        body: &RunRow,
        workload: Id,
    ) -> Result<Result<Behind, Answer>, Refusal> {
        if !opened || cx.actor != cx.for_whom || cx.place != row.place {
            return refuse(
                words::WRONG_STATE,
                "a run that waits for its ticket is cancelled by its starter, and given up by the Owner alone, at the run's own place",
            );
        }
        if let Some(wait) = Self::withdraw(core, run, workload)? {
            return Ok(Err(wait));
        }
        let order = Self::keyed_order(row, body, run);
        Self::owners_cancel(core, run, order, Some(workload))
    }

    /// Withdraws a ticket's workload. `Some`: the answer of an act that waits.
    fn withdraw(core: &dyn CoreCalls, run: Id, workload: Id) -> Result<Option<Answer>, Refusal> {
        let named = gpu::WorkloadRef { workload };
        let verb = &gpu_names::WORKLOAD_WITHDRAW;
        match nested_bound(core, verb, vec![run_key(run)], &named) {
            InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => Ok(None),
            InnerCall::Held(held) => Ok(Some(Answer::waiting_on(held))),
            InnerCall::Refused(refusal) => {
                refuse(words::ORDER_REFUSED, format!("{verb}: {refusal:?}"))
            }
        }
    }
}
