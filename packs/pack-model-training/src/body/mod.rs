//! The compiled body of the train pack. A body judges no power and writes nothing itself: it answers ids and states
//! with a batch. Every state past `Prepared` is written from an answer that proves it.

mod assess;
mod base;
mod build;
mod gpu_order;
mod inputs;
mod judging;
mod receipt;
mod recipe;
mod returned;
mod seat;
mod sources;
mod take;
mod ticket;
mod transfer;

use crate::declaration::declaration;
use crate::formats;
use crate::forms::{
    Base, BuildSeen, BuildStep, CheckpointPin, ComputeAsk, ComputeKey, ComputeState, Content,
    Destination, FileKind, JudgedPin, Judging, OnDisk, PartPin, PinDispatchArgs, PinInput,
    PinnedPlan, Pinning, PrepareArgs, PrepareChoices, PrepareChosen, Prepared, RunDetails,
    RunOutcome, RunRead, RunRef, RunRow, RunSeen, RunState, Runs, RunsOn, SET_BYTES,
    SET_MEDIA_TYPE, SET_OCCURRENCES, Score, Selected, SetSide, SkillStart, StartArgs, StartInput,
    StartOutsideArgs, TRAINER_SCOPE, TrainerSpec, gpu,
};
use crate::pure::{self, Side};
use crate::set_layout::{self, Laid, Layout, Places, Split};
use crate::{gpu as gpu_names, keys, kinds, ports, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{
    MemoryCalls, NewRecord, RecordId, Source, WriteContext, Writer, WriterClass, record_key,
};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, Draft, KindDecl, Row, RowKey, View};
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, InnerCall,
    Pin, PortCall, read_input,
};
use gpu_order::Behind;
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::cell::{OnceCell, RefCell};

/// The compiled body. It holds its own declaration.
#[derive(Clone, Debug)]
pub struct TrainBody {
    declaration: Declaration,
    pin: Pin,
}

/// What a first start here pins, how its run is judged, and the workload it asks `gpu-jobs` to pin.
type Chosen = (Pinning, Option<Judging>, gpu::WorkloadPin);

/// What a start by a skill's version names beside its plan: what it names on the machine's own disk, its build steps,
/// and how its run is judged.
type Beside = (Option<OnDisk>, Vec<BuildStep>, Option<Judging>);

impl Default for TrainBody {
    fn default() -> Self {
        TrainBody::new()
    }
}

pub(crate) fn refuse<T>(word: Name, why: impl Into<String>) -> Result<T, Refusal> {
    Err(Refusal::new(word, why))
}

/// Time a single paired read or readiness check on the Gate's steady clock.
/// With no limit there is no need for a clock at all.
fn in_time<T>(
    cx: &ActContext,
    core: &dyn CoreCalls,
    key: Name,
    word: Name,
    read: impl FnOnce() -> T,
) -> Result<T, Refusal> {
    let Some(Value::Int(seconds)) = cx.settings.get(&key) else {
        return Ok(read());
    };
    let late = || Refusal::new(word.clone(), format!("{key} exceeded"));
    if *seconds <= 0 {
        return Err(late());
    }
    let spent = || core.act_spent_micros().map_err(|_| late());
    let start = spent()?;
    let result = read();
    if spent()?.saturating_sub(start) > (*seconds as u64).saturating_mul(1_000_000) {
        return Err(late());
    }
    Ok(result)
}

fn done<T: Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer {
        output: postcard::to_allocvec(output).expect("an output encodes"),
        batch,
        ..Answer::default()
    })
}

/// The most bytes one staging call holds: the core's default bound on one staging of large bytes (64 MiB). A
/// larger file is staged in parts of at most this many bytes, one call each, and the commit binds every part to
/// the row that uses it, as it lies (the owner's ruling S71: an act's staged sum has no bound of the pack's).
pub(crate) const PART_BYTES: usize = 64 << 20;

/// Stages `bytes` in parts of at most [`PART_BYTES`], one staging call each: the parts' hashes, in order (an empty
/// file is one empty part). A disk that cannot take a part is the core's `store.staging_not_written`, passed on.
pub(crate) fn stage_in_parts(
    core: &dyn CoreCalls,
    bytes: &[u8],
) -> Result<Vec<core_pack_api::rows::store::BlobHash>, Refusal> {
    if bytes.is_empty() {
        return Ok(vec![core.stage_blob(bytes)?]);
    }
    bytes
        .chunks(PART_BYTES)
        .map(|part| core.stage_blob(part))
        .collect()
}

pub(crate) fn decode<T: DeserializeOwned>(bytes: &[u8], what: &str) -> Result<T, Refusal> {
    postcard::from_bytes(bytes)
        .or_else(|_| refuse(words::INPUT_UNREADABLE, format!("{what} does not decode")))
}

/// A nested call of a verb: its arguments inside the core's frame, at the call's place.
pub(crate) fn nested<T: Serialize>(core: &dyn CoreCalls, verb: &Name, args: &T) -> InnerCall {
    framed(core, verb, None, Vec::new(), args)
}

/// A nested call of a verb that reads its place from the input: named here, the place this act was judged at.
pub(crate) fn nested_at<T: Serialize>(
    core: &dyn CoreCalls,
    verb: &Name,
    place: Option<core_pack_api::rows::scope::Place>,
    args: &T,
) -> InnerCall {
    framed(core, verb, place, Vec::new(), args)
}

/// A nested call that may be held, naming in `ActInput::binds` the rows its request is made from: the ask shows
/// them, and the yes runs the call only while each still stands as this body's view gave it at the ask.
pub(crate) fn nested_bound<T: Serialize>(
    core: &dyn CoreCalls,
    verb: &Name,
    binds: Vec<RowKey>,
    args: &T,
) -> InnerCall {
    framed(core, verb, None, binds, args)
}

fn framed<T: Serialize>(
    core: &dyn CoreCalls,
    verb: &Name,
    place: Option<core_pack_api::rows::scope::Place>,
    binds: Vec<RowKey>,
    args: &T,
) -> InnerCall {
    let args = postcard::to_allocvec(args).expect("a nested call's arguments encode");
    core.call_verb(
        verb,
        &core_pack_api::ActInput {
            place,
            args,
            binds,
            ..core_pack_api::ActInput::default()
        }
        .encode(),
    )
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

/// Where a run keeps what its start pinned on the machine's own disk, beside its own row.
const ON_DISK: &[u8] = b"on_disk";

/// What the run's start pinned on the machine's own disk; `None` when its plan names nothing there.
pub(crate) fn on_disk_beside(view: &dyn View, run: Id) -> Option<OnDisk> {
    let row = view.get(&beside_run(run, ON_DISK))?;
    row.read_in_form().ok()
}

/// The score a test gave the run's result.
fn score_beside(view: &dyn View, run: Id) -> Option<Score> {
    let row = view.get(&beside_run(run, b"score"))?;
    row.read_in_form().ok()
}

/// The id of the record of one part of a run's set.
fn part_origin(run: Id, part: &str) -> Vec<u8> {
    [run.to_stored().as_slice(), b"/", part.as_bytes()].concat()
}

/// What the parts of one new run share.
struct NewPart<'a> {
    run: Id,
    by: Writer,
    content: Content,
    gathered: &'a sources::Gathered,
}

/// How a run names one part; the pin of no bytes and no rows for the held-out part a cut does not have.
fn pin_of(side: &Side) -> PartPin {
    PartPin {
        hash: BlobHash::of(&side.bytes),
        rows: side.rows,
        sources: side.groups.len() as u32,
    }
}

/// One lazy decision for the enclosing verb, shared by visibility and any
/// privileged move. A starter following the ordinary path uses no opening.
struct RunAccess<'a> {
    cx: &'a ActContext,
    core: &'a dyn CoreCalls,
    open: OnceCell<bool>,
}

impl<'a> RunAccess<'a> {
    fn new(cx: &'a ActContext, core: &'a dyn CoreCalls) -> Self {
        Self {
            cx,
            core,
            open: OnceCell::new(),
        }
    }

