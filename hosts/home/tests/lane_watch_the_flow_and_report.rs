//! Row lane-watch-the-flow-and-report: the Engine's watch entries and its report of each civil slot,
//! made by `hosts/node/lane/day_report.py` from one scoped cut.
//!
//! The entries are replayed around their thresholds in virtual time, under the house's policy and a
//! second one. In a throwaway vault they are installed as the Owner's `talk.watch.rules`, what a tick
//! says of a cut is written as counted notes, the rules' reader samples those through `day_watch`,
//! and the lead takes real hits with `talk.wake.take`. A plan's use comes from real `line.spend`
//! pages, read in the reader's own scope; the outside accounts' balances are made up. A stand-in of
//! the pack `notes` serves the read `notes.note.count`, which the pack itself does not serve yet.

use core_gate::core_body::part_a::scope::{self, History, Nothing, RoomAdd};
use core_gate::core_body::part_a::setting;
use core_gate::core_body::part_b::line::{self, LineArgs, LineSeen, SpendAsk, SpendPage};
use core_gate::core_body::part_b::machine::NAME_AGENT;
use core_gate::effect::{LookUp, OutsidePort, SendOutcome};
use core_gate::meter::{End, Mode, Quote};
use core_gate::tick::TickBudget;
use core_gate::types::{CallId, CallReq, Times};
use core_line::{HeldFor, HoldRequest, IssuerRequest, LineId, Unit, UnitClass};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::{Holder, Reach, powers::READ as MEMORY_READ};
use core_pack_api::decls::setting::Value as SettingValue;
use core_pack_api::rows::memory::{EntityBody, EntityId, Filter, NewEntity, Source, TABLE_ENTITY};
use core_pack_api::rows::memory::{WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::{Axis, Moment, Place, Window, level};
use core_pack_api::rows::store::{Batch, DocumentForm, KindDecl, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls};
use core_pack_api::{
    Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version,
};
use host_home as _;
use host_node::Opening;
use pack_talk::forms::{Sample, Sampled, WakeArgs, WakeLine};
use pack_talk::{body, declaration, keys, powers, verbs};
use proofs_host::{Build, LetIn, Vault, decode, done};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

const TEST: Purpose = Purpose::new("host.lane_watch_the_flow_and_report");
const MINUTE: u64 = 60;
const HOUR: u64 = 60 * MINUTE;
/// 2026-12-22 14:09:00 in Tokyo: a minute before a slot of the house's report.
const START: u64 = 1_797_916_140;

// ---------------------------------------------------------------------------------------------
// The lane's tool, one process a request
// ---------------------------------------------------------------------------------------------

/// Answers one request of this test with `day_report`, isolated as a lane's tool runs. What it asks
/// of a door (a note written, a read, a call) it prints, one JSON line each, and this test answers.
/// A report's picture is decoded here from its bytes: `ink` is its white dots, `words` the text they
/// spell, cell by cell.
const DRIVER: &str = r##"
import importlib.util, json, struct, sys, zlib

spec = importlib.util.spec_from_file_location("day_report", sys.argv[1])
day_report = importlib.util.module_from_spec(spec)
spec.loader.exec_module(day_report)

def ask(message):
    print(json.dumps(message), flush=True)
    return json.loads(sys.stdin.readline())

def picture(png):
    assert png[:8] == b"\x89PNG\r\n\x1a\n"
    at, parts = 8, {}
    while at < len(png):
        size, kind = struct.unpack(">I4s", png[at:at + 8])
        parts[kind] = png[at + 8:at + 8 + size]
        assert struct.unpack(">I", png[at + 8 + size:at + 12 + size]) == (zlib.crc32(kind + parts[kind]),)
        at += 12 + size
    wide, tall, depth, colour = struct.unpack(">IIBB", parts[b"IHDR"][:10])
    assert (depth, colour, list(parts)[-1]) == (8, 3, b"IEND")
    dots, white = zlib.decompress(parts[b"IDAT"]), parts[b"PLTE"].index(b"\xff\xff\xff") // 3
    rows = [dots[row * (wide + 1):(row + 1) * (wide + 1)] for row in range(tall)]
    assert len(dots) == tall * (wide + 1) and not any(row[0] for row in rows)
    ink = ["".join("#" if dot == white else "." for dot in row[1::2]) for row in rows[::2]]
    glyphs = day_report.GLYPHS
    spelt = {tuple("".join("#" if column >> down & 1 else "." for column in glyphs[first:first + 5])
                   for down in range(8)): chr(32 + first // 5) for first in range(0, len(glyphs), 5)}
    words = ["".join(spelt.get(tuple(line[left:left + 5] for line in ink[top:top + 8]), "?")
                     for left in range(0, wide // 2, 6)).rstrip() for top in range(0, tall // 2, 9)]
    return {"size": [wide, tall], "ink": ink, "words": "\n".join(words)}

def shown(report):
    drawn = report["machine_map"]
    seen = picture(drawn.pop("png"))
    assert seen["size"] == [drawn["width"], drawn["height"]]
    return {**report, "picture": seen}

def ticked(cut, state):
    out = day_report.tick(cut, state)
    return {**out, "reports": [shown(one) for one in out["reports"]]}

def replay(cuts):
    state, told = None, []
    for cut in cuts:
        out = day_report.tick(cut, state)
        state = json.loads(json.dumps(out["state"]))
        raised = [[one["rule"], one["subject"]] for one in state["raised"] if one["at"] == cut["at"]]
        told.append({"raised": raised, "rows": [[one["title"], one["count"]] for one in out["rows"]]})
    return told

def lane(cut, state):
    out, ids = ticked(cut, state), {}
    for row in out["rows"]:
        ids.setdefault(row["rule"], []).append(ask({"put": row}))
    read = lambda name, target: ask({"read": name, "target": target})
    call = lambda verb, args: ask({"call": verb, "args": args})
    return {**out, "answers": day_report.wake(cut["entries"], ids, read, call)}

def digest(cut, entry, at):
    return shown(day_report.digest(cut, day_report.civil_slot(entry, at)))

def fault(policy):
    try:
        day_report.entries(dict.fromkeys(day_report.TARGET, "*"), policy)
    except ValueError as said:
        return str(said)

does = {"entries": day_report.entries, "fault": fault, "slot": day_report.civil_slot, "lane": lane,
        "plan_samples": day_report.plan_samples, "digest": digest,
        "replays": lambda many: [replay(one) for one in many]}
name, args = json.loads(sys.stdin.readline())
print(json.dumps({"answer": does[name](*args)}), flush=True)
"##;

fn tool() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../node/lane/day_report.py")
}

/// One request of the lane's tool at `path`; `door` answers what it asks on the way.
fn run(path: &Path, request: &Value, mut door: impl FnMut(&Value) -> Value) -> Value {
    let mut python = Command::new("python3")
        .args(["-I", "-B", "-c", DRIVER])
        .arg(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("python3 starts");
    let mut to = python.stdin.take().expect("its stdin");
    let mut from = BufReader::new(python.stdout.take().expect("its stdout"));
    writeln!(to, "{request}").expect("the request is handed over");
    let answer = loop {
        let mut line = String::new();
        from.read_line(&mut line).expect("a line of the tool");
        let asked: Value = serde_json::from_str(&line).expect("the tool answers in JSON");
        if let Some(answer) = asked.get("answer") {
            break answer.clone();
        }
        writeln!(to, "{}", door(&asked)).expect("the door's answer is handed over");
    };
    drop(to);
    assert!(python.wait().expect("python3 ends").success());
    answer
}

/// One request that needs no door.
fn ask(name: &str, args: Value) -> Value {
    run(&tool(), &json!([name, args]), |asked| {
        panic!("{name} asks no door: {asked}")
    })
}

// ---------------------------------------------------------------------------------------------
// The two policies
// ---------------------------------------------------------------------------------------------

/// Another Owner's policy: every threshold, hold and name of the house's is another one here.
fn second_policy(lead: &str) -> Value {
    let all = |parts: Value| json!({"all": parts});
    json!({"revision": 2, "rules": {
        "queue-stalled": {"when": all(json!([["waiting", ">", 2], ["running", "==", 0], ["spare", ">", 1]])),
                          "hold_s": 120},
        "design-idle": {"when": all(json!([["running", "==", 0], ["ready", "<", 3]]))},
        "response-owed": {"when": all(json!([["age_s", ">", 300]])), "args": {"who": ["Iris"]}},
        "request-unanswered": {"when": all(json!([["age_s", ">", 600]]))},
        "stage-stale": {"when": all(json!([["age_s", ">", 1800]]))},
        "gate-stale": {"when": all(json!([["age_s", ">", 900]]))},
        "claim-stale": {"when": all(json!([["age_s", ">", 3000]]))},
        "load-uneven": {"when": all(json!([["load_pct", ">", 50], ["peer_pct", "<", 40]])), "hold_s": 120},
        "coordinator-compiles": {"when": all(json!([["compilers", ">", 2]]))},
        "merge-host-compiles": {"when": all(json!([["compilers", ">", 1], ["landing", "==", 0]]))},
        "coordinator-loaded": {"when": all(json!([["load", ">", 6]])), "hold_s": 60},
        "disk-low": {"when": all(json!([["disk_gib", "<", 100]]))},
        "hold-unrenewed": {"when": all(json!([["left_s", "<=", 600], ["renewed", "==", 0]]))},
        "wallet-low": {"when": all(json!([["usd", "<", 20]])), "args": {"pool": "Purse"}},
        "usage-high": {"when": all(json!([["used_pct", ">=", 50]])), "args": {"limit": 200}},
        "plan-runs-out": {"when": all(json!([["slope", ">", 0], ["left_s", "<=", 21600]]))},
        "refs-behind": {"when": all(json!([["gap", ">", 2]])), "hold_s": 120},
        "report": {"lead": lead, "args": {"interval_s": 1800, "offset_s": 300, "limit": 600,
                                          "zone": "Europe/Berlin"}},
    }})
}

/// A target for the replays that need no vault.
fn nowhere() -> Value {
    json!({"world": "w", "facet": "*", "relationship": "r", "project": "*", "room": "o",
           "lead": "Nyx", "reader": "reader"})
}

/// The rule of that name among `entries`.
fn named(entries: &Value, name: &str) -> Value {
    let rule = format!("engine.{name}");
    let entries = entries.as_array().expect("a list of entries");
    let found = entries.iter().find(|entry| entry["rule"] == rule.as_str());
    found.unwrap_or_else(|| panic!("no entry {rule}")).clone()
}

// ---------------------------------------------------------------------------------------------
// What a cut shows
// ---------------------------------------------------------------------------------------------

fn list<'a>(seen: &'a mut Value, name: &str) -> &'a mut Vec<Value> {
    seen[name].as_array_mut().expect("a list")
}

/// The task `task` and its try, standing in `stage` since `since`.
fn stand(
    seen: &mut Value,
    task: &str,
    gate: bool,
    stage: &str,
    state: &str,
    since: u64,
    who: &str,
) {
    let attempt = format!("{task}-try");
    list(&mut seen["pages"][0], "tasks")
        .push(json!({"task": task, "attempt": attempt, "gate": gate}));
    list(seen, "stages").push(json!({
        "task": task, "attempt": attempt, "version": 1, "stage": stage, "state": state,
        "since": since, "who": who
    }));
}

/// The sample of `name` in the cut.
fn sample<'a>(seen: &'a mut Value, name: &str) -> &'a mut Value {
    let found = list(seen, "machines")
        .iter_mut()
        .find(|one| one["machine"] == name);
    found.expect("a sample of that machine")
}

/// The two samples of a plan, an hour apart, in place of those it had.
fn plan(seen: &mut Value, at: u64, name: &str, used: f64, slope: f64) {
    list(seen, "plans").retain(|one| one["plan"] != name);
    for (when, used) in [(at - HOUR, used - slope), (at, used)] {
        list(seen, "plans").push(
            json!({"plan": name, "period": "2026-12", "version": 1, "at": when, "used": used}),
        );
    }
}

/// A place at work at `at`: one task in design when `designing`, one at the tester and `ready` more
/// waiting there, four machines and two wallets. With twelve ready no entry of either policy matches.
fn at_work(at: u64, ready: usize, designing: bool) -> Value {
    let mut seen = json!({
        "place": "the project", "version": 1, "end_version": 1, "max_age": 120,
        "pages": [{"version": 1, "after": null, "next": null, "more": false, "unreadable": 0, "tasks": []}],
        "tries": [], "stages": [], "handins": [], "receipts": [], "requests": [], "plans": [],
        "machines": [], "first_parent": ["c0"], "published": "c0"
    });
    for (name, load, cores, disk, jobs) in [
        ("hub", 1.0, 64, 500, json!({})),
        ("ferry", 0.5, 8, 400, json!({})),
        ("anvil", 6.4, 16, 300, json!({"build": 1})),
        ("birch", 1.6, 16, 200, json!({"test": 1})),
    ] {
        list(&mut seen, "machines").push(json!({
            "machine": name, "version": 1, "at": at, "load": load, "cores": cores, "memory": 64,
            "disk": disk, "jobs": jobs, "compilers": []
        }));
    }
    for (name, credit) in [("Agent37", 30.5), ("Purse", 45.0)] {
        list(&mut seen, "machines")
            .push(json!({"machine": name, "version": 1, "at": at, "credit": credit}));
    }
    plan(&mut seen, at, "Daytona", 20.0, 0.0);
    plan(&mut seen, at, "Astra", 20.0, 0.0);
    if designing {
        stand(
            &mut seen,
            "sketch",
            false,
            "design",
            "running",
            at - 60,
            "designer",
        );
    }
    stand(
        &mut seen,
        "trial",
        false,
        "tester",
        "running",
        at - 60,
        "tester",
    );
    for number in 0..ready {
        let task = format!("ready-{number}");
        stand(
            &mut seen,
            &task,
            false,
            "tester",
            "waiting",
            at - 60,
            "tester",
        );
    }
    seen
}

/// The Owner's roles: which stages each machine serves, and how many jobs it takes.
fn roles() -> Value {
    json!({
        "hub": {"role": "coordinator", "serves": ["design"], "slots": 1},
        "ferry": {"role": "merge", "serves": ["landing"], "slots": 1},
        "anvil": {"role": "builder", "serves": ["build", "review"], "slots": 4},
        "birch": {"role": "builder", "serves": ["build", "tester"], "slots": 2}
    })
}

/// The fleet card's section, with the labels the machines bear now.
fn fleet(labels: &[(&str, &str)]) -> Value {
    let entries: Vec<Value> = labels
        .iter()
        .map(|(machine, name)| {
            json!({"kind": "machine", "machine": machine, "name": name, "class": "box", "home": false,
                   "device": null})
        })
        .collect();
    json!({"label": "present", "freshness_ms": 77, "entries": entries})
}

fn cut(at: u64, seen: Value, entries: &Value) -> Value {
    json!({
        "id": format!("cut-{at}"), "at": at, "place": "the project", "observations": seen,
        "entries": entries, "places": roles(), "versions": {"roles": 5},
        "fleet": fleet(&[("hub", "Hub"), ("ferry", "Ferry"), ("anvil", "Anvil"), ("birch", "Birch")])
    })
}

// ---------------------------------------------------------------------------------------------
// Each entry around its threshold
// ---------------------------------------------------------------------------------------------

/// Puts a value into what the cut of `at` shows; it is there from `began` on.
type Show = fn(&mut Value, at: u64, began: u64, value: f64);
/// A value on the still side of a threshold with the minute time itself carries it over, if it does,
/// then the least value past it with the minute its alarm is due.
type Around = ((f64, Option<u64>), (f64, u64));

fn compilers(seen: &mut Value, machine: &str, count: f64) {
    sample(seen, machine)["compilers"] = json!(vec!["rustc"; count as usize]);
}

/// Every entry of the house but the report, how a value of it is shown, its subject, and the values
/// around its threshold under the house's policy and under the second one.
fn around() -> Vec<(&'static str, &'static str, Show, Around, Around)> {
    vec![
        (
            "queue-stalled",
            "build",
            |seen, at, _, count| {
                for number in 0..count as u64 {
                    let task = format!("queued-{number}");
                    stand(seen, &task, false, "build", "waiting", at - 60, "builder");
                }
            },
            ((0.0, None), (1.0, 10)),
            ((2.0, None), (3.0, 2)),
        ),
        (
            "design-idle",
            "design",
            |seen, at, _, ready| *seen = at_work(at, ready as usize, false),
            ((10.0, None), (9.0, 0)),
            ((3.0, None), (2.0, 0)),
        ),
        (
            "response-owed",
            "letter-try",
            |seen, _, began, age| {
                let since = began - age as u64;
                // One of the two policies names Nyx, the other Iris: a wait for someone else is none.
                let who = if age > 1000.0 { "Nyx" } else { "Iris" };
                stand(seen, "letter", false, "review", "waiting", since, who);
                stand(
                    seen,
                    "other",
                    false,
                    "review",
                    "waiting",
                    since - 900,
                    "reviewer",
                );
            },
            ((1200.0, Some(1)), (1201.0, 0)),
            ((300.0, Some(1)), (301.0, 0)),
        ),
        (
            "request-unanswered",
            "ask",
            |seen, at, began, age| {
                let since = began - age as u64;
                list(seen, "requests").extend([
                    json!({"request": "ask", "at": since, "answered": null}),
                    json!({"request": "answered", "at": since - 900, "answered": at - 1}),
                ]);
            },
            ((1200.0, Some(1)), (1201.0, 0)),
            ((600.0, Some(1)), (601.0, 0)),
        ),
        (
            "stage-stale",
            "old-try",
            |seen, at, began, age| {
                stand(seen, "old", false, "review", "running", at - 60, "reviewer");
                // It waited in the same stage before it ran: its age there is the whole of both.
                let since = began - age as u64;
                let waited = json!({
                    "task": "old", "attempt": "old-try", "version": 0, "stage": "review",
                    "state": "waiting", "since": since, "who": "reviewer"
                });
                list(seen, "stages").push(waited);
            },
            ((7200.0, Some(1)), (7201.0, 0)),
            ((1800.0, Some(1)), (1801.0, 0)),
        ),
        (
            "gate-stale",
            "gate-try",
            |seen, _, began, age| {
                let since = began - age as u64;
                stand(seen, "gate", true, "review", "running", since, "reviewer");
                stand(
                    seen,
                    "plain",
                    false,
                    "review",
                    "running",
                    since - 900,
                    "reviewer",
                );
            },
            ((2700.0, Some(1)), (2701.0, 0)),
            ((900.0, Some(1)), (901.0, 0)),
        ),
        (
            "claim-stale",
            "held-try",
            |seen, at, began, age| {
                let since = began - age as u64;
                stand(seen, "held", false, "build", "running", at - 60, "builder");
                list(seen, "tries").extend([
                    json!({"task": "held", "attempt": "held-try", "at": since, "ended": null}),
                    json!({"task": "held", "attempt": "given-back", "at": since - 900, "ended": since - 1}),
                ]);
            },
            ((7200.0, Some(1)), (7201.0, 0)),
            ((3000.0, Some(1)), (3001.0, 0)),
        ),
        (
            "load-uneven",
            "anvil",
            |seen, _, _, percent| sample(seen, "anvil")["load"] = json!(percent * 16.0 / 100.0),
            ((85.0, None), (86.0, 5)),
            ((50.0, None), (51.0, 2)),
        ),
        (
            "coordinator-compiles",
            "hub",
            |seen, _, _, count| compilers(seen, "hub", count),
            ((0.0, None), (1.0, 0)),
            ((2.0, None), (3.0, 0)),
        ),
        (
            "merge-host-compiles",
            "ferry",
            |seen, _, _, count| compilers(seen, "ferry", count),
            ((0.0, None), (1.0, 0)),
            ((1.0, None), (2.0, 0)),
        ),
        (
            "coordinator-loaded",
            "hub",
            |seen, _, _, load| sample(seen, "hub")["load"] = json!(load),
            ((14.0, None), (14.5, 5)),
            ((6.0, None), (6.5, 1)),
        ),
        (
            "disk-low",
            "birch",
            |seen, _, _, disk| sample(seen, "birch")["disk"] = json!(disk),
            ((40.0, None), (39.5, 0)),
            ((100.0, None), (99.5, 0)),
        ),
        (
            "hold-unrenewed",
            "anvil/term 7",
            |seen, _, began, left| {
                let expires = began + left as u64;
                sample(seen, "anvil")["lease"] =
                    json!({"term": "term 7", "expires": expires, "renewed": false});
                sample(seen, "birch")["lease"] =
                    json!({"term": "term 8", "expires": expires, "renewed": true});
            },
            ((2701.0, Some(1)), (2700.0, 0)),
            ((601.0, Some(1)), (600.0, 0)),
        ),
        (
            "wallet-low",
            "Agent37",
            |seen, _, _, usd| {
                let pool = if usd > 10.0 { "Purse" } else { "Agent37" };
                sample(seen, pool)["credit"] = json!(usd);
            },
            ((5.0, None), (4.99, 0)),
            ((20.0, None), (19.99, 0)),
        ),
        (
            "usage-high",
            "Daytona",
            |seen, at, _, used| plan(seen, at, "Daytona", used, 0.0),
            ((74.9, None), (75.0, 0)),
            ((99.9, None), (100.0, 0)),
        ),
        (
            "plan-runs-out",
            "Astra",
            |seen, at, _, used| plan(seen, at, "Astra", used, 10.0),
            ((69.9, None), (70.0, 0)),
            ((39.9, None), (40.0, 0)),
        ),
        (
            "refs-behind",
            "refs",
            |seen, _, _, gap| {
                let chain: Vec<String> = (0..=gap as u64).map(|one| format!("c{one}")).collect();
                seen["first_parent"] = json!(chain);
            },
            ((5.0, None), (6.0, 30)),
            ((2.0, None), (3.0, 2)),
        ),
    ]
}

/// Virtual time, a minute a cut: nothing is wrong in the first, and `value` shows from the second on.
fn minutes(entry: &Value, show: Show, value: f64, count: u64) -> Vec<Value> {
    let entries = json!([entry]);
    let shown = |minute: u64| {
        let (at, mut seen) = (
            START + minute * MINUTE,
            at_work(START + minute * MINUTE, 12, true),
        );
        if minute > 0 {
            show(&mut seen, at, START + MINUTE, value);
        }
        cut(at, seen, &entries)
    };
    (0..=count + 1).map(shown).collect()
}

/// Every alarm of a replay: (the minute it was raised in, its subject).
fn alarms(told: &Value) -> Vec<(u64, String)> {
    let ticks = told.as_array().expect("a list of ticks");
    let raised = ticks.iter().zip(0..).flat_map(|(tick, minute)| {
        let raised = tick["raised"]
            .as_array()
            .expect("the alarms of a tick")
            .iter();
        raised.map(move |one| (minute, one[1].as_str().expect("a subject").to_string()))
    });
    raised.collect()
}

fn alarm(minute: u64, subject: &str) -> (u64, String) {
    (minute, subject.to_string())
}

/// Each entry is quiet up to its threshold and raises its alarm at the first tick past it, held for
/// as long as it asks and not a tick sooner: under the house's policy, and at other values under a
/// second one.
#[test]
fn each_entry_is_due_at_its_threshold_and_no_sooner() {
    let policies = [Value::Null, second_policy("Iris")];
    let entries = policies.map(|policy| ask("entries", json!([nowhere(), policy])));
    let names: Vec<&str> = around().iter().map(|one| one.0).collect();
    for (entries, revision) in entries.iter().zip(1..) {
        let made = entries.as_array().expect("a list of entries");
        let rules: Vec<String> = made
            .iter()
            .map(|entry| entry["rule"].as_str().unwrap().to_string())
            .collect();
        let expected: Vec<String> = names
            .iter()
            .chain(&["report"])
            .map(|name| format!("engine.{name}"))
            .collect();
        assert_eq!(
            rules, expected,
            "every entry, and the replay below leaves none out"
        );
        assert!(
            made.iter()
                .all(|entry| entry["revision"] == json!(revision))
        );
    }
    let (mut replays, mut expected) = (Vec::new(), Vec::new());
    for (name, subject, show, house, second) in around() {
        for (((still, carried), (past, due)), entries) in [house, second].into_iter().zip(&entries)
        {
            let entry = named(entries, name);
            let subject = entry["args"]["pool"]
                .as_str()
                .unwrap_or(subject)
                .to_string();
            for (value, first) in [(still, carried), (past, Some(due))] {
                replays.push(minutes(&entry, show, value, due + 2));
                let raised: Vec<_> = first
                    .map(|first| (first + 1, subject.clone()))
                    .into_iter()
                    .collect();
                expected.push((
                    format!("{name} at {value}, revision {}", entry["revision"]),
                    raised,
                ));
            }
        }
    }
    let told = ask("replays", json!([replays]));
    for (told, (what, raised)) in told.as_array().unwrap().iter().zip(expected) {
        assert_eq!(alarms(told), raised, "{what}");
    }
}

/// A policy that does not read is told when the entries are made, not at a tick; an entry the Owner
/// switches off is not made. On an installed host the tool finds its siblings beside itself.
#[test]
fn a_policy_is_read_when_the_entries_are_made() {
    let rule = |name: &str, change: Value| json!({"rules": {name: change}});
    for (policy, why) in [
        (
            rule("report-card", json!({})),
            "the house has no entry report-card",
        ),
        (
            rule("disk-low", json!({"colour": 1})),
            "the entry disk-low has no colour",
        ),
        (
            rule("disk-low", json!({"when": {"all": [["age_s", ">", 1]]}})),
            "the entry disk-low has no predicate that reads",
        ),
        (
            rule("report", json!({"args": {"interval_s": 30}})),
            "the entry report has slots",
        ),
        (
            rule("report", json!({"args": {"limit": 100}})),
            "the entry report leaves less than 200",
        ),
    ] {
        let said = ask("fault", json!([policy]));
        assert!(
            said.as_str().is_some_and(|said| said.starts_with(why)),
            "{policy}: {said}"
        );
    }
    let without = ask(
        "entries",
        json!([nowhere(), rule("disk-low", json!({"enabled": false}))]),
    );
    let rules: Vec<&Value> = without
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| &entry["rule"])
        .collect();
    assert_eq!(
        rules.len(),
        around().len(),
        "one of them is off, and the report is one more"
    );
    assert!(!rules.contains(&&json!("engine.disk-low")));

    let installed = tempfile::tempdir().expect("a folder");
    let lane = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/lane");
    for (from, name) in [
        (tool(), "day_report.py"),
        (lane.join("day_flow.py"), "day_flow.py"),
        (lane.join("day_watch.py"), "day_watch.py"),
    ] {
        std::fs::copy(from, installed.path().join(name)).expect("the tool is installed");
    }
    let request = json!(["entries", [nowhere(), null]]);
    let made = run(&installed.path().join("day_report.py"), &request, |asked| {
        panic!("no door: {asked}")
    });
    assert_eq!(made, ask("entries", json!([nowhere(), null])));
}

/// One replay a case: the cuts of `minutes`, each showing what `show` makes of a place at work.
fn over(
    entry: &Value,
    minutes: impl IntoIterator<Item = u64>,
    show: impl Fn(&mut Value, u64, u64),
) -> Value {
    let entries = json!([entry]);
    let shown = minutes.into_iter().map(|minute| {
        let at = START + minute * MINUTE;
        let mut seen = at_work(at, 12, true);
        show(&mut seen, at, minute);
        cut(at, seen, &entries)
    });
    shown.collect()
}

fn rows(told: &Value, minute: usize) -> Vec<(String, u64)> {
    serde_json::from_value(told[minute]["rows"].clone()).expect("rows of a title and a count")
}

/// An alarm that stands is said again at the first tick 30 minutes after the last one and not at the
/// tick before, for each subject alone. One that clears and comes back within that time is not said.
#[test]
fn an_alarm_is_said_once_in_its_cooldown() {
    let entries = ask("entries", json!([nowhere(), null]));
    let low = |seen: &mut Value, machine: &str| sample(seen, machine)["disk"] = json!(39);
    let told = ask(
        "replays",
        json!([[over(
            &named(&entries, "disk-low"),
            0..=40,
            |seen, _, minute| {
                if minute != 3 && minute != 4 {
                    low(seen, "anvil");
                }
                low(seen, "birch");
                if minute >= 7 {
                    low(seen, "hub");
                }
            }
        )]]),
    );
    let told = &told[0];
    let expected = [
        (0, "anvil"),
        (0, "birch"),
        (7, "hub"),
        (30, "anvil"),
        (30, "birch"),
        (37, "hub"),
    ];
    assert_eq!(
        alarms(told),
        expected.map(|(minute, subject)| alarm(minute, subject))
    );
    let row = |machine: &str, count| (format!("engine.disk-low: {machine}"), count);
    assert_eq!(rows(told, 2), [row("Anvil", 1), row("Birch", 1)]);
    assert_eq!(
        rows(told, 3),
        [row("Anvil", 0), row("Birch", 1)],
        "clearing one clears no other"
    );
    assert_eq!(
        rows(told, 5),
        [row("Birch", 1)],
        "back within its cooldown, it is not said"
    );
    let again = rows(told, 30);
    let count = |machine: &str, count| {
        again
            .iter()
            .filter(|one| **one == row(machine, count))
            .count()
    };
    assert_eq!(
        (count("Birch", 0), count("Birch", 1)),
        (1, 1),
        "the new one takes the old one's place"
    );
}

/// A match is held only by samples that show it: a cut that was missed or a value that was not
/// measured begins the hold again, and ends no alarm that stands. Work that no fitting machine is
/// free for, a value nobody measured and a walk that is not complete raise nothing.
#[test]
fn what_was_not_measured_is_neither_held_nor_healthy() {
    let entries = ask("entries", json!([nowhere(), null]));
    let entry = |name: &str| named(&entries, name);
    let loaded = |seen: &mut Value| sample(seen, "anvil")["load"] = json!(15);
    let uneven = entry("load-uneven");
    let told = ask(
        "replays",
        json!([[
            over(&uneven, 0..=6, |seen, _, _| loaded(seen)),
            over(
                &uneven,
                (0..=9).filter(|minute| *minute != 3),
                |seen, _, _| loaded(seen)
            ),
            over(&uneven, 0..=10, |seen, _, minute| match minute {
                3 | 10 => list(seen, "machines").retain(|one| one["machine"] != "anvil"),
                _ => loaded(seen),
            }),
        ]]),
    );
    assert_eq!(alarms(&told[0]), [alarm(5, "anvil")]);
    assert_eq!(
        alarms(&told[1]),
        [alarm(8, "anvil")],
        "the ninth cut, five minutes after the gap"
    );
    assert_eq!(
        alarms(&told[2]),
        [alarm(9, "anvil")],
        "five minutes after the unknown"
    );
    let standing = [("engine.load-uneven: Anvil".to_string(), 1)];
    assert_eq!(
        rows(&told[2], 10),
        standing,
        "an unknown value ends no alarm"
    );

    let queued = |seen: &mut Value, at: u64| {
        stand(
            seen,
            "queued",
            false,
            "build",
            "waiting",
            at - 60,
            "builder",
        )
    };
    let full = |seen: &mut Value| {
        sample(seen, "anvil")["jobs"] = json!({"build": 3, "test": 1});
        sample(seen, "birch")["jobs"] = json!({"build": 2});
    };
    let stalled = entry("queue-stalled");
    let stale = |seen: &mut Value| {
        stand(
            seen,
            "old",
            false,
            "review",
            "running",
            START - 3 * HOUR,
            "reviewer",
        )
    };
    let still = [
        (
            "only the merge host is free",
            over(&stalled, 0..=12, |seen, at, _| {
                queued(seen, at);
                full(seen);
            }),
        ),
        (
            "nobody measured the free machine",
            over(&stalled, 0..=12, |seen, at, _| {
                queued(seen, at);
                full(seen);
                sample(seen, "anvil")["jobs"] = Value::Null;
            }),
        ),
        (
            "its last sample is too old",
            over(&entry("disk-low"), 0..=2, |seen, at, _| {
                let old = json!({"machine": "anvil", "version": 1, "at": at - 121, "disk": 1});
                list(seen, "machines").retain(|one| one["machine"] != "anvil");
                list(seen, "machines").push(old);
            }),
        ),
        (
            "the walk is not complete",
            over(&entry("stage-stale"), 0..=2, |seen, _, _| {
                stale(seen);
                seen["pages"][0]["unreadable"] = json!(1);
            }),
        ),
        (
            "a landing runs",
            over(&entry("merge-host-compiles"), 0..=2, |seen, at, _| {
                compilers(seen, "ferry", 2.0);
                stand(
                    seen,
                    "landing",
                    false,
                    "landing",
                    "running",
                    at - 60,
                    "lander",
                );
            }),
        ),
        (
            "the published commit is on another line",
            over(&entry("refs-behind"), 0..=32, |seen, _, _| {
                seen["first_parent"] = json!(["d1", "d2", "d3", "d4", "d5", "d6", "d7"]);
            }),
        ),
        (
            "a new period has one sample and no trend",
            over(&entry("plan-runs-out"), 0..=2, |seen, at, _| {
                plan(seen, at, "Astra", 99.0, 50.0);
                list(seen, "plans").last_mut().unwrap()["period"] = json!("2027-01");
            }),
        ),
    ];
    let cases: Vec<&Value> = still.iter().map(|(_, cuts)| cuts).collect();
    let told = ask("replays", json!([cases]));
    for (told, (why, _)) in told.as_array().unwrap().iter().zip(&still) {
        assert_eq!(alarms(told), [], "{why}");
    }
}

/// A hold is told apart by its term: a renewed one is quiet, a new term is a new subject, and one
/// that ran out unrenewed is still told. A claim is told apart by its holder's take, and a revision
/// or an entry that is no longer in force loses its alarms.
#[test]
fn an_alarm_belongs_to_its_term_its_holder_and_its_revision() {
    let entries = ask("entries", json!([nowhere(), null]));
    let lease = |seen: &mut Value, term: &str, expires: u64, renewed: Value| {
        sample(seen, "anvil")["lease"] =
            json!({"term": term, "expires": expires, "renewed": renewed});
    };
    let ends = START + 10 * MINUTE;
    let told = ask(
        "replays",
        json!([[
            over(
                &named(&entries, "hold-unrenewed"),
                0..=34,
                |seen, _, minute| match minute {
                    0..=1 => lease(seen, "first", ends, json!("asked for")),
                    2 => lease(seen, "first", ends, json!(true)),
                    3 => lease(seen, "second", ends, Value::Null),
                    _ => lease(seen, "second", ends, json!(false)),
                }
            ),
            over(
                &named(&entries, "claim-stale"),
                0..=4,
                |seen, at, minute| {
                    let (attempt, since) = if minute < 2 {
                        ("first", START - 3 * HOUR)
                    } else {
                        ("second", START - 7080)
                    };
                    stand(seen, "held", false, "build", "running", at - 60, "builder");
                    list(&mut seen["pages"][0], "tasks").last_mut().unwrap()["attempt"] =
                        json!(attempt);
                    list(seen, "tries").push(
                        json!({"task": "held", "attempt": attempt, "at": since, "ended": null}),
                    );
                }
            ),
        ]]),
    );
    let expected = [
        (0, "anvil/first"),
        (3, "anvil/second"),
        (33, "anvil/second"),
    ];
    assert_eq!(
        alarms(&told[0]),
        expected.map(|(minute, subject)| alarm(minute, subject))
    );
    let row = |term: &str, count| (format!("engine.hold-unrenewed: Anvil {term}"), count);
    assert_eq!(
        rows(&told[0], 2),
        [row("first", 0)],
        "a confirmed renewal ends it"
    );
    assert_eq!(
        rows(&told[0], 34),
        [row("second", 1)],
        "24 minutes after it ran out"
    );
    let row = |attempt: &str, count| (format!("engine.claim-stale: {attempt}"), count);
    assert_eq!(
        alarms(&told[1]),
        [alarm(0, "first"), alarm(3, "second")],
        "each from its own take"
    );
    assert_eq!(rows(&told[1], 2), [row("first", 0)]);

    let low = |entries: &Value, minute: u64| {
        let at = START + minute * MINUTE;
        let mut seen = at_work(at, 12, true);
        sample(&mut seen, "birch")["disk"] = json!(39);
        cut(at, seen, entries)
    };
    let (first, second) = (
        named(&entries, "disk-low"),
        ask("entries", json!([nowhere(), second_policy("Iris")])),
    );
    let told = ask(
        "replays",
        json!([[[
            low(&json!([first]), 0),
            low(&json!([named(&second, "disk-low")]), 1),
            low(&json!([]), 2)
        ]]]),
    );
    let row = |count| ("engine.disk-low: Birch".to_string(), count);
    assert_eq!(rows(&told[0], 0), [row(1)]);
    assert_eq!(
        rows(&told[0], 1),
        [row(0), row(1)],
        "the old revision's ends, the new one's begins"
    );
    assert_eq!(
        rows(&told[0], 2),
        [row(0)],
        "an entry the Owner took out says nothing more"
    );
}

// ---------------------------------------------------------------------------------------------
// The report of a slot
// ---------------------------------------------------------------------------------------------

/// How the label "Kiln 42" stands on the map, dot by dot: written out here, so that no glyph is taken
/// from the tool that draws it.
const KILN_42: [&str; 7] = [
    "#...#...#....##..................#...###.",
    "#..#..........#.................##..#...#",
    "#.#....##.....#...#.##.........#.#......#",
    "##......#.....#...##..#.......#..#...###.",
    "#.#.....#.....#...#...#.......#####.#....",
    "#..#....#.....#...#...#..........#..#....",
    "#...#..###...###..#...#..........#..#####",
];

/// Whether the picture shows `art`, dot for dot.
fn drawn(picture: &Value, art: &[&str]) -> bool {
    let ink: Vec<&str> = picture["ink"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row.as_str().unwrap())
        .collect();
    ink.windows(art.len()).any(|rows| {
        (0..=rows[0].len() - art[0].len()).any(|left| {
            rows.iter()
                .zip(art)
                .all(|(row, line)| row[left..].starts_with(line))
        })
    })
}

fn text<'a>(report: &'a Value, name: &str) -> &'a str {
    report[name].as_str().expect("a text")
}

