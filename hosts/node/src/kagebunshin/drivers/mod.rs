//! Harness drivers: one trait for every harness a fork runs on, and a registry that picks one for a tuple.
//!
//! A driver is asked to `probe` its harness, `open_or_resume` a session (a native thread, or a resident transcript),
//! `submit_turn` with a watcher that receives its incremental events (and is its heartbeat and its stop switch),
//! hand over buffered events (`stream_events`), `park` an idle session and `cancel` a run. Each declares its
//! [`Capabilities`], including the [`ContextDelivery`] table.

pub mod antigravity;
pub mod claude_code;
pub mod codex;
pub mod raw_api;
pub mod stdio_rpc;

use super::process::{CancelToken, GroupHandle, RunWatch};
use super::{ContextDelivery, ForkArchetype, HarnessKind, ModelHarnessTuple};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::Ordering;

pub const WORD_TURN_FAILED: &str = "wood_clone.turn_failed";
pub const WORD_REFUSED: &str = "wood_clone.model_refused";
pub const WORD_RATE_LIMITED: &str = "wood_clone.model_rate_limited";
pub const WORD_POLICY_STOP: &str = "kagebunshin.policy_stop";
pub const WORD_NO_HARNESS: &str = "wood_clone.no_cli_for_model";
pub const WORD_STOPPED: &str = "kagebunshin.stopped";
pub const WORD_WRONG_MODEL: &str = "kagebunshin.another_model_answered";

/// One turn asked of a driver.
#[derive(Clone, Debug)]
pub struct TurnRequest {
    pub run_id: String,
    pub archetype: ForkArchetype,
    pub tuple: ModelHarnessTuple,
    pub prompt: String,
    pub workdir: PathBuf,
    /// The native thread to resume (W1/W2); `None` opens a fresh one (W3).
    pub native_ref: Option<String>,
    /// Extra environment, set explicitly on the harness process.
    pub env: Vec<(String, String)>,
    /// Shadow Clone nesting depth (0 for a fork the supervisor started).
    pub depth: u32,
    pub cancel: CancelToken,
}

impl TurnRequest {
    pub fn read_only(&self) -> bool {
        self.archetype.read_only()
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Acquire)
    }
}

/// What a turn says as it runs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TurnEvent {
    Started { pid: u32, pgid: i32 },
    Text { text: String },
    Reasoning { text: String },
    ToolCall { name: String, args: Value },
    ShadowSettled { child: String, takeaway: String },
    Usage { usage: Value },
    NativeRef { native_ref: String },
    Raw { line: String },
}

/// How a turn ended.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "end", rename_all = "snake_case")]
pub enum TurnOutcome {
    Report {
        text: String,
        served_model: String,
        native_ref: Option<String>,
        usage: Value,
    },
    Failed {
        word: String,
        why: String,
    },
    Cancelled,
}

impl TurnOutcome {
    pub fn failed(word: &str, why: impl Into<String>) -> Self {
        Self::Failed {
            word: word.into(),
            why: why.into(),
        }
    }

    /// A failure whose word is read from its text (refusal, rate limit, or a plain failure).
    pub fn classified(why: impl Into<String>, stop: Option<&str>) -> Self {
        let why = why.into();
        Self::failed(classify_failure(&why, stop), why)
    }

    pub fn word(&self) -> Option<&str> {
        match self {
            Self::Failed { word, .. } => Some(word),
            Self::Cancelled => Some(WORD_STOPPED),
            Self::Report { .. } => None,
        }
    }

    /// A limit the fork may wait out (parked on a durable wait) rather than fail.
    pub fn is_rate_limited(&self) -> bool {
        self.word() == Some(WORD_RATE_LIMITED)
    }
}

/// The failure word for a harness's text. Substring tests stand for the Python adapter's regexes; they pick the word
/// and gate no retry.
pub fn classify_failure(why: &str, stop: Option<&str>) -> &'static str {
    let low = why.to_ascii_lowercase();
    let refused = matches!(stop, Some("refusal" | "content_filter"))
        || [
            "safeguards flagged",
            "legal/aup",
            "usage polic",
            "content policy",
            "content-policy",
            "cyber policy",
            "cyber-policy",
            "invalid_prompt",
        ]
        .iter()
        .any(|s| low.contains(s));
    let limited = [
        "429",
        "529",
        "rate limit",
        "rate-limit",
        "rate_limit",
        "usage limit",
        "usage-limit",
        "limit reached",
        "quota",
        "overloaded",
        "model_cooldown",
        "at capacity",
        "resource_exhausted",
    ]
    .iter()
    .any(|s| low.contains(s))
        || (low.contains("hit your") && low.contains("limit"));
    if refused {
        WORD_REFUSED
    } else if limited {
        WORD_RATE_LIMITED
    } else {
        WORD_TURN_FAILED
    }
}

