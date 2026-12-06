//! The in-program backend of the runner port (`host_node::runner`), with a small interpreter of the test's own: a
//! guest is lines of `import <name>`, `done`, `trap`, `spin` (spends fuel without end) and `slow` (outlasts a step's
//! time). Each test proves a promise or a door of the runner.

use core_base::register::Name;
use core_pack_api::runner::{IMPORT_NOT_NAMED, STEP_NOT_WAITING};
use core_pack_api::{ContentHash, ImportAnswer, RunnerDrop, RunnerInstance, RunnerResume, RunnerStart, RunnerStep};
use host_node::child::{FENCE_NOT_PROVED, LANDLOCK_FENCE, PROCESS_FENCE};
use host_node::runner::{Caller, GUEST_NOT_PINNED, GuestStep, HANDLE_NOT_YOURS, InProgramFence, InProgramGuest, Runner, RunnerBudget};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

mod through_the_gate;

const LINES: Name = Name::new("test.fence.lines");
const SEARCH: Name = Name::new("code.tool.search");
const TRAPPED: Name = Name::new("test.guest_trapped");
const BUDGET_SETTING: Name = Name::new("test.runner_step_budget");
const A: Caller = Caller([1; 32]);
const B: Caller = Caller([2; 32]);

struct Lines {
    /// The steps of the interpreter's guests, counted: a guest that is never entered adds none.
    stepped: Arc<AtomicUsize>,
    ops: Vec<String>,
    at: usize,
    value: Vec<u8>,
}

impl InProgramGuest for Lines {
    fn step(&mut self, answer: Option<ImportAnswer>, fuel: &mut u64) -> GuestStep {
        self.stepped.fetch_add(1, Ordering::SeqCst);
        match answer {
            Some(ImportAnswer::Answered { output }) => self.value = output,
            Some(ImportAnswer::Refused { word } | ImportAnswer::DoneNotAtHand { word }) => self.value = word.as_str().as_bytes().to_vec(),
            None => {}
        }
        loop {
            let Some(spent) = fuel.checked_sub(1) else { return GuestStep::OutOfFuel };
            *fuel = spent;
            let op = self.ops.get(self.at).cloned().unwrap_or_else(|| "done".into());
            match op.split_once(' ') {
                Some(("import", name)) => {
                    self.at += 1;
                    let Ok(import) = Name::try_from(name.to_string()) else { return GuestStep::Trapped { word: TRAPPED } };
                    return GuestStep::Import { import, args: self.value.clone() };
                }
                _ if op == "done" => return GuestStep::Done { output: self.value.clone() },
                _ if op == "trap" => return GuestStep::Trapped { word: TRAPPED },
                _ if op == "slow" => {
                    std::thread::sleep(Duration::from_millis(60));
                    self.at += 1;
                }
                _ => {} // `spin`, and any other line: spend fuel and stay
            }
        }
    }
}

/// The interpreter, counting the guests it loaded.
#[derive(Default)]
struct LinesFence {
    loaded: AtomicUsize,
    stepped: Arc<AtomicUsize>,
}

impl InProgramFence for LinesFence {
    /// The load spends one unit of fuel per line, outlasts a step's time when the code begins `load slowly`, and
    /// gives a word when a line is `fail`.
    fn load(&self, code: &[u8], input: &[u8], fuel: &mut u64) -> Result<Box<dyn InProgramGuest>, Name> {
        self.loaded.fetch_add(1, Ordering::SeqCst);
        let text = std::str::from_utf8(code).map_err(|_| Name::new("test.not_a_program"))?;
        *fuel = fuel.saturating_sub(text.lines().count() as u64);
        if text.starts_with("load slowly") {
            std::thread::sleep(Duration::from_millis(60));
        }
        if text.lines().any(|line| line == "fail") {
            return Err(Name::new("test.not_a_program"));
        }
        Ok(Box::new(Lines { stepped: self.stepped.clone(), ops: text.lines().map(str::to_string).collect(), at: 0, value: input.to_vec() }))
    }
}

fn runner() -> (Runner, Arc<LinesFence>) {
    let fence = Arc::new(LinesFence::default());
    (Runner::new(vec![(LINES, fence.clone())]).expect("an interpreter under a name of its own"), fence)
}

fn budget(fuel: u64) -> RunnerBudget {
    RunnerBudget { fuel, step: Duration::from_secs(5), setting: BUDGET_SETTING }
}

fn start(code: &str, imports: &[Name]) -> RunnerStart {
    RunnerStart::new(ContentHash::of(code.as_bytes()), b"query".to_vec(), LINES, imports.to_vec())
}

/// The handle an act drew for its guest.
fn handle(n: u8) -> RunnerInstance {
    RunnerInstance::new([n; 32])
}

fn answered(instance: RunnerInstance, step: u32, output: &[u8]) -> RunnerResume {
    RunnerResume { instance, step, import_answer: ImportAnswer::Answered { output: output.to_vec() } }
}

