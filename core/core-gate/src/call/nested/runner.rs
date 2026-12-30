//! Need G23, run J1: the Gate's join of the runner port (`core_pack_api::runner`). A body calls START, RESUME and
//! DROP as every declared port operation (its verb lists the line, the calling pack's route is open); the Gate fills
//! them itself with the host's local runner (`host::LocalRunner`), never with a pack.
//!
//! What the Gate holds on EVERY step, before the runner is handed anything: the act that calls is the act that
//! started the guest (its caller, pack, pin, place, try and run, bound at START); the instance is the one the Gate
//! made for that START's generation; a RESUME answers the step the guest waits on; the code is bytes this act staged
//! and the Store still holds staged; an import the runner hands back is one the START names, and, in a replay, the
//! one first asked at its step. The Gate keeps, per START slot, the digest of the import first asked at each step
//! (32 bytes, never an answer) until the act's commit has landed; a replay's RESUME hands the guest the answer THIS
//! run gives. No guest outlives the run of the body that started it. Memory of this open Gate only, within the bounds
//! [`MAX_RUNNER_SLOTS`] and [`MAX_RUNNER_STEPS`]: a reopen ends every instance and forgets every step.
//!
//! What it can NOT do: hand an import to a runner or a pack (it goes back as the answer of the caller's own call),
//! hand a guest an answer of an earlier run (bytes the Gate withholds today), keep a guest past a reopen, or run code
//! by a hash alone.

use super::{CallId, GateCalls};
use crate::Gate;
use crate::types::{LocalRunner, ReceiptEnd};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::setting::Value;
use core_pack_api::runner::{
    self, GuestOrigin, OwnedFenceLoadContext, RunValues, RunnerDrop, RunnerInstance,
    RunnerManifest, RunnerResume, RunnerStart, RunnerStep,
};
use core_pack_api::{FencePolicyDecl, PortAnswer, PortCall};
use core_rows::store::{BlobHash, View};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// The purpose of a guest's handle: the act's seed and the START's slot.
pub(crate) const PURPOSE_RUNNER_HANDLE: Purpose = Purpose::new("gate.runner_handle");
/// The purpose of the digest of a START's request.
pub(crate) const PURPOSE_RUNNER_START: Purpose = Purpose::new("gate.runner_start");
/// The purpose of an instance: the handle, the open's boot id and the generation of the slot.
pub(crate) const PURPOSE_RUNNER_INSTANCE: Purpose = Purpose::new("gate.runner_instance");
/// The purpose of the digest of an import a guest asked: its name and its arguments.
pub(crate) const PURPOSE_RUNNER_ASKED: Purpose = Purpose::new("gate.runner_asked");
/// The purpose of the binding of a guest to the act that started it.
pub(crate) const PURPOSE_RUNNER_ACT: Purpose = Purpose::new("gate.runner_act");
/// The purpose of the seed of a guest's random bytes: the act's seed and the START's slot.
pub(crate) const PURPOSE_RUNNER_SEED: Purpose = Purpose::new("gate.runner_seed");

/// The most START slots whose steps the open Gate keeps at once. Past it the oldest slot is forgotten: its guest
/// ends, and a START on it (its act's re-run) answers `RunnerStep::Trapped` with [`runner::REPLAY_DIVERGED`].
pub const MAX_RUNNER_SLOTS: usize = 1_024;
/// The most digests of imports asked the open Gate keeps in all its slots (32 bytes each), and the most handles of
/// forgotten slots it keeps; past it the oldest slot is forgotten as past [`MAX_RUNNER_SLOTS`], and past it in
/// forgotten handles the oldest goes, and a re-run of its act replays as after a reopen.
pub const MAX_RUNNER_STEPS: usize = 65_536;

