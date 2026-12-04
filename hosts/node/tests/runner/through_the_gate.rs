//! The runner port through the base host and the real Gate (need G23, run J1): a pack's verb starts a guest of the
//! test's interpreter (`super::LinesFence`) with `CoreCalls::call_port`, answers its imports and drops it. Each test
//! proves a promise or a door of the Gate's join.

use super::{LINES, LinesFence, SEARCH};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_gate::tick::TickBudget;
use core_gate::types::{CallAnswer, CallId, LocalRunner};
use core_pack_api::rows::store::View;
use core_pack_api::runner::{self, GUEST_NOT_STAGED, STEP_NOT_WAITING};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, ContentHash, CoreCalls, Declaration, HookOutcome, HookPoint, ImportAnswer, Pin, PortAnswer, PortCall, RunnerDrop, RunnerInstance, RunnerResume, RunnerStart, RunnerStep, VerbDecl, Version};
use core_pack_api::rows::scope::Place;
use host_node::Host;
use core_pack_api::{GuestStep, InProgramFence, InProgramGuest};
use host_node::runner::{BoundedRunner, Runner, RunnerBudget};
use proofs_host::Machine;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const PACK: Name = Name::new("guests");
const RUN: Name = Name::new("guests.run");

/// One thing the verb's body does, in order.
#[derive(Clone, Debug, Serialize, Deserialize)]
enum Do {
    /// Stages the plan's code and STARTs a guest of it.
    Start,
    /// STARTs a guest by the hash of code this act never staged.
    StartUnstaged,
    /// Stages the plan's code and STARTs a guest of it behind [`FLIPS`].
    StartFlips,
    /// RESUMEs the last import with the output `run-<n>`, n the number of this body's run.
    Answer,
    /// RESUMEs the last import refused in the body's first run, else as [`Do::Answer`].
    RefuseOnFirstRunElseAnswer,
    /// RESUMEs the last instance at `step` (a step the guest may not wait on), output `run-<n>`.
    AnswerAt { step: u32 },
    /// RESUMEs a made-up instance at step 1.
    AnswerForged,
    /// Keeps the last instance in the body's memory, across acts and reopens, unless one is kept already.
    KeepFirst,
    /// RESUMEs the kept instance at `step`.
    AnswerKept { step: u32 },
    /// DROPs the last instance.
    Drop,
    /// Ends the act refused, in the body's first run only.
    RefuseOnFirstRun,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Plan {
    code: String,
    does: Vec<Do>,
}

/// What each port call answered: the step's bytes (empty for a DROP), or the refusal's word.
type Seen = Vec<Result<Vec<u8>, String>>;

/// An interpreter that is not the same twice: its guest asks `code.tool.search` with the number of guests it loaded
/// so far, and ends with the answer.
#[derive(Default)]
struct Flips(AtomicUsize);
const FLIPS: Name = Name::new("test.fence.flips");

struct Flipped(Option<Vec<u8>>);

impl InProgramGuest for Flipped {
    fn step(&mut self, answer: Option<ImportAnswer>, _fuel: &mut u64) -> GuestStep {
        match (answer, self.0.take()) {
            (None, Some(args)) => GuestStep::Import { import: SEARCH, args },
            (Some(ImportAnswer::Answered { output }), _) => GuestStep::Done { output },
            _ => GuestStep::Trapped { word: Name::new("test.guest_trapped") },
        }
    }
}

impl InProgramFence for Flips {
    fn load(&self, _code: &[u8], _input: &[u8], _fuel: &mut u64) -> Result<Box<dyn InProgramGuest>, Name> {
        let loads = self.0.fetch_add(1, Ordering::SeqCst) + 1;
        Ok(Box::new(Flipped(Some(loads.to_string().into_bytes()))))
    }
}

/// The test pack's body: it keeps the number of its runs and the instance [`Do::KeepFirst`] kept; and the number of
/// guests the host's runner holds after its last step ([`Watched`]).
#[derive(Default)]
struct Guests {
    runs: AtomicU32,
    kept: Mutex<Option<RunnerInstance>>,
    in_the_runner: AtomicUsize,
}

/// The host's runner, watched: after each call the number of guests it holds is written down.
struct Watched(BoundedRunner, Arc<Guests>);

impl Watched {
    fn count(&self) {
        self.1.in_the_runner.store(self.0.runner.waiting(), Ordering::SeqCst);
    }
}

impl LocalRunner for Watched {
    fn start(&mut self, act: [u8; 32], instance: RunnerInstance, start: &RunnerStart, code: &[u8]) -> RunnerStep {
        let step = self.0.start(act, instance, start, code);
        self.count();
        step
    }
    fn resume(&mut self, act: [u8; 32], resume: &RunnerResume) -> RunnerStep {
        let step = self.0.resume(act, resume);
        self.count();
        step
    }
    fn drop_guest(&mut self, act: [u8; 32], drop: &RunnerDrop) {
        self.0.drop_guest(act, drop);
        self.count();
    }
}

fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let mut run = VerbDecl::read(RUN, Name::new("guests.plan"), Name::new("guests.seen"));
    run.ports = [runner::START, runner::RESUME, runner::DROP].map(|op| PortCall::new(runner::PORT, op)).to_vec();
    d.verbs = vec![run];
    d
}

