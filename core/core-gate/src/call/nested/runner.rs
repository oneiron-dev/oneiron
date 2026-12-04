//! Need G23, run J1: the Gate's join of the runner port (`core_pack_api::runner`). A body calls START, RESUME and
//! DROP as every declared port operation (its verb lists the line, the calling pack's route is open); the Gate fills
//! them itself with the host's local runner (`host::LocalRunner`), never with a pack.
//!
//! What the Gate holds on EVERY step, before the runner is handed anything: the act that calls is the act that
//! started the guest (its caller, pack, pin, place, try and run, bound at START); the instance is the one the Gate
//! made for that START's generation; a RESUME answers the step the guest waits on; the code is bytes this act staged;
//! an import the runner hands back is one the START names, and, in a replay, the one first asked at its step. The
//! first answer given at each step of a START is kept while the vault is open, and a replay's RESUME hands the guest
//! that answer, whatever the re-run answers. No guest outlives the run of the body that started it, and the steps of
//! an act that ended for good are forgotten. Memory of this open Gate only: a reopen ends every instance.
//!
//! What it can NOT do: hand an import to a runner or a pack (it goes back as the answer of the caller's own call),
//! keep a guest past a reopen, or run code by a hash alone.

use super::{CallId, GateCalls};
use crate::Gate;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_pack_api::runner::{self, ImportAnswer, RunnerDrop, RunnerInstance, RunnerResume, RunnerStart, RunnerStep};
use core_pack_api::{PortAnswer, PortCall};
use core_rows::store::BlobHash;
use std::collections::BTreeMap;

/// The purpose of a guest's handle (the act's seed and the START's slot) and of its instances (the handle, the open
/// and the generation).
pub(crate) const PURPOSE_RUNNER_HANDLE: Purpose = Purpose::new("gate.runner_handle");
/// The purpose of the binding of a guest to the act that started it.
pub(crate) const PURPOSE_RUNNER_ACT: Purpose = Purpose::new("gate.runner_act");

/// The guests of this open Gate, by the handle of their START's slot.
#[derive(Default)]
pub(crate) struct Bindings(BTreeMap<[u8; 32], Binding>);

/// One START's slot: the act bound to it, its live instance and what its steps asked and were answered first.
struct Binding {
    act: [u8; 32],
    /// The START request the kept steps belong to (its digest).
    start: Id,
    imports: Vec<Name>,
    /// Bumped by each START on the slot: the instance is made from it, so an older one reaches nothing.
    generation: u32,
    instance: RunnerInstance,
    /// The step the live guest waits on; `None` when no guest of this slot waits.
    waits: Option<u32>,
    /// The first import asked (its digest with its arguments) and the first answer given, at each step (a refusal
    /// only until another answer is given there).
    steps: BTreeMap<u32, (Id, Option<ImportAnswer>)>,
}

impl Bindings {
    /// The handle and the binding whose live instance is `instance`, when `act` started it.
    fn of(&mut self, act: &[u8; 32], instance: &RunnerInstance) -> Option<([u8; 32], &mut Binding)> {
        self.0.iter_mut().find(|(_, b)| b.instance == *instance && b.act == *act).map(|(handle, b)| (*handle, b))
    }
}

fn digest(parts: &[&[u8]]) -> Id {
    Id::of(PURPOSE_RUNNER_HANDLE, parts)
}

fn not_waiting(what: &str) -> Refusal {
    Refusal::new(runner::STEP_NOT_WAITING, format!("no guest of this act waits at this step: {what}"))
}

