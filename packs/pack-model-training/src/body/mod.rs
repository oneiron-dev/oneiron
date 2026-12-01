//! The compiled body of the train pack. A body judges no power and writes nothing itself: it answers ids and states
//! with a batch. Every state past `Prepared` is written from an answer that proves it.

mod take;

use crate::declaration::declaration;
use crate::forms::{gpu, ComputeAsk, ComputeState, PartPin, Prepared, PrepareArgs, RunOutcome, RunRef, RunRow, RunSeen, RunState, Runs, RunsOn, Score, StartArgs, StartOutsideArgs};
use crate::pure::{self, CutRow};
use crate::{gpu as gpu_names, keys, kinds, ports, verbs, words, PACK};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{NewRecord, RecordBody, RecordId, Source, TABLE_RECORD, WriteContext, Writer, WriterClass, record_key};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, InnerCall, Pin, PortCall, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeSet;

/// The compiled body. It holds its own declaration.
#[derive(Clone, Debug)]
pub struct TrainBody {
    declaration: Declaration,
    pin: Pin,
}

impl Default for TrainBody {
    fn default() -> Self {
        TrainBody::new()
    }
}

pub(crate) fn refuse<T>(word: Name, why: impl Into<String>) -> Result<T, Refusal> {
    Err(Refusal::new(word, why))
}

fn done<T: Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: postcard::to_allocvec(output).expect("an output encodes"), batch, ..Answer::default() })
}

pub(crate) fn decode<T: DeserializeOwned>(bytes: &[u8], what: &str) -> Result<T, Refusal> {
    postcard::from_bytes(bytes).or_else(|_| refuse(words::INPUT_UNREADABLE, format!("{what} does not decode")))
}

/// A nested call of a verb: its arguments inside the core's frame, at the call's place.
pub(crate) fn nested<T: Serialize>(core: &dyn CoreCalls, verb: &Name, args: &T) -> InnerCall {
    nested_at(core, verb, None, args)
}

/// A nested call of a verb that reads its place from the input: named here, the place this act was judged at.
pub(crate) fn nested_at<T: Serialize>(core: &dyn CoreCalls, verb: &Name, place: Option<core_pack_api::rows::scope::Place>, args: &T) -> InnerCall {
    let args = postcard::to_allocvec(args).expect("a nested call's arguments encode");
    core.call_verb(verb, &core_pack_api::ActInput { place, args, ..core_pack_api::ActInput::default() }.encode())
}

/// The key of a run's row: its id in the pack's table.
pub(crate) fn run_key(run: Id) -> RowKey {
    RowKey::by_id(kinds::TABLE_RUN, run)
}

/// The key of a row that goes with a run (a result's file, the score): the run's stored id, `/`, then the rest.
pub(crate) fn beside_run(run: Id, rest: &[u8]) -> RowKey {
    let mut key = run.to_stored().to_vec();
    key.push(b'/');
    key.extend_from_slice(rest);
    RowKey::new(kinds::TABLE_RUN, key)
}

/// The id of the record of one part of a run's set.
fn part_origin(run: Id, part: &str) -> Vec<u8> {
    [run.to_stored().as_slice(), b"/", part.as_bytes()].concat()
}

fn writer(cx: &ActContext) -> WriteContext {
    WriteContext { writer: Writer { id: cx.actor.id, class: WriterClass::Human }, at: cx.at }
}

impl TrainBody {
    pub fn new() -> TrainBody {
        let declaration = declaration();
        let pin = declaration.pin();
        TrainBody { declaration, pin }
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration.kinds.iter().find(|k| &k.name == name).expect("a kind this pack declares")
    }

    fn args<T: DeserializeOwned>(&self, name: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        let verb = self.declaration.verbs.iter().find(|v| &v.name == name).expect("a verb this pack declares");
        decode(&read_input(verb, &cx.place, input)?.args, "the verb's input")
    }

    /// A run's row as the call's place reaches it; a row outside it is one that is not there.
    pub(crate) fn run_row(&self, cx: &ActContext, view: &dyn View, run: Id) -> Result<(Row, RunRow), Refusal> {
        let row = view.get(&run_key(run)).filter(|row| row.kind == kinds::RUN && row.place.is_inside(&cx.place));
        let Some(row) = row else { return refuse(words::NO_SUCH_RUN, "no run with that id at the call's place") };
        let body = row.read_in_form::<RunRow>().or_else(|_| refuse(words::NO_SUCH_RUN, "the run's row does not read"))?;
        Ok((row, body))
    }