/// A session a driver opened or resumed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionRef {
    pub harness: HarnessKind,
    /// The harness instance (binary, login, account) it runs on.
    pub instance: String,
    pub native_ref: Option<String>,
    pub resumed: bool,
}

/// What a probe found.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProbeReport {
    pub harness: HarnessKind,
    pub instance: String,
    pub ready: bool,
    pub detail: String,
}

/// What parking released.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParkReceipt {
    pub native_ref: Option<String>,
    pub released_process: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capabilities {
    pub harness: HarnessKind,
    pub delivery: ContextDelivery,
    pub streaming: bool,
    pub resume: bool,
    pub park: bool,
    pub cancel_mid_turn: bool,
    /// The harness can be held to read-only (a Shadow Clone's sandbox).
    pub read_only_sandbox: bool,
}

impl Capabilities {
    pub fn of(harness: HarnessKind) -> Self {
        let delivery = ContextDelivery::of(harness);
        Self {
            harness,
            delivery,
            streaming: true,
            resume: delivery.resume,
            park: delivery.resume,
            cancel_mid_turn: true,
            read_only_sandbox: matches!(harness, HarnessKind::Codex | HarnessKind::RawApiCpa | HarnessKind::OneironNative),
        }
    }
}

/// A driver's error outside a turn (a turn's own failure is a [`TurnOutcome::Failed`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DriverError {
    pub word: String,
    pub why: String,
}

impl DriverError {
    pub fn new(word: &str, why: impl Into<String>) -> Self {
        Self {
            word: word.into(),
            why: why.into(),
        }
    }
}

impl std::fmt::Display for DriverError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.word, self.why)
    }
}

/// The watcher of a turn: its events, its heartbeat (`tick`) and its stop switch.
pub trait TurnObserver {
    fn event(&mut self, event: TurnEvent);
    fn tick(&mut self) {}
    fn cancelled(&self) -> bool {
        false
    }
}

/// A watcher that keeps every event: for tests and for one-shot turns.
#[derive(Default)]
pub struct Collect {
    pub events: Vec<TurnEvent>,
    pub ticks: usize,
    pub cancel: Option<CancelToken>,
}

impl TurnObserver for Collect {
    fn event(&mut self, event: TurnEvent) {
        self.events.push(event);
    }
    fn tick(&mut self) {
        self.ticks += 1;
    }
    fn cancelled(&self) -> bool {
        self.cancel.as_ref().is_some_and(|c| c.load(Ordering::Acquire))
    }
}

/// Bridges a group run's watch to a turn observer, parsing each stdout line into events with `parse_line`.
pub(crate) struct Bridge<'a, F: FnMut(&str) -> Vec<TurnEvent>> {
    pub obs: &'a mut dyn TurnObserver,
    pub cancel: CancelToken,
    pub parse_line: F,
    pub buffered: Vec<TurnEvent>,
}

impl<F: FnMut(&str) -> Vec<TurnEvent>> RunWatch for Bridge<'_, F> {
    fn started(&mut self, group: GroupHandle) {
        let e = TurnEvent::Started {
            pid: group.pid,
            pgid: group.pgid,
        };
        self.buffered.push(e.clone());
        self.obs.event(e);
    }
    fn line(&mut self, line: &str) {
        for e in (self.parse_line)(line) {
            self.buffered.push(e.clone());
            self.obs.event(e);
        }
    }
    fn tick(&mut self) {
        self.obs.tick();
    }
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Acquire) || self.obs.cancelled()
    }
}

