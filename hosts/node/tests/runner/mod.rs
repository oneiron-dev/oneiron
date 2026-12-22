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
