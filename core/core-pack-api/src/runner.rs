//! The core's runner port (need G23): the one port by which a guest (code that is not the engine's own: a program an
//! agent wrote, an app's handler, a sandboxed body) runs behind a fence, step by step, for the act that started it.
//!
//! The port is [`PORT`] (`gate.sandbox_runner`), with three operations, each inside the vault's machines:
//! [`START`] takes a [`RunnerStart`], [`RESUME`] takes a [`RunnerResume`], both answer a [`RunnerStep`]; [`DROP`]
//! takes a [`RunnerDrop`] and answers empty bytes. A pack calls them as every port operation, with
//! [`crate::CoreCalls::call_port`] and `PortCall::new(runner::PORT, runner::START)`, its verb listing the line in
//! `ports`. The Gate fills them itself, with the host's local runner (run J1): the interpreters compiled into the
//! host ([`InProgramFence`], each handed in under the name of the fence it is, a pack's interpreter among them). A
//! call that names a filler is refused (no pack runs a guest), and so is every call on a host that has no runner.
//! [`port_decl`] is the core's declaration of the port, and the Gate offers exactly it.
//!
//! What the forms can NOT reach, for every operation: a guest has no way out but its imports, and every import comes
//! back to the act that started the guest ([`RunnerStep::Import`]), never to a runner, which judges no effect and
//! calls no verb for the guest. A step is not an act of its own: the Gate binds each instance to the act that
//! started it (its caller, pack, pin, place and try) and checks that binding on every step, so another act's START,
//! RESUME or DROP reaches no guest. An instance lives in memory only: a reopen of the vault ends every instance, and
//! the caller journals the answers it gave, never an instance.
//!
//! No guest outlives the run of the body that started it: the Gate ends every guest the body left waiting when it
//! returns. A re-run of the caller (its body runs again after a hold or a refusal) REPLAYS its guest: START with the
//! same request starts a new guest under a NEW instance (an old instance, kept or journalled, reaches nothing), and
//! each import is asked again at the same step. The Gate keeps, per START, the digest of the import FIRST asked at
//! each step (never an answer) until the act's commit has landed; an act that ends refused or held keeps them. A
//! re-run's RESUME hands the guest the answer THIS run gives (a `DoneNotAtHand`, a refusal, bytes of a read that
//! changed during the hold): bytes the Gate withholds today never reach a guest. An import that is not the one first
//! asked at its step ends the guest ([`REPLAY_DIVERGED`]) before the caller answers it, and so does a re-run's START
//! with another request. A RESUME answers one import by its instance and step: any other is refused [`STEP_NOT_WAITING`].
//!
//! THE LIMITS of that guard, today: the digests are memory of the open Gate, within its bounds (the Gate's
//! `MAX_RUNNER_SLOTS` and `MAX_RUNNER_STEPS`). Past a bound the oldest START is forgotten and its re-run's START
//! answers `Trapped` with [`REPLAY_DIVERGED`]; after a REOPEN of the vault nothing is kept, so a re-run after a reopen
//! replays with no check of what its guest asked before (an act whose guest asks an effect should end, not wait, when
//! its replay must be checked across a reopen).
//!
//! No privileged default: the core names no interpreter and runs no guest by itself; a host that hands the Gate no
//! runner refuses every call of the port, and a fence no interpreter of the host is runs nothing (never a weaker
//! one in its place).
//!
//! Every form is a stored form with names, read only through the strict reader (`read`, `None` for any other
//! bytes, an unknown variant among them) and written with `encode`.

use crate::declaration::{ContentHash, PortDecl, PortOperation, Reach};
use crate::{AnswerNotAtHand, HeldAct, InnerCall};
use core_base::register::Name;
use core_decls::setting::Value;
use core_rows::form;
use serde::{Deserialize, Serialize};
use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

// The Gate runs the body, its local runner and synchronous imports on the same thread.
// Keep this live bound out of stored forms (in particular the replay digest of START).
thread_local! {
    static DEADLINE: Cell<Option<Instant>> = const { Cell::new(None) };
    // Beside the answer of a step and never in it: a `RunnerStep` keeps its stored form.
    static TRAP_TEXT: Cell<Option<TrapText>> = const { Cell::new(None) };
    // Beside a START and never in it: a `RunnerStart` keeps its stored form, and a replay its digest.
    static RUN_VALUES: Cell<Option<RunValues>> = const { Cell::new(None) };
    // Beside a START and never in it: the guest origin (fail-closed as Foreign when absent).
    static GUEST_ORIGIN: Cell<Option<GuestOrigin>> = const { Cell::new(None) };
    // Beside a START: whether the host readiness probe proved the in-program fence.
    static IN_PROGRAM_PROVED: Cell<bool> = const { Cell::new(false) };
    // Active fence load context for the START currently executing on this thread.
    static FENCE_LOAD_CONTEXT: RefCell<Option<OwnedFenceLoadContext>> =
        const { RefCell::new(None) };
    // Only an active `with_manifest` can receive a record, never the next caller on this thread.
    static MANIFEST: RefCell<Option<ManifestCapture>> = const { RefCell::new(None) };
}

