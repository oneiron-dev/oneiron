//! A Claude event sender, not a login. Only the kit printer knows how a seat is wired.
use core_gate::core_body::part_b::people;
use core_pack_api::decls::grant::{Holder, Reach, roles};
use core_pack_api::decls::people::PersonKind;
use host_node::{
    door::{self, OwnKey},
    hook,
};
use proofs_host::{Build, Machine, Vault};
use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::os::unix::{
    fs::{PermissionsExt, symlink},
    net::UnixStream,
};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
const SESSION: &str = "claude-turn-17";
const CHARTER: &str = "Always weigh the baskets first.";
const MODEL: &str = "seat's model $(touch unwanted)";

struct Seat {
    machine: Machine,
    key: PathBuf,
    person: Value,
    place: Value,
    room: Value,
}

impl Seat {
    fn new() -> Self {
        let mut vault = Vault::open(build());
        vault.install(&pack_notes::declaration());
        vault.install(&pack_talk::declaration());
        vault.never_ask_for_reversible_work();
        let place = serde_json::from_str(&door::new_world_place()).unwrap();
        // The printed folder must hold the agent's first key, not a second test-device key.
        let invite = people::InviteArgs {
            kind: PersonKind::Agent,
            label: "Picker".into(),
            lasts: 86_400_000,
            by_link: false,
            asks_account: false,
        };
        let invited: people::Invited = vault.owner(people::INVITE, &invite, place);
        let person = invited.person;
        let accept = people::InvitationArgs {
            invitation: invited.invitation,
        };
        proofs_host::done(
            vault.owner_answer(people::ACCEPT, &accept, place),
            &people::ACCEPT,
        );
        vault.give(
            Holder::person(person),
            Some(roles::MEMBER),
            &[],
            Reach::At(place),
        );
        let key = vault.machine.folder().join("Picker's key");
        let id = vault.host().gate().open_report().unwrap().vault;
        let enrol = OwnKey::make(&key).unwrap().enrol_args(id, person);
        let answer = vault.owner_answer(people::ENROL_KEY, &enrol, place);
        vault.done_or_confirmed(answer, &people::ENROL_KEY);
        vault.close();
        Self {
            machine: vault.machine,
            key,
            person: json!(person),
            place: json!(place),
            room: Value::Null,
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.machine.folder().join(name)
    }

    fn call(&self, verb: &str, args: Value, owner: bool) -> Value {
        let params = json!({"verb":verb, "place":self.place, "args":args});
        let mut reply = if owner {
            door::ask(&self.path("owner"), "call", &params).unwrap()
        } else {
            let key = OwnKey::open(&self.key).unwrap();
            door::call_as(&self.path("seat door"), &key, &params.to_string())
                .unwrap()
                .0
        };
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].take()
    }

    fn attach(&self) -> Value {
        let status = door::ask(&self.path("owner"), "status", &json!({})).unwrap();
        self.call(
            "machine.name_agent",
            json!({"agent":self.person, "machine":status["result"]["machine"], "moved_from":null}),
            true,
        );
        let room = self.call("scope.make_room", Value::Null, true);
        self.call(
            "scope.add_to_room",
            json!({"room":room,"who":self.person,"history":"Full","role":null}),
            true,
        );
        self.call("notes.create", note(CHARTER, &["charter"]), false);
        let program = self.path("picker's oneiron");
        symlink(env!("CARGO_BIN_EXE_oneiron"), &program).unwrap();
        fs::write(
            self.path("lead-picker.made"),
            format!("table={}\n", self.place),
        )
        .unwrap();
        let kit = run(
            Command::new("bash")
                .current_dir(ROOT)
                .env_clear()
                .env("HOME", self.path("home"))
                .env("ONEIRON_MODEL", MODEL)
                .args([
                    "-c",
                    r#"source tools/m2/attach.sh
FA=$1 PA=$2 KA=$3 SEAT_A=$4 COMPANY=$5 ROOM=$6 LEAD=$7 KB=$3 OWNER=owner A_VAULT=test kit picker"#,
                    "printer",
                ])
                .arg(self.machine.folder())
                .arg(program)
                .arg(&self.key)
                .arg(self.path("seat door"))
                .arg(self.place.to_string())
                .arg(room.as_str().unwrap())
                .arg(self.person.as_str().unwrap()),
            "",
        );
        fs::write(self.path("kit.txt"), kit).unwrap();
        room
    }

    fn turns(&self) -> Vec<Value> {
        let page = self.call(
            "talk.read.room",
            json!({"room":self.room,"after":null,"rows":null}),
            false,
        );
        page["turns"].as_array().unwrap().clone()
    }
}