    /// The batch that writes a run's row again at the place it stands, with the state given.
    pub(crate) fn put_run(&self, row: &Row, run: Id, body: &RunRow) -> Batch {
        let draft = Draft::in_form(run_key(run), kinds::RUN, row.place, body).expect("a run row encodes");
        Batch::new().put(draft)
    }

    fn outcome(&self, run: Id, row: &Row, body: RunRow) -> Result<Answer, Refusal> {
        let batch = self.put_run(row, run, &body);
        done(&RunOutcome { run, state: body.state }, batch)
    }

    /// `train.prepare`: cuts both parts through the caller's view and writes the run (ported from old
    /// `training_pack/export.rs`). The run's id is made from the act: the same act prepares one run.
    fn prepare(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: PrepareArgs) -> Result<Answer, Refusal> {
        if args.held_out_permille == 0 || args.held_out_permille >= 1000 {
            return refuse(words::INPUT_UNREADABLE, "the held-out share is between 1 and 999 thousandths");
        }
        let memory = core.memory();
        let others_on: BTreeSet<String> = match cx.settings.get(&keys::SOURCES_OTHERS) {
            Some(core_pack_api::decls::setting::Value::List(list)) => list
                .iter()
                .filter_map(|v| match v {
                    core_pack_api::decls::setting::Value::Text(t) => Some(t.clone()),
                    core_pack_api::decls::setting::Value::Name(n) => Some(n.as_str().to_string()),
                    _ => None,
                })
                .collect(),
            _ => BTreeSet::new(),
        };
        let mut offered = Vec::new();
        let mut keys_offered = Vec::new();
        let mut not_shown = 0u64;
        for key in &args.rows {
            // Only a row this act's view gives is read: what the caller is not shown is not cut.
            let Some(row) = memory.read_row(view, key) else {
                not_shown += 1;
                continue;
            };
            let line = if key.table == TABLE_RECORD { row.read::<RecordBody>().map(|r| r.text.into_bytes()).unwrap_or_default() } else { row.body.clone() };
            let others = (row.stamp.who != cx.actor.id).then(|| row.kind.as_str().to_string());
            offered.push(CutRow { group: postcard::to_allocvec(key).expect("a key encodes"), line, others });
            keys_offered.push(key.clone());
        }
        let mut cut = pure::cut(&offered, args.held_out_permille, &others_on).or_else(|(word, why)| refuse(word, why))?;
        if not_shown > 0 {
            cut.left_out.insert(pure::LEFT_NOT_SHOWN, not_shown);
        }
        let run = Id::of(pure::PURPOSE_RUN, &[&cx.act.to_stored()]);
        // Each part is a record made from the rows kept in it: an erase of one of them takes the part.
        let by_group: std::collections::BTreeMap<&[u8], &RowKey> = offered.iter().zip(&keys_offered).map(|(row, key)| (row.group.as_slice(), key)).collect();
        let sources_of = |side: &pure::Side| -> Vec<RowKey> { side.groups.iter().filter_map(|g| by_group.get(g.as_slice()).map(|k| (*k).clone())).collect() };
        let sides = [sources_of(&cut.training), sources_of(&cut.held_out)];
        let mut batch = Batch::new();
        let mut pins = Vec::new();
        let mut sets = Vec::new();
        for (part, (side, sources)) in [("training", (&cut.training, &sides[0])), ("held_out", (&cut.held_out, &sides[1]))] {
            let new = NewRecord {
                place: cx.place,
                text: format!("train.set {part}"),
                fields: Default::default(),
                source: Source::UserStated,
                level: level::PRIVATE,
                written_from: sources.clone(),
                origin: part_origin(run, part),
            };
            let (RecordId(id), put) = memory.put_record(view, self.kind(&kinds::SET), &writer(cx), new)?;
            let hash = core.stage_blob(&side.bytes)?;
            batch = batch.and(put).use_blob(record_key(RecordId(id)), hash);
            sets.push(id);
            pins.push(PartPin { hash, rows: side.rows, sources: side.groups.len() as u32 });
        }
        let (training, held_out) = (pins[0].clone(), pins[1].clone());
        let body = RunRow {
            seat: args.seat,
            started_by: cx.actor.id,
            made_at: cx.at,
            training: training.clone(),
            held_out: held_out.clone(),
            others_joined: cut.others_joined.clone(),
            runs_on: RunsOn::NotYet,
            base: None,
            recipe: String::new(),
            spec: None,
            state: RunState::Prepared,
            checkpoint: None,
            replaced: None,
            sets,
        };
        let draft = Draft::in_form(run_key(run), kinds::RUN, cx.place, &body).expect("a run row encodes");
        let left_out = cut.left_out.into_iter().collect();
        done(&Prepared { run, training, held_out, exact_overlaps: cut.exact_overlaps, left_out }, batch.put(draft))
    }