struct RestoreDeadline(Option<Instant>);

impl Drop for RestoreDeadline {
    fn drop(&mut self) {
        DEADLINE.set(self.0);
    }
}

/// Budget a whole execution. Nested programs can only shorten the enclosing deadline.
/// Restore the previous scope on every exit, including an unwind.
pub fn with_run_deadline<T>(milliseconds: u64, run: impl FnOnce() -> T) -> T {
    let requested = Instant::now().checked_add(Duration::from_millis(milliseconds));
    let until = run_deadline().into_iter().chain(requested).min();
    let _restore = RestoreDeadline(DEADLINE.replace(until));
    run()
}

/// Absolute end of this execution, if any. An ordinary host call has no such bound.
pub fn run_deadline() -> Option<Instant> {
    DEADLINE.get()
}

/// Limit a blocking wait without extending the host's own timeout.
pub fn limit_wait(timeout: Duration) -> Duration {
    run_deadline().map_or(timeout, |end| {
        timeout.min(end.saturating_duration_since(Instant::now()))
    })
}

pub fn run_expired() -> bool {
    run_deadline().is_some_and(|end| Instant::now() >= end)
}

/// What a guest is told of its run: the time of the act that runs it, which every read of its clock
/// answers, and the seed that its random bytes are drawn from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunValues {
    pub unix_ms: u64,
    pub seed: [u8; 32],
}

struct RestoreRunValues(Option<RunValues>);

impl Drop for RestoreRunValues {
    fn drop(&mut self) {
        RUN_VALUES.set(self.0);
    }
}

/// Makes one START whose guest is told `values`. A body says them of a run that it keeps, which a
/// later act may go on with; of any other START the Gate says those of the act that makes it.
/// What was said before is restored on every exit, including an unwind.
///
/// ```text
/// let step = runner::with_run_values(values, || core.call_port(&call, &start.encode(), None));
/// ```
pub fn with_run_values<T>(values: RunValues, start: impl FnOnce() -> T) -> T {
    let _restore = RestoreRunValues(RUN_VALUES.replace(Some(values)));
    start()
}

/// The fence's side of [`with_run_values`], as it loads a guest. `None`: no act runs this one (a host
/// proves its interpreter with it), and it is told the fence's own constants.
pub fn run_values() -> Option<RunValues> {
    RUN_VALUES.get()
}

/// What a guest's program said as it failed: the text of its uncaught error, whole, beside the word
/// of its trap ([`RunnerStep::Trapped`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrapText(String);

impl TrapText {
    pub fn new(said: &str) -> TrapText {
        TrapText(said.to_owned())
    }
    pub fn into_bytes(self) -> Vec<u8> {
        self.0.into_bytes()
    }
}

/// Makes one call of the port and gives, beside its answer, what the guest said of the trap the step
/// ended in, if it told ([`InProgramGuest::trap_text`]). A text left by an earlier step is dropped
/// first, so no act is ever handed another's.
///
/// ```text
/// let (answer, said) = runner::with_trap_text(|| core.call_port(&call, &start.encode(), None));
/// ```
pub fn with_trap_text<T>(call: impl FnOnce() -> T) -> (T, Option<TrapText>) {
    TRAP_TEXT.set(None);
    let answer = call();
    (answer, TRAP_TEXT.take())
}

/// The runner's side of [`with_trap_text`], as it answers [`RunnerStep::Trapped`].
pub fn leave_trap_text(text: TrapText) {
    TRAP_TEXT.set(Some(text));
}

/// Whose code a guest is: the vault's own code or foreign code from outside.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GuestOrigin {
    /// The vault's own code (e.g. a program an agent wrote under the vault's own Grant).
    Own,
    /// Code from outside (e.g. a repository's tests or a downloaded tool).
    Foreign,
}

struct RestoreGuestOrigin(Option<GuestOrigin>);

impl Drop for RestoreGuestOrigin {
    fn drop(&mut self) {
        GUEST_ORIGIN.set(self.0);
    }
}

/// Makes one START carrying `origin` beside its stored [`RunnerStart`] form.
/// Restores the previous value on every exit, including an unwind.
pub fn with_guest_origin<T>(origin: GuestOrigin, start: impl FnOnce() -> T) -> T {
    let _restore = RestoreGuestOrigin(GUEST_ORIGIN.replace(Some(origin)));
    start()
}

/// The Gate's side of [`with_guest_origin`]. `None` fails closed as [`GuestOrigin::Foreign`].
pub fn guest_origin() -> Option<GuestOrigin> {
    GUEST_ORIGIN.get()
}

struct RestoreInProgramProved(bool);

impl Drop for RestoreInProgramProved {
    fn drop(&mut self) {
        IN_PROGRAM_PROVED.set(self.0);
    }
}

