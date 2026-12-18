//! Home links generation wires; only the Owner's installs activate them, without a send.

use core_gate::core_body::part_a::pack::{BodyHereAnswer, CatalogueListing};
use host_node::door;
use pack_model_routing::kinds;
use proofs_host::{Machine, Service, output_of};
use serde_json::{Value, json};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const PROGRAM: &str = env!("CARGO_BIN_EXE_oneiron");
const WIRES: [&str; 3] = ["wire_chat", "wire_responses", "wire_messages"];

struct Home {
    child: Child,
    door: PathBuf,
}

impl Home {
    fn run(vault: &Machine, provider: &Service) -> Self {
        let made = output_of(
            Command::new(PROGRAM)
                .arg("make")
                .arg(vault.data())
                .arg(vault.keys())
                .args(["--first-person", "Ann"]),
        );
        assert!(made.status.success(), "make: {made:?}");

        let mut run = Command::new(PROGRAM);
        run.arg("run").arg(vault.data()).arg(vault.keys());
        for host in ["api.openai.com", "openrouter.ai", "api.anthropic.com"] {
            run.arg("--reach")
                .arg(format!("{host}={}", provider.address()));
        }
        let mut home = Self {
            child: run.stdout(Stdio::null()).spawn().expect("start oneiron"),
            door: door::door_in(&vault.keys()),
        };
        let start = Instant::now();
        while UnixStream::connect(&home.door).is_err() {
            assert_eq!(home.child.try_wait().unwrap(), None, "oneiron exited early");
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "waiting for the door"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        home
    }

    fn client(&self, args: &[&str], exit: i32) -> Value {
        let out = output_of(
            Command::new(PROGRAM)
                .args(args)
                .env(door::DOOR_VAR, &self.door),
        );
        assert_eq!(out.status.code(), Some(exit), "{args:?}: {out:?}");
        serde_json::from_slice(&out.stdout).expect("oneiron answers in JSON")
    }

    fn catalogue(&self) -> CatalogueListing {
        let mut reply = self.client(&["call", "pack.list_catalogue"], 0);
        assert_eq!(reply["answer"], "done", "{reply}");
        let listing: CatalogueListing = serde_json::from_value(reply["output"].take()).unwrap();
        assert!(listing.unreadable.is_empty());
        listing
    }

    fn stop(mut self) {
        assert_eq!(self.client(&["stop"], 0)["stopping"], true);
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

#[test]
fn generation_wires_are_inert_until_installed_and_installation_sends_nothing() {
    let vault = Machine::new();
    let provider = Service::start(vec![]);
    let home = Home::run(&vault, &provider);
    let linked = door::ask(&home.door, "linked", &json!({})).unwrap();
    let wires: Vec<_> = linked["result"]["packs"]
        .as_array()
        .expect("linked packs")
        .iter()
        .map(|pack| pack["name"].as_str().expect("pack name"))
        .filter(|name| WIRES.contains(name))
        .collect();
    assert_eq!(wires, WIRES);

    let before = home.catalogue();
    for wire in WIRES {
        assert!(!before.packs.iter().any(|p| p.name.as_str() == wire));
        let refused = home.client(&["call", &format!("{wire}.describe"), "null"], 1);
        assert_eq!(refused["data"]["word"], "gate.no_such_verb", "{refused}");
    }

    let packs = ["model"].into_iter().chain(WIRES);
    for name in packs.clone() {
        let installed = home.client(&["install", name], 0);
        assert_eq!(installed["answer"], "done", "install {name}: {installed}");
    }
    let after = home.catalogue();
    for name in packs {
        let pack = after
            .packs
            .iter()
            .find(|p| p.name.as_str() == name)
            .unwrap();
        assert_eq!(pack.here, Some(BodyHereAnswer::Active), "{name}");
    }
    home.stop();
    assert!(provider.seen().is_empty(), "unexpected generation request");
    for (_, row) in vault.stored_rows() {
        assert_ne!(row.kind, kinds::PROVIDER, "unexpected default provider");
        assert_ne!(row.kind, kinds::OFFER, "unexpected default offer");
    }
}
