//! How a run is judged (`judging_forms.rs`). A judged start's seed takes the place of each `{seed}` of its command, and
//! a checkpoint it goes on from has to be one a run the caller sees kept ([`TrainBody::kept_by_a_run`]). The take of a
//! run here keeps its records beside it: the record its program wrote, and what the host measured of it itself, the
//! time its attempts took a machine and whether they held their cards alone ([`records_of`]). A number of the
//! program's is never written as the host's. `train.evaluate` runs the recipe's own evaluation program in a unit of its
//! own, shown the run's result and the held-out part alone; `train.records` reads all of it, and `train.judge` gives
//! the verdict over two versions' runs, one run a seed, as a goal names it (`verdict.rs`).

use super::inputs::part_file;
use super::{
    RunAccess, TrainBody, beside_run, decode, done, nested, nested_bound, receipt, recipe, refuse,
    run_key,
};
use crate::forms::{
    CardsAsk, CardsSeen, Destination, EvaluateArgs, EvaluationOutcome, EvaluationPinned,
    EvaluationRow, EvaluationState, Evidence, FilePin, GoalNumber, HostRecord, JudgeArgs,
    JudgeSeen, Judging, Named, RecordOf, RunJudged, RunRecords, RunRow, RunState, SEED_WORD,
    SetSide, gpu,
};
use crate::{gpu as gpu_names, keys, kinds, ports, pure, verdict, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::{Batch, BlobHash, Draft, Row, View};
use core_pack_api::{ActContext, Answer, CoreCalls, InnerCall, PortCall};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeSet;

/// Where a run keeps, beside its own row, how its start named it is judged, its records and its evaluation.
pub(super) const JUDGING: &[u8] = b"judging";
pub(super) const RECORDS: &[u8] = b"records";
pub(super) const EVALUATION: &[u8] = b"evaluation";

/// The most seeds and the most floors one goal names, and the most runs a verdict adds the spans of, each going on from
/// the checkpoint of the one before.
const SEEDS_MAX: usize = 64;
const FLOORS_MAX: usize = 64;
const SPANS_MAX: usize = 16;

/// The one number the host measures of a run itself: the time its attempts took a machine.
const OCCUPIED_MS: &str = "occupied_ms";

fn beside<T: Serialize + DeserializeOwned>(view: &dyn View, run: Id, rest: &[u8]) -> Option<T> {
    view.get(&beside_run(run, rest))?.read_in_form().ok()
}

/// How the run's start named it is judged; `None` for a run whose start named nothing of it.
pub(super) fn judging_beside(view: &dyn View, run: Id) -> Option<Judging> {
    beside(view, run, JUDGING)
}

/// The run's records, kept by the take that saw its order end.
pub(super) fn records_beside(view: &dyn View, run: Id) -> Option<RunRecords> {
    beside(view, run, RECORDS)
}

/// The run's evaluation, from its first `train.evaluate` on.
pub(super) fn evaluation_beside(view: &dyn View, run: Id) -> Option<EvaluationRow> {
    beside(view, run, EVALUATION)
}

/// The command with the seed in the place of each `{seed}`. A seed the command has no place for, or a place no seed is
/// named for, is refused: the seed has to reach the program, and nothing else may stand in its place.
pub(super) fn seeded(argv: &mut [String], seed: Option<u64>) -> Result<(), Refusal> {
    let places = argv.iter().any(|word| word.contains(SEED_WORD));
    match seed {
        Some(seed) if places => {
            let seed = seed.to_string();
            for word in argv.iter_mut() {
                *word = word.replace(SEED_WORD, &seed);
            }
            Ok(())
        }
        Some(_) => refuse(
            words::INPUT_UNREADABLE,
            "the start names a seed and its command has no `{seed}` to take it",
        ),
        None if places => refuse(
            words::INPUT_UNREADABLE,
            "the command takes a `{seed}` and the start names no seed",
        ),
        None => Ok(()),
    }
}

/// The most names one record may hold, as the Setting `train.record.names_max` says (one below zero, none); not set,
/// free: `None`.
pub(super) fn names_max(cx: &ActContext) -> Option<usize> {
    match cx.settings.get(&keys::RECORD_NAMES_MAX) {
        Some(Value::Int(most)) => Some(usize::try_from(*most).unwrap_or(0)),
        _ => None,
    }
}

/// What the take of a run here heard beside its files: the record its program wrote (`None`: one was named, and did not
/// come home whole and fit; none named is an empty one), and the attempts at its order.
pub(super) struct Heard {
    pub(super) program: Option<Vec<Named>>,
    pub(super) attempts: Vec<Id>,
}

/// The records of a run here, kept at the take that saw its order end: its program's, and the host's own, which are
/// the time every attempt took a machine (`gpu-jobs`' own count), whether each attempt held its card alone (the
/// machine's word, `train.cards`), and the checkpoint the run went on from.
pub(super) fn records_of(
    core: &dyn CoreCalls,
    heard: Heard,
    evidence: Option<&Evidence>,
    judging: Option<&Judging>,
) -> RunRecords {
    let attempts = evidence.map_or(&[][..], |evidence| &evidence.attempts[..]);
    let ends = attempts.iter().filter_map(|attempt| attempt.end.as_ref());
    let occupied_ms = ends.fold(0_u64, |sum, end| sum.saturating_add(end.occupied_ms));
    let host = HostRecord {
        occupied_ms,
        card_alone: cards_alone(core, &heard.attempts),
        went_on_from: judging.and_then(|judging| judging.from.clone()),
    };
    RunRecords {
        program: heard.program.unwrap_or_default(),
        host,
    }
}

/// The machine's word on whether these attempts held their cards alone. A machine that does not fill the port, or
/// does not answer, tells nothing: `None`.
fn cards_alone(core: &dyn CoreCalls, attempts: &[Id]) -> Option<bool> {
    if attempts.is_empty() {
        return None;
    }
    let ask = CardsAsk {
        attempts: attempts.to_vec(),
    };
    let ask = postcard::to_allocvec(&ask).expect("an ask of the cards encodes");
    let call = PortCall::new(ports::CARDS, ports::CARDS_ALONE);
    let seen = core.call_port(&call, &ask, None).answered().ok()?;
    postcard::from_bytes::<CardsSeen>(&seen).ok()?.alone
}

/// The output `name` of the attempt `n` of an order, as `gpu-jobs` tells it came home.
pub(super) fn output_of(seen: &gpu::OrderSeen, n: u16, name: &str) -> Option<FilePin> {
    let outputs = seen.outputs.iter();
    let mut found =
        outputs.filter(|(of, named, output)| *of == n && named == name && output.refused.is_none());
    found.next().map(|(_, name, output)| FilePin {
        name: name.clone(),
        bytes: output.bytes,
        hash: output.hash,
    })
}

/// The whole bytes of a record the attempt `n` of `order` left: `None` when it is larger than a record may be, or its
/// bytes are not the ones `gpu-jobs` told.
pub(super) fn output_whole(
    core: &dyn CoreCalls,
    order: Id,
    n: u16,
    pin: &FilePin,
) -> Result<Option<Vec<u8>>, Refusal> {
    if pin.bytes > pure::RECORD_BYTES_MAX {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    while (bytes.len() as u64) < pin.bytes {
        let from = bytes.len() as u64;
        let ask = gpu::OutputAsk {
            order,
            n,
            name: Some(pin.name.clone()),
            from,
            len: pin.bytes - from,
        };
        let verb = &gpu_names::OUTPUT_READ;
        let seen = match nested(core, verb, &ask) {
            InnerCall::Done(seen) => seen,
            InnerCall::Refused(refusal) => return Err(refusal),
            other => return refuse(words::ORDER_REFUSED, format!("{verb}: {other:?}")),
        };
        let seen: gpu::OutputsSeen = decode(&seen, "gpu.output.read's answer")?;
        if seen.bytes.is_empty() {
            break;
        }
        bytes.extend(seen.bytes);
    }
    Ok(pure::file_matches(pin, &bytes).then_some(bytes))
}

/// A run as a verdict reads it: its records and its evaluation.
struct Judged {
    run: Id,
    records: Option<RunRecords>,
    evaluation: Option<EvaluationRow>,
}

impl Judged {
    fn of(view: &dyn View, run: Id) -> Judged {
        Judged {
            run,
            records: records_beside(view, run),
            evaluation: evaluation_beside(view, run),
        }
    }
}

/// One number of a run's records by its name, as the goal names the record: the pack reads no meaning into a name. The
/// host measures one number alone.
fn value_of(judged: &Judged, number: &GoalNumber) -> Result<f64, String> {
    let (run, name) = (judged.run.to_hex(), &number.name);
    let named = |record: &[Named]| {
        let found = record.iter().find(|named| named.name == *name);
        found.map(|named| named.number)
    };
    let records = judged.records.as_ref();
    let found = match number.of {
        RecordOf::Evaluation => match judged.evaluation.as_ref().map(|row| &row.state) {
            Some(EvaluationState::Evaluated { record }) => named(record),
            _ => return Err(format!("run {run} has no record of an evaluation")),
        },
        RecordOf::Program => records.and_then(|records| named(&records.program)),
        RecordOf::Host if name == OCCUPIED_MS => {
            records.map(|records| records.host.occupied_ms as f64)
        }
        RecordOf::Host => return Err(format!("the host measures `{OCCUPIED_MS}` alone")),
    };
    found.ok_or_else(|| format!("run {run} holds no number `{name}` in that record"))
}

impl TrainBody {
    /// The first run the caller sees at this place, another than `except`, that kept a checkpoint of this hash: an
    /// attempt of it ended naming it as its latest whole one.
    fn keeper_of(
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        hash: &BlobHash,
        except: Option<Id>,
    ) -> Option<Id> {
        let access = RunAccess::new(cx, core);
        let kept = |body: &RunRow| {
            let take = body.receipt.as_ref().map(|receipt| &receipt.take);
            let evidence = take.and_then(|take| take.evidence.as_ref());
            let attempts = evidence.into_iter().flat_map(|evidence| &evidence.attempts);
            let mut ends = attempts.filter_map(|attempt| attempt.end.as_ref());
            ends.any(|end| end.checkpoint == Some(*hash))
        };
        let runs = view.scan(&kinds::TABLE_RUN, &[]).into_iter();
        let runs = runs.filter(|(_, row)| row.kind == kinds::RUN && row.place.is_inside(&cx.place));
        let mut runs = runs.filter_map(|(key, row)| {
            Some((Id::from_stored(&key)?, row.read_in_form::<RunRow>().ok()?))
        });
        let found =
            runs.find(|(run, body)| Some(*run) != except && access.sees(body) && kept(body));
        found.map(|(run, _)| run)
    }

    /// A start that goes on from a checkpoint names one a run the caller sees kept, by its hash: else it is refused,
    /// before anything is pinned and before a card is taken.
    pub(super) fn kept_by_a_run(
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        hash: &BlobHash,
    ) -> Result<(), Refusal> {
        if Self::keeper_of(cx, view, core, hash, None).is_some() {
            return Ok(());
        }
        refuse(
            words::CHECKPOINT_NOT_KEPT,
            "no run here kept a checkpoint of that hash: a run goes on only from one an earlier run kept",
        )
    }

    /// `train.records`: how the run's start named it is judged, its records and its evaluation, in one read.
    pub(super) fn records(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        run: Id,
    ) -> Result<Answer, Refusal> {
        self.run_row(cx, view, core, run)?;
        let seen = RunJudged {
            run,
            judging: judging_beside(view, run),
            records: records_beside(view, run),
            evaluation: evaluation_beside(view, run),
        };
        done(&seen, Batch::new())
    }

    /// `train.judge`: the verdict over the runs of two versions, one run for each seed of the goal, by the number the goal
    /// names its axis and by each it names a floor, as its statistic reads them (`verdict.rs`). It writes nothing.
    pub(super) fn judge(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: JudgeArgs,
    ) -> Result<Answer, Refusal> {
        let JudgeArgs {
            incumbent,
            challenger,
            goal,
        } = args;
        let mut once = BTreeSet::new();
        let seeds = &goal.seeds;
        if !(1..=SEEDS_MAX).contains(&seeds.len())
            || !seeds.iter().all(|seed| once.insert(*seed))
            || goal.floors.len() > FLOORS_MAX
        {
            return refuse(
                words::INPUT_UNREADABLE,
                format!(
                    "a goal names 1 to {SEEDS_MAX} seeds, each once, and at most {FLOORS_MAX} floors"
                ),
            );
        }
        let incumbent = self.by_seed(cx, view, core, &incumbent, seeds)?;
        let challenger = self.by_seed(cx, view, core, &challenger, seeds)?;
        let judged = |number: &GoalNumber| {
            let incumbent = Self::values(cx, view, core, &incumbent, number, goal.add_spans);
            let challenger = Self::values(cx, view, core, &challenger, number, goal.add_spans);
            let (incumbent, challenger, unknown) = match (incumbent, challenger) {
                (Ok(incumbent), Ok(challenger)) => (incumbent, challenger, None),
                (Err(why), _) | (_, Err(why)) => (Vec::new(), Vec::new(), Some(why)),
            };
            verdict::judge_number(number, goal.statistic, incumbent, challenger, unknown)
        };
        let axis = judged(&goal.axis);
        let floors: Vec<_> = goal.floors.iter().map(judged).collect();
        let seen = JudgeSeen {
            verdict: verdict::verdict(&axis, &floors),
            axis,
            floors,
        };
        done(&seen, Batch::new())
    }

    /// The runs of one version, one for each seed of the goal and in its order: each a run the caller sees, started with
    /// one of the goal's seeds.
    fn by_seed(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        runs: &[Id],
        seeds: &[u64],
    ) -> Result<Vec<Judged>, Refusal> {
        let one_each = "each version is judged by one run for each seed of the goal";
        if runs.len() != seeds.len() {
            return refuse(words::INPUT_UNREADABLE, one_each);
        }
        let mut found = Vec::new();
        for run in runs {
            self.run_row(cx, view, core, *run)?;
            let seed = judging_beside(view, *run).and_then(|judging| judging.seed);
            found.push((seed, Judged::of(view, *run)));
        }
        let mut judged = Vec::new();
        for seed in seeds {
            let Some(at) = found.iter().position(|(of, _)| *of == Some(*seed)) else {
                return refuse(words::INPUT_UNREADABLE, one_each);
            };
            judged.push(found.swap_remove(at).1);
        }
        Ok(judged)
    }

    /// One number of a goal over a version's runs, in the goal's order of seeds; `Err`: why it cannot be judged.
    fn values(
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        runs: &[Judged],
        number: &GoalNumber,
        add_spans: bool,
    ) -> Result<Vec<f64>, String> {
        let counted = |judged| Self::counted(cx, view, core, judged, number, add_spans, 0);
        runs.iter().map(counted).collect()
    }

    /// One number of one run, as it counts: a time counts only for a run that held its card alone for its timed span,
    /// and a run that went on from another's checkpoint counts only with the spans of the runs before it added, and only
    /// when the goal says so.
    fn counted(
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        judged: &Judged,
        number: &GoalNumber,
        add_spans: bool,
        depth: usize,
    ) -> Result<f64, String> {
        let value = value_of(judged, number)?;
        if !number.timed && number.of != RecordOf::Host {
            return Ok(value);
        }
        let run = judged.run.to_hex();
        let host = judged.records.as_ref().map(|records| &records.host);
        if host.and_then(|host| host.card_alone) != Some(true) {
            return Err(format!(
                "run {run} did not hold its card alone for its timed span"
            ));
        }
        let Some(from) = host.and_then(|host| host.went_on_from.as_ref()) else {
            return Ok(value);
        };
        if !add_spans {
            return Err(format!(
                "run {run} went on from a checkpoint another run kept: its time is a part of a run's"
            ));
        }
        let keeper = (depth < SPANS_MAX)
            .then(|| Self::keeper_of(cx, view, core, &from.hash, Some(judged.run)))
            .flatten();
        let Some(before) = keeper else {
            return Err(format!(
                "no run the caller sees kept the checkpoint run {run} went on from"
            ));
        };
        let before = Judged::of(view, before);
        let spans = Self::counted(cx, view, core, &before, number, add_spans, depth + 1)?;
        Ok(value + spans)
    }

    /// `train.evaluate`: the run's evaluation, in a unit of its own. Its first call pins the evaluation's workload at
    /// `gpu-jobs`, what the unit is shown and runs: the program's files, the held-out part and the run's result, alone,
    /// and the command the start named. Here, it places the order under a key of the run's; at a ticket, it answers the
    /// workload, the lead and the request the ticket names. Each later call follows the ticket to its order, and reads
    /// the record of an order that is done. Only the run's starter evaluates it.
    pub(super) fn evaluate(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: EvaluateArgs,
    ) -> Result<Answer, Refusal> {
        let EvaluateArgs { run, destination } = args;
        let (row, body) = self.run_row(cx, view, core, run)?;
        Self::for_the_starter(cx, &row, &body)?;
        let Some(mut evaluation) = evaluation_beside(view, run) else {
            return Self::evaluation_first(cx, view, core, (run, &row, &body), destination);
        };
        if evaluation.destination != destination {
            return refuse(
                words::WRONG_STATE,
                "the run's evaluation goes where its first call placed it",
            );
        }
        let unchanged = |state| done(&EvaluationOutcome { run, state }, Batch::new());
        let state = match evaluation.state.clone() {
            EvaluationState::Ticketed {
                workload, request, ..
            } => {
                Self::leads_tickets(cx)?;
                let Destination::Ticket { ticket, .. } = destination else {
                    return refuse(words::WRONG_STATE, "the run's evaluation names no ticket");
                };
                let seen = match Self::evaluation_ticket(core, &row, &body, ticket, request)? {
                    Ok(Some(seen)) => seen,
                    Ok(None) => return unchanged(evaluation.state),
                    Err(wait) => return Ok(wait),
                };
                let resources = recipe::plan_of(&body).map(|pinned| &pinned.plan.resources);
                let as_pinned = seen.row.workload == workload
                    && seen.row.output_to == Some(request)
                    && resources == Some(&seen.row.request)
                    && seen.row.limits.machines == recipe::limits_of(&body).machines;
                if !as_pinned {
                    return refuse(
                        words::ORDER_REFUSED,
                        "the ticket's order is not of the workload, the resources and the placement the evaluation pinned",
                    );
                }
                EvaluationState::Ordered { order: seen.order }
            }
            EvaluationState::Ordered { order } => {
                match Self::evaluation_ended(cx, core, order, &evaluation.pinned)? {
                    Some(state) => state,
                    None => return unchanged(evaluation.state),
                }
            }
            state => return unchanged(state),
        };
        evaluation.state = state.clone();
        let batch = Batch::new().put(Self::evaluation_row(run, &row, &evaluation));
        done(&EvaluationOutcome { run, state }, batch)
    }

    fn evaluation_row(run: Id, row: &Row, evaluation: &EvaluationRow) -> Draft {
        let key = beside_run(run, EVALUATION);
        let draft = Draft::in_form(key, kinds::EVALUATION, row.place, evaluation);
        draft.expect("a run's evaluation encodes")
    }

    /// The first call of a run's evaluation: the run's result is kept, its start named an evaluation, and its set holds
    /// a held-out part. What the unit is shown is pinned now, by hash, and never chosen again.
    fn evaluation_first(
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        (run, row, body): (Id, &Row, &RunRow),
        destination: Destination,
    ) -> Result<Answer, Refusal> {
        match &destination {
            Destination::Here => {}
            Destination::Ticket { .. } => Self::leads_tickets(cx)?,
            Destination::Outside { .. } => {
                return refuse(
                    words::INPUT_UNREADABLE,
                    "a run's evaluation runs on the owner's own machines: here, or at a ticket",
                );
            }
        }
        let Some(asked) = judging_beside(view, run).and_then(|judging| judging.evaluation) else {
            return refuse(words::WRONG_STATE, "the run's start named no evaluation");
        };
        let kept = matches!(
            body.state,
            RunState::KeptUnproved | RunState::Returned | RunState::Taken
        );
        let plan = recipe::plan_of(body).filter(|_| kept && body.checkpoint.is_some());
        let Some(plan) = plan else {
            return refuse(
                words::WRONG_STATE,
                "only a run whose result was kept is evaluated",
            );
        };
        let (part, part_key) = part_file(view, core, body, SetSide::HeldOut, &asked.held_out)?;
        let selected = match recipe::selected(core, body)? {
            Ok(Some(selected)) => selected,
            Ok(None) => return refuse(words::WRONG_STATE, "the run pinned no plan"),
            Err(wait) => return Ok(wait),
        };
        let entry = recipe::entry(&asked.argv, &selected.files)?;
        let results = receipt::files_beside(view, run);
        let pinned = EvaluationPinned {
            program: plan.program.clone(),
            entry,
            argv: asked.argv,
            shown: [part].into_iter().chain(results).collect(),
            record: asked.record,
        };
        let spec = pure::spec_of_evaluation(run, &pinned);
        let workload = recipe::evaluation_workload(run, plan, spec, &pinned);
        let verb = &gpu_names::WORKLOAD_PIN;
        let made_from = vec![run_key(run), part_key];
        let workload: gpu::WorkloadRef = match nested_bound(core, verb, made_from, &workload) {
            InnerCall::Done(bytes) => decode(&bytes, "gpu.workload.pin's answer")?,
            InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
            other => return refuse(words::ORDER_REFUSED, format!("{verb}: {other:?}")),
        };
        let state = match &destination {
            Destination::Ticket { request, .. } => EvaluationState::Ticketed {
                workload: workload.workload,
                lead: body.started_by,
                request: *request,
            },
            _ => match Self::place_evaluation(core, run, body, workload.workload)? {
                Ok(order) => EvaluationState::Ordered { order },
                Err(wait) => return Ok(wait),
            },
        };
        let evaluation = EvaluationRow {
            spec,
            pinned,
            destination,
            state: state.clone(),
        };
        let batch = Batch::new().put(Self::evaluation_row(run, row, &evaluation));
        done(&EvaluationOutcome { run, state }, batch)
    }

    /// Places the evaluation's order here, under the run's id and `/evaluation` as the caller's key: a place again
    /// answers the order that stands.
    fn place_evaluation(
        core: &dyn CoreCalls,
        run: Id,
        body: &RunRow,
        workload: Id,
    ) -> Result<Result<Id, Answer>, Refusal> {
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
        let key = [run.to_stored().as_slice(), b"/", EVALUATION].concat();
        let verb = &gpu_names::ORDER_PLACE;
        match nested_bound(core, verb, vec![run_key(run)], &(place, key)) {
            InnerCall::Done(bytes) => {
                let placed: gpu::OrderOutcome = decode(&bytes, "gpu.order.place's answer")?;
                Ok(Ok(placed.order))
            }
            InnerCall::Held(held) => Ok(Err(Answer::waiting_on(held))),
            other => refuse(words::ORDER_REFUSED, format!("{verb}: {other:?}")),
        }
    }

    /// The order the evaluation's ticket became, as its lead reads it: `None` while none is placed. It has to answer
    /// the request the evaluation named.
    fn evaluation_ticket(
        core: &dyn CoreCalls,
        row: &Row,
        body: &RunRow,
        ticket: Id,
        request: Id,
    ) -> Result<Result<Option<gpu::OrderSeen>, Answer>, Refusal> {
        let for_ticket = &gpu_names::ORDER_FOR_TICKET;
        let placed: gpu::TicketSeen = match nested(core, for_ticket, &ticket) {
            InnerCall::Done(bytes) => decode(&bytes, "gpu.order.for_ticket's answer")?,
            InnerCall::Held(held) => return Ok(Err(Answer::waiting_on(held))),
            InnerCall::Refused(refusal) if refusal.word == gpu_names::INVALID_BINDING => {
                return Ok(Ok(None));
            }
            other => {
                return refuse(
                    words::DISPATCH_NOT_SETTLED,
                    format!("{for_ticket} did not tell of the evaluation's ticket: {other:?}"),
                );
            }
        };
        let Some(order) = placed.order else {
            return Ok(Ok(None));
        };
        if order != gpu::order_id_by_key(&row.place, body.started_by, &request.to_stored()) {
            return refuse(
                words::ORDER_REFUSED,
                "the ticket's order answers another request than the one the evaluation named",
            );
        }
        let bound = &gpu_names::ORDER_BOUND;
        match nested(core, bound, &gpu::OrderRef { order }) {
            InnerCall::Done(bytes) => Ok(Ok(Some(decode(&bytes, "gpu.order.bound's answer")?))),
            InnerCall::Held(held) => Ok(Err(Answer::waiting_on(held))),
            other => refuse(words::DISPATCH_NOT_SETTLED, format!("{bound}: {other:?}")),
        }
    }

    /// The end of the evaluation's order: its record, once the order is done and the record came home whole and fit;
    /// why it failed, when it was given up or cancelled; `None` while it runs.
    fn evaluation_ended(
        cx: &ActContext,
        core: &dyn CoreCalls,
        order: Id,
        pinned: &EvaluationPinned,
    ) -> Result<Option<EvaluationState>, Refusal> {
        let verb = &gpu_names::ORDER_READ;
        let seen: gpu::OrderSeen = match nested(core, verb, &gpu::OrderRef { order }) {
            InnerCall::Done(bytes) => decode(&bytes, "gpu.order.read's answer")?,
            InnerCall::Refused(refusal) => return Err(refusal),
            other => return refuse(words::ORDER_REFUSED, format!("{verb}: {other:?}")),
        };
        let failed = |why: Name| Ok(Some(EvaluationState::Failed { why }));
        let n = match (&seen.state.state, receipt::of_order(&seen).succeeded) {
            (gpu::OrderState::Done, Some(n)) => n,
            (gpu::OrderState::Done, None) => return failed(words::RECORD_UNFIT),
            (gpu::OrderState::GivenUp { why }, _) => return failed(why.clone()),
            (gpu::OrderState::Cancelled, _) => return failed(Name::new("train.cancelled")),
            _ => return Ok(None),
        };
        let record = match output_of(&seen, n, &pinned.record) {
            Some(pin) => output_whole(core, order, n, &pin)?,
            None => None,
        };
        match record.and_then(|bytes| pure::record_of(&bytes, names_max(cx))) {
            Some(record) => Ok(Some(EvaluationState::Evaluated { record })),
            None => failed(words::RECORD_UNFIT),
        }
    }
}
