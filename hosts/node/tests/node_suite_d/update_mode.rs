//! `<program> host update --mode/--pin/--unpin/--status`: when an engine home takes a release.

use crate::update::{Home, VERSION, chmod, refusal};
use serde_json::json;
use std::fs;
use std::os::unix::fs::symlink;

/// The mode is kept in a private file of the engine home; a pin holds everything that is offered, keeps what waits and
/// gives back the mode before it.
#[test]
fn update_mode_is_kept_in_engine_home() {
    let home = Home::new();
    assert_eq!(home.status(), json!(["automatic", null, null]));
    assert!(home.ok(&["--now"]).contains("no waiting update"));
    let bad = home.update(&["--mode", "bogus"]).output().unwrap();
    assert!(!bad.status.success(), "{bad:?}");
    assert!(home.all().is_empty());

    let home = Home::with_b_waiting();
    let modes = home.all();
    assert_eq!(
        (
            modes[&home.at("")].1 & 0o777,
            modes[&home.at("update-mode.json")].1 & 0o777
        ),
        (0o700, 0o600)
    );
    assert!(home.ok(&["--pin"]).contains(VERSION));
    home.ok(&["--pin"]);
    let pinned = home.all();
    let held = format!("pinned to version {VERSION}");
    for reason in [
        home.refused(&["--now"]),
        refusal(home.offer("c", "").output().unwrap()),
    ] {
        assert!(reason.contains(&held), "{reason}");
    }
    assert_eq!(home.all(), pinned);
    let status = home.ok(&["--status"]);
    assert!(
        status.contains("pinned")
            && status.contains(VERSION)
            && status.contains("waiting update: b"),
        "{status}"
    );
    home.ok(&["--unpin"]);
    assert_eq!(home.status(), json!(["on-press", "b", ["b is new"]]));
    let output = home
        .update(&["--status"])
        .env_remove("HOME")
        .output()
        .unwrap();
    assert!(refusal(output).contains("HOME"));
}

/// A mode file that is damaged or cannot be read, and an engine home that is a link or a file, are refused and stay; a
/// mode that is set anew mends a damaged file.
#[test]
fn mode_and_status_refuse_dangling_links_and_files() {
    let home = Home::new();
    home.ok(&["--mode", "on-press"]);
    let file = home.at("update-mode.json");
    let reads = [
        &["--status"][..],
        &["--status", "--json"],
        &["--pin"],
        &["--now"],
    ];
    chmod(&file, 0o000);
    let before = home.all();
    for args in reads.into_iter().chain([&["--unpin"][..]]) {
        home.refused(args);
    }
    assert_eq!(home.all(), before);
    chmod(&file, 0o600);
    assert_eq!(home.status()[0], "on-press");
    fs::write(&file, "{ damaged").unwrap();
    let before = home.all();
    for args in reads {
        let reason = home.refused(args);
        assert!(reason.contains("cannot parse"), "{reason}");
    }
    let reason = refusal(home.offer("c", "").output().unwrap());
    assert!(reason.contains("cannot parse"), "{reason}");
    assert_eq!(home.all(), before);
    home.ok(&["--mode", "on-press"]);
    assert_eq!(home.status()[0], "on-press");
    fs::write(&file, r#"{"mode":"pinned"}"#).unwrap();
    home.ok(&["--unpin"]);
    assert_eq!(home.status()[0], "automatic");

    for (linked, exists) in [(true, false), (false, true), (true, true)] {
        let home = Home::new();
        let engine = home.home.join(".oneiron");
        if exists {
            fs::write(
                if linked {
                    home.home.join("target")
                } else {
                    engine.clone()
                },
                "keep",
            )
            .unwrap();
        }
        if linked {
            symlink(home.home.join("target"), &engine).unwrap();
        }
        let before = home.all();
        home.refused(&["--mode", "on-press"]);
        home.refused(&["--status"]);
        assert_eq!(home.all(), before);
    }
}
