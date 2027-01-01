//! The program itself: what it links comes into force when the Owner installs it, stays over a stop, and what it may
//! reach is the hosts its packs declare and the servers he named.
use core_pack_api::Declaration;
use core_pack_api::base::hex;
use proofs_host::program::{Home, text, wait_for, word};
use proofs_host::seats::clock::Carrying;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::process::Stdio;

#[path = "../../node/tests/door/backup.rs"]
mod backup;
#[path = "all/handoffs.rs"]
mod handoffs;
use handoffs::{HANDLERS, authorized_requests};

#[test]
fn sealed_image_cli_oneiron_binary_backup_and_restore_end_to_end() {
    backup::round_trip(false);
}

#[test]
fn sealed_image_fix_hold_oneiron_binary_live_backup_and_copied_keys_restore() {
    backup::round_trip(true);
}

#[test]
fn a_linked_pack_answers_no_such_verb_until_the_owner_installs_it_at_the_door() {
    let mut home = Home::with(&[]);
    let find = json!({"verb": "notes.find", "args": {"words": "heirloom", "kind": null, "count": null}, "place": home.place});
    assert_eq!(word(&home.ask("call", find)), "gate.no_such_verb");
    let stranger = home.run(["install", "no_such_pack"]);
    assert!(
        !stranger.status.success()
            && String::from_utf8_lossy(&stranger.stderr).contains("host.not_linked")
    );
    home.install("notes");
    let made = home.note(
        "observation",
        "Garden",
        "the heirloom tomatoes ripen in august",
        &[],
    );
    home.restart();
    let found = home.owner(
        "notes.find",
        json!({"words": "heirloom", "kind": null, "count": null}),
    );
    assert_eq!(found[0]["note"]["note"], made["note"]);
}

#[test]
fn the_network_table_holds_the_hosts_the_linked_packs_declare() {
    let mut home = Home::with(&[]);
    let linked = home.ask("linked", json!({}))["result"]["packs"].take();
    let mut expected =
        BTreeSet::from(["reaches model.home at 127.0.0.1:9, in the clear".to_string()]);
    for pack in linked.as_array().unwrap() {
        let declared =
            Declaration::decode(&hex::decode_vec_any_case(text(&pack["declaration_raw"])).unwrap())
                .unwrap();
        let hosts = declared.requests.shapes.iter().map(|shape| &shape.host);
        // A marker is no host, nor is the machine's own unit.
        let hosts = hosts.filter(|host| !host.starts_with('@') && *host != "linux-scope.host");
        expected
            .extend(hosts.map(|host| format!("reaches {host}, resolved at port 443, over TLS")));
    }
    assert!(expected.len() > 5);
    home.stop();
    let mut run = home.program();
    run.arg("run")
        .arg(home.machine.data())
        .arg(home.machine.keys())
        .args(["--reach", "model.home=127.0.0.1:9"]);
    let host = run.stdout(Stdio::piped()).spawn().unwrap();
    wait_for("the door", || {
        home.run(["stop"]).status.success().then_some(())
    });
    let printed = String::from_utf8(host.wait_with_output().unwrap().stdout).unwrap();
    let reaches: BTreeSet<String> = printed
        .lines()
        .filter(|line| line.starts_with("reaches "))
        .map(str::to_string)
        .collect();
    assert_eq!(reaches, expected);
}

// The turn runner for shell harnesses requires a private Linux PID namespace.
#[cfg(target_os = "macos")]
pub(crate) fn house_clock_refused(
    home: &Home,
    team: &proofs_host::seats::Team,
    profile: &std::path::Path,
) {
    let takes = home.wake(team)["takes"].as_u64().unwrap();
    let intents = home.clock_events("intent");
    let result = proofs_host::output_of(home.program().args(["host", "clock"]).arg(profile));
    assert_eq!(result.status.code(), Some(1), "{result:?}");
    assert_eq!(
        String::from_utf8(result.stderr).unwrap().trim(),
        "clock.unavailable"
    );
    assert_eq!(home.wake(team)["takes"], takes);
    assert_eq!(home.clock_events("intent"), intents);
}

#[test]
fn pending_handoffs_survive_a_restart_without_an_order_or_wake() {
    let mut lane = Carrying::to(&HANDLERS, "exit 1");
    let ask = lane.ask_owner();
    let lead = &lane.team.lead;
    let requested = HANDLERS.map(|kind| lane.home.asks_for(lead, kind, "Check these figures"));
    let tickets = authorized_requests(&lane);
    assert_ne!(tickets[0], tickets[1]);
    let pending = |lane: &Carrying| {
        let home = &lane.home;
        assert_eq!(home.wake(&lane.team)["takes"], 0);
        assert!(lane.peers.iter().all(|peer| peer.heard().is_empty()));
        let orders = home.by(&lane.team.lead, "gpu.order.list", Value::Null);
        assert_eq!(orders, json!([]));
        let open = lane.open();
        let items = open["items"].as_array().unwrap();
        for id in std::iter::once(&ask).chain(&requested).chain(&tickets) {
            assert!(id.is_string());
            assert_eq!(
                items.iter().filter(|item| item["id"] == *id).count(),
                1,
                "{id}"
            );
        }
    };
    lane.home.wakes("paused");
    pending(&lane);
    lane.home.restart();
    lane.home.wakes("resumed");
    #[cfg(target_os = "macos")]
    house_clock_refused(&lane.home, &lane.team, &lane.home.file("profile"));
    pending(&lane);
}
