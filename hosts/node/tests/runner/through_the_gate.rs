//! The runner port through the base host and the real Gate (need G23, run J1): a pack's verb starts a guest of the
//! test's interpreter (`super::LinesFence`) with `CoreCalls::call_port`, answers its imports and drops it. Each test
//! proves a promise or a door of the Gate's join.

use super::{LINES, LinesFence, SEARCH};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_gate::tick::TickBudget;
use core_gate::types::{CallAnswer, CallId, LocalRunner};
use core_checkin::{ProofKind, Reply};
use core_gate::core_body::part_a::memory::ERASE;
use core_gate::core_body::part_a::setting::SlotValue;
use core_gate::core_body::part_b::checkin::{ANSWER, AnswerArgs, OPEN_ASKS, OpenAskSeen};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::{Batch, BlobHash, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{EffectDecl, InnerCall, Undo};
use core_setting::SettingPlace;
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
/// A second verb of the same pack, which runs the plan its input carries as [`RUN`] does: another act.
const OTHER: Name = Name::new("guests.other");
/// The pack's kind of note, the verb that writes the one note and the verb that answers its bytes.
const NOTE: Name = Name::new("guests.note");
const WRITE: Name = Name::new("guests.write");
const READ: Name = Name::new("guests.read");
const KEEP: Name = Name::new("guests.keep");
const NOTE_BYTES: &[u8] = b"the bytes of a private note";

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
    /// RESUMEs the last import with what the pack's [`READ`] answers this act now (the note's bytes, or that they are
    /// withheld), written down in [`Guests::read`].
    AnswerFromRead,
    /// Calls a port operation the verb does not declare, in the body's first run only: the body answers, and the act
    /// is stopped at its end.
    StopOnFirstRun,
    /// Stages the plan's code, its refusal written down, and STARTs a guest by the plain hash of those bytes.
    StartAfterRefusedStaging,
    /// Calls [`OTHER`], which RESUMEs the last instance at step 1 and DROPs it; what that act saw is one entry.
    OtherActResumesAndDrops,
    /// RESUMEs `instance` at `step`, output `run-<n>`.
    ResumeGiven { instance: RunnerInstance, step: u32 },
    /// DROPs `instance`.
    DropGiven { instance: RunnerInstance },
    /// Stages the plan's code and STARTs a guest of it by a call that names this pack as the port's filler.
    StartNamingAFiller,
    /// Stages the plan's code and STARTs a guest of it by a call that names the act's own place.
    StartAtAPlace,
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
    /// What [`Do::AnswerFromRead`] handed the guest, run by run.
    read: Mutex<Vec<ImportAnswer>>,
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
    let guests = |name: Name| VerbDecl { ports: [runner::START, runner::RESUME, runner::DROP].map(|op| PortCall::new(runner::PORT, op)).to_vec(), ..VerbDecl::read(name, Name::new("guests.plan"), Name::new("guests.seen")) };
    d.kinds = vec![KindDecl::new(NOTE, NOTE, Shape::Table)];
    d.effects = vec![EffectDecl { name: KEEP, guarded: false }];
    let write = VerbDecl::write(WRITE, Name::new("guests.plan"), Name::new("guests.seen"), REVERSIBLE_WORK, Undo::OneWay, &[KEEP]);
    d.verbs = vec![guests(RUN), guests(OTHER), write, VerbDecl::read(READ, Name::new("guests.plan"), Name::new("guests.seen"))];
    // The verbs the body calls inside its acts.
    d.grant_asked.powers.extend([OTHER, READ]);
    d
}

