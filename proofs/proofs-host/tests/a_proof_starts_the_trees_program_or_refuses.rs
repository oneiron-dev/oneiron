//! A proof that nobody told which program to start starts the one built from the tree under test, or none
//! (`proofs_host::program::program`). They are held together by one stamp of the sources (`host_built_from`): the
//! program tells the one it was built with, and the proof makes the tree's when it runs.

use proofs_host::output_of;
use proofs_host::program::{
    Home, PROGRAM_OF_ANOTHER_TREE, log_in_a_home_of_its_own, one_byte_apart, program, program_is,
    script, stamp_of, tree_under_test,
};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

#[test]
fn a_program_of_a_tree_one_byte_apart_is_refused_by_the_word() {
    const APART: &str = "A_TREE_ONE_BYTE_APART";
    if std::env::var_os(APART).is_some() {
        // A proof like any other, in the tree that cargo names to its process.
        Home::with(&[]);
        return;
    }
    let tree = tree_under_test().unwrap();
    let own = stamp_of(&tree).unwrap();
    // The program's own source, a text it carries from beside the sources, and the lock it is built by.
    for file in [
        "hosts/home/src/main.rs",
        "packs/pack-notes/PACK.md",
        "Cargo.lock",
    ] {
        let apart = one_byte_apart(&tree, file);
        let mut proof = Command::new(std::env::current_exe().unwrap());
        let this = "a_program_of_a_tree_one_byte_apart_is_refused_by_the_word";
        let package = apart.path().join("proofs/proofs-host");
        proof.args(["--exact", this]).env(APART, file);
        proof
            .env("CARGO_MANIFEST_DIR", package)
            .env_remove("M1_PROGRAM");
        let ran = output_of(&mut proof);
        let said = String::from_utf8(ran.stdout).unwrap();
        assert!(!ran.status.success(), "{file}: {said}");
        for told in [
            PROGRAM_OF_ANOTHER_TREE.as_str(),
            &own,
            &stamp_of(apart.path()).unwrap(),
            "cargo build -p host-home --bin oneiron",
        ] {
            assert!(said.contains(told), "{file}: `{told}` is not told: {said}");
        }
    }
}

#[test]
fn the_trees_own_program_passes() {
    let tree = tree_under_test().unwrap();
    let own = stamp_of(&tree).unwrap();
    assert_eq!(Home::with(&[]).status["built_from"], own);
    // What the program is not built from moves no stamp: a test, a note.
    for file in ["hosts/home/tests/native_job.rs", "hosts/home/NOTES.md"] {
        let apart = one_byte_apart(&tree, file);
        assert_eq!(stamp_of(apart.path()).unwrap(), own, "{file}");
    }
}

#[test]
fn a_named_program_runs_and_its_line_is_told() {
    let name = "a_named_program_runs_and_its_line_is_told";
    let other = "0".repeat(64);
    let log = log_in_a_home_of_its_own(module_path!(), name, |folder| {
        // The tree's own program behind a script that tells the stamp of another tree.
        let tell = format!("[ \"$1\" != built-from ] || {{ echo {other}; exit; }}");
        let run = format!("exec '{}' \"$@\"", program().display());
        let named = script(folder, "named", &format!("#!/bin/sh\n{tell}\n{run}\n"));
        program_is(named.to_str().unwrap());
        Home::with(&[]);
    });
    let Some(log) = log else { return };
    let told: Vec<_> = log.lines().filter(|line| line.contains("/named")).collect();
    assert!(told.len() == 1 && told[0].contains(&other), "{log}");
}

/// As a runner leaves it that hands `M1_PROGRAM` on and was given none.
#[test]
fn an_empty_m1_program_names_none() {
    const EMPTY: &str = "AN_EMPTY_M1_PROGRAM";
    if std::env::var_os(EMPTY).is_some() {
        assert!(program().is_file());
        return;
    }
    let mut proof = Command::new(std::env::current_exe().unwrap());
    let this = "an_empty_m1_program_names_none";
    proof
        .args(["--exact", this])
        .env(EMPTY, this)
        .env("M1_PROGRAM", "");
    let said = String::from_utf8(output_of(&mut proof).stdout).unwrap();
    assert!(said.contains("1 passed"), "{said}");
}

/// A program that cargo built by its name has cargo's record beside it: each file cargo read for it, and among them
/// those the program's build script told cargo of, which are the stamp's. One of the tree that cargo alone knows of
/// would let a program of other sources pass for the tree's.
#[test]
fn the_stamp_is_of_every_file_that_cargo_read_for_the_program() {
    const TOLD: &str = "/hosts/home/../../";
    let Ok(record) = std::fs::read_to_string(program().with_extension("d")) else {
        return;
    };
    let (built, files) = record.trim_end().split_once(": ").unwrap();
    let build_folder = Path::new(built).ancestors().nth(2).unwrap();
    let files: Vec<_> = files.split(' ').collect();
    let Some((tree, _)) = files.iter().find_map(|file| file.split_once(TOLD)) else {
        return;
    };
    let sources = files
        .iter()
        .filter(|file| !Path::new(file).starts_with(build_folder))
        .filter_map(|file| file.strip_prefix(tree));
    let (told, read): (Vec<_>, Vec<_>) = sources.partition(|file| file.starts_with(TOLD));
    let plain = |file: &str| {
        let mut plain = PathBuf::new();
        for part in Path::new(file) {
            if part == ".." {
                plain.pop();
            } else {
                plain.push(part);
            }
        }
        plain
    };
    let told: BTreeSet<_> = told.into_iter().map(plain).collect();
    let read: BTreeSet<_> = read.into_iter().map(plain).collect();
    let missed: Vec<_> = read.difference(&told).collect();
    assert!(
        missed.is_empty(),
        "host_built_from finds no way to {missed:?}"
    );
}