/// Everything the report hands on, as text: the board, the held text, the words of the map, the
/// handles and the revisions.
fn everything(report: &Value) -> String {
    let mut whole = report.clone();
    whole["picture"]["ink"] = Value::Null;
    whole.to_string()
}

/// A busy hour: what landed, what waits and for whom, holds, plans, wallets and machines.
fn busy(at: u64) -> Value {
    let mut seen = at_work(at, 1, false);
    for (task, stage) in [
        ("moved", "landing"),
        ("shipped", "publish"),
        ("sent", "publish"),
    ] {
        let attempt = format!("{task}-try");
        list(&mut seen["pages"][0], "tasks")
            .push(json!({"task": task, "attempt": attempt, "gate": false}));
        list(&mut seen, "receipts")
            .push(json!({"task": task, "attempt": attempt, "at": at - 600, "stage": stage}));
    }
    stand(
        &mut seen,
        "gate-a",
        true,
        "tester",
        "waiting",
        at - 35 * MINUTE,
        "tester",
    );
    stand(
        &mut seen,
        "gate-b",
        true,
        "review",
        "running",
        at - 10 * MINUTE,
        "reviewer",
    );
    stand(
        &mut seen,
        "gate-c",
        true,
        "review",
        "refused",
        at - 9 * MINUTE,
        "Nyx",
    );
    stand(
        &mut seen,
        "stuck",
        false,
        "dependency",
        "waiting",
        at - 95 * MINUTE,
        "Nyx",
    );
    list(&mut seen, "requests")
        .push(json!({"request": "ask", "at": at - 5 * MINUTE, "answered": null}));
    let expires = at + 40 * MINUTE;
    sample(&mut seen, "anvil")["lease"] =
        json!({"term": "term 7", "expires": expires, "renewed": false});
    sample(&mut seen, "anvil")["jobs"] = json!({"build": 2, "test": 1});
    compilers(&mut seen, "anvil", 2.0);
    list(&mut seen, "machines").retain(|one| one["machine"] != "hub" && one["machine"] != "Purse");
    plan(&mut seen, at, "Astra", 70.0, 12.0);
    seen["first_parent"] = json!(["c0", "c1", "c2"]);
    seen
}