/// The guests of this open Gate, by the handle of their START's slot, within [`MAX_RUNNER_SLOTS`] and [`MAX_RUNNER_STEPS`].
#[derive(Default)]
pub(crate) struct Bindings {
    slots: BTreeMap<[u8; 32], Binding>,
    /// The number the next slot is made with: the oldest slot holds the least.
    made: u64,
    /// The handles of slots forgotten for the bounds, the oldest first, and the same handles as a set.
    forgotten: (VecDeque<[u8; 32]>, BTreeSet<[u8; 32]>),
}

/// One START's slot: the act bound to it, its live instance and the import its guest asked first at each step.
struct Binding {
    act: [u8; 32],
    /// The act's call: its commit having landed ends the slot.
    call: CallId,
    /// When the slot was made, among the slots of this open Gate.
    made: u64,
    /// The START request the kept steps belong to (its digest).
    start: Id,
    imports: Vec<Name>,
    /// Bumped by each START on the slot: the instance is made from it, so an older one reaches nothing.
    generation: u32,
    instance: RunnerInstance,
    /// The step the live guest waits on; `None` when no guest of this slot waits.
    waits: Option<u32>,
    /// The act's body last returned an answer that waits on nothing: the slot goes once the act's commit is found landed.
    answered: bool,
    /// The digest of the import first asked (its name with its arguments) at each step.
    steps: BTreeMap<u32, Id>,
    /// What the guest that asked them was told of its run.
    values: Option<RunValues>,
    /// Manifest recorded when this slot's guest was admitted (`sandbox.manifest`, SBX-N1).
    manifest: Option<RunnerManifest>,
}

impl Bindings {
    /// Manifest recorded for `instance`, if an admitted guest ran under it.
    #[allow(dead_code)]
    pub(crate) fn manifest_of(&self, instance: &RunnerInstance) -> Option<&RunnerManifest> {
        self.slots
            .values()
            .find(|b| b.instance == *instance)
            .and_then(|b| b.manifest.as_ref())
    }

    /// The handle and the binding whose live instance is `instance`, when `act` started it.
    fn of(
        &mut self,
        act: &[u8; 32],
        instance: &RunnerInstance,
    ) -> Option<([u8; 32], &mut Binding)> {
        self.slots
            .iter_mut()
            .find(|(_, b)| b.instance == *instance && b.act == *act)
            .map(|(handle, b)| (*handle, b))
    }

    /// Binds a START of `act` (its call `call`) to the slot `handle` and makes the slot's new instance, ending the guest
    /// the slot left waiting. The step answered instead, and nothing started, when the START is no replay of what the slot
    /// keeps: another act or another request on a slot with kept steps, or a slot forgotten for the bounds.
    fn start(
        &mut self,
        handle: [u8; 32],
        (act, call): ([u8; 32], CallId),
        start: &RunnerStart,
        boot: &[u8; 32],
        local: &mut dyn LocalRunner,
    ) -> Result<RunnerInstance, RunnerStep> {
        let diverged = RunnerStep::Trapped {
            word: runner::REPLAY_DIVERGED,
        };
        if self.forgotten.1.contains(&handle) {
            return Err(diverged);
        }
        let begun = digest(PURPOSE_RUNNER_START, &[&start.encode()]);
        let made = self.made;
        let binding = self.slots.entry(handle).or_insert_with(|| Binding {
            act,
            call,
            made,
            start: begun,
            imports: Vec::new(),
            generation: 0,
            instance: RunnerInstance::new([0; 32]),
            waits: None,
            answered: false,
            steps: BTreeMap::new(),
            values: None,
            manifest: None,
        });
        self.made += u64::from(binding.made == made);
        // A START on the slot replaces its guest: the one left waiting ends, and a new instance is made.
        if binding.waits.take().is_some() {
            local.drop_guest(
                binding.act,
                &RunnerDrop {
                    instance: binding.instance,
                },
            );
        }
        if (binding.act, binding.start) != (act, begun) && !binding.steps.is_empty() {
            return Err(diverged);
        }
        binding.generation = binding.generation.saturating_add(1);
        (
            binding.act,
            binding.start,
            binding.imports,
            binding.answered,
        ) = (act, begun, start.imports.clone(), false);
        binding.manifest = None;
        binding.instance = RunnerInstance::new(
            *digest(
                PURPOSE_RUNNER_INSTANCE,
                &[&handle, boot, &binding.generation.to_le_bytes()],
            )
            .as_bytes(),
        );
        Ok(binding.instance)
    }

