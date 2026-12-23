//! `train.take` and the entry that hears an order's end: every returned file is checked against its pin before it
//! is kept (ported from old `crates/oneiron/src/training_pack/custody.rs` and `custody/stream.rs`). "Kept, unproved"
//! is written only after every file matched; one mismatch is `train.custody_failed`. "Returned" waits for the pack's
//! own replay of the pinned probes.

use super::{TrainBody, beside_run, decode, done, nested, refuse};
use crate::forms::{gpu, CheckpointPin, ComputeFetch, ComputeKey, ComputeState, FilePin, RunRow, RunState, RunsOn};
use crate::{gpu as gpu_names, kinds, ports, pure, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{Batch, BlobHash, Draft, Row, View};
use core_pack_api::{ActContext, Answer, CoreCalls, InnerCall, PortCall};

/// The most bytes one fetch asks a service for: a stretch, so one answer stays bounded.
pub const FETCH_STRETCH: u64 = 8 << 20;

/// The most bytes one returned file holds (rule 5: a ceiling, not a policy): the core stages large bytes whole, so a
/// file is held in memory once while it is checked and staged (need GPU-N2 for larger ones).
pub const FILE_BYTES_MAX: u64 = 256 << 20;

/// What came back, file by file, before it is kept: each file's pin and, when its bytes matched the pin, the hash
/// they were staged under (the bytes themselves are dropped file by file).
struct Returned {
    files: Vec<(FilePin, Option<BlobHash>)>,
    /// False when the run's data timeline breaks a rule: the result could not say which mixture trained it.
    timeline_holds: bool,
}

/// What a poll of the service tells.
enum Polled {
    /// The service holds the run and it goes on.
    Running,
    /// The service cannot tell, or does not know the run: nothing changes, and nothing is sent again.
    Unknown,
    Ended(Returned),
    /// The compute ended the run without a result: its word.
    GaveUp(Name),
    /// The order was cancelled at `gpu-jobs`.
    Cancelled,
    /// The end is not this run's, or the trainer's probe report does not hold: the custody fails, nothing is fetched.
    Unfit,
}

/// Checks one file's bytes against its pin and stages them when they match; the bytes are dropped either way.
fn checked(core: &dyn CoreCalls, file: FilePin, bytes: Vec<u8>) -> Result<(FilePin, Option<BlobHash>), Refusal> {
    let staged = if pure::file_matches(&file, &bytes) { Some(core.stage_blob(&bytes)?) } else { None };
    Ok((file, staged))
}

impl TrainBody {
    /// `train.take`: by hand, or from the entry that hears. A run that waits for its ticket is followed to the order
    /// the ticket became, and taken by that.
    pub(super) fn take(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, run: Id) -> Result<Answer, Refusal> {
        let (row, mut body) = self.run_row(cx, view, core, run)?;
        let waits = matches!(body.state, RunState::Ticketed { .. });
        if waits && let Some(wait) = Self::follow_ticket(cx, core, run, &row, &mut body)? {
            return Ok(wait);
        }
        let followed = self.put_run(&row, run, &body);
        let (mut batch, state) = self.take_run(core, run, &row, body)?;
        // Nothing is taken of an order still open. A run that has just reached it by its ticket is ordered by it.
        if waits && batch.wants.is_empty() && matches!(state, RunState::Ordered { .. }) {
            batch = followed;
        }
        done(&crate::forms::RunOutcome { run, state }, batch)
    }

    /// The take of one run: its batch and the state it ends in. A run still running answers its state unchanged.
    fn take_run(&self, core: &dyn CoreCalls, run: Id, row: &Row, mut body: RunRow) -> Result<(Batch, RunState), Refusal> {
        let polled = match (&body.state, &body.runs_on) {
            (RunState::SentOut { key } | RunState::SentUnconfirmed { key } | RunState::Dispatching { key, .. }, RunsOn::Outside { filler }) => self.poll_outside(core, *key, body.spec.unwrap_or(*key), filler, body.probes.as_ref())?,
            // THE run's order is the one under its key: an order the row names that is not it is no result of the run.
            (RunState::Ordered { order }, RunsOn::Here) if *order != Self::keyed_order(row, &body, run) => return refuse(words::WRONG_STATE, "the run's row names an order that is not the one under the run's key: it is not taken as the run's result"),
            (RunState::Ordered { order }, RunsOn::Here) => self.outputs_here(core, *order)?,
            // No order of its ticket stands yet.
            (RunState::Ticketed { .. }, _) => return Ok((Batch::new(), body.state)),
            (RunState::Returned | RunState::KeptUnproved | RunState::Taken | RunState::CustodyFailed { .. } | RunState::GivenUp { .. } | RunState::Cancelled, _) => return Ok((Batch::new(), body.state)),
            _ => return refuse(words::WRONG_STATE, "only a started run is taken"),
        };
        let returned = match polled {
            Polled::Ended(returned) => returned,
            // A run sent unconfirmed that the service now says it holds is sent out: written from that answer.
            Polled::Running => {
                if let RunState::SentUnconfirmed { key } | RunState::Dispatching { key, .. } = body.state {
                    body.state = RunState::SentOut { key };
                    return Ok((self.put_run(row, run, &body), body.state));
                }
                return Ok((Batch::new(), body.state));
            }
            Polled::Unknown => return Ok((Batch::new(), body.state)),
            Polled::GaveUp(why) => {
                body.state = RunState::GivenUp { why };
                return Ok((self.put_run(row, run, &body), body.state));
            }
            Polled::Cancelled => {
                body.state = RunState::Cancelled;
                return Ok((self.put_run(row, run, &body), body.state));
            }
            Polled::Unfit => {
                body.state = RunState::CustodyFailed { word: words::CUSTODY_FAILED };
                return Ok((self.put_run(row, run, &body), body.state));
            }
        };
        let model = body.base.as_ref().map(|b| b.model.clone()).unwrap_or_default();
        let pin = CheckpointPin { model, files: returned.files.iter().map(|(p, _)| p.clone()).collect() };
        // Only the load files the recipe writes are admitted (old `CheckpointFileKind`): exactly those, each once.
        let written: std::collections::BTreeSet<&str> = body.writes.iter().map(|(_, name)| name.as_str()).collect();
        let admitted = returned.files.len() == written.len() && returned.files.iter().all(|(file, _)| written.contains(file.name.as_str()));
        let custody = admitted && returned.timeline_holds && pure::checkpoint_well_formed(&pin).is_ok() && returned.files.iter().all(|(_, staged)| staged.is_some());
        if !custody {
            body.state = RunState::CustodyFailed { word: words::CUSTODY_FAILED };
            return Ok((self.put_run(row, run, &body), body.state));
        }
        let mut batch = Batch::new();
        for (file, staged) in &returned.files {
            let hash = staged.expect("custody holds: every file was staged");
            let key = beside_run(run, &[b"result/".as_slice(), file.name.as_bytes()].concat());
            let draft = Draft::in_form(key.clone(), kinds::RESULT, row.place, file).expect("a pin encodes");
            batch = batch.put(draft).use_blob(key, hash);
        }
        body.checkpoint = Some(pure::checkpoint_digest(&pin));
        // Not `Returned`: the pinned probes are not replayed by the pack's own check (it waits for a serve of the
        // bound model, local-inference), so the custody is not proved and nothing binds from this run.
        body.state = RunState::KeptUnproved;
        Ok((batch.and(self.put_run(row, run, &body)), body.state))
    }

    /// Asks the service what became of the run; when it ended, fetches every file in stretches.
    fn poll_outside(&self, core: &dyn CoreCalls, key: Id, spec: Id, filler: &Name, pinned: Option<&crate::forms::ProbePlan>) -> Result<Polled, Refusal> {
        // Poll and fetch are reads: they answer while the body runs (the contract's `PortAnswer::answered`).
        let ask = |op: Name, bytes: Vec<u8>| core.call_port(&PortCall::new(ports::COMPUTE, op).filled_by(filler.clone()), &bytes, None).answered();
        let state: ComputeState = decode(&ask(ports::COMPUTE_POLL, postcard::to_allocvec(&ComputeKey { key, spec }).expect("encodes"))?, "the service's state")?;
        let (files, timeline_holds) = match state {
            ComputeState::Ended { files, measures, timeline, key: ended_key, spec: ended_spec, probes } => {
                if !pure::measures_finite(&measures) {
                    return refuse(words::NOT_FINITE, "the service's measures are not finite");
                }
                // An end for another run or spec, or a probe report that does not hold or does not cover exactly the
                // pack's pinned probes, fails the custody before a byte is fetched (old `connector.rs` 126 to 173).
                if (ended_key, ended_spec) != (key, spec) || !pure::probe_report_holds(&probes) || !pinned.is_some_and(|plan| pure::probe_report_covers(plan, &probes)) {
                    return Ok(Polled::Unfit);
                }
                (files, timeline.as_ref().is_none_or(|t| t.validate().is_ok()))
            }
            ComputeState::Failed { word } => return Ok(Polled::GaveUp(word)),
            ComputeState::Running => return Ok(Polled::Running),
            ComputeState::NotKnown | ComputeState::CannotTell => return Ok(Polled::Unknown),
        };
        if files.len() > pure::CHECKPOINT_FILES_MAX {
            return refuse(words::TOO_LARGE, format!("a checkpoint pins at most {} files", pure::CHECKPOINT_FILES_MAX));
        }
        // The manifest is validated before the first byte is fetched (old `custody/stream.rs` lines 100 to 122):
        // plain names of a fixed shape, each once, at least one weight shard.
        if pure::checkpoint_well_formed(&CheckpointPin { model: String::new(), files: files.clone() }).is_err() {
            return Ok(Polled::Unfit);
        }
        // Every pinned length is bounded before the first fetch: no length overflows and no file outgrows memory.
        if let Some(file) = files.iter().find(|f| f.bytes > FILE_BYTES_MAX) {
            return refuse(words::TOO_LARGE, format!("{} pins {} bytes: a returned file holds at most FILE_BYTES_MAX = {FILE_BYTES_MAX}", file.name, file.bytes));
        }
        let mut out = Vec::new();
        for file in files {
            let mut bytes = Vec::new();
            // Fetched stretch by stretch up to the pinned length and one byte more: a longer file is a mismatch.
            while (bytes.len() as u64) <= file.bytes {
                let len = FETCH_STRETCH.min(file.bytes + 1 - bytes.len() as u64);
                let fetch = ComputeFetch { key, name: file.name.clone(), from: bytes.len() as u64, len };
                let got = ask(ports::COMPUTE_FETCH, postcard::to_allocvec(&fetch).expect("encodes"))?;
                if got.len() as u64 > len {
                    return refuse(words::TOO_LARGE, format!("a fetch of {} answered {} bytes for a stretch of {len} (FETCH_STRETCH = {FETCH_STRETCH})", file.name, got.len()));
                }
                bytes.extend_from_slice(&got);
                // A stretch is answered whole; a short one is the file's end (old `custody/stream.rs` lines 49 to
                // 87): a file that ends before its pinned length is a mismatch, never read on byte by byte.
                if (got.len() as u64) < len {
                    break;
                }
            }
            out.push(checked(core, file, bytes)?);
        }
        Ok(Polled::Ended(Returned { files: out, timeline_holds }))
    }

    /// The outputs of a done order of `gpu-jobs`, read through its published read verbs (a pack reads another
    /// pack's rows only so): the order's state by `gpu.order.read`, the outputs of its last attempt by
    /// `gpu.output.read`, each fetched in stretches and checked against the hash its row names. A refused output
    /// row fails the custody.
    fn outputs_here(&self, core: &dyn CoreCalls, order: Id) -> Result<Polled, Refusal> {
        let read = |verb: &Name, call: InnerCall| -> Result<Vec<u8>, Refusal> {
            match call {
                InnerCall::Done(bytes) => Ok(bytes),
                InnerCall::Refused(refusal) => Err(refusal),
                other => refuse(words::ORDER_REFUSED, format!("{verb}: {other:?}")),
            }
        };
        let outputs_of = |ask: &gpu::OutputAsk| -> Result<gpu::OutputsSeen, Refusal> {
            decode(&read(&gpu_names::OUTPUT_READ, nested(core, &gpu_names::OUTPUT_READ, ask))?, "gpu.output.read's answer")
        };
        let seen = read(&gpu_names::ORDER_READ, nested(core, &gpu_names::ORDER_READ, &gpu::OrderRef { order }))?;
        let (head, _) = postcard::take_from_bytes::<gpu::OrderSeenHead>(&seen).or_else(|_| refuse(words::INPUT_UNREADABLE, "gpu.order.read's answer does not decode"))?;
        match head.state.state {
            gpu::OrderState::Done => {}
            gpu::OrderState::GivenUp { why } => return Ok(Polled::GaveUp(why)),
            gpu::OrderState::Cancelled => return Ok(Polled::Cancelled),
            _ => return Ok(Polled::Unknown),
        }
        let list = outputs_of(&gpu::OutputAsk { order, n: 0, name: None, from: 0, len: 0 })?;
        let last = list.outputs.iter().map(|(n, _, _)| *n).max().unwrap_or_default();
        let outputs: Vec<_> = list.outputs.into_iter().filter(|(n, _, _)| *n == last).collect();
        if outputs.len() > pure::CHECKPOINT_FILES_MAX {
            return refuse(words::TOO_LARGE, format!("a checkpoint pins at most {} files", pure::CHECKPOINT_FILES_MAX));
        }
        if let Some((_, name, output)) = outputs.iter().find(|(_, _, o)| o.bytes > FILE_BYTES_MAX) {
            return refuse(words::TOO_LARGE, format!("{name} holds {} bytes: a returned file holds at most FILE_BYTES_MAX = {FILE_BYTES_MAX}", output.bytes));
        }
        let mut files = Vec::new();
        for (n, name, output) in outputs {
            let pin = FilePin { name: name.clone(), bytes: output.bytes, hash: output.hash };
            if output.refused.is_some() {
                files.push((pin, None));
                continue;
            }
            let mut bytes = Vec::new();
            while (bytes.len() as u64) < output.bytes {
                let len = FETCH_STRETCH.min(output.bytes - bytes.len() as u64);
                let ask = gpu::OutputAsk { order, n, name: Some(name.clone()), from: bytes.len() as u64, len };
                let got = outputs_of(&ask)?;
                if got.bytes.len() as u64 > len {
                    return refuse(words::TOO_LARGE, format!("a read of {name} answered {} bytes for a stretch of {len} (FETCH_STRETCH = {FETCH_STRETCH})", got.bytes.len()));
                }
                let short = (got.bytes.len() as u64) < len;
                bytes.extend_from_slice(&got.bytes);
                if short {
                    break;
                }
            }
            files.push(checked(core, pin, bytes)?);
        }
        Ok(Polled::Ended(Returned { files, timeline_holds: true }))
    }
}
