//! `<program> host init launchd render` writes a job for launchd, and nothing where an argument does not read.

use std::process::{Command, Output};

/// The rendering of a job whose paths end in `suffix`, with these words after it.
fn render(suffix: &str, more: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_host-node"));
    command.args(["host", "init", "launchd", "render"]);
    command.args(["--label", "dev.oneiron.engine.vault"]);
    for name in ["executable", "data", "keys", "seats"] {
        command.args([format!("--{name}"), format!("/{name}{suffix}")]);
    }
    command.args(more).output().unwrap()
}

/// The job starts nothing by itself: launchd holds both doors, each open to the user alone. A name with letters of XML is
/// written as text.
#[test]
fn both_doors_remain_on_demand() {
    let output = render(
        " <a> & b",
        &["--no-run-at-load", "--soft", "NumberOfFiles=10"],
    );
    assert!(output.status.success(), "{output:?}");
    let job = String::from_utf8(output.stdout).unwrap();
    let job: String = job.lines().map(str::trim).collect();
    let of = |name: &str| format!("<string>/{name} &lt;a&gt; &amp; b</string>");
    let words = ["data", "keys"].map(of).concat();
    let words = format!(
        "<array>{}<string>run</string>{words}<string>--seats</string>{}</array>",
        of("executable"),
        of("seats")
    );
    let socket = |name: &str, path: &str| {
        let kind =
            "<key>SockFamily</key><string>Unix</string><key>SockType</key><string>stream</string>";
        let path = format!("<key>SockPathName</key><string>/{path}</string>");
        format!(
            "<key>{name}</key><dict>{kind}{path}<key>SockPathMode</key><integer>384</integer></dict>"
        )
    };
    let owners = socket("OwnerDoor", "keys &lt;a&gt; &amp; b/door");
    let seats = socket("SeatsDoor", "seats &lt;a&gt; &amp; b");
    for part in [
        words,
        format!("<key>Sockets</key><dict>{owners}{seats}</dict>"),
        "<key>RunAtLoad</key><false/>".into(),
        "<key>NumberOfFiles</key><integer>10</integer>".into(),
    ] {
        assert!(job.contains(&part), "{part}\n{job}");
    }
}

#[test]
fn invalid_limits_do_not_emit_a_job_or_create_the_target_directory() {
    let folder = tempfile::tempdir().unwrap();
    let to = folder.path().join("missing/job.plist");
    for entry in [
        "NumberOfFiles",
        "=10",
        "NoSuchResource=10",
        "NumberOfFiles=",
        "NumberOfFiles=-1",
        "NumberOfFiles=1=2",
        "NumberOfFiles=18446744073709551616",
        "CPU=2",
    ] {
        for option in ["--soft", "--hard"] {
            let output = render(
                "",
                &["--to", to.to_str().unwrap(), option, "CPU=1", option, entry],
            );
            assert_eq!(
                (output.status.code(), output.stdout.len()),
                (Some(2), 0),
                "{option} {entry}"
            );
        }
    }
    assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
}