    fn opened(&self) -> bool {
        *self
            .open
            .get_or_init(|| self.core.grant_basis().is_granted())
    }

    fn sees(&self, body: &RunRow) -> bool {
        body.started_by == self.cx.actor.id || self.opened()
    }

    fn row(&self, view: &dyn View, run: Id) -> Result<(Row, RunRow), Refusal> {
        let (row, body) = TrainBody::run_at(self.cx, view, run)?;
        if !self.sees(&body) {
            return Err(TrainBody::no_run());
        }
        Ok((row, body))
    }
}

/// How a private inner continuation (`train.pin_dispatch`, `train.pin_test`, `train.pin_seat` or
/// `train.mark_discarding`) was authorized by its same-pack outer verb.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ContinuationAuth {
    /// Synchronous same-stack nested call from the outer verb, which just verified `RunAccess`.
    Synchronous,
    /// Resumed held inner act verified durably against the Gate's persisted `gate.waiting` row;
    /// the inner verb must freshly re-evaluate `RunAccess` on the live Vault state.
    ResumedHeld,
}

/// One checked start, test, bind or discard authorizes just its own synchronous inner commit via `PENDING`.
/// When Check-in holds the inner act, nothing is cached in process RAM: on resume, the Gate
/// verifies the durable `gate.waiting` row against this exact act, actor, `for_whom`, place,
/// verb, and arguments, and the inner verb re-evaluates live `RunAccess`.
#[derive(PartialEq)]
struct Continuation {
    actor: Holder,
    for_whom: Holder,
    place: Place,
    verb: Name,
    args: Vec<u8>,
}

thread_local! {
    static PENDING: RefCell<Option<Continuation>> = const { RefCell::new(None) };
}

struct Restore(Option<Continuation>);

impl Drop for Restore {
    fn drop(&mut self) {
        PENDING.set(self.0.take());
    }
}

impl Continuation {
    fn new(cx: &ActContext, verb: Name, args: &impl Serialize) -> Self {
        Self {
            actor: cx.actor,
            for_whom: cx.for_whom,
            place: cx.place,
            verb,
            args: postcard::to_allocvec(args).expect("a continuation's arguments encode"),
        }
    }

    fn commit(
        self,
        core: &dyn CoreCalls,
        expected: &RunOutcome,
    ) -> Result<Option<Answer>, Refusal> {
        let verb = self.verb.clone();
        let input = core_pack_api::ActInput {
            args: self.args.clone(),
            ..Default::default()
        }
        .encode();
        let _restore = Restore(PENDING.replace(Some(self)));
        match core.call_verb(&verb, &input) {
            InnerCall::Done(bytes) => {
                let committed: RunOutcome = decode(&bytes, "the training continuation's answer")?;
                if &committed != expected {
                    return Err(TrainBody::no_run());
                }
                Ok(None)
            }
            InnerCall::DoneNotAtHand(_) => Ok(None),
            InnerCall::Held(held) => Ok(Some(Answer::waiting_on(held))),
            InnerCall::Refused(refusal) => Err(refusal),
        }
    }

    /// A nested call with no matching parent must not reveal whether its run exists.
    fn consume(
        self,
        cx: &ActContext,
        core: &dyn CoreCalls,
        allowed_outer: &[Name],
    ) -> Result<ContinuationAuth, Refusal> {
        if core.calling_pack() != Some(crate::PACK) {
            return Err(TrainBody::no_run());
        }
        if PENDING
            .with_borrow_mut(|slot| slot.take_if(|expected| *expected == self))
            .is_some()
        {
            return Ok(ContinuationAuth::Synchronous);
        }
        let Some(outer_verb) = core.take_waiting_outer_verb(cx, &self.verb, &self.args) else {
            return Err(TrainBody::no_run());
        };
        if !allowed_outer.contains(&outer_verb) {
            return Err(TrainBody::no_run());
        }
        Ok(ContinuationAuth::ResumedHeld)
    }
}

/// The proved writer of this act as Memory reads it, person or agent; the actor, from a Memory made for no act (a
/// test's stand-in).
fn writer(cx: &ActContext, memory: &dyn MemoryCalls) -> Writer {
    memory.writer().unwrap_or(Writer {
        id: cx.actor.id,
        class: WriterClass::Human,
    })
}

/// The label a part's record carries: Memory takes a person's own statement from a person alone, an agent's
/// derivation from an agent alone, and from any other writer what a tool made.
fn label(by: &Writer) -> Source {
    match by.class {
        WriterClass::Human => Source::UserStated,
        WriterClass::Agent => Source::Generated,
        _ => Source::ToolOutput,
    }
}

impl TrainBody {
    pub fn new() -> TrainBody {
        let declaration = declaration();
        let pin = declaration.pin();
        TrainBody { declaration, pin }
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration
            .kinds
            .iter()
            .find(|k| &k.name == name)
            .expect("a kind this pack declares")
    }

    /// The bytes of a verb's arguments, out of the core's frame.
    fn args_bytes(&self, name: &Name, cx: &ActContext, input: &[u8]) -> Result<Vec<u8>, Refusal> {
        let verb = self
            .declaration
            .verbs
            .iter()
            .find(|v| &v.name == name)
            .expect("a verb this pack declares");
        Ok(read_input(verb, &cx.place, input)?.args)
    }

    fn args<T: DeserializeOwned>(
        &self,
        name: &Name,
        cx: &ActContext,
        input: &[u8],
    ) -> Result<T, Refusal> {
        decode(&self.args_bytes(name, cx, input)?, "the verb's input")
    }

    /// The arguments of `train.prepare`, and the caller's choices when their bytes follow. Arguments with none read
    /// as they always did; anything more, or anything else, is refused.
    fn prepare_args(&self, cx: &ActContext, input: &[u8]) -> Result<PrepareChosen, Refusal> {
        let bytes = self.args_bytes(&verbs::PREPARE, cx, input)?;
        let unreadable = || {
            Refusal::new(
                words::INPUT_UNREADABLE,
                "the arguments, or the choices that follow them, do not decode",
            )
        };
        let (args, rest) =
            postcard::take_from_bytes::<PrepareArgs>(&bytes).map_err(|_| unreadable())?;
        if rest.is_empty() {
            let choices = PrepareChoices::default();
            return Ok(PrepareChosen { args, choices });
        }
        match postcard::take_from_bytes(rest) {
            Ok((choices, [])) => Ok(PrepareChosen { args, choices }),
            _ => Err(unreadable()),
        }
    }

    /// A continuation still has to find the run in its own view at the checked place.
    fn run_at(cx: &ActContext, view: &dyn View, run: Id) -> Result<(Row, RunRow), Refusal> {
        let row = view
            .get(&run_key(run))
            .filter(|row| row.kind == kinds::RUN && row.place.is_inside(&cx.place));
        let body = row
            .as_ref()
            .and_then(|row| row.read_in_form::<RunRow>().ok());
        let (Some(row), Some(body)) = (row, body) else {
            return Err(Self::no_run());
        };
        Ok((row, body))
    }

    fn no_run() -> Refusal {
        Refusal::new(
            words::NO_SUCH_RUN,
            "no run with that id at the call's place",
        )
    }

    pub(crate) fn run_row(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        run: Id,
    ) -> Result<(Row, RunRow), Refusal> {
        RunAccess::new(cx, core).row(view, run)
    }

    /// Every part of the run's set as it stands NOW, record and large bytes: an erased or discarded part stops a
    /// start (old `connector.rs` line 247 read the pinned corpus before the dispatch); the stored hash admits nothing.
    /// A run cut for training alone has its training part alone: its held-out pin names no row.
    fn parts_stand(
        &self,
        view: &dyn View,
        core: &dyn CoreCalls,
        body: &RunRow,
    ) -> Result<(), Refusal> {
        let gone = || {
            refuse(
                words::PART_GONE,
                "a part of the run's set was erased or discarded, or is sealed from this act (a member's own part waits for OWN-SEALED): prepare the run again",
            )
        };
        let mut pins = vec![&body.training];
        if body.held_out.rows > 0 {
            pins.push(&body.held_out);
        }
        if body.sets.len() != pins.len() {
            return gone();
        }
        for (id, pin) in body.sets.iter().zip(pins) {
            let key = record_key(RecordId(*id));
            if core.memory().read_row(view, &key).is_none()
                || core
                    .read_blob(view, &key, &pin.hash, ByteRange { from: 0, len: 1 })
                    .is_err()
            {
                return gone();
            }
        }
        Ok(())
    }