/// The board, the held text and the map of one cut say the same, under the labels the machines bear
/// at that cut; what was not measured is said to be unknown, and no private path is in any of them.
#[test]
fn a_report_shows_its_own_cut_in_text_and_picture() {
    let entries = ask("entries", json!([nowhere(), null]));
    let mut entry = named(&entries, "report");
    let at = START + MINUTE;
    let mut shown = cut(at, busy(at), &entries);
    shown["fleet"] = fleet(&[
        ("anvil", "Kiln 42"),
        ("birch", "Moss lamp (/disposable/secret/lamp)"),
        ("hub", "Quiet hub"),
        ("ferry", "Ferry"),
    ]);
    shown["alarms"] = json!([
        {"rule": "engine.hold-unrenewed", "subject": "anvil/term 7", "label": "Kiln 42 term 7", "at": at - 120}
    ]);
    let report = ask("digest", json!([shown, entry, at]));
    assert_eq!(
        (text(&report, "slot"), text(&report, "to")),
        ("2026-12-22T14:10+09:00", "Nyx")
    );
    let handle = |name: &str| text(&report["handles"], name).to_string();
    let held = [
        "Lane report 14:10 JST, cut cut-1797916200",
        "Last hour: 1 landed, 2 published",
        "Gate: tester 1 waiting; start review 1 running 1 refused",
        // The oldest wait is a blocked one, which no machine could take.
        "Narrowest: tester, oldest 35m, 1 free",
        "Waiting on: Nyx 2, oldest 1h35m; tester 2, oldest 35m; unanswered requests 1, oldest 5m",
        "Machines: 4, jobs 4 (+1 unknown) of 8, compilers 2 (+1 unknown), memory 192 GiB (+1 unknown), \
         disk 900 GiB (+1 unknown)",
        "Holds: Kiln 42 term 7 ends in 40m, not renewed",
        "Plans: Daytona 20 of 100, 0/h; Astra 70 of 100, 12/h, 2h30m left",
        "Unpublished: 2",
        "Alarms: 14:08 hold-unrenewed Kiln 42 term 7",
        &format!("More: {}", handle("board")),
    ];
    assert_eq!(text(&report, "held_text"), held.join("\n"));

    let board = &report["board"];
    assert_eq!(board["totals"]["jobs"], json!({"sum": 4, "unknown": 1}));
    assert_eq!(board["fleet"]["label"], "present");
    let kiln = &board["fleet"]["entries"][0];
    assert_eq!(
        (&kiln["machine"], &kiln["label"], &kiln["jobs"]),
        (
            &json!("anvil"),
            &json!("Kiln 42"),
            &json!({"build": 2, "test": 1})
        )
    );
    let states = |stage: &str| {
        ["waiting", "running", "refused", "unknown"]
            .map(|state| board["gate"][stage][state].clone())
    };
    assert_eq!(states("review"), [0, 1, 1, 0], "refused is not waiting");
    assert_eq!(board["stages"]["dependency"]["oldest"], "stuck-try");
    let sources = &report["source_revisions"];
    assert_eq!(
        (
            &sources["cut"],
            &sources["observations"],
            &sources["fleet"],
            &sources["roles"],
            &sources["entries"]["engine.report"]
        ),
        (
            &json!("cut-1797916200"),
            &json!(1),
            &json!(77),
            &json!(5),
            &json!(1)
        )
    );

    let words = text(&report["picture"], "words");
    for line in [
        "Machines 14:10 JST, cut cut-1797916200",
        "jobs 4 (+1 unknown) of 8",
        "disk 900 GiB (+1 unknown)",
        "Kiln 42",
        "role builder",
        "load 40% of its cores",
        "memory 64 GiB, disk 300 GiB",
        "jobs 3 of 4: build 2, test 1",
        "compilers 2",
        "hold term 7 ends in 40m, not",
        "Moss lamp [private]",
        "Quiet hub",
        "load unknown",
        "Ferry",
        "load 6.25% of its cores",
        "Agent37",
        "credit 30.5 USD",
    ] {
        assert!(words.contains(line), "{line} is on the map:\n{words}");
    }
    assert!(
        drawn(&report["picture"], &KILN_42),
        "the label stands there dot by dot"
    );
    let whole = everything(&report);
    assert!(
        !whole.contains("disposable") && !whole.contains("secret"),
        "no private path"
    );
    assert_eq!(
        ask("digest", json!([shown, entry, at])),
        report,
        "the same cut and slot, the same report"
    );

    // Room for all of it: each machine is named in the text too, and no board needs looking up.
    entry["args"]["limit"] = json!(2000);
    let whole = ask("digest", json!([shown, entry, at]));
    let lines: Vec<&str> = text(&whole, "held_text").lines().collect();
    let kiln = concat!(
        "- Kiln 42: role builder; load 40% of its cores; memory 64 GiB, disk 300 GiB; ",
        "jobs 3 of 4: build 2, test 1; compilers 2"
    );
    assert!(
        lines.contains(&kiln) && lines.contains(&"- Agent37: credit 30.5 USD"),
        "{lines:#?}"
    );
    assert!(!lines.iter().any(|line| line.starts_with("More:")));

    // An incomplete walk counts nothing, and says so; the machines were measured all the same.
    shown["observations"]["pages"][0]["more"] = json!(true);
    let part = ask("digest", json!([shown, entry, at]));
    let lines: Vec<&str> = text(&part, "held_text").lines().collect();
    assert_eq!(
        lines[1..5]
            .iter()
            .filter(|line| line.ends_with("unknown, the task walk is not complete"))
            .count(),
        4
    );
    assert!(lines.contains(&kiln), "{lines:#?}");
}

