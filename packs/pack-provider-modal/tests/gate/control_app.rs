//! The control app's own tests: its file runs under Python against a stand-in for Modal's client.

use std::process::Command;

#[test]
fn the_control_app_passes_its_own_tests() {
    let tests = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/ctl/test_oneiron_ctl.py");
    let ran = Command::new("python3").args(["-I", tests]).output();
    let ran = ran.expect("python3 runs");
    let said = String::from_utf8_lossy(&ran.stderr);
    assert!(ran.status.success() && said.contains("\nOK"), "{said}");
}
