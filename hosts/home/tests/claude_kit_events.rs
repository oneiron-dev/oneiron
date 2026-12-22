//! A Claude event sender, not a login. Only the kit printer knows how a seat is wired.
use core_gate::core_body::part_b::people;
use core_pack_api::decls::grant::{Holder, Reach, roles};
use core_pack_api::decls::people::PersonKind;
use host_home as _;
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
const PLAN: &str = "Ladders go up before the baskets.";
/// What each ssh of the kit passes after BatchMode and before the host.
const LIMITS: [&str; 6] = [
    "-o",
    "ConnectTimeout=10",
    "-o",
    "ServerAliveInterval=5",
    "-o",
    "ServerAliveCountMax=3",
];
/// The ssh adapter as the kit wrote it before those limits, word for word.
const OLD_SSH: &str = r#"import os, shlex, sys
host, *words = sys.argv[1:]
session = os.environ.get("ONEIRON_SESSION")
if session:
    words.insert(0, "ONEIRON_SESSION=" + session)
os.execvp("ssh", ["ssh", "-o", "BatchMode=yes", host, shlex.join(["env", *words])])"#;

/// Stands in for ssh on Claude's PATH and ends as RECORD or SSHD does. It never logs in.
const SSH: &str = r#"#!/usr/bin/python3 -I
import json, os, shlex, sys
option, batch, *limits = sys.argv[1:9]
host, *cmd = sys.argv[9:]
assert (option, batch) == ("-o", "BatchMode=yes")
"#;
/// Prints the host, words as parsed on the far side, stdin and ssh's other options.
const RECORD: &str =
    r#"print(json.dumps([host, shlex.split(" ".join(cmd)), json.load(sys.stdin), limits]))"#;
/// Runs the command as the far side does: a shell at home, with none of Claude's environment.
const SSHD: &str = r#"home = os.environ["HOME"]
os.chdir(home)
os.execve("/bin/sh", ["sh", "-c", " ".join(cmd)], {"HOME": home, "PATH": "/usr/bin:/bin"})"#;

struct Seat {
    machine: Machine,
    key: PathBuf,
    person: Value,
    place: Value,
    room: Value,
}

