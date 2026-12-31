//! What only a host and the four entries share: the answer of a call, the ports of a host and its clock. They stood in
//! `types.rs` until the Gate was cut in three. The read side (`core-gate-read`) is handed its times and reaches no port, and it
//! never answers a host, so these stay in the crate of the entries.

use crate::types::{HeldId, Receipt, Times};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_decls::setting::Value;
use core_pack_api::ContentHash;
use core_pack_api::runner::{
    ImportAnswer, RunnerDrop, RunnerInstance, RunnerResume, RunnerStart, RunnerStep,
};
use core_secret::custody::{NoRecipient, NoSandbox, RevealRecipient, Sandbox};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub mod model_channel;
pub mod named;
pub mod peer_fetch;

pub use core_checkin::port::{
    DecisionModel, TypedAnswer, TypedQuestion, labels as decision_labels,
};
pub use peer_fetch::{
    AddressedWire, PeerFetchPort, PeerReadOutcome, PeerReadRequest, PeerReadResponse,
    PresentedWire, ServedWire, ShownWire, SourceWire, SourcesWire,
};

/// What a host gets back from `call`.
#[derive(Clone, Debug)]
pub enum CallAnswer {
    /// The act was applied; its output and its receipt.
    Done { output: Vec<u8>, receipt: Receipt },
    /// The act waits for an ask (the held act and its ask are rows).
    Held { held: HeldId, receipt: Receipt },
    /// The act was refused; the refusal's receipt, when one could be written.
    Refused {
        refusal: Refusal,
        receipt: Option<Receipt>,
    },
}

/// The clock port: read again inside a commit to stamp its rows.
pub trait Clock {
    fn now(&self) -> Times;
}

/// The steady clock port: it measures a step (a hook's length) and names no moment. A host fills it with a clock
/// that never goes back; the two stamps of [`Clock`] are moments, and no length is made from two of them.
pub trait SteadyClock {
    /// Microseconds since a point of the host's own choosing; never less than an earlier answer.
    fn micros(&self) -> u64;
}

/// The local runner of the runner port (need G23, run J1; the forms are `core_pack_api::runner`): the host's
/// in-program backend, which runs a guest one step at a time in an interpreter compiled into the host. The Gate
/// fills the port with it: it checks the calling act, the instance, the step, the staged code and the imports on
/// every step BEFORE it hands the runner anything, and hands each import back to the act that started the guest.
/// `act` is the Gate's binding of that act (caller, pack, pin, place and try): opaque to the runner, which only
/// compares it. It can NOT reach a row, a verb or a port: it is handed code, input and answers, and answers steps.
/// A step's bounds (fuel, time) are the host's: set when it makes the runner, or read from this machine's Settings
/// ([`LocalRunner::read_bounds`]).
pub trait LocalRunner: Send {
    /// Before every call of the port: `in_force` gives the value a Setting has on this machine now (`None`: no such
    /// key is declared), so a bound the Owner changes holds from the next step on. By default nothing is read.
    fn read_bounds(&mut self, _in_force: &dyn Fn(&Name) -> Option<Value>) {}
    /// Hands the host's step-profile handle for the current outer call (`None` when profiling is
    /// off or once the call ends). By default ignored.
    fn observe_steps(&mut self, _steps: Option<core_rows::time::StepHandle>) {}
    /// Authoritative host readiness proof status for `FENCE_IN_PROGRAM` (`None` when this runner
    /// carries no host probe, preserving the caller context).
    fn host_in_program_proved(&self) -> Option<bool> {
        None
    }
    /// The first step of a guest of `code` (the bytes `start.guest` names, which the act staged) under `instance`.
    fn start(
        &mut self,
        act: [u8; 32],
        instance: RunnerInstance,
        start: &RunnerStart,
        code: &[u8],
    ) -> RunnerStep;
    /// The next step of the act's guest, with the answer to the import it waits on.
    fn resume(&mut self, act: [u8; 32], resume: &RunnerResume) -> RunnerStep;
    /// Ends the act's guest; another act's instance and one that is gone are left as they are.
    fn drop_guest(&mut self, act: [u8; 32], drop: &RunnerDrop);
}

