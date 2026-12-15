//! Real native diagnostics and the separate, in-process JavaScript start.

use core_pack_api::RunnerStep;
use host_node::program::fenced_runner;
use host_node::typecheck::{
    CheckerStatus, DEFAULT_TSRS_REL_PATH, FencedTsrs, MAX_TYPECHECK_BYTES, TSRS_BIN_ENV,
    TypecheckFeedback, TypecheckMode, check_and_run_js, default_tsrs_path,
};
use std::env;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

// The ambient shape emitted for a dotted verb by code mode's caller surface.
fn declarations([root, branch, leaf]: [&str; 3]) -> String {
    format!(
        r#"declare namespace {root} {{
  namespace {branch} {{
    function {leaf}(input: unknown): Promise<unknown>;
  }}
}}
declare const input: string;
declare function finish(value: unknown): void;
"#
    )
}

fn run(checker: &FencedTsrs, mode: TypecheckMode, dts: &str, program: &str) -> TypecheckFeedback {
    let mut runner = fenced_runner().expect("in-process runner");
    let (feedback, step) = check_and_run_js(
        checker,
        mode,
        dts,
        program,
        "const answer = input; finish(answer);",
        b"executed",
        runner.as_mut(),
    );
    assert_eq!(
        step,
        RunnerStep::Done {
            output: b"executed".to_vec()
        }
    );
    feedback
}

fn compare(checker: &FencedTsrs, annotation: &str) -> TypecheckFeedback {
    let dts = declarations(["notes", "note", "find"]);
    let program = format!(
        "type Find = typeof notes.note.find;\nconst answer: {annotation}= input;\nfinish(answer);"
    );
    let off = run(checker, TypecheckMode::Off, &dts, &program);
    assert_eq!(off.status, CheckerStatus::Off);
    assert!(off.diagnostics.is_empty());
    let feedback = run(checker, TypecheckMode::Feedback, &dts, &program);
    assert_eq!(feedback.status, CheckerStatus::Checked);
    feedback
}

#[test]
fn native_checker_feedback() {
    let path = default_tsrs_path();
    let configured = env::var_os(TSRS_BIN_ENV).filter(|v| !v.is_empty());
    if let Some(bin) = configured {
        assert_eq!(path, PathBuf::from(bin));
    } else if path.is_file() {
        assert_eq!(
            path,
            PathBuf::from(env::var_os("HOME").unwrap()).join(DEFAULT_TSRS_REL_PATH)
        );
    } else {
        // The offline build box gives cargo a scratch HOME. Its read-only tools
        // and .cargo share a parent. Supply the override in a fresh process, not
        // by mutating the environment of a multithreaded test harness.
        let cargo = PathBuf::from(env::var_os("CARGO_HOME").expect("cargo home"));
        let bin = cargo.parent().unwrap().join(DEFAULT_TSRS_REL_PATH);
        assert!(bin.is_file(), "missing checker: {}", bin.display());
        let status = Command::new(env::current_exe().unwrap())
            .args(["--exact", "native_checker_feedback"])
            .env(TSRS_BIN_ENV, bin)
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    assert!(path.is_file(), "missing checker: {}", path.display());
    let native = FencedTsrs::default_native();
    assert!(compare(&native, "string ").diagnostics.is_empty());
    let mismatch = compare(&native, "number ");
    assert_eq!(mismatch.diagnostics.len(), 1);
    let first = &mismatch.diagnostics[0];
    assert_eq!(first.file, "program.ts");
    assert_eq!(
        (first.line, first.column, first.code.as_str()),
        (2, 7, "TS2322")
    );
    assert_eq!(
        first.message,
        "Type 'string' is not assignable to type 'number'."
    );
    let syntax = compare(&native, "");
    let first = &syntax.diagnostics[0];
    assert_eq!(
        (first.line, first.column, first.code.as_str()),
        (2, 15, "TS1110")
    );

    let expired = FencedTsrs::with_binary(path, Duration::ZERO);
    assert_eq!(
        run(&expired, TypecheckMode::Feedback, "", "").status,
        CheckerStatus::TimedOut
    );
}

#[test]
fn unavailable_failed_and_oversize_still_execute() {
    let unavailable = FencedTsrs::with_binary("/nonexistent/tsrs", Duration::from_secs(1));
    let error = run(&unavailable, TypecheckMode::Feedback, "", "");
    assert!(matches!(error.status, CheckerStatus::Unavailable { .. }));
    let failed = FencedTsrs::with_binary("/usr/bin/false", Duration::from_secs(5));
    let error = run(&failed, TypecheckMode::Feedback, "", "");
    assert!(matches!(error.status, CheckerStatus::Failed { .. }));
    let program = " ".repeat(MAX_TYPECHECK_BYTES);
    let large = run(
        &FencedTsrs::default_native(),
        TypecheckMode::Feedback,
        "a",
        &program,
    );
    assert_eq!(
        large.status,
        CheckerStatus::Oversize {
            bytes: MAX_TYPECHECK_BYTES + 1,
            max: MAX_TYPECHECK_BYTES
        }
    );
}