    /// The body of `act` ended: no guest of it is left waiting. One that `answered` marks its slots to go once the act's
    /// commit is found landed. The answer of a read is `kept` nowhere it could be found: its slots go now.
    fn end_act(
        &mut self,
        act: [u8; 32],
        (answered, kept): (bool, bool),
        mut local: Option<&mut (dyn LocalRunner + 'static)>,
    ) {
        for binding in self.slots.values_mut().filter(|b| b.act == act) {
            if let (Some(_), Some(local)) = (binding.waits.take(), local.as_deref_mut()) {
                local.drop_guest(
                    act,
                    &RunnerDrop {
                        instance: binding.instance,
                    },
                );
            }
            binding.answered = answered;
        }
        if answered && !kept {
            self.slots.retain(|_, b| b.act != act);
        }
    }

    /// Forgets the slots of acts whose commit has landed (an act that ends refused or held keeps them: it may run again).
    fn forget_landed(&mut self, now: &dyn View) {
        if self.slots.values().any(|b| b.answered) {
            self.slots.retain(|_, b| {
                !b.answered
                    || crate::commit::find_call(now, &b.call).is_none_or(|kept| {
                        matches!(kept.end, ReceiptEnd::Refused | ReceiptEnd::Held)
                    })
            });
        }
    }

    /// Past [`MAX_RUNNER_SLOTS`] or [`MAX_RUNNER_STEPS`], forgets the oldest slots (a slot that kept steps leaves its
    /// handle, so its re-run's START answers [`runner::REPLAY_DIVERGED`]), and the oldest forgotten handles.
    fn forget_past_the_bounds(&mut self, local: &mut dyn LocalRunner) {
        let steps = |slots: &BTreeMap<[u8; 32], Binding>| {
            slots.values().map(|b| b.steps.len()).sum::<usize>()
        };
        while self.slots.len() > MAX_RUNNER_SLOTS || steps(&self.slots) > MAX_RUNNER_STEPS {
            let Some(oldest) = self
                .slots
                .iter()
                .min_by_key(|(_, b)| b.made)
                .map(|(handle, _)| *handle)
            else {
                break;
            };
            let gone = self.slots.remove(&oldest).expect("found above");
            if gone.waits.is_some() {
                local.drop_guest(
                    gone.act,
                    &RunnerDrop {
                        instance: gone.instance,
                    },
                );
            }
            if !gone.steps.is_empty() {
                self.forgotten.0.push_back(oldest);
                self.forgotten.1.insert(oldest);
            }
        }
        while self.forgotten.0.len() > MAX_RUNNER_STEPS {
            let gone = self.forgotten.0.pop_front().expect("not empty");
            self.forgotten.1.remove(&gone);
        }
    }
}

fn digest(purpose: Purpose, parts: &[&[u8]]) -> Id {
    Id::of(purpose, parts)
}

fn not_waiting(what: &str) -> Refusal {
    Refusal::new(
        runner::STEP_NOT_WAITING,
        format!("no guest of this act waits at this step: {what}"),
    )
}

/// Legacy in-program fences have no budget reporting hook. Zero denotes an unknown
/// bound here only; the sandbox interpreter always records both actual limits at load.
fn fallback_manifest(
    ctx: &OwnedFenceLoadContext,
    policy: Option<&FencePolicyDecl>,
) -> RunnerManifest {
    let mut labels = Vec::new();
    if let Some(policy) = policy {
        if !ctx.in_program_proved {
            labels.push(policy.label_fence_unproven.clone());
        }
        if ctx.origin == GuestOrigin::Foreign && ctx.start.fence == runner::FENCE_IN_PROGRAM {
            labels.push(policy.label_foreign_code_reaches_the_engine.clone());
        }
    }
    let network = match ctx.origin {
        GuestOrigin::Own => "none",
        GuestOrigin::Foreign => match ctx.network.as_ref() {
            Some(Value::Name(name)) => match name.as_str() {
                "relay" => "relay",
                "direct" => "direct",
                _ => "none",
            },
            _ => "none",
        },
    };
    RunnerManifest {
        fence: ctx.start.fence.clone(),
        proved: ctx.in_program_proved,
        guest: ctx.start.guest,
        fuel: 0,
        memory_bytes: 0,
        network: Name::parse(network).expect("a network value name"),
        labels,
    }
}

impl GateCalls<'_> {
    /// The binding of the act that calls: the same act (also when its body runs again), pack, pin, place, try and
    /// run give the same bytes, any other gives other bytes.
    fn runner_act(&self, gate: &Gate) -> [u8; 32] {
        let pin = gate.tables.pins.iter().find(|p| p.name == self.pack);
        let first = self.chain.first().map(|h| h.id);
        let bound = core_rows::form::encode(&(
            &self.pack,
            pin,
            &self.place,
            first,
            &self.work_of_try,
            &self.run,
            &self.run_cut,
        ))
        .expect("plain data: names, ids and a place");
        *Id::of(PURPOSE_RUNNER_ACT, &[&self.slot_base(&[]), &bound]).as_bytes()
    }

