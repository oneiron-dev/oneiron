//! Linking plan makes it available for installation, not active in every vault.

use core_pack_api::base::fingerprint::Id;
use host_home as _;
use host_node::door;
use pack_tasks::forms::{CreateArgs, Created, Role};
use pack_work_planning::forms::{Applied, Choices, Cut, CutArgs, PlanRef, TaskSpec, tasks};
use proofs_host::{Machine, output_of};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const PROGRAM: &str = env!("CARGO_BIN_EXE_oneiron");
const HOST_WAIT: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(20);
const EXPECTED_LINKED: &[&str] = &[
    "talk",
    "notes",
    "recall",
    "consolidate",
    "dreamer",
    "model",
    "wire_chat",
    "extract",
    "agentdef",
    "loop",
    "tasks",
    "program",
    "git",
    "codemode",
    "code",
    "workspace",
    "board",
    "lens",
    "views",
    "artifacts",
    "plan",
    "wire_responses",
    "wire_messages",
    "library",
    "budget",
    "gpu",
    "linux-scope",
    "dispatch",
    "fold",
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
    "keepsake",
    "release",
];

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

    fn call<T: DeserializeOwned>(&self, place: &str, verb: &str, args: &impl Serialize) -> T {
        let raw = serde_json::to_string(args).expect("arguments as JSON");
        let mut reply = self.done(&["call", verb, &raw, "--place", place]);
        serde_json::from_value(reply["output"].take()).expect("typed output")
    }

    fn stop(mut self) {
        assert_eq!(self.client(&["stop"], 0)["stopping"], true);
        let start = Instant::now();
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                assert!(status.success(), "host exited with {status}");
                return;
            }
            assert!(start.elapsed() < HOST_WAIT, "waiting for the host to exit");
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

fn garden_plan(goal: Option<Id>) -> CutArgs {
    let specs = ["beans", "peas", "carrots", "onions", "lettuce"]
        .into_iter()
        .map(|crop| TaskSpec {
            key: crop.into(),
            line: format!("Plant {crop}"),
            objective: format!("Start a bed of {crop}"),
            done_means: vec!["Seeds sown and watered".into()],
            read_first: vec![],
            waits_on: vec![],
            type_ref: None,
            assignee: None,
            definition: None,
        })
        .collect();
    CutArgs {
        title: "Spring planting".into(),
        goal,
        role: if goal.is_some() {
            tasks::Role::Milestone
        } else {
            tasks::Role::Task
        },
        specs,
        choices: Choices {
            shape: "solo".into(),
            models: vec![],
            width: 1,
        },
        budget_ask: None,
        written_from: vec![],
        need: None,
    }
}

fn assert_linked_but_inert(vault: &Machine) {
    let host = Host::run(vault);
    let linked = door::ask(&host.door, "linked", &json!({})).expect("linked packs");
    let names: Vec<_> = linked["result"]["packs"]
        .as_array()
        .expect("pack list")
        .iter()
        .map(|pack| pack["name"].as_str().expect("pack name"))
        .collect();
    assert_eq!(names, EXPECTED_LINKED);

    let args = serde_json::to_string(&garden_plan(None)).unwrap();
    let place = door::new_world_place();
    let refused = host.client(&["call", "plan.cut", &args, "--place", &place], 1);
    assert_eq!(refused["data"]["word"], "gate.no_such_verb", "{refused}");
    host.stop();

    let rows = vault.stored_rows();
    assert!(!rows.is_empty(), "expected the vault's own rows");
    for (key, row) in rows {
        let table = key.table.as_str();
        let kind = row.kind.as_str();
        assert!(
            !table.starts_with("plan.") && !kind.starts_with("plan."),
            "unexpected row before install: table {table}, kind {kind}"
        );
    }
}

#[test]
fn plan_is_inert_until_the_owner_installs_it_in_this_vault() {
    let vault_a = make();
    assert_linked_but_inert(&vault_a);

    let a = Host::run(&vault_a);
    a.done(&["install", "tasks"]);
    a.done(&["install", "plan"]);
    let place = door::new_world_place();
    let goal = CreateArgs {
        role: Role::Goal,
        ..CreateArgs::line("Grow a vegetable garden")
    };
    let created: Created = a.call(&place, "tasks.create", &goal);
    let cut: Cut = a.call(&place, "plan.cut", &garden_plan(Some(created.task)));
    assert_eq!(cut.tasks, 5);
    let applied: Applied = a.call(&place, "plan.apply", &PlanRef { plan: cut.plan });
    assert_eq!(applied.plan, cut.plan);
    assert_eq!(applied.made, 5);
    assert_eq!(applied.tasks.len(), 5);

    let vault_b = make();
    assert_linked_but_inert(&vault_b);
    a.stop();
}