/// The narrowest stage has the oldest wait that a free machine could take, else the oldest wait at
/// all; of two alike it is the earlier stage, and with nothing waiting the report says so.
#[test]
fn the_narrowest_stage_is_where_a_free_machine_could_help() {
    let entries = ask("entries", json!([nowhere(), null]));
    let entry = named(&entries, "report");
    let three = &[("publish", 50), ("review", 9), ("build", 8)];
    let cases: [(&[(&str, u64)], bool, &str); 4] = [
        (&[], false, "no waiting"),
        (
            &[("build", 5), ("tester", 5)],
            false,
            "tester, oldest 5m, 1 free",
        ),
        (three, false, "start review, oldest 9m, 3 free"),
        (three, true, "publish, oldest 50m, 0 free"),
    ];
    for (waits, full, expected) in cases {
        let mut seen = at_work(START, 0, true);
        for (stage, minutes) in waits {
            let since = START - minutes * MINUTE;
            stand(&mut seen, stage, false, stage, "waiting", since, "someone");
        }
        if full {
            sample(&mut seen, "anvil")["jobs"] = json!({"build": 4});
            sample(&mut seen, "birch")["jobs"] = json!({"build": 2});
        }
        let report = ask("digest", json!([cut(START, seen, &entries), entry, START]));
        let line = format!("Narrowest: {expected}");
        let held = text(&report, "held_text");
        assert!(held.lines().any(|one| one == line), "{line}: {held}");
    }
}