    /// Builds the [`OwnedFenceLoadContext`] for a START from the calling act's origin,
    /// in-force fence-policy Settings (at this act's place and machine), and host readiness.
    fn build_fence_load_context(
        &self,
        gate: &Gate,
        now: &dyn View,
        start: &RunnerStart,
    ) -> OwnedFenceLoadContext {
        let mut ctx = OwnedFenceLoadContext {
            origin: runner::guest_origin().unwrap_or(GuestOrigin::Foreign),
            start: start.clone(),
            foreign_fence: None,
            unproven_fence: None,
            unproven_fence_payment_keys: None,
            network: None,
            in_program_proved: runner::in_program_proved(),
        };
        let Some((_, policy)) = gate.tables.fence_policy.as_ref() else {
            return ctx;
        };
        // The fence and payment keys are machine settings, but a project's network
        // setting can be stricter than the vault's. Never skip an unreadable parent.
        let chain = match self.place.project {
            core_rows::scope::Axis::One(project) => {
                let Ok(chain) = core_project::parent_chain(now, core_project::ProjectId(project))
                else {
                    return ctx;
                };
                chain
            }
            core_rows::scope::Axis::Whole => core_scope::ParentChain::alone(self.place),
        };
        let at = core_setting::ReadAt {
            chain,
            machine: Some(gate.machine),
            ..core_setting::ReadAt::vault()
        };
        let read_key = |key: &Name| {
            gate.tables.keys.get(key)?;
            core_setting::value_in_force(now, &gate.tables.keys, key, &at)
                .ok()
                .map(|in_force| in_force.value)
        };
        ctx.foreign_fence = read_key(&policy.foreign_fence);
        ctx.unproven_fence = read_key(&policy.unproven_fence);
        ctx.unproven_fence_payment_keys = read_key(&policy.unproven_fence_payment_keys);
        ctx.network = read_key(&policy.network);
        ctx
    }

    /// What the guest of a START is told of its run: what the calling body says of a run that it keeps, else the time
    /// the core gave this act and a seed of the act's own.
    fn run_values(&self, slot: &CallId) -> RunValues {
        runner::run_values().unwrap_or_else(|| RunValues {
            unix_ms: self.times.recording.0,
            seed: *digest(PURPOSE_RUNNER_SEED, &[&self.random.0, &slot.0.to_stored()]).as_bytes(),
        })
    }

