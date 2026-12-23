//! The in-program backend of the runner port (need G23; the forms are `core_pack_api::runner`): a guest runs inside
//! this program, in an interpreter compiled into this build ([`InProgramFence`], registered under the name of the
//! fence it is), one step at a time, for the act that started it.
//!
//! What the [`Runner`] holds for the act, whatever the interpreter does: a fence that is not registered here is
//! refused before anything runs ([`FENCE_NOT_PROVED`]: never a weaker fence in its place); the code run is the code
//! the start pins; an import the start does not name traps the guest ([`IMPORT_NOT_NAMED`]); every import goes back, as
//! [`RunnerStep::Import`], to the caller that started the guest, and only that caller resumes or drops it (another's
//! instance answers as one that waits on nothing, [`STEP_NOT_WAITING`]); a resume answers only the import the guest
//! waits on, by its step ([`RunnerResume::answers`]); a step past its fuel or its time answers
//! [`RunnerStep::OutOfBudget`] with the Setting the caller named. After `Done`, `Trapped` or `OutOfBudget` the instance is gone. Instances live in this program
//! only: a runner made at a reopen holds none.
//!
//! The instance is the one the Gate made for one START (its slot, the open and that slot's generation): a re-run's
//! START is a new instance, and the Gate ends the old guest first. The Gate holds the act, the step and the imports
//! of each guest and checks them before it calls this runner; the runner's own checks (a caller's handle, its waiting
//! step) are a second fence for a caller that is not the Gate, which the Gate's path never trips. A held import can be
//! delivered as `ImportAnswer::held()` or waited on, never passed as a refusal.
//!
//! What it can NOT do: judge an import, call a verb or reach a row (the caller answers the import inside its own act),
//! stop an interpreter in the middle of a step (a step that returns past its time is not accepted; the interpreter
//! counts its fuel), or keep a guest past the end of its program.

use crate::child::FENCE_NOT_PROVED;
use core_base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::runner::{IMPORT_NOT_NAMED, STEP_NOT_WAITING, leave_trap_text};
use core_pack_api::{ContentHash, ImportAnswer, RunnerDrop, RunnerInstance, RunnerResume, RunnerStart, RunnerStep};
use core_rows::time::StepHandle;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The code handed for a start is not the code its `guest` hash names: nothing ran.
pub const GUEST_NOT_PINNED: Name = Name::new("host.guest_not_pinned");
/// A start names a handle under which another act's guest waits: refused, that guest untouched.
pub const HANDLE_NOT_YOURS: Name = Name::new("host.runner_handle_not_yours");
/// The names of the host's native fences begin so; no interpreter is registered under one.
const NATIVE_FENCES: &str = "host.fence.";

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

impl RunnerBudget {
    fn spent(&self, started: Instant) -> bool {
        started.elapsed() > self.step || core_pack_api::runner::run_expired()
    }
}

/// The interpreter's traits are the core's (`core_pack_api::runner`), so that a pack hands the host its interpreter.
pub use core_pack_api::runner::{GuestStep, InProgramFence, InProgramGuest};

/// A guest that waits on an import.
struct Waiting {
    caller: Caller,
    imports: Vec<Name>,
    guest: Box<dyn InProgramGuest>,
    /// The import it waits on, as its last step gave it (the arguments, which the caller holds, are not kept); none
    /// before its first step.
    waits: Option<RunnerStep>,
    /// The number of imports it asked since its start.
    asked: u32,
}

/// The runner of this program: its interpreters by fence name, and the guests that wait on an import.
pub struct Runner {
    fences: BTreeMap<Name, Arc<dyn InProgramFence>>,
    waiting: BTreeMap<RunnerInstance, Waiting>,
    steps: Option<StepHandle>,
}

impl Runner {
    /// A runner with these interpreters, each under the name of its fence. A name under `host.fence.` is the host's
    /// own native fences' ([`crate::child::Fence`]): an interpreter under one is refused, so a start naming a native
    /// fence never reaches an interpreter (no native fence runs a guest of this port: it cannot hold the guest to
    /// the port's import-only clock and random numbers).
    pub fn new(fences: Vec<(Name, Arc<dyn InProgramFence>)>) -> Result<Runner, Refusal> {
        if let Some((name, _)) = fences.iter().find(|(name, _)| name.as_str().starts_with(NATIVE_FENCES)) {
            return Err(Refusal::new(FENCE_NOT_PROVED, format!("{name} is the name of a native fence of the host's, not an interpreter's")));
        }
        Ok(Runner { fences: fences.into_iter().collect(), waiting: BTreeMap::new(), steps: None })
    }

    pub fn observe_steps(&mut self, steps: Option<StepHandle>) {
        self.steps = steps;
    }

