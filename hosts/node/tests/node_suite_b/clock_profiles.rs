//! Profile syntax is portable. The installed house runner requires Linux.

use crate::clock_profile::profile;
use host_node::clock::{ClockError, read_profile};
use proofs_host::native::House;
use proofs_host::program::{kit_env, with};
use serde_json::json;

#[cfg(target_os = "linux")]
pub(super) fn plan(h: &House, mode: &str) -> String {
    h.plan(mode, |nonce| format!("said {nonce}"))
}

#[test]
fn boxed_profiles_do_not_allow_a_set_of_rooms() {
    let h = House::new();
    kit_env(&h.file("NEW/.mcp.json"), "ONEIRON_HARNESS", "antigravity");
    let base = json!({
        "harness_protocol":"antigravity",
        "entries":[{"name":"run","when":"now","args":["--model","m1"]}]
    });
    let valid = profile(&h, "boxed", base.clone());
    assert!(read_profile(&valid).unwrap().uses_box());
    let invalid = profile(&h, "rooms", with(&base, json!({"rooms":{"member":true}})));
    assert_eq!(read_profile(&invalid), Err(ClockError::InvalidProfile));
    #[cfg(target_os = "linux")]
    assert_eq!(
        h.clock_refuses(&invalid),
        (Some(2), "clock.invalid_profile\n".into())
    );
}

pub fn unapproved_house_profiles(h: &House, check: impl Fn(&std::path::Path)) {
    for protocol in ["antigravity", "claude-code"] {
        kit_env(&h.file("NEW/.mcp.json"), "ONEIRON_HARNESS", protocol);
        let mut args = json!({"harness_hold":"house"});
        if protocol == "antigravity" {
            args["harness_protocol"] = json!(protocol);
        }
        for more in [json!({}), json!({"rooms":{"member":true}})] {
            let path = profile(h, "unauthorized", with(&args, more));
            read_profile(&path).expect("only the owner's authorization is absent");
            check(&path);
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn house_clock_refuses_without_opening_the_journal() {
    let h = House::new();
    let path = profile(&h, "house", json!({}));
    read_profile(&path).unwrap();
    let journal = h.file("home/.oneiron/clock");
    assert!(!journal.exists());
    let refused = |path: &std::path::Path| {
        for executable in [
            proofs_host::program::program(),
            env!("CARGO_BIN_EXE_host-node").into(),
        ] {
            let out = std::process::Command::new(executable)
                .env_clear()
                .env("HOME", h.file("home"))
                .args(["host", "clock"])
                .arg(path)
                .output()
                .unwrap();
            assert_eq!(out.status.code(), Some(1));
            assert!(out.stdout.is_empty());
            assert_eq!(out.stderr, b"clock.unavailable\n");
            assert!(!journal.exists());
        }
    };
    refused(&path);
    unapproved_house_profiles(&h, refused);
}
