//! The lane's watch and report, `hosts/node/lane/day_report.py`: an entry is raised at its threshold and no sooner,
//! once in its cooldown; what was not measured is unknown; and a slot's report says what its own cut shows.
use proofs_host::stage::Stage;
use serde_json::{Value, json};

/// 2026-12-22 14:09:00 in Tokyo: a minute before a slot of the house's report.
const START: u64 = 1_797_916_140;

struct Watch {
    tool: Stage,
}

impl Watch {
    fn ask(&mut self, function: &str, args: Value) -> Result<Value, String> {
        self.tool.ask("day_report", function, args)
    }

    /// The house's entries under an Owner's changes.
    fn entries(&mut self, rules: Value) -> Result<Vec<Value>, String> {
        let target = json!({"world": "w", "facet": "*", "relationship": "r", "project": "*", "room": "o", "lead": "Nyx", "reader": "reader"});
        let entries = self.ask("entries", json!([target, {"rules": rules}]))?;
        Ok(entries.as_array().unwrap().clone())
    }

    /// The minutes in which an entry is raised, or its report made, over a replay of cuts, a minute each: `shows` gives each its cut.
    fn raised(
        &mut self,
        entry: &Value,
        minutes: &[u64],
        shows: impl Fn(&mut Value, u64),
    ) -> Vec<u64> {
        let (mut state, mut raised) = (Value::Null, vec![]);
        for minute in minutes {
            let at = START + minute * 60;
            let mut seen = at_work(at);
            shows(&mut seen, *minute);
            let cut = cut(at, seen, &json!([entry]));
            let mut told = self.ask("tick", json!([cut, state])).unwrap();
            state = told["state"].take();
            let mut alarms = state["raised"].as_array().unwrap().iter();
            if told["reports"] != json!([]) || alarms.any(|one| one["at"] == at) {
                raised.push(*minute);
            }
        }
        raised
    }
}

fn watch() -> Watch {
    Watch {
        tool: Stage::at("hosts/node/lane"),
    }
}

fn named(entries: &[Value], name: &str) -> Value {
    entries
        .iter()
        .find(|entry| entry["rule"] == format!("engine.{name}"))
        .unwrap()
        .clone()
}

fn task(name: &str, stage: &str, state: &str, since: u64, who: &str) -> [Value; 2] {
    let attempt = format!("{name}-try");
    [
        json!({"task": name, "attempt": attempt, "gate": name == "gate"}),
        json!({"task": name, "attempt": attempt, "version": 1, "stage": stage, "state": state, "since": since, "who": who}),
    ]
}

fn put(seen: &mut Value, tasks: &[[Value; 2]]) {
    for [task, stands] in tasks {
        seen["pages"][0]["tasks"]
            .as_array_mut()
            .unwrap()
            .push(task.clone());
        seen["stages"].as_array_mut().unwrap().push(stands.clone());
    }
}

/// A place at work in which no entry of the house matches.
fn at_work(at: u64) -> Value {
    let box_ = |name: &str, load: f64, cores: u32, disk: u32, jobs: Value| json!({"machine": name, "version": 1, "at": at, "load": load, "cores": cores, "memory": 64, "disk": disk, "jobs": jobs, "compilers": []});
    let plan = |at: u64| json!({"plan": "Astra", "period": "2026-12", "version": 1, "at": at, "used": 20.0});
    let mut seen = json!({"place": "p", "version": 1, "end_version": 1, "max_age": 120, "tries": [], "stages": [], "handins": [], "receipts": [], "requests": [],
        "pages": [{"version": 1, "after": null, "next": null, "more": false, "unreadable": 0, "tasks": []}], "first_parent": ["c0"], "published": "c0",
        "machines": [box_("hub", 1.0, 64, 500, json!({})), box_("anvil", 6.4, 16, 300, json!({"build": 1})), box_("birch", 1.6, 16, 200, json!({"test": 1})), {"machine": "Agent37", "version": 1, "at": at, "credit": 30.5}],
        "plans": [plan(at - 3600), plan(at)]});
    let ready: Vec<_> = (0..12)
        .map(|n| {
            task(
                &format!("ready-{n}"),
                "tester",
                "waiting",
                at - 60,
                "tester",
            )
        })
        .collect();
    put(&mut seen, &ready);
    let running = [("sketch", "design"), ("trial", "tester")];
    put(
        &mut seen,
        &running.map(|(name, stage)| task(name, stage, "running", at - 60, stage)),
    );
    seen
}