/// The import a guest waits on under its handle: its name, its arguments and its step.
fn waits(step: RunnerStep, instance: RunnerInstance) -> (Name, Vec<u8>, u32) {
    match step {
        RunnerStep::Import { instance: waiting, step, import, args } if waiting == instance => (import, args, step),
        other => panic!("the guest should wait on an import under its handle: {other:?}"),
    }
}

/// The promise of a run: each import of the guest comes back to the caller that started it, with its arguments and
/// its step; the caller's answer resumes it, and its output ends it, the instance gone.
#[test]
fn an_import_goes_back_to_the_caller_and_its_answer_resumes_the_guest() {
    let (mut runner, _) = runner();
    let code = "import code.tool.search\nimport code.tool.search\ndone";
    let first = runner.start(A, handle(1), &start(code, &[SEARCH]), code.as_bytes(), &budget(100));
    assert_eq!(waits(first.clone(), handle(1)), (SEARCH, b"query".to_vec(), 1));
    let resume = first.resume_with(ImportAnswer::Answered { output: b"found".to_vec() }).expect("it waits");
    assert_eq!(waits(runner.resume(A, &resume, &budget(100)), handle(1)), (SEARCH, b"found".to_vec(), 2));
    let not_kept = RunnerResume { instance: handle(1), step: 2, import_answer: ImportAnswer::DoneNotAtHand { word: Name::new("gate.runner_answer_not_kept") } };
    assert_eq!(runner.resume(A, &not_kept, &budget(100)), RunnerStep::Done { output: b"gate.runner_answer_not_kept".to_vec() });
    assert_eq!(runner.waiting(), 0);
}

/// The door of an instance: only the caller that started a guest resumes or drops it, and only at the step it waits
/// on; another caller, a made-up instance and a replay reach no guest, and a wrong step leaves the guest waiting.
#[test]
fn only_the_caller_that_started_a_guest_answers_the_step_it_waits_on() {
    let (mut runner, _) = runner();
    let code = "import code.tool.search\ndone";
    waits(runner.start(A, handle(1), &start(code, &[SEARCH]), code.as_bytes(), &budget(100)), handle(1));
    let not_waiting = RunnerStep::Trapped { word: STEP_NOT_WAITING };
    assert_eq!(runner.resume(B, &answered(handle(1), 1, b"found"), &budget(100)), not_waiting);
    runner.drop_guest(B, &RunnerDrop { instance: handle(1) });
    assert_eq!(runner.resume(A, &answered(handle(7), 1, b"found"), &budget(100)), not_waiting);
    assert_eq!(runner.resume(A, &answered(handle(1), 2, b"found"), &budget(100)), not_waiting);
    assert_eq!(runner.resume(A, &answered(handle(1), 1, b"found"), &budget(100)), RunnerStep::Done { output: b"found".to_vec() });
    assert_eq!(runner.resume(A, &answered(handle(1), 1, b"found"), &budget(100)), not_waiting, "a replay reaches no guest");
}

/// The promise of a re-run: a start on the handle of the same caller's waiting guest drops that guest first, and
/// the new guest's imports are numbered from 1 again; a start on another act's handle is refused, its guest kept.
#[test]
fn a_rerun_start_on_its_own_handle_drops_the_old_guest_first() {
    let (mut runner, _) = runner();
    let code = "import code.tool.search\nimport code.tool.search\ndone";
    waits(runner.start(A, handle(1), &start(code, &[SEARCH]), code.as_bytes(), &budget(100)), handle(1));
    assert_eq!(waits(runner.resume(A, &answered(handle(1), 1, b"first"), &budget(100)), handle(1)).2, 2);
    assert_eq!(waits(runner.start(A, handle(1), &start(code, &[SEARCH]), code.as_bytes(), &budget(100)), handle(1)).2, 1);
    assert_eq!(runner.waiting(), 1);
    assert_eq!(runner.resume(A, &answered(handle(1), 2, b"late"), &budget(100)), RunnerStep::Trapped { word: STEP_NOT_WAITING });
    assert_eq!(runner.start(B, handle(1), &start("done", &[]), b"done", &budget(100)), RunnerStep::Trapped { word: HANDLE_NOT_YOURS });
    assert_eq!(waits(runner.resume(A, &answered(handle(1), 1, b"again"), &budget(100)), handle(1)), (SEARCH, b"again".to_vec(), 2));
}

/// The door of the imports: a guest that asks an import its start does not name is trapped and ended; a trap of
/// the guest's own keeps its word; a dropped guest is gone.
#[test]
fn an_import_not_named_traps_the_guest() {
    let (mut runner, _) = runner();
    let code = "import net.fetch\ndone";
    assert_eq!(runner.start(A, handle(1), &start(code, &[SEARCH]), code.as_bytes(), &budget(100)), RunnerStep::Trapped { word: IMPORT_NOT_NAMED });
    assert_eq!(runner.start(A, handle(2), &start("trap", &[]), b"trap", &budget(100)), RunnerStep::Trapped { word: TRAPPED });
    let code = "import code.tool.search\ndone";
    waits(runner.start(A, handle(3), &start(code, &[SEARCH]), code.as_bytes(), &budget(100)), handle(3));
    runner.drop_guest(A, &RunnerDrop { instance: handle(3) });
    assert_eq!(runner.resume(A, &answered(handle(3), 1, b""), &budget(100)), RunnerStep::Trapped { word: STEP_NOT_WAITING });
    assert_eq!(runner.waiting(), 0);
}