/// The report is the policy's: its slots, its zone, its lead and the length of its text; and it is
/// its cut's: another label and other measures show in the text and in the picture alike.
#[test]
fn a_report_follows_its_policy_and_its_cut() {
    let [house, second] = [Value::Null, second_policy("Iris")]
        .map(|policy| named(&ask("entries", json!([nowhere(), policy])), "report"));
    let mut daily = house.clone();
    daily["args"] =
        json!({"interval_s": 86_400, "offset_s": 32_400, "zone": "America/New_York", "limit": 900});
    for (entry, at, slot) in [
        (&house, START + 59, "2026-12-22T13:10+09:00"),
        (&house, START + 60, "2026-12-22T14:10+09:00"),
        (&house, START + 10 * HOUR, "2026-12-22T23:10+09:00"),
        (&second, START + 60, "2026-12-22T06:05+01:00"),
        (&second, START + 26 * 60, "2026-12-22T06:35+01:00"),
        (&daily, START, "2026-12-21T09:00-05:00"),
        (&daily, START + 9 * HOUR, "2026-12-22T09:00-05:00"),
    ] {
        assert_eq!(ask("slot", json!([entry, at]))["slot"], slot, "at {at}");
    }

    let report = |at: u64, label: &str, disk: u64| {
        let mut seen = busy(at);
        sample(&mut seen, "anvil")["disk"] = json!(disk);
        let mut shown = cut(at, seen, &json!([second]));
        shown["fleet"] = fleet(&[("anvil", label)]);
        ask("digest", json!([shown, second, at]))
    };
    let (first, next) = (
        report(START, "Old name", 300),
        report(START + 30 * MINUTE, "New name", 120),
    );
    assert_eq!(
        (text(&first, "to"), text(&first, "slot")),
        ("Iris", "2026-12-22T06:05+01:00")
    );
    assert_eq!(text(&next, "slot"), "2026-12-22T06:35+01:00");
    for (report, label, other, disk, total) in [
        (
            &first,
            "Old name",
            "New name",
            "disk 300 GiB",
            "disk 900 GiB",
        ),
        (
            &next,
            "New name",
            "Old name",
            "disk 120 GiB",
            "disk 720 GiB",
        ),
    ] {
        let (held, words) = (text(report, "held_text"), text(&report["picture"], "words"));
        assert!(
            held.contains(label) && held.contains(total) && held.len() < 600,
            "{held}"
        );
        assert!(
            words.contains(label) && words.contains(disk) && words.contains(total),
            "{words}"
        );
        assert!(
            !held.contains(other) && !words.contains(other),
            "the label of its own cut alone"
        );
    }

    // More than a text holds: every hold is counted, and the board that lists them is named.
    let mut crowd = cut(START, at_work(START, 12, true), &json!([house]));
    let machines: Vec<String> = (0..40).map(|number| format!("box-{number}")).collect();
    let labels: Vec<String> = (0..40)
        .map(|number| format!("Crowded box {number}"))
        .collect();
    crowd["fleet"] = fleet(
        &machines
            .iter()
            .zip(&labels)
            .map(|(id, name)| (id.as_str(), name.as_str()))
            .collect::<Vec<_>>(),
    );
    for (machine, number) in machines.iter().zip(1..) {
        let expires = START + number * MINUTE;
        let sample = json!({
            "machine": machine, "version": 1, "at": START, "load": 1, "cores": 2,
            "lease": {"term": format!("term {number}"), "expires": expires, "renewed": number % 2 == 0}
        });
        list(&mut crowd["observations"], "machines").push(sample);
    }
    let report = ask("digest", json!([crowd, house, START]));
    let held = text(&report, "held_text");
    assert!(held.chars().count() < 900, "{held}");
    assert!(
        held.contains(
            "Holds: 40, 20 not renewed, first Crowded box 0 term 1 ends in 1m, not renewed"
        ),
        "{held}"
    );
    assert!(
        held.ends_with(&format!("More: {}", text(&report["handles"], "board"))),
        "{held}"
    );
    assert_eq!(report["board"]["holds"].as_array().unwrap().len(), 40);
    let mut short = house.clone();
    short["args"]["limit"] = json!(200);
    let least = ask("digest", json!([crowd, short, START]));
    let held = text(&least, "held_text");
    assert!(
        held.chars().count() < 200
            && held.contains("Holds: 40, 20 not renewed")
            && held.contains("More: board:"),
        "{held}"
    );
    let words = text(&report["picture"], "words");
    assert!(
        labels.iter().all(|label| words.contains(label)),
        "every machine is on the map"
    );
}