fn cut(at: u64, seen: Value, entries: &Value) -> Value {
    let places = json!({"hub": {"role": "coordinator", "serves": ["design"], "slots": 1}, "anvil": {"role": "builder", "serves": ["build", "review"], "slots": 4}, "birch": {"role": "builder", "serves": ["build", "tester"], "slots": 2}});
    let card = |machine: &str, name: &str| json!({"kind": "machine", "machine": machine, "name": name, "class": "box", "home": false, "device": null});
    let fleet = [
        card("hub", "Quiet hub"),
        card("anvil", "Kiln 42"),
        card("birch", "Moss lamp (/disposable/lamp)"),
    ];
    json!({"id": format!("cut-{at}"), "at": at, "place": "p", "observations": seen, "entries": entries, "places": places, "versions": {"roles": 5}, "fleet": {"label": "present", "freshness_ms": 77, "entries": fleet}})
}

/// Each case: the entry, where its value stands in what a cut shows, the last value it is quiet at, the first it is
/// raised at, and how many minutes that must hold.
#[test]
fn each_entry_is_due_at_its_threshold_and_no_sooner() {
    let mut watch = watch();
    let entries = watch.entries(json!({})).unwrap();
    let cases = json!({"of": [
        ["load-uneven", "/machines/1/load", 13.6, 13.7, 5],
        ["coordinator-compiles", "/machines/0/compilers", [], ["rustc"], 0],
        ["coordinator-loaded", "/machines/0/load", 14.0, 14.5, 5],
        ["disk-low", "/machines/2/disk", 40.0, 39.5, 0],
        ["wallet-low", "/machines/3/credit", 5.0, 4.99, 0],
        ["plan-runs-out", "/plans/1/used", 39.9, 40.0, 0],
        ["refs-behind", "/first_parent", ["c0", "c1", "c2", "c3", "c4", "c5"], ["c0", "c1", "c2", "c3", "c4", "c5", "c6"], 30],
        ["hold-unrenewed", "/machines/1/lease", {"term": "7", "expires": 1e10, "renewed": false}, {"term": "7", "expires": START, "renewed": false}, 0],
        ["request-unanswered", "/requests", [{"request": "ask", "at": START, "answered": null}], [{"request": "ask", "at": START - 3000, "answered": null}], 0],
    ]});
    for case in cases["of"].as_array().unwrap() {
        let entry = named(&entries, case[0].as_str().unwrap());
        let hold = case[4].as_u64().unwrap();
        for (value, expected) in [(&case[2], vec![]), (&case[3], vec![1 + hold])] {
            let minutes: Vec<u64> = (0..hold + 3).collect();
            let raised = watch.raised(&entry, &minutes, |seen, minute| {
                let (parent, field) = case[1].as_str().unwrap().rsplit_once('/').unwrap();
                let parent = seen.pointer_mut(parent).unwrap();
                if minute > 0 {
                    match parent {
                        Value::Array(list) => list[field.parse::<usize>().unwrap()] = value.clone(),
                        object => object[field] = value.clone(),
                    }
                }
            });
            assert_eq!(raised, expected, "{case}");
        }
    }
    // Stages and claims are aged from when they began; a wait of somebody else's is not the lead's.
    let old = START - 7300;
    for (name, tasks, expected) in [
        (
            "stage-stale",
            [task("old", "review", "running", old, "reviewer")],
            vec![1],
        ),
        (
            "gate-stale",
            [task("plain", "review", "running", START - 2800, "reviewer")],
            vec![],
        ),
        (
            "gate-stale",
            [task("gate", "review", "running", START - 2800, "reviewer")],
            vec![1],
        ),
        (
            "response-owed",
            [task("letter", "review", "waiting", old, "Iris")],
            vec![],
        ),
        (
            "response-owed",
            [task("letter", "review", "waiting", old, "Nyx")],
            vec![1],
        ),
        (
            "queue-stalled",
            [task("queued", "build", "waiting", START, "builder")],
            vec![11],
        ),
    ] {
        let minutes: Vec<u64> = (0..13).collect();
        let raised = watch.raised(&named(&entries, name), &minutes, |seen, minute| {
            if minute > 0 {
                put(seen, &tasks)
            }
        });
        assert_eq!(raised, expected, "{name}");
    }
}

/// An alarm that stands is said again once its cooldown is over; one that clears and comes back sooner is not; and an
/// unknown value neither ends it nor counts as held.
#[test]
fn an_alarm_is_said_once_in_its_cooldown() {
    let mut watch = watch();
    let entries = watch.entries(json!({})).unwrap();
    let all: Vec<u64> = (0..=31).collect();
    let low = |seen: &mut Value, when: bool| {
        if when {
            seen["machines"][2]["disk"] = json!(39)
        }
    };
    assert_eq!(
        watch.raised(&named(&entries, "disk-low"), &all, |seen, minute| low(
            seen,
            minute != 3
        )),
        [0, 30]
    );
    assert_eq!(
        watch.raised(
            &named(&entries, "disk-low"),
            &[0, 1, 2],
            |seen, _| seen["machines"][2]["disk"] = Value::Null
        ),
        [0; 0]
    );
    let loaded = |unknown: u64| {
        move |seen: &mut Value, minute: u64| {
            seen["machines"][0]["load"] = if minute == unknown {
                Value::Null
            } else {
                json!(15)
            }
        }
    };
    let entry = named(&entries, "coordinator-loaded");
    assert_eq!(watch.raised(&entry, &all[..12], loaded(99)), [5]);
    assert_eq!(watch.raised(&entry, &all[..12], loaded(3)), [9]);
    assert_eq!(
        watch.raised(&entry, &[0, 1, 2, 8, 9], loaded(99)),
        [0; 0],
        "a gap in the samples is not held"
    );
}