impl Seat {
    fn new(board: bool) -> Self {
        let mut vault = Vault::open(if board { board_build() } else { build() });
        vault.install(&pack_notes::declaration());
        vault.install(&pack_talk::declaration());
        if board {
            vault.install(&pack_context_board::declaration());
        }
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

    fn page(&self) -> Value {
        self.call(
            "talk.read.room",
            json!({"room":self.room,"after":null,"rows":null}),
            false,
        )
    }

    fn turns(&self) -> Vec<Value> {
        self.page()["turns"].as_array().unwrap().clone()
    }

    /// The four variables that docs/ops/attach.md has a person set by hand.
    fn variables(&self) -> Value {
        json!({"ONEIRON_DOOR":self.path("seat door"), "ONEIRON_AS":self.key,
               "ONEIRON_PLACE":self.place.to_string(), "ONEIRON_ROOM":self.room})
    }

    /// The installer, over what the mode's copy already holds.
    fn installer(&self, mode: &str) -> Command {
        let mut install = Command::new("python3");
        install
            .current_dir(ROOT)
            .env_clear()
            .env("HOME", self.path("home"))
            .args(["-I", "kits/claude/install.py", "--kit"])
            .arg(self.path("kit.txt"))
            .arg("--seat")
            .arg(self.path(&format!("{mode} copy")))
            .args(["--mode", mode]);
        install
    }
}

fn build() -> Build {
    Build::default()
        .with_pack(pack_notes::declaration(), pack_notes::body())
        .with_pack(pack_talk::declaration(), pack_talk::body())
}

/// With a board, a start leaves its receipt.
fn board_build() -> Build {
    build().with_pack(
        pack_context_board::declaration(),
        pack_context_board::body(),
    )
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
        let mut install = seat.installer(mode);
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
        // The fourth hook is the start's own line but for the verb, with no time limit of its own.
        let hooks = &settings["hooks"];
        let start = hooks["UserPromptSubmit"][0]["hooks"][0]["command"].as_str();
        let compact = format!("{} compact", start.unwrap().strip_suffix(" start").unwrap());
        assert_eq!(
            hooks["SessionStart"],
            json!([{"matcher":"compact", "hooks":[{"type":"command", "command":compact}]}])
        );
        assert_eq!(hooks.as_object().unwrap().len(), 4);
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
        assert_eq!(groups[0]["matcher"], event["source"]);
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

    fn ssh(&self, ending: &str) {
        let ssh = self.home.join("ssh");
        fs::write(&ssh, format!("{SSH}{ending}\n")).unwrap();
        fs::set_permissions(ssh, fs::Permissions::from_mode(0o700)).unwrap();
    }

    /// The files an install writes: the copy's settings and servers, and the user's skill.
    fn files(&self) -> [PathBuf; 3] {
        [
            self.copy.join(".claude/settings.json"),
            self.copy.join(".mcp.json"),
            self.home.join(".claude/skills/oneiron/SKILL.md"),
        ]
    }

    fn bytes(&self) -> [Vec<u8>; 3] {
        self.files().map(|file| fs::read(file).unwrap())
    }

    /// Leaves the files as an earlier install might have.
    fn leave(&self, settings: &Value, servers: &Value) {
        let mcp = json!({"mcpServers":servers}).to_string();
        let texts = [settings.to_string(), mcp, "An earlier skill.".into()];
        for (file, text) in self.files().iter().zip(texts) {
            fs::write(file, text).unwrap();
        }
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

fn stop_failure() -> Value {
    json!({"hook_event_name":"StopFailure", "session_id":SESSION,
           "error":"private", "last_assistant_message":"not a reply"})
}

fn compact() -> Value {
    json!({"hook_event_name":"SessionStart", "session_id":SESSION, "source":"compact"})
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
    claude.ssh(RECORD);
    let host = run(Command::new("uname").arg("-n"), "").trim().to_owned();
    for (event, action) in [
        (prompt(), "start"),
        (stop(), "end"),
        (stop_failure(), "end"),
        (compact(), "compact"),
    ] {
        let record: Value = serde_json::from_str(&claude.send(&event)).unwrap();
        assert_eq!(record[0], host);
        assert_eq!(record[3], json!(LIMITS), "{action}");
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
    assert_eq!(record[3], json!(LIMITS), "mcp");
    let words = record[1].as_array().unwrap();
    assert!(words.contains(&json!(format!("ONEIRON_SESSION={SESSION}"))));
    assert!(words.contains(&json!(format!("ONEIRON_MODEL={MODEL}"))));
    assert!(words.ends_with(&[json!("--as"), json!(seat.key), json!("mcp")]));
    assert!(!claude.copy.join("unwanted").exists());
}

/// One session as Claude Code drives it, compacted before its third prompt. All five
/// entries run for real, through each shell that stands on their way.
fn compacted(seat: &Seat, mode: &str) {
    seat.call(
        "notes.kind.register",
        json!({"kind":"plan", "name":"Plan", "level":"vault", "extraction":"allowed",
               "retention":"durable", "archive_after_days":null}),
        true,
    );
    let mut plan = note(PLAN, &[]);
    plan["kind"] = json!("plan");
    seat.call("notes.create", plan, false);
    let claude = Claude::install(seat, mode);
    claude.ssh(SSHD);
    let turn = |frame: &str, end: Value| {
        seat.machine.later(1);
        let recall = claude.send(&prompt());
        let turns = seat.turns();
        let opened = turns.last().unwrap();
        let id = opened["turn"].as_str().unwrap();
        let receipt = read(&seat.key.join(format!("start-receipts/{id}.json")));
        assert_eq!(receipt["session"], SESSION);
        assert_eq!(receipt["frame"], frame, "{mode}: {receipt}");
        assert_eq!(recall.contains(PLAN), frame == "keyframe", "{recall}");
        // The model's name came as it was written.
        assert!(opened["messages"].to_string().contains(MODEL), "{opened}");
        seat.machine.later(1);
        claude.write_note(&seat.person);
        claude.send(&end);
    };
    turn("keyframe", stop());
    turn("delta", stop());
    let before = seat.page();
    assert_eq!(claude.send(&compact()), "");
    assert_eq!(seat.page(), before);
    turn("keyframe", stop_failure());
    for folder in [&claude.copy, &claude.home] {
        assert!(!folder.join("unwanted").exists());
    }
}

/// The same JSON with other text wherever `from` stands in it.
fn swap(value: &Value, from: &str, to: &str) -> Value {
    let inner = |text: &str| json!(text).to_string().trim_matches('"').to_owned();
    let before = value.to_string();
    let after = before.replace(&inner(from), &inner(to));
    assert_ne!(after, before, "no {from}");
    serde_json::from_str(&after).unwrap()
}

fn group(matcher: &str, line: &str) -> Value {
    json!({"matcher":matcher, "hooks":[{"type":"command", "command":line}]})
}

/// The docs' compact hook with the seat's variables on its own line.
fn inline(seat: &Seat) -> String {
    let variables = seat.variables();
    let words = variables.as_object().unwrap().iter().map(|(name, value)| {
        let value = value.as_str().unwrap().replace('\'', r"'\''");
        format!("{name}='{value}' ")
    });
    format!("env {}oneiron hook compact", words.collect::<String>())
}

/// Over any earlier install of this seat, the kit's four hooks and its server stand once
/// each, and what other programs keep in the same files stays.
fn upgrades(seat: &Seat, claude: &Claude, mode: &str, other_mode: &Claude) {
    let kit = &claude.settings["hooks"];
    // As the kit left a copy before its compact hook and ssh's limits.
    let mut earlier = kit.clone();
    earlier.as_object_mut().unwrap().remove("SessionStart");
    let mut server = claude.server.clone();
    if mode == "far" {
        let ssh = server["args"][2].as_str().unwrap().to_owned();
        earlier = swap(&earlier, &ssh, OLD_SSH);
        server = swap(&server, &ssh, OLD_SSH);
    }
    let scales = json!({"command":"weigh", "args":["--stdio"]});
    let others = json!({
        "PreToolUse": [group("Bash", "weigh --tool")],
        "SessionStart": [group("startup", "weigh --zero"), group("compact", "weigh --again")],
        "Stop": [group("", "weigh --hook end")],
        "StopFailure": [group("", "weigh --nothing")],
        "UserPromptSubmit": [group("", "weigh --hook start")],
    });
    let none = json!({});
    for (hooks, server, by_hand, env) in [
        (&earlier, &server, None, &none),
        (
            &earlier,
            &server,
            Some("oneiron hook compact".to_owned()),
            &seat.variables(),
        ),
        (&earlier, &server, Some(inline(seat)), &none),
        (
            &other_mode.settings["hooks"],
            &other_mode.server,
            None,
            &none,
        ),
    ] {
        let mut was = others.clone();
        for (event, groups) in hooks.as_object().unwrap() {
            let all = was[event].as_array_mut().unwrap();
            all.insert(0, groups[0].clone());
        }
        if let Some(line) = by_hand {
            // Once in a group of its own, and once in a group with another program's hook.
            let starts = was["SessionStart"].as_array_mut().unwrap();
            let shared = starts[1]["hooks"].as_array_mut().unwrap();
            shared.push(group("", &line)["hooks"][0].clone());
            starts.push(group("compact", &line));
        }
        claude.leave(
            &json!({"env":env, "hooks":was, "cleanupPeriodDays":20}),
            &json!({"scales":scales, "oneiron":server}),
        );
        run(&mut seat.installer(mode), "");
        let installed = claude.bytes();
        let [settings, mcp, _] = claude.files();
        let servers = json!({"scales":scales, "oneiron":claude.server});
        assert_eq!(read(&mcp), json!({"mcpServers":servers}), "{mode}");
        let mut settings = read(&settings);
        for (event, groups) in kit.as_object().unwrap() {
            let all = settings["hooks"][event].as_array_mut().unwrap();
            let count = all.len();
            all.retain(|one| *one != groups[0]);
            assert_eq!(all.len(), count - 1, "{mode} {event}: {all:?}");
        }
        let rest = json!({"env":env, "hooks":others, "cleanupPeriodDays":20});
        assert_eq!(settings, rest, "{mode}");
        run(&mut seat.installer(mode), "");
        assert_eq!(claude.bytes(), installed);
    }
}

/// One entry that is another seat's, or that does not say whose it is, stops the installer
/// before it changes a file.
fn refusals(seat: &Seat, claude: &Claude, mode: &str) {
    let (kit, server) = (&claude.settings["hooks"], &claude.server);
    let refused = |hooks: &Value, server: &Value, env: &Value| {
        let settings = json!({"env":env, "hooks":hooks});
        claude.leave(&settings, &json!({"oneiron":server}));
        let before = claude.bytes();
        let mut install = seat.installer(mode);
        // What the installer's own shell exports proves nothing of the copy.
        for (name, value) in seat.variables().as_object().unwrap() {
            install.env(name, value.as_str().unwrap());
        }
        let output = install.output().unwrap();
        let said = String::from_utf8(output.stderr).unwrap();
        assert!(
            !output.status.success() && said.contains("conflicting Oneiron"),
            "{mode}: {said}{settings} {server}"
        );
        assert_eq!(claude.bytes(), before);
    };
    let with = |event: &str, groups: Value| {
        let mut hooks = kit.clone();
        hooks[event] = groups;
        hooks
    };
    let by_hand = |line: &str| with("SessionStart", json!([group("compact", line)]));
    let (none, bare) = (json!({}), by_hand("oneiron hook compact"));
    let world = seat.place["world"].as_str().unwrap();
    let room = seat.room.as_str().unwrap();
    let [other_world, other_room] = [world, room].map(|id| id.chars().rev().collect::<String>());
    for (from, to) in [
        ("Picker", "Packer"),
        ("seat door", "seat gate"),
        (world, &other_world),
        (room, &other_room),
    ] {
        refused(kit, &swap(server, from, to), &none);
        for (event, groups) in kit.as_object().unwrap() {
            refused(&with(event, swap(groups, from, to)), server, &none);
        }
        refused(&bare, server, &swap(&seat.variables(), from, to));
        let line = swap(&json!(inline(seat)), from, to);
        refused(&by_hand(line.as_str().unwrap()), server, &none);
    }
    refused(&bare, server, &none);
    for name in seat.variables().as_object().unwrap().keys() {
        let mut env = seat.variables();
        env.as_object_mut().unwrap().remove(name);
        refused(&bare, server, &env);
    }
    for line in [
        "sh -c 'oneiron hook compact'",
        "oneiron hook compact; weigh",
    ] {
        refused(&by_hand(line), server, &seat.variables());
    }
    if mode == "far" {
        // The same paths on another host are another seat's.
        let host = server["args"][3].as_str().unwrap();
        let mut elsewhere = server.clone();
        elsewhere["args"][3] = json!("elsewhere");
        refused(kit, &elsewhere, &none);
        let hooks = swap(kit, &format!("' {host} "), "' elsewhere ");
        refused(&hooks, server, &none);
    }
}

struct Stop(PathBuf);
impl Drop for Stop {
    fn drop(&mut self) {
        let _ = door::ask(&self.0, "stop", &json!({}));
    }
}

#[test]
fn claude_kit_events() {
    let mut seat = Seat::new(false);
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

/// Serves a vault of its own, with a board, to one test.
fn boarded(test: impl FnOnce(&Seat)) {
    let mut seat = Seat::new(true);
    fs::create_dir(seat.path("home")).unwrap();
    let socket = seat.path("seat door");
    let owner = seat.path("owner");
    thread::scope(|scope| {
        let host = scope.spawn(|| {
            let mut opening = seat.machine.opening();
            let build = board_build();
            opening.compiled = build.compiled;
            opening.bodies = build.bodies;
            opening.forms = vec![
                pack_notes::forms,
                pack_talk::forms,
                pack_context_board::forms,
            ];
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
        test(&seat);
    });
}

#[test]
fn a_compaction_brings_the_plan_back() {
    for mode in ["local", "far"] {
        boarded(|seat| compacted(seat, mode));
    }
}

#[test]
fn a_later_kit_replaces_its_own_seat_and_no_other() {
    boarded(|seat| {
        let [local, far] = ["local", "far"].map(|mode| Claude::install(seat, mode));
        upgrades(seat, &local, "local", &far);
        upgrades(seat, &far, "far", &local);
        refusals(seat, &local, "local");
        refusals(seat, &far, "far");
    });
}

fn refuses_without_writing(seat: &Seat, claude: &Claude) {
    let before = claude.bytes();
    let output = seat.installer("local").output().unwrap();
    let said = String::from_utf8(output.stderr).unwrap();
    assert!(
        !output.status.success() && said.contains("conflicting Oneiron"),
        "{said}"
    );
    assert_eq!(claude.bytes(), before);
}

#[test]
fn a_variable_hook_action_cannot_hide_another_seat() {
    boarded(|seat| {
        let claude = Claude::install(seat, "local");
        let mut env = swap(&seat.variables(), "Picker", "Packer");
        env["ACTION"] = json!("compact");
        for line in [
            r#"oneiron hook "$ACTION""#,
            "exec env oneiron hook unknown",
            r#"ssh -o BatchMode=yes elsewhere 'oneiron hook "$ACTION"'"#,
        ] {
            let hooks = json!({"SessionStart":[group("compact", line)]});
            claude.leave(
                &json!({"env":env, "hooks":hooks}),
                &json!({"oneiron":claude.server}),
            );
            refuses_without_writing(seat, &claude);
        }
    });
}

#[test]
fn oneiron_in_data_does_not_make_a_hook_ours() {
    boarded(|seat| {
        let claude = Claude::install(seat, "local");
        let other = json!({"command":"echo", "args":["oneiron", "mcp"]});
        let kit = &claude.settings["hooks"]["SessionStart"][0];
        for line in [
            "env LABEL=oneiron echo hook compact",
            "echo oneiron hook compact",
        ] {
            let unrelated = group("compact", line);
            let hooks = json!({"SessionStart":[unrelated]});
            claude.leave(
                &json!({"env":seat.variables(), "hooks":hooks}),
                &json!({"other":other}),
            );
            run(&mut seat.installer("local"), "");
            let [settings, mcp, _] = claude.files();
            assert_eq!(
                read(&settings)["hooks"]["SessionStart"],
                json!([unrelated, kit])
            );
            assert_eq!(read(&mcp)["mcpServers"]["other"], other);
        }
    });
}

#[test]
fn a_backup_mcp_server_must_also_match_the_seat() {
    boarded(|seat| {
        let local = Claude::install(seat, "local");
        let far = Claude::install(seat, "far");
        for server in [&local.server, &far.server] {
            let backup = swap(server, "Picker", "Packer");
            local.leave(
                &local.settings,
                &json!({"oneiron":local.server, "backup":backup}),
            );
            refuses_without_writing(seat, &local);
        }
    });
}

#[test]
fn a_three_hook_kit_with_full_mcp_upgrades() {
    boarded(|seat| {
        let claude = Claude::install(seat, "local");
        let mut earlier = claude.settings.clone();
        earlier["hooks"]
            .as_object_mut()
            .unwrap()
            .remove("SessionStart");
        let mut server = claude.server.clone();
        server["args"] = json!(["--as", seat.key, "mcp", "--full"]);
        claude.leave(&earlier, &json!({"oneiron":server}));
        run(&mut seat.installer("local"), "");
        let [settings, mcp, _] = claude.files();
        assert_eq!(read(&settings), claude.settings);
        assert_eq!(read(&mcp)["mcpServers"], json!({"oneiron":claude.server}));
    });
}

#[test]
fn an_equals_sign_in_the_program_path_survives_reinstall() {
    boarded(|seat| {
        let kit = seat.path("kit.txt");
        let text = fs::read_to_string(&kit).unwrap();
        fs::create_dir(seat.path("build=2")).unwrap();
        let program = seat.path("build=2/picker's oneiron");
        symlink(env!("CARGO_BIN_EXE_oneiron"), &program).unwrap();
        fs::write(kit, text.replace("/picker", "/build=2/picker")).unwrap();
        // Claude::install installs twice and compares both configurations.
        let claude = Claude::install(seat, "local");
        assert_eq!(claude.server["command"], json!(program));
    });
}
