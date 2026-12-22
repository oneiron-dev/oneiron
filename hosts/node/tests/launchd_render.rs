//! Exercise the command line without enrolling a job or opening a vault.

use std::fs;
use std::path::Path;
use std::process::Command;
use tempfile::TempDir;

const LABEL: &str = "dev.oneiron.engine.vault";

fn render(home: &TempDir) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_host-node"));
    cmd.env("HOME", home.path())
        .current_dir(home.path())
        .args(["host", "init", "launchd", "render"]);
    cmd
}

fn job(home: &TempDir, suffix: &str) -> Command {
    let mut cmd = render(home);
    cmd.args(["--label", LABEL]);
    for name in ["executable", "data", "keys", "seats"] {
        cmd.arg(format!("--{name}"))
            .arg(home.path().join(format!("{name}{suffix}")));
    }
    cmd
}

fn success(cmd: &mut Command) -> String {
    let output = cmd.output().unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

fn failure(cmd: &mut Command, code: i32) {
    let output = cmd.output().unwrap();
    assert_eq!(output.status.code(), Some(code), "{output:?}");
    assert!(!output.stderr.is_empty());
    assert!(output.stdout.is_empty());
}

fn assert_empty(home: &TempDir) {
    assert_eq!(fs::read_dir(home.path()).unwrap().count(), 0);
}

fn expected_socket(name: &str, path: &str) -> String {
    format!(
        "<key>{name}</key><dict>\
         <key>SockFamily</key><string>Unix</string>\
         <key>SockType</key><string>stream</string>\
         <key>SockPathName</key><string>{path}</string>\
         <key>SockPathMode</key><integer>384</integer></dict>"
    )
}

fn assert_job(xml: &str, home: &Path, suffix: &str, run_at_load: bool) {
    assert!(xml.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>"));
    assert!(!xml.contains("SockServiceName"));
    assert!(!xml.contains("SockNodeName"));
    let root = home.display();
    let owner = expected_socket("OwnerDoor", &format!("{root}/keys{suffix}/door"));
    let seats = expected_socket("SeatsDoor", &format!("{root}/seats{suffix}"));
    let (_, body) = xml.split_once("<plist version=\"1.0\">").unwrap();
    let compact: String = body.lines().map(str::trim).collect();
    assert_eq!(
        compact,
        format!(
            "<dict><key>Label</key><string>{LABEL}</string>\
             <key>ProgramArguments</key><array>\
             <string>{root}/executable{suffix}</string><string>run</string>\
             <string>{root}/data{suffix}</string><string>{root}/keys{suffix}</string>\
             <string>--seats</string><string>{root}/seats{suffix}</string></array>\
             <key>Sockets</key><dict>{owner}{seats}</dict>\
             <key>RunAtLoad</key><{run_at_load}/>\
             <key>LimitLoadToSessionType</key><string>Aqua</string></dict></plist>"
        )
    );
}

#[test]
fn both_doors_remain_on_demand() {
    let home = tempfile::tempdir().unwrap();
    let xml = success(job(&home, "").arg("--no-run-at-load"));
    assert_job(&xml, home.path(), "", false);
    assert_empty(&home);
}
