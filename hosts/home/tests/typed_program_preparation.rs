//! Exercise the prepared source and selected fence together, on the registered runner.
use core_gate::types::LocalRunner;
use core_pack_api::runner::{FENCE_IN_PROGRAM, FENCE_JS_IN_PROGRAM};
use core_pack_api::{ContentHash, RunnerInstance, RunnerStart, RunnerStep};
use host_node::program::fenced_runner;
use pack_code_mode::typed_prepare::{PreparedProgram, parse_language, prepare_program};
use std::collections::BTreeSet;

fn prepare(language: &str, text: &str) -> PreparedProgram {
    let allowed = BTreeSet::from(["print".into()]);
    prepare_program(parse_language(language).unwrap(), text, &allowed).unwrap()
}

fn run(runner: &mut dyn LocalRunner, program: &PreparedProgram, input: &[u8]) -> RunnerStep {
    let code = program.source.as_bytes();
    let start = RunnerStart::new(
        ContentHash::of(code),
        input.to_vec(),
        program.fence.clone(),
        vec![],
    );
    runner.start([1; 32], RunnerInstance::new([2; 32]), &start, code)
}

#[path = "../../test_python.rs"]
mod python;

pub(crate) fn apple_launcher() -> bool {
    python::apple_launcher(host_node::fenced_code::PYTHON)
}

#[test]
fn screened_python_still_runs_on_the_python_fence() {
    let mut runner = fenced_runner().expect("registered code runner");
    let python = prepare("python", "print('hello')\n");
    assert_eq!(python.fence, FENCE_IN_PROGRAM);
    // Sealing the system Python executable on macOS traps before a first call.
    let expected = if apple_launcher() {
        RunnerStep::Trapped {
            word: host_node::fenced_code::GUEST_TRAPPED,
        }
    } else {
        RunnerStep::Done {
            output: b"hello\n".to_vec(),
        }
    };
    assert_eq!(run(&mut *runner, &python, b""), expected);
    let javascript = prepare("javascript", "finish('hello');");
    assert_eq!(javascript.fence, FENCE_JS_IN_PROGRAM);
    assert_eq!(
        run(&mut *runner, &javascript, b""),
        RunnerStep::Done {
            output: b"hello".to_vec()
        }
    );
}
