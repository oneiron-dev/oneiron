//! The compiled body of the train pack. A body judges no power and writes nothing itself: it answers ids and states
//! with a batch. Every state past `Prepared` is written from an answer that proves it.

mod base;
mod gpu_order;
mod receipt;
mod take;

use crate::declaration::declaration;
use crate::forms::{
    ComputeAsk, ComputeKey, ComputeState, PartPin, PinDispatchArgs, PrepareArgs, Prepared,
    RunDetails, RunOutcome, RunRef, RunRow, RunSeen, RunState, Runs, RunsOn, Score, StartArgs,
    StartOutsideArgs, gpu,
};
use crate::pure::{self, CutRow};
use crate::{gpu as gpu_names, keys, kinds, ports, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::memory::{
    MemoryCalls, NewRecord, RecordBody, RecordId, Source, TABLE_RECORD, WriteContext, Writer,
    WriterClass, record_key,
};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{Batch, ByteRange, Draft, KindDecl, Row, RowKey, View};
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, InnerCall,
    Pin, PortCall, read_input,
};
use gpu_order::Behind;
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::cell::{OnceCell, RefCell};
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

/// The id of the record of one part of a run's set.
fn part_origin(run: Id, part: &str) -> Vec<u8> {
    [run.to_stored().as_slice(), b"/", part.as_bytes()].concat()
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
        *self.open.get_or_init(|| self.core.owner_access().is_open())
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

/// How a private inner continuation (`train.pin_dispatch` or `train.mark_discarding`) was
/// authorized by its same-pack outer verb.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ContinuationAuth {
    /// Synchronous same-stack nested call from the outer verb, which just verified `RunAccess`.
    Synchronous,
    /// Resumed held inner act verified durably against the Gate's persisted `gate.waiting` row;
    /// the inner verb must freshly re-evaluate `RunAccess` on the live Vault state.
    ResumedHeld,
}

/// One checked start or discard authorizes just its own synchronous inner commit via `PENDING`.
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

/// True when the pack can tell that a row holds the actor's own words: a record whose writer (the id the Gate's
/// door wrote) is the actor and whose source label says the words are their statement or their own agent's
/// derivation. Observed, peer-stated, imported, tool and inferred words are another's or the outside's, and a row of
/// a plain table says nothing of whose words it holds: those enter only by `train.sources.others`.
fn own_words(memory: &dyn MemoryCalls, view: &dyn View, cx: &ActContext, key: &RowKey) -> bool {
    let record = (key.table == TABLE_RECORD)
        .then(|| memory.read_row(view, key))
        .flatten()
        .and_then(|row| row.read::<RecordBody>());
    record.is_some_and(|r| {
        r.writer.id == cx.actor.id
            && matches!(r.source, Source::UserStated | Source::Generated)
            && r.level != level::SEALED
    })
}

/// The lineage of a row's source family (old `training_pack/export.rs` lines 66 to 95: one turn's amendments are
/// one family): the row, then each source walked up, the root last. A row is left out by its word when a source is
/// not given to this act's view or the chain is longer than the ceiling (`train.left.unplaced`), and when a row of
/// the chain has more than one parent (`train.left.many_parents`): the cut cannot yet account for every parent, so
/// shared ancestry would split across the parts or a second parent's words enter on the first one's family.
fn lineage(memory: &dyn MemoryCalls, view: &dyn View, key: &RowKey) -> Result<Vec<RowKey>, Name> {
    let mut chain = vec![key.clone()];
    for _ in 0..pure::FAMILY_DEPTH_MAX {
        let at = chain.last().expect("the chain holds the row");
        match memory.sources_of(view, at) {
            None => return Ok(chain),
            Some(seen) if seen.not_shown > 0 => return Err(pure::LEFT_UNPLACED),
            Some(seen) if seen.shown.len() > 1 => return Err(pure::LEFT_MANY_PARENTS),
            Some(seen) => match seen.shown.into_iter().next() {
                Some(parent) => chain.push(parent),
                None => return Ok(chain),
            },
        }
    }
    Err(pure::LEFT_UNPLACED)
}

