//! The in-program backend of the runner port (`host_node::runner`), with a small interpreter of the test's own: a
//! guest is lines of `import <name>`, `done`, `trap`, `spin` (spends fuel without end) and `slow` (outlasts a step's
//! time). Each test proves a promise or a door of the runner.

use core_base::register::Name;
use core_pack_api::{ContentHash, ImportAnswer, RunnerDrop, RunnerInstance, RunnerResume, RunnerStart, RunnerStep};
use host_node::child::FENCE_NOT_PROVED;
use host_node::runner::{
    Caller, GUEST_NOT_PINNED, GuestStep, IMPORT_NOT_ADMITTED, IMPORT_STEP_NOT_WAITING, ImportStep, InProgramFence, InProgramGuest, NO_SUCH_GUEST, Runner, RunnerBudget,
};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

const LINES: Name = Name::new("test.fence.lines");
const SEARCH: Name = Name::new("code.tool.search");
const TRAPPED: Name = Name::new("test.guest_trapped");
const BUDGET_SETTING: Name = Name::new("test.runner_step_budget");
const A: Caller = Caller([1; 32]);
const B: Caller = Caller([2; 32]);

struct Lines {
    ops: Vec<String>,
    at: usize,
    value: Vec<u8>,
}

impl InProgramGuest for Lines {
    fn step(&mut self, answer: Option<ImportAnswer>, fuel: &mut u64) -> GuestStep {
        match answer {
            Some(ImportAnswer::Answered { output }) => self.value = output,
            Some(ImportAnswer::Refused { word }) => self.value = word.as_str().as_bytes().to_vec(),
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
}

impl InProgramFence for LinesFence {
    fn load(&self, code: &[u8], input: &[u8]) -> Result<Box<dyn InProgramGuest>, Name> {
        self.loaded.fetch_add(1, Ordering::SeqCst);
        let text = std::str::from_utf8(code).map_err(|_| Name::new("test.not_a_program"))?;
        Ok(Box::new(Lines { ops: text.lines().map(str::to_string).collect(), at: 0, value: input.to_vec() }))
    }
}

fn runner() -> (Runner, Arc<LinesFence>) {
    let fence = Arc::new(LinesFence::default());
    (Runner::new(vec![(LINES, fence.clone())]), fence)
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

fn answered(instance: RunnerInstance, output: &[u8]) -> RunnerResume {
    RunnerResume { instance, import_answer: ImportAnswer::Answered { output: output.to_vec() } }
}

/// The step a guest waits on: its import, the import's arguments and number.
fn waits((step, number): (RunnerStep, ImportStep), instance: RunnerInstance) -> (Name, Vec<u8>, ImportStep) {
    match step {
        RunnerStep::Import { instance: waiting, import, args } if waiting == instance => (import, args, number),
        other => panic!("the guest should wait on an import under its handle: {other:?}"),
    }
}

/// The promise of a run: each import of the guest comes back to the caller that started it, with its arguments and
/// its number; the caller's answer resumes it, and its output ends it, the instance gone.
#[test]
fn an_import_goes_back_to_the_caller_and_its_answer_resumes_the_guest() {
    let (mut runner, _) = runner();
    let code = "import code.tool.search\nimport code.tool.search\ndone";
    let first = runner.start(A, handle(1), &start(code, &[SEARCH]), code.as_bytes(), &budget(100));
    assert_eq!(waits(first, handle(1)), (SEARCH, b"query".to_vec(), 1));
    assert_eq!(waits(runner.resume(A, &answered(handle(1), b"found"), 1, &budget(100)), handle(1)), (SEARCH, b"found".to_vec(), 2));
    let refused = RunnerResume { instance: handle(1), import_answer: ImportAnswer::Refused { word: Name::new("grant.missing_power") } };
    assert_eq!(runner.resume(A, &refused, 2, &budget(100)).0, RunnerStep::Done { output: b"grant.missing_power".to_vec() });
    assert_eq!(runner.waiting(), 0);
}

/// The door of an instance: only the caller that started a guest resumes or drops it, and only with the number of
/// the import it waits on; another caller, a made-up instance and a replay reach no guest, and a wrong number
/// leaves the guest waiting as it was.
#[test]
fn only_the_caller_that_started_a_guest_answers_the_import_it_waits_on() {
    let (mut runner, _) = runner();
    let code = "import code.tool.search\ndone";
    waits(runner.start(A, handle(1), &start(code, &[SEARCH]), code.as_bytes(), &budget(100)), handle(1));
    let answer = answered(handle(1), b"found");
    assert_eq!(runner.resume(B, &answer, 1, &budget(100)).0, RunnerStep::Trapped { word: NO_SUCH_GUEST });
    runner.drop_guest(B, &RunnerDrop { instance: handle(1) });
    assert_eq!(runner.resume(A, &answered(handle(7), b"found"), 1, &budget(100)).0, RunnerStep::Trapped { word: NO_SUCH_GUEST });
    assert_eq!(runner.resume(A, &answer, 2, &budget(100)).0, RunnerStep::Trapped { word: IMPORT_STEP_NOT_WAITING });
    assert_eq!(runner.resume(A, &answer, 1, &budget(100)).0, RunnerStep::Done { output: b"found".to_vec() });
    assert_eq!(runner.resume(A, &answer, 1, &budget(100)).0, RunnerStep::Trapped { word: NO_SUCH_GUEST }, "a replay reaches no guest");
}

/// The promise of a re-run: a start on the handle of the same caller's waiting guest drops that guest first, and
/// the new guest's imports are numbered from 1 again; a start on another act's handle is refused, its guest kept.
#[test]
fn a_rerun_start_on_its_own_handle_drops_the_old_guest_first() {
    let (mut runner, _) = runner();
    let code = "import code.tool.search\nimport code.tool.search\ndone";
    waits(runner.start(A, handle(1), &start(code, &[SEARCH]), code.as_bytes(), &budget(100)), handle(1));
    assert_eq!(waits(runner.resume(A, &answered(handle(1), b"first"), 1, &budget(100)), handle(1)).2, 2);
    assert_eq!(waits(runner.start(A, handle(1), &start(code, &[SEARCH]), code.as_bytes(), &budget(100)), handle(1)).2, 1);
    assert_eq!(runner.waiting(), 1);
    assert_eq!(runner.resume(A, &answered(handle(1), b"late"), 2, &budget(100)).0, RunnerStep::Trapped { word: IMPORT_STEP_NOT_WAITING });
    assert_eq!(runner.start(B, handle(1), &start("done", &[]), b"done", &budget(100)).0, RunnerStep::Trapped { word: NO_SUCH_GUEST });
    assert_eq!(waits(runner.resume(A, &answered(handle(1), b"again"), 1, &budget(100)), handle(1)), (SEARCH, b"again".to_vec(), 2));
}

/// The door of the imports: a guest that asks an import its start did not admit is trapped and ended; a trap of
/// the guest's own keeps its word; a dropped guest is gone.
#[test]
fn an_import_not_admitted_traps_the_guest() {
    let (mut runner, _) = runner();
    let code = "import net.fetch\ndone";
    assert_eq!(runner.start(A, handle(1), &start(code, &[SEARCH]), code.as_bytes(), &budget(100)).0, RunnerStep::Trapped { word: IMPORT_NOT_ADMITTED });
    assert_eq!(runner.start(A, handle(2), &start("trap", &[]), b"trap", &budget(100)).0, RunnerStep::Trapped { word: TRAPPED });
    let code = "import code.tool.search\ndone";
    waits(runner.start(A, handle(3), &start(code, &[SEARCH]), code.as_bytes(), &budget(100)), handle(3));
    runner.drop_guest(A, &RunnerDrop { instance: handle(3) });
    assert_eq!(runner.resume(A, &answered(handle(3), b""), 1, &budget(100)).0, RunnerStep::Trapped { word: NO_SUCH_GUEST });
    assert_eq!(runner.waiting(), 0);
}

/// The door of the budget: a step that spends its fuel, or returns past its time though the guest says it is done,
/// answers out of budget with the Setting the caller named, and the guest is gone.
#[test]
fn a_step_past_its_fuel_or_its_time_is_out_of_budget() {
    let (mut runner, _) = runner();
    let out = RunnerStep::OutOfBudget { setting: BUDGET_SETTING };
    assert_eq!(runner.start(A, handle(1), &start("spin", &[]), b"spin", &budget(1_000)).0, out);
    let late = RunnerBudget { step: Duration::from_millis(10), ..budget(100) };
    assert_eq!(runner.start(A, handle(2), &start("slow\ndone", &[]), b"slow\ndone", &late).0, out);
    assert_eq!(runner.waiting(), 0);
}

/// The door of a start, which fails closed: a fence that is not registered here (a native one included) and code
/// that is not the code the start pins run nothing; the interpreter never sees them.
#[test]
fn a_fence_not_proved_here_or_code_not_pinned_runs_nothing() {
    let (mut runner, fence) = runner();
    let native = RunnerStart { fence: Name::new("host.fence.process"), ..start("done", &[]) };
    assert_eq!(runner.start(A, handle(1), &native, b"done", &budget(100)).0, RunnerStep::Trapped { word: FENCE_NOT_PROVED });
    assert_eq!(runner.start(A, handle(1), &start("done", &[]), b"trap", &budget(100)).0, RunnerStep::Trapped { word: GUEST_NOT_PINNED });
    assert_eq!(fence.loaded.load(Ordering::SeqCst), 0);
    assert_eq!(runner.start(A, handle(1), &start("done", &[]), b"done", &budget(100)).0, RunnerStep::Done { output: b"query".to_vec() });
}