impl GateCalls<'_> {
    /// The binding of the act that calls: the same act (also when its body runs again), pack, pin, place, try and
    /// run give the same bytes, any other gives other bytes.
    fn runner_act(&self, gate: &Gate) -> [u8; 32] {
        let pin = gate.tables.pins.iter().find(|p| p.name == self.pack);
        let first = self.chain.first().map(|h| h.id);
        let bound = core_rows::form::encode(&(&self.pack, pin, &self.place, first, &self.work_of_try, &self.run)).expect("plain data: names, ids and a place");
        *Id::of(PURPOSE_RUNNER_ACT, &[&self.slot_base(&[]), &bound]).as_bytes()
    }

    /// Need G23: at the end of the body's run, no guest it started is left waiting in the runner (a re-run replays it
    /// under a new instance); when the act `ended` for good (answered, neither waiting nor refused), the Gate also
    /// forgets the steps of its guests.
    pub(crate) fn end_guests(&self, ended: bool) {
        if !self.header.declared.contains(&PortCall::new(runner::PORT, runner::START)) {
            return;
        }
        let Ok(mut gate) = self.gate.try_borrow_mut() else { return };
        let act = self.runner_act(&gate);
        let Gate { ports, runner, .. } = &mut **gate;
        for binding in runner.0.values_mut().filter(|b| b.act == act) {
            if let (Some(_), Some(local)) = (binding.waits.take(), ports.runner.as_deref_mut()) {
                local.drop_guest(act, &RunnerDrop { instance: binding.instance });
            }
        }
        if ended {
            runner.0.retain(|_, b| b.act != act);
        }
    }

    /// One call of the runner port, after its line was found declared and its slot taken.
    pub(super) fn runner_call(&self, gate: &mut Gate, call: &PortCall, slot: CallId, request: &[u8]) -> Result<PortAnswer, Refusal> {
        if let Some(filler) = &call.filler {
            return Err(Refusal::new(crate::words::NOT_AVAILABLE_HERE, format!("the port {} is filled by the host's runner of guests, and the call names the pack {filler} as its filler", call.port)));
        }
        if call.at.is_some() {
            return Err(Refusal::new(crate::words::NOT_AVAILABLE_HERE, format!("a guest of the port {} runs at the place of the act that starts it, and the call names another", call.port)));
        }
        self.route_through(gate, &call.port, None)?;
        let (act, boot) = (self.runner_act(gate), *gate.boot.as_bytes());
        let unreadable = || Refusal::new(crate::words::INPUT_UNREADABLE, format!("the request of {} is not its form", call.operation));
        let Gate { ports, runner, .. } = gate;
        let Some(local) = ports.runner.as_deref_mut() else {
            return Err(Refusal::new(crate::words::NOT_AVAILABLE_HERE, "this host runs no guest: it handed the vault no runner"));
        };
        let (handle, step) = if call.operation == runner::START {
            let start = RunnerStart::read(request).ok_or_else(unreadable)?;
            // The code is bytes this act staged in this act, never bytes by a hash alone.
            let code = self.guest_code.borrow().get(&BlobHash(start.guest.0)).cloned();
            let Some(code) = code else {
                return Err(Refusal::new(runner::GUEST_NOT_STAGED, "the guest names no bytes this act staged"));
            };
            let handle = *digest(&[&self.random.0, &slot.0.to_stored()]).as_bytes();
            let begun = digest(&[&start.encode()]);
            let binding = runner.0.entry(handle).or_insert_with(|| Binding { act, start: begun, imports: Vec::new(), generation: 0, instance: RunnerInstance::new([0; 32]), waits: None, steps: BTreeMap::new() });
            // A START on the slot replaces its guest: the one left waiting ends, and a new instance is made.
            if binding.waits.take().is_some() {
                local.drop_guest(binding.act, &RunnerDrop { instance: binding.instance });
            }
            if binding.act != act || binding.start != begun {
                binding.steps.clear();
            }
            binding.generation = binding.generation.saturating_add(1);
            (binding.act, binding.start, binding.imports) = (act, begun, start.imports.clone());
            binding.instance = RunnerInstance::new(*digest(&[&handle, &boot, &binding.generation.to_le_bytes()]).as_bytes());
            (handle, local.start(act, binding.instance, &start, &code))
        } else if call.operation == runner::RESUME {
            let resume = RunnerResume::read(request).ok_or_else(unreadable)?;
            let Some((handle, binding)) = runner.of(&act, &resume.instance) else { return Err(not_waiting("no such instance of this act")) };
            if binding.waits != Some(resume.step) {
                return Err(not_waiting("the guest waits on another step, or on none"));
            }
            // The first answer at the step stands: a replay hands it again, whatever the re-run answered. A refusal is
            // no effect and stands only until another answer comes: a later step that then differs is ended by `after`.
            let kept = binding.steps.get_mut(&resume.step).map(|(_, answer)| {
                if matches!(answer, None | Some(ImportAnswer::Refused { .. })) {
                    *answer = Some(resume.import_answer.clone());
                }
                answer.clone().expect("set above")
            });
            binding.waits = None;
            let resume = RunnerResume { import_answer: kept.unwrap_or(resume.import_answer), ..resume };
            (handle, local.resume(act, &resume))
        } else if call.operation == runner::DROP {
            let drop = RunnerDrop::read(request).ok_or_else(unreadable)?;
            if let Some((_, binding)) = runner.of(&act, &drop.instance) {
                if binding.waits.take().is_some() {
                    local.drop_guest(act, &drop);
                }
            }
            return Ok(PortAnswer::Answered(Vec::new()));
        } else {
            return Err(Refusal::new(crate::words::NOT_AVAILABLE_HERE, format!("the port {} has no operation {}", call.port, call.operation)));
        };
        let binding = runner.0.get_mut(&handle).expect("bound above");
        let step = binding.after(step);
        // A guest that waits on no import of the caller's is ended (one the runner ended already: nothing to do).
        if binding.waits.is_none() {
            local.drop_guest(act, &RunnerDrop { instance: binding.instance });
        }
        Ok(PortAnswer::Answered(step.encode()))
    }
}

impl Binding {
    /// The step the runner answered, as the caller is handed it: an import the START does not name, or one that is
    /// not the import first asked at its step, ends the guest with its word before the caller sees it.
    fn after(&mut self, step: RunnerStep) -> RunnerStep {
        let RunnerStep::Import { instance, step: n, import, args } = step else { return step };
        if instance != self.instance || !self.imports.contains(&import) {
            return RunnerStep::Trapped { word: runner::IMPORT_NOT_NAMED };
        }
        let asked = digest(&[import.as_str().as_bytes(), &args]);
        if self.steps.entry(n).or_insert((asked, None)).0 != asked {
            return RunnerStep::Trapped { word: runner::REPLAY_DIVERGED };
        }
        self.waits = Some(n);
        RunnerStep::Import { instance, step: n, import, args }
    }
}