// ---------------------------------------------------------------------------------------------
// The vault: a stand-in of the pack `notes`, one room, the rules' reader and two leads
// ---------------------------------------------------------------------------------------------

const NOTES: Name = Name::new("notes");
const NOTE: Name = Name::new("notes.note");
/// Write: a counted note at the call's place; the same origin writes the same note again.
const NOTE_PUT: Name = Name::new("notes.stand_in.put");
/// Read: the typed saved read of a watch rule, each note at the call's exact place with its count.
const COUNT: Name = Name::new("notes.note.count");
const FORM: Name = Name::new("notes.stand_in.form");
const ROWS: Name = Name::new("notes.stand_in.rows");
const UNREADABLE: Name = Name::new("notes.stand_in.unreadable");

/// One row of a tick, as the lane writes it.
#[derive(Clone, Serialize, Deserialize)]
struct Note {
    rule: String,
    origin: String,
    title: String,
    text: String,
    count: i64,
}

/// One row of `notes.note.count`: the note, the version it was read at, its count, and the vault
/// time of the read in milliseconds.
#[derive(Serialize, Deserialize)]
struct Counted {
    id: Id,
    version: Id,
    count: i64,
    cut: u64,
}

fn notes() -> Declaration {
    let mut d = Declaration::new(NOTES, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let text = Shape::Entity {
        document: Some(DocumentForm::Text),
    };
    d.kinds = vec![KindDecl::new(NOTE, TABLE_ENTITY, text)];
    d.effects = vec![EffectDecl {
        name: ROWS,
        guarded: false,
    }];
    let put = VerbDecl::write(
        NOTE_PUT,
        FORM,
        FORM,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[ROWS],
    );
    d.verbs = vec![put, VerbDecl::read(COUNT, FORM, FORM)];
    d.words.error_words = vec![UNREADABLE];
    d
}

struct Notes;

impl CompiledBody for Notes {
    fn pin(&self) -> Pin {
        notes().pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(UNREADABLE, "the input does not read");
        let args = postcard::from_bytes::<ActInput>(input)
            .map_err(|_| unreadable())?
            .args;
        let memory = core.memory();
        if name == &NOTE_PUT {
            let note: Note = postcard::from_bytes(&args).map_err(|_| unreadable())?;
            let new = NewEntity {
                origin: note.origin.into_bytes(),
                place: cx.place,
                label: note.title,
                fields: BTreeMap::from([("count".to_string(), note.count.to_string())]),
                level: level::PRIVATE,
                document: Some(note.text),
                source: Source::ToolOutput,
                written_from: Vec::new(),
            };
            let writer = Writer {
                id: cx.actor.id,
                class: WriterClass::Human,
            };
            let at = WriteContext { writer, at: cx.at };
            let (EntityId(id), batch) = memory.put_entity(view, &notes().kinds[0], &at, new)?;
            return Ok(answer(&id, batch));
        }
        let filter = Filter {
            kinds: vec![NOTE],
            inside: Some(cx.place),
            written: Window::ALWAYS,
        };
        let seen = memory
            .read_rows(view, &TABLE_ENTITY, &filter, 0)
            .into_iter();
        let counted = seen
            .filter(|seen| seen.row.place == cx.place)
            .filter_map(|seen| {
                Some(Counted {
                    id: Id::from_stored(&seen.key.key)?,
                    version: seen.row.version(),
                    count: seen
                        .row
                        .read::<EntityBody>()?
                        .fields
                        .get("count")?
                        .parse()
                        .ok()?,
                    cut: cx.at.0,
                })
            });
        Ok(answer(&counted.collect::<Vec<Counted>>(), Batch::new()))
    }

    fn hook(
        &self,
        hook: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(
            UNREADABLE,
            format!("{hook} is no hook of the stand-in"),
        ))
    }
}

fn bytes(value: &impl Serialize) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

/// The input of a verb that reads its place from it.
fn framed(place: Place, args: &impl Serialize) -> ActInput {
    ActInput {
        place: Some(place),
        args: bytes(args),
        ..ActInput::default()
    }
}

fn answer(output: &impl Serialize, batch: Batch) -> Answer {
    Answer {
        output: bytes(output),
        batch,
        ..Answer::default()
    }
}

/// The place of the vault's own rows (`core_vault::log::log_place`).
fn log() -> Place {
    Place::whole_world(Id::of(Purpose::new("vault.log_place"), &[]))
}

