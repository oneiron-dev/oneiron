//! One installed command, whoever set it up: a second set-up from a bundle adds no copy and keeps the Owner's choice of
//! when an update comes, and a pinned command is replaced by nobody.
use host_node::update::offer_verified;
use proofs_host::output_of;
use proofs_host::program::{in_a_home_of_its_own, program, said, script};
use serde_json::Value;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Installed<'a> {
    home: &'a Path,
    command: PathBuf,
}

impl Installed<'_> {
    /// The program, copied to a place that is gone afterwards, installs itself.
    fn set_up(&self, staged: &str) {
        let staged = self.home.join(staged);
        fs::create_dir_all(staged.parent().unwrap()).unwrap();
        fs::copy(program(), &staged).unwrap();
        let said = said(output_of(
            Command::new(&staged)
                .args(["host", "init", "--to"])
                .arg(self.home.join(".oneiron")),
        ));
        assert_eq!(said, format!("{}\n", self.command.display()));
        fs::remove_file(staged).unwrap();
    }

    fn update(&self, by: &Path, args: &[&str]) -> Output {
        output_of(Command::new(by).args(["host", "update"]).args(args))
    }

    /// The mode the command stands in, and the version that waits.
    fn status(&self) -> (String, Value) {
        let status = said(self.update(&self.command, &["--status", "--json"]));
        let mut status: Value = serde_json::from_str(&status).unwrap();
        (
            status["mode"].as_str().unwrap().to_string(),
            status["waiting_version"].take(),
        )
    }

    /// A release that says its version, offered as verified.
    fn offer(&self, version: &str) -> std::io::Result<()> {
        let release = script(
            self.home,
            "release",
            &format!("#!/bin/sh\necho {version}\n"),
        );
        offer_verified(version, &release)
    }
}

/// The programs under a folder.
fn programs(folder: &Path) -> usize {
    let entries = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().path());
    entries
        .map(|path| {
            if path.is_dir() {
                programs(&path)
            } else {
                usize::from(path.metadata().unwrap().mode() & 0o111 != 0)
            }
        })
        .sum()
}

#[test]
fn pin_blocks_an_already_waiting_update() {
    in_a_home_of_its_own(
        module_path!(),
        "pin_blocks_an_already_waiting_update",
        |home| {
            let installed = Installed {
                home,
                command: home.join(".oneiron/bin/oneiron"),
            };
            installed.set_up("cli/oneiron");
            assert_eq!(installed.status(), ("automatic".into(), Value::Null));
            let first = fs::metadata(&installed.command).unwrap();
            let by = |args: &[&str]| installed.update(&installed.command, args);
            said(by(&["--mode", "on-press"]));
            installed.set_up("Oneiron.app/Contents/MacOS/oneiron");
            assert_eq!(installed.status(), ("on-press".into(), Value::Null));
            assert_eq!(programs(&home.join(".oneiron")), 1);

            installed.offer("release-B").unwrap();
            said(by(&["--pin"]));
            assert!(
                installed
                    .offer("release-C")
                    .unwrap_err()
                    .to_string()
                    .contains("pinned")
            );
            let pressed = by(&["--now"]);
            assert!(
                !pressed.status.success()
                    && String::from_utf8_lossy(&pressed.stderr).contains("pinned")
            );
            assert_eq!(installed.status(), ("pinned".into(), "release-B".into()));
            assert_eq!(
                fs::metadata(&installed.command).unwrap().ino(),
                first.ino(),
                "it was not replaced"
            );
            said(by(&["--unpin"]));
            assert_eq!(installed.status().0, "on-press");
            said(by(&["--now"]));
            let runs = || said(output_of(&mut Command::new(&installed.command)));
            assert_eq!(
                (runs().as_str(), programs(&home.join(".oneiron"))),
                ("release-B\n", 1)
            );

            said(installed.update(&program(), &["--mode", "automatic"]));
            installed.offer("release-D").unwrap();
            assert_eq!(runs(), "release-D\n", "at once");
        },
    );
}
