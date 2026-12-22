//! Home links the packs of `packs/` that were not linked before, each inert: a vault that installed none of them holds
//! no row of theirs and answers as usual, and `oneiron install <pack>` puts a pack in force in that vault alone.
//! The packs are read from the running program's own linked list, as `oneiron install` reads them.

use core_pack_api::Declaration;
use core_pack_api::base::hex;
use host_home as _;
use host_node::door;
use host_node::forms::Forms;
use pack_gpu_jobs::forms::names;
use proofs_host::{Machine, output_of};
use serde_json::{Value, json};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const PROGRAM: &str = env!("CARGO_BIN_EXE_oneiron");
const HOST_WAIT: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(20);

/// The packs no vault could install before this row, by name.
const NEWLY_LINKED: &[&str] = &[
    "ads",
    "affect",
    "agent-buyers",
    "health",
    "agentvoice",
    "app",
    "booking",
    "browser",
    "buildcache",
    "calendar",
    "volume",
    "identity",
    "channels",
    "clipboard",
    "coach",
    "verification",
    "commitments",
    "care",
    "compliance",
    "correction",
    "critic",
    "crm",
    "delivery",
    "discovery",
    "documents",
    "seal",
    "esign",
    "egress",
    "resolve",
    "experiment",
    "google",
    "slate",
    "hubs",
    "lane",
    "lensadopt",
    "linear",
    "linkedin",
    "local",
    "mail",
    "feedback",
    "meetings",
    "queue",
    "train",
    "nativemail",
    "offer",
    "attribution",
    "owner-ops",
    "persona",
    "asr",
    "phone",
    "rented.gce",
    "rented.runpod",
    "rented.nebius",
    "sandbox",
    "savedquery",
    "search-visibility",
    "seatattach",
    "seatendpoint",
    "heal",
    "skills",
    "import",
    "summary",
    "speaker",
    "standq",
    "tasktype",
    "tools",
    "share",
    "trust",
    "judge",
    "fed",
    "voice",
    "web",
    "wire_gemini",
    "wire_system_one",
    "wire_embed",
    "wire_rerank",
    "wire_speech_hosted",
    "wire_speech_soniox",
    "wire_speech_voxcpm2",
    "wire_speech_irodori",
    "wire_image_openai",
    "wire_image_gemini",
    "wire_image_openrouter",
    "wire_image_comfyui",
];

/// One of each way a pack is linked: with its body, with its body and its forms, by its declaration alone, as a further
/// pack of its crate, as a wire.
const INSTALLED: &[&str] = &["web", "documents", "care", "rented.runpod", "wire_gemini"];

/// A verb of `web` that needs no argument, no Setting and no network.
const DESCRIBE: &str = "web.source.shipped.describe";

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
            .spawn()
            .expect("start oneiron");
        let mut host = Self {
            child,
            door: door::door_in(&vault.keys()),
        };
        let start = Instant::now();
        while UnixStream::connect(&host.door).is_err() {
            assert_eq!(host.child.try_wait().unwrap(), None, "host exited early");
            assert!(start.elapsed() < HOST_WAIT, "waiting for the door");
            std::thread::sleep(POLL);
        }
        host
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

    fn done(&self, args: &[&str]) -> Value {
        let reply = self.client(args, 0);
        assert_eq!(reply["answer"], "done", "{args:?}: {reply}");
        reply
    }

    /// The word each of `verbs` is refused with, in their order. The arguments go as raw bytes, so that no reading of a
    /// form at the door answers in the Gate's place.
    fn refusals(&self, verbs: &[&str]) -> Vec<Value> {
        let call = |verb: &&str| json!({"verb": verb, "args_raw": ""}).to_string();
        let calls: Vec<String> = verbs.iter().map(call).collect();
        let answers = door::ask_calls(&self.door, &calls).expect("the door answers");
        let word = |answer: &Value| answer["error"]["data"]["word"].clone();
        answers.iter().map(word).collect()
    }

    /// The newly linked packs as this program holds them, each found exactly once in its linked list.
    fn newly_linked(&self) -> Vec<Declaration> {
        let linked = door::ask(&self.door, "linked", &json!({})).expect("linked packs");
        let packs = linked["result"]["packs"].as_array().expect("pack list");
        let declared = |name: &&str| {
            let named: Vec<&Value> = packs.iter().filter(|p| p["name"] == **name).collect();
            assert_eq!(named.len(), 1, "times {name} is linked");
            let raw = named[0]["declaration_raw"].as_str().expect("hex text");
            let bytes = hex::decode_vec_any_case(raw).expect("hex text");
            Declaration::decode(&bytes).expect("a declaration")
        };
        NEWLY_LINKED.iter().map(declared).collect()
    }

    /// The names of the packs this vault's catalogue shows.
    fn catalogue(&self) -> Vec<String> {
        let shown = self.done(&["call", "pack.list_catalogue", "null"]);
        let packs = shown["output"]["packs"].as_array().expect("pack list");
        let name = |pack: &Value| pack["name"].as_str().expect("pack name").to_string();
        packs.iter().map(name).collect()
    }

    fn stop(mut self) {
        assert_eq!(self.client(&["stop"], 0)["stopping"], true);
        let start = Instant::now();
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                assert!(status.success(), "host exited with {status}");
                return;
            }
            assert!(start.elapsed() < HOST_WAIT, "waiting for host exit");
            std::thread::sleep(POLL);
        }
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

