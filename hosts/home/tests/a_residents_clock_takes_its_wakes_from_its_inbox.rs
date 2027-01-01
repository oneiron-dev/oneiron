#![cfg(any(target_os = "linux", target_os = "macos"))]

use core_gate::tick::TickBudget;
use core_memory::{record_id, record_key};
use core_pack_api::rows::memory::TABLE_RECORD;
use host_home::linked::linked;
use host_node::clock::inbox::tick_native;
use host_node::clock::native::{Delivery, NativeHost, Outcome, Stage};
use pack_talk::kept_forms::turn_row_key;
use proofs_host::Machine;
use proofs_host::native::protected;
use proofs_host::program::{Home, Seat, read, text, with};
use proofs_host::projects::Projects;
use proofs_host::seats::{Served, id};
use proofs_host::sessions::Room;
use proofs_host::threads::reply;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

#[cfg(target_os = "linux")]
use {
    crate::kept::words as contains,
    proofs_host::{
        kit::{Company, words},
        program::{now_ms, program, script},
        seats::clock::Clock,
    },
    std::os::unix::fs::PermissionsExt,
};

const QUESTION: &str = "Ada, can you bring the seeds?";
fn inbox_grant(home: &Home, seat: &Seat) {
    home.grant_of(
        seat,
        "talk.wake.read memory.read memory.write talk.read.turn dispatch.inbox",
        json!({}),
    );
}

fn profile(home: &Home, seat: &Seat, room: &Value) -> PathBuf {
    inbox_grant(home, seat);
    let file = |name: &str, contents: Value| {
        let path = home.file(&format!("{}-{name}", text(&seat.id)));
        protected(&path, &contents.to_string());
        path
    };
    let vault = &home.status["vault"];
    let resident = file(
        "resident",
        json!({
            "vault":vault,"place":home.place,"person":seat.id,
            "definition":room,"version":1,"digest":"a".repeat(64)
        }),
    );
    let lead = json!({"vault":vault,"place":home.place,"room":room,"lead":seat.id});
    let ticket = file(
        "ticket",
        with(&lead, json!({"role":"native","entries":["run"]})),
    );
    let new = home.file(&format!("{}-work", text(&seat.id)));
    fs::create_dir(&new).unwrap();
    let settings = json!({
        "inbox":true,"seats":home.seats,"lead_key":seat.folder,"new":new,
        "entries":[{"name":"run","when":"always","args":["--model","m"]}],
        "native":{"ticket":ticket,"resident":resident}
    });
    file("profile", with(&lead, settings))
}

fn desk() -> (Served, Seat, PathBuf) {
    let home = Served::with(linked, "notes talk tasks dispatch room timers");
    home.never_ask();
    let a = home.seat("Ada");
    home.member(&a);
    let room = home.room(&[&a]);
    home.wake_limits(1, 60);
    home.wakes("resumed");
    let path = profile(&home, &a, &room);
    (home, a, path)
}

fn tick(path: &Path, machine: &Machine) -> Vec<Value> {
    let mut turns = Vec::new();
    let mut start = |d: Delivery| {
        assert!(d.permission.is_live());
        turns.push(serde_json::from_str(&d.task).unwrap());
        Outcome::Success
    };
    tick_native(path, machine.folder(), &mut NativeHost::new(&mut start)).unwrap();
    turns
}

fn event(home: &Home, seat: &Seat, line: &str, job: Option<u8>) -> Value {
    let row = home.by(
        seat,
        "memory.put_record",
        json!({
            "kind":"memory.record", "text":line, "fields":{}, "source":"Observed",
            "level":0, "written_from":[], "origin":[],
        }),
    );
    let wake = json!({
        "agent":seat.id, "cause":{"kind":"memory.record", "row":row},
        "class":null, "line":null, "from":null, "job":job,
    });
    home.by(seat, "dispatch.wake", wake)["wake"].take()
}