fn note_key() -> RowKey {
    RowKey::new(NOTE, b"the note".to_vec())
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

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if *name == WRITE {
            return Ok(Answer { batch: Batch::new().put(Draft::new(note_key(), NOTE, cx.place, NOTE_BYTES.to_vec())), ..Answer::default() });
        }
        if *name == READ {
            let row = view.get(&note_key()).ok_or_else(|| Refusal::new(Name::new("guests.no_note"), "no note"))?;
            return Ok(Answer { output: row.body.clone(), ..Answer::default() });
        }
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
        let plan_stops = plan.does.iter().any(|does| matches!(does, Do::StopOnFirstRun));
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
                Do::RefuseOnFirstRun | Do::StopOnFirstRun => {}
                Do::AnswerFromRead => {
                    let answer = ImportAnswer::from_inner_call(core.call_verb(&READ, &ActInput::default().encode())).expect("the read is never held");
                    self.0.read.lock().expect("the answers read").push(answer.clone());
                    let resume = last.as_ref().and_then(|step| step.resume_with(answer)).expect("a guest waits");
                    last = call(runner::RESUME, resume.encode(), &mut seen).or(last);
                }
                Do::StartAfterRefusedStaging => {
                    seen.push(core.stage_blob(plan.code.as_bytes()).map(|_| Vec::new()).map_err(|refusal| refusal.word.as_str().to_string()));
                    let start = RunnerStart::new(ContentHash(BlobHash::of(plan.code.as_bytes()).0), b"in".to_vec(), LINES, vec![SEARCH]);
                    last = call(runner::START, start.encode(), &mut seen).or(last);
                }
                Do::OtherActResumesAndDrops => {
                    let instance = instance(&last);
                    let other = Plan { code: String::new(), does: vec![Do::ResumeGiven { instance, step: 1 }, Do::DropGiven { instance }] };
                    let frame = ActInput { args: postcard::to_allocvec(&other).expect("plain data"), ..ActInput::default() }.encode();
                    match core.call_verb(&OTHER, &frame) {
                        InnerCall::Done(output) => seen.push(Ok(output)),
                        other => panic!("the other act answers: {other:?}"),
                    }
                }
                Do::ResumeGiven { instance, step } => {
                    call(runner::RESUME, resume(instance, step), &mut seen);
                }
                Do::DropGiven { instance } => {
                    call(runner::DROP, RunnerDrop { instance }.encode(), &mut seen);
                }
                Do::StartNamingAFiller | Do::StartAtAPlace => {
                    let line = if matches!(does, Do::StartNamingAFiller) { port(runner::START).filled_by(PACK) } else { port(runner::START).at(cx.place) };
                    let start = RunnerStart::new(ContentHash(core.stage_blob(plan.code.as_bytes())?.0), b"in".to_vec(), LINES, vec![SEARCH]);
                    seen.push(match core.call_port(&line, &start.encode(), None) {
                        PortAnswer::Refused(refusal) => Err(refusal.word.as_str().to_string()),
                        other => Ok(format!("{other:?}").into_bytes()),
                    });
                }
            }
        }
        if run == 1 && plan_stops {
            let _ = core.call_port(&port(Name::new("gate.sandbox_runner.undeclared")), b"", None);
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

/// The doors: a made-up instance, the instance of another act that has ended and an answer to a step the guest does
/// not wait on reach no guest, and the guest that waits waits on, untouched. Code the act did not stage runs nothing.
#[test]
fn a_forged_instance_another_acts_ended_instance_a_replayed_step_and_unstaged_code_reach_no_guest() {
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
/// resume kept from the first run reaches nothing, and each step is handed the answer THIS run gives, never the
/// first run's; a guest that then asks otherwise at a later step is ended before its caller is handed the import.
#[test]
fn a_rerun_replaces_its_guest_under_a_new_instance_and_hands_each_step_its_own_answer() {
    let (m, guests) = (Machine::new(), Arc::new(Guests::default()));
    let mut host = installed(&m, &guests);
    let does = plan(vec![Do::Start, Do::KeepFirst, Do::RefuseOnFirstRun, Do::AnswerKept { step: 1 }, Do::Answer]);
    assert_eq!(act(&m, &mut host, "replayed", &does), Err(Name::new("guests.first_run_refused")));
    let kept = guests.kept.lock().expect("kept").expect("the first run kept its instance");
    let seen = act(&m, &mut host, "replayed", &does).expect("the second run is done");
    let RunnerStep::Import { instance, step: 1, .. } = step(&seen[0]) else { panic!("{seen:?}") };
    assert_ne!(instance, kept, "a replacing START makes a new instance");
    refused_with(&seen[1], STEP_NOT_WAITING);
    assert!(matches!(step(&seen[2]), RunnerStep::Import { step: 2, ref args, .. } if args == b"run-2"), "the guest was handed the second run's answer: {seen:?}");
    // In a vault of its own: the body's first run is the act's first run.
    let (m, guests) = (Machine::new(), Arc::new(Guests::default()));
    let mut host = installed(&m, &guests);
    let does = plan(vec![Do::Start, Do::Answer, Do::RefuseOnFirstRun]);
    assert_eq!(act(&m, &mut host, "replayed twice", &does), Err(Name::new("guests.first_run_refused")));
    let seen = act(&m, &mut host, "replayed twice", &does).expect("done");
    assert_eq!(step(&seen[1]), RunnerStep::Trapped { word: runner::REPLAY_DIVERGED }, "step 2 asked with run-2, not run-1 as first: {seen:?}");
}

/// One call of the Owner at `place`, by the call id `id`, with `args` in the frame (and the place, for a verb that
/// reads its place from its input): the Gate's answer.
fn owner(m: &Machine, host: &mut Host, id: &str, verb: Name, args: Vec<u8>, (place, in_frame): (Place, bool)) -> CallAnswer {
    m.later(10);
    let frame = ActInput { place: in_frame.then_some(place), args, ..ActInput::default() }.encode();
    host.call_with_this_machines_key(CallId::of(&[id.as_bytes()]), verb, frame, place).expect("the Owner's key")
}

/// The Owner erases the note: his erase is held for his own confirm, he confirms it by hand, and ticks take it on.
fn erase_the_note(m: &Machine, host: &mut Host) {
    let erase = owner(m, host, "erase the note", ERASE, postcard::to_allocvec(&note_key()).expect("plain data"), (home(), true));
    assert!(matches!(erase, CallAnswer::Held { .. }), "an Owner's erase is held for his confirm: {erase:?}");
    let CallAnswer::Done { output, .. } = owner(m, host, "the open asks", OPEN_ASKS, postcard::to_allocvec(&()).expect("plain data"), (core_vault::log::log_place(), false)) else { panic!("the asks are listed") };
    let asks: Vec<OpenAskSeen> = postcard::from_bytes(&output).expect("the asks");
    let [ask] = asks.as_slice() else { panic!("the erase opened one ask: {asks:?}") };
    let confirm = AnswerArgs { ask: ask.ask, reply: Reply::ApproveOnce, proof: ProofKind::ConfirmByHand, effect: ask.effect };
    let confirmed = owner(m, host, "confirm the erase", ANSWER, postcard::to_allocvec(&confirm).expect("plain data"), (core_vault::log::log_place(), false));
    assert!(matches!(confirmed, CallAnswer::Done { .. }), "the Owner confirms: {confirmed:?}");
    for _ in 0..8 {
        m.later(100);
        host.tick(TickBudget::default());
    }
}

/// The door of bytes the Gate withholds today (the second reading of J1, HIGH): an act whose guest was handed a
/// note's bytes by an inner act ends refused; the Owner erases the note; the act runs again under the same id. Its
/// guest is handed what the inner act answers TODAY, never the first run's bytes: the guest that then asks otherwise
/// is ended, and no step the caller sees carries the erased note.
#[test]
fn a_rerun_never_hands_its_guest_bytes_the_gate_withholds_today() {
    let (m, guests) = (Machine::new(), Arc::new(Guests::default()));
    let mut host = installed(&m, &guests);
    let written = owner(&m, &mut host, "write the note", WRITE, postcard::to_allocvec(&plan(Vec::new())).expect("plain data"), (home(), false));
    assert!(matches!(written, CallAnswer::Done { .. }), "the note is written: {written:?}");
    let does = plan(vec![Do::Start, Do::AnswerFromRead, Do::RefuseOnFirstRun]);
    assert_eq!(act(&m, &mut host, "reads a note", &does), Err(Name::new("guests.first_run_refused")));
    erase_the_note(&m, &mut host);
    let seen = act(&m, &mut host, "reads a note", &does).expect("done");
    let read = guests.read.lock().expect("the answers read").clone();
    assert_eq!(read[0], ImportAnswer::Answered { output: NOTE_BYTES.to_vec() }, "the first run's guest was handed the note");
    assert!(!matches!(read[1], ImportAnswer::Answered { .. }), "today the note is gone: {read:?}");
    assert_eq!(step(&seen[1]), RunnerStep::Trapped { word: runner::REPLAY_DIVERGED }, "{seen:?}");
    let carries = |bytes: &Vec<u8>| bytes.windows(NOTE_BYTES.len()).any(|w| w == NOTE_BYTES);
    assert!(!seen.iter().flatten().any(carries), "no step of the re-run carries the note: {seen:?}");
}

/// The guard of a replay holds across a refusal at the act's end (the second reading of J1, MED): an act whose body
/// answers but that is stopped at its end (here an undeclared port operation) keeps the imports its guest first
/// asked, and its re-run under the same id ends a guest that asks otherwise.
#[test]
fn an_act_refused_after_its_body_answered_keeps_the_steps_of_its_guest() {
    let (m, guests) = (Machine::new(), Arc::new(Guests::default()));
    let mut host = installed(&m, &guests);
    let does = plan(vec![Do::StartFlips, Do::StopOnFirstRun]);
    assert_eq!(act(&m, &mut host, "stopped at its end", &does), Err(core_gate::effect::words::OPERATION_NOT_DECLARED));
    let seen = act(&m, &mut host, "stopped at its end", &does).expect("done");
    assert_eq!(step(&seen[0]), RunnerStep::Trapped { word: runner::REPLAY_DIVERGED }, "{seen:?}");
}

/// The door of a refused staging (the second reading of J1, MED): bytes whose staging the act's bound refused are no
/// code of the act, and a START by their hash runs nothing.
#[test]
fn a_part_whose_staging_was_refused_cannot_be_started() {
    let (m, guests) = (Machine::new(), Arc::new(Guests::default()));
    let mut host = installed(&m, &guests);
    let bound = SlotValue { key: core_gate::tables::keys::LARGE_BYTES_ACT_MAX, place: SettingPlace::Vault, value: Value::Int(10) };
    let set = ActInput { args: postcard::to_allocvec(&bound).expect("plain data"), ..ActInput::default() }.encode();
    let answer = host.call_with_this_machines_key(CallId::of(&[b"bound the act's bytes"]), Name::new("setting.set"), set, core_vault::log::log_place());
    assert!(matches!(answer, Some(CallAnswer::Done { .. })), "the Owner sets the bound: {answer:?}");
    let seen = act(&m, &mut host, "staged over the bound", &plan(vec![Do::StartAfterRefusedStaging])).expect("done");
    refused_with(&seen[0], core_gate::call::words::LARGE_BYTES_OVER_BOUND);
    refused_with(&seen[1], GUEST_NOT_STAGED);
}

/// The door of another act's LIVE guest (the second reading of J1, MED): an inner act of another verb, called by the
/// body while its guest waits and handed that guest's instance, can neither resume it nor drop it; the guest waits
/// on, and the body that started it resumes it.
#[test]
fn another_act_handed_a_waiting_guests_instance_reaches_nothing() {
    let (m, guests) = (Machine::new(), Arc::new(Guests::default()));
    let mut host = installed(&m, &guests);
    let seen = act(&m, &mut host, "lends its instance", &plan(vec![Do::Start, Do::OtherActResumesAndDrops, Do::Answer])).expect("done");
    let other: Seen = postcard::from_bytes(seen[1].as_ref().expect("the other act answered")).expect("what it saw");
    refused_with(&other[0], STEP_NOT_WAITING);
    assert_eq!(other[1], Ok(Vec::new()), "the drop answers empty bytes and ends nothing");
    assert!(matches!(step(&seen[2]), RunnerStep::Import { step: 2, .. }), "the guest waited on, untouched: {seen:?}");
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

/// The doors of a START that names a filler or a place (the Gate's own refusals; the host's runner never sees them):
/// the port's one filler is the host's runner, and a guest runs at the place of the act that starts it.
#[test]
fn a_start_that_names_a_filler_or_a_place_runs_nothing() {
    let (m, guests) = (Machine::new(), Arc::new(Guests::default()));
    let mut host = installed(&m, &guests);
    let seen = act(&m, &mut host, "names a filler and a place", &plan(vec![Do::StartNamingAFiller, Do::StartAtAPlace])).expect("done");
    refused_with(&seen[0], core_gate::words::NOT_AVAILABLE_HERE);
    refused_with(&seen[1], core_gate::words::NOT_AVAILABLE_HERE);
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