    /// The batch that writes a run's row again at the place it stands, with the state given. Its receipt goes with
    /// it: what a launch or a take added to `body` (`receipt::add_launch`, `receipt::add_take`), and what the row
    /// itself proves of them.
    pub(crate) fn put_run(&self, row: &Row, run: Id, body: &RunRow) -> Batch {
        let body = receipt::completed(row, body);
        let draft =
            Draft::in_form(run_key(run), kinds::RUN, row.place, &body).expect("a run row encodes");
        Batch::new().put(draft)
    }

    fn outcome(&self, run: Id, row: &Row, body: RunRow) -> Result<Answer, Refusal> {
        let batch = self.put_run(row, run, &body);
        done(
            &RunOutcome {
                run,
                state: body.state,
            },
            batch,
        )
    }

    /// `train.prepare`: cuts the parts through the caller's view and writes the run (ported from old
    /// `training_pack/export.rs`). The run's id is made from the act: the same act prepares one run.
    fn prepare(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        PrepareChosen { args, choices }: PrepareChosen,
    ) -> Result<Answer, Refusal> {
        let (crate::forms::Seat::Role { role: seat }
        | crate::forms::Seat::Question { question: seat }) = &args.seat;
        if !pure::name_shaped(seat) {
            return refuse(
                words::INPUT_UNREADABLE,
                "a seat names its role or question by a name (a-z, 0-9, `_`, `-` and `.`), never in words",
            );
        }
        if args.rows.len() > pure::CUT_ROWS_MAX {
            return refuse(
                words::TOO_LARGE,
                format!("a cut takes at most {} rows", pure::CUT_ROWS_MAX),
            );
        }
        let refused = |(word, why): (Name, String)| Refusal::new(word, why);
        let layout =
            Layout::asked(&choices, args.held_out_permille, args.rows.len()).map_err(refused)?;
        let memory = core.memory();
        let by = writer(cx, memory);
        let gathered = sources::gather(memory, view, by.id, &args.rows, choices.content)?;
        let layout = layout.over(&gathered.entered);
        let Laid {
            mut cut,
            training,
            held_out,
        } = set_layout::lay(&gathered.rows, &layout).map_err(refused)?;
        for (word, n) in &gathered.left_out {
            *cut.left_out.entry(word.clone()).or_default() += n;
        }
        let part = NewPart {
            run: Id::of(pure::PURPOSE_RUN, &[&cx.act.to_stored()]),
            by,
            content: choices.content,
            gathered: &gathered,
        };
        let laid = (&cut.training, &training);
        let (set, mut batch) = self.put_part(cx, view, core, &part, SetSide::Training, laid)?;
        let mut sets = vec![set];
        if layout.split != Split::TrainingOnly {
            let laid = (&cut.held_out, &held_out);
            let (set, put) = self.put_part(cx, view, core, &part, SetSide::HeldOut, laid)?;
            sets.push(set);
            batch = batch.and(put);
        }
        let run = part.run;
        let prepared = Prepared {
            run,
            training: pin_of(&cut.training),
            held_out: pin_of(&cut.held_out),
            exact_overlaps: cut.exact_overlaps,
            left_out: cut.left_out.into_iter().collect(),
        };
        let body = RunRow {
            seat: args.seat,
            started_by: cx.actor.id,
            made_at: cx.at,
            training: prepared.training.clone(),
            held_out: prepared.held_out.clone(),
            others_joined: cut.others_joined,
            runs_on: RunsOn::NotYet,
            base: None,
            recipe: String::new(),
            spec: None,
            state: RunState::Prepared,
            checkpoint: None,
            replaced: None,
            sets,
            probes: None,
            writes: Vec::new(),
            receipt: Some(receipt::of_cut(cx, args.held_out_permille, &prepared)),
        };
        let draft =
            Draft::in_form(run_key(run), kinds::RUN, cx.place, &body).expect("a run row encodes");
        done(&prepared, batch.put(draft))
    }

    /// Puts one part of a run's set: a record made from the rows of its side (an erase of one of them takes it), its
    /// lines, and the pins of where each line came from.
    fn put_part(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        new: &NewPart<'_>,
        which: SetSide,
        (side, places): (&Side, &Places),
    ) -> Result<(Id, Batch), Refusal> {
        let part = match which {
            SetSide::Training => "training",
            SetSide::HeldOut => "held_out",
        };
        let entered = &new.gathered.entered;
        let pins = set_layout::pins(which, places, &new.gathered.rows, entered);
        let pins = postcard::to_allocvec(&pins).expect("the pins of a part encode");
        let lines = core.stage_blob(&side.bytes)?;
        let pins = stage_in_parts(core, &pins)?;
        let named: Vec<String> = pins.iter().map(|hash| hash.to_hex()).collect();
        let media_type = set_layout::media_type(new.content);
        let record = NewRecord {
            place: cx.place,
            text: format!("train.set {part}"),
            fields: [
                (SET_BYTES.to_string(), side.bytes.len().to_string()),
                (SET_MEDIA_TYPE.to_string(), media_type.to_string()),
                (SET_OCCURRENCES.to_string(), named.join(" ")),
            ]
            .into(),
            source: label(&new.by),
            // Sealed: written by this caller's own act, a part is given to them and to the Owner alone (the
            // core's page 11, item 7); another member at the same place reads none of it.
            level: level::SEALED,
            written_from: set_layout::made_from(places, entered),
            origin: part_origin(new.run, part),
            occurred: None,
        };
        let by = WriteContext {
            writer: new.by,
            at: cx.at,
        };
        let (RecordId(id), put) =
            core.memory()
                .put_record(view, self.kind(&kinds::SET), &by, record)?;
        let batch = pins.into_iter().fold(
            put.use_blob(record_key(RecordId(id)), lines),
            |batch, pins| batch.use_blob(record_key(RecordId(id)), pins),
        );
        Ok((id, batch))
    }

    /// The spec handed to the compute: the training part's hash, the base pin, the recipe and the pack's probes (their
    /// inputs, the harness, its settings: a service's end echoes the spec, so it answers for those). Never the
    /// held-out part. The base is named by its digest (its files sorted by name): their order changes nothing.
    pub(crate) fn spec_of(
        body: &RunRow,
        base: &crate::forms::CheckpointPin,
        recipe: &str,
        probes: Option<&crate::forms::ProbePlan>,
    ) -> Id {
        let probes = probes
            .map(|p| postcard::to_allocvec(p).expect("a probe plan encodes"))
            .unwrap_or_default();
        Id::of(
            pure::PURPOSE_SPEC,
            &[
                &body.training.hash.0,
                &pure::checkpoint_digest(base).to_stored(),
                recipe.as_bytes(),
                &probes,
            ],
        )
    }

