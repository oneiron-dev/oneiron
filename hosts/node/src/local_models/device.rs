//! The device worker on the pool's supervisor thread: one confined process that keeps several models loaded, each
//! under a handle, and answers one `generate` at a time over its socket.
//!
//! What may be said and heard is [`pack_local_inference::device_talk`]'s to judge. Here it meets the socket, the clock
//! and the caller. A refusal, a cancel or an answer that failed leaves the worker as it stands. A stream that broke,
//! or a cancel that is not followed by the release, ends it: the next call starts another one.

use super::pool::{GenerateError, GpuLease, WorkerChannel, WorkerLauncher, map_start_refusal};
use crate::child::native::NativeLaunchSpec;
use crate::child::{CHILD_ENDED, CHILD_REVOKED};
use core_base::register::Refusal;
use pack_local_inference::device_talk::{CallReceipt, DeviceCall, Ended, InputEncoding, Talk};
use pack_local_inference::exl3_frame::{
    IncomingFrame, OutgoingFrame, SCHEMA_VERSION, decode_payload, refusal_code,
};
use pack_local_inference::slot_failure::{Unserved, unserved_answer};
use serde_json::{Value as JsonValue, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// One look at the socket: a caller who lets go is heard within it.
const LOOK: Duration = Duration::from_millis(20);
/// How long the worker may take to release a call the host cancelled.
const RELEASE_WITHIN: Duration = Duration::from_secs(5);

/// A model the device worker holds: the name an offer calls it by, and what it takes as input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceHandle {
    pub handle: String,
    pub encoding: InputEncoding,
}

/// What loads the handles into a worker that has just started.
pub type LoadHandles = Box<dyn FnMut(&mut DeviceWorker) -> Result<(), Refusal> + Send>;

/// Counters of the device worker, for host diagnostics and tests.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeviceStats {
    pub starts: u64,
    /// The receipt of the last call it answered.
    pub last_receipt: Option<CallReceipt>,
}

/// One call as the pool's thread is handed it.
pub(super) struct Asked {
    pub(super) call: DeviceCall,
    /// The end of the caller's time, when it gave one.
    pub(super) until: Option<Instant>,
    /// Whether the caller has let the call go.
    pub(super) let_go: Box<dyn Fn() -> bool + Send>,
}

impl Asked {
    /// The end of a call the host stops now: its caller let it go, or the caller's time or the worker's is spent.
    fn stopped(&self, step_ends: Instant) -> Option<Ended> {
        if (self.let_go)() {
            return Some(Ended::Cancelled);
        }
        let ends = self.until.map_or(step_ends, |until| until.min(step_ends));
        (Instant::now() >= ends).then(|| Ended::NotServed(unserved_answer(Unserved::TimeSpent)))
    }
}

/// A started device worker and its socket.
pub struct DeviceWorker {
    channel: Box<dyn WorkerChannel>,
    // Drop only after the channel has stopped the process, even on a failed load.
    _lease: Option<GpuLease>,
    last_used: Instant,
    epoch: Option<String>,
    last_id: u64,
    step: Duration,
}

/// Why a worker is not asked again: its channel failed, or a call ended with the stream out of step.
enum Lost {
    Channel(Refusal),
    Call(Ended),
}

impl From<Refusal> for Lost {
    fn from(refusal: Refusal) -> Lost {
        Lost::Channel(refusal)
    }
}

impl From<Unserved> for Lost {
    fn from(why: Unserved) -> Lost {
        Lost::Call(Ended::NotServed(unserved_answer(why)))
    }
}

impl DeviceWorker {
    fn start(
        launcher: &dyn WorkerLauncher,
        spec: &NativeLaunchSpec,
        lease: Option<GpuLease>,
    ) -> Result<DeviceWorker, Refusal> {
        let mut worker = DeviceWorker {
            channel: launcher.serve_device(spec)?,
            _lease: lease,
            last_used: Instant::now(),
            epoch: None,
            last_id: 0,
            step: spec.budget.step,
        };
        let hello = worker.ask("hello", json!({}), None)?;
        if hello.body["mode"] != "device" || hello.epoch.is_none() {
            return Err(gone("the worker did not greet as a device worker".into()));
        }
        worker.epoch = hello.epoch;
        Ok(worker)
    }

    /// One request that one frame of the same op answers (`model.load`), with a read-only `file` beside it where it
    /// has one.
    pub fn ask(
        &mut self,
        op: &str,
        body: JsonValue,
        file: Option<&[u8]>,
    ) -> Result<IncomingFrame, Refusal> {
        let request_id = self.next_id();
        let frame = OutgoingFrame {
            v: SCHEMA_VERSION,
            op,
            request_id,
            epoch: self.epoch.as_deref(),
            body,
        };
        let payload = serde_json::to_vec(&frame).map_err(|why| gone(format!("{op}: {why}")))?;
        match file {
            Some(bytes) => self.channel.send_frame_with_region(&payload, bytes)?,
            None => self.channel.send_frame(&payload)?,
        }
        let answer = decode_payload(&self.channel.recv_frame(self.step)?)
            .filter(|answer| answer.request_id == request_id)
            .filter(|answer| self.epoch.is_none() || answer.epoch == self.epoch)
            .ok_or_else(|| gone(format!("the answer to {op} does not read")))?;
        if answer.op != op {
            let code = refusal_code(&answer.body);
            return Err(gone(format!("{op} was answered {} {code}", answer.op)));
        }
        Ok(answer)
    }

