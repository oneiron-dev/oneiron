//! Direct compiler oracle for authored test cases on Macs whose sealed Python launcher fails.
//! No host-supplied program or checker override runs here.

#[path = "node/src/typecheck/project.rs"]
mod project;

use host_node::typecheck::{DEFAULT_TSRS_REL_PATH, TypeDiagnostic};
use std::env;
use std::path::PathBuf;
use std::process::Command;

pub(super) fn check(declarations: &str, program: &str) -> Vec<TypeDiagnostic> {
    let run = tempfile::tempdir().unwrap();
    project::write_project(run.path(), declarations, program).unwrap();
    let cargo = env::var_os("CARGO_HOME").map(PathBuf::from);
    let binary = env::var_os("HOME")
        .map(PathBuf::from)
        .into_iter()
        .chain(cargo.and_then(|p| p.parent().map(PathBuf::from)))
        .map(|home| home.join(DEFAULT_TSRS_REL_PATH))
        .find(|path| path.is_absolute() && path.is_file())
        .expect("install the pinned tsrs next to Cargo or under HOME");
    let output = Command::new(binary)
        .args(["--noEmit", "--pretty", "false", "--strict"])
        .current_dir(run.path())
        .env_clear()
        .output()
        .unwrap();
    assert!(output.stderr.is_empty(), "{output:?}");
    let reply = String::from_utf8(output.stdout).unwrap();
    if output.status.success() {
        assert!(reply.is_empty(), "{reply}");
        return Vec::new();
    }
    assert!(matches!(output.status.code(), Some(1 | 2)), "{reply}");
    let mut diagnostics = Vec::new();
    for error in reply.lines() {
        if error.starts_with(' ') && !diagnostics.is_empty() {
            continue; // A multi-line diagnostic's explanation.
        }
        let (location, error) = error
            .strip_prefix("program.ts(")
            .unwrap()
            .split_once("): error TS")
            .unwrap();
        let (line, column) = location.split_once(',').unwrap();
        let (code, message) = error.split_once(": ").unwrap();
        diagnostics.push(TypeDiagnostic {
            file: "program.ts".into(),
            line: line.parse().unwrap(),
            column: column.parse().unwrap(),
            code: format!("TS{}", code.parse::<u32>().unwrap()),
            message: message.into(),
        });
    }
    assert!(!diagnostics.is_empty(), "{reply}");
    diagnostics
}
