//! The actual home binary: linking does not install, and history is local to a place.

use host_home as _;
use host_node::door;
use pack_model_library::forms::{Build, Entry, Hub, List, PlanRevision, Put, PutResult, Read};
use proofs_host::{Machine, output_of};
use serde_json::{Value, json};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const PROGRAM: &str = env!("CARGO_BIN_EXE_oneiron");

struct Home {
    child: Child,
    socket: PathBuf,
}

impl Home {
    fn run(machine: &Machine) -> Self {
        let made = output_of(
            Command::new(PROGRAM)
                .arg("make")
                .arg(machine.data())
                .arg(machine.keys())
                .args(["--first-person", "Ann"]),
        );
        assert!(made.status.success(), "{made:?}");
        let mut home = Home {
            socket: door::door_in(&machine.keys()),
            child: Command::new(PROGRAM)
                .arg("run")
                .arg(machine.data())
                .arg(machine.keys())
                .stdout(Stdio::null())
                .spawn()
                .unwrap(),
        };
        let start = Instant::now();
        while UnixStream::connect(&home.socket).is_err() {
            assert_eq!(home.child.try_wait().unwrap(), None, "oneiron exited");
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "waiting for oneiron"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        home
    }

    fn install(&self) {
        let result = output_of(
            Command::new(PROGRAM)
                .args(["install", "library"])
                .env(door::DOOR_VAR, &self.socket),
        );
        assert!(result.status.success(), "{result:?}");
    }

    fn call(&self, place: &Value, verb: &str, args: Value) -> Value {
        let params = json!({"place":place, "verb":verb, "args":args});
        door::ask(&self.socket, "call", &params).unwrap()
    }

    fn done(&self, place: &Value, verb: &str, args: Value) -> Value {
        let mut answer = self.call(place, verb, args);
        assert_eq!(answer["result"]["answer"], "done", "{answer}");
        answer["result"]["output"].take()
    }

    fn read(&self, place: &Value, query: Value) -> List {
        serde_json::from_value(self.done(place, "library.plan.read", query)).unwrap()
    }

    fn put(&self, place: &Value, plan: Value) -> PutResult {
        serde_json::from_value(self.done(place, "library.plan.put", plan)).unwrap()
    }

    fn stop(mut self) {
        let reply = door::ask(&self.socket, "stop", &json!({})).unwrap();
        assert_eq!(reply["result"]["stopping"], true);
        assert!(self.child.wait().unwrap().success());
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn place() -> Value {
    serde_json::from_str(&door::new_world_place()).unwrap()
}

#[test]
fn inert_then_installed() {
    let machine = Machine::new();
    let home = Home::run(&machine);
    let linked = door::ask(&home.socket, "linked", &json!({})).unwrap();
    let packs = linked["result"]["packs"].as_array().unwrap();
    assert_eq!(packs.iter().filter(|p| p["name"] == "library").count(), 1);
    let at = place();
    let refused = home.call(&at, "library.plan.read", json!({}));
    assert_eq!(
        refused["error"]["data"]["word"], "gate.no_such_verb",
        "{refused}"
    );
    home.install();
    let empty = home.read(&at, json!({}));
    assert_eq!(empty.plan, None);
    assert_eq!(empty.budget_bytes, None);
    assert_eq!(empty.budget, "not set");
    home.stop();
    for (key, row) in machine.stored_rows() {
        assert!(!key.table.as_str().starts_with("library."));
        assert!(!row.kind.as_str().starts_with("library."));
    }
}

fn entry(id: &str, hub: &str, rank: Option<u32>) -> Value {
    json!({
        "choice_id":id, "hub":hub,
        "original":{"repo":format!("official/{id}"), "revision":"v1", "format":"gguf", "size_bytes":12},
        "classification":"chat", "evidence":"card", "rationale":"compare",
        "protected":false, "proposed":rank.is_some(), "proposal_rank":rank,
        "destination":format!("models/{id}")
    })
}

#[test]
fn ranked_entries_are_scoped() {
    let machine = Machine::new();
    let home = Home::run(&machine);
    home.install();
    let (here, there) = (place(), place());
    let mut second_entry = entry("second", "Gated", Some(2));
    second_entry["smaller"] = json!({
        "repo": "official/second-small", "revision": "v1", "format": "gguf", "size_bytes": 5
    });
    let mut held = entry("third", "Gone", None);
    held["held_description"] = json!("claimed on disk");
    held["alternative"] = json!("https://example.invalid/archive");
    let gone_unheld = entry("removed", "Gone", None);
    let mut p = json!({
        "source":"list", "floor_bytes":1,
        "entries":[entry("first", "Public", Some(9)), second_entry,
                    held, gone_unheld, entry("paper", "NoWeights", None)]
    });
    let mut unknown = p.clone();
    unknown["entries"][0]["original"]["available"] = json!(true);
    let bad = home.call(&here, "library.plan.put", unknown);
    assert_eq!(bad["error"]["data"]["word"], "host.door_frame", "{bad}");
    let first = home.put(&here, p.clone());
    let list = home.read(&here, json!({}));
    let plan = list.plan.as_ref().unwrap();
    assert_eq!(plan.digest, first.digest);
    assert_eq!(plan.entries[0].choice_id.as_deref(), Some("first"));
    assert_eq!(plan.entries.len(), 5);
    assert_eq!(list.proposal_order, ["second", "first"]);
    // proposed: first (12) + second.smaller (5) = 17
    // wanted: first (12) + second.smaller (5) = 17 (Gone unheld and NoWeights excluded)
    // held: third.original (12)
    assert_eq!(
        (list.proposed_bytes, list.wanted_bytes, list.held_bytes),
        (17, 17, 12)
    );
    let history = json!({"revision":first.digest});
    assert_eq!(home.read(&there, json!({})).plan, None);
    assert_eq!(home.read(&there, history.clone()).plan, None);
    let other = home.put(&there, p.clone());
    assert_ne!(first.digest, other.digest);
    p["expected"] = json!(first.digest);
    p["entries"][0]["proposal_rank"] = json!(1);
    let second = home.put(&here, p);
    assert_ne!(second.digest, first.digest);
    assert_eq!(
        home.read(&here, json!({})).proposal_order,
        ["first", "second"]
    );
    assert_eq!(home.read(&here, history), list);
    assert_eq!(
        home.read(&there, json!({})).plan.unwrap().digest,
        other.digest
    );
    home.stop();
}

#[test]
fn no_policy_or_copy_assertions_in_the_request() {
    let machine = Machine::new();
    let home = Home::run(&machine);
    home.install();
    let at = place();
    let mut proposal = entry("choice", "Public", Some(1));
    proposal["smaller"] = json!({
        "repo": "official/small", "revision": "main", "format": "gguf", "size_bytes": 1
    });
    let p = json!({"source": "plan", "floor_bytes": 0, "entries": [proposal]});
    for (pointer, key) in [
        ("", "budget_bytes"),
        ("", "author"),
        ("/entries/0", "copy_id"),
        ("/entries/0", "permission"),
        ("/entries/0/smaller", "available"),
    ] {
        let mut invalid = p.clone();
        invalid.pointer_mut(pointer).unwrap()[key] = json!(true);
        let reply = home.call(&at, "library.plan.put", invalid);
        assert_eq!(reply["error"]["data"]["word"], "host.door_frame", "{reply}");
    }
    let reply = home.call(&at, "library.plan.read", json!({"place": at}));
    assert_eq!(reply["error"]["data"]["word"], "host.door_frame", "{reply}");
    assert_eq!(home.read(&at, json!({})).plan, None);
    let saved = home.put(&at, p);
    let list = home.read(&at, json!({}));
    assert_eq!(list.plan.as_ref().unwrap().digest, saved.digest);
    assert_eq!(
        (list.proposed_bytes, list.wanted_bytes, list.held_bytes),
        (1, 1, 0)
    );

    // Every serialized form rejects unknown fields and Hub uses exact variant names.
    for (hub, text) in [
        (Hub::Public, "\"Public\""),
        (Hub::Gated, "\"Gated\""),
        (Hub::Gone, "\"Gone\""),
        (Hub::NoWeights, "\"NoWeights\""),
    ] {
        assert_eq!(serde_json::to_string(&hub).unwrap(), text);
        assert_eq!(serde_json::from_str::<Hub>(text).unwrap(), hub);
    }
    let mut build_json =
        serde_json::to_value(&list.plan.as_ref().unwrap().entries[0].original).unwrap();
    build_json["extra"] = json!(1);
    assert!(serde_json::from_value::<Build>(build_json).is_err());

    let mut entry_json = serde_json::to_value(&list.plan.as_ref().unwrap().entries[0]).unwrap();
    entry_json["extra"] = json!(1);
    assert!(serde_json::from_value::<Entry>(entry_json).is_err());

    let mut put_json = json!({"source": "s", "floor_bytes": 0, "entries": [], "extra": 1});
    assert!(serde_json::from_value::<Put>(put_json.take()).is_err());

    let mut saved_json = serde_json::to_value(&saved).unwrap();
    saved_json["extra"] = json!(1);
    assert!(serde_json::from_value::<PutResult>(saved_json).is_err());

    let read_json = json!({"revision": null, "extra": 1});
    assert!(serde_json::from_value::<Read>(read_json).is_err());

    let mut rev_json = serde_json::to_value(list.plan.as_ref().unwrap()).unwrap();
    rev_json["extra"] = json!(1);
    assert!(serde_json::from_value::<PlanRevision>(rev_json).is_err());

    let mut list_json = serde_json::to_value(&list).unwrap();
    list_json["extra"] = json!(1);
    assert!(serde_json::from_value::<List>(list_json).is_err());

    home.stop();
}
