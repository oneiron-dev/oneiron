//! The core's runner port (need G23): the one port by which a guest (code that is not the engine's own: a program an
//! agent wrote, an app's handler, a sandboxed body) runs behind a fence, step by step, for the act that started it.
//!
//! The port is [`PORT`] (`gate.sandbox_runner`), with three operations, each inside the vault's machines:
//! [`START`] takes a [`RunnerStart`], [`RESUME`] takes a [`RunnerResume`], both answer a [`RunnerStep`]; [`DROP`]
//! takes a [`RunnerDrop`] and answers empty bytes. A pack calls them as every port operation, with
//! [`crate::CoreCalls::call_port`] and `PortCall::new(runner::PORT, runner::START).filled_by(<the runner pack>)`;
//! a runner pack fills them with verbs that say `fills` them. [`port_decl`] is the core's declaration of the port.
//!
//! What the forms can NOT reach, for every operation: a guest has no way out but its imports, and every import comes
//! back to the act that started the guest ([`RunnerStep::Import`]), never to the runner pack, which judges no effect
//! and calls no verb for the guest. A step is not an act of its own: it carries the context of the calling act (its
//! caller, pin, place and try) and reaches only what that act may reach. An instance lives in the runner's process
//! only: a reopen of the vault ends every instance, and the caller journals the answers it gave, never an instance.
//!
//! No privileged default: the core names no runner pack and runs no guest by itself. Until the Gate's join (run J1)
//! lands, a call of these operations is refused as before (a sandboxed verb is not available here).
//!
//! Every form is a stored form with names, read only through the strict reader (`read`, `None` for any other
//! bytes, an unknown variant among them) and written with `encode`.

use crate::declaration::{ContentHash, PortDecl, PortOperation, Reach};
use core_base::register::Name;
use core_rows::form;
use serde::{Deserialize, Serialize};

/// The runner port, filled by ONE runner pack a call names. It can NOT be filled by default: the core keeps no
/// filler and a call names none of its own (see [`crate::PortCall::filled_by`]).
///
/// ```text
/// let call = PortCall::new(runner::PORT, runner::START).filled_by(Name::new("sandbox"));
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

/// The core's declaration of the runner port: its three operations, each inside the vault's machines, with the
/// forms above. The Gate offers it in its tables; a runner pack's verbs fill it.
///
/// ```text
/// let port = runner::port_decl();
/// assert_eq!(port.operation(&runner::START).map(|o| o.reach), Some(Reach::Inside));
/// ```
pub fn port_decl() -> PortDecl {
    PortDecl::new(PORT, START_FORM, STEP_FORM)
        .with(PortOperation::new(START, Reach::Inside, START_FORM, STEP_FORM))
        .with(PortOperation::new(RESUME, Reach::Inside, RESUME_FORM, STEP_FORM))
        .with(PortOperation::new(DROP, Reach::Inside, DROP_FORM, DROPPED_FORM))
}

/// One guest that waits on an import, by a handle its runner made. Opaque to the caller: it is handed back as it
/// came, in [`RunnerResume`] or [`RunnerDrop`]. It is NOT a row and is never journalled: a reopen of the vault ends
/// it. It can NOT be carried to another caller, run or place: the Gate binds each instance to the act that started
/// it, and a handle made by hand, replayed from another act or kept past a reopen reaches no guest.
///
/// ```text
/// // in the runner pack only: the handle is drawn from the random bytes the core draws for its act
/// let instance = RunnerInstance::new(core.act_random()?);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct RunnerInstance(#[serde(with = "core_rows::form::bytes32")] [u8; 32]);

impl RunnerInstance {
    /// The instance with this handle: for the runner pack, which keeps its guests under it.
    pub fn new(handle: [u8; 32]) -> RunnerInstance {
        RunnerInstance(handle)
    }
    /// The handle, for the runner pack's own table of guests.
    pub fn handle(&self) -> &[u8; 32] {
        &self.0
    }
}

