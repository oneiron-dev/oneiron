//! The stock host links budget, but only an installed vault has its work entry.

#[path = "../src/linked.rs"]
mod linked;

use core_gate::core_body::part_a::pack::{BodyHereAnswer, CatalogueEntry, CatalogueListing};
use core_pack_api::WorkTry;
use core_pack_api::base::hex;
use host_node::{door, forms::Forms};
use pack_budget_presets::forms::{Passed, Said, TellArgs};
use pack_budget_presets::{PACK, keys, ladder, verbs};
use proofs_host::{Machine, output_of};
use serde_json::{Value, json};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const PROGRAM: &str = env!("CARGO_BIN_EXE_oneiron");

fn make() -> Machine {
    let vault = Machine::new();
    let made = output_of(
        Command::new(PROGRAM)
            .arg("make")
            .arg(vault.data())
            .arg(vault.keys())
            .args(["--first-person", "Ann"]),
    );
    assert!(made.status.success(), "make: {made:?}");
    vault
}

fn telling() -> WorkTry {
    let args = TellArgs {
        line: b"garden".to_vec(),
        period: 1,
        cap: 100,
        passed: vec![Passed {
            share: 95,
            agent_told: true,
            payer_owed: false,
        }],
        said: Said::Land,
    };
    WorkTry {
        key: b"garden-level".to_vec(),
        bytes: postcard::to_allocvec(&args).unwrap(),
        number: 1,
        left: None,
    }
}

#[test]
fn tell_forms_use_the_core_work_frame() {
    let home = linked::linked();
    let core = core_gate::tables::core_decl().unwrap();
    let forms = Forms::of(&core, &home.compiled, &home.forms);
    let work = telling();
    let text = serde_json::to_string(&work).unwrap();
    let bytes = forms.args(&verbs::TELL, &text, None).unwrap().unwrap();
    assert_eq!(bytes, postcard::to_allocvec(&work).unwrap());
    let count = postcard::to_allocvec(&1_u32).unwrap();
    assert_eq!(
        forms.output(&verbs::TELL, &count),
        Some(json!({"marks_written": 1}))
    );
}

struct Host {
    child: Child,
    door: PathBuf,
}

impl Host {
    fn run(vault: &Machine) -> Self {
        let child = Command::new(PROGRAM)
            .arg("run")
            .arg(vault.data())
            .arg(vault.keys())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("start oneiron");
        let mut host = Self {
            child,
            door: door::door_in(&vault.keys()),
        };
        let start = Instant::now();
        while UnixStream::connect(&host.door).is_err() {
            assert_eq!(host.child.try_wait().unwrap(), None, "host exited early");
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "waiting for the door"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        host
    }

    fn ask(&self, method: &str, params: Value) -> Value {
        door::ask(&self.door, method, &params).expect("the door answers")
    }

    fn install_budget(&self) {
        let out = output_of(
            Command::new(PROGRAM)
                .args(["install", PACK.as_str()])
                .env(door::DOOR_VAR, &self.door),
        );
        assert!(out.status.success(), "install budget: {out:?}");
        let reply: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(reply["answer"], "done", "{reply}");
    }

    // The build already knows the pack's setting defaults. Only the vault's catalogue
    // tells us whether the owner actually installed the pack here.
    fn budget_in_catalogue(&self) -> Option<CatalogueEntry> {
        let mut reply = self.ask("call", json!({"verb": "pack.list_catalogue", "args": null}));
        let listing: CatalogueListing =
            serde_json::from_value(reply["result"]["output"].take()).unwrap();
        assert!(listing.unreadable.is_empty(), "{listing:?}");
        listing.packs.into_iter().find(|pack| pack.name == PACK)
    }

    fn commit(&self) -> u64 {
        self.ask("status", json!({}))["result"]["commit"]
            .as_u64()
            .expect("vault commit")
    }

    fn assert_tell_refused(&self, why: &str) {
        let work = telling();
        for params in [
            json!({"verb": verbs::TELL, "args_raw": hex::encode(&work.bytes)}),
            json!({"verb": verbs::TELL, "args": work}),
        ] {
            let reply = self.ask("call", params);
            let refusal = &reply["error"]["data"];
            assert_eq!(refusal["word"], "gate.no_such_verb", "{reply}");
            assert_eq!(refusal["why"], why, "{reply}");
            assert_eq!(refusal.get("receipt"), Some(&Value::Null), "{reply}");
        }
    }

    // At boot no previous call (in particular, no install) has left work for the next turn.
    fn assert_tell_refused_at_boot(&self, why: &str) {
        let before = self.commit();
        self.assert_tell_refused(why);
        assert_eq!(self.commit(), before, "the refused tell wrote nothing");
    }

    fn stop(mut self) {
        assert_eq!(self.ask("stop", json!({}))["result"]["stopping"], true);
        assert!(self.child.wait().unwrap().success());
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn assert_no_budget_rows(vault: &Machine) {
    let rows = vault.stored_rows();
    assert!(!rows.is_empty(), "expected the vault's own rows");
    for (key, row) in rows {
        let table = key.table.as_str();
        let kind = row.kind.as_str();
        assert!(
            !table.starts_with("budget.") && !kind.starts_with("budget."),
            "unexpected row: {table} {kind}"
        );
    }
}

fn assert_linked_but_inert(vault: &Machine) {
    let host = Host::run(vault);
    let linked = host.ask("linked", json!({}));
    let packs = linked["result"]["packs"].as_array().expect("pack list");
    let budget = packs
        .iter()
        .find(|p| p["name"] == PACK.as_str())
        .expect("budget linked");
    assert_eq!(
        budget["declaration_raw"],
        hex::encode(&pack_budget_presets::declaration().encode())
    );
    host.assert_tell_refused_at_boot("no verb budget.tell is in the table of verbs");
    assert_eq!(host.budget_in_catalogue(), None);
    host.stop();
    assert_no_budget_rows(vault);
}

#[test]
fn install_is_local_and_tell_is_core_only() {
    let vault = make();
    assert_linked_but_inert(&vault);

    let host = Host::run(&vault);
    host.install_budget();
    host.assert_tell_refused("budget.tell is an entry only the core calls");
    host.stop();
    assert_no_budget_rows(&vault);

    let reopened = Host::run(&vault);
    reopened.assert_tell_refused_at_boot("budget.tell is an entry only the core calls");
    let budget = reopened.budget_in_catalogue().expect("budget installed");
    assert_eq!(
        budget.pin_in_force,
        Some(pack_budget_presets::declaration().pin())
    );
    assert_eq!(budget.here, Some(BodyHereAnswer::Active));
    let levels = reopened.ask(
        "call",
        json!({"verb": "setting.read", "args": keys::LEVELS}),
    );
    assert_eq!(
        levels["result"]["output"]["value"],
        json!(ladder::levels_value(&ladder::default_levels())),
        "{levels}"
    );
    assert_linked_but_inert(&make());
    reopened.stop();
    assert_no_budget_rows(&vault);
}