#[track_caller]
fn only(items: Vec<Value>) -> Value {
    let [one]: [_; 1] = items.try_into().expect("exactly one");
    one
}

#[track_caller]
fn cause(path: &Path, machine: &Machine) -> Value {
    let batch = only(tick(path, machine));
    let Value::Array(wakes) = batch else {
        panic!("missing wake batch")
    };
    only(wakes)
}

fn mark(home: &Home, seat: &Seat, kind: &str, key: &str) -> Value {
    let origin = format!("clock.inbox.{kind}:{}:{key}", text(&seat.id));
    let key = record_key(record_id(&TABLE_RECORD, origin.as_bytes()));
    home.owner("memory.read_row", json!(key))
}

fn taken(home: &Home, seat: &Seat, wake: &Value) -> bool {
    !mark(home, seat, "take", text(wake)).is_null()
}

fn owner(home: &Home, seat: &Seat, kind: &str, n: u32) -> Value {
    mark(home, seat, kind, &n.to_string())["row"]["body"]["text"].take()
}

fn wake_turn(home: &Home, room: &Room, seat: &Seat, turn: &Value) -> Value {
    let row = turn_row_key(read(&room.id), read(turn));
    let wake = json!({
        "agent":seat.id,"cause":{"kind":"memory.turn","row":row},
        "class":null,"line":null,"from":null,"job":null
    });
    home.owner_at(&room.place, "dispatch.wake", wake)["wake"].take()
}

fn named(home: &Home, room: &Room, thread: &Value, seat: &Seat, line: &str) -> (Value, Value) {
    let mut post = reply(room, thread, line);
    post["placing"]["addressed"] = json!([{"Person":seat.id}]);
    let turn = home.owner_at(&room.place, "talk.turn.post", post)["turn"].take();
    let wake = wake_turn(home, room, seat, &turn);
    (turn, wake)
}

#[test]
fn a_resident_named_in_another_projects_room_starts_one_turn_with_that_thread() {
    let home = Projects::with(&["talk", "tasks", "dispatch"]);
    let [a, b] = ["Ada", "Ben"].map(|name| home.stand_in(name));
    home.member(&a);
    home.member(&b);
    let own = home.starts("house", "build", &a, &[&home.root()]);
    let other = home.starts("garden", "sow", &b, &[&home.root()]);
    home.enters(&own.room, &a);
    home.enters(&other.room, &a);
    home.enters(&other.room, &b);
    home.wake_limits(1, 60);
    home.wakes("resumed");
    let pa = profile(&home, &a, &own.room);
    let pb = profile(&home, &b, &other.room);
    home.says(&home.device, &other, "talk.turn.post", "the beds", &[]);
    let room = Room {
        id: other.room,
        place: other.place,
    };
    let read_room = json!({"room":room.id, "after":null, "rows":1});
    let thread = home.owner_at(&room.place, "talk.read.room", read_room)["head"].take();
    assert!(thread.is_string());
    let (turn, _) = named(&home, &room, &thread, &a, QUESTION);
    let cause = cause(&pa, &home.machine);
    assert_eq!(cause["room"], room.id);
    assert_eq!(cause["place"], room.place);
    assert_eq!(cause["turn"], turn);
    assert_eq!(cause["thread"], thread);
    assert!(tick(&pb, &home.machine).is_empty());
    assert!(tick(&pa, &home.machine).is_empty());
}

#[test]
fn a_clock_stopped_between_take_and_start_starts_one_turn_in_all() {
    let (home, a, path) = desk();
    let wake = event(&home, &a, "a knock", None);
    let stop = Arc::new(AtomicBool::new(false));
    let mut prove = |stage, _: &host_node::clock::native::NativeBinding| {
        if stage == Stage::BeforeRelease {
            assert!(taken(&home, &a, &wake));
            stop.store(true, Ordering::Release);
        }
        true
    };
    let mut no_turn = |_| panic!("stopped before release");
    let mut host = NativeHost::with_stop(&mut no_turn, stop.clone()).with_proof(&mut prove);
    tick_native(&path, home.machine.folder(), &mut host).unwrap();
    assert!(stop.load(Ordering::Acquire));
    let other = Machine::beside(&home.machine);
    assert!(tick(&path, &other).is_empty());
    let turn = cause(&path, &home.machine);
    assert_eq!(turn["wake"], wake);
    assert!(tick(&path, &home.machine).is_empty());
    assert!(tick(&path, &other).is_empty());
}