    /// `train.pin_dispatch`: commits a start's binding (where the run runs, the base, the recipe, the spec, the key,
    /// and the plan of a start by a skill's version, with its build steps) as `Dispatching`, or as `Ticketed` when a
    /// ticket places the order, in an act of its own, before the start asks a filler or `gpu-jobs` (the filler's act and
    /// an order commit before the start's own batch: a stop between them must find the binding). Reached from a body.
    fn pin_dispatch(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: PinInput,
    ) -> Result<Answer, Refusal> {
        if !core.called_by_a_body() {
            return refuse(
                words::NO_SUCH_ENTRY,
                "train.pin_dispatch is reached from train.start and train.start.outside alone",
            );
        }
        let auth = Continuation::new(cx, verbs::PIN_DISPATCH, &args).consume(
            cx,
            core,
            &[verbs::START, verbs::START_OUTSIDE],
        )?;
        let (args, judging) = args.split();
        let (row, body) = match auth {
            ContinuationAuth::Synchronous => Self::run_at(cx, view, args.pin.run)?,
            ContinuationAuth::ResumedHeld => RunAccess::new(cx, core).row(view, args.pin.run)?,
        };
        if body.state != RunState::Prepared {
            return refuse(
                words::WRONG_STATE,
                "only a prepared run is pinned for a dispatch",
            );
        }
        let run = args.pin.run;
        // What the plan names on the machine's disk stands beside the run, pinned with it in the same act, and so do
        // the build steps beside the plan.
        let planned = args.pin.plan.is_some();
        let on_disk = args.pin.on_disk.clone().filter(|_| planned);
        let steps = args.build.clone();
        let build = (planned && !steps.is_empty()).then(|| BuildSeen {
            steps,
            ran: Vec::new(),
        });
        // So does how the run is judged, which only a start by a skill's version names.
        let judged = judging.clone().filter(|_| planned);
        let mut answer = self.outcome(run, &row, Self::pinned(cx, body, args, judging.as_ref()))?;
        if let Some(build) = build {
            answer.batch = answer.batch.put(build::row(run, row.place, &build));
        }
        if let Some(judging) = judged {
            let beside = Draft::in_form(
                beside_run(run, judging::JUDGING),
                kinds::JUDGING,
                row.place,
                &judging,
            );
            answer.batch = answer
                .batch
                .put(beside.expect("how a run is judged encodes"));
        }
        if let Some(on_disk) = on_disk {
            let beside = Draft::in_form(
                beside_run(run, ON_DISK),
                kinds::ON_DISK,
                row.place,
                &on_disk,
            );
            answer.batch = answer
                .batch
                .put(beside.expect("what a plan names on the disk encodes"));
        }
        Ok(answer)
    }

    /// The row as a pin leaves it: what the start chose, the spec made of it, and the state its dispatch is settled
    /// from.
    fn pinned(
        cx: &ActContext,
        body: RunRow,
        Pinning { pin: args, build }: Pinning,
        judging: Option<&Judging>,
    ) -> RunRow {
        let spec = match &args.plan {
            Some(plan) => {
                let on_disk = args.on_disk.as_ref();
                pure::spec_of_judged(&body.training.hash, plan, on_disk, &build, judging)
            }
            None => Self::spec_of(&body, &args.base, &args.recipe, args.probes.as_ref()),
        };
        let state = ticket::state_pinned(&args, body.started_by);
        let from_scratch = |pinned: &PinnedPlan| pinned.plan.base == Base::Scratch;
        let from_scratch = args.plan.as_ref().is_some_and(from_scratch);
        let mut body = RunRow {
            spec: Some(spec),
            runs_on: args.runs_on,
            base: (!from_scratch).then_some(args.base),
            recipe: args.recipe,
            probes: args.probes,
            writes: args.writes,
            state,
            ..body
        };
        receipt::add_pinned(cx, &mut body, args.plan);
        body
    }

    /// What a first start checks: both parts stand now, and the base is a pinned, immutable checkpoint.
    fn startable(
        &self,
        view: &dyn View,
        core: &dyn CoreCalls,
        body: &RunRow,
        base: &crate::forms::CheckpointPin,
        recipe: &str,
    ) -> Result<(), Refusal> {
        self.parts_stand(view, core, body)?;
        if !pure::name_shaped(recipe) {
            return refuse(
                words::INPUT_UNREADABLE,
                "a recipe is named by a name (a-z, 0-9, `_`, `-` and `.`), never in words",
            );
        }
        pure::checkpoint_well_formed(base)
            .and_then(|()| pure::source_immutable(&base.model))
            .or_else(|why| refuse(words::INPUT_UNREADABLE, why))?;
        Self::base_kept(view, core, base)
    }

    /// The first start of a prepared run: its parts stand, its base is pinned, and its binding is committed by the
    /// pack's own nested act before anything is dispatched. `Ok(Err(answer))`: the pin waits on a held act.
    /// A start that names how its run is judged commits that with its binding, in the same act.
    fn pin_first(
        cx: &ActContext,
        core: &dyn CoreCalls,
        body: &mut RunRow,
        args: Pinning,
        judging: Option<Judging>,
    ) -> Result<Result<(), Answer>, Refusal> {
        let pin = RunOutcome {
            run: args.pin.run,
            state: ticket::state_pinned(&args.pin, body.started_by),
        };
        let input = match &judging {
            None => PinInput::Plain(args.clone()),
            Some(judging) => {
                PinInput::Judged(Box::new(JudgedPin::of(args.clone(), judging.clone())))
            }
        };
        if let Some(wait) = Continuation::new(cx, verbs::PIN_DISPATCH, &input).commit(core, &pin)? {
            return Ok(Err(wait));
        }
        *body = Self::pinned(cx, body.clone(), args, judging.as_ref());
        Ok(Ok(()))
    }

    /// The trainer's workload for a run (gpu-jobs' names page, "An order of the scope `train.scope.trainer`"): every
    /// output to keep is named (the files the recipe writes, by name: an output the pin does not name is dropped); the
    /// base pin and the training part's reference travel in the spec; the held-out part is named nowhere.
    pub(crate) fn workload_of(
        body: &RunRow,
        spec: Id,
        base: &crate::forms::CheckpointPin,
        recipe: &str,
        request: gpu::Request,
        writes: &[(crate::forms::FileKind, String)],
    ) -> gpu::WorkloadPin {
        let named = Self::trainer_spec(body, spec, base, recipe);
        let args = vec![body.training.hash.to_hex(), recipe.to_string()];
        Self::trainer_workload(&named, args, request, writes)
    }

    /// What the trainer's scope is handed of a run: its spec, the training part by its hash and its record, the base
    /// and the recipe.
    fn trainer_spec(body: &RunRow, spec: Id, base: &CheckpointPin, recipe: &str) -> TrainerSpec {
        let record = body.sets.first().copied().unwrap_or(spec);
        TrainerSpec {
            spec,
            training: (body.training.hash, record),
            base: base.clone(),
            recipe: recipe.to_string(),
            plan: None,
            on_disk: None,
        }
    }

    fn trainer_workload(
        named: &TrainerSpec,
        args: Vec<String>,
        request: gpu::Request,
        writes: &[(FileKind, String)],
    ) -> gpu::WorkloadPin {
        gpu::WorkloadPin {
            spec: postcard::to_allocvec(named).expect("a trainer's spec encodes"),
            scope_form: TRAINER_SCOPE,
            args,
            request,
            network: Name::new("none"),
            require: Vec::new(),
            outputs: writes.iter().map(|(_, name)| name.clone()).collect(),
            retry_safe: true,
            resumable: false,
        }
    }