/// Runs `start` with the host's in-program readiness status (`false` by default, fail-closed).
/// Restores the previous value on every exit, including an unwind.
pub fn with_in_program_proved<T>(proved: bool, start: impl FnOnce() -> T) -> T {
    let _restore = RestoreInProgramProved(IN_PROGRAM_PROVED.replace(proved));
    start()
}

/// Whether the enclosing host scope proved the in-program fence via its readiness probe.
pub fn in_program_proved() -> bool {
    IN_PROGRAM_PROVED.get()
}

/// Policy and START metadata handed to [`InProgramFence::load_with_context`], keeping
/// [`InProgramFence::load`] unchanged for existing host fences.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FenceLoadContext<'a> {
    /// Whether the guest is the vault's own code or foreign code.
    pub origin: GuestOrigin,
    /// The START request metadata (guest hash, fence name, admitted imports, input).
    pub start: &'a RunnerStart,
    /// In-force `sandbox.foreign.fence` Setting (`None` fails closed as `microvm`).
    pub foreign_fence: Option<&'a Value>,
    /// In-force `sandbox.unproven_fence` Setting (`None` fails closed as `refuse`).
    pub unproven_fence: Option<&'a Value>,
    /// In-force `sandbox.unproven_fence.payment_keys` Setting (`None` fails closed as `false`).
    pub unproven_fence_payment_keys: Option<&'a Value>,
    /// In-force `sandbox.network` Setting (`None` fails closed as `none`).
    pub network: Option<&'a Value>,
    /// Whether the host readiness probe proved the in-program fence (`false` fails closed).
    pub in_program_proved: bool,
}

impl<'a> FenceLoadContext<'a> {
    /// Fail-closed context: all Settings unset (strictest) and `in_program_proved = false`.
    pub const fn new(origin: GuestOrigin, start: &'a RunnerStart) -> FenceLoadContext<'a> {
        FenceLoadContext {
            origin,
            start,
            foreign_fence: None,
            unproven_fence: None,
            unproven_fence_payment_keys: None,
            network: None,
            in_program_proved: false,
        }
    }

    pub const fn with_foreign_fence(mut self, value: Option<&'a Value>) -> Self {
        self.foreign_fence = value;
        self
    }

    pub const fn with_unproven_fence(mut self, value: Option<&'a Value>) -> Self {
        self.unproven_fence = value;
        self
    }

    pub const fn with_unproven_fence_payment_keys(mut self, value: Option<&'a Value>) -> Self {
        self.unproven_fence_payment_keys = value;
        self
    }

    pub const fn with_network(mut self, value: Option<&'a Value>) -> Self {
        self.network = value;
        self
    }

    pub const fn with_in_program_proved(mut self, proved: bool) -> Self {
        self.in_program_proved = proved;
        self
    }
}

/// Owned form of [`FenceLoadContext`] carried across the Gate -> LocalRunner -> `InProgramFence`
/// call stack on the calling thread without changing `LocalRunner` or `InProgramFence::load`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnedFenceLoadContext {
    pub origin: GuestOrigin,
    pub start: RunnerStart,
    pub foreign_fence: Option<Value>,
    pub unproven_fence: Option<Value>,
    pub unproven_fence_payment_keys: Option<Value>,
    pub network: Option<Value>,
    pub in_program_proved: bool,
}

impl OwnedFenceLoadContext {
    pub fn as_context(&self) -> FenceLoadContext<'_> {
        FenceLoadContext {
            origin: self.origin,
            start: &self.start,
            foreign_fence: self.foreign_fence.as_ref(),
            unproven_fence: self.unproven_fence.as_ref(),
            unproven_fence_payment_keys: self.unproven_fence_payment_keys.as_ref(),
            network: self.network.as_ref(),
            in_program_proved: self.in_program_proved,
        }
    }
}

struct RestoreFenceLoadContext(Option<OwnedFenceLoadContext>);

impl Drop for RestoreFenceLoadContext {
    fn drop(&mut self) {
        FENCE_LOAD_CONTEXT.with(|slot| {
            *slot.borrow_mut() = self.0.take();
        });
    }
}

/// Installs `ctx` for one START call on this thread so [`InProgramFence::load_observed`] forwards
/// it to [`InProgramFence::load_with_context`]. Restored on every exit, including an unwind.
pub fn with_fence_load_context<T>(ctx: OwnedFenceLoadContext, start: impl FnOnce() -> T) -> T {
    let prev = FENCE_LOAD_CONTEXT.with(|slot| slot.borrow_mut().replace(ctx));
    let _restore = RestoreFenceLoadContext(prev);
    start()
}

/// The active [`OwnedFenceLoadContext`] on this thread, if any.
pub fn current_fence_load_context() -> Option<OwnedFenceLoadContext> {
    FENCE_LOAD_CONTEXT.with(|slot| slot.borrow().clone())
}