    /// Need G23: at the end of the body's run, no guest it started is left waiting in the runner (a re-run replays it
    /// under a new instance). The steps of a write's slots stay until its commit is found landed: `answered` (the body
    /// answered and waits on nothing) marks them to go then, never sooner; an act that ends refused or held keeps them.
    /// A read that answered leaves none ([`Bindings::end_act`]).
    pub(crate) fn end_guests(&self, answered: bool) {
        if !self
            .header
            .declared
            .contains(&PortCall::new(runner::PORT, runner::START))
        {
            return;
        }
        let Ok(mut gate) = self.gate.try_borrow_mut() else {
            return;
        };
        let (act, now) = (self.runner_act(&gate), gate.store.snapshot());
        let verb = gate.tables.verbs.get(&self.header.act.verb);
        let kept = verb.is_none_or(|verb| verb.decl.is_write());
        let Gate { ports, runner, .. } = &mut **gate;
        runner.forget_landed(&now);
        runner.end_act(act, (answered, kept), ports.runner.as_deref_mut());
    }

    /// One call of the runner port, after its line was found declared and its slot taken.
    pub(super) fn runner_call(
        &self,
        gate: &mut Gate,
        call: &PortCall,
        slot: CallId,
        request: &[u8],
    ) -> Result<PortAnswer, Refusal> {
        if let Some(filler) = &call.filler {
            return Err(Refusal::new(
                crate::words::NOT_AVAILABLE_HERE,
                format!(
                    "the port {} is filled by the host's runner of guests, and the call names the pack {filler} as its filler",
                    call.port
                ),
            ));
        }
        if call.at.is_some() {
            return Err(Refusal::new(
                crate::words::NOT_AVAILABLE_HERE,
                format!(
                    "a guest of the port {} runs at the place of the act that starts it, and the call names another",
                    call.port
                ),
            ));
        }
        self.route_through(gate, &call.port, None)?;
        if let Some(bound) = &self.frozen_run_bound {
            let read = gate.read_state(self.times);
            let _ = super::super::run_proposal::resolve_frozen_cut(&read, bound)?;
        } else if let Some(cut_ref) = &self.run_cut {
            let read = gate.read_state(self.times);
            let _ = super::super::run_cut::verify_ref(&read, cut_ref)?;
        }
        let (act, boot) = (self.runner_act(gate), *gate.boot.as_bytes());
        let unreadable = || {
            Refusal::new(
                crate::words::INPUT_UNREADABLE,
                format!("the request of {} is not its form", call.operation),
            )
        };
        let Some(mut local) = gate.ports.runner.take() else {
            return Err(Refusal::new(
                crate::words::NOT_AVAILABLE_HERE,
                "this host runs no guest: it handed the vault no runner",
            ));
        };
        let active_steps = gate.steps_now.as_ref().map(|(_, steps)| steps.clone());
        local.read_bounds(&|key| gate.machine_setting_in_force(key));
        local.observe_steps(active_steps);
        gate.ports.runner = Some(local);
        let result = (|| -> Result<PortAnswer, Refusal> {
            let (handle, step) = if call.operation == runner::START {
                let start = RunnerStart::read(request).ok_or_else(unreadable)?;
                // The code is bytes this act staged in this act (a part whose staging was refused is none) and the Store
                // still holds staged, never bytes by a hash alone.
                let hash = BlobHash(start.guest.0);
                let code = match self.staged.borrow().get(&hash) {
                    Some(part) => match part.ephemeral_bytes() {
                        Some(bytes) => Some(bytes.to_vec()),
                        None => crate::commit::staged_blob(gate, &hash)?,
                    },
                    None => None,
                };
                let Some(code) = code else {
                    return Err(Refusal::new(
                        runner::GUEST_NOT_STAGED,
                        "the guest names no bytes this act staged",
                    ));
                };
                let now = gate.store.snapshot();
                let mut load_ctx = self.build_fence_load_context(gate, &now, &start);
                let Gate {
                    ports,
                    runner,
                    tables,
                    ..
                } = &mut *gate;
                let local = ports.runner.as_deref_mut().expect("checked above");
                if let Some(proved) = local.host_in_program_proved() {
                    load_ctx.in_program_proved = proved;
                }
                runner.forget_landed(&now);
                let handle = *digest(
                    PURPOSE_RUNNER_HANDLE,
                    &[&self.random.0, &slot.0.to_stored()],
                )
                .as_bytes();
                match runner.start(handle, (act, self.outer), &start, &boot, local) {
                    Ok(instance) => {
                        let binding = runner.slots.get_mut(&handle).expect("bound above");
                        let values = binding.told(self.run_values(&slot));
                        let legacy = (start.fence == runner::FENCE_IN_PROGRAM).then(|| {
                            fallback_manifest(
                                &load_ctx,
                                tables.fence_policy.as_ref().map(|(_, p)| p),
                            )
                        });
                        let starts = || local.start(act, instance, &start, &code);
                        let (step, recorded) = runner::with_manifest(|| {
                            runner::with_fence_load_context(load_ctx, || {
                                runner::with_run_values(values, starts)
                            })
                        });
                        binding.manifest = recorded.or_else(|| {
                            legacy.filter(|_| {
                                matches!(step, RunnerStep::Done { .. } | RunnerStep::Import { .. })
                            })
                        });
                        if let Some(manifest) = &binding.manifest {
                            runner::record_manifest(manifest.clone());
                        }
                        (handle, step)
                    }
                    Err(diverged) => return Ok(PortAnswer::Answered(diverged.encode())),
                }
            } else if call.operation == runner::RESUME {
                let resume = RunnerResume::read(request).ok_or_else(unreadable)?;
                let Gate { ports, runner, .. } = &mut *gate;
                let Some((handle, binding)) = runner.of(&act, &resume.instance) else {
                    return Err(not_waiting("no such instance of this act"));
                };
                if binding.waits != Some(resume.step) {
                    return Err(not_waiting("the guest waits on another step, or on none"));
                }
                // The guest is handed the answer of THIS run, never one kept from an earlier run: bytes the Gate withholds
                // today (a `DoneNotAtHand`, a row erased during a hold) reach no guest. A replay that then asks otherwise
                // is ended by `after`.
                binding.waits = None;
                (
                    handle,
                    ports
                        .runner
                        .as_deref_mut()
                        .expect("checked above")
                        .resume(act, &resume),
                )
            } else if call.operation == runner::DROP {
                let drop = RunnerDrop::read(request).ok_or_else(unreadable)?;
                let Gate { ports, runner, .. } = &mut *gate;
                if let Some((_, binding)) = runner.of(&act, &drop.instance)
                    && binding.waits.take().is_some()
                {
                    ports
                        .runner
                        .as_deref_mut()
                        .expect("checked above")
                        .drop_guest(act, &drop);
                }
                return Ok(PortAnswer::Answered(Vec::new()));
            } else {
                return Err(Refusal::new(
                    crate::words::NOT_AVAILABLE_HERE,
                    format!("the port {} has no operation {}", call.port, call.operation),
                ));
            };
            let Gate { ports, runner, .. } = &mut *gate;
            let local = ports.runner.as_deref_mut().expect("checked above");
            let binding = runner.slots.get_mut(&handle).expect("bound above");
            let step = binding.after(step);
            // A guest that waits on no import of the caller's is ended (one the runner ended already: nothing to do).
            if binding.waits.is_none() {
                local.drop_guest(
                    act,
                    &RunnerDrop {
                        instance: binding.instance,
                    },
                );
            }
            runner.forget_past_the_bounds(local);
            Ok(PortAnswer::Answered(step.encode()))
        })();
        if let Some(local) = gate.ports.runner.as_deref_mut() {
            local.observe_steps(None);
        }
        result
    }
}