    /// `train.start`: an order of `gpu-jobs` on the owner's own machines. The binding is committed first; the order
    /// is placed under the run's own key, and its id comes back from `gpu.order.place` as the only proof of
    /// "ordered". A run left dispatching by a stop is placed again under the same key: the standing order answers.
    /// A run whose order a ticket places is answered with the workload, the lead and the request the ticket names, and
    /// a later start follows the ticket to its order.
    fn start(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: StartInput<StartArgs>,
    ) -> Result<Answer, Refusal> {
        let run = args.run();
        let (row, mut body) = match self.run_row(cx, view, core, run) {
            Ok(found) => found,
            // A held place whose run was given up or cancelled and then DISCARDED before the yes: the yes resumes
            // this start with no row left, and the order it placed under the run's key is cancelled by that key
            // before the refusal (gpu-jobs makes a keyed order's id from the place, the caller and the key: only an
            // order this caller placed here under this run's id is touched).
            Err(refusal) if view.get(&run_key(run)).is_none() => {
                return Self::ended_start(core, run, words::NO_SUCH_RUN, &refusal.why);
            }
            Err(refusal) => return Err(refusal),
        };
        Self::for_the_starter(cx, &row, &body)?;
        match body.state {
            RunState::Prepared => {
                if let Some(answer) = self.pin_here(cx, view, core, &mut body, args)? {
                    return Ok(answer);
                }
            }
            RunState::Ticketed { .. } => {
                return self.start_ticketed(cx, view, core, run, &row, body);
            }
            RunState::Dispatching { .. } if body.runs_on == RunsOn::Here => {}
            // A place held across a give-up or a cancel names the run's row, which the end changed: its yes asks
            // again or ends (Landing 70). Should a later yes place it all the same, it resumes this start, and the
            // order under the run's key is cancelled by that key before the refusal: no order stands behind a run
            // that has ended.
            RunState::GivenUp { .. } | RunState::Cancelled | RunState::Discarding
                if body.runs_on == RunsOn::Here =>
            {
                let why = if body.state == RunState::Cancelled {
                    Name::new("train.cancelled")
                } else {
                    words::GIVEN_UP
                };
                return Self::ended_start(
                    core,
                    run,
                    why,
                    "only a prepared run starts: this run has ended",
                );
            }
            // A run ordered by an order that is not the one under its key (a row an earlier Owner's give-up wrote
            // from gpu-jobs' list): an order a held place's yes left under the key runs behind a run that never
            // takes it, so it is cancelled by the key before the refusal.
            RunState::Ordered { order }
                if body.runs_on == RunsOn::Here && order != Self::keyed_order(&row, &body, run) =>
            {
                return Self::ended_start(
                    core,
                    run,
                    words::WRONG_STATE,
                    "only a prepared run starts: this run is ordered by an order not under its key",
                );
            }
            _ => {
                return refuse(
                    words::WRONG_STATE,
                    "only a prepared run starts, and a run dispatching here is settled",
                );
            }
        }
        let order = match Self::order_of_run(core, run, &body)? {
            Ok(order) => order,
            Err(wait) => return Ok(wait),
        };
        body.state = RunState::Ordered { order: order.order };
        let ordered = RunDetails {
            order: Some(order.order),
            ..RunDetails::default()
        };
        receipt::add_launch(&mut body, ordered);
        self.outcome(run, &row, body)
    }

    /// A first start here: its workload is pinned at `gpu-jobs`, then its binding. `Some`: the answer of a start that
    /// ends there, because it waits on a held act, or because a ticket places the order.
    fn pin_here(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        body: &mut RunRow,
        args: StartInput<StartArgs>,
    ) -> Result<Option<Answer>, Refusal> {
        let (mut pin, judging, workload) = match self.start_here(cx, view, core, body, args)? {
            Ok(chosen) => chosen,
            Err(wait) => return Ok(Some(wait)),
        };
        let run = pin.pin.run;
        let made_from = Self::workload_made_from(run, body, &pin.pin.base);
        let verb = &gpu_names::WORKLOAD_PIN;
        let workload: gpu::WorkloadRef = match nested_bound(core, verb, made_from, &workload) {
            InnerCall::Done(bytes) => decode(&bytes, "gpu.workload.pin's answer")?,
            InnerCall::Held(held) => return Ok(Some(Answer::waiting_on(held))),
            other => return refuse(words::ORDER_REFUSED, format!("{verb}: {other:?}")),
        };
        pin.pin.workload = Some(workload.workload);
        if let Err(wait) = Self::pin_first(cx, core, body, pin, judging)? {
            return Ok(Some(wait));
        }
        // The lead names this workload in the ticket now: there is no order to look for yet.
        let state = body.state.clone();
        let waits = matches!(state, RunState::Ticketed { .. });
        let answer = waits.then(|| done(&RunOutcome { run, state }, Batch::new()));
        answer.transpose()
    }

    /// What a first start here pins, checked, and the workload it asks `gpu-jobs` to pin for it, which the pin then
    /// names. `Ok(Err(answer))`: a read of a skill, or a call of the build cache, waits on a held act.
    fn start_here(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        body: &RunRow,
        args: StartInput<StartArgs>,
    ) -> Result<Result<Chosen, Answer>, Refusal> {
        let args = match args {
            StartInput::Named(args) => args,
            StartInput::Skill(start) => {
                let beside = (None, Vec::new(), None);
                return self.start_by_skill(cx, view, core, body, *start, beside);
            }
            StartInput::OnDisk(start) => {
                let (start, on_disk) = start.split();
                let beside = (Some(on_disk), Vec::new(), None);
                return self.start_by_skill(cx, view, core, body, start, beside);
            }
            StartInput::Build(start) => {
                let (start, on_disk, steps) = start.split();
                let beside = (on_disk, steps, None);
                return self.start_by_skill(cx, view, core, body, start, beside);
            }
            StartInput::Judged(start) => {
                let (start, on_disk, steps, judging) = start.split();
                let beside = (on_disk, steps, Some(judging));
                return self.start_by_skill(cx, view, core, body, start, beside);
            }
        };
        self.startable(view, core, body, &args.base, &args.recipe)?;
        formats::writes_well_formed(&args.writes)
            .or_else(|why| refuse(words::INPUT_UNREADABLE, why))?;
        let spec = Self::spec_of(body, &args.base, &args.recipe, None);
        let workload = Self::workload_of(
            body,
            spec,
            &args.base,
            &args.recipe,
            args.request,
            &args.writes,
        );
        let pin = PinDispatchArgs {
            run: args.run,
            runs_on: RunsOn::Here,
            base: args.base,
            recipe: args.recipe,
            workload: None,
            probes: None,
            writes: args.writes,
            plan: None,
            on_disk: None,
        };
        Ok(Ok((Pinning::from(pin), None, workload)))
    }

    /// A start by a skill's version, here or at a ticket: its plan, with what it names on the machine's own disk, the
    /// build steps beside it and how its run is judged, checked and pinned, each step with its key and how the build
    /// cache makes it, and the workload that runs it. A judged start's seed takes the place of each `{seed}` of its
    /// command first, and a checkpoint it goes on from has to be one a run kept: else nothing is pinned, no step is
    /// looked up and no card is taken.
    fn start_by_skill(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        body: &RunRow,
        mut start: SkillStart,
        (on_disk, steps, judging): Beside,
    ) -> Result<Result<Chosen, Answer>, Refusal> {
        if let Some(judging) = &judging {
            judging::seeded(&mut start.plan.argv, judging.seed)?;
        }
        match start.plan.destination {
            Destination::Here => {}
            Destination::Ticket { .. } => Self::leads_tickets(cx)?,
            Destination::Outside { .. } => {
                return refuse(
                    words::INPUT_UNREADABLE,
                    "a run is sent to a service by train.start.outside",
                );
            }
        }
        let run = start.run;
        let beside = (steps.as_slice(), judging.as_ref());
        let (pinned, on_disk) = match self.plan_to_pin(view, core, body, start, on_disk, beside)? {
            Ok(pinned) => pinned,
            Err(wait) => return Ok(Err(wait)),
        };
        if let Some(from) = judging.as_ref().and_then(|judging| judging.from.as_ref()) {
            Self::kept_by_a_run(cx, view, core, &from.hash)?;
        }
        // Each step is keyed and looked up before anything is pinned or placed: what the cache serves is pinned now.
        let build = match build::keyed(core, cx.place, steps)? {
            Ok(build) => build,
            Err(wait) => return Ok(Err(wait)),
        };
        let (training, judged) = (&body.training.hash, judging.as_ref());
        let spec = pure::spec_of_judged(training, &pinned, on_disk.as_ref(), &build, judged);
        let workload = recipe::workload(body, spec, &pinned, on_disk.as_ref(), (&build, judged));
        let pin = recipe::pin(run, RunsOn::Here, pinned, on_disk);
        Ok(Ok((Pinning { pin, build }, judging, workload)))
    }

