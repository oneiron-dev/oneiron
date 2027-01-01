//! Exercise the prepared source and selected fence together, on the registered runner.
use core_pack_api::runner::{FENCE_IN_PROGRAM, FENCE_JS_IN_PROGRAM};
use core_pack_api::{ContentHash, RunnerInstance, RunnerStart, RunnerStep};
use host_node::program::fenced_runner;
use pack_code_mode::typed_prepare::{parse_language, prepare_program};
use std::collections::BTreeSet;

#[path = "../../test_python.rs"]
mod python;

pub(crate) fn apple_launcher() -> bool {
    python::apple_launcher(host_node::fenced_code::PYTHON)
}

#[test]
fn screened_python_still_runs_on_the_python_fence() {
    let mut runner = fenced_runner().expect("registered code runner");
    let allowed = BTreeSet::from(["print".into()]);
    let mut run = |language: &str, text: &str, fence| {
        let program = prepare_program(parse_language(language).unwrap(), text, &allowed).unwrap();
        assert_eq!(program.fence, fence);
        let code = program.source.as_bytes();
        let start = RunnerStart::new(ContentHash::of(code), vec![], program.fence, vec![]);
        runner.start([1; 32], RunnerInstance::new([2; 32]), &start, code)
    };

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
    assert_eq!(
        run("python", "print('hello')\n", FENCE_IN_PROGRAM),
        expected
    );
    assert_eq!(
        run("javascript", "finish('hello');", FENCE_JS_IN_PROGRAM),
        RunnerStep::Done {
            output: b"hello".to_vec()
        }
    );
}
