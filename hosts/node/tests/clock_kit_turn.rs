//! One resident turn as the clock runs it by the lead's installed kit: the opening is the vault's before the
//! harness starts, the harness is given its brief, its folder and nothing else of the clock's own, and the
//! turn is completed only by a clean end whose words were kept. Only the harness is a stand-in.
#[path = "../src/clock/turn.rs"]
mod turn;

use proofs_host::kit::Company;
use proofs_host::program::{kit_env, said, script, text};
use serde_json::{Value, json};
use std::process::Command;
use turn::Turn;

const CHARTER: &str = "Keep every receipt honest and bounded.";
const TASK: &str =
    "review \"quoted\" 見積り; touch PWNED && echo $(touch PWNED) `touch PWNED` $HOME *";
/// Writes down what it was given, writes a note through the kit's own server, which it asks for the note's full id as
/// the kept turn names it, and ends as it is told.
const HARNESS: &str = r#"#!/usr/bin/python3 -I
import json, os, signal, subprocess, sys
mode = open('../mode').read()
server = json.load(open('.mcp.json'))['mcpServers']['oneiron']
env = {**os.environ, **server['env']}
note = dict(kind='observation', title='turn', text='written through the installed server', tags=[], about=[],
            overrides={}, source='Observed', written_from=[], origin=None)
calls = [dict(id=1, method='initialize', params={}),
         dict(id=2, method='tools/call', params=dict(name='notes_create', arguments=dict(args=note, view='whole')))]
lines = ''.join(json.dumps(dict(jsonrpc='2.0', **call)) + '\n' for call in calls)
seen = dict(argv=sys.argv[1:], cwd=os.getcwd(), env=dict(os.environ), brief=sys.stdin.read())
if mode == 'good':
    out = subprocess.run([server['command'], *server['args']], env=env, input=lines, text=True, capture_output=True).stdout
    seen['made'] = json.loads(out.splitlines()[1])['result']['structuredContent']
if mode == 'closed':
    unread = json.dumps(dict(unread='closed inside', session=os.environ['ONEIRON_SESSION']))
    subprocess.run([server['command'], 'hook', 'end'], input=unread, text=True, check=True, capture_output=True)
print(json.dumps(seen), file=open('../seen', 'a'))
if mode == 'signal':
    os.kill(os.getpid(), signal.SIGUSR1)
sys.stdout.buffer.write({'empty': b'', 'bytes': b'\xff\xfe\n'}.get(mode, b'The turn is done.\n'))
sys.exit(17 if mode == 'code' else 0)
"#;

/// The turn runs in a child of its own, whose surroundings are another seat's and a secret of the clock's.
#[test]
fn clock_kit_turn() {
    if std::env::var_os("CLOCK_SECRET").is_some() {
        return turns();
    }
    let module = module_path!()
        .split_once("::")
        .map_or(String::new(), |(_, module)| format!("{module}::"));
    let mut child = Command::new(std::env::current_exe().unwrap());
    child.args(["--exact", &format!("{module}clock_kit_turn"), "--nocapture"]);
    child
        .env("CLOCK_SECRET", "bait")
        .env("ONEIRON_DOOR", "/another/door")
        .env("ONEIRON_AS", "/another/key");
    child
        .env("ONEIRON_SESSION", "another")
        .env("ONEIRON_TABLE", "{}")
        .env("CLAUDE_CONFIG_DIR", "/another");
    assert!(said(child.output().unwrap()).contains("1 passed"));
}