/// Move this START to its local runner or fence. A nested load cannot reuse its authority,
/// and forwarding it does not copy the guest input and import table again.
pub fn take_fence_load_context() -> Option<OwnedFenceLoadContext> {
    FENCE_LOAD_CONTEXT.take()
}

/// Manifest record of an admitted sandboxed guest start (`sandbox.manifest`, SBX-N1).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunnerManifest {
    /// The runner's fence name that really ran the guest.
    pub fence: Name,
    /// Whether the fence passed its readiness probe.
    pub proved: bool,
    /// The plain hash of the guest's code, as `RunnerStart::guest` named it.
    pub guest: ContentHash,
    /// The step fuel budget the runner bounded the start with.
    pub fuel: u64,
    /// The memory budget of the guest in bytes.
    pub memory_bytes: u64,
    /// Effective network policy (`none`, `relay`, `direct`).
    pub network: Name,
    /// Taint labels carried by the run (`fence_unproven`, `foreign_code_reaches_the_engine`).
    pub labels: Vec<Name>,
}

#[derive(Default)]
struct ManifestCapture(Option<RunnerManifest>);

struct RestoreCapture(Option<ManifestCapture>);

impl Drop for RestoreCapture {
    fn drop(&mut self) {
        MANIFEST.set(self.0.take());
    }
}

/// Records the manifest of an admitted guest start for the enclosing [`with_manifest`] call.
pub fn record_manifest(manifest: RunnerManifest) {
    MANIFEST.with_borrow_mut(|slot| {
        if let Some(capture) = slot {
            capture.0 = Some(manifest);
        }
    });
}

/// Return the manifest of one admitted START beside its answer, or `None` on refusal.
/// A nested call gets its own record and restores the enclosing capture, even on unwind.
pub fn with_manifest<T>(call: impl FnOnce() -> T) -> (T, Option<RunnerManifest>) {
    let _restore = RestoreCapture(MANIFEST.replace(Some(ManifestCapture::default())));
    let answer = call();
    (answer, MANIFEST.take().and_then(|capture| capture.0))
}

/// The runner port, filled by the Gate with the host's local runner. A call names NO filler (one that does is
/// refused): no pack runs a guest, and a host that has no runner refuses every call.
///
/// ```text
/// let call = PortCall::new(runner::PORT, runner::START); // the verb lists `ports: gate.sandbox_runner gate.sandbox_runner.start`
/// let step = RunnerStep::read(&core.call_port(&call, &start.encode(), None).answered()?);
/// ```
pub const PORT: Name = Name::new("gate.sandbox_runner");
/// Starts a guest: request [`RunnerStart`] ([`START_FORM`]), answer [`RunnerStep`] ([`STEP_FORM`]).
pub const START: Name = Name::new("gate.sandbox_runner.start");
/// Resumes a guest that waits on an import: request [`RunnerResume`] ([`RESUME_FORM`]), answer [`RunnerStep`].
pub const RESUME: Name = Name::new("gate.sandbox_runner.resume");
/// Ends a guest: request [`RunnerDrop`] ([`DROP_FORM`]), answer empty bytes ([`DROPPED_FORM`]).
pub const DROP: Name = Name::new("gate.sandbox_runner.drop");
/// The form of [`RunnerStart`].
pub const START_FORM: Name = Name::new("gate.runner_start");
/// The form of [`RunnerResume`].
pub const RESUME_FORM: Name = Name::new("gate.runner_resume");
/// The form of [`RunnerDrop`].
pub const DROP_FORM: Name = Name::new("gate.runner_drop");
/// The form of [`RunnerStep`].
pub const STEP_FORM: Name = Name::new("gate.runner_step");
/// The answer of [`DROP`]: no bytes.
pub const DROPPED_FORM: Name = Name::new("gate.runner_dropped");
/// The word a [`RESUME`] is refused with when its instance waits on no import at its step (gone, never started,
/// replaced by a START, or waiting at another step): [`RunnerResume::answers`] is false. The guest is left as it was.
pub const STEP_NOT_WAITING: Name = Name::new("gate.runner_step_not_waiting");
/// The word a caller refuses an import with that its [`RunnerStart::imports`] does not name; the Gate ends a guest
/// with it (`RunnerStep::Trapped`) when its runner hands back such an import.
pub const IMPORT_NOT_NAMED: Name = Name::new("gate.runner_import_not_named");
/// The word a [`START`] is refused with when its `guest` names no bytes the calling act staged in this act.
pub const GUEST_NOT_STAGED: Name = Name::new("gate.runner_guest_not_staged");
/// The word a guest ends with (`RunnerStep::Trapped`) when, in a replay, it asks at a step another import or other
/// arguments than the guest of the same START asked there first: the replay cannot go on, and the caller is never
/// handed that import (a second effect the first run never asked for).
pub const REPLAY_DIVERGED: Name = Name::new("gate.runner_replay_diverged");
/// The fence of a guest that runs in an interpreter compiled into the host ([`InProgramFence`]), the name a host
/// hands its in-program interpreter in under and a [`RunnerStart`] asks for. The core names no interpreter for it: a
/// host that hands in none under this name runs nothing behind it ([`RunnerStep::Trapped`] with its word).
pub const FENCE_IN_PROGRAM: Name = Name::new("sandbox.fence.in_program");
/// The in-process plain JavaScript fence. A host without it refuses the start rather than substituting another interpreter.
pub const FENCE_JS_IN_PROGRAM: Name = Name::new("sandbox.fence.js_in_program");
/// The in-process WebAssembly Component Model fence.
pub const FENCE_WASM_IN_PROGRAM: Name = Name::new("runner.fence.wasm_in_program");
/// The word of [`ImportAnswer::DoneNotAtHand`] for [`AnswerNotAtHand::NotKept`].
pub const ANSWER_NOT_KEPT: Name = Name::new("gate.runner_answer_not_kept");
/// The word of [`ImportAnswer::DoneNotAtHand`] for [`AnswerNotAtHand::Withheld`].
pub const ANSWER_WITHHELD: Name = Name::new("gate.runner_answer_withheld");
/// A held import, not a refusal. A guest that lets it escape traps with this same word.
pub const IMPORT_HELD: Name = Name::new("gate.runner_import_held");
/// The import a program's own `help(...)` asks. It is no verb (a verb's name has a dot): the START's caller names it
/// among the imports and answers it with [`HelpFacts`], and the fence, which knows the forms, words the text.
pub const HELP: Name = Name::new("help");

