//! The in-program backend of the runner port (need G23; the forms are `core_pack_api::runner`): a guest runs inside
//! this program, in an interpreter compiled into this build ([`InProgramFence`], registered under the name of the
//! fence it is), one step at a time, for the act that started it.
//!
//! What the [`Runner`] holds for the act, whatever the interpreter does: a fence that is not registered here is
//! refused before anything runs ([`FENCE_NOT_PROVED`]: never a weaker fence in its place); the code run is the code
//! the start pins; an import the start did not admit traps the guest; every import goes back, as
//! [`RunnerStep::Import`], to the caller that started the guest, and only that caller resumes or drops it (another's
//! instance answers as an unknown one, [`NO_SUCH_GUEST`]); a resume answers only the import the guest waits on, by
//! its number ([`ImportStep`]); a step past its fuel or its time answers [`RunnerStep::OutOfBudget`] with the Setting
//! the caller named. After `Done`, `Trapped` or `OutOfBudget` the instance is gone. Instances live in this program
//! only: a runner made at a reopen holds none.
//!
//! The instance is the handle the act drew (the Gate's join draws it from the act's random bytes), so a re-run of the
//! act draws the same one: a start on a handle of the same caller's waiting guest drops that guest first, and the
//! re-run answers the new guest's imports again from what it journalled. A held import is no answer: the caller
//! waits on it and resumes when it is decided, never with `Refused`.
//!
//! What it can NOT do: judge an import, call a verb or reach a row (the caller answers the import inside its own act),
//! stop an interpreter in the middle of a step (a step that returns past its time is not accepted; the interpreter
//! counts its fuel), or keep a guest past the end of its program.

use crate::child::FENCE_NOT_PROVED;
use core_base::register::Name;
use core_pack_api::{ContentHash, ImportAnswer, RunnerDrop, RunnerInstance, RunnerResume, RunnerStart, RunnerStep};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The code handed for a start is not the code its `guest` hash names: nothing ran.
pub const GUEST_NOT_PINNED: Name = Name::new("host.guest_not_pinned");
/// No guest of this caller waits under that instance: it ended, it never was, or another act started it.
pub const NO_SUCH_GUEST: Name = Name::new("host.no_such_guest");
/// The guest asked an import its start did not admit; the guest is ended.
pub const IMPORT_NOT_ADMITTED: Name = Name::new("host.import_not_admitted");
/// The resume answers another import than the one the guest waits on; the guest waits on as it was.
pub const IMPORT_STEP_NOT_WAITING: Name = Name::new("host.import_step_not_waiting");

/// The number of the import a guest waits on: its first import is 1, and each later one the next number.
// TRIAL[cw-c-host-runner-1]: beside the forms until the mend of the runner's forms (run c-runner-forms-2) adds this number as `step` to `RunnerStep::Import` and `RunnerResume`; then the pairs below become those fields.
pub type ImportStep = u32;

/// The act a guest belongs to, as the Gate binds it (its caller, pin, place and try): opaque to the runner, which
/// only compares it. Only the act that started a guest resumes or drops it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Caller(pub [u8; 32]);

/// The bounds of one step, read by the caller from its Settings.
#[derive(Clone, Debug)]
pub struct RunnerBudget {
    /// The units of work the interpreter may spend in the step.
    pub fuel: u64,
    /// How long the step may take; a step that returns later is not accepted.
    pub step: Duration,
    /// The Setting that would let a larger step through: [`RunnerStep::OutOfBudget`] names it.
    pub setting: Name,
}

/// What one step of a guest in an interpreter ended in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GuestStep {
    Done { output: Vec<u8> },
    /// It waits on the import `import` with `args`.
    Import { import: Name, args: Vec<u8> },
    Trapped { word: Name },
    /// Its fuel is spent.
    OutOfFuel,
}

/// One guest inside an interpreter. It reaches nothing outside itself (no file, socket, clock, random number or
/// process) but by asking an import.
pub trait InProgramGuest: Send {
    /// Runs until the guest ends or asks an import: from its start (`answer` is `None`), else with the answer to its
    /// last import. Spends `fuel`, and answers `OutOfFuel` when it is gone.
    fn step(&mut self, answer: Option<ImportAnswer>, fuel: &mut u64) -> GuestStep;
}

/// An interpreter compiled into this build: a fence of its own name.
pub trait InProgramFence: Send + Sync {
    /// A guest of `code` with `input`; the word when the code is no program of this interpreter.
    fn load(&self, code: &[u8], input: &[u8]) -> Result<Box<dyn InProgramGuest>, Name>;
}

