//! Render through the host CLI and decode the bytes without installing a launchd job.

use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};

fn render(suffix: &str) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_host-node"));
    cmd.args(["host", "init", "launchd", "render"]);
    for (option, value) in [
        ("--label", "dev.oneiron.engine.vault"),
        ("--executable", "/bin/engine"),
        ("--data", "/vault"),
        ("--keys", "/keys"),
        ("--seats", "/seats"),
    ] {
        cmd.arg(option).arg(format!("{value}{suffix}"));
    }
    cmd
}

fn success(cmd: &mut Command) -> Vec<u8> {
    let output = cmd.output().unwrap();
    assert!(output.status.success(), "{output:?}");
    output.stdout
}

fn plist(bytes: &[u8]) -> Value {
    let decode = "import json, plistlib, sys
json.dump(plistlib.loads(sys.stdin.buffer.read()), sys.stdout)";
    let mut python = Command::new("python3")
        .args(["-I", "-c", decode])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    python.stdin.take().unwrap().write_all(bytes).unwrap();
    let output = python.wait_with_output().unwrap();
    assert!(output.status.success());
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn each_side_is_optional_and_a_later_bare_job_is_byte_identical() {
    let soft = plist(&success(render("").args(["--soft", "NumberOfFiles=0"])));
    assert_eq!(soft["SoftResourceLimits"], json!({"NumberOfFiles": 0}));
    assert!(soft.get("HardResourceLimits").is_none());

    let hard = plist(&success(
        render("").args(["--hard", "NumberOfProcesses=91"]),
    ));
    assert_eq!(hard["HardResourceLimits"], json!({"NumberOfProcesses": 91}));
    assert!(hard.get("SoftResourceLimits").is_none());

    assert_eq!(success(&mut render("")), BARE);
}

#[test]
fn repeated_limits_keep_shared_and_disjoint_keys_separate() {
    let bytes = success(render("").args([
        "--hard",
        "NumberOfFiles=8192",
        "--soft",
        "NumberOfProcesses=93",
        "--soft",
        "NumberOfFiles=2048",
        "--hard",
        "FileSize=4294967296",
    ]));
    let mut expected = plist(BARE);
    expected["SoftResourceLimits"] = json!({"NumberOfFiles": 2048, "NumberOfProcesses": 93});
    expected["HardResourceLimits"] = json!({"NumberOfFiles": 8192, "FileSize": 4294967296_u64});
    assert_eq!(plist(&bytes), expected);
}

#[test]
fn file_output_round_trips_escaped_arguments_and_sockets_with_limits() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("out/job.plist");
    let suffix = "&<>'\"";
    let mut cmd = render(suffix);
    cmd.args([
        "--soft",
        "CPU=60",
        "--no-run-at-load",
        "--hard",
        "Stack=65536",
    ])
    .arg("--to")
    .arg(&file);
    assert!(success(&mut cmd).is_empty());
    let job = plist(&fs::read(file).unwrap());
    assert_eq!(job["SoftResourceLimits"], json!({"CPU": 60}));
    assert_eq!(job["HardResourceLimits"], json!({"Stack": 65536}));
    assert_eq!(job["RunAtLoad"], false);
    assert_eq!(job["Label"], format!("dev.oneiron.engine.vault{suffix}"));
    assert_eq!(
        job["ProgramArguments"],
        json!([
            format!("/bin/engine{suffix}"),
            "run",
            format!("/vault{suffix}"),
            format!("/keys{suffix}"),
            "--seats",
            format!("/seats{suffix}")
        ])
    );
    let sockets = &job["Sockets"];
    assert_eq!(
        sockets["OwnerDoor"]["SockPathName"],
        format!("/keys{suffix}/door")
    );
    assert_eq!(
        sockets["SeatsDoor"]["SockPathName"],
        format!("/seats{suffix}")
    );
}

#[test]
fn invalid_limits_do_not_emit_a_job_or_create_the_target_directory() {
    let dir = tempfile::tempdir().unwrap();
    for option in ["--soft", "--hard"] {
        for entry in [
            "NumberOfFiles",
            "=10",
            "NoSuchResource=10",
            "NumberOfFiles=",
            "NumberOfFiles=-1",
            "NumberOfFiles=1.5",
            "NumberOfFiles=abc",
            "NumberOfFiles=1=2",
            "NumberOfFiles=18446744073709551616",
            "CPU=2",
        ] {
            let output = render("")
                .arg("--to")
                .arg(dir.path().join("missing/job.plist"))
                .args([option, "CPU=1", option, entry])
                .output()
                .unwrap();
            assert_eq!(
                output.status.code(),
                Some(2),
                "{option} {entry}: {output:?}"
            );
            assert!(!output.stderr.is_empty());
            assert!(output.stdout.is_empty());
        }
        let missing = render("").arg(option).output().unwrap();
        assert_eq!(missing.status.code(), Some(2));
        assert!(missing.stdout.is_empty());
    }
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}

// Captured from the parent CLI with the paths in render("").
const BARE: &[u8] = br#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN"
    "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key><string>dev.oneiron.engine.vault</string>
    <key>ProgramArguments</key>
    <array>
        <string>/bin/engine</string>
        <string>run</string>
        <string>/vault</string>
        <string>/keys</string>
        <string>--seats</string>
        <string>/seats</string>
    </array>
    <key>Sockets</key>
    <dict>
        <key>OwnerDoor</key><dict>
            <key>SockFamily</key><string>Unix</string>
            <key>SockType</key><string>stream</string>
            <key>SockPathName</key><string>/keys/door</string>
            <key>SockPathMode</key><integer>384</integer>
        </dict>
        <key>SeatsDoor</key><dict>
            <key>SockFamily</key><string>Unix</string>
            <key>SockType</key><string>stream</string>
            <key>SockPathName</key><string>/seats</string>
            <key>SockPathMode</key><integer>384</integer>
        </dict>
    </dict>
    <key>RunAtLoad</key><true/>
    <key>LimitLoadToSessionType</key><string>Aqua</string>
</dict>
</plist>
"#;