/// The core's declaration of the runner port: its three operations, each inside the vault's machines, with the
/// forms above. The Gate offers exactly it in its tables and fills it with the host's local runner.
///
/// ```text
/// let port = runner::port_decl();
/// assert_eq!(port.operation(&runner::START).map(|o| o.reach), Some(Reach::Inside));
/// ```
pub fn port_decl() -> PortDecl {
    PortDecl::new(PORT, START_FORM, STEP_FORM)
        .with(PortOperation::new(
            START,
            Reach::Inside,
            START_FORM,
            STEP_FORM,
        ))
        .with(PortOperation::new(
            RESUME,
            Reach::Inside,
            RESUME_FORM,
            STEP_FORM,
        ))
        .with(PortOperation::new(
            DROP,
            Reach::Inside,
            DROP_FORM,
            DROPPED_FORM,
        ))
}

/// One guest that waits on an import, by a handle the Gate made. Opaque to the caller: it is handed back as it
/// came, in [`RunnerResume`] or [`RunnerDrop`]. It is NOT a row and is never journalled: a reopen of the vault ends
/// it. It can NOT be carried to another caller, run or place: the Gate binds each instance to the act that started
/// it, and a handle made by hand, replayed from another act, kept past a reopen or kept past a START that replaced
/// its guest reaches no guest.
///
/// The Gate makes the handle from the calling act's seed, the START's slot and the generation of that slot: a
/// re-run's START (same act, same slot) ends the guest the first run left and starts the new one under a new
/// instance, so a late RESUME of the old guest never answers the new one. No guest outlives the run of the body
/// that started it: when the body returns (an answer, [`crate::Answer::waiting_on`] or a refusal), the Gate ends
/// every guest it left waiting; a DROP ends one sooner.
///
/// ```text
/// let Some(RunnerStep::Import { instance, .. }) = RunnerStep::read(&started) else { /* done, trapped, out of budget */ };
/// let _ = core.call_port(&PortCall::new(runner::PORT, runner::DROP), &RunnerDrop { instance }.encode(), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct RunnerInstance(#[serde(with = "core_rows::form::bytes32")] [u8; 32]);

impl RunnerInstance {
    /// The instance with this handle: for the Gate, which makes it, and a runner, which keeps its guests under it.
    pub fn new(handle: [u8; 32]) -> RunnerInstance {
        RunnerInstance(handle)
    }
    /// The handle, for a runner's own table of guests.
    pub fn handle(&self) -> &[u8; 32] {
        &self.0
    }
}

/// The request of [`START`]: the guest by the hash of its code, its input, the fence asked for, and the names of
/// the imports it may use. It can NOT: run a guest whose bytes the calling act did not stage in this act (refused
/// [`GUEST_NOT_STAGED`]), run
/// behind a weaker fence than the one asked for (a runner that has no such fence, or none proved, answers
/// [`RunnerStep::Trapped`] with its word and runs nothing), or give the guest an import not named in `imports`
/// (the guest has no other way out: no file, network, clock or random number but through an import).
///
/// ```text
/// let guest = ContentHash(core.stage_blob(&code)?.0); // the bytes this act staged, by their plain hash
/// let start = RunnerStart::new(guest, input, runner::FENCE_IN_PROGRAM, vec![Name::new("code.tool.search")]);
/// let call = PortCall::new(runner::PORT, runner::START);
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunnerStart {
    /// The plain hash of the guest's code: bytes the calling act staged in this act ([`crate::CoreCalls::stage_blob`]).
    /// The Gate checks it and hands those bytes to the runner; a runner runs only the bytes it is handed.
    pub guest: ContentHash,
    #[serde(with = "core_rows::form::bytes")]
    pub input: Vec<u8>,
    /// The fence asked for, by the name an interpreter of the host is handed in under: the guest runs behind it or a
    /// stricter one.
    pub fence: Name,
    /// The imports the guest may use. Written sorted by value, each once, in whatever order they were listed.
    pub imports: Vec<Name>,
}

