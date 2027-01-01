//! macOS has no Linux process lineage. Supply a machine identity for local
//! marks and use the hook's foreign-server heartbeat to model liveness.
use core_pack_api::base::hex;
use host_node::hook::{BEAT_BOUND_SECONDS, OPEN_TURNS};
use proofs_host::program::Seat;
use proofs_host::sessions::Session;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

pub const KEEPER: &str = "kept by 123/1 remote boot";

pub fn identify(cmd: &mut Command, folder: &Path) {
    let file = folder.join("machine-id");
    fs::write(&file, "fixture-host").unwrap();
    cmd.env("ONEIRON_MACHINE_ID_PATH", file);
}

pub fn start(session: &Session<'_>, script: Option<&str>) {
    let body = script.unwrap_or("\"$@\"");
    let script = format!(
        r#"#!/bin/sh
export ONEIRON_MACHINE_ID_PATH="$HOME/machine-id"
mkdir -p "$HOME" && printf fixture-host > "$ONEIRON_MACHINE_ID_PATH" || exit 1
{body}
"#
    );
    session.start_under(&script);
}

fn mark(seat: &Seat, session: &str) -> PathBuf {
    seat.folder
        .join(OPEN_TURNS)
        .join(hex::encode(session.as_bytes()))
}

pub fn kept(seat: &Seat, session: &str) {
    let mut file = fs::OpenOptions::new()
        .append(true)
        .open(mark(seat, session))
        .unwrap();
    writeln!(file, "{KEEPER}").unwrap();
}

pub fn expired(seat: &Seat, session: &str) {
    let path = mark(seat, session);
    if !fs::read_to_string(&path)
        .unwrap()
        .lines()
        .any(|l| l == KEEPER)
    {
        kept(seat, session);
    }
    let then = SystemTime::now() - Duration::from_secs(BEAT_BOUND_SECONDS + 5);
    fs::OpenOptions::new()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(then)
        .unwrap();
}

// Replay a mark from an ended local process. The hook itself can't infer
// a local PID here. An explicit harness bypasses the grace period.
pub fn gone(seat: &Seat, session: &str, explicit: bool) {
    let path = mark(seat, session);
    let text = fs::read_to_string(&path).unwrap();
    assert!(
        text.lines().any(|l| l == "machine fixture-host -"),
        "{text}"
    );
    assert!(text.lines().any(|l| l == "harness -"), "{text}");
    let source = if explicit {
        "\nharness-source explicit"
    } else {
        ""
    };
    let named = format!("harness 999999999/1{source}\n");
    fs::write(path, text.replace("harness -\n", &named)).unwrap();
}