    /// The spec handed to the compute: the training part's hash, the base pin and the recipe. Never the held-out part.
    fn spec_of(body: &RunRow, base: &crate::forms::CheckpointPin, recipe: &str) -> Id {
        let base = postcard::to_allocvec(base).expect("a pin encodes");
        Id::of(pure::PURPOSE_SPEC, &[&body.training.hash.0, &base, recipe.as_bytes()])
    }

    /// `train.start`: an order of `gpu-jobs` on the owner's own machines. The workload is pinned with the training
    /// part's hash alone; the order's id comes back from `gpu.order.place` and is the only proof of "ordered".
    fn start(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: StartArgs) -> Result<Answer, Refusal> {
        let (row, mut body) = self.run_row(cx, view, args.run)?;
        if body.state != RunState::Prepared {
            return refuse(words::WRONG_STATE, "only a prepared run starts");
        }
        pure::checkpoint_well_formed(&args.base).or_else(|why| refuse(words::INPUT_UNREADABLE, why))?;
        let spec = Self::spec_of(&body, &args.base, &args.recipe);
        let pin = gpu::WorkloadPin {
            spec: spec.to_stored().to_vec(),
            scope_form: Name::new("train.scope.trainer"),
            args: vec![body.training.hash.to_hex(), args.recipe.clone()],
            request: args.request,
            network: Name::new("none"),
            require: Vec::new(),
            outputs: Vec::new(),
            retry_safe: true,
            resumable: false,
        };
        let workload: gpu::WorkloadRef = match nested(core, &gpu_names::WORKLOAD_PIN, &pin) {
            InnerCall::Done(bytes) => decode(&bytes, "gpu.workload.pin's answer")?,
            InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
            other => return refuse(words::ORDER_REFUSED, format!("gpu.workload.pin: {other:?}")),
        };
        let place = gpu::PlaceArgs {
            workload: workload.workload,
            request: None,
            cutoff_ms: None,
            limits: gpu::Limits::default(),
            wishes: gpu::Wishes::default(),
            class: gpu::OrderClass::Background,
            wait: gpu::Wait::Open,
            retry_on: Vec::new(),
            rent_from: None,
            after: None,
            output_to: Some(args.run),
        };
        let order: gpu::OrderOutcome = match nested(core, &gpu_names::ORDER_PLACE, &place) {
            InnerCall::Done(bytes) => decode(&bytes, "gpu.order.place's answer")?,
            InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
            other => return refuse(words::ORDER_REFUSED, format!("gpu.order.place: {other:?}")),
        };
        body.runs_on = RunsOn::Here;
        body.base = Some(args.base);
        body.recipe = args.recipe;
        body.spec = Some(spec);
        body.state = RunState::Ordered { order: order.order };
        self.outcome(args.run, &row, body)
    }

    /// `train.start.outside`: the training part, the base pin and the recipe go to a service on the owner's key,
    /// through the filler of `train.compute` the caller names. The run's id is the key: a repeat starts no second
    /// run at the service.
    fn start_outside(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: StartOutsideArgs) -> Result<Answer, Refusal> {
        let (row, mut body) = self.run_row(cx, view, args.run)?;
        if body.state != RunState::Prepared {
            return refuse(words::WRONG_STATE, "only a prepared run starts");
        }
        pure::checkpoint_well_formed(&args.base).or_else(|why| refuse(words::INPUT_UNREADABLE, why))?;
        let spec = Self::spec_of(&body, &args.base, &args.recipe);
        let ask = ComputeAsk { key: args.run, spec, training: body.training.clone(), base: args.base.clone(), recipe: args.recipe.clone() };
        let call = PortCall::new(ports::COMPUTE, ports::COMPUTE_TRAIN).filled_by(args.filler.clone());
        let state: ComputeState = match core.call_port(&call, &postcard::to_allocvec(&ask).expect("encodes"), None) {
            core_pack_api::PortAnswer::Answered(bytes) => decode(&bytes, "the service's answer")?,
            core_pack_api::PortAnswer::Refused(refusal) => return Err(refusal),
            core_pack_api::PortAnswer::Held(held) => return Ok(Answer::waiting_on(held)),
            other => return refuse(words::ORDER_REFUSED, format!("train.compute.train: {other:?}")),
        };
        // "Sent out" is written only from an answer that proves the service holds the run.
        match state {
            ComputeState::Running | ComputeState::Ended { .. } => {}
            ComputeState::Failed { word } => return refuse(words::ORDER_REFUSED, format!("the service refused: {word}")),
            ComputeState::NotKnown | ComputeState::CannotTell => return refuse(words::ORDER_REFUSED, "the service could not tell whether it holds the run"),
        }
        body.runs_on = RunsOn::Outside { filler: args.filler };
        body.base = Some(args.base);
        body.recipe = args.recipe;
        body.spec = Some(spec);
        body.state = RunState::SentOut { key: args.run };
        self.outcome(args.run, &row, body)
    }

