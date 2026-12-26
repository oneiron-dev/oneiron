//! `<program> host init --to <engine home> [--from <release>]` in a person's home.

#[path = "../update/mod.rs"]
mod update;

use std::fs;
use std::os::unix::fs::symlink;
use std::process::Command;
use update::Home;

/// A source that is no program and a home that is no folder of the person's own are refused, and so are words that do not
/// read: nothing is written.
#[test]
fn refusals_and_syntax_errors_leave_the_home_untouched() {
    let home = Home::new();
    let at = |name: &str| home.home.join(name);
    for folder in ["blocked", "redirect", "occupied/bin"] {
        fs::create_dir_all(at(folder)).unwrap();
    }
    for (file, text) in [
        ("file", "keep"),
        ("empty", ""),
        ("blocked/bin", "not a folder"),
    ] {
        fs::write(at(file), text).unwrap();
    }
    symlink(&home.home, at("redirect/bin")).unwrap();
    symlink(at("file"), at("occupied/bin/oneiron")).unwrap();
    let before = home.all();
    let sources = ["missing", "empty", "blocked", "occupied/bin/oneiron"]
        .map(|from| (vec!["--to", "new", "--from", from], 1));
    let homes = ["", "file", "blocked", "redirect", "occupied"].map(|to| (vec!["--to", to], 1));
    let words = [
        vec!["--to", "--from"],
        vec!["--to", "new", "--from"],
        vec!["--to", "new", "--unknown"],
        vec!["--from", "file"],
        // The places nobody named are the linked program's to choose.
        vec![],
        vec!["--no-shell-changes"],
        vec!["--path", "vault"],
        vec!["--to", "engine", "--path", "vault"],
    ]
    .map(|words| (words, 2));
    for (args, code) in sources.into_iter().chain(homes).chain(words) {
        let mut init = Command::new(env!("CARGO_BIN_EXE_host-node"));
        let output = init
            .args(["host", "init"])
            .args(&args)
            .current_dir(&home.home)
            .env("HOME", &home.home)
            .output()
            .unwrap();
        assert_eq!(
            (output.status.code(), output.stdout.len()),
            (Some(code), 0),
            "{args:?}"
        );
        assert!(
            !output.stderr.is_empty() && home.all() == before,
            "{args:?}"
        );
    }
}