/// The door of the budget: a step that spends its fuel, or returns past its time though the guest says it is done,
/// answers out of budget with the Setting the caller named, and the guest is gone.
#[test]
fn a_step_past_its_fuel_or_its_time_is_out_of_budget() {
    let (mut runner, _) = runner();
    let out = RunnerStep::OutOfBudget { setting: BUDGET_SETTING };
    assert_eq!(runner.start(A, handle(1), &start("spin", &[]), b"spin", &budget(1_000)), out);
    let late = RunnerBudget { step: Duration::from_millis(10), ..budget(100) };
    assert_eq!(runner.start(A, handle(2), &start("slow\ndone", &[]), b"slow\ndone", &late), out);
    assert_eq!(runner.waiting(), 0);
}

/// The door of a start, which fails closed: a fence that is not registered here (a native one included) and code
/// that is not the code the start pins run nothing; the interpreter never sees them.
#[test]
fn a_fence_not_proved_here_or_code_not_pinned_runs_nothing() {
    let (mut runner, fence) = runner();
    let native = RunnerStart { fence: Name::new("host.fence.process"), ..start("done", &[]) };
    assert_eq!(runner.start(A, handle(1), &native, b"done", &budget(100)), RunnerStep::Trapped { word: FENCE_NOT_PROVED });
    assert_eq!(runner.start(A, handle(1), &start("done", &[]), b"trap", &budget(100)), RunnerStep::Trapped { word: GUEST_NOT_PINNED });
    assert_eq!(fence.loaded.load(Ordering::SeqCst), 0);
    assert_eq!(runner.start(A, handle(1), &start("done", &[]), b"done", &budget(100)), RunnerStep::Done { output: b"query".to_vec() });
}

/// The door of the load: the interpreter's load of the guest's code and input is inside the first step's time and
/// fuel, so a load past either is out of budget and no step of that guest is accepted.
#[test]
fn a_load_past_the_first_steps_time_or_fuel_is_out_of_budget() {
    let (mut runner, _) = runner();
    let out = RunnerStep::OutOfBudget { setting: BUDGET_SETTING };
    let slow = "load slowly\ndone";
    let late = RunnerBudget { step: Duration::from_millis(30), ..budget(100) };
    assert_eq!(runner.start(A, handle(1), &start(slow, &[]), slow.as_bytes(), &late), out);
    let heavy = "done\n".repeat(50);
    assert_eq!(runner.start(A, handle(2), &start(&heavy, &[]), heavy.as_bytes(), &budget(20)), out);
    assert_eq!(runner.start(A, handle(3), &start(&heavy, &[]), heavy.as_bytes(), &budget(100)), RunnerStep::Done { output: b"query".to_vec() });
    assert_eq!(runner.waiting(), 0);
}

/// The door of a native fence's name: an interpreter registered under a name of the host's own fences (every name
/// under `host.fence.`) is refused when the runner is made, so a start that names a native fence never reaches an
/// interpreter that only calls itself one.
#[test]
fn an_interpreter_cannot_take_the_name_of_a_native_fence() {
    for name in [LANDLOCK_FENCE, PROCESS_FENCE, Name::new("host.fence.another")] {
        let interpreter: Arc<dyn InProgramFence> = Arc::new(LinesFence::default());
        let refused = Runner::new(vec![(LINES, interpreter.clone()), (name.clone(), interpreter)]).err().expect("refused");
        assert!(refused.word == FENCE_NOT_PROVED && refused.why.contains(name.as_str()), "{refused:?}");
    }
}

/// The door of a late or spent load: a load that ends past the first step's time is out of budget whatever it gave
/// (a word or a guest), and the guest it gave is never entered; a load that spent all its fuel and gave a word is out
/// of budget, not a trap.
#[test]
fn a_late_or_spent_load_is_out_of_budget_and_its_guest_is_never_entered() {
    let (mut runner, fence) = runner();
    let out = RunnerStep::OutOfBudget { setting: BUDGET_SETTING };
    let late = RunnerBudget { step: Duration::from_millis(30), ..budget(100) };
    let slow_word = "load slowly\nfail";
    assert_eq!(runner.start(A, handle(1), &start(slow_word, &[]), slow_word.as_bytes(), &late), out, "a late word");
    let slow_guest = "load slowly\ndone";
    assert_eq!(runner.start(A, handle(2), &start(slow_guest, &[]), slow_guest.as_bytes(), &late), out, "a late guest");
    assert_eq!(fence.stepped.load(Ordering::SeqCst), 0, "a guest loaded past the step's time is never entered");
    let spent = "fail\n".repeat(50);
    assert_eq!(runner.start(A, handle(3), &start(&spent, &[]), spent.as_bytes(), &budget(20)), out, "a word after all the fuel");
    assert_eq!(runner.waiting(), 0);
}