    fn next_id(&mut self) -> u64 {
        self.last_id += 1;
        self.last_id
    }

    /// The next frame, when one comes within a look.
    fn next_frame(&mut self) -> Result<Option<Vec<u8>>, Refusal> {
        if !self.channel.frame_waits(LOOK)? {
            return Ok(None);
        }
        self.channel.recv_frame(self.step).map(Some)
    }

    /// Asks one call and hears it to its end.
    fn talk(&mut self, asked: &Asked) -> Result<Ended, Lost> {
        let id = self.next_id();
        let epoch = self.epoch.clone().unwrap_or_default();
        let mut talk = asked.call.talk(id, &epoch);
        self.channel
            .send_frame_with_region(&asked.call.frame(id, &epoch), asked.call.input())?;
        let mut step_ends = Instant::now() + self.step;
        loop {
            if let Some(ended) = asked.stopped(step_ends) {
                // The caller has this end whatever the worker does with the cancel.
                return match self.cancel(&mut talk) {
                    Ok(()) => Ok(ended),
                    Err(_) => Err(Lost::Call(ended)),
                };
            }
            let Some(payload) = self.next_frame()? else {
                continue;
            };
            if let Some(ended) = talk.hear(&payload)? {
                return Ok(ended);
            }
            step_ends = Instant::now() + self.step;
        }
    }

    /// Cancels the call on the socket it was asked on, and hears the worker release it.
    fn cancel(&mut self, talk: &mut Talk) -> Result<(), Lost> {
        self.channel.send_frame(&talk.cancel())?;
        let until = Instant::now() + RELEASE_WITHIN;
        while Instant::now() < until {
            if let Some(payload) = self.next_frame()?
                && talk.hear(&payload)?.is_some()
            {
                return Ok(());
            }
        }
        Err(Unserved::WorkerFailed.into())
    }
}

fn gone(why: String) -> Refusal {
    Refusal::new(CHILD_ENDED, why)
}

/// The place of the one device worker: empty until the first call, and after a worker was lost.
pub(super) struct Device {
    load: LoadHandles,
    worker: Option<DeviceWorker>,
    pool_epoch: Arc<AtomicU64>,
    pub(super) stats: DeviceStats,
}

impl Device {
    pub(super) fn new(load: LoadHandles, pool_epoch: Arc<AtomicU64>) -> Device {
        Device {
            load,
            pool_epoch,
            worker: None,
            stats: DeviceStats::default(),
        }
    }

    /// All handles share a single worker. The next call will start it and reload its handles.
    pub(super) fn evict(&mut self) -> bool {
        self.worker.take().is_some()
    }

    pub(super) fn loaded(&self) -> bool {
        self.worker.is_some()
    }

    pub(super) fn expired(&self, timeout: Option<Duration>, watch: bool) -> bool {
        self.worker.as_ref().is_some_and(|worker| {
            timeout.is_some_and(|limit| worker.last_used.elapsed() >= limit)
                || (watch && !worker.channel.is_alive())
        })
    }

    /// Serves one call by the standing worker, or by a new one with its handles loaded.
    pub(super) fn talk(
        &mut self,
        launcher: &dyn WorkerLauncher,
        spec: &NativeLaunchSpec,
        asked: &Asked,
        reserve: impl FnOnce() -> Result<Option<GpuLease>, Refusal>,
    ) -> Result<Ended, GenerateError> {
        // A call that is over before its turn is not sent.
        if let Some(ended) = asked.stopped(Instant::now() + spec.budget.step) {
            return Ok(ended);
        }
        let standing = self.worker.take();
        let mut worker = match standing.filter(|worker| worker.channel.is_alive()) {
            Some(worker) => worker,
            None => {
                let lease = reserve().map_err(map_start_refusal)?;
                self.start(launcher, spec, lease)
                    .map_err(map_start_refusal)?
            }
        };
        match worker.talk(asked) {
            Ok(ended) => {
                worker.last_used = Instant::now();
                self.worker = Some(worker);
                if let Ended::Answered(answered) = &ended {
                    self.stats.last_receipt = Some(answered.receipt.clone());
                }
                Ok(ended)
            }
            Err(Lost::Call(ended)) => Ok(ended),
            Err(Lost::Channel(refusal)) if refusal.word == CHILD_REVOKED => {
                Err(GenerateError::Revoked(refusal))
            }
            Err(Lost::Channel(_)) => Ok(Ended::NotServed(unserved_answer(Unserved::WorkerFailed))),
        }
    }

    fn start(
        &mut self,
        launcher: &dyn WorkerLauncher,
        spec: &NativeLaunchSpec,
        lease: Option<GpuLease>,
    ) -> Result<DeviceWorker, Refusal> {
        let mut worker = DeviceWorker::start(launcher, spec, lease)?;
        self.stats.starts += 1;
        (self.load)(&mut worker)?;
        self.pool_epoch.fetch_add(1, Ordering::Relaxed);
        Ok(worker)
    }
}