    /// `train.cancel`: a run not yet returned ends; an order at `gpu-jobs` is cancelled there first.
    fn cancel(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, run: Id) -> Result<Answer, Refusal> {
        let (row, mut body) = self.run_row(cx, view, run)?;
        match body.state {
            RunState::Prepared | RunState::SentOut { .. } => {}
            RunState::Ordered { order } => {
                let args = gpu::CancelArgs { order, why: Name::new("train.cancelled") };
                match nested(core, &gpu_names::ORDER_CANCEL, &args) {
                    InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => {}
                    InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
                    other => return refuse(words::ORDER_REFUSED, format!("gpu.order.cancel: {other:?}")),
                }
            }
            _ => return refuse(words::WRONG_STATE, "only a run not yet returned is cancelled"),
        }
        body.state = RunState::Cancelled;
        self.outcome(run, &row, body)
    }

    /// `train.discard`: the run's row goes, and with it the rows beside it (result, score) and their large bytes;
    /// both parts of its set go too. A bound run is unbound first.
    fn discard(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, run: Id) -> Result<Answer, Refusal> {
        let (_, body) = self.run_row(cx, view, run)?;
        if matches!(body.state, RunState::Binding | RunState::Bound | RunState::Ordered { .. } | RunState::SentOut { .. } | RunState::Testing { .. }) {
            return refuse(words::WRONG_STATE, "a bound or running run is unbound or cancelled first");
        }
        // A record of Memory's goes only by Memory's own verb, as an act of its own; a held delete holds the discard.
        for id in &body.sets {
            let key = record_key(RecordId(*id));
            if core.memory().read_row(view, &key).is_none() {
                continue;
            }
            match nested_at(core, &core_pack_api::decls::grant::powers::DELETE, Some(cx.place), &key) {
                InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => {}
                InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
                InnerCall::Refused(refusal) => return Err(refusal),
            }
        }
        done(&RunOutcome { run, state: RunState::Discarded }, Batch::new().delete(run_key(run)))
    }

    /// `train.read`: one run at the call's place, with its score.
    fn read(&self, cx: &ActContext, view: &dyn View, run: Id) -> Result<Answer, Refusal> {
        let (_, row) = self.run_row(cx, view, run)?;
        let score = view.get(&beside_run(run, b"score")).and_then(|r| r.read_in_form::<Score>().ok());
        done(&RunSeen { run, row, score }, Batch::new())
    }

    /// `train.list`: every run at the call's place.
    fn list(&self, cx: &ActContext, view: &dyn View) -> Result<Answer, Refusal> {
        let runs = view
            .scan(&kinds::TABLE_RUN, &[])
            .into_iter()
            .filter(|(_, row)| row.kind == kinds::RUN && row.place.is_inside(&cx.place))
            .filter_map(|(key, row)| Some(RunOutcome { run: Id::from_stored(&key)?, state: row.read_in_form::<RunRow>().ok()?.state }))
            .collect();
        done(&Runs { runs }, Batch::new())
    }
}

impl CompiledBody for TrainBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let run_ref = |me: &Self| me.args::<RunRef>(name, cx, input).map(|r| r.run);
        if name == &verbs::PREPARE {
            self.prepare(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::START {
            self.start(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::START_OUTSIDE {
            self.start_outside(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::TAKE {
            self.take(cx, view, core, run_ref(self)?)
        } else if name == &verbs::CANCEL {
            self.cancel(cx, view, core, run_ref(self)?)
        } else if name == &verbs::DISCARD {
            self.discard(cx, view, core, run_ref(self)?)
        } else if name == &verbs::READ {
            self.read(cx, view, run_ref(self)?)
        } else if name == &verbs::LIST {
            self.list(cx, view)
        } else if [verbs::TEST, verbs::BIND, verbs::UNBIND].contains(name) {
            // Not built in this run: `train.test` places the scorer's order (its workload's form is not published by
            // `gpu-jobs`), and a bind's nested set needs the core's setting forms in the contract (TRAIN-N1).
            refuse(words::NO_SUCH_ENTRY, format!("{name} is not built yet"))
        } else {
            let _ = PACK;
            refuse(words::NO_SUCH_ENTRY, format!("no entry {name}"))
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        refuse(words::NO_SUCH_ENTRY, "the pack declares no hook")
    }
}