/// A rule of the tool as the Owner's Setting holds it: it knows no fraction and no null.
fn setting_of(value: &Value) -> SettingValue {
    match value {
        Value::Bool(value) => SettingValue::Bool(*value),
        Value::Number(value) => SettingValue::Int(value.as_i64().expect("a whole number")),
        Value::String(value) => SettingValue::Text(value.clone()),
        Value::Array(parts) => SettingValue::List(parts.iter().map(setting_of).collect()),
        Value::Object(fields) => {
            let fields = fields
                .iter()
                .map(|(key, value)| (key.clone(), setting_of(value)));
            SettingValue::Map(fields.collect())
        }
        Value::Null => panic!("a Setting holds no null"),
    }
}

struct Lane {
    vault: Vault,
    place: Place,
    room: Id,
    carrier: LetIn,
    reader: LetIn,
    nyx: Id,
    iris: Id,
    /// What the last tick gave the lane to keep.
    state: Value,
    /// Every note the ticks wrote, as it was last written.
    notes: BTreeMap<Id, Note>,
}

impl Lane {
    fn open() -> Lane {
        let build = Build::default()
            .with_pack(declaration(), body())
            .with_pack(notes(), Notes);
        let mut vault = Vault::open(build);
        vault.machine.at((START - 2 * HOUR) * 1000);
        vault.install(&declaration());
        vault.install(&notes());
        vault.never_ask_for_reversible_work();
        let place = Place {
            relationship: Axis::One(Id::of(TEST, &[b"room"])),
            ..Place::whole_world(Id::of(TEST, &[b"home"]))
        };
        let made = vault.owner_frame(scope::MAKE_ROOM, framed(place, &Nothing), place);
        let room = decode(&done(made, &scope::MAKE_ROOM).0);
        let (carrier, reader) = (
            vault.let_in_agent("carrier", None),
            vault.let_in_agent("reader", None),
        );
        let (nyx, iris) = (
            vault.let_in("Nyx", None).person.0,
            vault.let_in("Iris", None).person.0,
        );
        let mut lane = Lane {
            vault,
            place,
            room,
            carrier,
            reader,
            nyx,
            iris,
            state: Value::Null,
            notes: BTreeMap::new(),
        };
        lane.agent(
            carrier,
            &[powers::WAKE_READ, powers::WAKE_TAKE, MEMORY_READ],
        );
        lane.agent(
            reader,
            &[
                powers::WATCH_SAMPLE,
                COUNT,
                MEMORY_READ,
                NOTE_PUT,
                line::SPEND,
            ],
        );
        lane.join(nyx);
        lane.join(iris);
        lane
    }

    /// An agent of the lane: its Grant at the room's place alone, named to this machine, in the room.
    fn agent(&mut self, who: LetIn, powers: &[Name]) {
        self.vault.give(
            Holder::person(who.person),
            None,
            powers,
            Reach::At(self.place),
        );
        let machine = self.vault.this_machine().id;
        let named = self
            .vault
            .owner_answer(NAME_AGENT, &(who.person, machine, None::<Id>), log());
        self.vault.done_or_confirmed(named, &NAME_AGENT);
        self.join(who.person.0);
    }

    fn join(&mut self, who: Id) {
        let add = RoomAdd {
            room: self.room,
            who,
            history: History::Full,
            role: None,
        };
        let frame = framed(self.place, &add);
        let added = self
            .vault
            .owner_frame(scope::ADD_TO_ROOM, frame, self.place);
        self.vault.done_or_confirmed(added, &scope::ADD_TO_ROOM);
    }

    /// The exact target of the lane's rules: Nyx's wake in the room.
    fn target(&self) -> Value {
        let axis = |axis: Axis| match axis {
            Axis::Whole => "*".to_string(),
            Axis::One(id) => id.to_hex(),
        };
        json!({
            "world": self.place.world.to_hex(), "facet": axis(self.place.facet),
            "relationship": axis(self.place.relationship), "project": axis(self.place.project),
            "room": self.room.to_hex(), "lead": self.nyx.to_hex(), "reader": self.reader.person.0.to_hex()
        })
    }

    /// The Owner sets the rules of the lane.
    fn install(&mut self, rules: &Value) {
        let set = self.vault.set(None, keys::WATCH_RULES, setting_of(rules));
        self.vault.done_or_confirmed(set, &setting::SET);
    }

    /// One tick of the lane at `minute`: the tool judges the cut, the reader writes its rows as notes
    /// and samples them.
    fn tick(&mut self, minute: u64, rules: &Value, show: impl Fn(&mut Value, u64)) -> Value {
        let at = START + minute * MINUTE;
        self.vault.machine.at((at * 1000).max(self.vault.now()));
        let mut seen = at_work(at, 12, true);
        show(&mut seen, at);
        let request = json!(["lane", [cut(at, seen, rules), self.state]]);
        let out = run(&tool(), &request, |asked| self.door(asked));
        let answers = out["answers"].as_array().expect("the answers of the watch");
        assert!(
            answers.iter().all(|one| one["accepted"] == json!(true)),
            "each sample is the rule's own: {answers:?}"
        );
        self.state = out["state"].clone();
        out
    }

    /// What the tool asks of a door, done in the vault as the rules' reader.
    fn door(&mut self, asked: &Value) -> Value {
        let reader = self.reader;
        if let Some(row) = asked.get("put") {
            let note: Note = serde_json::from_value(row.clone()).expect("a row of a tick");
            let id: Id = self
                .vault
                .done_by(Some(reader.key), NOTE_PUT, &note, self.place);
            self.notes.insert(id, note);
            return json!(id);
        }
        if let Some(name) = asked.get("read") {
            assert_eq!(name, COUNT.as_str());
            let (target, reader_id) = (&asked["target"], reader.person.0);
            let rows: Vec<Counted> = self.vault.done_by(Some(reader.key), COUNT, &(), self.place);
            let row = |one: &Counted| {
                json!({"id": one.id, "version": one.version, "count": one.count, "cut": one.cut,
                       "target": target, "reader": reader_id})
            };
            return rows.iter().map(row).collect();
        }
        assert_eq!(asked["call"], verbs::WATCH_SAMPLE.as_str());
        let sample: Sample = serde_json::from_value(asked["args"].clone()).expect("a sample");
        let (verb, frame) = (verbs::WATCH_SAMPLE, framed(self.place, &sample));
        let answer = self
            .vault
            .call(Some(reader.key), verb.clone(), frame, self.place);
        json!(decode::<Sampled>(&done(answer, &verb).0))
    }

    fn wake(&mut self, verb: Name, lead: Id) -> WakeLine {
        let args = WakeArgs {
            room: self.room,
            lead,
            page: None,
            expect_entry: None,
        };
        let answer = self
            .vault
            .call_signed(&self.carrier.key, verb.clone(), &args, self.place);
        decode(&done(answer, &verb).0)
    }

    /// The hits due for `lead`, which all come of `rule`.
    fn due(&mut self, lead: Id, rule: &str) -> Vec<Id> {
        let read = self.wake(verbs::WAKE_READ, lead);
        assert_eq!(
            read.line,
            format!("due now: the watch engine.{rule} came due")
        );
        read.watch_ids
    }

    fn take(&mut self, lead: Id) -> Vec<Id> {
        let taken = self.wake(verbs::WAKE_TAKE, lead);
        assert!(taken.taken, "{}", taken.line);
        taken.watch_ids
    }

    fn quiet(&mut self, lead: Id) {
        let read = self.wake(verbs::WAKE_READ, lead);
        assert_eq!(
            (read.line.as_str(), read.watch_ids.len()),
            ("nothing due", 0)
        );
    }

    /// The texts of `rule`'s notes that stand, as the vault counts them.
    fn standing(&mut self, rule: &str) -> Vec<String> {
        let reader = self.reader.key;
        let counted: Vec<Counted> = self.vault.done_by(Some(reader), COUNT, &(), self.place);
        let ours = counted
            .iter()
            .filter(|one| one.count > 0)
            .map(|one| &self.notes[&one.id]);
        ours.filter(|note| note.rule == format!("engine.{rule}"))
            .map(|note| note.text.clone())
            .collect()
    }
}

/// How many reports a tick made.
fn made(out: &Value) -> usize {
    out["reports"].as_array().expect("a list of reports").len()
}