#[test]
fn an_ask_in_its_own_room_arrives_through_dispatch() {
    let (mut home, a, path) = desk();
    let room = Room {
        id: json!(host_node::clock::read_profile(&path).unwrap().room),
        place: home.place.clone(),
    };
    let post = home.tells(&room, &a, "Will you bring the seeds?");
    home.machine.later(100);
    home.stop().tick(TickBudget::default());
    home.serve();
    let turn = cause(&path, &home.machine);
    assert_eq!(turn["room"], room.id);
    assert_eq!(turn["turn"], post);
}

#[test]
fn a_timer_of_its_own_starts_a_turn() {
    let (mut home, a, path) = desk();
    let at = home.machine.now() + 1_000;
    let args = json!({"words":"water the beds", "when":{"At":at}});
    let timer = home.by(&a, "timers.arm", args)["timer"].take();
    assert!(tick(&path, &home.machine).is_empty());
    home.machine.at(at);
    home.stop().tick(TickBudget::default());
    home.serve();
    let turn = cause(&path, &home.machine);
    assert_eq!(turn["timer"], timer);
    assert_eq!(turn["cause"]["kind"], "timers.occurrence");
}

#[test]
fn a_kept_jobs_end_starts_a_turn() {
    let (home, a, path) = desk();
    let job_id = 3;
    let wake = event(&home, &a, "the job ended", Some(job_id));
    let turn = cause(&path, &home.machine);
    assert_eq!(turn["wake"], wake);
    assert_eq!(turn["job"], job_id);
    assert!(tick(&path, &home.machine).is_empty());
}

#[test]
fn two_wakes_during_a_turn_come_together_oldest_first_and_once() {
    let (home, a, path) = desk();
    let first = event(&home, &a, "begin", None);
    let mut expected = Vec::new();
    let mut while_running = |d: Delivery| {
        let causes: Value = serde_json::from_str(&d.task).unwrap();
        assert_eq!(causes[0]["wake"], first);
        for words in ["one", "two"] {
            home.machine.later(1_000);
            expected.push(event(&home, &a, words, None));
        }
        assert!(tick(&path, &Machine::beside(&home.machine)).is_empty());
        assert!(expected.iter().all(|w| !taken(&home, &a, w)));
        Outcome::Success
    };
    tick_native(
        &path,
        home.machine.folder(),
        &mut NativeHost::new(&mut while_running),
    )
    .unwrap();
    assert_eq!(expected.len(), 2);
    let turns = only(tick(&path, &home.machine));
    let batch = turns.as_array().unwrap();
    let given: Vec<_> = batch.iter().map(|w| w["wake"].clone()).collect();
    assert_eq!(given, expected);
    assert!(tick(&path, &home.machine).is_empty());
}

#[test]
fn a_paused_resident_starts_nothing_and_keeps_its_wakes() {
    let (home, a, path) = desk();
    home.machine.later(1);
    home.wakes("paused");
    let wake = event(&home, &a, "waiting", None);
    assert!(tick(&path, &home.machine).is_empty());
    assert!(!taken(&home, &a, &wake));
    home.machine.later(1);
    home.wakes("resumed");
    let turn = cause(&path, &home.machine);
    assert_eq!(turn["wake"], wake);
    assert!(taken(&home, &a, &wake));
}