    /// `train.start.outside`: the training part, the base pin and the recipe go to a service on the owner's key,
    /// through the filler of `train.compute` the caller names. The binding (filler, spec, key) is committed before
    /// the filler is asked (old `connector.rs` lines 231 to 269); a run left dispatching is settled with THAT
    /// filler about THAT key first (old line 303), and sent again under the same key only when the service does not
    /// know it. A run that pinned a skill is sent its plan and its program as well.
    fn start_outside(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: StartInput<StartOutsideArgs>,
    ) -> Result<Answer, Refusal> {
        let run = args.run();
        let (row, mut body) = self.run_row(cx, view, core, run)?;
        // A local start cannot send data to a service. Check before pinning
        // an outside start and again on every retry, including a held send.
        if cx.settings.get(&keys::DATA_RIGHTS_CONFIRMED) != Some(&Value::Bool(true)) {
            return refuse(
                words::WRONG_STATE,
                "train.data_rights_confirmed must be true before sending training data outside",
            );
        }
        match (&body.state, &body.runs_on) {
            (RunState::Prepared, _) => {
                if let Some(wait) = self.pin_there(cx, view, core, &mut body, args)? {
                    return Ok(wait);
                }
            }
            (RunState::Dispatching { key, .. }, RunsOn::Outside { filler }) => {
                let spec = body.spec.unwrap_or(*key);
                let call =
                    PortCall::new(ports::COMPUTE, ports::COMPUTE_POLL).filled_by(filler.clone());
                let state = match core.call_port(
                    &call,
                    &postcard::to_allocvec(&ComputeKey { key: *key, spec }).expect("encodes"),
                    None,
                ) {
                    core_pack_api::PortAnswer::Answered(bytes) => postcard::from_bytes(&bytes).ok(),
                    _ => None,
                };
                match state {
                    Some(ComputeState::NotKnown) => self.parts_stand(view, core, &body)?,
                    Some(ComputeState::Running | ComputeState::Ended { .. }) => {
                        body.state = RunState::SentOut { key: *key }
                    }
                    Some(ComputeState::Failed { word }) => {
                        body.state = RunState::GivenUp { why: word }
                    }
                    Some(ComputeState::CannotTell) | None => {
                        return done(
                            &RunOutcome {
                                run,
                                state: body.state,
                            },
                            Batch::new(),
                        );
                    }
                }
                if !matches!(body.state, RunState::Dispatching { .. }) {
                    return self.outcome(run, &row, body);
                }
            }
            _ => {
                return refuse(
                    words::WRONG_STATE,
                    "only a prepared run starts, and a run dispatching outside is settled",
                );
            }
        }
        let RunsOn::Outside { filler } = body.runs_on.clone() else {
            return refuse(words::WRONG_STATE, "the run is pinned to run here");
        };
        let selected = match recipe::selected(core, &body)? {
            Ok(selected) => selected,
            Err(wait) => return Ok(wait),
        };
        let ask = Self::ask_of(run, &body, selected)?;
        let call = PortCall::new(ports::COMPUTE, ports::COMPUTE_TRAIN).filled_by(filler);
        let state: Option<ComputeState> =
            match core.call_port(&call, &postcard::to_allocvec(&ask).expect("encodes"), None) {
                core_pack_api::PortAnswer::Answered(bytes) => postcard::from_bytes(&bytes).ok(),
                // The binding stays committed as `Dispatching`: a later start or take settles it.
                core_pack_api::PortAnswer::Refused(refusal) => return Err(refusal),
                core_pack_api::PortAnswer::Held(held) => return Ok(Answer::waiting_on(held)),
                core_pack_api::PortAnswer::Journalled(_)
                | core_pack_api::PortAnswer::DoneNotAtHand(_) => None,
            };
        // "Sent out" is written only from an answer that proves the service holds the run. The service's `Failed`
        // is its outcome, no proof that nothing was dispatched: the run keeps its pin and ends given up.
        body.state = match state {
            Some(ComputeState::Running | ComputeState::Ended { .. }) => {
                RunState::SentOut { key: run }
            }
            Some(ComputeState::Failed { word }) => RunState::GivenUp { why: word },
            Some(ComputeState::NotKnown | ComputeState::CannotTell) | None => {
                RunState::SentUnconfirmed { key: run }
            }
        };
        self.outcome(run, &row, body)
    }

    /// A first start at a service: its binding is pinned. `Some`: the answer of a start that waits on a held act.
    fn pin_there(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        body: &mut RunRow,
        args: StartInput<StartOutsideArgs>,
    ) -> Result<Option<Answer>, Refusal> {
        let pin = match self.start_there(view, core, body, args)? {
            Ok(pin) => pin,
            Err(wait) => return Ok(Some(wait)),
        };
        Ok(Self::pin_first(cx, core, body, Pinning::from(pin), None)?.err())
    }

    /// What a service is sent of a run: its binding, as the pin left it. From scratch the row names no base, and the
    /// ask's first form a pin of none.
    fn ask_of(run: Id, body: &RunRow, selected: Option<Selected>) -> Result<ComputeAsk, Refusal> {
        let planned = selected.as_ref().map(|sent| sent.plan.plan.base.pin());
        let base = body.base.clone().or(planned);
        let (Some(spec), Some(base), Some(probes)) = (body.spec, base, body.probes.clone()) else {
            return refuse(words::WRONG_STATE, "the run's binding is not pinned");
        };
        Ok(ComputeAsk {
            key: run,
            spec,
            training: body.training.clone(),
            base,
            recipe: body.recipe.clone(),
            probes,
            selected,
        })
    }

    /// What a first start at a service pins, checked. `Ok(Err(answer))`: a read of a skill waits on a held act.
    fn start_there(
        &self,
        view: &dyn View,
        core: &dyn CoreCalls,
        body: &RunRow,
        args: StartInput<StartOutsideArgs>,
    ) -> Result<Result<PinDispatchArgs, Answer>, Refusal> {
        let args = match args {
            StartInput::Named(args) => args,
            StartInput::OnDisk(_) | StartInput::Judged(_) => {
                return refuse(
                    words::INPUT_UNREADABLE,
                    "files on the machine's disk, records and seeds are kept by the machine's own scope: such a run is started by train.start",
                );
            }
            StartInput::Build(_) => {
                return refuse(
                    words::INPUT_UNREADABLE,
                    "build steps run in the unit of the run's one order here: such a run is started by train.start",
                );
            }
            StartInput::Skill(start) => {
                let run = start.run;
                let Destination::Outside { filler } = start.plan.destination.clone() else {
                    return refuse(
                        words::INPUT_UNREADABLE,
                        "a run on the owner's own machines is started by train.start",
                    );
                };
                let pinned = self.plan_to_pin(view, core, body, *start, None, (&[], None))?;
                let runs_on = RunsOn::Outside { filler };
                return Ok(pinned.map(|(pinned, _)| recipe::pin(run, runs_on, pinned, None)));
            }
        };
        self.startable(view, core, body, &args.base, &args.recipe)?;
        pure::probe_plan_well_formed(&args.probes)
            .and_then(|()| formats::writes_well_formed(&args.writes))
            .or_else(|why| refuse(words::INPUT_UNREADABLE, why))?;
        let filler = args.filler;
        Ok(Ok(PinDispatchArgs {
            run: args.run,
            runs_on: RunsOn::Outside { filler },
            base: args.base,
            recipe: args.recipe,
            workload: None,
            probes: Some(args.probes),
            writes: args.writes,
            plan: None,
            on_disk: None,
        }))
    }