impl RunnerStart {
    /// The request, with `imports` sorted and each named once.
    pub fn new(
        guest: ContentHash,
        input: Vec<u8>,
        fence: Name,
        mut imports: Vec<Name>,
    ) -> RunnerStart {
        imports.sort();
        imports.dedup();
        RunnerStart {
            guest,
            input,
            fence,
            imports,
        }
    }
    /// The form these bytes are, read strictly: only bytes [`Self::encode`] wrote, so the imports sorted and once.
    pub fn read(bytes: &[u8]) -> Option<RunnerStart> {
        let start: RunnerStart = form::decode(bytes).ok()?;
        start
            .imports
            .windows(2)
            .all(|pair| pair[0] < pair[1])
            .then_some(start)
    }
    /// The stored bytes, with the imports sorted and once: the same bytes in every order they were listed.
    pub fn encode(&self) -> Vec<u8> {
        let start = RunnerStart::new(
            self.guest,
            self.input.clone(),
            self.fence.clone(),
            self.imports.clone(),
        );
        form::encode(&start).expect("a runner form is plain data: hashes, names and bytes")
    }
}

/// The request of [`RESUME`]: the instance that waits, the step it waits at, and the caller's answer to that import.
/// It can NOT answer an import the guest did not ask or asked at another step (refused [`STEP_NOT_WAITING`], the
/// guest left as it was), resume a guest another act started, or carry anything but the answer back to the guest:
/// the runner hands `import_answer` to the guest and calls nothing itself.
///
/// ```text
/// let resume = waiting.resume_with(ImportAnswer::Answered { output }).expect("the step waits on an import");
/// let step = RunnerStep::read(&core.call_port(&resume_call, &resume.encode(), None).answered()?);
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunnerResume {
    pub instance: RunnerInstance,
    /// The step of the import this answers, as [`RunnerStep::Import`] gave it.
    pub step: u32,
    pub import_answer: ImportAnswer,
}

impl RunnerResume {
    /// The runner's one check before it hands the answer to its guest: this resume answers the import `waiting`
    /// (the step its guest waits on): the same instance and the same step. When false, RESUME is refused
    /// [`STEP_NOT_WAITING`].
    pub fn answers(&self, waiting: &RunnerStep) -> bool {
        matches!(waiting, RunnerStep::Import { instance, step, .. } if *instance == self.instance && *step == self.step)
    }
}

/// The caller's answer to one import of a guest: the output of the verb or the read the caller made for it, that
/// the inner act is done and its answer is not at hand, or the word it was refused with. A HELD inner act is none of
/// them: the caller may wait on it or explicitly resume with [`ImportAnswer::held`]. It can NOT carry a
/// refusal's detail beyond its word to the guest.
///
/// ```text
/// let answer = if !start.imports.contains(&import) { ImportAnswer::Refused { word: runner::IMPORT_NOT_NAMED } }
///     else { match ImportAnswer::from_inner_call(core.call_verb(&import, &args)) {
///         Ok(answer) => answer, Err(held) => return Ok(Answer::waiting_on(held)) } };
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImportAnswer {
    Answered {
        #[serde(with = "core_rows::form::bytes")]
        output: Vec<u8>,
    },
    /// No answer is available: done ([`ANSWER_NOT_KEPT`] or [`ANSWER_WITHHELD`]) or still
    /// held ([`IMPORT_HELD`]). NOT a refusal and NOT an empty output.
    DoneNotAtHand {
        word: Name,
    },
    Refused {
        word: Name,
    },
}

impl ImportAnswer {
    /// A non-waiting caller can pass a typed hold without exposing the act id to the guest.
    pub fn held() -> Self {
        Self::DoneNotAtHand { word: IMPORT_HELD }
    }

    /// Returns `Err(held)` for the caller to choose whether to wait (never `Refused`).
    pub fn from_inner_call(call: InnerCall) -> Result<ImportAnswer, HeldAct> {
        Ok(match call {
            InnerCall::Done(output) => ImportAnswer::Answered { output },
            InnerCall::DoneNotAtHand(AnswerNotAtHand::NotKept) => ImportAnswer::DoneNotAtHand {
                word: ANSWER_NOT_KEPT,
            },
            InnerCall::DoneNotAtHand(AnswerNotAtHand::Withheld) => ImportAnswer::DoneNotAtHand {
                word: ANSWER_WITHHELD,
            },
            InnerCall::Refused(refusal) => ImportAnswer::Refused { word: refusal.word },
            InnerCall::Held(held) => return Err(held),
        })
    }
}