#[test]
fn a_stop_after_start_before_release_still_runs_the_taken_batch_once() {
    let (home, a, path) = desk();
    home.wake_limits(60, 2);
    let wake1 = event(&home, &a, "a knock", None);
    let mut no_turn = |_| panic!("stopped after start before release");
    let mut host = NativeHost::new(&mut no_turn).with_release_budget(Duration::ZERO);
    tick_native(&path, home.machine.folder(), &mut host).unwrap();

    let one_event = |kind| only(home.clock_events_in(home.machine.folder(), kind));
    let session = one_event("start")["session"].take();
    let end = one_event("end");
    assert_eq!(end["outcome"], "stopped-before-run");
    assert_eq!(end["session"], session);
    assert!(session.is_string() && taken(&home, &a, &wake1));
    assert_eq!(owner(&home, &a, "turn", 1), session);
    assert_eq!(owner(&home, &a, "end", 1), Value::Null);

    let other = Machine::beside(&home.machine);
    assert!(tick(&path, &other).is_empty());
    assert_eq!(cause(&path, &home.machine)["wake"], wake1);
    let retry = one_event("retry");
    assert_eq!(retry["of"], session);
    assert_ne!(retry["session"], session);
    assert_eq!(owner(&home, &a, "end", 1), session);
    assert!(tick(&path, &home.machine).is_empty());
    assert!(tick(&path, &other).is_empty());

    home.machine.later(61_000);
    let wake2 = event(&home, &a, "second knock", None);
    assert_eq!(cause(&path, &home.machine)["wake"], wake2);
    assert!(owner(&home, &a, "end", 2).is_string());
    assert!(tick(&path, &home.machine).is_empty());
}

#[test]
fn an_unreadable_wake_is_skipped_without_starving_later_wakes() {
    let (home, a, path) = desk();
    let b = home.seat("Ben");
    home.member(&b);
    let place = with(&home.place, json!({"relationship":{"One":id("ben-room")}}));
    let room = home.room_at(&place, &[&b]);
    let secret = home.says_in(&room, None, "Ben only").turn;
    let unreadable = wake_turn(&home, &room, &a, &secret);
    for msg in ["readable one", "readable two"] {
        let wake = event(&home, &a, msg, None);
        assert_eq!(cause(&path, &home.machine)["wake"], wake);
        assert!(!taken(&home, &a, &unreadable));
        assert!(taken(&home, &a, &wake));
        assert!(tick(&path, &home.machine).is_empty());
        home.machine.later(2_000);
    }
}

#[test]
fn a_retired_or_unreadable_bound_definition_takes_nothing_without_exiting() {
    let (home, a, path) = desk();
    let mut raw: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    raw["definition"] = json!(id("missing-definition"));
    protected(&path, &raw.to_string());

    let wake = event(&home, &a, "waiting on retired def", None);
    assert!(tick(&path, &home.machine).is_empty());
    assert!(tick(&path, &home.machine).is_empty());
    assert!(!taken(&home, &a, &wake));
    assert!(
        home.clock_events_in(home.machine.folder(), "intent")
            .is_empty(),
        "unreadable definition must write no intent"
    );

    raw.as_object_mut().unwrap().remove("definition");
    protected(&path, &raw.to_string());
    let turn = cause(&path, &home.machine);
    assert_eq!(turn["wake"], wake);
    assert!(taken(&home, &a, &wake));
}

#[cfg(target_os = "linux")]
fn garden(protocol: &str, harness: &str) -> (Company, Room, Value, PathBuf) {
    let home = Company::new();
    home.install("tasks");
    home.install("dispatch");
    home.boxed_kit("unknown");
    inbox_grant(&home, &home.lead);
    home.wake_limits(1, 60);
    home.wakes("resumed");
    let place = with(&home.place, json!({"relationship":{"One":id("garden")}}));
    let room = home.room_at(&place, &[&home.lead]);
    let thread = home.says_in(&room, None, "the beds").turn;
    let profile = json!({
        "vault":home.status["vault"],"place":home.place,"room":home.room,
        "inbox":true,"lead":home.lead.id,"seats":home.seats,"lead_key":home.lead.folder,
        "new":home.new,"program":home.program,"harness_protocol":protocol,
        "harness":script(home.machine.folder(),"harness",harness),"resume":"fixed-session",
        "entries":[{"name":"run","when":"always","args":["--model","m"]}]
    });
    let path = home.private("inbox", &profile.to_string());
    (home, room, thread, path)
}

