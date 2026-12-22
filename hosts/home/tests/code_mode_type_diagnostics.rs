//! The host's own type checker, run in its fence: faults at the program's own lines, and a bounded number of them.
use core_gate::types::LocalPort;
use host_node::typecheck::{CodeModeChecker, DEFAULT_TSRS_REL_PATH, default_tsrs_path};
use pack_code_mode::checker::CHECK;
use pack_code_mode::forms::{self, CheckerRequest, TypeDiagnostics, TypecheckStatus};

#[test]
fn live_checker_preserves_program_coordinates_and_bounds_its_own_reply() {
    let checker = if default_tsrs_path().is_file() {
        CodeModeChecker::native()
    } else {
        // A scratch home has no tools; they lie beside Cargo's.
        let cargo = std::path::PathBuf::from(std::env::var_os("CARGO_HOME").unwrap());
        CodeModeChecker::with_binary(cargo.parent().unwrap().join(DEFAULT_TSRS_REL_PATH))
    };
    let check = |code: &str| {
        let request = CheckerRequest {
            declarations_dts: "declare const input: string;".into(),
            program_ts: code.into(),
        };
        let answer: TypeDiagnostics =
            forms::read(&checker.call(&CHECK, &forms::encode(&request)).unwrap()).unwrap();
        assert_eq!(answer.status, TypecheckStatus::Checked);
        let at = answer
            .diagnostics
            .first()
            .map(|fault| (fault.line, fault.column, fault.code.clone()));
        (at, answer.diagnostics.len(), answer.truncated)
    };
    assert_eq!(check("const answer: string = input;"), (None, 0, 0));
    assert_eq!(
        check("\nconst answer: number = input;"),
        (Some((2, 7, "TS2322".into())), 1, 0)
    );
    let many: String = (0..67)
        .map(|n| format!("const v{n}: number = input;\n"))
        .collect();
    let (_, shown, left) = check(&many);
    assert_eq!((shown, left), (64, 3));
}