impl Binding {
    /// What this START's guest is told of its run: `values`, or, where the slot keeps steps, what the guest that asked
    /// them was told. A re-run comes at a later time, and a guest may ask with its clock in its arguments.
    fn told(&mut self, values: RunValues) -> RunValues {
        if self.steps.is_empty() {
            self.values = None;
        }
        *self.values.get_or_insert(values)
    }

    /// The step the runner answered, as the caller is handed it: an import the START does not name, or one that is
    /// not the import first asked at its step, ends the guest with its word before the caller sees it.
    fn after(&mut self, step: RunnerStep) -> RunnerStep {
        let RunnerStep::Import {
            instance,
            step: n,
            import,
            args,
        } = step
        else {
            return step;
        };
        if instance != self.instance || !self.imports.contains(&import) {
            return RunnerStep::Trapped {
                word: runner::IMPORT_NOT_NAMED,
            };
        }
        let asked = digest(PURPOSE_RUNNER_ASKED, &[import.as_str().as_bytes(), &args]);
        if *self.steps.entry(n).or_insert(asked) != asked {
            return RunnerStep::Trapped {
                word: runner::REPLAY_DIVERGED,
            };
        }
        self.waits = Some(n);
        RunnerStep::Import {
            instance,
            step: n,
            import,
            args,
        }
    }
}