/// A guest that waits on its import number `step`.
struct Waiting {
    caller: Caller,
    imports: Vec<Name>,
    guest: Box<dyn InProgramGuest>,
    step: ImportStep,
}

/// The runner of this program: its interpreters by fence name, and the guests that wait on an import.
pub struct Runner {
    fences: BTreeMap<Name, Arc<dyn InProgramFence>>,
    waiting: BTreeMap<RunnerInstance, Waiting>,
}

impl Runner {
    /// A runner with these interpreters, each under the name of its fence.
    pub fn new(fences: Vec<(Name, Arc<dyn InProgramFence>)>) -> Runner {
        Runner { fences: fences.into_iter().collect(), waiting: BTreeMap::new() }
    }

    /// The first step of a guest under `instance`, the handle the act drew; `code` is the code the act read, and
    /// must be the code `start.guest` names. A guest of the same caller that waits under the handle is dropped
    /// first (a re-run of the act); a handle another act's guest holds is refused ([`NO_SUCH_GUEST`]), that guest
    /// untouched. With an import, the number it waits on.
    pub fn start(&mut self, caller: Caller, instance: RunnerInstance, start: &RunnerStart, code: &[u8], budget: &RunnerBudget) -> (RunnerStep, ImportStep) {
        if self.waiting.get(&instance).is_some_and(|w| w.caller != caller) {
            return (RunnerStep::Trapped { word: NO_SUCH_GUEST }, 0);
        }
        self.waiting.remove(&instance);
        let Some(fence) = self.fences.get(&start.fence) else { return (RunnerStep::Trapped { word: FENCE_NOT_PROVED }, 0) };
        if ContentHash::of(code) != start.guest {
            return (RunnerStep::Trapped { word: GUEST_NOT_PINNED }, 0);
        }
        match fence.load(code, &start.input) {
            Ok(guest) => self.run(instance, Waiting { caller, imports: start.imports.clone(), guest, step: 0 }, None, budget),
            Err(word) => (RunnerStep::Trapped { word }, 0),
        }
    }

    /// The next step of the caller's guest, with the caller's answer to its import number `step`. An answer to
    /// another import is refused ([`IMPORT_STEP_NOT_WAITING`]) and the guest waits on.
    pub fn resume(&mut self, caller: Caller, resume: &RunnerResume, step: ImportStep, budget: &RunnerBudget) -> (RunnerStep, ImportStep) {
        match self.waiting.get(&resume.instance) {
            Some(w) if w.caller == caller && w.step != step => (RunnerStep::Trapped { word: IMPORT_STEP_NOT_WAITING }, 0),
            Some(w) if w.caller == caller => match self.waiting.remove(&resume.instance) {
                Some(waiting) => self.run(resume.instance, waiting, Some(resume.import_answer.clone()), budget),
                None => (RunnerStep::Trapped { word: NO_SUCH_GUEST }, 0),
            },
            _ => (RunnerStep::Trapped { word: NO_SUCH_GUEST }, 0),
        }
    }

    /// Ends the caller's guest. Another act's instance, and one that is gone, are left as they are.
    pub fn drop_guest(&mut self, caller: Caller, drop: &RunnerDrop) {
        if self.waiting.get(&drop.instance).is_some_and(|w| w.caller == caller) {
            self.waiting.remove(&drop.instance);
        }
    }

    /// The number of guests that wait on an import.
    pub fn waiting(&self) -> usize {
        self.waiting.len()
    }

    fn run(&mut self, instance: RunnerInstance, mut waiting: Waiting, answer: Option<ImportAnswer>, budget: &RunnerBudget) -> (RunnerStep, ImportStep) {
        let (started, mut fuel) = (Instant::now(), budget.fuel);
        let step = waiting.guest.step(answer, &mut fuel);
        let out_of_budget = RunnerStep::OutOfBudget { setting: budget.setting.clone() };
        if started.elapsed() > budget.step {
            return (out_of_budget, 0);
        }
        match step {
            GuestStep::Done { output } => (RunnerStep::Done { output }, 0),
            GuestStep::Trapped { word } => (RunnerStep::Trapped { word }, 0),
            GuestStep::OutOfFuel => (out_of_budget, 0),
            GuestStep::Import { import, .. } if !waiting.imports.contains(&import) => (RunnerStep::Trapped { word: IMPORT_NOT_ADMITTED }, 0),
            GuestStep::Import { import, args } => {
                waiting.step += 1;
                let step = waiting.step;
                self.waiting.insert(instance, waiting);
                (RunnerStep::Import { instance, import, args }, step)
            }
        }
    }
}