/// The piece: the house's entries are the rules of the vault, a tick's rows make a lead's wake due,
/// and the lead takes them. A slot has one report, held through later ticks and a restart; an alarm
/// is due once a time; and under a second policy the report goes to another lead, at other slots.
#[test]
fn lane_piece() {
    let mut lane = Lane::open();
    let (nyx, iris) = (lane.nyx, lane.iris);
    let house = ask("entries", json!([lane.target(), null]));
    lane.install(&house);
    let calm = |_: &mut Value, _: u64| {};
    let low = |seen: &mut Value, _: u64| sample(seen, "birch")["disk"] = json!(12);

    // 14:09: the slot that stands is 13:10's, and none before it is caught up. 14:10: the next one.
    assert_eq!(made(&lane.tick(0, &house, calm)), 1);
    assert_eq!(lane.take(nyx).len(), 1);
    let out = lane.tick(1, &house, calm);
    assert_eq!(
        (made(&out), text(&out["reports"][0], "slot")),
        (1, "2026-12-22T14:10+09:00")
    );
    let held = text(&out["reports"][0], "held_text").to_string();
    let hit = lane.due(nyx, "report");
    assert_eq!(hit.len(), 1);

    // The same cut again, the vault and the tool started anew, and later ticks: still that report.
    assert_eq!(made(&lane.tick(1, &house, calm)), 0);
    lane.vault.reopen();
    assert_eq!(made(&lane.tick(2, &house, calm)), 0);
    assert_eq!(lane.due(nyx, "report"), hit);
    assert_eq!(lane.standing("report"), [held.clone()]);
    assert_eq!(lane.take(nyx), hit);
    assert_eq!(made(&lane.tick(3, &house, calm)), 0);
    lane.quiet(nyx);
    lane.quiet(iris);

    // An alarm is due once, again after its cooldown, and no longer once it cleared.
    lane.tick(4, &house, low);
    let first = lane.due(nyx, "disk-low");
    lane.tick(33, &house, low);
    assert_eq!((first.len(), lane.due(nyx, "disk-low")), (1, first.clone()));
    lane.tick(34, &house, low);
    let again = lane.due(nyx, "disk-low");
    assert!(
        again.len() == 1 && again != first,
        "one reason, and it is the new one"
    );
    lane.tick(35, &house, calm);
    lane.quiet(nyx);

    // The second policy: the rules of the first say nothing more, and Iris gets the report.
    let second = ask(
        "entries",
        json!([lane.target(), second_policy(&iris.to_hex())]),
    );
    lane.install(&second);
    let out = lane.tick(36, &second, calm);
    assert_eq!(text(&out["reports"][0], "slot"), "2026-12-22T06:35+01:00");
    assert_eq!(
        (lane.due(iris, "report").len(), lane.take(iris).len()),
        (1, 1)
    );
    assert_eq!(made(&lane.tick(55, &second, calm)), 0);
    lane.quiet(iris);
    let out = lane.tick(56, &second, calm);
    assert_eq!(text(&out["reports"][0], "slot"), "2026-12-22T07:05+01:00");
    assert_eq!(
        lane.standing("report"),
        [text(&out["reports"][0], "held_text")]
    );
    assert_eq!(lane.due(iris, "report").len(), 1);
    lane.quiet(nyx);
}

// ---------------------------------------------------------------------------------------------
// A plan's use, out of the real ledger
// ---------------------------------------------------------------------------------------------

/// What a plan's line is charged for one act.
struct Charge {
    request: IssuerRequest,
    call: CallId,
    person: Id,
    units: u64,
    place: Place,
    now: u64,
}

/// A port of the host to which the Gate hands itself at a tick, so that it settles metered work: it
/// reserves the one charge it is given, makes the metered call and settles it by a measured end.
struct Meter(Mutex<Option<Charge>>);

impl OutsidePort for Meter {
    fn send(&self, _: Id, _: &[u8]) -> SendOutcome {
        SendOutcome::Unknown
    }

    fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
        LookUp::CannotTell
    }

    fn observes_vault(&self) -> bool {
        true
    }

    fn reconcile_tick(&self, gate: &mut core_gate::Gate) {
        let Some(charge) = self.0.lock().expect("the meter").take() else {
            return;
        };
        let at = |ms| Times {
            recording: Moment(ms),
            authority: Moment(ms),
        };
        let (now, effect) = (at(charge.now), Id::of(TEST, &[&charge.call.0.to_stored()]));
        let note = Note {
            rule: String::new(),
            origin: effect.to_hex(),
            title: "metered work".into(),
            text: String::new(),
            count: 0,
        };
        let input = ActInput {
            args: bytes(&note),
            ..ActInput::default()
        };
        let act = CallReq {
            call: charge.call,
            verb: NOTE_PUT,
            input: input.encode(),
            presented: gate
                .present_signing_key(charge.call, now)
                .expect("the Owner's key"),
            for_whom: Some(Holder::person(charge.person)),
            place: charge.place,
        };
        let quote = Quote {
            effect,
            client: charge.request.issuer,
            person: charge.person,
            provider: "astra".into(),
            account: "house".into(),
            parents: Vec::new(),
            mode: Mode::Measured,
            quantum_ms: 1_000,
            units: charge.units,
            restrictions: Vec::new(),
            request: charge.request,
        };
        let admission = gate
            .reserve_metered(&act, &quote, now)
            .expect("the line has room");
        done(gate.call_metered(act, &quote, &admission, now), &NOTE_PUT);
        let end = End::Measured {
            evidence: Id::of(TEST, &[b"measured", &charge.call.0.to_stored()]),
            start: now.recording,
            empty: Moment(charge.now + 1),
        };
        let settled = gate.finish_metered(&admission.lease, &end, at(charge.now + 5));
        settled.expect("the measured end settles it");
    }
}

impl Lane {
    /// `units` of `line` are charged at `minute` for work done for `person`.
    fn charge(&mut self, line: LineId, unit: &Unit, person: Id, units: u64, minute: i64) {
        let now = START.checked_add_signed(minute * MINUTE as i64).unwrap() * 1000;
        self.vault.machine.at(now);
        let seen: LineSeen = self.vault.owner(line::READ, &LineArgs { line }, log());
        let call = CallId::of(&[b"metered work", &now.to_le_bytes()]);
        let hold = HoldRequest {
            line,
            amount: units,
            unit: unit.clone(),
            held_for: HeldFor::Act(call.0),
        };
        let request = IssuerRequest {
            issuer: seen.line.issuer,
            generation: 1,
            hold,
        };
        self.vault.close();
        let (
            Build {
                compiled, bodies, ..
            },
            now,
        ) = (self.vault.build.clone(), self.vault.now());
        let mut opening = Opening {
            compiled,
            bodies,
            ..self.vault.machine.opening()
        };
        let place = self.place;
        let meter = Meter(Mutex::new(Some(Charge {
            request,
            call,
            person,
            units,
            place,
            now,
        })));
        opening
            .ports
            .outside
            .insert(Name::new("host.test_meter"), Arc::new(meter));
        let mut host = proofs_host::open(opening);
        let report = host.tick(TickBudget::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        host.close();
        self.vault.machine.later(1_000);
        self.vault.reopen();
    }

    /// Every page of `line.spend` that `who` is shown of the line's one period, two entries a page.
    fn spend(&mut self, who: Option<LetIn>, line: LineId) -> Vec<Value> {
        let (mut pages, mut after) = (Vec::new(), None);
        loop {
            let ask = SpendAsk {
                line,
                from: Moment(0),
                to: Moment(u64::MAX),
                under: None,
                after: after.clone(),
                size: 2,
            };
            let page: SpendPage =
                self.vault
                    .done_by(who.map(|who| who.key), line::SPEND, &ask, self.place);
            pages.push(json!({"after": after, "entries": page.entries, "next": page.next}));
            if page.next.is_none() {
                return pages;
            }
            after = page.next;
        }
    }
}

/// The series of a plan is what its line was charged in the reader's own scope of `line.spend`, and
/// it makes the plan's alarm due; the other account's balance is made up. A read without its last
/// page is no measure.
#[test]
fn a_plans_use_comes_from_the_scoped_ledger() {
    let mut lane = Lane::open();
    let (nyx, reader, owner) = (lane.nyx, lane.reader, lane.vault.owner_person());
    let unit = Unit::new(UnitClass::ComputeSeconds, Name::new("astra.units"));
    let line = lane
        .vault
        .open_line_with_cap(owner, unit.clone(), lane.place, 1_000);
    lane.charge(line, &unit, reader.person.0, 40, -90);
    lane.charge(line, &unit, owner.0, 25, -80);
    lane.charge(line, &unit, reader.person.0, 30, -20);
    lane.vault.machine.at(START * 1000);

    let charged = |pages: &[Value]| -> u64 {
        let entries = pages
            .iter()
            .flat_map(|page| page["entries"].as_array().unwrap());
        entries
            .map(|entry| entry["charged"].as_u64().unwrap())
            .sum()
    };
    let (all, pages) = (lane.spend(None, line), lane.spend(Some(reader), line));
    assert_eq!(
        (charged(&all), charged(&pages)),
        (95, 70),
        "the Owner's work is not in the reader's scope"
    );
    assert!(pages.len() > 1, "the read has more than one page");
    let period = json!({"from": 0, "to": u64::MAX});
    let samples = |pages: &[Value]| ask("plan_samples", json!(["Astra", period, pages, START]));
    let series = samples(&pages);
    let used: Vec<_> = series
        .as_array()
        .unwrap()
        .iter()
        .map(|one| (one["at"].as_u64(), one["used"].as_u64()))
        .collect();
    assert_eq!(
        used,
        [(Some(START - HOUR), Some(40)), (Some(START), Some(70))]
    );
    assert_eq!(samples(&pages[..pages.len() - 1]), json!([]));

    let entries = ask("entries", json!([lane.target(), null]));
    let rules = json!([named(&entries, "plan-runs-out"), named(&entries, "report")]);
    lane.install(&rules);
    let out = lane.tick(0, &rules, |seen, at| {
        plan(seen, at, "Daytona", 61.0, 2.0);
        list(seen, "plans").retain(|one| one["plan"] != "Astra");
        list(seen, "plans").extend(series.as_array().unwrap().clone());
    });
    let report = text(&out["reports"][0], "held_text");
    assert!(
        report.contains("Astra 70 of 100, 30/h, 1h00m left"),
        "{report}"
    );
    assert!(report.contains("Daytona 61, 2/h"), "{report}");
    assert!(
        report.contains("Alarms: 14:09 plan-runs-out Astra"),
        "a report tells the alarms of its own cut: {report}"
    );
    assert_eq!(lane.standing("plan-runs-out"), ["slope 30, left_s 3600"]);
    let taken = lane.take(nyx);
    assert_eq!(
        taken.len(),
        2,
        "the plan's alarm and the report share one wake"
    );
}
