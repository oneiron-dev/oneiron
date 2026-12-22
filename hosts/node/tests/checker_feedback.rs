//! The native checker's word on a program, beside the run of its JavaScript.

use core_pack_api::RunnerStep;
use host_node::program::fenced_runner;
use host_node::typecheck::*;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

/// The checker's feedback on `program`, whose JavaScript runs whatever the checker says.
fn feedback(checker: &FencedTsrs, mode: TypecheckMode, program: &str) -> TypecheckFeedback {
    let forms = "declare namespace notes { namespace note { function find(input: unknown): Promise<unknown>; } }
        declare const input: string; declare function finish(value: unknown): void;";
    let mut runner = fenced_runner().unwrap();
    let (feedback, step) = check_and_run_js(
        checker,
        mode,
        forms,
        program,
        "finish(input)",
        b"ran",
        runner.as_mut(),
    );
    assert_eq!(
        step,
        RunnerStep::Done {
            output: b"ran".to_vec()
        }
    );
    feedback
}

/// A mismatch and a fault of syntax are told at their line and column; a checker that is off or out of time tells nothing.
#[test]
fn native_checker_feedback() {
    let path = default_tsrs_path();
    if !path.is_file() && std::env::var_os(TSRS_BIN_ENV).is_none() {
        // The offline build box gives cargo a scratch HOME; its tools lie beside its .cargo. The variable is the whole
        // process's, so a child of this program is given it.
        let cargo = PathBuf::from(std::env::var_os("CARGO_HOME").unwrap());
        let test = concat!(module_path!(), "::native_checker_feedback")
            .split_once("::")
            .unwrap()
            .1;
        let mut child = Command::new(std::env::current_exe().unwrap());
        child.args(["--exact", test]).env(
            TSRS_BIN_ENV,
            cargo.parent().unwrap().join(DEFAULT_TSRS_REL_PATH),
        );
        assert!(child.status().unwrap().success());
        return;
    }
    let native = FencedTsrs::default_native();
    let program = |kind: &str| {
        format!(
            "type Find = typeof notes.note.find;\nconst answer: {kind}= input;\nfinish(answer);"
        )
    };
    for (kind, told) in [
        ("string ", None),
        ("number ", Some((2, 7, "TS2322"))),
        ("", Some((2, 15, "TS1110"))),
    ] {
        let checked = feedback(&native, TypecheckMode::Feedback, &program(kind));
        assert_eq!(checked.status, CheckerStatus::Checked);
        let first = checked
            .diagnostics
            .first()
            .map(|first| (first.line, first.column, first.code.as_str()));
        assert_eq!(first, told);
    }
    let off = feedback(&native, TypecheckMode::Off, &program("number "));
    assert!(off.status == CheckerStatus::Off && off.diagnostics.is_empty());
    let expired = FencedTsrs::with_binary(path, Duration::ZERO);
    assert_eq!(
        feedback(&expired, TypecheckMode::Feedback, "").status,
        CheckerStatus::TimedOut
    );
}