/// One harness, driven natively.
pub trait HarnessDriver: Send {
    fn kind(&self) -> HarnessKind;
    fn capabilities(&self) -> Capabilities {
        Capabilities::of(self.kind())
    }
    fn probe(&mut self) -> Result<ProbeReport, DriverError>;
    fn open_or_resume(&mut self, req: &TurnRequest) -> Result<SessionRef, DriverError>;
    fn submit_turn(
        &mut self,
        session: &SessionRef,
        req: &TurnRequest,
        obs: &mut dyn TurnObserver,
    ) -> TurnOutcome;
    /// The events buffered since the last call (the incremental stream, for a supervisor that did not watch).
    fn stream_events(&mut self) -> Vec<TurnEvent>;
    fn park(&mut self, session: &SessionRef) -> Result<ParkReceipt, DriverError>;
    /// Cancel a run of this driver that is not inside `submit_turn` right now (an open ACP prompt, a parked
    /// session). A run inside `submit_turn` is stopped by its request's cancel token.
    fn cancel(&mut self, run_id: &str) -> Result<bool, DriverError>;
}

/// Makes a fresh driver for a harness kind (each turn runs on its own driver, on its own thread).
pub type DriverFactory = dyn Fn(HarnessKind) -> Option<Box<dyn HarnessDriver>> + Send + Sync;

/// The drivers a host carries, by kind.
#[derive(Default)]
pub struct DriverRegistry {
    drivers: BTreeMap<HarnessKind, Box<dyn HarnessDriver>>,
}

impl DriverRegistry {
    pub fn register(&mut self, driver: Box<dyn HarnessDriver>) -> Option<Box<dyn HarnessDriver>> {
        self.drivers.insert(driver.kind(), driver)
    }

    pub fn kinds(&self) -> Vec<HarnessKind> {
        self.drivers.keys().copied().collect()
    }

    pub fn get_mut(&mut self, kind: HarnessKind) -> Option<&mut (dyn HarnessDriver + 'static)> {
        self.drivers.get_mut(&kind).map(|d| d.as_mut())
    }

    /// The driver for a tuple: its harness, or none.
    pub fn select(&mut self, tuple: &ModelHarnessTuple) -> Option<&mut (dyn HarnessDriver + 'static)> {
        self.get_mut(tuple.harness)
    }

    /// Probe every driver.
    pub fn probe_all(&mut self) -> Vec<Result<ProbeReport, DriverError>> {
        self.drivers.values_mut().map(|d| d.probe()).collect()
    }
}

/// Run one turn on a driver: open or resume, then submit.
pub fn run_turn(driver: &mut dyn HarnessDriver, req: &TurnRequest, obs: &mut dyn TurnObserver) -> TurnOutcome {
    match driver.open_or_resume(req) {
        Ok(session) => driver.submit_turn(&session, req, obs),
        Err(e) => TurnOutcome::failed(&e.word, e.why),
    }
}

/// The text of the last line that reads as JSON, scanning back from the end.
pub(crate) fn last_json(lines: &[String]) -> Option<Value> {
    lines
        .iter()
        .rev()
        .find_map(|l| serde_json::from_str::<Value>(l.trim()).ok().filter(Value::is_object))
}

/// Which binary a driver runs: a path, or a name on `PATH`.
pub(crate) fn resolve_bin(bin: &str) -> Option<PathBuf> {
    let path = PathBuf::from(bin);
    if bin.contains('/') {
        return path.is_file().then_some(path);
    }
    std::env::var_os("PATH")?
        .to_string_lossy()
        .split(':')
        .map(|dir| PathBuf::from(dir).join(bin))
        .find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failures_classify_into_refusal_limit_and_plain() {
        assert_eq!(classify_failure("Usage Policy violation", None), WORD_REFUSED);
        assert_eq!(classify_failure("ok", Some("content_filter")), WORD_REFUSED);
        assert_eq!(classify_failure("HTTP 429 Too Many", None), WORD_RATE_LIMITED);
        assert_eq!(classify_failure("You've hit your session limit", None), WORD_RATE_LIMITED);
        assert_eq!(classify_failure("segfault", None), WORD_TURN_FAILED);
        assert!(TurnOutcome::classified("overloaded", None).is_rate_limited());
        assert_eq!(TurnOutcome::Cancelled.word(), Some(WORD_STOPPED));
    }

    #[test]
    fn capabilities_and_last_json() {
        assert!(Capabilities::of(HarnessKind::Codex).read_only_sandbox);
        assert!(!Capabilities::of(HarnessKind::RawApiCpa).resume);
        let lines = vec!["noise".into(), r#"{"result":"a"}"#.into(), "trailer".into()];
        assert_eq!(last_json(&lines).unwrap()["result"], "a");
        assert!(resolve_bin("sh").is_some());
        assert!(resolve_bin("/definitely/not/here").is_none());
    }
}