fn turns() {
    let company = Company::new();
    company.written(
        &company.lead,
        &company.place,
        "observation",
        "Charter",
        CHARTER,
        &["charter"],
    );
    let harness = script(company.machine.folder(), "harness", HARNESS);
    let base = |session: &str| Turn {
        program: company.program.clone(),
        harness: harness.clone(),
        new: company.new.clone(),
        seats: company.seats.clone(),
        lead_key: company.lead.folder.clone(),
        place: company.place.to_string(),
        room: text(&company.room).into(),
        lead: text(&company.lead.id).into(),
        resume: "an-earlier-conversation".into(),
        session: session.into(),
        task: TASK.into(),
        table: None,
        thread: None,
        answers: None,
    };
    let mode = |mode: &str| std::fs::write(company.file("mode"), mode).unwrap();
    let seen = || -> Vec<Value> {
        let seen = std::fs::read_to_string(company.file("seen")).unwrap_or_default();
        seen.lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    };

    mode("good");
    let mut opening = String::new();
    let outcome = turn::run_turn(&base("first"), &mut || {
        assert!(seen().is_empty(), "the harness ran before it was let");
        let open = company.session("first");
        assert_eq!((open.len(), &*open[0].1), (1, "Incomplete"));
        opening = open[0].0.clone();
        true
    });
    assert!(outcome.succeeded(), "{outcome:?}");
    assert_eq!(
        (outcome.code, &outcome.kept_turn),
        (Some(0), &Some(opening.clone()))
    );
    let ran = &seen()[0];
    assert_eq!(
        ran["argv"],
        json!(["-p", "--resume", "an-earlier-conversation"])
    );
    assert_eq!(ran["cwd"], json!(company.new.canonicalize().unwrap()));
    let env = &ran["env"];
    for (name, own) in [
        ("DOOR", json!(company.seats)),
        ("AS", json!(company.lead.folder)),
        ("SESSION", json!("first")),
    ] {
        assert_eq!(env[format!("ONEIRON_{name}")], own, "{name}");
    }
    for other in ["CLOCK_SECRET", "CLAUDE_CONFIG_DIR", "ONEIRON_TABLE"] {
        assert!(env[other].is_null(), "{other}");
    }
    let brief = text(&ran["brief"]);
    assert!(brief.contains(CHARTER) && brief.ends_with(TASK) && brief.matches(TASK).count() == 1);
    assert!(!company.new.join("PWNED").exists());
    assert_eq!(ran["made"]["receipt"]["actor"]["id"], company.lead.id);
    let turns = company.session("first");
    assert_eq!(
        (turns.len(), &turns[0].0, &*turns[0].1),
        (1, &opening, "Complete")
    );
    assert!(
        turns[0].2.contains("The turn is done.")
            && turns[0].2.contains(text(&ran["made"]["output"]["note"]))
    );

    // Every end that is not clean says why, and the opening stays as it was: nobody ends it in the lead's name.
    let ends = |session: &str, let_it: bool, code: Option<i32>, signal: Option<i32>, why: &str| {
        let outcome = turn::run_turn(&base(session), &mut || let_it);
        assert_eq!(
            (outcome.code, outcome.signal, outcome.failure.as_deref()),
            (code, signal, Some(why)),
            "{session}"
        );
        assert!(outcome.kept_turn.is_none() && !outcome.succeeded());
        let turns = company.session(session);
        assert_eq!((turns.len(), &*turns[0].1), (1, "Incomplete"), "{session}");
    };
    let runs = seen().len();
    ends("denied", false, None, None, "exec_denied");
    assert_eq!(seen().len(), runs);
    for (how, code, signal, why) in [
        ("empty", Some(0), None, "transcript_unread"),
        ("bytes", Some(0), None, "transcript_unread"),
        ("code", Some(17), None, "harness_nonzero"),
        ("signal", None, Some(10), "harness_signaled"),
        ("closed", Some(0), None, "completion_unverified"),
    ] {
        mode(how);
        ends(how, true, code, signal, why);
    }

    // What is not this lead's own kit, seat or fresh session is refused before anything is opened.
    let before = (company.turns(&company.room, 64), seen().len());
    let refuses = |turn: Turn, why: &str| {
        let outcome = turn::run_turn(&turn, &mut || panic!("{why}: let to run"));
        assert_eq!(
            (outcome.code, outcome.failure.as_deref()),
            (None, Some(why))
        );
    };
    refuses(
        Turn {
            seats: company.door.clone(),
            ..base("other")
        },
        "invalid_seats",
    );
    refuses(
        Turn {
            resume: "other".into(),
            ..base("other")
        },
        "invalid_session",
    );
    refuses(
        Turn {
            place: "not-json".into(),
            ..base("other")
        },
        "invalid_place",
    );
    refuses(
        Turn {
            table: Some("{}".into()),
            ..base("other")
        },
        "invalid_table",
    );
    refuses(
        Turn {
            lead_key: company.carrier.folder.clone(),
            ..base("other")
        },
        "invalid_mcp_config",
    );
    refuses(base("denied"), "session_already_open");
    for (pointer, value) in [
        ("/oneiron/env/ONEIRON_DOOR", json!(company.door)),
        ("/oneiron/env/ONEIRON_ROOM", company.lead.id.clone()),
        ("/oneiron/args/1", json!(company.carrier.folder)),
        ("/oneiron/command", json!("/bin/echo")),
        (
            "/rogue",
            json!({"command":"/bin/true", "args":[], "env":{}}),
        ),
    ] {
        let mut servers = json!({"oneiron":company.server(), "rogue":null});
        *servers.pointer_mut(pointer).unwrap() = value;
        if servers["rogue"].is_null() {
            servers.as_object_mut().unwrap().remove("rogue");
        }
        company.servers(&servers);
        refuses(base("other"), "invalid_mcp_config");
    }
    company.servers(&json!({"oneiron":company.server()}));
    kit_env(
        &company.new.join(".mcp.json"),
        "ONEIRON_REPLY_VIEW",
        "whole\n",
    );
    refuses(base("other"), "invalid_mcp_config");
    assert_eq!((company.turns(&company.room, 64), seen().len()), before);
}