/// A host-filled operation inside the vault: bytes in, bytes out or a `Refusal`, never held.
/// It reaches no row, verb, port, key or network and keeps nothing of a request after answering.
/// Any code other than the engine's own runs behind the host's fence or the tool returns a
/// failure status. Never use a weaker fence or run unfenced.
pub trait LocalPort: Send + Sync {
    fn call(&self, operation: &Name, request: &[u8]) -> Result<Vec<u8>, Refusal>;
}

/// What the Gate asks of an organ, one message of its pipe (need G32; DESIGN.md 4.6). The Gate
/// makes every field from the act it judged: an organ is never handed an actor, a Grant, a
/// check-in or a place.
///
/// ```text
/// let start = OrganRequest::Start { verb: verb.name.clone(), args: frame.args };
/// let reply = host.call(build, grant, &start)?;
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OrganRequest {
    /// A new call of the organ's verb `verb` with the act's arguments. An organ that still waits
    /// on an answer of an earlier call is not asked: that call was left, and its child is ended.
    Start {
        verb: Name,
        #[serde(with = "core_rows::form::bytes")]
        args: Vec<u8>,
    },
    /// The answer to the nested act the organ asked for at `step`.
    Resume { step: u64, answer: ImportAnswer },
}

/// What an organ says to one [`OrganRequest`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OrganReply {
    /// The verb's output: the call is over.
    Done {
        #[serde(with = "core_rows::form::bytes")]
        output: Vec<u8>,
    },
    /// The organ asks for a nested act of `verb` with `args`, and waits for its answer under
    /// `step`. Its steps of one call rise, and stay at or below [`ORGAN_STEP_CEILING`].
    CallVerb {
        step: u64,
        verb: Name,
        #[serde(with = "core_rows::form::bytes")]
        args: Vec<u8>,
    },
    /// The organ refuses the call with a word and a plain sentence: the call is over.
    Refused { word: Name, why: String },
}

/// The highest step one call of an organ's verb may ask a nested act under.
pub const ORGAN_STEP_CEILING: u64 = 1024;

/// The organ host (need G32): the host's port that runs the pinned build of an organ as a process
/// of its own behind the host's fence, and carries the Gate's messages to it. `grant` is the Grant
/// the Gate proved for the act (never a value of the organ's): the host keeps one child for each
/// build under each Grant, so two Grants never share a child. It can NOT reach a row, a verb or a
/// port: an organ asks the Gate for a nested act through its reply, and the Gate judges it.
pub trait OrganHost: Send + Sync {
    /// Whether this host declared the build `build`. A pack whose build it lacks does not run here.
    fn has_build(&self, build: &ContentHash) -> bool;
    /// One message to the child of `build` under `grant`, and its one reply. A [`OrganRequest::Start`]
    /// starts the child when none lives; a refusal ends the child.
    fn call(
        &self,
        build: ContentHash,
        grant: Id,
        request: &OrganRequest,
    ) -> Result<OrganReply, Refusal>;
    /// The Grant `grant` was taken back: every child under it is ended before this returns, and none
    /// starts under it again.
    fn revoke_grant(&self, grant: Id);
    /// The pack that pins `build` is switched off or removed: every child of the build is ended.
    fn stop_build(&self, build: ContentHash);
}

/// Host-supplied rules, readable on the open Gate without exposing the host's ports.
#[derive(Default)]
pub struct ScheduleRules {
    pub known_zones: core_schedule::KnownZones,
}