    /// `train.cancel`: a prepared run ends; an order at `gpu-jobs` is cancelled there first. A run sent out is not.
    fn cancel(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        run: Id,
    ) -> Result<Answer, Refusal> {
        let (row, mut body) = self.run_row(cx, view, core, run)?;
        match body.state {
            RunState::Prepared => {}
            // Marking the row while the service trains and bills on would be a cancel that stops nothing.
            RunState::SentOut { .. } | RunState::SentUnconfirmed { .. } => {
                return refuse(
                    words::OUTSIDE_NOT_STOPPABLE,
                    "the port train.compute has no stop: the run is stopped at the service",
                );
            }
            RunState::Dispatching { .. } if body.runs_on != RunsOn::Here => {
                return refuse(
                    words::OUTSIDE_NOT_STOPPABLE,
                    "the run may have reached the service, and the port train.compute has no stop",
                );
            }
            RunState::Ordered { .. } | RunState::Dispatching { .. } | RunState::Ticketed { .. } => {
                // None standing, the run ends cancelled at once; one standing is cancelled by its id.
                let order = match Self::order_to_cancel(cx, core, run, &row, &body)? {
                    Ok(Some(order)) => order,
                    Ok(None) => {
                        return self.outcome(
                            run,
                            &row,
                            RunRow {
                                state: RunState::Cancelled,
                                ..body
                            },
                        );
                    }
                    Err(wait) => return Ok(wait),
                };
                let args = gpu::CancelArgs {
                    order,
                    why: Name::new("train.cancelled"),
                    key: None,
                };
                // `gpu-jobs` may only record a stop and answer the order still open: the run stays ordered until
                // its answer (or a later take's read of the order) says it is cancelled.
                let state =
                    match nested_bound(core, &gpu_names::ORDER_CANCEL, vec![run_key(run)], &args) {
                        InnerCall::Done(bytes) => postcard::from_bytes::<gpu::OrderOutcome>(&bytes)
                            .ok()
                            .map(|o| o.state),
                        InnerCall::DoneNotAtHand(_) => None,
                        InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
                        other => {
                            return refuse(
                                words::ORDER_REFUSED,
                                format!("gpu.order.cancel: {other:?}"),
                            );
                        }
                    };
                if state != Some(gpu::OrderState::Cancelled) {
                    return done(
                        &RunOutcome {
                            run,
                            state: body.state,
                        },
                        Batch::new(),
                    );
                }
            }
            _ => {
                return refuse(
                    words::WRONG_STATE,
                    "only a prepared or ordered run is cancelled",
                );
            }
        }
        body.state = RunState::Cancelled;
        self.outcome(run, &row, body)
    }

    /// `train.give_up`: ends a run that is dispatching or sent outside and cannot be settled (the connector gone, the
    /// service forgot the key, the starter gone): `GivenUp`, one-way; the copy at the service, or an order that may
    /// stand at gpu-jobs when gpu-jobs could not answer, is the loss its declaration names. The discard may follow.
    ///
    /// A run still dispatching HERE is given up only when no order runs behind it. Its starter, at the run's own
    /// place, reads `gpu.order.by_key` and cancels an open order BY THAT KEY; the Owner, for a run another started,
    /// reads the order under the run's key by its exact id (`keyed_order`) and cancels it BY THAT ID. The run is given up once the cancel answers
    /// it cancelled (the rule of `train.cancel`: gpu-jobs may only record a stop while an attempt is open, and the run
    /// stays as it is until the order is closed). No order, or a closed one: the run is given up. An order that is
    /// DONE is a finished, paid result: the run becomes `Ordered` by it, and `train.take` settles it. gpu-jobs that
    /// cannot answer the Owner: the run is given up under `train.given_up.order_may_stand`, the loss declared.
    /// A run that waits for its ticket is its starter's to cancel, and is given up by the Owner alone ([`Self::behind`]).
    fn give_up(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        run: Id,
    ) -> Result<Answer, Refusal> {
        let access = RunAccess::new(cx, core);
        let (row, body) = access.row(view, run)?;
        if !matches!(
            body.state,
            RunState::Dispatching { .. }
                | RunState::Ticketed { .. }
                | RunState::SentOut { .. }
                | RunState::SentUnconfirmed { .. }
        ) {
            return refuse(
                words::WRONG_STATE,
                "only a run dispatching or sent outside is given up",
            );
        }
        let mut why = words::GIVEN_UP;
        if body.runs_on == RunsOn::Here {
            match Self::behind(cx, core, &access, run, &row, &body)? {
                Ok(Behind::Nothing) => {}
                Ok(Behind::CannotTell) => why = words::GIVEN_UP_ORDER_MAY_STAND,
                // A finished, paid result is not thrown away unseen.
                Ok(Behind::Done(order)) => {
                    return self.outcome(
                        run,
                        &row,
                        RunRow {
                            state: RunState::Ordered { order },
                            ..body
                        },
                    );
                }
                Ok(Behind::StillOpen) => {
                    return done(
                        &RunOutcome {
                            run,
                            state: body.state,
                        },
                        Batch::new(),
                    );
                }
                Err(wait) => return Ok(wait),
            }
        }
        self.outcome(
            run,
            &row,
            RunRow {
                state: RunState::GivenUp { why },
                ..body
            },
        )
    }

    /// What stands at gpu-jobs behind a run given up here, once its open order was cancelled.
    fn behind(
        cx: &ActContext,
        core: &dyn CoreCalls,
        access: &RunAccess<'_>,
        run: Id,
        row: &Row,
        body: &RunRow,
    ) -> Result<Result<Behind, Answer>, Refusal> {
        if let RunState::Ticketed { workload, .. } = body.state {
            return Self::behind_ticket(cx, core, access.opened(), run, row, body, workload);
        }
        let keyed = Self::keyed_order(row, body, run);
        if cx.for_whom.id != body.started_by && access.opened() {
            return Self::owners_cancel(core, run, keyed, None);
        }
        Self::for_the_starter(cx, row, body)?;
        match Self::cancel_under_key(core, run, words::GIVEN_UP) {
            // gpu-jobs does not answer the read or the cancel by the key: the Owner, also the run's starter, has the
            // same exit by the order's exact id.
            Err(_) if access.opened() => Self::owners_cancel(core, run, keyed, None),
            other => other,
        }
    }

    /// `train.mark_discarding`: commits `Discarding` in an act of its own before the discard's first delete, which
    /// cannot be undone. Reached from a body.
    fn mark_discarding(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        run: Id,
    ) -> Result<Answer, Refusal> {
        if !core.called_by_a_body() {
            return refuse(
                words::NO_SUCH_ENTRY,
                "train.mark_discarding is reached from train.discard alone",
            );
        }
        let auth = Continuation::new(cx, verbs::MARK_DISCARDING, &RunRef { run }).consume(
            cx,
            core,
            &[verbs::DISCARD],
        )?;
        let (row, mut body) = match auth {
            ContinuationAuth::Synchronous => {
                let (row, body) = Self::run_at(cx, view, run)?;
                if Self::running(&body.state) {
                    return refuse(
                        words::WRONG_STATE,
                        "a bound or running run is unbound or cancelled first",
                    );
                }
                (row, body)
            }
            ContinuationAuth::ResumedHeld => {
                let access = RunAccess::new(cx, core);
                let (row, body) = access.row(view, run)?;
                if Self::running(&body.state) {
                    return refuse(
                        words::WRONG_STATE,
                        "a bound or running run is unbound or cancelled first",
                    );
                }
                Self::check_discard_parts(view, core, &body, &access, true)?;
                (row, body)
            }
        };
        body.state = RunState::Discarding;
        self.outcome(run, &row, body)
    }

    fn check_discard_parts(
        view: &dyn View,
        core: &dyn CoreCalls,
        body: &RunRow,
        access: &RunAccess<'_>,
        check_waiting_outer: bool,
    ) -> Result<Vec<RowKey>, Refusal> {
        let parts: Vec<RowKey> = body
            .sets
            .iter()
            .map(|id| record_key(RecordId(*id)))
            .collect();
        // Absence from the starter's narrowed view does not prove a pinned part is
        // gone. Before marking, require Memory to give each part (including archives)
        // or require this discard's opening. On a retry a prior delete can already
        // have removed a part; a standing unreadable record still needs the opening.
        let memory = core.memory();
        let unreadable = |key: &RowKey| {
            if view.get(key).is_some() {
                return memory.read_row(view, key).is_none();
            }
            body.state != RunState::Discarding
                && memory.read_archived_row(view, key).is_none()
                && (!check_waiting_outer || !core.waiting_outer_reads_record(key))
        };
        if parts.iter().any(unreadable) && !access.opened() {
            return refuse(
                words::PART_GONE,
                "a part of the run's set is not given to this act (it waits for OWN-SEALED): the Owner discards the run",
            );
        }
        Ok(parts)
    }