/// True when a row of the family is sealed: its level is read whatever its table among Memory's (a record, an
/// entity, a claim, an edge), so a record derived from a sealed entity, claim or edge never enters.
fn sealed(memory: &dyn MemoryCalls, view: &dyn View, key: &RowKey) -> bool {
    use core_pack_api::rows::memory::{
        ClaimBody, EdgeBody, EntityBody, TABLE_CLAIM, TABLE_EDGE, TABLE_ENTITY,
    };
    let Some(row) = memory.read_row(view, key) else {
        return false;
    };
    let level = match &key.table {
        t if *t == TABLE_RECORD => row.read::<RecordBody>().map(|b| b.level),
        t if *t == TABLE_ENTITY => row.read::<EntityBody>().map(|b| b.level),
        t if *t == TABLE_CLAIM => row.read::<ClaimBody>().map(|b| b.level),
        t if *t == TABLE_EDGE => row.read::<EdgeBody>().map(|b| b.level),
        _ => None,
    };
    level == Some(level::SEALED)
}

fn writer(cx: &ActContext) -> WriteContext {
    WriteContext {
        writer: Writer {
            id: cx.actor.id,
            class: WriterClass::Human,
        },
        at: cx.at,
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

    fn args<T: DeserializeOwned>(
        &self,
        name: &Name,
        cx: &ActContext,
        input: &[u8],
    ) -> Result<T, Refusal> {
        let verb = self
            .declaration
            .verbs
            .iter()
            .find(|v| &v.name == name)
            .expect("a verb this pack declares");
        decode(
            &read_input(verb, &cx.place, input)?.args,
            "the verb's input",
        )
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

    /// Both parts of the run's set as they stand NOW, record and large bytes: an erased or discarded part stops a
    /// start (old `connector.rs` line 247 read the pinned corpus before the dispatch); the stored hash admits nothing.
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
        if body.sets.len() != 2 {
            return gone();
        }
        for (id, pin) in body.sets.iter().zip([&body.training, &body.held_out]) {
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

    /// `train.prepare`: cuts both parts through the caller's view and writes the run (ported from old
    /// `training_pack/export.rs`). The run's id is made from the act: the same act prepares one run.
    fn prepare(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: PrepareArgs,
    ) -> Result<Answer, Refusal> {
        if args.held_out_permille == 0 || args.held_out_permille >= 1000 {
            return refuse(
                words::INPUT_UNREADABLE,
                "the held-out share is between 1 and 999 thousandths",
            );
        }
        let (crate::forms::Seat::Role { role: seat }
        | crate::forms::Seat::Question { question: seat }) = &args.seat;
        if !pure::name_shaped(seat) {
            return refuse(
                words::INPUT_UNREADABLE,
                "a seat names its role or question by a name (a-z, 0-9, `_`, `-` and `.`), never in words",
            );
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
        let mut left = std::collections::BTreeMap::<Name, u64>::new();
        let mut collected = pure::Collected::default();
        if args.rows.len() > pure::CUT_ROWS_MAX {
            return refuse(
                words::TOO_LARGE,
                format!("a cut takes at most {} rows", pure::CUT_ROWS_MAX),
            );
        }
        for key in &args.rows {
            // Only a row this act's view gives is read: what the caller is not shown is not cut.
            let Some(row) = memory.read_row(view, key) else {
                *left.entry(pure::LEFT_NOT_SHOWN).or_default() += 1;
                continue;
            };
            // Only a record's text enters (old `export.rs` lines 86 to 95 took one kind of row): an entity, a claim,
            // an edge or a set part of this pack is left out, and no body is copied raw, whatever its source's switch.
            let Some(record) = (key.table == TABLE_RECORD && row.kind != kinds::SET)
                .then(|| row.read::<RecordBody>())
                .flatten()
            else {
                *left.entry(pure::LEFT_KIND_NOT_TAKEN).or_default() += 1;
                continue;
            };
            // The family the row's words came from decides its side; a row it cannot place stays out.
            let chain = match lineage(memory, view, key) {
                Ok(chain) => chain,
                Err(word) => {
                    *left.entry(word).or_default() += 1;
                    continue;
                }
            };
            let root = chain.last().expect("a lineage holds its row").clone();
            // A sealed family never trains (old `export.rs`: judge-audit and sealed families never feed training):
            // no row of the chain is sealed.
            if chain.iter().any(|k| sealed(memory, view, k)) {
                *left.entry(pure::LEFT_SEALED).or_default() += 1;
                continue;
            }
            let line = record.text.into_bytes();
            collected
                .add(&line)
                .or_else(|(word, why)| refuse(word, why))?;
            // Another person's words, or words the pack cannot tell are the actor's own, enter only when the Owner
            // switched their source family on.
            let own = chain.iter().all(|k| own_words(memory, view, cx, k));
            let others = (!own).then(|| pure::source_id(&root));
            offered.push(CutRow {
                group: postcard::to_allocvec(&root).expect("a key encodes"),
                line,
                others,
            });
            keys_offered.push(key.clone());
        }
        let mut cut = pure::cut(&offered, args.held_out_permille, &others_on)
            .or_else(|(word, why)| refuse(word, why))?;
        for (word, n) in left {
            *cut.left_out.entry(word).or_default() += n;
        }
        let run = Id::of(pure::PURPOSE_RUN, &[&cx.act.to_stored()]);
        // Each part is a record made from the rows kept in it: an erase of one of them takes the part.
        // Every row of a family on a side is a source of that side's part (a family is never on both sides).
        let mut by_group = std::collections::BTreeMap::<&[u8], Vec<RowKey>>::new();
        for (row, key) in offered.iter().zip(&keys_offered) {
            by_group
                .entry(row.group.as_slice())
                .or_default()
                .push(key.clone());
        }
        let sources_of = |side: &pure::Side| -> Vec<RowKey> {
            side.groups
                .iter()
                .flat_map(|g| by_group.get(g.as_slice()).cloned().unwrap_or_default())
                .collect()
        };
        let sides = [sources_of(&cut.training), sources_of(&cut.held_out)];
        let mut batch = Batch::new();
        let mut pins = Vec::new();
        let mut sets = Vec::new();
        for (part, (side, sources)) in [
            ("training", (&cut.training, &sides[0])),
            ("held_out", (&cut.held_out, &sides[1])),
        ] {
            let new = NewRecord {
                place: cx.place,
                text: format!("train.set {part}"),
                fields: Default::default(),
                source: Source::UserStated,
                // Sealed: written by this person's own act, a part is given to them and to the Owner alone (the
                // core's page 11, item 7); another member at the same place reads none of it.
                level: level::SEALED,
                written_from: sources.clone(),
                origin: part_origin(run, part),
            };
            let (RecordId(id), put) =
                memory.put_record(view, self.kind(&kinds::SET), &writer(cx), new)?;
            let hash = core.stage_blob(&side.bytes)?;
            batch = batch.and(put).use_blob(record_key(RecordId(id)), hash);
            sets.push(id);
            pins.push(PartPin {
                hash,
                rows: side.rows,
                sources: side.groups.len() as u32,
            });
        }
        let prepared = Prepared {
            run,
            training: pins[0].clone(),
            held_out: pins[1].clone(),
            exact_overlaps: cut.exact_overlaps,
            left_out: cut.left_out.into_iter().collect(),
        };
        let body = RunRow {
            seat: args.seat,
            started_by: cx.actor.id,
            made_at: cx.at,
            training: prepared.training.clone(),
            held_out: prepared.held_out.clone(),
            others_joined: cut.others_joined.clone(),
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

    /// `train.pin_dispatch`: commits a start's binding (where the run runs, the base, the recipe, the spec, the key)
    /// as `Dispatching`, in an act of its own, before the start asks a filler or `gpu-jobs` (the filler's act and an
    /// order commit before the start's own batch: a stop between them must find the binding). Reached from a body.
    fn pin_dispatch(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: PinDispatchArgs,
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
        let (row, mut body) = match auth {
            ContinuationAuth::Synchronous => Self::run_at(cx, view, args.run)?,
            ContinuationAuth::ResumedHeld => RunAccess::new(cx, core).row(view, args.run)?,
        };
        if body.state != RunState::Prepared {
            return refuse(
                words::WRONG_STATE,
                "only a prepared run is pinned for a dispatch",
            );
        }
        body.spec = Some(Self::spec_of(
            &body,
            &args.base,
            &args.recipe,
            args.probes.as_ref(),
        ));
        body.runs_on = args.runs_on;
        body.base = Some(args.base);
        body.recipe = args.recipe;
        body.probes = args.probes;
        body.writes = args.writes;
        body.state = RunState::Dispatching {
            key: args.run,
            workload: args.workload,
        };
        receipt::add_pinned(cx, &mut body);
        self.outcome(args.run, &row, body)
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
    fn pin_first(
        cx: &ActContext,
        core: &dyn CoreCalls,
        body: &mut RunRow,
        args: PinDispatchArgs,
    ) -> Result<Result<(), Answer>, Refusal> {
        let run = args.run;
        let pin = RunOutcome {
            run,
            state: RunState::Dispatching {
                key: run,
                workload: args.workload,
            },
        };
        if let Some(wait) = Continuation::new(cx, verbs::PIN_DISPATCH, &args).commit(core, &pin)? {
            return Ok(Err(wait));
        }
        body.spec = Some(Self::spec_of(
            body,
            &args.base,
            &args.recipe,
            args.probes.as_ref(),
        ));
        body.runs_on = args.runs_on;
        body.base = Some(args.base);
        body.recipe = args.recipe;
        body.probes = args.probes;
        body.writes = args.writes;
        body.state = pin.state;
        receipt::add_pinned(cx, body);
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
        let training = (
            body.training.hash,
            body.sets.first().copied().unwrap_or(spec),
        );
        let named = crate::forms::TrainerSpec {
            spec,
            training,
            base: base.clone(),
            recipe: recipe.to_string(),
        };
        gpu::WorkloadPin {
            spec: postcard::to_allocvec(&named).expect("a trainer's spec encodes"),
            scope_form: Name::new("train.scope.trainer"),
            args: vec![body.training.hash.to_hex(), recipe.to_string()],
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
    fn start(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: StartArgs,
    ) -> Result<Answer, Refusal> {
        let (row, mut body) = match self.run_row(cx, view, core, args.run) {
            Ok(found) => found,
            // A held place whose run was given up or cancelled and then DISCARDED before the yes: the yes resumes
            // this start with no row left, and the order it placed under the run's key is cancelled by that key
            // before the refusal (gpu-jobs makes a keyed order's id from the place, the caller and the key: only an
            // order this caller placed here under this run's id is touched).
            Err(refusal) if view.get(&run_key(args.run)).is_none() => {
                return Self::ended_start(core, args.run, words::NO_SUCH_RUN, &refusal.why);
            }
            Err(refusal) => return Err(refusal),
        };
        Self::for_the_starter(cx, &row, &body)?;
        match body.state {
            RunState::Prepared => {
                self.startable(view, core, &body, &args.base, &args.recipe)?;
                pure::writes_well_formed(&args.writes)
                    .or_else(|why| refuse(words::INPUT_UNREADABLE, why))?;
                let spec = Self::spec_of(&body, &args.base, &args.recipe, None);
                let made_from = Self::workload_made_from(args.run, &body, &args.base);
                let workload: gpu::WorkloadRef = match nested_bound(
                    core,
                    &gpu_names::WORKLOAD_PIN,
                    made_from,
                    &Self::workload_of(
                        &body,
                        spec,
                        &args.base,
                        &args.recipe,
                        args.request,
                        &args.writes,
                    ),
                ) {
                    InnerCall::Done(bytes) => decode(&bytes, "gpu.workload.pin's answer")?,
                    InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
                    other => {
                        return refuse(
                            words::ORDER_REFUSED,
                            format!("gpu.workload.pin: {other:?}"),
                        );
                    }
                };
                let pin = PinDispatchArgs {
                    run: args.run,
                    runs_on: RunsOn::Here,
                    base: args.base,
                    recipe: args.recipe,
                    workload: Some(workload.workload),
                    probes: None,
                    writes: args.writes,
                };
                if let Err(wait) = Self::pin_first(cx, core, &mut body, pin)? {
                    return Ok(wait);
                }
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
                    args.run,
                    why,
                    "only a prepared run starts: this run has ended",
                );
            }
            // A run ordered by an order that is not the one under its key (a row an earlier Owner's give-up wrote
            // from gpu-jobs' list): an order a held place's yes left under the key runs behind a run that never
            // takes it, so it is cancelled by the key before the refusal.
            RunState::Ordered { order }
                if body.runs_on == RunsOn::Here
                    && order != Self::keyed_order(&row, &body, args.run) =>
            {
                return Self::ended_start(
                    core,
                    args.run,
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
        let order = match Self::order_of_run(core, args.run, &body)? {
            Ok(order) => order,
            Err(wait) => return Ok(wait),
        };
        body.state = RunState::Ordered { order: order.order };
        let ordered = RunDetails {
            order: Some(order.order),
            ..RunDetails::default()
        };
        receipt::add_launch(&mut body, ordered);
        self.outcome(args.run, &row, body)
    }

    /// `train.start.outside`: the training part, the base pin and the recipe go to a service on the owner's key,
    /// through the filler of `train.compute` the caller names. The binding (filler, spec, key) is committed before
    /// the filler is asked (old `connector.rs` lines 231 to 269); a run left dispatching is settled with THAT
    /// filler about THAT key first (old line 303), and sent again under the same key only when the service does not
    /// know it.
    fn start_outside(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: StartOutsideArgs,
    ) -> Result<Answer, Refusal> {
        let (row, mut body) = self.run_row(cx, view, core, args.run)?;
        match (&body.state, &body.runs_on) {
            (RunState::Prepared, _) => {
                self.startable(view, core, &body, &args.base, &args.recipe)?;
                pure::probe_plan_well_formed(&args.probes)
                    .and_then(|()| pure::writes_well_formed(&args.writes))
                    .or_else(|why| refuse(words::INPUT_UNREADABLE, why))?;
                let pin = PinDispatchArgs {
                    run: args.run,
                    runs_on: RunsOn::Outside {
                        filler: args.filler,
                    },
                    base: args.base,
                    recipe: args.recipe,
                    workload: None,
                    probes: Some(args.probes),
                    writes: args.writes,
                };
                if let Err(wait) = Self::pin_first(cx, core, &mut body, pin)? {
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
                                run: args.run,
                                state: body.state,
                            },
                            Batch::new(),
                        );
                    }
                }
                if !matches!(body.state, RunState::Dispatching { .. }) {
                    return self.outcome(args.run, &row, body);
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
        let (Some(spec), Some(base), Some(probes)) =
            (body.spec, body.base.clone(), body.probes.clone())
        else {
            return refuse(words::WRONG_STATE, "the run's binding is not pinned");
        };
        let ask = ComputeAsk {
            key: args.run,
            spec,
            training: body.training.clone(),
            base,
            recipe: body.recipe.clone(),
            probes,
        };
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
                RunState::SentOut { key: args.run }
            }
            Some(ComputeState::Failed { word }) => RunState::GivenUp { why: word },
            Some(ComputeState::NotKnown | ComputeState::CannotTell) | None => {
                RunState::SentUnconfirmed { key: args.run }
            }
        };
        self.outcome(args.run, &row, body)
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
            RunState::Ordered { .. } | RunState::Dispatching { .. } => {
                // A run still dispatching here READS the order under its key (a cancel never places one): none
                // standing, the run ends cancelled at once; one standing is cancelled by its id.
                let order = match body.state {
                    RunState::Ordered { order } => order,
                    _ => {
                        Self::for_the_starter(cx, &row, &body)?;
                        match Self::order_under_key(core, run)? {
                            Ok(Some((order, _))) => order,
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
                        }
                    }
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
                | RunState::SentOut { .. }
                | RunState::SentUnconfirmed { .. }
        ) {
            return refuse(
                words::WRONG_STATE,
                "only a run dispatching or sent outside is given up",
            );
        }
        let mut why = words::GIVEN_UP;
        if matches!(body.state, RunState::Dispatching { .. }) && body.runs_on == RunsOn::Here {
            let keyed = Self::keyed_order(&row, &body, run);
            let behind = if cx.for_whom.id != body.started_by && access.opened() {
                Self::owners_cancel(core, run, keyed)?
            } else {
                Self::for_the_starter(cx, &row, &body)?;
                match Self::cancel_under_key(core, run, words::GIVEN_UP) {
                    // gpu-jobs does not answer the read or the cancel by the key: the Owner, also the run's starter,
                    // has the same exit by the order's exact id.
                    Err(_) if access.opened() => Self::owners_cancel(core, run, keyed)?,
                    other => other?,
                }
            };
            match behind {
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

    fn running(state: &RunState) -> bool {
        matches!(
            state,
            RunState::Binding
                | RunState::Bound
                | RunState::Ordered { .. }
                | RunState::Dispatching { .. }
                | RunState::SentOut { .. }
                | RunState::SentUnconfirmed { .. }
                | RunState::Testing { .. }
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
        // The rows beside the run (each result file with its large bytes, the score) go in the same batch as the run.
        let beside = beside_run(run, b"");
        let batch = view
            .scan(&kinds::TABLE_RUN, &beside.key)
            .into_iter()
            .fold(Batch::new().delete(run_key(run)), |batch, (key, _)| {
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

    /// `train.read`: one run at the call's place, with its score and the files of its result.
    fn read(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        run: Id,
    ) -> Result<Answer, Refusal> {
        let (_, row) = self.run_row(cx, view, core, run)?;
        let score = view
            .get(&beside_run(run, b"score"))
            .and_then(|r| r.read_in_form::<Score>().ok());
        let files = receipt::files_beside(view, run);
        let seen = RunSeen {
            run,
            row,
            score,
            files,
        };
        done(&seen, Batch::new())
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
            self.prepare(cx, view, core, self.args(name, cx, input)?)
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
        } else if [verbs::TEST, verbs::BIND, verbs::UNBIND].contains(name) {
            // Not built in this run: `train.test` places the scorer's order (its workload's form is not published by
            // `gpu-jobs`), and a bind's nested set needs the core's setting forms in the contract (TRAIN-N1).
            refuse(words::NO_SUCH_ENTRY, format!("{name} is not built yet"))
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