/// The ports the core works without (DESIGN.md 4.3 item 14; step 2, 5.2 R14), each with a
/// working empty state.
#[derive(Default)]
pub struct Ports {
    pub schedule: ScheduleRules,
    pub clock: Option<Arc<dyn Clock + Send + Sync>>,
    /// The model that says sure or unsure (empty: unsure, so it asks).
    pub sure_model: Option<Arc<dyn core_checkin::port::DecisionModel + Send + Sync>>,
    /// The notifier (empty: a host lists the asks).
    pub notifier: Option<Arc<dyn core_checkin::port::Notifier + Send + Sync>>,
    /// The embedder (empty: no vectors).
    pub embedder: Option<Arc<dyn core_memory::index::Embedder + Send + Sync>>,
    /// The ports through which an effect leaves the vault's machines, by declared name (empty:
    /// a verb that needs one is reported as not available here).
    pub outside:
        std::collections::BTreeMap<Name, Arc<dyn crate::effect::OutsidePort + Send + Sync>>,
    /// The path between machines (empty: nothing travels; one driver in memory ships with the
    /// bare host).
    pub path: Option<Box<dyn core_replica::path::Port + Send>>,
    /// Where a lend's bytes go: the sandbox, or the writer of the file, the lend names (empty: Secret's
    /// `NoSandbox`, so every lend is refused `secret.no_sandbox`).
    pub sandbox: Option<Box<dyn Sandbox + Send>>,
    /// Where a reveal's bytes go: the port of the person or the model the reveal names (empty: Secret's
    /// `NoRecipient`, so every reveal is refused `secret.no_recipient`).
    pub reveal_recipient: Option<Box<dyn RevealRecipient + Send>>,
    /// The clock that measures a step (empty: a length reads "not measured: not supported here").
    pub steady: Option<Arc<dyn SteadyClock + Send + Sync>>,
    /// The step profile's observer (row step-profile-of-notes-find-and-create), beside the steady clock and reading it
    /// alone ([`Ports::observe_steps`]). Empty, or switched off ([`core_rows::time::StepObserver::switch`]): the Gate
    /// takes no handle and makes not one reading of the clock for a profile.
    pub steps: Option<Arc<core_rows::time::StepObserver>>,
    /// The runner of guests (need G23; empty: every call of `core_pack_api::runner::PORT` is refused, no guest runs).
    pub runner: Option<Box<dyn LocalRunner>>,
    /// Local tools, addressed only by operations explicitly marked as host-filled.
    pub local: std::collections::BTreeMap<Name, Arc<dyn LocalPort>>,
    /// The trusted issuer of named sends ([`named::Issuer`]), the host's own callback: it names
    /// its read, is handed that read verified with the facts the Gate trusts of the request and its
    /// usage, and answers with the scope it authorizes, the amount to reserve in Line's units and
    /// its evidence, or a refusal. Empty: no named send is authorized, and nothing stands in for
    /// it: no implicit permit, no reader, no other sender.
    pub named_issuer: Option<Arc<dyn named::Issuer + Send + Sync>>,
    /// Who may write a line's one book, from outside every copy of the vault
    /// ([`crate::switch::Authority`]). Empty: a line under a switch holds and sends nothing here,
    /// and a line no switch is about is as it was.
    pub book_authority: Option<Arc<dyn crate::switch::Authority + Send + Sync>>,
    /// Immutable host registry of trusted model channel links ([`model_channel::Registry`]).
    /// Empty by default: no model operation resolves or dispatches without explicit host wiring.
    pub model_channels: model_channel::Registry,
    /// On-demand read and search forwarding port for shallow copies ([`PeerFetchPort`]).
    /// Empty by default (offline / standalone).
    pub peer_fetch: Option<Arc<dyn PeerFetchPort + Send + Sync>>,
    /// The organ host (need G32; empty: the verbs of a pack whose body is an organ are reported as
    /// not available here, and no organ starts).
    pub organ_host: Option<Arc<dyn OrganHost>>,
}

impl std::ops::Deref for Ports {
    type Target = ScheduleRules;

    fn deref(&self) -> &Self::Target {
        &self.schedule
    }
}

impl std::ops::DerefMut for Ports {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.schedule
    }
}

impl Ports {
    /// Binds what this host runs a pack's body with to a new or rebuilt table of verbs: its runner
    /// of guests and its organ host. A catalogue rebuild replaces the whole table, not these ports.
    pub(crate) fn attach_bodies(&self, verbs: &crate::verbs::VerbTable) {
        if self.runner.is_some() {
            verbs.attach_runner();
        }
        if let Some(organs) = &self.organ_host {
            verbs.attach_organ_host(&|build| organs.has_build(build));
        }
    }

    /// Supply this machine's civil time rules. By default no zone is known.
    pub fn with_known_zones(mut self, zones: core_schedule::KnownZones) -> Self {
        self.known_zones = zones;
        self
    }

    /// Hands `f` the sandbox of this machine: the host's, or the empty state that refuses every lend.
    pub fn with_sandbox<T>(&mut self, f: impl FnOnce(&mut dyn Sandbox) -> T) -> T {
        match self.sandbox.as_deref_mut() {
            Some(sandbox) => f(sandbox),
            None => f(&mut NoSandbox),
        }
    }

