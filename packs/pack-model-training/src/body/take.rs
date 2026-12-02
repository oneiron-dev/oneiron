//! `train.take` and the entry that hears an order's end: every returned file is checked against its pin before it
//! is kept (ported from old `crates/oneiron/src/training_pack/custody.rs` and `custody/stream.rs`). "Returned" is
//! written only after every file matched; one mismatch is `train.custody_failed`.

use super::{TrainBody, beside_run, decode, refuse};
use crate::forms::{gpu, CheckpointPin, ComputeFetch, ComputeKey, ComputeState, FilePin, RunRow, RunState, RunsOn};
use crate::{gpu as gpu_names, kinds, ports, pure, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, Draft, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls, PortAnswer, PortCall};
use std::collections::BTreeMap;

/// The most bytes one fetch asks a service for: a stretch, so one answer stays bounded.
pub const FETCH_STRETCH: u64 = 8 << 20;

/// The most bytes one returned file holds (rule 5: a ceiling, not a policy): the core stages large bytes whole, so a
/// file is held in memory once while it is checked and staged (need GPU-N2 for larger ones).
pub const FILE_BYTES_MAX: u64 = 256 << 20;

/// `gpu.order_state`'s stored body, spelt from `gpu-jobs`' published names.
#[derive(serde::Serialize, serde::Deserialize)]
struct OrderStateRow {
    state: gpu::OrderState,
    tries_by_cause: BTreeMap<String, u32>,
    retry_not_before: Option<core_pack_api::rows::scope::Moment>,
}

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
}

/// Checks one file's bytes against its pin and stages them when they match; the bytes are dropped either way.
fn checked(core: &dyn CoreCalls, file: FilePin, bytes: Vec<u8>) -> Result<(FilePin, Option<BlobHash>), Refusal> {
    let staged = if pure::file_matches(&file, &bytes) { Some(core.stage_blob(&bytes)?) } else { None };
    Ok((file, staged))
}

impl TrainBody {
    /// `train.take`: by hand, or from the entry that hears.
    pub(super) fn take(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, run: Id) -> Result<Answer, Refusal> {
        let (row, body) = self.run_row(cx, view, core, run)?;
        let (batch, state) = self.take_run(view, core, run, &row, body)?;
        Ok(Answer { output: postcard::to_allocvec(&crate::forms::RunOutcome { run, state }).expect("encodes"), batch, ..Answer::default() })
    }

    /// The take of one run: its batch and the state it ends in. A run still running answers its state unchanged.
    fn take_run(&self, view: &dyn View, core: &dyn CoreCalls, run: Id, row: &Row, mut body: RunRow) -> Result<(Batch, RunState), Refusal> {
        let polled = match (&body.state, &body.runs_on) {
            (RunState::SentOut { key } | RunState::SentUnconfirmed { key }, RunsOn::Outside { filler }) => self.poll_outside(core, *key, body.spec.unwrap_or(*key), filler)?,
            (RunState::Ordered { order }, RunsOn::Here) => self.outputs_here(view, core, *order)?,
            (RunState::Returned | RunState::Taken | RunState::CustodyFailed { .. }, _) => return Ok((Batch::new(), body.state)),
            _ => return refuse(words::WRONG_STATE, "only a started run is taken"),
        };
        let returned = match polled {
            Polled::Ended(returned) => returned,
            // A run sent unconfirmed that the service now says it holds is sent out: written from that answer.
            Polled::Running => {
                if let RunState::SentUnconfirmed { key } = body.state {
                    body.state = RunState::SentOut { key };
                    return Ok((self.put_run(row, run, &body), body.state));
                }
                return Ok((Batch::new(), body.state));
            }
            Polled::Unknown => return Ok((Batch::new(), body.state)),
        };
        let model = body.base.as_ref().map(|b| b.model.clone()).unwrap_or_default();
        let pin = CheckpointPin { model, files: returned.files.iter().map(|(p, _)| p.clone()).collect() };
        let custody = returned.timeline_holds && pure::checkpoint_well_formed(&pin).is_ok() && returned.files.iter().all(|(_, staged)| staged.is_some());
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
        body.state = RunState::Returned;
        Ok((batch.and(self.put_run(row, run, &body)), body.state))
    }