/// None of `packs` is in the vault's catalogue, and every verb each declares is refused as a verb nobody has.
fn assert_not_in_force(host: &Host, packs: &[Declaration]) {
    let catalogue = host.catalogue();
    for pack in packs {
        assert!(
            !catalogue.iter().any(|name| name == pack.name.as_str()),
            "{} is in the catalogue of a vault that did not install it",
            pack.name
        );
    }
    let verbs = packs.iter().flat_map(|pack| &pack.verbs);
    let verbs: Vec<&str> = verbs.map(|verb| verb.name.as_str()).collect();
    for (verb, word) in verbs.iter().zip(host.refusals(&verbs)) {
        assert_eq!(word, "gate.no_such_verb", "{verb}");
    }
}

/// No row of the closed vault is of a table or a kind of `packs`: every one a pack declares sits under its own name.
/// (`setting.default`, the core's list of the build's Setting keys, names every linked pack's keys, installed or not.)
fn assert_no_rows(vault: &Machine, packs: &[Declaration]) {
    let rows = vault.stored_rows();
    assert!(!rows.is_empty(), "expected the vault's own rows");
    for (key, row) in rows {
        for name in [&key.table, &row.kind] {
            let of = packs.iter().find(|pack| {
                let rest = name.as_str().strip_prefix(pack.name.as_str());
                rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
            });
            assert!(of.is_none(), "a row of {name} before its pack is installed");
        }
    }
}

#[test]
fn a_vault_that_installed_none_of_them_holds_no_row_of_theirs_and_answers_as_usual() {
    let vault = make();
    let host = Host::run(&vault);
    let packs = host.newly_linked();
    assert_not_in_force(&host, &packs);

    // The vault is used beside them: a pack linked before is installed, writes and reads.
    host.done(&["install", "notes"]);
    let place = door::new_world_place();
    let note = json!({
        "kind": "observation",
        "title": "Beans",
        "text": "The beans by the south wall came up first.",
        "tags": [],
        "about": [],
        "overrides": {"extraction": null, "level": null, "retention": null, "archive_after_days": null},
        "source": "UserStated",
        "written_from": [],
        "origin": null,
    })
    .to_string();
    let created = host.done(&["call", "notes.create", &note, "--place", &place]);
    let id = created["output"]["note"].as_str().expect("the note's id");
    let every = json!({"kind": null, "tag": null, "about": null, "count": null}).to_string();
    let listed = host.done(&["call", "notes.list", &every, "--place", &place]);
    assert!(listed["output"].to_string().contains(id), "{listed}");

    // `rented.runpod` and `rented.nebius` spell these forms of `gpu`'s port in types of their own: `gpu`'s are kept.
    let gpu = Forms::walked(&[pack_gpu_jobs::forms]);
    for form in [names::RENT_QUOTE_ASK, names::RENT_TERMS, names::RENT_UP] {
        let said = host.client(&["form-schema", form.as_str()], 0);
        assert_eq!(said["schema"], gpu.schema(&form).expect("a form"), "{form}");
    }

    assert_not_in_force(&host, &packs);
    host.stop();
    assert_no_rows(&vault, &packs);
}

#[test]
fn a_pack_answers_only_in_the_vault_that_installed_it() {
    let vault = make();
    let host = Host::run(&vault);
    assert_eq!(host.refusals(&[DESCRIBE]), ["gate.no_such_verb"]);
    for pack in INSTALLED {
        host.done(&["install", pack]);
    }
    host.stop();

    // The vault opens again with them in force, and `web` answers from its own body.
    let host = Host::run(&vault);
    let catalogue = host.catalogue();
    for pack in INSTALLED {
        assert!(catalogue.iter().any(|name| name == pack), "{pack}");
    }
    host.done(&["call", DESCRIBE, "--args-raw", ""]);
    let search = json!({"query": "garden beans", "results": null}).to_string();
    let refused = host.client(&["call", "web.search", &search], 1);
    assert_eq!(refused["data"]["word"], "web.not_connected", "{refused}");

    // The others stay as they were, in this vault and in one that installed nothing.
    let mut others = host.newly_linked();
    others.retain(|pack| !INSTALLED.contains(&pack.name.as_str()));
    assert_eq!(others.len(), NEWLY_LINKED.len() - INSTALLED.len());
    assert_not_in_force(&host, &others);
    let untouched = make();
    let beside = Host::run(&untouched);
    assert_eq!(beside.refusals(&[DESCRIBE]), ["gate.no_such_verb"]);
    beside.stop();
    host.stop();
    assert_no_rows(&vault, &others);
}
