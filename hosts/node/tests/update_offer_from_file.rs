//! `<program> host update --offer <program> --record <record>` and `--now`: a release that is offered is installed, waits,
//! or leaves the home as it was.

#[path = "update/mod.rs"]
mod update;

use host_node::update::{OfferOutcome, VerifiedRelease, offer_release};
use serde_json::{Value, json};
use std::fs;
use std::io::pipe;
use std::os::unix::fs::symlink;
use std::process::Command;
use update::{Home, chmod, refusal, text, told};

#[test]
fn an_automatic_update_offered_from_a_file_is_installed_at_once() {
    let home = Home::with_b_waiting();
    assert_eq!((home.runs().as_str(), home.installed().as_str()), ("", "a"));
    assert_eq!(home.status(), json!(["on-press", "b", ["b is new"]]));
    assert_eq!(
        home.ok(&["--now"]),
        "installed waiting update: b\nchanges:\n- b is new\n"
    );
    assert_eq!(
        (home.runs().as_str(), home.installed().as_str()),
        ("b ", "b")
    );
    assert_eq!(
        told(home.offer("c", "").output().unwrap()),
        "waiting update: c\nwaiting changes:\n- c is new\n"
    );
    home.ok(&["--mode", "automatic"]);
    assert_eq!(
        told(home.offer("d", "").output().unwrap()),
        "installed update: d\nchanges:\n- d is new\n"
    );
    assert_eq!(
        (home.runs().as_str(), home.installed().as_str()),
        ("b d ", "d")
    );
    assert_eq!(home.status(), json!(["automatic", null, null]));
}

#[test]
fn an_update_record_that_does_not_read_is_refused_and_changes_nothing() {
    let home = Home::new();
    let program = home.release("a", "");
    let hash = "0".repeat(64);
    let denied = |record: &str, why: &str| {
        let error = refusal(home.offer_with(&program, record).output().unwrap());
        assert!(error.contains(why), "{record}: {error}");
        assert!(home.all().is_empty(), "{record}");
    };
    denied("{ damaged", "invalid JSON");
    for (record, why) in [
        (json!("damaged"), "JSON object"),
        (json!({"sha256": hash}), "version"),
        (json!({"version": " ", "sha256": hash}), "version"),
        (json!({"version": 3, "sha256": hash}), "version"),
        (json!({"version": "a"}), "no executable_hash or sha256"),
        (
            json!({"version": "a", "sha256": hash[1..]}),
            "sha256 is not",
        ),
        (
            json!({"version": "a", "executable_hash": "", "sha256": hash}),
            "executable_hash is not",
        ),
        (json!({"version": "a", "sha256": hash}), "sha256"),
    ] {
        denied(&record.to_string(), why);
    }

    // A release record, unlike older waiting metadata, may not name null changes.
    let sha256 = ring::digest::digest(&ring::digest::SHA256, &fs::read(&program).unwrap());
    let mut record = json!({"version":"a","sha256":core_base::hex::encode(sha256.as_ref())});
    for damaged in [
        json!(null),
        json!("one"),
        json!(1),
        json!(false),
        json!({"one":"two"}),
        json!([1]),
        json!([null]),
        json!(["one", null]),
        json!([["one"]]),
    ] {
        let why = match damaged {
            Value::Null => "changes is null, not a JSON array",
            Value::Array(_) => "changes entry is not a string",
            _ => "changes is not a JSON array",
        };
        record["changes"] = damaged;
        denied(&record.to_string(), why);
    }

    home.ok(&["--mode", "on-press"]);
    for changes in [None, Some(json!([])), Some(json!(["one", "two"]))] {
        record.as_object_mut().unwrap().remove("changes");
        if let Some(list) = &changes {
            record["changes"] = list.clone();
        }
        told(
            home.offer_with(&program, &record.to_string())
                .output()
                .unwrap(),
        );
        assert_eq!(
            home.status(),
            json!(["on-press", "a", changes.unwrap_or_else(|| json!([]))])
        );
    }
}

