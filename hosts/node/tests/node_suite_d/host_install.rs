//! `<program> host init --to <engine home> [--from <release>]` in a person's home.

use crate::shell::{mode, text, write};
use crate::update::{Home, refusal};
use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::Command;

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
        vec!["--to", "new", "--no-shell-changes"],
        vec!["--shells"],
        vec!["--shells", "--shells", "--to", "new"],
        vec!["--shells", "--to", "--no-shell-changes"],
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

#[test]
fn both_startup_files_are_checked_before_install() {
    let h = Home::new();
    let release = h.release("candidate", "exit 0");
    let other = h.beside("other");
    let decoy = other.join("oneiron");
    write(&decoy, "#!/bin/sh\nexit 1\n", 0o755);
    let engine = h.home.join("my engine");
    let zsh = h.home.join(".zshrc");
    let xdg = h.home.join("xdg");
    let fish = xdg.join("fish/conf.d/oneiron.fish");
    let install = |to: &Path, options: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_host-node"))
            .env_clear()
            .env("HOME", &h.home)
            .env("ZDOTDIR", &h.home)
            .env("XDG_CONFIG_HOME", &xdg)
            .env("PATH", &other)
            .args(["host", "init"])
            .args(options)
            .args(["--from", text(&release), "--to", text(to), "--shells"])
            .output()
            .unwrap()
    };
    write(&fish, "set -gx CUSTOM 1\n", 0o640);
    let before = h.all();
    for to in [&engine, &h.beside("outside"), Path::new("")] {
        refusal(install(to, &[]));
        assert_eq!(h.all(), before);
        assert!(!h.beside("outside").exists());
    }

    let success = |options: &[&str]| {
        let output = install(&engine, options);
        assert!(output.status.success(), "{output:?}");
        let warning = String::from_utf8(output.stderr).unwrap();
        assert_eq!(warning.lines().count(), 1);
        assert!(warning.contains(text(&decoy)), "{warning}");
        String::from_utf8(output.stdout).unwrap()
    };
    let preview = success(&["--no-shell-changes"]);
    assert_eq!(preview.matches("# oneiron PATH").count(), 2);
    assert!(!zsh.exists());
    assert_eq!(fs::read_to_string(&fish).unwrap(), "set -gx CUSTOM 1\n");
    let binary = engine.join("bin/oneiron");
    assert_eq!(fs::read(&binary).unwrap(), fs::read(&release).unwrap());
    assert_eq!(mode(&binary), 0o755);
    assert!(h.runs().is_empty());

    fs::remove_dir_all(xdg.join("fish")).unwrap();
    assert_eq!(
        success(&[]).lines().collect::<Vec<_>>(),
        [text(&binary), text(&zsh)]
    );
    assert!(!xdg.join("fish").exists());
    fs::create_dir(xdg.join("fish")).unwrap();
    assert_eq!(
        success(&[]).lines().collect::<Vec<_>>(),
        [text(&binary), text(&zsh), text(&fish)]
    );
    assert_eq!(
        preview,
        fs::read_to_string(&zsh).unwrap() + &fs::read_to_string(&fish).unwrap()
    );
}
