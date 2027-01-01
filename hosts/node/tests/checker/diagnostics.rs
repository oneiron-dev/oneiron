#[cfg(target_os = "macos")]
#[path = "../../../test_tsrs.rs"]
mod tsrs;

use host_node::typecheck::{
    CheckerStatus, DEFAULT_TSRS_REL_PATH, FencedTsrs, TSRS_BIN_ENV, TypeDiagnostic,
    TypecheckFeedback, TypecheckMode, default_tsrs_path,
};
use std::{env, path::PathBuf, time::Duration};

pub(super) fn binary() -> PathBuf {
    let path = default_tsrs_path();
    // The offline builder gives tests a scratch HOME alongside a shared Cargo installation.
    if !path.is_file()
        && env::var_os(TSRS_BIN_ENV).is_none()
        && let Some(cargo) = env::var_os("CARGO_HOME").map(PathBuf::from)
        && let Some(home) = cargo.parent()
    {
        return home.join(DEFAULT_TSRS_REL_PATH);
    }
    path
}

#[track_caller]
pub(super) fn check(declarations: &str, program: &str) -> Vec<TypeDiagnostic> {
    let checker = FencedTsrs::with_binary(binary(), Duration::from_secs(60));
    let result = checker.check_typescript(TypecheckMode::Feedback, declarations, program);
    checked(declarations, program, result)
}

// Always exercise the fenced driver. On macOS run the same authored fixtures independently
// with the native SDK, even on a system that can launch a sealed copy of Apple's Python.
#[track_caller]
pub(super) fn checked(
    declarations: &str,
    program: &str,
    result: TypecheckFeedback,
) -> Vec<TypeDiagnostic> {
    #[cfg(target_os = "macos")]
    let diagnostics = {
        let expected = tsrs::check(declarations, program);
        match result.status {
            CheckerStatus::Checked => assert_eq!(result.diagnostics, expected),
            CheckerStatus::Failed { reason } => {
                assert_eq!(
                    reason,
                    "the child's pipe ended: failed to fill whole buffer"
                );
                assert!(result.diagnostics.is_empty());
            }
            other => panic!("unexpected fenced checker status: {other:?}"),
        }
        expected
    };
    #[cfg(not(target_os = "macos"))]
    let diagnostics = {
        let _ = (declarations, program);
        assert_eq!(result.status, CheckerStatus::Checked);
        result.diagnostics
    };
    for d in &diagnostics {
        assert_eq!(d.file, "program.ts", "{d:?}");
        assert!(
            d.line > 0 && d.column > 0 && !d.message.trim().is_empty(),
            "{d:?}"
        );
    }
    diagnostics
}