    /// Whether something goes on behind the run once the act that wrote its state is over. Nothing does behind
    /// `Testing`: a test is evaluated inside one act, which holds the Gate to its end, so no other act finds one under
    /// way. One that was stopped can never go on once an erase took a part or a case of its set: a discard ends it.
    fn running(state: &RunState) -> bool {
        matches!(
            state,
            RunState::Binding
                | RunState::Bound
                | RunState::Ordered { .. }
                | RunState::Dispatching { .. }
                | RunState::Ticketed { .. }
                | RunState::SentOut { .. }
                | RunState::SentUnconfirmed { .. }
        )
    }

    /// `train.discard`: ONE plan (as pack `build-cache`'s remove): `Discarding` is committed first; then each part of
    /// the set that still stands in the store goes by Memory's own delete (an ARCHIVED part is hidden from a read and
    /// keeps its bytes: it is not gone); only then does the run's row go, with the rows beside it (result, score)
    /// and their large bytes. A discard stopped half-way leaves the run `Discarding`, and a later discard goes on.
    fn discard(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        run: Id,
    ) -> Result<Answer, Refusal> {
        let access = RunAccess::new(cx, core);
        let (_, body) = access.row(view, run)?;
        if Self::running(&body.state) {
            return refuse(
                words::WRONG_STATE,
                "a bound or running run is unbound or cancelled first",
            );
        }
        let parts = Self::check_discard_parts(view, core, &body, &access, false)?;
        let memory = core.memory();
        // What a test wrote is sealed, as the parts are. A record an erase took is not given either: as for a part, its
        // absence proves nothing to anyone but the Owner.
        let records = assess::records_of(&assess::tests_beside(view, run));
        let given = |key: &RowKey| memory.read_row(view, key).is_some();
        if !records.iter().all(given) && !access.opened() {
            return refuse(
                words::PART_GONE,
                "what a test of the run wrote is not given to this act: the Owner discards the run",
            );
        }
        if body.state != RunState::Discarding {
            let mark = RunOutcome {
                run,
                state: RunState::Discarding,
            };
            if let Some(wait) = Continuation::new(cx, verbs::MARK_DISCARDING, &RunRef { run })
                .commit(core, &mark)?
            {
                return Ok(wait);
            }
        }
        // A record of Memory's goes only by Memory's own verb, as an act of its own; a held delete holds the discard.
        // A part that stands in the store, shown or archived, is deleted; one the store no longer holds is gone.
        let stands =
            |key: &RowKey| view.get(key).is_some() || memory.read_archived_row(view, key).is_some();
        for key in parts.iter().filter(|key| stands(key)) {
            match nested_at(
                core,
                &core_pack_api::decls::grant::powers::DELETE,
                Some(cx.place),
                key,
            ) {
                InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => {}
                InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
                InnerCall::Refused(refusal) => return Err(refusal),
            }
        }
        // The rows beside the run (each result file with its large bytes, the score, the tests) go in the same batch as
        // the run, and what the tests wrote goes with them.
        let written = self.forget(cx, view, core, records)?;
        let beside = beside_run(run, b"");
        let batch = view
            .scan(&kinds::TABLE_RUN, &beside.key)
            .into_iter()
            .fold(written.delete(run_key(run)), |batch, (key, _)| {
                batch.delete(RowKey::new(kinds::TABLE_RUN, key))
            });
        done(
            &RunOutcome {
                run,
                state: RunState::Discarded,
            },
            batch,
        )
    }

    /// `train.read`: one run at the call's place, with its score, the files of its result, its tests and its last bind,
    /// and the build steps its start pinned, with what became of each that ran.
    fn read(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        run: Id,
    ) -> Result<Answer, Refusal> {
        let (_, row) = self.run_row(cx, view, core, run)?;
        let files = receipt::files_beside(view, run);
        let seen = RunSeen {
            run,
            row,
            score: score_beside(view, run),
            files,
            tests: assess::tests_beside(view, run),
            binding: seat::binding_beside(view, run),
        };
        let build = build::beside(view, run);
        done(&RunRead { seen, build }, Batch::new())
    }

    /// `train.list`: every run at the call's place that the actor is shown.
    fn list(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let access = RunAccess::new(cx, core);
        let runs = view
            .scan(&kinds::TABLE_RUN, &[])
            .into_iter()
            .filter(|(_, row)| row.kind == kinds::RUN && row.place.is_inside(&cx.place))
            .filter_map(|(key, row)| {
                Some((Id::from_stored(&key)?, row.read_in_form::<RunRow>().ok()?))
            })
            .filter(|(_, body)| access.sees(body))
            .map(|(run, body)| RunOutcome {
                run,
                state: body.state,
            })
            .collect();
        done(&Runs { runs }, Batch::new())
    }
}

impl CompiledBody for TrainBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn select_power(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        _pick: &dyn core_pack_api::PowerSelect,
    ) -> Result<core_pack_api::PowerRequirement, Refusal> {
        use core_pack_api::PowerRequirement;
        if name == &verbs::LIST {
            return Ok(PowerRequirement::optional_act_power());
        }
        let run_id = if name == &verbs::START {
            self.args::<StartInput<StartArgs>>(name, cx, input)?.run()
        } else if name == &verbs::START_OUTSIDE {
            self.args::<StartInput<StartOutsideArgs>>(name, cx, input)?
                .run()
        } else if name == &verbs::READ
            || name == &verbs::TAKE
            || name == &verbs::CANCEL
            || name == &verbs::GIVE_UP
            || name == &verbs::DISCARD
        {
            self.args::<RunRef>(name, cx, input)?.run
        } else {
            return Ok(PowerRequirement::ordinary());
        };
        let Ok((_, body)) = Self::run_at(cx, view, run_id) else {
            if name == &verbs::START && view.get(&run_key(run_id)).is_none() {
                return Ok(PowerRequirement::ordinary());
            }
            return Err(Self::no_run());
        };
        if body.started_by == cx.actor.id
            || (name == &verbs::TAKE && cx.is_own_act_of(&crate::PACK))
        {
            return Ok(PowerRequirement::ordinary());
        }
        Ok(PowerRequirement::act_power())
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let run_ref = |me: &Self| me.args::<RunRef>(name, cx, input).map(|r| r.run);
        if name == &verbs::PREPARE {
            self.prepare(cx, view, core, self.prepare_args(cx, input)?)
        } else if name == &verbs::START {
            self.start(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::START_OUTSIDE {
            self.start_outside(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::PIN_DISPATCH {
            self.pin_dispatch(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::MARK_DISCARDING {
            self.mark_discarding(cx, view, core, run_ref(self)?)
        } else if name == &verbs::TAKE {
            self.take(cx, view, core, run_ref(self)?)
        } else if name == &verbs::TEST {
            self.test(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::PIN_TEST {
            self.pin_test(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::CANCEL {
            self.cancel(cx, view, core, run_ref(self)?)
        } else if name == &verbs::BASE_KEEP_FILE {
            self.keep_base_file(cx, core, self.args(name, cx, input)?)
        } else if name == &verbs::BASE_KEEP {
            self.keep_base(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::GIVE_UP {
            self.give_up(cx, view, core, run_ref(self)?)
        } else if name == &verbs::DISCARD {
            self.discard(cx, view, core, run_ref(self)?)
        } else if name == &verbs::READ {
            self.read(cx, view, core, run_ref(self)?)
        } else if name == &verbs::LIST {
            self.list(cx, view, core)
        } else if name == &verbs::INPUTS {
            self.inputs(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::RESULT_FILE {
            self.result_file(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::BIND {
            self.bind(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::UNBIND {
            self.unbind(cx, view, core, run_ref(self)?)
        } else if name == &verbs::PIN_SEAT {
            self.pin_seat(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::HEARD {
            seat::heard(view, core, input)
        } else if name == &verbs::EVALUATE {
            self.evaluate(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::RECORDS {
            self.records(cx, view, core, run_ref(self)?)
        } else if name == &verbs::JUDGE {
            self.judge(cx, view, core, self.args(name, cx, input)?)
        } else {
            refuse(words::NO_SUCH_ENTRY, format!("no entry {name}"))
        }
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        refuse(words::NO_SUCH_ENTRY, "the pack declares no hook")
    }
}
