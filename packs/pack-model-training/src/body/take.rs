//! `train.take` and the entry that hears an order's end: every returned file is checked against its pin before it
//! is kept (`returned.rs`). "Kept, unproved" is written only after every file matched; one mismatch is
//! `train.custody_failed`. No take writes "Returned": the pack's own replay of the pinned probes is `train.test`'s.
//! Whatever a run that is over left, what the compute told of it goes into the run's receipt (`receipt.rs`). Of an
//! order here, the take hears what became of each build step that ran in its unit, and stores each that ended with 0
//! (`build.rs`) before the program's files come home; one that failed ends the run `train.build_failed`. The take
//! that sees the order of a run here end keeps the run's records beside it (`judging.rs`): the record its program
//! wrote, when its start named one, and what the host measured of it. A record named that does not come home whole and
//! fit is `train.record_unfit`, and nothing of the run is kept.

use super::judging::{self, Heard};
use super::returned::{Left, bring_home};
use super::{PART_BYTES, TrainBody, beside_run, build, decode, done, nested, receipt, refuse};
use crate::formats::KeptFile;
use crate::forms::{
    BuildSeen, CheckpointPin, ComputeFetch, ComputeKey, ComputeState, Evidence, FilePin, Judging,
    RunDetails, RunRow, RunState, RunsOn, gpu,
};
use crate::{gpu as gpu_names, kinds, ports, pure, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{Batch, Draft, Row, View};
use core_pack_api::{ActContext, Answer, CoreCalls, InnerCall, PortCall};
use std::collections::BTreeSet;

/// The most bytes one fetch asks a service for: a stretch, so one answer stays bounded.
const FETCH_STRETCH: u64 = 8 << 20;

/// What a poll of the compute tells.
enum Polled {
    /// The compute holds the run and it goes on.
    Running,
    /// The compute cannot tell, or does not know the run: nothing changes, and nothing is sent again.
    Unknown,
    /// The run is over: what the compute told of it, and what it left; of an order here whose start pinned build
    /// steps, those steps with what became of each that ran in its unit; and, of an order here, what its take heard
    /// beside.
    Ended(Option<Evidence>, Left, Option<BuildSeen>, Option<Heard>),
    /// The take of the run's build steps waits on a held act.
    Waits(Answer),
}

/// The answer of a read at `gpu-jobs`.
fn read(verb: &Name, call: InnerCall) -> Result<Vec<u8>, Refusal> {
    match call {
        InnerCall::Done(bytes) => Ok(bytes),
        InnerCall::Refused(refusal) => Err(refusal),
        other => refuse(words::ORDER_REFUSED, format!("{verb}: {other:?}")),
    }
}

/// What the attempt `n` of the run's order ran on, as its machine told `gpu-jobs`; `None` when it told nothing.
fn ran_on(core: &dyn CoreCalls, order: Id, n: u16) -> Result<Option<gpu::RanOn>, Refusal> {
    let ask = gpu::OutputAsk {
        order,
        n,
        name: None,
        from: 0,
        len: 0,
    };
    let call = nested(core, &gpu_names::OUTPUT_READ, &ask);
    let seen = read(&gpu_names::OUTPUT_READ, call)?;
    let seen: gpu::OutputsSeen = decode(&seen, "gpu.output.read's answer")?;
    Ok(seen.ran_on.map(receipt::of_machine))
}

impl TrainBody {
    /// `train.take`: by hand, or from the entry that hears. A run that waits for its ticket is followed to the order
    /// the ticket became, and taken by that.
    pub(super) fn take(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        run: Id,
    ) -> Result<Answer, Refusal> {
        // Only the hearing can take on the pack's own authority. A call back
        // from a different pack in that chain cannot choose a run for it.
        let (row, mut body) = if cx.is_own_act_of(&crate::PACK) {
            let (row, body) = Self::run_at(cx, view, run)?;
            if core.calling_pack() != Some(crate::PACK)
                || row.place != cx.place
                || body.runs_on != RunsOn::Here
                || !matches!(body.state, RunState::Ordered { .. })
            {
                return Err(Self::no_run());
            }
            (row, body)
        } else {
            self.run_row(cx, view, core, run)?
        };
        let waits = matches!(body.state, RunState::Ticketed { .. });
        if waits && let Some(wait) = Self::follow_ticket(cx, view, core, run, &row, &mut body)? {
            return Ok(wait);
        }
        let followed = self.put_run(&row, run, &body);
        let (judging, names_max) = (judging::judging_beside(view, run), judging::names_max(cx));
        let judged = (judging.as_ref(), names_max);
        let (mut batch, state) = match self.take_run(core, view, run, &row, body, judged)? {
            Ok(taken) => taken,
            Err(wait) => return Ok(wait),
        };
        // Nothing is taken of an order still open. A run that has just reached it by its ticket is ordered by it.
        if waits && batch.wants.is_empty() && matches!(state, RunState::Ordered { .. }) {
            batch = followed;
        }
        done(&crate::forms::RunOutcome { run, state }, batch)
    }

    /// The take of one run: its batch and the state it ends in. A run still running answers its state unchanged.
    /// `Ok(Err(answer))`: the take waits on a held act.
    fn take_run(
        &self,
        core: &dyn CoreCalls,
        view: &dyn View,
        run: Id,
        row: &Row,
        mut body: RunRow,
        (judging, names_max): (Option<&Judging>, Option<usize>),
    ) -> Result<Result<(Batch, RunState), Answer>, Refusal> {
        let ordered = match &body.state {
            RunState::Ordered { order } => Some(*order),
            _ => None,
        };
        let polled = match (&body.state, &body.runs_on) {
            (
                RunState::SentOut { key }
                | RunState::SentUnconfirmed { key }
                | RunState::Dispatching { key, .. },
                RunsOn::Outside { filler },
            ) => self.poll_outside(core, *key, filler, &body)?,
            // THE run's order is the one under its key: an order the row names that is not it is no result of the run.
            (RunState::Ordered { order }, RunsOn::Here)
                if *order != Self::keyed_order(row, &body, run) =>
            {
                return refuse(
                    words::WRONG_STATE,
                    "the run's row names an order that is not the one under the run's key: it is not taken as the run's result",
                );
            }
            (RunState::Ordered { order }, RunsOn::Here) => {
                let build = build::beside(view, run);
                let judged = (judging, names_max);
                self.outputs_here(core, *order, &body, (run, row), build, judged)?
            }
            // No order of its ticket stands yet.
            (RunState::Ticketed { .. }, _) => return Ok(Ok((Batch::new(), body.state))),
            (
                RunState::Returned
                | RunState::KeptUnproved
                | RunState::Taken
                | RunState::CustodyFailed { .. }
                | RunState::GivenUp { .. }
                | RunState::Cancelled,
                _,
            ) => return Ok(Ok((Batch::new(), body.state))),
            _ => return refuse(words::WRONG_STATE, "only a started run is taken"),
        };
        let (evidence, left, build, heard) = match polled {
            Polled::Ended(evidence, left, build, heard) => (evidence, left, build, heard),
            Polled::Waits(wait) => return Ok(Err(wait)),
            // A run sent unconfirmed that the service now says it holds is sent out: written from that answer.
            Polled::Running => {
                if let RunState::SentUnconfirmed { key } | RunState::Dispatching { key, .. } =
                    body.state
                {
                    body.state = RunState::SentOut { key };
                    return Ok(Ok((self.put_run(row, run, &body), body.state)));
                }
                return Ok(Ok((Batch::new(), body.state)));
            }
            Polled::Unknown => return Ok(Ok((Batch::new(), body.state))),
        };
        // What became of the build steps stands beside the run, written with its end.
        let mut batch = Batch::new();
        if let Some(build) = &build {
            batch = batch.put(build::row(run, row.place, build));
        }
        let unfit_record = heard.as_ref().is_some_and(|heard| heard.program.is_none());
        if let Some(heard) = heard {
            let records = judging::records_of(core, heard, evidence.as_ref(), judging);
            let beside = beside_run(run, judging::RECORDS);
            let records = Draft::in_form(beside, kinds::RECORDS, row.place, &records);
            batch = batch.put(records.expect("a run's records encode"));
        }
        body.state = match left {
            Left::Files(files) => {
                let model = body.base.as_ref().map(|base| base.model.clone());
                let pins = files.iter().map(|KeptFile(_, pin, _)| pin.clone());
                let pin = CheckpointPin {
                    model: model.unwrap_or_default(),
                    files: pins.collect(),
                };
                body.checkpoint = Some(pure::checkpoint_digest(&pin));
                for file in &files {
                    let beside = [b"result/".as_slice(), file.1.name.as_bytes()].concat();
                    batch = file.put(batch, beside_run(run, &beside), kinds::RESULT, row.place);
                }
                // Not `Returned`: the pack has not replayed the pinned probes itself (`train.test` does), so the custody
                // is not proved and nothing binds from this run.
                RunState::KeptUnproved
            }
            Left::GaveUp(why) => RunState::GivenUp { why },
            Left::Cancelled => RunState::Cancelled,
            Left::Unfit if unfit_record => RunState::CustodyFailed {
                word: words::RECORD_UNFIT,
            },
            Left::Unfit => RunState::CustodyFailed {
                word: words::CUSTODY_FAILED,
            },
        };
        let succeeded = evidence.as_ref().and_then(|told| told.succeeded);
        let told = RunDetails {
            evidence,
            ran_on: match ordered.zip(succeeded) {
                Some((order, n)) => ran_on(core, order, n)?,
                None => None,
            },
            ..RunDetails::default()
        };
        receipt::add_take(&mut body, told);
        Ok(Ok((batch.and(self.put_run(row, run, &body)), body.state)))
    }

    /// Asks the service what became of the run, and brings its files home when it ended.
    fn poll_outside(
        &self,
        core: &dyn CoreCalls,
        key: Id,
        filler: &Name,
        body: &RunRow,
    ) -> Result<Polled, Refusal> {
        // Poll and fetch are reads: they answer while the body runs (the contract's `PortAnswer::answered`).
        let ask = |op: Name, bytes: Vec<u8>| {
            let port = PortCall::new(ports::COMPUTE, op).filled_by(filler.clone());
            core.call_port(&port, &bytes, None).answered()
        };
        let spec = body.spec.unwrap_or(key);
        let poll = postcard::to_allocvec(&ComputeKey { key, spec }).expect("encodes");
        let state = ask(ports::COMPUTE_POLL, poll)?;
        let state: ComputeState = decode(&state, "the service's state")?;
        let (files, measures, timeline, ended, probes) = match state {
            ComputeState::Ended {
                files,
                measures,
                timeline,
                key,
                spec,
                probes,
            } => (files, measures, timeline, (key, spec), probes),
            ComputeState::Failed { word } => {
                return Ok(Polled::Ended(None, Left::GaveUp(word), None, None));
            }
            ComputeState::Running => return Ok(Polled::Running),
            ComputeState::NotKnown | ComputeState::CannotTell => return Ok(Polled::Unknown),
        };
        if !pure::measures_finite(&measures) {
            let why = "the service's measures are not finite";
            return refuse(words::NOT_FINITE, why);
        }
        // The end of another run or spec tells nothing of this one (old `connector.rs` 126 to 173).
        if ended != (key, spec) {
            return Ok(Polled::Ended(None, Left::Unfit, None, None));
        }
        // A probe report that does not hold or does not cover exactly the pack's pinned probes, or a timeline that
        // breaks a rule (the result could not say which mixture trained it), fails the custody before a byte is
        // fetched.
        let pinned = body.probes.as_ref();
        let fit = pure::probe_report_holds(&probes)
            && pinned.is_some_and(|plan| pure::probe_report_covers(plan, &probes))
            && timeline.as_ref().is_none_or(|t| t.validate().is_ok());
        let evidence = Some(receipt::of_service(measures, probes, timeline));
        if !fit {
            return Ok(Polled::Ended(evidence, Left::Unfit, None, None));
        }
        let fetch = |file: &FilePin, from: u64, len: u64| {
            let name = file.name.clone();
            let fetch = ComputeFetch {
                key,
                name,
                from,
                len,
            };
            let fetch = postcard::to_allocvec(&fetch).expect("encodes");
            ask(ports::COMPUTE_FETCH, fetch)
        };
        let left = bring_home(core, &body.writes, files, FETCH_STRETCH, fetch)?;
        Ok(Polled::Ended(evidence, left, None, None))
    }

    /// The end of the run's order at `gpu-jobs`, read through its published read verbs (a pack reads another pack's
    /// rows only so): the order with every attempt at it by `gpu.order.read`, and by `gpu.output.read` the outputs of
    /// the attempt that succeeded. An attempt that failed may have left outputs too: they are not the run's. Of the
    /// build steps that ran in the unit, what the attempt read left tells how each ended (the one that succeeded, else
    /// the last one): each that ended with 0 is stored, also when the program failed after it.
    fn outputs_here(
        &self,
        core: &dyn CoreCalls,
        order: Id,
        body: &RunRow,
        (run, row): (Id, &Row),
        mut build: Option<BuildSeen>,
        (judging, names_max): (Option<&Judging>, Option<usize>),
    ) -> Result<Polled, Refusal> {
        let call = nested(core, &gpu_names::ORDER_READ, &gpu::OrderRef { order });
        let seen = read(&gpu_names::ORDER_READ, call)?;
        let seen: gpu::OrderSeen = decode(&seen, "gpu.order.read's answer")?;
        let evidence = receipt::of_order(&seen);
        let attempts = seen
            .attempts
            .iter()
            .map(|(_, attempt)| attempt.key)
            .collect();
        let mut heard = Heard {
            program: Some(Vec::new()),
            attempts,
        };
        let record = judging.and_then(|judging| judging.record.as_ref());
        let last = seen.attempts.iter().map(|(n, _)| *n).max();
        let (attempt, ended) = match (&seen.state.state, evidence.succeeded) {
            (gpu::OrderState::Done, Some(n)) => (Some(n), None),
            (gpu::OrderState::Done, None) => {
                return refuse(
                    words::INPUT_UNREADABLE,
                    "gpu.order.read answers a done order and no attempt that succeeded",
                );
            }
            (gpu::OrderState::GivenUp { why }, _) => (last, Some(Left::GaveUp(why.clone()))),
            (gpu::OrderState::Cancelled, _) => (last, Some(Left::Cancelled)),
            _ => return Ok(Polled::Unknown),
        };
        let mut failed = false;
        if let (Some(built), Some(n)) = (build.as_mut(), attempt) {
            match build::taken(core, &seen, n, (run, row.place), &built.steps)? {
                Ok(ran) => {
                    failed = ran
                        .iter()
                        .any(|step| step.exit.is_some_and(|exit| exit != 0));
                    built.ran = ran;
                }
                Err(wait) => return Ok(Polled::Waits(wait)),
            }
        }
        if let Some(left) = ended {
            // A step that failed ended the unit before the program: the run ends by that.
            let left = match left {
                Left::GaveUp(_) if failed => Left::GaveUp(words::BUILD_FAILED),
                left => left,
            };
            return Ok(Polled::Ended(Some(evidence), left, build, Some(heard)));
        }
        let Some(n) = attempt else {
            return Ok(Polled::Unknown);
        };
        // The record the program wrote is no file of the run's: it is read whole, and kept as names and numbers.
        if let Some(record) = record {
            let whole = match judging::output_of(&seen, n, record) {
                Some(pin) => judging::output_whole(core, order, n, &pin)?,
                None => None,
            };
            heard.program = whole.and_then(|bytes| pure::record_of(&bytes, names_max));
            if heard.program.is_none() {
                let unfit = Polled::Ended(Some(evidence), Left::Unfit, build, Some(heard));
                return Ok(unfit);
            }
        }
        // What the build steps left is theirs, not the program's.
        let steps = build.as_ref().map(|build| build::outputs(&build.steps));
        let of_steps: BTreeSet<String> = steps.into_iter().flatten().collect();
        // An output that is refused did not come home: without it the files are not the declared ones.
        let outputs = seen.outputs.into_iter();
        let back = outputs
            .filter(|(of, name, output)| {
                let theirs = of_steps.contains(name) || Some(name) == record;
                *of == n && output.refused.is_none() && !theirs
            })
            .map(|(_, name, output)| FilePin {
                name,
                bytes: output.bytes,
                hash: output.hash,
            })
            .collect();
        let fetch = |file: &FilePin, from: u64, len: u64| -> Result<Vec<u8>, Refusal> {
            // `gpu-jobs` kept the output at the length it tells, and refuses a stretch past it.
            let len = len.min(file.bytes - from);
            if len == 0 {
                return Ok(Vec::new());
            }
            let name = Some(file.name.clone());
            let ask = gpu::OutputAsk {
                order,
                n,
                name,
                from,
                len,
            };
            let call = nested(core, &gpu_names::OUTPUT_READ, &ask);
            let seen = read(&gpu_names::OUTPUT_READ, call)?;
            let seen: gpu::OutputsSeen = decode(&seen, "gpu.output.read's answer")?;
            Ok(seen.bytes)
        };
        // A whole part at a time: `gpu-jobs` keeps an output in parts of this length too, and the core opens the whole
        // part for any stretch of it.
        let stretch = PART_BYTES as u64;
        let left = bring_home(core, &body.writes, back, stretch, fetch)?;
        Ok(Polled::Ended(Some(evidence), left, build, Some(heard)))
    }
}
