//! Claude's kit as its installer writes it from the shipped printer: each event Claude sends runs the hook
//! of this seat, here or over ssh, with every name quoted, and a turn keeps what was asked, written and said.
use proofs_host::kit::{Kit, TREE, list, words};
use proofs_host::program::{Seat, fed, program, said, script, text};
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;

const CHARTER: &str = "Always weigh the baskets first.";
const MODEL: &str = "seat's model $(touch unwanted)";
/// Stands in for ssh: prints the host, the words as the far side parses them, and its input.
const SSH: &str = r#"#!/usr/bin/python3 -I
import json, shlex, sys
at = next(i for i, word in enumerate(sys.argv[1:], 1) if sys.argv[i - 1] != '-o' and word != '-o')
assert sys.argv[1:3] == ['-o', 'BatchMode=yes'] and 'ConnectTimeout=10' in sys.argv[:at]
print(json.dumps([sys.argv[at], shlex.split(' '.join(sys.argv[at + 1:])), json.load(sys.stdin)]))
"#;
const PRINTER: &str = "source tools/m2/attach.sh
FA=$1 PA=$2 KA=$3 SEAT_A=$4 COMPANY=$5 ROOM=$6 LEAD=$7 KB=$3 OWNER=owner A_VAULT=test kit picker";

fn installer(kit: &Kit, copy: &Path, mode: &str) -> Command {
    let mut install = Command::new("python3");
    install.current_dir(TREE).env_clear();
    install.env("HOME", kit.file("home"));
    install.args(["-I", "kits/claude/install.py", "--mode", mode]);
    install.arg("--kit").arg(kit.file("kit.txt"));
    install.arg("--seat").arg(copy);
    install
}

struct Claude<'a> {
    kit: &'a Kit,
    copy: PathBuf,
    settings: Value,
    server: Value,
}

impl Claude<'_> {
    /// Installed twice, the second time over what stands: the same files.
    fn install<'a>(kit: &'a Kit, mode: &str) -> Claude<'a> {
        let copy = kit.file(&format!("{mode} copy"));
        fs::create_dir(&copy).unwrap();
        let read = |name: &str| -> Value {
            serde_json::from_slice(&fs::read(copy.join(name)).unwrap()).unwrap()
        };
        let mut before = Value::Null;
        for _ in 0..2 {
            said(installer(kit, &copy, mode).output().unwrap());
            let files = json!([read(".claude/settings.json"), read(".mcp.json")]);
            assert!(before.is_null() || files == before);
            before = files;
        }
        let server = before[1]["mcpServers"]["oneiron"].take();
        let settings = before[0].take();
        Claude {
            kit,
            copy,
            settings,
            server,
        }
    }

    fn run(&self, name: &str, args: &[&str], env: &Value, input: &str) -> String {
        let mut command = Command::new(name);
        let home = self.kit.file("home");
        command.current_dir(&self.copy).env_clear().args(args);
        command
            .env("HOME", &home)
            .env("CLAUDE_PROJECT_DIR", &self.copy);
        command.env("PATH", format!("{}:/usr/bin:/bin", home.display()));
        for (key, value) in env.as_object().into_iter().flatten() {
            command.env(key, text(value));
        }
        let out = said(fed(&mut command, input.as_bytes()));
        assert!(!self.copy.join("unwanted").exists() && !Path::new(TREE).join("unwanted").exists());
        out
    }

    /// The one command the settings have for this event.
    fn send(&self, event: &Value) -> String {
        let groups = list(&self.settings["hooks"][text(&event["hook_event_name"])]);
        assert_eq!((groups.len(), &groups[0]["matcher"]), (1, &event["source"]));
        let command = ["-c", text(&groups[0]["hooks"][0]["command"])];
        self.run("sh", &command, &self.settings["env"], &event.to_string())
    }

    /// The kit's own server, asked for full ids, by which a kept turn names what was written.
    fn mcp(&self, input: &str) -> String {
        let args: Vec<_> = list(&self.server["args"]).iter().map(text).collect();
        let mut env = self.server["env"].clone();
        env["ONEIRON_SESSION"] = json!("one");
        env["ONEIRON_REPLY_VIEW"] = json!("whole");
        self.run(text(&self.server["command"]), &args, &env, input)
    }
}