    /// The first step of a guest under `instance` (through the Gate, a new instance for each START); `code` is the
    /// code the act staged, and must be the code `start.guest` names. A guest of the same caller that waits under
    /// the handle is dropped first; a handle another caller's guest holds is refused ([`HANDLE_NOT_YOURS`]), that
    /// guest untouched.
    pub fn start(&mut self, caller: Caller, instance: RunnerInstance, start: &RunnerStart, code: &[u8], budget: &RunnerBudget) -> RunnerStep {
        if self.waiting.get(&instance).is_some_and(|w| w.caller != caller) {
            return RunnerStep::Trapped { word: HANDLE_NOT_YOURS };
        }
        self.waiting.remove(&instance);
        let Some(fence) = self.fences.get(&start.fence) else { return RunnerStep::Trapped { word: FENCE_NOT_PROVED } };
        if ContentHash::of(code) != start.guest {
            return RunnerStep::Trapped { word: GUEST_NOT_PINNED };
        }
        if let Some(steps) = &self.steps {
            steps.note_guest_run();
        }
        // The load is the first step's: its time and its fuel count from here.
        let (started, mut fuel) = (Instant::now(), budget.fuel);
        let loaded = fence.load_observed(code, &start.input, &mut fuel, self.steps.clone());
        // A load that ends past the step's time, whatever it gave, or that spent all its fuel and gave a word, is out
        // of budget: the guest it gave is never entered.
        match loaded {
            _ if budget.spent(started) => RunnerStep::OutOfBudget {
                setting: budget.setting.clone(),
            },
            Ok(guest) => {
                let waiting = Waiting { caller, imports: start.imports.clone(), guest, waits: None, asked: 0 };
                self.run(instance, waiting, None, (started, fuel), budget)
            }
            Err(_) if fuel == 0 => RunnerStep::OutOfBudget { setting: budget.setting.clone() },
            Err(word) => RunnerStep::Trapped { word },
        }
    }

    /// The next step of the caller's guest, with the caller's answer to the import it waits on. A resume of another
    /// step, of an instance that is gone or never was, or of another act's guest is refused ([`STEP_NOT_WAITING`]),
    /// and a guest that waits, waits on.
    pub fn resume(&mut self, caller: Caller, resume: &RunnerResume, budget: &RunnerBudget) -> RunnerStep {
        let answers = |w: &Waiting| w.caller == caller && w.waits.as_ref().is_some_and(|waits| resume.answers(waits));
        match self.waiting.remove(&resume.instance) {
            Some(waiting) if answers(&waiting) => {
                self.run(resume.instance, waiting, Some(resume.import_answer.clone()), (Instant::now(), budget.fuel), budget)
            }
            Some(waiting) => {
                self.waiting.insert(resume.instance, waiting);
                RunnerStep::Trapped { word: STEP_NOT_WAITING }
            }
            None => RunnerStep::Trapped { word: STEP_NOT_WAITING },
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

    /// One step of `waiting`, begun at `started` with `fuel` left of the step's budget.
    fn run(&mut self, instance: RunnerInstance, mut waiting: Waiting, answer: Option<ImportAnswer>, (started, mut fuel): (Instant, u64), budget: &RunnerBudget) -> RunnerStep {
        let step = waiting.guest.step(answer, &mut fuel);
        let out_of_budget = RunnerStep::OutOfBudget { setting: budget.setting.clone() };
        if budget.spent(started) {
            return out_of_budget;
        }
        match step {
            GuestStep::Done { output } => RunnerStep::Done { output },
            GuestStep::Trapped { word } => {
                if let Some(text) = waiting.guest.trap_text() {
                    leave_trap_text(text);
                }
                RunnerStep::Trapped { word }
            }
            GuestStep::OutOfFuel => out_of_budget,
            GuestStep::Import { import, .. } if !waiting.imports.contains(&import) => RunnerStep::Trapped { word: IMPORT_NOT_NAMED },
            GuestStep::Import { import, args } => {
                waiting.asked += 1;
                let step = waiting.asked;
                waiting.waits = Some(RunnerStep::Import { instance, step, import: import.clone(), args: Vec::new() });
                self.waiting.insert(instance, waiting);
                RunnerStep::Import { instance, step, import, args }
            }
        }
    }
}

/// The runner the host fills the Gate's runner port with (`core_gate::types::Ports::runner`): this program's
/// [`Runner`] and the bounds of every step, which the host sets. The Gate checks the act, the instance, the step, the
/// code and the imports before it hands this runner anything; `act` is its binding of the act that calls. The fuel is
/// the Setting the budget names, as it is in force at each step; where no such key is declared, the host's number.
pub struct BoundedRunner {
    pub runner: Runner,
    pub budget: RunnerBudget,
}

impl core_gate::types::LocalRunner for BoundedRunner {
    fn read_bounds(&mut self, in_force: &dyn Fn(&Name) -> Option<Value>) {
        if let Some(Value::Int(units)) = in_force(&self.budget.setting) {
            // As every knob of a machine: 0, or less, is no cap.
            self.budget.fuel = if units > 0 { units as u64 } else { u64::MAX };
        }
    }
    fn observe_steps(&mut self, steps: Option<StepHandle>) {
        self.runner.observe_steps(steps);
    }
    fn start(&mut self, act: [u8; 32], instance: RunnerInstance, start: &RunnerStart, code: &[u8]) -> RunnerStep {
        self.runner.start(Caller(act), instance, start, code, &self.budget)
    }
    fn resume(&mut self, act: [u8; 32], resume: &RunnerResume) -> RunnerStep {
        self.runner.resume(Caller(act), resume, &self.budget)
    }
    fn drop_guest(&mut self, act: [u8; 32], drop: &RunnerDrop) {
        self.runner.drop_guest(Caller(act), drop)
    }
}