#[cfg(target_os = "linux")]
fn kept(home: &Company, room: &Room, thread: &Value, end: &Value) -> String {
    assert_eq!(end["outcome"], "complete", "{end}");
    let args = json!({"room":room.id,"turn":end["turn"]});
    let turn = home.owner_at(&room.place, "talk.read.turn", args)["turn"].take();
    assert_eq!(turn["row"]["author"], home.lead.id);
    assert_eq!(&turn["row"]["thread"], thread);
    let words = words(&turn);
    assert!(words.contains("Here are the seeds."));
    words
}

#[cfg(target_os = "linux")]
#[test]
fn both_hooks_resume_the_fixed_session_and_answer_the_shown_thread() {
    let boxed = r#"#!/bin/sh
set -eu
cat >/dev/null
[ "$*" = "-p m --resume fixed-session" ]
echo 'Here are the seeds.' > DECISION.md
echo '{"status":"SUCCESS"}'
"#;
    let claude = r#"#!/bin/sh
set -eu
cat >/dev/null
[ "$*" = "-p --resume fixed-session --model m" ]
echo 'Here are the seeds.'
"#;
    for (protocol, harness) in [("antigravity", boxed), ("claude-code", claude)] {
        let (home, room, thread, path) = garden(protocol, harness);
        let (turn, _) = named(&home, &room, &thread, &home.lead, QUESTION);
        let mut clock = Clock::start(&home, &path);
        let end = clock.until(protocol, || home.clock_taken_ends().pop());
        clock.stop();
        assert!(kept(&home, &room, &thread, &end).contains(text(&turn)));
    }
}