#[test]
fn staging_and_waiting_writes_refuse_symlink_directories() {
    let home = Home::with_b_waiting();
    let before = home.all();
    let folder = home.beside("folder");
    fs::create_dir(&folder).unwrap();
    let record = json!({"version": "c", "sha256": "0".repeat(64)}).to_string();
    for source in [&folder, &home.beside("missing")] {
        refusal(home.offer_with(source, &record).output().unwrap());
    }
    let waiting = home.at("update-waiting");
    chmod(&waiting, 0o500);
    refusal(home.offer("c", "").output().unwrap());
    chmod(&waiting, 0o700);
    assert_eq!((home.all(), home.runs().as_str()), (before, ""));

    for (mode, linked) in [("automatic", "bin"), ("on-press", "update-waiting")] {
        let home = Home::new();
        home.ok(&["--mode", mode]);
        let target = home.home.join("target");
        fs::create_dir(&target).unwrap();
        fs::write(target.join("oneiron"), "keep").unwrap();
        symlink(&target, home.at(linked)).unwrap();
        let before = home.all();
        refusal(home.offer("c", "").output().unwrap());
        assert_eq!(home.all(), before);
    }
}

#[test]
fn a_waiting_update_that_fails_its_first_run_is_rolled_back_and_still_waits() {
    let home = Home::with_b_waiting();
    told(home.offer("c", "exit 4").output().unwrap());
    let before = home.all();
    let why = home.refused(&["--now"]);
    assert!(
        why.contains("exit status: 4") && why.contains("the previous engine was restored"),
        "{why}"
    );
    assert_eq!(home.all(), before);
}

#[test]
fn an_update_that_hangs_at_its_first_run_is_killed_and_rolled_back() {
    let home = Home::new();
    told(home.offer("a", "").output().unwrap());
    let before = home.all();
    let pid = home.beside("pid");
    let hang = format!("echo $$ > '{}'\nexec sleep 600", pid.display());
    let why = refusal(home.offer("b", &hang).output().unwrap());
    assert!(
        why.contains("was killed") && why.contains("the previous engine was restored"),
        "{why}"
    );
    assert_eq!(home.all(), before);
    let runs = Command::new("kill")
        .args(["-0", fs::read_to_string(pid).unwrap().trim()])
        .output()
        .unwrap();
    assert!(!runs.status.success());
}

#[test]
fn a_notice_that_cannot_be_written_changes_neither_the_placement_nor_the_exit_code() {
    let takes_nothing = || pipe().unwrap().1;
    let home = Home::with_b_waiting();
    let unread = |mut command: Command| command.stdout(takes_nothing()).output().unwrap();
    for (command, code, error, installed) in [
        (home.offer("c", ""), 0, "waiting update: c", "a"),
        (home.update(&["--status"]), 1, "update mode: on-press", "a"),
        (
            home.update(&["--now"]),
            0,
            "installed waiting update: c",
            "c",
        ),
    ] {
        let output = unread(command);
        assert_eq!(
            (output.status.code(), home.installed().as_str()),
            (Some(code), installed)
        );
        let stderr = text(&output.stderr);
        assert!(
            stderr.starts_with("cannot write to stdout: ") && stderr.contains(error),
            "{output:?}"
        );
    }
    home.ok(&["--mode", "automatic"]);
    for (exit, code, installed) in [("exit 3", 1, "c"), ("", 0, "d")] {
        let mut offer = home.offer("d", exit);
        offer.stdout(takes_nothing()).stderr(takes_nothing());
        assert_eq!(
            (offer.status().unwrap().code(), home.installed().as_str()),
            (Some(code), installed)
        );
    }
}

#[test]
fn a_host_that_offers_a_release_itself_is_handed_the_same_notice() {
    let (_, test) = concat!(
        module_path!(),
        "::a_host_that_offers_a_release_itself_is_handed_the_same_notice"
    )
    .split_once("::")
    .unwrap();
    if let Some(program) = std::env::var_os("UPDATE_OFFERED_PROGRAM") {
        let changes = ["b is new"];
        let release = match std::env::var_os("UPDATE_OFFERED_AS_BYTES") {
            Some(_) => VerifiedRelease::from_bytes("b", fs::read(program).unwrap(), changes),
            None => VerifiedRelease::from_path("b", program, changes),
        };
        let OfferOutcome::Installed { notice, .. } = offer_release(&release).unwrap() else {
            panic!("it waits")
        };
        assert_eq!(notice, "installed update: b\nchanges:\n- b is new");
        return;
    }
    for as_bytes in [None, Some(("UPDATE_OFFERED_AS_BYTES", "1"))] {
        let home = Home::new();
        told(home.offer("a", "").output().unwrap());
        let mut child = Command::new(std::env::current_exe().unwrap());
        child
            .args(["--exact", test])
            .env("HOME", &home.home)
            .env_remove("UPDATE_OFFERED_AS_BYTES")
            .env("UPDATE_OFFERED_PROGRAM", home.release("b", ""))
            .envs(as_bytes);
        assert!(told(child.output().unwrap()).contains("1 passed"));
        assert_eq!(home.installed(), "b");
    }
}