/// A policy that does not read is told when the entries are made; an entry that is switched off is not made.
#[test]
fn a_policy_is_read_when_the_entries_are_made() {
    let mut watch = watch();
    for (rules, why) in [
        (
            json!({"report-card": {}}),
            "the house has no entry report-card",
        ),
        (
            json!({"disk-low": {"colour": 1}}),
            "the entry disk-low has no colour",
        ),
        (
            json!({"disk-low": {"when": {"all": [["age_s", ">", 1]]}}}),
            "the entry disk-low has no predicate that reads",
        ),
        (
            json!({"report": {"args": {"interval_s": 30}}}),
            "the entry report has slots",
        ),
        (
            json!({"report": {"args": {"limit": 100}}}),
            "the entry report leaves less than 200",
        ),
    ] {
        let said = watch.entries(rules).unwrap_err();
        assert!(said.starts_with(why), "{said}");
    }
    let all = watch.entries(json!({})).unwrap();
    let off = watch.entries(json!({"disk-low": {"enabled": false}, "wallet-low": {"when": {"all": [["usd", "<", 99]]}}})).unwrap();
    assert!(
        off.len() + 1 == all.len() && off.iter().all(|entry| entry["rule"] != "engine.disk-low")
    );
    assert_eq!(
        watch.raised(&named(&off, "wallet-low"), &[0], |_, _| ()),
        [0]
    );
}

#[test]
fn a_report_shows_its_own_cut_in_text_and_picture() {
    let mut watch = watch();
    let entries = watch
        .entries(json!({"report": {"args": {"limit": 2000}}}))
        .unwrap();
    let report = named(&entries, "report");
    let at = START + 60;
    assert_eq!(
        watch.raised(&report, &[0, 1, 2, 60, 61], |_, _| ()),
        [0, 1, 61],
        "once a slot"
    );
    let mut seen = at_work(at);
    put(
        &mut seen,
        &[task("gate", "review", "refused", at - 600, "Nyx")],
    );
    seen["machines"][0]["jobs"] = Value::Null;
    seen["machines"][1]["lease"] =
        json!({"term": "term 7", "expires": at + 2400, "renewed": false});
    let mut shown = cut(at, seen, &json!(entries));
    shown["alarms"] = json!([{"rule": "engine.disk-low", "subject": "anvil", "label": "Kiln 42", "at": at - 120}]);
    let slot = watch.ask("civil_slot", json!([report, at])).unwrap();
    let mut digest = |shown: &Value, limit: u32| {
        let mut slot = slot.clone();
        slot["limit"] = json!(limit);
        watch.ask("digest", json!([shown, slot])).unwrap()
    };
    let whole = digest(&shown, 2000);
    assert_eq!(
        (&whole["slot"], &whole["to"]),
        (&json!("2026-12-22T14:10+09:00"), &json!("Nyx"))
    );
    let words = whole["held_text"].as_str().unwrap();
    for line in [
        "Lane report 14:10 JST, cut cut-1797916200",
        "Gate: start review 1 refused",
        "Waiting on: Nyx 1, oldest 10m; tester 12, oldest 1m",
        "Holds: Kiln 42 term 7 ends in 40m, not renewed",
        "Machines: 3, jobs 2 (+1 unknown) of 7, compilers 0, memory 192 GiB, disk 1000 GiB",
        "- Agent37: credit 30.5 USD",
        "Alarms: 14:08 disk-low Kiln 42",
    ] {
        assert!(words.lines().any(|said| said == line), "{line}\n{words}");
    }
    assert!(
        !whole.to_string().contains("disposable") && words.contains("Moss lamp"),
        "no private path"
    );
    assert!(whole["machine_map"]["png"].as_u64().unwrap() > 1000);

    // Cut to its length it counts what it leaves out, and names the board that has it all.
    let short = digest(&shown, 300);
    let words = short["held_text"].as_str().unwrap();
    assert!(
        words.len() < 300
            && words.contains("Holds: 1")
            && words.contains(short["handles"]["board"].as_str().unwrap()),
        "{words}"
    );
    shown["observations"]["pages"][0]["more"] = json!(true);
    let part = digest(&shown, 2000);
    assert!(
        part["held_text"]
            .as_str()
            .unwrap()
            .contains("Gate: unknown, the task walk is not complete")
    );
}