    /// Hands `f` the recipient of a reveal on this machine: the host's, or the empty state that refuses every reveal.
    pub fn with_reveal_recipient<T>(&mut self, f: impl FnOnce(&mut dyn RevealRecipient) -> T) -> T {
        match self.reveal_recipient.as_deref_mut() {
            Some(recipient) => f(recipient),
            None => f(&mut NoRecipient),
        }
    }

    /// The steady clock's reading now, when the host filled one.
    pub fn steady_micros(&self) -> Option<u64> {
        self.steady.as_ref().map(|clock| clock.micros())
    }

    /// The steady clock the host filled, for the crates below the Gate, which cannot name [`SteadyClock`].
    pub(crate) fn step_clock(&self) -> Option<core_rows::time::StepClock> {
        let steady = self.steady.clone()?;
        Some(Arc::new(move || steady.micros()))
    }

    /// Fills the step profile's observer over the steady clock the host filled: every mark of a step is a reading of
    /// that clock, in its microseconds. A host that filled no steady clock gets no observer.
    pub fn observe_steps(&mut self) {
        self.observe_steps_and_heap(None);
    }

    /// [`Ports::observe_steps`], with the host's count of the bytes live on its heap: each phase of a start and a
    /// stop then says by how much the heap grew while it ran.
    pub fn observe_steps_and_heap(&mut self, heap: Option<fn() -> u64>) {
        self.steps = self.step_clock().map(|clock| {
            let observer = core_rows::time::StepObserver::new(clock);
            Arc::new(match heap {
                Some(heap) => observer.counting_heap(heap),
                None => observer,
            })
        });
    }

    /// The phase `name` of a start begins now, for the step profile ([`core_rows::time::StepObserver::phase`]).
    pub fn phase(&self, name: &'static str) {
        if let Some(steps) = &self.steps {
            steps.phase(name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_base::fingerprint::{Id, Purpose};
    use core_secret::SecretId;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct Steps(AtomicU64);
    impl SteadyClock for Steps {
        fn micros(&self) -> u64 {
            self.0.fetch_add(250, Ordering::Relaxed)
        }
    }

    struct Kept(Vec<u8>);
    impl RevealRecipient for Kept {
        fn take_revealed_bytes(
            &mut self,
            _secret: SecretId,
            _version: u32,
            bytes: &[u8],
        ) -> Result<(), Refusal> {
            self.0 = bytes.to_vec();
            Ok(())
        }
    }

    /// A door: a host that fills none of the three ports still opens a working Gate. A reveal is refused with
    /// Secret's own word, and a step's length reads "not measured", never a made-up number.
    #[test]
    fn a_host_that_fills_no_port_gets_secrets_refusal_and_a_length_that_is_not_measured() {
        let mut ports = Ports::default();
        let secret = SecretId(Id::of(Purpose::new("test.gate.host"), &[b"a secret"]));
        let refused = ports
            .with_reveal_recipient(|r| r.take_revealed_bytes(secret, 1, b"bytes"))
            .expect_err("no recipient, no reveal");
        assert_eq!(refused.word, core_secret::words::NO_RECIPIENT);
        assert_eq!(ports.steady_micros(), None);
    }

    /// A door: what the host fills is what the Gate hands on. The recipient the host gave takes the bytes, and a
    /// step is measured by the host's steady clock.
    #[test]
    fn the_ports_a_host_fills_take_the_bytes_and_measure_the_step() {
        let mut ports = Ports {
            reveal_recipient: Some(Box::new(Kept(Vec::new()))),
            steady: Some(Arc::new(Steps(AtomicU64::new(1_000)))),
            ..Ports::default()
        };
        let secret = SecretId(Id::of(Purpose::new("test.gate.host"), &[b"a secret"]));
        ports
            .with_reveal_recipient(|r| r.take_revealed_bytes(secret, 1, b"bytes"))
            .expect("the host's recipient takes the bytes");
        assert_eq!(ports.steady_micros(), Some(1_000));
        assert_eq!(ports.steady_micros(), Some(1_250));
    }
}