/// A vault with a seat in a room, and the kit the shipped printer writes for it: the seat, the room, and the name the seat
/// calls the program by.
fn printed() -> (Kit, Seat, Value, PathBuf) {
    let kit = Kit::new("claude", &["notes", "talk"]);
    let seat = kit.member_seat("Picker's key");
    let room = kit.room(&[&seat]);
    kit.written(
        &seat,
        &kit.place,
        "observation",
        "Harvest",
        CHARTER,
        &["charter"],
    );
    let own = kit.file("picker's oneiron");
    symlink(program(), &own).unwrap();
    let made = format!("table={}\n", kit.place);
    fs::write(kit.file("lead-picker.made"), made).unwrap();
    let mut printer = Command::new("bash");
    printer.current_dir(TREE).env_clear();
    printer
        .env("HOME", kit.file("home"))
        .env("ONEIRON_MODEL", MODEL);
    printer
        .args(["-c", PRINTER, "printer"])
        .arg(kit.machine.folder());
    printer.args([&own, &seat.folder, &kit.seats]);
    printer.args([&kit.place.to_string(), text(&room), text(&seat.id)]);
    fs::write(kit.file("kit.txt"), said(printer.output().unwrap())).unwrap();
    (kit, seat, room, own)
}

#[test]
fn claude_kit_events() {
    let (kit, seat, room, own) = printed();
    let prompt =
        json!({"hook_event_name":"UserPromptSubmit", "session_id":"one", "prompt":"Count pears"});
    let stop = json!({"hook_event_name":"Stop", "session_id":"one", "last_assistant_message":"Nine baskets"});

    // Here: the start brings the charter once, a tool writes as the seat, and the end completes the turn.
    let claude = Claude::install(&kit, "local");
    assert_eq!(claude.send(&prompt).matches(CHARTER).count(), 1);
    let note = json!({"kind":"observation", "title":"Harvest", "text":"The harvest filled nine baskets.", "tags":[], "about":[],
        "source":"Observed", "written_from":[], "origin":null, "overrides":{}});
    let calls = [
        json!({"jsonrpc":"2.0", "id":1, "method":"initialize", "params":{}}),
        json!({"jsonrpc":"2.0", "id":2, "method":"tools/call", "params":{"name":"notes_create", "arguments":{"args":note}}}),
    ];
    let answers = claude.mcp(&calls.map(|call| format!("{call}\n")).concat());
    let written: Value = serde_json::from_str(answers.lines().nth(1).unwrap()).unwrap();
    let written = &written["result"]["structuredContent"];
    assert_eq!(written["receipt"]["actor"]["id"], seat.id, "{answers}");
    claude.send(&stop);
    let turns = kit.said_in(&room);
    assert_eq!((turns.len(), &turns[0]["end"]), (1, &json!("Complete")));
    let kept = words(&turns[0]);
    for part in [
        "Count pears",
        "Nine baskets",
        text(&written["output"]["note"]),
    ] {
        assert!(kept.contains(part), "{kept}");
    }

    // Far: the same over ssh, each word as it was written; a failed turn carries no word of its error.
    script(&kit.file("home"), "ssh", SSH);
    let claude = Claude::install(&kit, "far");
    let host = said(Command::new("uname").arg("-n").output().unwrap());
    let failed = json!({"hook_event_name":"StopFailure", "session_id":"one", "error":"private", "last_assistant_message":"private"});
    let compact = json!({"hook_event_name":"SessionStart", "session_id":"one", "source":"compact"});
    let sees = |record: &str, ending: &[&str]| -> Value {
        let record: Value = serde_json::from_str(record).unwrap();
        assert_eq!(record[0], host.trim());
        let words: Vec<_> = list(&record[1]).iter().map(text).collect();
        assert!(words.ends_with(ending), "{words:?}");
        assert!(words.contains(&&*format!("ONEIRON_MODEL={MODEL}")));
        record[2].clone()
    };
    for (event, action) in [
        (&prompt, "start"),
        (&stop, "end"),
        (&failed, "end"),
        (&compact, "compact"),
    ] {
        let ending = [own.to_str().unwrap(), "hook", action];
        let handed = sees(&claude.send(event), &ending);
        if event == &failed {
            assert!(handed["unread"].is_string() && !handed.to_string().contains("private"));
        } else {
            assert_eq!(&handed, event);
        }
    }
    sees(
        &claude.mcp("{}"),
        &["--as", seat.folder.to_str().unwrap(), "mcp"],
    );
}