fn port(op: Name) -> PortCall {
    PortCall::new(runner::PORT, op)
}

/// The body handed to the host: the shared [`Guests`], which the test reads.
struct Body(Arc<Guests>);

impl CompiledBody for Body {
    fn pin(&self) -> Pin {
        declaration().pin()
    }

    fn call(&self, _name: &Name, _cx: &ActContext, _view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let plan: Plan = postcard::from_bytes(&postcard::from_bytes::<ActInput>(input).expect("the frame").args).expect("the plan");
        let run = self.0.runs.fetch_add(1, Ordering::SeqCst) + 1;
        let output = format!("run-{run}").into_bytes();
        let (mut seen, mut last) = (Seen::new(), None::<RunnerStep>);
        let call = |op: Name, request: Vec<u8>, seen: &mut Seen| match core.call_port(&port(op), &request, None) {
            PortAnswer::Answered(bytes) => {
                seen.push(Ok(bytes.clone()));
                RunnerStep::read(&bytes)
            }
            PortAnswer::Refused(refusal) => {
                seen.push(Err(refusal.word.as_str().to_string()));
                None
            }
            other => panic!("the runner answers or refuses: {other:?}"),
        };
        let instance = |step: &Option<RunnerStep>| match step {
            Some(RunnerStep::Import { instance, .. }) => *instance,
            _ => RunnerInstance::new([0; 32]),
        };
        for does in plan.does {
            let resume = |instance, step| RunnerResume { instance, step, import_answer: ImportAnswer::Answered { output: output.clone() } }.encode();
            match does {
                Do::Start | Do::StartUnstaged | Do::StartFlips => {
                    let (guest, fence) = match does {
                        Do::Start => (ContentHash(core.stage_blob(plan.code.as_bytes())?.0), LINES),
                        Do::StartFlips => (ContentHash(core.stage_blob(plan.code.as_bytes())?.0), FLIPS),
                        _ => (ContentHash::of(b"done\n"), LINES),
                    };
                    let start = RunnerStart::new(guest, b"in".to_vec(), fence, vec![SEARCH]);
                    last = call(runner::START, start.encode(), &mut seen).or(last);
                }
                Do::Answer | Do::RefuseOnFirstRunElseAnswer => {
                    let answer = match does {
                        Do::RefuseOnFirstRunElseAnswer if run == 1 => ImportAnswer::Refused { word: Name::new("guests.import_refused") },
                        _ => ImportAnswer::Answered { output: output.clone() },
                    };
                    let resume = last.as_ref().and_then(|step| step.resume_with(answer)).expect("a guest waits");
                    last = call(runner::RESUME, resume.encode(), &mut seen).or(last);
                }
                Do::AnswerAt { step } => last = call(runner::RESUME, resume(instance(&last), step), &mut seen).or(last),
                Do::AnswerForged => {
                    call(runner::RESUME, resume(RunnerInstance::new([7; 32]), 1), &mut seen);
                }
                Do::KeepFirst => {
                    self.0.kept.lock().expect("the kept instance").get_or_insert(instance(&last));
                }
                Do::AnswerKept { step } => {
                    let kept = self.0.kept.lock().expect("the kept instance").expect("an instance was kept");
                    call(runner::RESUME, resume(kept, step), &mut seen);
                }
                Do::Drop => {
                    call(runner::DROP, RunnerDrop { instance: instance(&last) }.encode(), &mut seen);
                }
                Do::RefuseOnFirstRun if run == 1 => return Err(Refusal::new(Name::new("guests.first_run_refused"), "the first run ends refused")),
                Do::RefuseOnFirstRun => {}
            }
        }
        Ok(Answer { output: postcard::to_allocvec(&seen).expect("plain data"), ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// The vault of `m` opened with the test pack and a runner of the test's interpreter that no earlier open made: what
/// a host does at each open.
fn open(m: &Machine, guests: &Arc<Guests>) -> Host {
    let mut opening = m.opening();
    opening.compiled = vec![declaration()];
    opening.bodies = vec![Arc::new(Body(guests.clone()))];
    let fences: Vec<(Name, Arc<dyn InProgramFence>)> = vec![(LINES, Arc::new(LinesFence::default())), (FLIPS, Arc::new(Flips::default()))];
    let runner = Runner::new(fences).expect("an interpreter's name");
    let budget = RunnerBudget { fuel: 1_000, step: Duration::from_secs(5), setting: Name::new("test.runner_step_budget") };
    opening.ports.runner = Some(Box::new(Watched(BoundedRunner { runner, budget }, guests.clone())));
    proofs_host::open(opening)
}

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.host.runner"), &[b"home"]))
}

/// The vault with the test pack installed.
fn installed(m: &Machine, guests: &Arc<Guests>) -> Host {
    let mut host = open(m, guests);
    let install = ActInput { args: declaration().encode(), ..ActInput::default() }.encode();
    let answer = host.call_with_this_machines_key(CallId::of(&[b"install guests"]), Name::new("pack.install"), install, core_vault::log::log_place());
    assert!(matches!(answer, Some(CallAnswer::Done { .. })), "the pack installs: {answer:?}");
    m.later(100);
    host.tick(TickBudget::default());
    host
}

/// One act of the Owner with the plan, by the call id `call` (the same id runs the same act again after a refusal).
fn act(m: &Machine, host: &mut Host, call: &str, plan: &Plan) -> Result<Seen, Name> {
    m.later(10);
    let frame = ActInput { args: postcard::to_allocvec(plan).expect("plain data"), ..ActInput::default() }.encode();
    match host.call_with_this_machines_key(CallId::of(&[call.as_bytes()]), RUN, frame, home()).expect("the Owner's key") {
        CallAnswer::Done { output, .. } => Ok(postcard::from_bytes(&output).expect("what the body saw")),
        CallAnswer::Refused { refusal, .. } => Err(refusal.word),
        other => panic!("done or refused: {other:?}"),
    }
}

fn step(seen: &Result<Vec<u8>, String>) -> RunnerStep {
    RunnerStep::read(seen.as_ref().expect("answered")).expect("a step")
}

fn refused_with(seen: &Result<Vec<u8>, String>, word: Name) {
    assert_eq!(seen.as_ref().err().map(String::as_str), Some(word.as_str()), "refused with {word}");
}

const TWO_IMPORTS: &str = "import code.tool.search\nimport code.tool.search\ndone";

fn plan(does: Vec<Do>) -> Plan {
    Plan { code: TWO_IMPORTS.into(), does }
}

/// The promise: a guest a pack's verb starts runs in the host's interpreter, each import comes back to that verb as
/// the answer of its own call, the verb's answer resumes it, and it ends with its output. A guest dropped while it
/// waits is gone: a resume of it reaches nothing.
#[test]
fn a_guest_asks_its_imports_of_the_act_that_started_it_and_is_resumed_and_dropped() {
    let (m, guests) = (Machine::new(), Arc::new(Guests::default()));
    let mut host = installed(&m, &guests);
    let seen = act(&m, &mut host, "run", &plan(vec![Do::Start, Do::Answer, Do::Answer, Do::Start, Do::Drop, Do::AnswerAt { step: 1 }])).expect("done");
    let RunnerStep::Import { instance, step: 1, import, args } = step(&seen[0]) else { panic!("the first import: {seen:?}") };
    assert_eq!((import, args), (SEARCH, b"in".to_vec()), "the import and its arguments come back to the caller");
    assert!(matches!(step(&seen[1]), RunnerStep::Import { instance: i, step: 2, ref args, .. } if i == instance && args == b"run-1"), "the answer resumed the guest: {seen:?}");
    assert_eq!(step(&seen[2]), RunnerStep::Done { output: b"run-1".to_vec() });
    let RunnerStep::Import { instance: second, .. } = step(&seen[3]) else { panic!("a second guest: {seen:?}") };
    assert_ne!(second, instance, "another START, another instance");
    assert_eq!(seen[4], Ok(Vec::new()), "the drop answers empty bytes");
    refused_with(&seen[5], STEP_NOT_WAITING);
}

/// The doors: a made-up instance, another act's instance and an answer to a step the guest does not wait on reach no
/// guest, and the guest that waits waits on, untouched. Code the act did not stage runs nothing.
#[test]
fn a_forged_instance_another_acts_instance_a_replayed_step_and_unstaged_code_reach_no_guest() {
    let (m, guests) = (Machine::new(), Arc::new(Guests::default()));
    let mut host = installed(&m, &guests);
    let first = act(&m, &mut host, "first act", &plan(vec![Do::Start, Do::KeepFirst])).expect("done");
    assert!(matches!(step(&first[0]), RunnerStep::Import { .. }), "{first:?}");
    let seen = act(&m, &mut host, "second act", &plan(vec![Do::AnswerKept { step: 1 }, Do::AnswerForged, Do::Start, Do::Answer, Do::AnswerAt { step: 1 }, Do::Answer, Do::StartUnstaged])).expect("done");
    refused_with(&seen[0], STEP_NOT_WAITING);
    refused_with(&seen[1], STEP_NOT_WAITING);
    assert!(matches!(step(&seen[3]), RunnerStep::Import { step: 2, .. }), "{seen:?}");
    refused_with(&seen[4], STEP_NOT_WAITING);
    assert_eq!(step(&seen[5]), RunnerStep::Done { output: b"run-2".to_vec() }, "the guest waited on at its step, untouched");
    refused_with(&seen[6], GUEST_NOT_STAGED);
}

/// The replay rule: the same act run again (after a refusal) starts its guest again under a NEW instance, so a
/// resume kept from the first run reaches nothing, and each step is handed the FIRST answer given at it, whatever
/// the re-run answers.
#[test]
fn a_rerun_replaces_its_guest_under_a_new_instance_and_hands_each_step_its_first_answer() {
    let (m, guests) = (Machine::new(), Arc::new(Guests::default()));
    let mut host = installed(&m, &guests);
    let does = plan(vec![Do::Start, Do::Answer, Do::KeepFirst, Do::RefuseOnFirstRun, Do::AnswerKept { step: 2 }, Do::Answer]);
    assert_eq!(act(&m, &mut host, "replayed", &does), Err(Name::new("guests.first_run_refused")));
    let kept = guests.kept.lock().expect("kept").expect("the first run kept its instance");
    let seen = act(&m, &mut host, "replayed", &does).expect("the second run is done");
    let RunnerStep::Import { instance, step: 2, args, .. } = step(&seen[1]) else { panic!("{seen:?}") };
    assert_ne!(instance, kept, "a replacing START makes a new instance");
    assert_eq!(args, b"run-1".to_vec(), "the guest was handed the first run's answer at step 1, not the second's");
    refused_with(&seen[2], STEP_NOT_WAITING);
    assert_eq!(step(&seen[3]), RunnerStep::Done { output: b"run-2".to_vec() });
}

/// The promise: no guest outlives the run of the act that started it. A guest left waiting by an act that answers,
/// or by one that is refused, is ended when the act's body returns.
#[test]
fn a_guest_never_outlives_the_run_of_its_act() {
    let (m, guests) = (Machine::new(), Arc::new(Guests::default()));
    let mut host = installed(&m, &guests);
    assert_eq!(act(&m, &mut host, "refused", &plan(vec![Do::Start, Do::RefuseOnFirstRun])), Err(Name::new("guests.first_run_refused")));
    assert_eq!(guests.in_the_runner.load(Ordering::SeqCst), 0, "none waits after the act was refused");
    let seen = act(&m, &mut host, "left waiting", &plan(vec![Do::Start, Do::Start])).expect("done");
    assert!(seen.iter().all(|s| matches!(step(s), RunnerStep::Import { .. })), "two guests waited while the body ran: {seen:?}");
    assert_eq!(guests.in_the_runner.load(Ordering::SeqCst), 0, "none waits after the act answered");
}

/// The replay rule's one exception: a refusal is no effect, so a re-run that answers a step the first run refused
/// hands the guest its own answer (a Grant given since, say); a later step that then differs ends the guest, as in
/// any replay that diverges.
#[test]
fn a_refused_first_answer_gives_way_to_the_answer_of_a_rerun() {
    // Each plan in a vault of its own: the body's first run is the act's first run.
    let twice = |plan: &Plan| {
        let (m, guests) = (Machine::new(), Arc::new(Guests::default()));
        let mut host = installed(&m, &guests);
        assert_eq!(act(&m, &mut host, "refused first", plan), Err(Name::new("guests.first_run_refused")));
        act(&m, &mut host, "refused first", plan).expect("done")
    };
    let does = vec![Do::Start, Do::RefuseOnFirstRunElseAnswer, Do::RefuseOnFirstRun];
    let seen = twice(&Plan { code: "import code.tool.search\ndone".into(), does: does.clone() });
    assert_eq!(step(&seen[1]), RunnerStep::Done { output: b"run-2".to_vec() }, "the re-run's answer, not the first run's refusal");
    let seen = twice(&plan(does));
    assert_eq!(step(&seen[1]), RunnerStep::Trapped { word: runner::REPLAY_DIVERGED }, "the guest asked step 2 otherwise: {seen:?}");
}

/// The door of a replay that diverges: when the same act runs again and its guest asks at a step another import or
/// other arguments than it asked there first, the guest is ended with `REPLAY_DIVERGED` before the caller is handed
/// the import (a second effect the first run never asked for).
#[test]
fn a_replayed_guest_that_asks_otherwise_at_a_step_is_ended_before_the_caller_answers() {
    let (m, guests) = (Machine::new(), Arc::new(Guests::default()));
    let mut host = installed(&m, &guests);
    let does = plan(vec![Do::StartFlips, Do::RefuseOnFirstRun]);
    assert_eq!(act(&m, &mut host, "diverges", &does), Err(Name::new("guests.first_run_refused")));
    let seen = act(&m, &mut host, "diverges", &does).expect("done");
    assert_eq!(step(&seen[0]), RunnerStep::Trapped { word: runner::REPLAY_DIVERGED }, "{seen:?}");
    let seen = act(&m, &mut host, "another act", &does).expect("done");
    assert!(matches!(step(&seen[0]), RunnerStep::Import { .. }), "another act is no replay: {seen:?}");
}

/// The door of a host with no runner: every call of the port is refused, and nothing runs.
#[test]
fn a_host_that_hands_the_gate_no_runner_runs_no_guest() {
    let (m, guests) = (Machine::new(), Arc::new(Guests::default()));
    drop(installed(&m, &guests));
    let mut opening = m.opening();
    opening.compiled = vec![declaration()];
    opening.bodies = vec![Arc::new(Body(guests.clone()))];
    let mut host = proofs_host::open(opening);
    let seen = act(&m, &mut host, "no runner", &plan(vec![Do::Start])).expect("done");
    refused_with(&seen[0], core_gate::words::NOT_AVAILABLE_HERE);
}

/// The door of a reopen: every instance ends with the open Gate. The same act run again after a reopen meets its
/// guest under a new instance, and the instance from before the reopen reaches nothing.
#[test]
fn a_reopen_ends_every_instance() {
    let (m, guests) = (Machine::new(), Arc::new(Guests::default()));
    let mut host = installed(&m, &guests);
    let does = plan(vec![Do::Start, Do::KeepFirst, Do::RefuseOnFirstRun, Do::AnswerKept { step: 1 }]);
    assert_eq!(act(&m, &mut host, "across a reopen", &does), Err(Name::new("guests.first_run_refused")));
    host.close();
    let mut host = open(&m, &guests);
    let seen = act(&m, &mut host, "across a reopen", &does).expect("done after the reopen");
    let RunnerStep::Import { instance, step: 1, .. } = step(&seen[0]) else { panic!("{seen:?}") };
    assert_ne!(Some(instance), *guests.kept.lock().expect("kept"), "a new instance after the reopen");
    refused_with(&seen[1], STEP_NOT_WAITING);
}
