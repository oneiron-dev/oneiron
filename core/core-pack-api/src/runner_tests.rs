//! Need G23, the contract's side: the runner's forms are stored forms with names, read only by the strict reader.

use crate::declaration::{ContentHash, Reach};
use crate::runner::{self, ImportAnswer, RunnerDrop, RunnerInstance, RunnerResume, RunnerStart, RunnerStep};
use core_base::register::Name;
use core_rows::form;
use serde::{Deserialize, Serialize};

fn n(text: &'static str) -> Name {
    Name::new(text)
}

fn instance() -> RunnerInstance {
    RunnerInstance::new([7; 32])
}

fn contains(bytes: &[u8], part: &[u8]) -> bool {
    bytes.windows(part.len()).any(|w| w == part)
}

/// The door: every form reads back as itself, its bytes name its fields (a form that may grow), and bytes that are
/// not exactly what `encode` wrote read as no form at all.
#[test]
fn each_runner_form_is_a_stored_form_with_names() {
    let start = RunnerStart::new(ContentHash::of(b"guest code"), b"in".to_vec(), n("sandbox.fence.in_program"), vec![n("code.tool.search")]);
    let resume = RunnerResume { instance: instance(), step: 1, import_answer: ImportAnswer::Answered { output: b"found".to_vec() } };
    let refused = RunnerResume { instance: instance(), step: 1, import_answer: ImportAnswer::Refused { word: n("grant.missing_power") } };
    let drop = RunnerDrop { instance: instance() };
    let steps = [
        RunnerStep::Done { output: b"out".to_vec() },
        RunnerStep::Import { instance: instance(), step: 1, import: n("code.tool.search"), args: b"q".to_vec() },
        RunnerStep::Trapped { word: n("sandbox.no_fence_here") },
        RunnerStep::OutOfBudget { setting: n("sandbox.step.fuel") },
    ];
    let start_bytes = start.encode();
    assert_eq!(RunnerStart::read(&start_bytes), Some(start.clone()));
    for field in [&b"guest"[..], b"input", b"fence", b"imports"] {
        assert!(contains(&start_bytes, field), "the start's bytes name its field {}", String::from_utf8_lossy(field));
    }
    for r in [&resume, &refused] {
        let bytes = r.encode();
        assert_eq!(RunnerResume::read(&bytes).as_ref(), Some(r));
        assert!(contains(&bytes, b"instance") && contains(&bytes, b"import_answer"), "a resume names its fields");
    }
    assert_eq!(RunnerDrop::read(&drop.encode()), Some(drop.clone()));
    for step in &steps {
        assert_eq!(RunnerStep::read(&step.encode()).as_ref(), Some(step));
    }
    let mut longer = start_bytes.clone();
    longer.push(0);
    assert_eq!(RunnerStart::read(&longer), None, "a byte past the form");
    assert_eq!(RunnerStart::read(&start_bytes[..start_bytes.len() - 1]), None, "a cut form");
    assert_eq!(RunnerStep::read(&start_bytes), None, "a start is not a step");
    assert_eq!(RunnerDrop::read(&[]), None, "no bytes");
}

/// The same forms with one more variant each: a step or an answer a later runner or caller might write.
#[derive(Serialize, Deserialize)]
enum LaterStep {
    Done {
        #[serde(with = "core_rows::form::bytes")]
        output: Vec<u8>,
    },
    Paused { word: Name },
}

#[derive(Serialize, Deserialize)]
enum LaterAnswer {
    Answered {
        #[serde(with = "core_rows::form::bytes")]
        output: Vec<u8>,
    },
    Deferred { until: u64 },
}

#[derive(Serialize, Deserialize)]
struct LaterResume {
    instance: RunnerInstance,
    step: u32,
    import_answer: LaterAnswer,
}

/// The door: a step or an import's answer of a variant this contract does not name is refused, not read as the
/// nearest one; the variants it names still read from the same writer.
#[test]
fn an_unknown_variant_of_a_runner_form_is_refused() {
    let known = form::encode(&LaterStep::Done { output: b"out".to_vec() }).expect("plain data");
    assert_eq!(RunnerStep::read(&known), Some(RunnerStep::Done { output: b"out".to_vec() }));
    let unknown = form::encode(&LaterStep::Paused { word: n("sandbox.paused") }).expect("plain data");
    assert_eq!(RunnerStep::read(&unknown), None);

    let known = form::encode(&LaterResume { instance: instance(), step: 1, import_answer: LaterAnswer::Answered { output: b"a".to_vec() } }).expect("plain data");
    assert_eq!(RunnerResume::read(&known), Some(RunnerResume { instance: instance(), step: 1, import_answer: ImportAnswer::Answered { output: b"a".to_vec() } }));
    let unknown = form::encode(&LaterResume { instance: instance(), step: 1, import_answer: LaterAnswer::Deferred { until: 9 } }).expect("plain data");
    assert_eq!(RunnerResume::read(&unknown), None);
}

/// The promise (the same in every order) and its door: a start writes its imports sorted and once, so two callers
/// that list the same imports send the same bytes, built with `new` or by hand; bytes that list them otherwise are
/// not a start.
#[test]
fn a_start_names_its_imports_the_same_in_every_order() {
    let guest = ContentHash::of(b"guest code");
    let fence = n("sandbox.fence.in_program");
    let listed = vec![n("code.tool.write"), n("code.tool.read"), n("code.tool.write")];
    let one = RunnerStart::new(guest, Vec::new(), fence.clone(), listed.clone());
    let other = RunnerStart::new(guest, Vec::new(), fence.clone(), vec![n("code.tool.read"), n("code.tool.write")]);
    assert_eq!(one.imports, vec![n("code.tool.read"), n("code.tool.write")]);
    assert_eq!(one.encode(), other.encode());
    let by_hand = RunnerStart { guest, input: Vec::new(), fence, imports: listed };
    assert_eq!(by_hand.encode(), other.encode(), "a start built by hand writes the same bytes");
    assert_eq!(RunnerStart::read(&by_hand.encode()), Some(other));
    assert_eq!(RunnerStart::read(&form::encode(&by_hand).expect("plain data")), None, "imports out of order or twice");
}

/// The promise: the runner port is the one name the Gate placeholder held, and its three operations answer inside
/// the vault's machines (none leaves the vault, none is an effect sent after the commit).
#[test]
fn the_runner_port_declares_start_resume_and_drop_inside() {
    let port = runner::port_decl();
    assert_eq!(port.name, n("gate.sandbox_runner"));
    let names: Vec<Name> = port.operations.iter().map(|o| o.name.clone()).collect();
    assert_eq!(names, vec![runner::START, runner::RESUME, runner::DROP]);
    for operation in &port.operations {
        assert_eq!(operation.reach, Reach::Inside, "{}", operation.name);
        assert!(!operation.leaves_vault());
    }
    let start = port.operation(&runner::START).expect("start");
    assert_eq!((start.request.clone(), start.answer.clone()), (runner::START_FORM, runner::STEP_FORM));
    let resume = port.operation(&runner::RESUME).expect("resume");
    assert_eq!((resume.request.clone(), resume.answer.clone()), (runner::RESUME_FORM, runner::STEP_FORM));
    let drop = port.operation(&runner::DROP).expect("drop");
    assert_eq!((drop.request.clone(), drop.answer.clone()), (runner::DROP_FORM, runner::DROPPED_FORM));
}