/// The request of [`DROP`]: end the instance and free what it holds. Dropping one that is gone answers the same
/// empty bytes. It can NOT end an instance another act started.
///
/// ```text
/// let drop = RunnerDrop { instance };
/// core.call_port(&PortCall::new(runner::PORT, runner::DROP), &drop.encode(), None);
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunnerDrop {
    pub instance: RunnerInstance,
}

/// What one step of a guest ended in. It can NOT carry an effect: a guest that wants one asks an import, and the
/// caller makes it inside its own act, under its own Grant.
///
/// ```text
/// match RunnerStep::read(&bytes) { Some(RunnerStep::Import { import, args, .. }) => /* answer, then RESUME */,
///     Some(RunnerStep::Done { output }) => /* the guest's output */, _ => /* trapped, out of budget, unreadable */ }
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RunnerStep {
    /// The guest ended with its output; the instance is gone.
    Done {
        #[serde(with = "core_rows::form::bytes")]
        output: Vec<u8>,
    },
    /// The guest waits on one import it may use: its name (one of [`RunnerStart::imports`]) and its arguments, for
    /// the caller to answer with [`RESUME`] on `instance` at `step`, the number of this import among the guest's
    /// imports since its START, from 1.
    Import {
        instance: RunnerInstance,
        step: u32,
        import: Name,
        #[serde(with = "core_rows::form::bytes")]
        args: Vec<u8>,
    },
    /// The guest stopped on a fault, or the runner refused it (no such fence here, guest unknown, an import not
    /// allowed), with that word; the instance is gone. What its program said is told beside this form, not
    /// in it ([`with_trap_text`]).
    Trapped { word: Name },
    /// The step ran past a budget, named by the Setting that would let it through; the instance is gone.
    OutOfBudget { setting: Name },
}

impl RunnerStep {
    /// The resume that answers this import with `import_answer`, its instance and step copied; `None` for a step
    /// that waits on nothing.
    pub fn resume_with(&self, import_answer: ImportAnswer) -> Option<RunnerResume> {
        match self {
            RunnerStep::Import { instance, step, .. } => Some(RunnerResume {
                instance: *instance,
                step: *step,
                import_answer,
            }),
            _ => None,
        }
    }
}

/// What one step of a guest in an interpreter ended in (moved here from the base host, so that a pack's interpreter
/// names the core only).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GuestStep {
    Done {
        output: Vec<u8>,
    },
    /// It waits on the import `import` with `args`.
    Import {
        import: Name,
        args: Vec<u8>,
    },
    Trapped {
        word: Name,
    },
    /// Its fuel is spent.
    OutOfFuel,
}

/// One guest inside an interpreter. It reaches nothing outside itself (no file, socket, clock, random number or
/// process) but by asking an import.
pub trait InProgramGuest: Send {
    /// Runs until the guest ends or asks an import: from its start (`answer` is `None`), else with the answer to its
    /// last import. Spends `fuel`, and answers `OutOfFuel` when it is gone.
    fn step(&mut self, answer: Option<ImportAnswer>, fuel: &mut u64) -> GuestStep;

    /// The text of the program's own uncaught error, when the last step was [`GuestStep::Trapped`]
    /// on one. The runner asks once, right after that step. `None`: the guest has none to tell.
    fn trap_text(&mut self) -> Option<TrapText> {
        None
    }
}

/// An interpreter compiled into the host: a fence of its own name, which a pack may write and the host hands the
/// Gate's local runner. It can NOT reach a row, a verb, a port or the host: the runner hands it code and input, and
/// takes back only a [`GuestStep`].
///
/// ```text
/// impl InProgramFence for MyInterpreter { fn load(&self, code: &[u8], input: &[u8], fuel: &mut u64) -> Result<Box<dyn InProgramGuest>, Name> { .. } }
/// let runner = host_node::runner::Runner::new(vec![(runner::FENCE_IN_PROGRAM, Arc::new(MyInterpreter))])?;
/// ```
pub trait InProgramFence: Send + Sync {
    /// A guest of `code` with `input`; the word when the code is no program of this interpreter. The load is part of
    /// the first step: it spends `fuel` (what is left is the first step's) and counts in that step's time.
    fn load(
        &self,
        code: &[u8],
        input: &[u8],
        fuel: &mut u64,
    ) -> Result<Box<dyn InProgramGuest>, Name>;

    /// Like [`Self::load`], carrying the guest's origin, START metadata, in-force `sandbox.*`
    /// Settings, and readiness status. Existing host fences inherit the default delegation to
    /// [`Self::load`].
    fn load_with_context(
        &self,
        _ctx: &FenceLoadContext<'_>,
        code: &[u8],
        input: &[u8],
        fuel: &mut u64,
    ) -> Result<Box<dyn InProgramGuest>, Name> {
        self.load(code, input, fuel)
    }