#[cfg(target_os = "linux")]
#[test]
fn an_inbox_boxed_refusal_holds_the_batch_until_reset_and_runs_it_once() {
    let boxed = r#"#!/usr/bin/python3 -I
import json, pathlib, sys, time
sys.stdin.read()
assert sys.argv[1:] == ["-p", "m", "--resume", "fixed-session"], sys.argv
if pathlib.Path("plan").read_text().strip() == "refuse":
    print(json.dumps({"status": "rate_limited", "resets_at": [int(time.time()) + 6]}))
    sys.exit(1)
pathlib.Path("DECISION.md").write_text("Here are the seeds.\n")
print(json.dumps({"status": "SUCCESS"}))
"#;

    let (home, room, thread, path) = garden("antigravity", boxed);
    let ask = |line| named(&home, &room, &thread, &home.lead, line);
    let mark = |kind, n| owner(&home, &home.lead, kind, n);
    let (turn1, wake1) = ask("Ada, bring the seeds?");
    fs::write(home.new.join("plan"), "refuse").unwrap();
    let mut clock = Clock::start(&home, &path);
    let refused = clock.until("refused end", || {
        home.clock_taken_ends()
            .into_iter()
            .find(|e| e["outcome"] == "refused")
    });
    let first = text(&refused["session"]);
    let reset_ms = refused["reset_ms"].as_u64().unwrap();
    assert!(taken(&home, &home.lead, &wake1));
    assert_eq!(mark("turn", 1), first);
    assert_eq!(mark("end", 1), Value::Null);

    fs::write(home.new.join("plan"), "succeed").unwrap();
    let (turn2, wake2) = ask("Ada, water the beds?");
    assert!(
        now_ms() < reset_ms,
        "wake 2 must precede reset at {reset_ms}"
    );
    clock.until("before reset", || {
        (now_ms() + 300 >= reset_ms).then_some(())
    });
    assert_eq!(home.clock_events("start").len(), 1);
    assert_eq!(home.clock_taken_ends().len(), 1);
    assert!(!taken(&home, &home.lead, &wake2));
    assert_eq!(mark("end", 1), Value::Null);

    let ends = clock.until("retry and turn 2 complete", || {
        let ends = home.clock_taken_ends();
        (ends.len() >= 3).then_some(ends)
    });
    clock.stop();
    assert_eq!(ends.len(), 3, "{ends:?}");
    assert_eq!(ends[0]["outcome"], "refused");
    assert_eq!(ends[0]["session"], first);
    let retry = only(home.clock_events("retry"));
    assert_eq!(retry["of"], first);
    assert_eq!(retry["takes"], 1);
    assert_eq!(retry["session"], ends[1]["session"]);
    assert!(text(&retry["session"]).starts_with("inbox-"));
    assert!(retry["wall_ms"].as_u64().unwrap() >= reset_ms);
    assert_eq!(mark("turn", 1), first);
    assert_eq!(mark("end", 1), first);
    assert!(mark("end", 2).is_string());

    let starts = home.clock_events("start");
    assert_eq!(starts.len(), 3, "{starts:?}");
    assert_eq!(starts[0]["takes"], 1);
    for (i, own, other) in [(1, &turn1, &turn2), (2, &turn2, &turn1)] {
        let words = kept(&home, &room, &thread, &ends[i]);
        let asked = words.lines().find(|l| l.starts_with("asked: ")).unwrap();
        assert_eq!(starts[i]["takes"], i);
        for line in [text(&starts[i]["reason"]), asked] {
            contains(line, &[text(own)], &[text(other)]);
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_door_outage_does_not_end_the_inbox_clock_and_later_wakes_still_run() {
    let mut home = Served::with(linked, "notes talk tasks dispatch");
    home.never_ask();
    let a = home.seat("Ada");
    home.member(&a);
    let room = home.room(&[&a]);
    inbox_grant(&home, &a);
    home.wake_limits(1, 60);
    home.wakes("resumed");

    let new = home.file("ada-outage-new");
    for dir in [home.file("home"), new.clone()] {
        fs::create_dir_all(&dir).unwrap();
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let bin = program().canonicalize().unwrap();
    let server = json!({
        "command":bin,"args":["--as",a.folder,"mcp"],
        "env":{"ONEIRON_DOOR":home.seats,"ONEIRON_PLACE":home.place.to_string(),
               "ONEIRON_ROOM":room,"ONEIRON_HARNESS":"claude-code","ONEIRON_MODEL":"unknown"}
    });
    let config = json!({"mcpServers":{"oneiron":server}});
    fs::write(new.join(".mcp.json"), config.to_string()).unwrap();
    let body = "#!/bin/sh\nset -eu\ncat >/dev/null\necho 'Heard.'\n";
    let profile = json!({
        "vault":home.status["vault"],"place":home.place,"room":room,
        "inbox":true,"lead":a.id,"seats":home.seats,"lead_key":a.folder,
        "new":new,"program":bin,"harness_protocol":"claude-code",
        "harness":script(home.machine.folder(),"outage-claude",body),"resume":"fixed-session",
        "entries":[{"name":"run","when":"always","args":["--model","m"]}]
    });
    let path = home.file("outage-inbox-profile");
    protected(&path, &profile.to_string());
    let wake1 = event(&home, &a, "before outage", None);
    let mut clock = Clock::start(&home, &path);
    for done in 1..=2 {
        let wake = if done == 1 {
            wake1.clone()
        } else {
            home.stop();
            clock.idles();
            home.serve();
            home.machine.later(2_000);
            event(&home, &a, "after outage", None)
        };
        let ends = clock.until("completed turn", || {
            let ends = home.clock_taken_ends();
            (ends.len() >= done).then_some(ends)
        });
        assert_eq!(ends.len(), done);
        assert_eq!(ends[done - 1]["outcome"], "complete");
        assert!(taken(&home, &a, &wake));
    }
    clock.stop();
}