fn build() -> Build {
    Build::default()
        .with_pack(pack_notes::declaration(), pack_notes::body())
        .with_pack(pack_talk::declaration(), pack_talk::body())
}

fn note(text: &str, tags: &[&str]) -> Value {
    json!({"kind":"observation", "title":"Harvest", "text":text, "tags":tags, "about":[],
           "source":"Observed", "written_from":[], "origin":null, "overrides":{}})
}

fn run(cmd: &mut Command, input: &str) -> String {
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{cmd:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap()
}

fn read(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

struct Claude {
    home: PathBuf,
    copy: PathBuf,
    settings: Value,
    server: Value,
}

impl Claude {
    fn install(seat: &Seat, mode: &str) -> Self {
        let home = seat.path("home");
        let copy = seat.path(&format!("{mode} copy"));
        fs::create_dir(&copy).unwrap();
        let mut install = Command::new("python3");
        install
            .current_dir(ROOT)
            .env_clear()
            .env("HOME", &home)
            .args(["-I", "kits/claude/install.py", "--kit"])
            .arg(seat.path("kit.txt"))
            .arg("--seat")
            .arg(&copy)
            .args(["--mode", mode]);
        let configs = || {
            (
                read(&copy.join(".claude/settings.json")),
                read(&copy.join(".mcp.json")),
            )
        };
        run(&mut install, "");
        let first = configs();
        run(&mut install, "");
        assert_eq!(configs(), first);
        assert_eq!(
            fs::read_to_string(home.join(".claude/skills/oneiron/SKILL.md")).unwrap(),
            include_str!("../../../kits/claude/SKILL.md")
        );
        let (settings, mcp) = first;
        Self {
            home,
            copy,
            settings,
            server: mcp["mcpServers"]["oneiron"].clone(),
        }
    }

    fn command(&self, name: &str, extra: &Value) -> Command {
        let mut cmd = Command::new(name);
        cmd.current_dir(&self.copy)
            .env_clear()
            .env("HOME", &self.home)
            .env("CLAUDE_PROJECT_DIR", &self.copy)
            .env("PATH", format!("{}:/usr/bin:/bin", self.home.display()));
        if let Some(vars) = extra.as_object() {
            for (key, val) in vars {
                cmd.env(key, val.as_str().unwrap());
            }
        }
        cmd
    }

    fn send(&self, event: &Value) -> String {
        let name = event["hook_event_name"].as_str().unwrap();
        let groups = self.settings["hooks"][name].as_array().unwrap();
        assert_eq!(groups.len(), 1);
        let commands = groups[0]["hooks"].as_array().unwrap();
        assert_eq!(commands.len(), 1);
        let hook = &commands[0];
        assert_eq!(hook["type"], "command");
        assert_ne!(hook["async"], true);
        let mut cmd = self.command("sh", &self.settings["env"]);
        run(
            cmd.args(["-c", hook["command"].as_str().unwrap()]),
            &event.to_string(),
        )
    }

    fn mcp(&self) -> Command {
        let mut cmd = self.command(
            self.server["command"].as_str().unwrap(),
            &self.server["env"],
        );
        for arg in self.server["args"].as_array().unwrap() {
            cmd.arg(arg.as_str().unwrap());
        }
        cmd
    }

    fn write_note(&self, person: &Value) -> String {
        let init = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}});
        let harvest = note("The harvest filled nine baskets.", &[]);
        let call = json!({"jsonrpc":"2.0","id":2,"method":"tools/call", "params":{
            "name":"notes_create","arguments":{"args":harvest}}});
        let output = run(&mut self.mcp(), &format!("{init}\n{call}\n"));
        assert!(
            !output.contains(host_mcp::DOOR_START) && !output.contains(CHARTER),
            "{output}"
        );
        let response: Value = serde_json::from_str(output.lines().nth(1).unwrap()).unwrap();
        assert_ne!(response["result"]["isError"], true, "{response}");
        let write = &response["result"]["structuredContent"];
        assert_eq!(write["receipt"]["actor"]["id"], *person, "{response}");
        write["output"]["note"].as_str().unwrap().to_owned()
    }
}

fn prompt() -> Value {
    json!({"hook_event_name":"UserPromptSubmit", "session_id":SESSION, "prompt":"Count pears"})
}

fn stop() -> Value {
    json!({"hook_event_name":"Stop", "session_id":SESSION, "last_assistant_message":"Nine baskets"})
}