/// Over settings that name this seat or another: a line or a server that may reach the program for another seat stops the
/// installer, which then writes nothing; one that is no line of the program's stays as it stands beside the kit's own.
#[test]
fn a_line_that_may_run_for_another_seat_stops_the_installer() {
    let (kit, seat, room, _) = printed();
    let claude = Claude::install(&kit, "local");
    let settings = claude.copy.join(".claude/settings.json");
    let mcp = claude.copy.join(".mcp.json");
    let own = json!({"ONEIRON_DOOR": kit.seats, "ONEIRON_AS": seat.folder, "ONEIRON_PLACE": kit.place.to_string(), "ONEIRON_ROOM": room});
    let mut other = own.clone();
    other["ONEIRON_AS"] = json!("/other/key");
    let leave = |settings_are: &Value, servers: &Value| {
        fs::write(&settings, settings_are.to_string()).unwrap();
        fs::write(&mcp, json!({ "mcpServers": servers }).to_string()).unwrap();
    };
    let hook =
        |line: &str| json!({"matcher": "compact", "hooks": [{"type": "command", "command": line}]});
    let hooked = |line: &str, env: &Value| {
        let servers = json!({ "oneiron": claude.server });
        leave(
            &json!({"env": env, "hooks": {"SessionStart": [hook(line)]}}),
            &servers,
        );
    };
    let bytes = || [&settings, &mcp].map(|file| fs::read(file).unwrap());
    let install = || installer(&kit, &claude.copy, "local").output().unwrap();
    let refused = |what: &str| {
        let (before, out) = (bytes(), install());
        let told = String::from_utf8(out.stderr).unwrap();
        assert!(
            !out.status.success() && told.contains("conflicting Oneiron"),
            "{what}: {told}"
        );
        assert_eq!(bytes(), before, "{what}");
    };
    let now = || -> Value { serde_json::from_slice(&fs::read(&settings).unwrap()).unwrap() };

    // After another command, or through another program, whichever seat the settings name.
    for line in [
        r#"cd "$CLAUDE_PROJECT_DIR" && oneiron hook compact"#,
        "/usr/bin/env ONEIRON_AS=/other/key oneiron hook end",
        "timeout 10 oneiron hook end",
        "weigh | oneiron hook end",
        "cd /baskets\noneiron hook end",
        "env -S'oneiron --as /other/key hook end'",
        r#"bash -lc 'cd "$CLAUDE_PROJECT_DIR" && oneiron hook compact'"#,
        r#"echo "$(oneiron hook end)""#,
        "echo oneiron hook end | sh",
        "echo weigh &>/dev/null oneiron hook end",
    ] {
        for env in [&other, &own] {
            hooked(line, env);
            refused(line);
        }
    }
    // A quote, a comment or a heredoc hides nothing after it.
    for line in [
        "oneiron hook compact # don't block",
        r#"oneiron hook compact "nine baskets"#,
        "weigh <<EOF\necho don't\nEOF\noneiron hook end\necho it's",
        "weigh baskets#9 && oneiron hook end",
        "weigh --zero # don't block \\\noneiron hook end",
    ] {
        hooked(line, &other);
        refused(line);
    }
    let program = &claude.server["command"];
    let served = |command: &str, args: Value| {
        let backup = json!({"command": command, "args": args, "env": claude.server["env"]});
        let servers = json!({"oneiron": claude.server, "backup": backup});
        leave(&claude.settings, &servers);
        servers
    };
    for (command, args) in [
        (
            "/usr/bin/env",
            json!([program, "--as", "/other/key", "mcp"]),
        ),
        ("env", json!(["-S", "oneiron --as /other/key mcp"])),
        (
            "timeout",
            json!(["60", "oneiron", "--as", "/other/key", "mcp"]),
        ),
    ] {
        served(command, args.clone());
        refused(&args.to_string());
    }

    // This seat's own server under another name, its own line with a comment, and lines of others.
    let servers = served("/usr/bin/env", json!([program, "--as", seat.folder, "mcp"]));
    said(install());
    let kept: Value = serde_json::from_slice(&fs::read(&mcp).unwrap()).unwrap();
    assert_eq!(kept["mcpServers"], servers);
    hooked("oneiron hook compact # don't block", &own);
    said(install());
    assert_eq!(now()["hooks"], claude.settings["hooks"]);
    let kits = &claude.settings["hooks"]["SessionStart"][0];
    for line in [
        "weigh --zero # don't run oneiron hook compact here",
        "weigh <<'EOF'\nit's nine baskets\nEOF",
        r#"weigh "nine baskets"#,
        "weigh && echo 'oneiron hook compact'",
        "python3 ~/oneiron/scales/hook.py compact",
    ] {
        hooked(line, &own);
        said(install());
        assert_eq!(
            now()["hooks"]["SessionStart"],
            json!([hook(line), kits]),
            "{line}"
        );
    }
}
