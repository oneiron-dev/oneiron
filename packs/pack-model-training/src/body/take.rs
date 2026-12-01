//! `train.take` and the entry that hears an order's end: every returned file is checked against its pin before it
//! is kept (ported from old `crates/oneiron/src/training_pack/custody.rs` and `custody/stream.rs`). "Returned" is
//! written only after every file matched; one mismatch is `train.custody_failed`.

use super::{TrainBody, beside_run, decode, refuse};
use crate::forms::{gpu, CheckpointPin, ComputeFetch, ComputeKey, ComputeState, FilePin, RunRow, RunState, RunsOn};
use crate::{gpu as gpu_names, kinds, ports, pure, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{Batch, ByteRange, Draft, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls, HeardChanges, PortAnswer, PortCall};
use std::collections::BTreeMap;

/// The most bytes one fetch asks a service for: a stretch, so one answer stays bounded.
pub const FETCH_STRETCH: u64 = 8 << 20;

/// `gpu.order_state`'s stored body, spelt from `gpu-jobs`' published names.
#[derive(serde::Serialize, serde::Deserialize)]
struct OrderStateRow {
    state: gpu::OrderState,
    tries_by_cause: BTreeMap<String, u32>,
    retry_not_before: Option<core_pack_api::rows::scope::Moment>,
}

/// What came back, file by file, before it is kept.
struct Returned {
    files: Vec<(FilePin, Vec<u8>)>,
}

impl TrainBody {
    /// `train.take`: by hand, or from the entry that hears.
    pub(super) fn take(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, run: Id) -> Result<Answer, Refusal> {
        let (row, body) = self.run_row(cx, view, run)?;
        let (batch, state) = self.take_run(view, core, run, &row, body)?;
        let _ = cx;
        Ok(Answer { output: postcard::to_allocvec(&crate::forms::RunOutcome { run, state }).expect("encodes"), batch, ..Answer::default() })
    }

    /// The take of one run: its batch and the state it ends in. A run still running answers its state unchanged.
    fn take_run(&self, view: &dyn View, core: &dyn CoreCalls, run: Id, row: &Row, mut body: RunRow) -> Result<(Batch, RunState), Refusal> {
        let returned = match (&body.state, &body.runs_on) {
            (RunState::SentOut { key }, RunsOn::Outside { filler }) => self.poll_outside(core, *key, body.spec.unwrap_or(*key), filler)?,
            (RunState::Ordered { order }, RunsOn::Here) => self.outputs_here(view, core, *order)?,
            (RunState::Returned | RunState::Taken | RunState::CustodyFailed { .. }, _) => return Ok((Batch::new(), body.state)),
            _ => return refuse(words::WRONG_STATE, "only a started run is taken"),
        };
        let Some(returned) = returned else { return Ok((Batch::new(), body.state)) };
        let model = body.base.as_ref().map(|b| b.model.clone()).unwrap_or_default();
        let pin = CheckpointPin { model, files: returned.files.iter().map(|(p, _)| p.clone()).collect() };
        let custody = pure::checkpoint_well_formed(&pin).is_ok() && returned.files.iter().all(|(p, bytes)| pure::file_matches(p, bytes));
        if !custody {
            body.state = RunState::CustodyFailed { word: words::CUSTODY_FAILED };
            return Ok((self.put_run(row, run, &body), body.state));
        }
        let mut batch = Batch::new();
        for (file, bytes) in &returned.files {
            let hash = core.stage_blob(bytes)?;
            let key = beside_run(run, &[b"result/".as_slice(), file.name.as_bytes()].concat());
            let draft = Draft::in_form(key.clone(), kinds::RESULT, row.place, file).expect("a pin encodes");
            batch = batch.put(draft).use_blob(key, hash);
        }
        body.checkpoint = Some(pure::checkpoint_digest(&pin));
        body.state = RunState::Returned;
        Ok((batch.and(self.put_run(row, run, &body)), body.state))
    }

    /// Asks the service what became of the run; when it ended, fetches every file in stretches.
    fn poll_outside(&self, core: &dyn CoreCalls, key: Id, spec: Id, filler: &Name) -> Result<Option<Returned>, Refusal> {
        let ask = |op: Name, bytes: Vec<u8>| -> Result<Vec<u8>, Refusal> {
            match core.call_port(&PortCall::new(ports::COMPUTE, op.clone()).filled_by(filler.clone()), &bytes, None) {
                PortAnswer::Answered(bytes) => Ok(bytes),
                PortAnswer::Refused(refusal) => Err(refusal),
                other => refuse(words::ORDER_REFUSED, format!("{op}: {other:?}")),
            }
        };
        let state: ComputeState = decode(&ask(ports::COMPUTE_POLL, postcard::to_allocvec(&ComputeKey { key, spec }).expect("encodes"))?, "the service's state")?;
        let files = match state {
            ComputeState::Ended { files, measures } => {
                if !pure::measures_finite(&measures) {
                    return refuse(words::NOT_FINITE, "the service's measures are not finite");
                }
                files
            }
            ComputeState::Failed { word } => return refuse(words::ORDER_REFUSED, format!("the service ended the run: {word}")),
            _ => return Ok(None),
        };
        if files.len() > pure::CHECKPOINT_FILES_MAX {
            return refuse(words::TOO_LARGE, format!("a checkpoint pins at most {} files", pure::CHECKPOINT_FILES_MAX));
        }
        let mut out = Vec::new();
        for file in files {
            let mut bytes = Vec::new();
            // Fetched stretch by stretch up to the pinned length and one byte more: a longer file is a mismatch.
            while (bytes.len() as u64) <= file.bytes {
                let len = FETCH_STRETCH.min(file.bytes + 1 - bytes.len() as u64);
                let fetch = ComputeFetch { key, name: file.name.clone(), from: bytes.len() as u64, len };
                let got = ask(ports::COMPUTE_FETCH, postcard::to_allocvec(&fetch).expect("encodes"))?;
                if got.is_empty() {
                    break;
                }
                bytes.extend_from_slice(&got);
            }
            out.push((file, bytes));
        }
        Ok(Some(Returned { files: out }))
    }

    /// The outputs of a done order of `gpu-jobs`, each read from its large bytes and pinned by the hash its row
    /// names. An order not done yet answers nothing; one given up or cancelled ends the take refused.
    fn outputs_here(&self, view: &dyn View, core: &dyn CoreCalls, order: Id) -> Result<Option<Returned>, Refusal> {
        let mut prefix = order.to_stored().to_vec();
        prefix.push(b'/');
        let state = view.get(&RowKey::new(gpu_names::ORDER_STATE, prefix.clone())).and_then(|row| row.read_in_form::<OrderStateRow>().ok());
        match state.map(|s| s.state) {
            Some(gpu::OrderState::Done) => {}
            Some(gpu::OrderState::GivenUp { why }) => return refuse(words::ORDER_REFUSED, format!("the order was given up: {why}")),
            Some(gpu::OrderState::Cancelled) => return refuse(words::ORDER_REFUSED, "the order was cancelled"),
            _ => return Ok(None),
        }
        let mut files = Vec::new();
        for (key, row) in view.scan(&Name::new("gpu.output"), &prefix) {
            let Ok(output) = row.read_in_form::<gpu::OutputRow>() else { continue };
            let name = String::from_utf8_lossy(key.rsplit(|b| *b == b'/').next().unwrap_or_default()).into_owned();
            let at = RowKey::new(Name::new("gpu.output"), key);
            let bytes = core.read_blob(view, &at, &output.hash, ByteRange { from: 0, len: output.bytes })?;
            files.push((FilePin { name, bytes: output.bytes, hash: output.hash }, bytes));
        }
        Ok(Some(Returned { files }))
    }

    /// The entry that hears `gpu.order_state`: a run whose order changed is taken. It acknowledges every change it
    /// was told; a run it cannot take yet stays as it was and is taken by hand or at the next change.
    pub(super) fn heard_order(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, input: &[u8]) -> Result<Answer, Refusal> {
        let heard = HeardChanges::read(input)?;
        let mut batch = Batch::new();
        let runs: Vec<(Vec<u8>, Row)> = view.scan(&kinds::TABLE_RUN, &[]).into_iter().filter(|(_, row)| row.kind == kinds::RUN).collect();
        for change in &heard.changes {
            for (key, row) in &runs {
                let Some(run) = Id::from_stored(key) else { continue };
                let Ok(body) = row.read_in_form::<RunRow>() else { continue };
                let RunState::Ordered { order } = body.state else { continue };
                if change.key.key.starts_with(&order.to_stored()) {
                    if let Ok((taken, _)) = self.take_run(view, core, run, row, body) {
                        batch = batch.and(taken);
                    }
                }
            }
        }
        let _ = cx;
        Ok(Answer { output: Vec::new(), batch, ..Answer::default() })
    }
}