fn local(seat: &Seat) {
    let claude = Claude::install(seat, "local");
    let context = claude.send(&prompt());
    assert_eq!(context.matches(CHARTER).count(), 1, "{context}");
    assert!(!claude.copy.join("recall.txt").exists());
    let started = seat.turns();
    assert_eq!(started.len(), 1);
    assert_ne!(started[0]["end"], "Complete");
    seat.machine.later(1);
    let note = claude.write_note(&seat.person);
    claude.send(&stop());
    let kept = seat.turns();
    assert_eq!(kept.len(), 1, "{kept:?}");
    let turn = &kept[0];
    assert_eq!(turn["turn"], started[0]["turn"]);
    assert_eq!(turn["row"]["author"], seat.person);
    assert_eq!(turn["end"], "Complete");
    let messages = turn["messages"].as_array().unwrap();
    let text = messages
        .iter()
        .map(|m| m["text"].as_str().unwrap())
        .collect::<String>();
    assert!(text.starts_with(hook::OPENED));
    assert!(text.contains(&format!("{}{}\n", hook::SESSION, SESSION)));
    assert!(
        text.contains("Count pears") && text.contains("Nine baskets"),
        "{text}"
    );
    assert!(
        text.contains(&format!("{}observation {note}", hook::WROTE)),
        "{text}"
    );
    assert!(!claude.copy.join("unwanted").exists());
}

fn far(seat: &Seat) {
    let claude = Claude::install(seat, "far");
    // Record the host, words as parsed on the far side and stdin. Never log in.
    let ssh = claude.home.join("ssh");
    fs::write(
        &ssh,
        r#"#!/usr/bin/python3 -I
import json, shlex, sys
option, batch, host, *cmd = sys.argv[1:]
assert (option, batch) == ("-o", "BatchMode=yes")
print(json.dumps([host, shlex.split(" ".join(cmd)), json.load(sys.stdin)]))
"#,
    )
    .unwrap();
    fs::set_permissions(ssh, fs::Permissions::from_mode(0o700)).unwrap();
    let failed = json!({"hook_event_name":"StopFailure", "session_id":SESSION,
                        "error":"private", "last_assistant_message":"not a reply"});
    let host = run(Command::new("uname").arg("-n"), "").trim().to_owned();
    for (event, action) in [(prompt(), "start"), (stop(), "end"), (failed, "end")] {
        let record: Value = serde_json::from_str(&claude.send(&event)).unwrap();
        assert_eq!(record[0], host);
        let words = record[1].as_array().unwrap();
        assert!(words.ends_with(&[
            json!(seat.path("picker's oneiron")),
            json!("hook"),
            json!(action)
        ]));
        assert!(words.contains(&json!(format!("ONEIRON_AS={}", seat.key.display()))));
        assert!(words.contains(&json!(format!("ONEIRON_MODEL={MODEL}"))));
        assert!(words.contains(&json!(format!("ONEIRON_TABLE={}", seat.place))));
        if event["hook_event_name"] == "StopFailure" {
            assert_eq!(record[2]["session_id"], SESSION);
            assert!(!record[2]["unread"].as_str().unwrap().is_empty());
            assert!(!record[2].to_string().contains("private"));
            assert_eq!(record[2].as_object().unwrap().len(), 2);
        } else {
            assert_eq!(record[2], event);
        }
    }
    let result = run(claude.mcp().env(hook::SESSION_VAR, SESSION), "{}");
    let record: Value = serde_json::from_str(&result).unwrap();
    assert_eq!(record[0], host);
    let words = record[1].as_array().unwrap();
    assert!(words.contains(&json!(format!("ONEIRON_SESSION={SESSION}"))));
    assert!(words.ends_with(&[json!("--as"), json!(seat.key), json!("mcp")]));
}

struct Stop(PathBuf);
impl Drop for Stop {
    fn drop(&mut self) {
        let _ = door::ask(&self.0, "stop", &json!({}));
    }
}

#[test]
fn claude_kit_events() {
    let mut seat = Seat::new();
    fs::create_dir(seat.path("home")).unwrap();
    let socket = seat.path("seat door");
    let owner = seat.path("owner");
    thread::scope(|scope| {
        let host = scope.spawn(|| {
            let mut opening = seat.machine.opening();
            let build = build();
            opening.compiled = build.compiled;
            opening.bodies = build.bodies;
            opening.forms = vec![pack_notes::forms, pack_talk::forms];
            proofs_host::open(opening)
                .serve_with_seats(&owner, Some(&socket))
                .unwrap();
        });
        let since = Instant::now();
        while UnixStream::connect(&socket).is_err() {
            assert!(!host.is_finished() && since.elapsed() < Duration::from_secs(20));
            thread::yield_now();
        }
        let _stop = Stop(owner.clone());
        seat.room = seat.attach();
        local(&seat);
        far(&seat);
    });
}