    /// Like [`Self::load`], carrying the outer call's step-profile handle when profiling is on
    /// (`None` when off, reading no clock). When a [`FenceLoadContext`] is active on this thread,
    /// delegates to [`Self::load_with_context`]; otherwise delegates to [`Self::load`].
    fn load_observed(
        &self,
        code: &[u8],
        input: &[u8],
        fuel: &mut u64,
        _steps: Option<core_rows::time::StepHandle>,
    ) -> Result<Box<dyn InProgramGuest>, Name> {
        if let Some(owned) = take_fence_load_context() {
            let ctx = owned.as_context();
            self.load_with_context(&ctx, code, input, fuel)
        } else {
            self.load(code, input, fuel)
        }
    }
}

/// The answer to the import [`HELP`]: the facts its text is worded from, each as the program's caller is told it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelpFacts {
    /// The output of `pack.list_verbs`, which the run asked as the caller.
    #[serde(with = "core_rows::form::bytes")]
    pub verbs: Vec<u8>,
    /// Whether the caller is a person who asked for the run by a call of their own, for themself. The listing above is
    /// a call inside the run, and the Gate marks `checkin.request_opening` as granted to a person's own call alone.
    pub direct: bool,
    /// `codemode.setup_detail` in force at the run's place.
    pub detail: Option<Value>,
}

macro_rules! read_and_encode {
    ($($form:ty),*) => {$(
        impl $form {
            /// The form these bytes are, read strictly: only bytes [`Self::encode`] wrote.
            pub fn read(bytes: &[u8]) -> Option<$form> {
                form::decode(bytes).ok()
            }
            pub fn encode(&self) -> Vec<u8> {
                form::encode(self).expect("a runner form is plain data: hashes, names and bytes")
            }
        }
    )*};
}

read_and_encode!(
    RunnerResume,
    RunnerDrop,
    RunnerStep,
    HelpFacts,
    RunnerManifest
);

#[cfg(test)]
mod context_tests {
    use super::*;

    struct ContextOnlyFence;

    struct DoneGuest;

    impl InProgramGuest for DoneGuest {
        fn step(&mut self, _answer: Option<ImportAnswer>, _fuel: &mut u64) -> GuestStep {
            GuestStep::Done {
                output: b"ok".to_vec(),
            }
        }
    }

    impl InProgramFence for ContextOnlyFence {
        fn load(
            &self,
            _code: &[u8],
            _input: &[u8],
            _fuel: &mut u64,
        ) -> Result<Box<dyn InProgramGuest>, Name> {
            Err(Name::new("test.bare_refused"))
        }

        fn load_with_context(
            &self,
            ctx: &FenceLoadContext<'_>,
            _code: &[u8],
            _input: &[u8],
            _fuel: &mut u64,
        ) -> Result<Box<dyn InProgramGuest>, Name> {
            if ctx.origin == GuestOrigin::Own && ctx.in_program_proved {
                Ok(Box::new(DoneGuest))
            } else {
                Err(Name::new("test.context_refused"))
            }
        }
    }

    #[test]
    fn load_observed_dispatches_to_load_with_context_and_falls_back_when_absent() {
        let fence = ContextOnlyFence;
        let mut fuel = 100;
        assert_eq!(
            fence.load_observed(b"c", b"i", &mut fuel, None).err(),
            Some(Name::new("test.bare_refused"))
        );

        let start = RunnerStart::new(
            ContentHash::of(b"c"),
            b"i".to_vec(),
            FENCE_IN_PROGRAM,
            vec![],
        );
        let ctx = OwnedFenceLoadContext {
            origin: GuestOrigin::Own,
            start,
            foreign_fence: None,
            unproven_fence: None,
            unproven_fence_payment_keys: None,
            network: None,
            in_program_proved: true,
        };
        let loaded =
            with_fence_load_context(ctx, || fence.load_observed(b"c", b"i", &mut fuel, None));
        assert!(
            loaded.is_ok(),
            "active FenceLoadContext reaches load_with_context"
        );
        assert!(
            current_fence_load_context().is_none(),
            "context restored on exit"
        );
    }

    #[test]
    fn runner_manifest_round_trips_and_with_manifest_clears_stale_entries() {
        let m = RunnerManifest {
            fence: FENCE_IN_PROGRAM,
            proved: true,
            guest: ContentHash::of(b"guest"),
            fuel: 10_000,
            memory_bytes: 64 * 1024 * 1024,
            network: Name::new("none"),
            labels: vec![],
        };
        assert_eq!(RunnerManifest::read(&m.encode()), Some(m.clone()));

        record_manifest(m.clone());
        let ((), none) = with_manifest(|| {});
        assert_eq!(none, None, "stale manifest cleared before call");

        let ((), seen) = with_manifest(|| record_manifest(m.clone()));
        assert_eq!(seen, Some(m));
    }
}