    /// Asks the service what became of the run; when it ended, fetches every file in stretches.
    fn poll_outside(&self, core: &dyn CoreCalls, key: Id, spec: Id, filler: &Name) -> Result<Polled, Refusal> {
        let ask = |op: Name, bytes: Vec<u8>| -> Result<Vec<u8>, Refusal> {
            match core.call_port(&PortCall::new(ports::COMPUTE, op.clone()).filled_by(filler.clone()), &bytes, None) {
                PortAnswer::Answered(bytes) => Ok(bytes),
                PortAnswer::Refused(refusal) => Err(refusal),
                other => refuse(words::ORDER_REFUSED, format!("{op}: {other:?}")),
            }
        };
        let state: ComputeState = decode(&ask(ports::COMPUTE_POLL, postcard::to_allocvec(&ComputeKey { key, spec }).expect("encodes"))?, "the service's state")?;
        let (files, timeline_holds) = match state {
            ComputeState::Ended { files, measures, timeline } => {
                if !pure::measures_finite(&measures) {
                    return refuse(words::NOT_FINITE, "the service's measures are not finite");
                }
                (files, timeline.as_ref().is_none_or(|t| t.validate().is_ok()))
            }
            ComputeState::Failed { word } => return refuse(words::ORDER_REFUSED, format!("the service ended the run: {word}")),
            ComputeState::Running => return Ok(Polled::Running),
            ComputeState::NotKnown | ComputeState::CannotTell => return Ok(Polled::Unknown),
        };
        if files.len() > pure::CHECKPOINT_FILES_MAX {
            return refuse(words::TOO_LARGE, format!("a checkpoint pins at most {} files", pure::CHECKPOINT_FILES_MAX));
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
                if got.is_empty() {
                    break;
                }
                bytes.extend_from_slice(&got);
            }
            out.push(checked(core, file, bytes)?);
        }
        Ok(Polled::Ended(Returned { files: out, timeline_holds }))
    }

    /// The outputs of a done order of `gpu-jobs`, each read from its large bytes and pinned by the hash its row
    /// names. An order not done yet answers nothing; one given up or cancelled ends the take refused.
    fn outputs_here(&self, view: &dyn View, core: &dyn CoreCalls, order: Id) -> Result<Polled, Refusal> {
        let mut prefix = order.to_stored().to_vec();
        prefix.push(b'/');
        let state = view.get(&RowKey::new(gpu_names::ORDER_STATE, prefix.clone())).and_then(|row| row.read_in_form::<OrderStateRow>().ok());
        match state.map(|s| s.state) {
            Some(gpu::OrderState::Done) => {}
            Some(gpu::OrderState::GivenUp { why }) => return refuse(words::ORDER_REFUSED, format!("the order was given up: {why}")),
            Some(gpu::OrderState::Cancelled) => return refuse(words::ORDER_REFUSED, "the order was cancelled"),
            _ => return Ok(Polled::Unknown),
        }
        let mut files = Vec::new();
        for (key, row) in view.scan(&Name::new("gpu.output"), &prefix) {
            let Ok(output) = row.read_in_form::<gpu::OutputRow>() else { continue };
            let name = String::from_utf8_lossy(key.rsplit(|b| *b == b'/').next().unwrap_or_default()).into_owned();
            let at = RowKey::new(Name::new("gpu.output"), key);
            if output.bytes > FILE_BYTES_MAX {
                return refuse(words::TOO_LARGE, format!("{name} holds {} bytes: a returned file holds at most FILE_BYTES_MAX = {FILE_BYTES_MAX}", output.bytes));
            }
            let bytes = core.read_blob(view, &at, &output.hash, ByteRange { from: 0, len: output.bytes })?;
            files.push(checked(core, FilePin { name, bytes: output.bytes, hash: output.hash }, bytes)?);
        }
        Ok(Polled::Ended(Returned { files, timeline_holds: true }))
    }
}
