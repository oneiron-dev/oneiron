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

fn run(runner: &mut dyn LocalRunner, program: &PreparedProgram, input: &[u8]) -> Vec<u8> {
    let code = program.source.as_bytes();
    let start = RunnerStart::new(
        ContentHash::of(code),
        input.to_vec(),
        program.fence.clone(),
        vec![],
    );
    match runner.start([1; 32], RunnerInstance::new([2; 32]), &start, code) {
        RunnerStep::Done { output } => output,
        step => panic!("guest did not finish: {step:?}\n{}", program.source),
    }
}

#[test]
fn typed_and_plain_programs_give_identical_quickjs_bytes() {
    let mut runner = fenced_runner().expect("registered code runner");
    let typed = prepare(
        "typescript",
        r#"
        interface Request { n: number }
        type Answer = { total: number; message: string };
        enum Extra { One = 1, Two }
        function echo<T>(x: T): T { return x; }
        const request = JSON.parse(input) as Request;
        const total: number = await Promise.resolve(echo<number>(request.n + Extra.Two));
        const answer = { total, message: ": number / interface Foo {}" } satisfies Answer;
        finish(JSON.stringify(answer));
    "#,
    );
    let plain = prepare(
        "javascript",
        r#"
        const Extra = { One: 1, Two: 2 };
        function echo(x) { return x; }
        const request = JSON.parse(input);
        const total = await Promise.resolve(echo(request.n + Extra.Two));
        const answer = { total, message: ": number / interface Foo {}" };
        finish(JSON.stringify(answer));
    "#,
    );
    assert_eq!(typed.fence, FENCE_JS_IN_PROGRAM);
    assert_eq!(plain.fence, FENCE_JS_IN_PROGRAM);
    let input = br#"{"n":40}"#;
    let actual = run(&mut *runner, &typed, input);
    assert_eq!(actual, run(&mut *runner, &plain, input));
    assert_eq!(
        actual,
        br#"{"total":42,"message":": number / interface Foo {}"}"#
    );
}

#[test]
fn a_type_mismatch_is_not_a_syntax_error() {
    let mut runner = fenced_runner().expect("registered code runner");
    let typed = prepare(
        "typescript",
        r#"const n: number = "still-runs"; finish(String(n));"#,
    );
    assert_eq!(run(&mut *runner, &typed, b""), b"still-runs");
}

#[test]
fn screened_python_still_runs_on_the_python_fence() {
    let mut runner = fenced_runner().expect("registered code runner");
    let python = prepare("python", "print('hello')\n");
    assert_eq!(python.fence, FENCE_IN_PROGRAM);
    assert_eq!(run(&mut *runner, &python, b""), b"hello\n");
}