/// The request of [`START`]: the guest by the hash of its code, its input, the fence asked for, and the names of
/// the imports it may use. It can NOT: run a guest whose bytes the calling act cannot read, run behind a weaker
/// fence than the one asked for (a runner that has no such fence, or none proved, answers
/// [`RunnerStep::Trapped`] with its word and runs nothing), or give the guest an import not named in `imports`
/// (the guest has no other way out: no file, network, clock or random number but through an import).
///
/// ```text
/// let start = RunnerStart::new(ContentHash::of(&code), input, Name::new("sandbox.fence.in_program"),
///     vec![Name::new("code.tool.search")]);
/// let call = PortCall::new(runner::PORT, runner::START).filled_by(Name::new("sandbox"));
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunnerStart {
    /// The plain hash of the guest's code: bytes the calling act can read.
    pub guest: ContentHash,
    #[serde(with = "core_rows::form::bytes")]
    pub input: Vec<u8>,
    /// The fence asked for, by a name of the runner pack's: the guest runs behind it or a stricter one.
    pub fence: Name,
    /// The imports the guest may use. Written sorted by value, each once, in whatever order they were listed.
    pub imports: Vec<Name>,
}

impl RunnerStart {
    /// The request, with `imports` sorted and each named once.
    pub fn new(guest: ContentHash, input: Vec<u8>, fence: Name, mut imports: Vec<Name>) -> RunnerStart {
        imports.sort();
        imports.dedup();
        RunnerStart { guest, input, fence, imports }
    }
    /// The form these bytes are, read strictly: only bytes [`Self::encode`] wrote, so the imports sorted and once.
    pub fn read(bytes: &[u8]) -> Option<RunnerStart> {
        let start: RunnerStart = form::decode(bytes).ok()?;
        start.imports.windows(2).all(|pair| pair[0] < pair[1]).then_some(start)
    }
    /// The stored bytes, with the imports sorted and once: the same bytes in every order they were listed.
    pub fn encode(&self) -> Vec<u8> {
        let start = RunnerStart::new(self.guest, self.input.clone(), self.fence.clone(), self.imports.clone());
        form::encode(&start).expect("a runner form is plain data: hashes, names and bytes")
    }
}

/// The request of [`RESUME`]: the instance that waits, and the caller's answer to its last import. It can NOT
/// answer an import the guest did not ask, resume a guest another act started, or carry anything but the answer
/// back to the guest: the runner hands `import_answer` to the guest and calls nothing itself.
///
/// ```text
/// let resume = RunnerResume { instance, import_answer: ImportAnswer::Answered { output } };
/// let step = RunnerStep::read(&core.call_port(&resume_call, &resume.encode(), None).answered()?);
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunnerResume {
    pub instance: RunnerInstance,
    pub import_answer: ImportAnswer,
}

/// The caller's answer to one import of a guest: the output of the verb or the read the caller made for it, or the
/// word it was refused with. It can NOT carry a refusal's detail beyond its word to the guest.
///
/// ```text
/// let answer = match core.call_verb(&import, &args) { InnerCall::Done(output) => ImportAnswer::Answered { output },
///     InnerCall::Refused(refusal) => ImportAnswer::Refused { word: refusal.word }, held => return /* wait on it */ };
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImportAnswer {
    Answered {
        #[serde(with = "core_rows::form::bytes")]
        output: Vec<u8>,
    },
    Refused { word: Name },
}

/// The request of [`DROP`]: end the instance and free what it holds. Dropping one that is gone answers the same
/// empty bytes. It can NOT end an instance another act started.
///
/// ```text
/// let drop = RunnerDrop { instance };
/// core.call_port(&PortCall::new(runner::PORT, runner::DROP).filled_by(runner_pack), &drop.encode(), None);
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunnerDrop {
    pub instance: RunnerInstance,
}

/// What one step of a guest ended in. It can NOT carry an effect: a guest that wants one asks an import, and the
/// caller makes it inside its own act, under its own Grant.
///
/// ```text
/// match RunnerStep::read(&bytes) { Some(RunnerStep::Import { instance, import, args }) => /* answer, then RESUME */,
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
    /// the caller to answer with [`RESUME`] on `instance`.
    Import {
        instance: RunnerInstance,
        import: Name,
        #[serde(with = "core_rows::form::bytes")]
        args: Vec<u8>,
    },
    /// The guest stopped on a fault, or the runner refused it (no such fence here, guest unknown, an import not
    /// allowed), with that word; the instance is gone.
    Trapped { word: Name },
    /// The step ran past a budget, named by the Setting that would let it through; the instance is gone.
    OutOfBudget { setting: Name },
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

read_and_encode!(RunnerResume, RunnerDrop, RunnerStep);