#[cfg(test)]
#[path = "runner_tests.rs"]
mod tests;

#[cfg(test)]
mod fence_context_tests {
    use super::*;
    use core_pack_api::ContentHash;

    #[test]
    fn fallback_manifest_records_provenance_network_and_taint_labels() {
        let policy = FencePolicyDecl {
            foreign_fence: Name::new("test_fence.foreign.fence"),
            unproven_fence: Name::new("test_fence.unproven_fence"),
            unproven_fence_payment_keys: Name::new("test_fence.unproven_fence.payment_keys"),
            network: Name::new("test_fence.network"),
            label_fence_unproven: Name::new("test_fence.fence_unproven"),
            label_foreign_code_reaches_the_engine: Name::new(
                "test_fence.foreign_code_reaches_the_engine",
            ),
        };
        let start = RunnerStart::new(
            ContentHash::of(b"guest"),
            vec![],
            runner::FENCE_IN_PROGRAM,
            vec![],
        );
        let own_proved = OwnedFenceLoadContext {
            origin: GuestOrigin::Own,
            start: start.clone(),
            foreign_fence: None,
            unproven_fence: None,
            unproven_fence_payment_keys: None,
            network: Some(Value::Name(Name::new("direct"))),
            in_program_proved: true,
        };
        let m_own = fallback_manifest(&own_proved, Some(&policy));
        assert_eq!(m_own.fence, runner::FENCE_IN_PROGRAM);
        assert!(m_own.proved);
        assert_eq!(m_own.guest, start.guest);
        assert_eq!(m_own.network, Name::new("none"));
        assert!(m_own.labels.is_empty());

        let foreign_unproved = OwnedFenceLoadContext {
            origin: GuestOrigin::Foreign,
            start,
            foreign_fence: Some(Value::Name(Name::new("in_program"))),
            unproven_fence: Some(Value::Name(Name::new("run_labelled"))),
            unproven_fence_payment_keys: None,
            network: Some(Value::Name(Name::new("relay"))),
            in_program_proved: false,
        };
        let m_foreign = fallback_manifest(&foreign_unproved, Some(&policy));
        assert!(!m_foreign.proved);
        assert_eq!(m_foreign.network, Name::new("relay"));
        assert_eq!(
            m_foreign.labels,
            vec![
                policy.label_fence_unproven.clone(),
                policy.label_foreign_code_reaches_the_engine.clone(),
            ]
        );

        let m_none = fallback_manifest(&foreign_unproved, None);
        assert!(!m_none.proved);
        assert_eq!(m_none.network, Name::new("relay"));
        assert!(m_none.labels.is_empty());
    }
}
