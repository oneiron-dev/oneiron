//! The gpu-jobs half of the body: THE run's order at gpu-jobs is the one under the run's key, placed at the run's
//! place for its starter. It is placed, read, cancelled and given up by that key, or by its exact id.

use super::{TrainBody, decode, nested, nested_bound, recipe, refuse, run_key, ticket};
use crate::forms::{RunRow, RunState, gpu};
use crate::{gpu as gpu_names, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::store::{Row, RowKey};
use core_pack_api::{ActContext, Answer, CoreCalls, InnerCall};

impl TrainBody {
    /// The rows the workload's pin is made from, named in `ActInput::binds` (a pin may be held): the run's row (the
    /// training part's hash and reference), the training part's record, and the kept base's manifest the pin was
    /// checked against (none from scratch). A yes after one of them changed asks again or ends.
    pub(super) fn workload_made_from(
        run: Id,
        body: &RunRow,
        base: &crate::forms::CheckpointPin,
    ) -> Vec<RowKey> {
        let training = body.sets.first().map(|id| record_key(RecordId(*id)));
        let manifest = (!base.files.is_empty()).then(|| super::base::manifest_key(&base.model));
        [run_key(run)]
            .into_iter()
            .chain(training)
            .chain(manifest)
            .collect()
    }

    /// Places (or finds) THE order of this run: `gpu.order.place` with the run's id as the caller's key, so a place
    /// whose order already stands answers that order as it is and places nothing (gpu-jobs' names page, "A caller's
    /// key"). A retry after a stop goes through here; a cancel never does (it reads by the key).
    pub(super) fn order_of_run(
        core: &dyn CoreCalls,
        run: Id,
        body: &RunRow,
    ) -> Result<Result<gpu::OrderOutcome, Answer>, Refusal> {
        let RunState::Dispatching {
            workload: Some(workload),
            ..
        } = body.state
        else {
            return refuse(words::WRONG_STATE, "the run's workload is not pinned");
        };
        let place = gpu::PlaceArgs {
            workload,
            request: None,
            cutoff_ms: None,
            limits: recipe::limits_of(body),
            wishes: gpu::Wishes::default(),
            class: gpu::OrderClass::Background,
            wait: gpu::Wait::Open,
            retry_on: Vec::new(),
            rent_from: None,
            after: None,
            output_to: Some(run),
        };
        let key = run.to_stored().to_vec();
        // The place (with its money) is made from the run's row and may be held: it names that row, so a yes after
        // the run ended, or was discarded, asks again or ends and places nothing (Landing 70, BIND-CALLER-VIEW).
        let args = (place, key);
        let (plain, open) = (gpu_names::ORDER_PLACE, gpu_names::ORDER_PLACE_OPEN);
        let mut verb = &plain;
        let mut placed = nested_bound(core, verb, vec![run_key(run)], &args);
        // A run whose files must first be fetched from a public place opens a network, which a plain place refuses:
        // its order is placed by the rule for that, which asks the Owner first. Nothing is placed, so nothing is
        // fetched, before the yes.
        let opens = |refusal: &Refusal| refusal.word == gpu_names::NEEDS_PLACE_OPEN;
        if matches!(&placed, InnerCall::Refused(refusal) if opens(refusal)) {
            verb = &open;
            placed = nested_bound(core, verb, vec![run_key(run)], &args);
        }
        match placed {
            InnerCall::Done(bytes) => Ok(Ok(decode(&bytes, "gpu.order.place's answer")?)),
            InnerCall::Held(held) => Ok(Err(Answer::waiting_on(held))),
            other => refuse(words::ORDER_REFUSED, format!("{verb}: {other:?}")),
        }
    }

    /// gpu-jobs keeps an order under a caller's key FOR the one its act is for, AT the place of that act (its names
    /// page, "A caller's key"; a nested call runs at the act's own place): the same key for another, or at another
    /// place, is another order. So the order of a run is placed, placed again, read and cancelled by its key in acts
    /// for the run's starter alone, at the run's own place; another's act, or one at a place that holds the run's,
    /// would place a second order, or find none and end a run whose order stands.
    pub(super) fn for_the_starter(
        cx: &ActContext,
        row: &Row,
        body: &RunRow,
    ) -> Result<(), Refusal> {
        if cx.for_whom.id != body.started_by {
            return refuse(
                words::DISPATCH_NOT_SETTLED,
                "a run's order at gpu-jobs is placed and read under the run's key for its starter alone: only the starter starts, cancels or gives up a run dispatching here",
            );
        }
        if cx.place != row.place {
            return refuse(
                words::DISPATCH_NOT_SETTLED,
                "a run's order at gpu-jobs is kept under the run's key at the run's own place: a run dispatching here is started, cancelled and given up at its own place",
            );
        }
        Ok(())
    }

    /// The order that stands under the run's key, read by `gpu.order.by_key`, which places nothing: `Ok(Ok(None))`
    /// when none stands. A read that does not answer leaves the dispatch unsettled: nothing is placed to learn it.
    pub(super) fn order_under_key(
        core: &dyn CoreCalls,
        run: Id,
    ) -> Result<Result<Option<(Id, gpu::OrderState)>, Answer>, Refusal> {
        match nested(core, &gpu_names::ORDER_BY_KEY, &run.to_stored().to_vec()) {
            InnerCall::Done(bytes) => Ok(Ok(
                postcard::take_from_bytes::<Option<gpu::OrderSeen>>(&bytes)
                    .or_else(|_| {
                        refuse(
                            words::INPUT_UNREADABLE,
                            "gpu.order.by_key's answer does not decode",
                        )
                    })?
                    .0
                    .map(|seen| (seen.order, seen.state.state)),
            )),
            InnerCall::Held(held) => Ok(Err(Answer::waiting_on(held))),
            other => refuse(
                words::DISPATCH_NOT_SETTLED,
                format!(
                    "the run is dispatching and gpu.order.by_key did not tell whether its order stands ({other:?}): nothing is placed to learn it"
                ),
            ),
        }
    }

    /// The order under the run's key, read by `gpu.order.by_key` and, when it stands open, cancelled BY THAT KEY with
    /// `why` (in an act `for_the_starter`).
    pub(super) fn cancel_under_key(
        core: &dyn CoreCalls,
        run: Id,
        why: Name,
    ) -> Result<Result<Behind, Answer>, Refusal> {
        let order = match Self::order_under_key(core, run)? {
            Ok(Some((_, gpu::OrderState::GivenUp { .. } | gpu::OrderState::Cancelled)))
            | Ok(None) => return Ok(Ok(Behind::Nothing)),
            Ok(Some((order, gpu::OrderState::Done))) => return Ok(Ok(Behind::Done(order))),
            Ok(Some((order, _))) => order,
            Err(wait) => return Ok(Err(wait)),
        };
        match nested_bound(
            core,
            &gpu_names::ORDER_CANCEL,
            vec![run_key(run)],
            &gpu::CancelArgs {
                order,
                why,
                key: Some(run.to_stored().to_vec()),
            },
        ) {
            // Placed by nobody since the read: none stands, and none is placed.
            InnerCall::Refused(refusal) if refusal.word == gpu_names::NO_ORDER_UNDER_KEY => {
                Ok(Ok(Behind::Nothing))
            }
            InnerCall::Refused(refusal) => refuse(
                words::ORDER_REFUSED,
                format!("gpu.order.cancel by the run's key: {refusal:?}"),
            ),
            answer => Ok(Self::cancelled(answer)),
        }
    }

    /// What a cancel of gpu-jobs answered: closed, open (gpu-jobs only records the stop while an attempt is open: the
    /// rule of `train.cancel`), or a wait.
    pub(super) fn cancelled(answer: InnerCall) -> Result<Behind, Answer> {
        match answer {
            InnerCall::Done(bytes)
                if postcard::from_bytes::<gpu::OrderOutcome>(&bytes)
                    .is_ok_and(|o| o.state == gpu::OrderState::Cancelled) =>
            {
                Ok(Behind::Nothing)
            }
            InnerCall::Held(held) => Err(Answer::waiting_on(held)),
            _ => Ok(Behind::StillOpen),
        }
    }

    /// The id of THE run's order at gpu-jobs: the one under the run's key, placed at the run's place for its starter
    /// (gpu-jobs builds a keyed order's id from those three), or the one of its ticket, which gpu-jobs keys by the
    /// ticket's request in the place of the run. No other order is the run's, whatever it names.
    pub(super) fn keyed_order(row: &Row, body: &RunRow, run: Id) -> Id {
        let key = ticket::order_key(run, body).to_stored();
        gpu::order_id_by_key(&row.place, body.started_by, &key)
    }

    /// The Owner's own give-up of a run another started (the starter has left, or holds no `train.give_up`), or of
    /// one he started when gpu-jobs does not answer the read by the key: he reads THE run's order by its exact id
    /// (`keyed_order`) with `gpu.order.read`, and cancels it by that id when it stands open; a done one is answered.
    /// No list, and no trust in `output_to` or a workload, which any placer writes. A cancel refused because the
    /// order closed since the read is read again. A read that does not answer: `CannotTell`. `own`: the workload of a
    /// run that waits for its ticket, whose request may have been ordered for another job: that order is left alone.
    pub(super) fn owners_cancel(
        core: &dyn CoreCalls,
        run: Id,
        order: Id,
        own: Option<Id>,
    ) -> Result<Result<Behind, Answer>, Refusal> {
        // What gpu-jobs says of the order: `Ok(None)` when it does not tell, `Ok(Some(Nothing))` when none stands.
        let read = || match nested(core, &gpu_names::ORDER_READ, &gpu::OrderRef { order }) {
            InnerCall::Done(bytes) => Ok(postcard::take_from_bytes::<gpu::OrderSeen>(&bytes)
                .ok()
                .map(|(seen, _)| match seen.state.state {
                    _ if own.is_some_and(|own| own != seen.row.workload) => Some(Behind::Nothing),
                    gpu::OrderState::GivenUp { .. } | gpu::OrderState::Cancelled => {
                        Some(Behind::Nothing)
                    }
                    gpu::OrderState::Done => Some(Behind::Done(order)),
                    _ => None,
                })),
            InnerCall::Refused(refusal) if refusal.word == gpu_names::NO_SUCH_ORDER => {
                Ok(Some(Some(Behind::Nothing)))
            }
            InnerCall::Held(held) => Err(Answer::waiting_on(held)),
            _ => Ok(None),
        };
        match read() {
            Ok(Some(Some(closed))) => return Ok(Ok(closed)),
            Ok(Some(None)) => {}
            Ok(None) => return Ok(Ok(Behind::CannotTell)),
            Err(wait) => return Ok(Err(wait)),
        }
        match nested_bound(
            core,
            &gpu_names::ORDER_CANCEL,
            vec![run_key(run)],
            &gpu::CancelArgs {
                order,
                why: words::GIVEN_UP,
                key: None,
            },
        ) {
            // Closed between the read and the cancel: what it closed as.
            InnerCall::Refused(_) => Ok(match read() {
                Ok(Some(Some(closed))) => Ok(closed),
                Ok(_) => Ok(Behind::CannotTell),
                Err(wait) => Err(wait),
            }),
            answer => Ok(Self::cancelled(answer)),
        }
    }

    /// A start resumed by a held place's yes after its run ended: the order under the run's key is cancelled BY THAT
    /// KEY with `why`, and the start is refused by the word of `why` (`train.no_such_run` for a run discarded,
    /// `train.wrong_state` otherwise), its text saying what stands behind: "cancelled" only when no order stands.
    pub(super) fn ended_start(
        core: &dyn CoreCalls,
        run: Id,
        why: Name,
        ended: &str,
    ) -> Result<Answer, Refusal> {
        let word = if why == words::NO_SUCH_RUN {
            words::NO_SUCH_RUN
        } else {
            words::WRONG_STATE
        };
        let behind = match Self::cancel_under_key(core, run, why) {
            Ok(Err(wait)) => return Ok(wait),
            Ok(Ok(Behind::Nothing)) => "no order stands under the run's key (one a held place left there is cancelled by the key)".to_owned(),
            Ok(Ok(Behind::Done(order))) => format!("the order {order:?} under the run's key is done"),
            Ok(Ok(Behind::StillOpen | Behind::CannotTell)) => "the stop of the order under the run's key is recorded while an attempt is open: an order may stand".to_owned(),
            Err(refusal) => format!("an order may stand under the run's key: {}: {}", refusal.word, refusal.why),
        };
        refuse(word, format!("{ended}; {behind}"))
    }
}

/// What stands behind a run dispatching here after a give-up's cancel at gpu-jobs.
pub(super) enum Behind {
    /// No open order: none, a closed one, or one the cancel closed.
    Nothing,
    /// The order is done: a finished, paid result stands at gpu-jobs.
    Done(Id),
    /// gpu-jobs only recorded the stop: an attempt is open.
    StillOpen,
    /// gpu-jobs did not answer the Owner's read or cancel.
    CannotTell,
}
