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
