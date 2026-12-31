//! Observe native release and the hooks' completed turns. The door, keys, inbox,
//! take records, journal, permission and step watcher are the running ones.

#![cfg(target_os = "linux")]

use core_gate::tick::TickBudget;
use core_memory::{record_id, record_key};
use core_pack_api::rows::memory::TABLE_RECORD;
use host_home::linked::linked;
use host_node::clock::inbox::tick_native;
use host_node::clock::native::{Delivery, NativeHost, Outcome, Stage};
use pack_talk::kept_forms::turn_row_key;
use proofs_host::Machine;
use proofs_host::kit::{Company, words};
use proofs_host::native::protected;
use proofs_host::program::{Home, Seat, now_ms, program, read, script, text, with};
use proofs_host::projects::Projects;
use proofs_host::seats::clock::Clock;
use proofs_host::seats::{Served, id};
use proofs_host::sessions::Room;
use proofs_host::threads::reply;
use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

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
    let base = json!({"vault":home.status["vault"], "place":home.place});
    let resident = file(
        "resident",
        with(
            &base,
            json!({
                "person":seat.id, "definition":room, "version":1, "digest":"a".repeat(64),
            }),
        ),
    );
    let lead = with(&base, json!({"room": room, "lead":seat.id}));
    let ticket = file(
        "ticket",
        with(&lead, json!({"role":"native", "entries":["run"]})),
    );
    let new = home.file(&format!("{}-work", text(&seat.id)));
    std::fs::create_dir(&new).unwrap();
    file(
        "profile",
        with(
            &lead,
            json!({
                "inbox":true, "seats":home.seats, "lead_key":seat.folder, "new":new,
                "entries":[{"name":"run", "when":"always", "args":["--model","m"]}],
                "native":{"ticket":ticket, "resident":resident},
            }),
        ),
    )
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

fn tick(path: &std::path::Path, machine: &Machine) -> Vec<Value> {
    let mut turns = Vec::new();
    let mut start = |d: Delivery| {
        assert!(d.permission.is_live());
        turns.push(serde_json::from_str(&d.task).unwrap());
        Outcome::Success
    };
    tick_native(path, machine.folder(), &mut NativeHost::new(&mut start)).unwrap();
    turns
}

/// Give dispatch a distinct kept event, optionally the end of a job.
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

fn taken(home: &Home, a: &Seat, wake: &Value) -> bool {
    let origin = format!("clock.inbox.take:{}:{}", text(&a.id), text(wake));
    let key = record_key(record_id(&TABLE_RECORD, origin.as_bytes()));
    !home.owner("memory.read_row", json!(key)).is_null()
}

fn named(home: &Home, room: &Room, thread: &Value, a: &Seat) -> Value {
    let mut post = reply(room, thread, "Ada, can you bring the seeds?");
    post["placing"]["addressed"] = json!([{"Person":a.id}]);
    let turn = home.owner_at(&room.place, "talk.turn.post", post)["turn"].take();
    let row = turn_row_key(read(&room.id), read(&turn));
    let wake = json!({
        "agent":a.id, "cause":{"kind":"memory.turn", "row":row},
        "class":null, "line":null, "from":null, "job":null,
    });
    home.owner_at(&room.place, "dispatch.wake", wake);
    turn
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
    let turn = named(&home, &room, &thread, &a);
    let turns = tick(&pa, &home.machine);
    assert_eq!(turns.len(), 1);
    let cause = &turns[0][0];
    assert_eq!(cause["room"], room.id);
    assert_eq!(cause["place"], room.place);
    assert_eq!(cause["turn"], turn);
    assert_eq!(cause["thread"], thread);
    assert!(tick(&pb, &home.machine).is_empty());
    assert!(tick(&pa, &home.machine).is_empty());
}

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
        let turn = named(&home, &room, &thread, &home.lead);
        let profile = json!({
            "vault":home.status["vault"], "place":home.place, "room":home.room,
            "inbox":true, "lead":home.lead.id, "seats":home.seats, "lead_key":home.lead.folder,
            "new":home.new, "program":home.program, "harness_protocol":protocol,
            "harness":script(home.machine.folder(), "harness", harness), "resume":"fixed-session",
            "entries":[{"name":"run", "when":"always", "args":["--model","m"]}],
        });
        let path = home.private("inbox", &profile.to_string());
        let mut clock = Clock::start(&home, &path);
        let end = clock.until(protocol, || home.clock_taken_ends().pop());
        assert_eq!(end["outcome"], "complete", "{protocol}: {end}");
        clock.stop();
        let args = json!({"room":room.id, "turn":end["turn"]});
        let kept = home.owner_at(&place, "talk.read.turn", args)["turn"].take();
        assert_eq!(kept["row"]["author"], home.lead.id);
        assert_eq!(kept["row"]["thread"], thread);
        assert!(words(&kept).contains(text(&turn)));
        assert!(words(&kept).contains("Here are the seeds."));
    }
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
    let turns = tick(&path, &home.machine);
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0][0]["wake"], wake);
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
    let turn = home.tells(&room, &a, "Will you bring the seeds?");
    home.machine.later(100);
    home.stop().tick(TickBudget::default());
    home.serve();
    let turns = tick(&path, &home.machine);
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0][0]["room"], room.id);
    assert_eq!(turns[0][0]["turn"], turn);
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
    let turns = tick(&path, &home.machine);
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0][0]["timer"], timer);
    assert_eq!(turns[0][0]["cause"]["kind"], "timers.occurrence");
}

#[test]
fn a_kept_jobs_end_starts_a_turn() {
    let (home, a, path) = desk();
    let job_id = 3;
    let wake = event(&home, &a, "the job ended", Some(job_id));
    let turns = tick(&path, &home.machine);
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0][0]["wake"], wake);
    assert_eq!(turns[0][0]["job"], job_id);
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
    let turns = tick(&path, &home.machine);
    assert_eq!(turns.len(), 1);
    let batch = turns[0].as_array().unwrap();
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
    let turns = tick(&path, &home.machine);
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0][0]["wake"], wake);
    assert!(taken(&home, &a, &wake));
}

fn mark_owner(home: &Home, a: &Seat, kind: &str, key: impl std::fmt::Display) -> Option<String> {
    let origin = format!("clock.inbox.{kind}:{}:{key}", text(&a.id));
    let row_key = record_key(record_id(&TABLE_RECORD, origin.as_bytes()));
    let seen = home.owner("memory.read_row", json!(row_key));
    seen["row"]["body"]["text"].as_str().map(str::to_owned)
}

fn named_wake(home: &Home, room: &Room, thread: &Value, a: &Seat, line: &str) -> (Value, Value) {
    let mut post = reply(room, thread, line);
    post["placing"]["addressed"] = json!([{"Person":a.id}]);
    let turn = home.owner_at(&room.place, "talk.turn.post", post)["turn"].take();
    let row = turn_row_key(read(&room.id), read(&turn));
    let wake = json!({
        "agent":a.id, "cause":{"kind":"memory.turn", "row":row},
        "class":null, "line":null, "from":null, "job":null,
    });
    let wake_id = home.owner_at(&room.place, "dispatch.wake", wake)["wake"].take();
    (turn, wake_id)
}

#[test]
fn a_stop_after_start_before_release_still_runs_the_taken_batch_once() {
    let (home, a, path) = desk();
    home.wake_limits(60, 2);
    let wake1 = event(&home, &a, "a knock", None);
    let mut no_turn = |_| panic!("stopped after start before release");
    let mut host = NativeHost::new(&mut no_turn).with_release_budget(Duration::ZERO);
    tick_native(&path, home.machine.folder(), &mut host).unwrap();

    let starts = home.clock_events_in(home.machine.folder(), "start");
    let ends = home.clock_events_in(home.machine.folder(), "end");
    assert_eq!(starts.len(), 1, "start must be recorded: {starts:?}");
    assert_eq!(
        ends.len(),
        1,
        "stopped-before-run end must be recorded: {ends:?}"
    );
    assert_eq!(ends[0]["outcome"], "stopped-before-run");
    let s1 = starts[0]["session"].as_str().unwrap().to_owned();
    assert_eq!(ends[0]["session"], s1);
    assert!(taken(&home, &a, &wake1));
    assert_eq!(
        mark_owner(&home, &a, "turn", 1).as_deref(),
        Some(s1.as_str())
    );
    assert_eq!(
        mark_owner(&home, &a, "end", 1),
        None,
        "stopped-before-run must write no vault end mark"
    );

    // Another machine must see turn 1 still open and start 0 turns.
    let other = Machine::beside(&home.machine);
    assert!(tick(&path, &other).is_empty());

    // Next tick on this machine runs the taken batch once immediately (no gap_s wait)
    // and closes turn 1 under the original vault owner S1.
    let turns = tick(&path, &home.machine);
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0][0]["wake"], wake1);
    let retries = home.clock_events_in(home.machine.folder(), "retry");
    assert_eq!(retries.len(), 1);
    assert_eq!(retries[0]["of"], s1);
    assert_ne!(retries[0]["session"], s1);
    assert_eq!(
        mark_owner(&home, &a, "end", 1).as_deref(),
        Some(s1.as_str())
    );
    assert!(tick(&path, &home.machine).is_empty());
    assert!(tick(&path, &other).is_empty());

    // Turn 1 closed with matching owner so a later wake runs cleanly as turn 2.
    home.machine.later(61_000);
    let wake2 = event(&home, &a, "second knock", None);
    let turns2 = tick(&path, &home.machine);
    assert_eq!(turns2.len(), 1);
    assert_eq!(turns2[0][0]["wake"], wake2);
    assert!(mark_owner(&home, &a, "end", 2).is_some());
    assert!(tick(&path, &home.machine).is_empty());
}

#[test]
fn an_unreadable_wake_is_skipped_without_starving_later_wakes() {
    let (home, a, path) = desk();
    // 1. Real turn in a room that Ada is not a member of (unreadable to Ada).
    let b = home.seat("Ben");
    home.member(&b);
    let private_place = with(
        &home.place,
        json!({"relationship": {"One": id("ben-room")}}),
    );
    let private_room = home.room_at(&private_place, &[&b]);
    let secret_turn = home.says_in(&private_room, None, "Ben only").turn;
    let secret_row = turn_row_key(read(&private_room.id), read(&secret_turn));
    let bad_unreadable = home.owner_at(
        &private_place,
        "dispatch.wake",
        json!({
            "agent": a.id,
            "cause": {"kind": "memory.turn", "row": secret_row},
            "class": null, "line": null, "from": null, "job": null,
        }),
    )["wake"]
        .take();

    // 2. Valid readable wake after the unreadable wake.
    let good1 = event(&home, &a, "readable one", None);

    let turns = tick(&path, &home.machine);
    assert_eq!(turns.len(), 1);
    let batch = turns[0].as_array().unwrap();
    assert_eq!(
        batch.len(),
        1,
        "only readable wake must be delivered: {batch:?}"
    );
    assert_eq!(batch[0]["wake"], good1);
    assert!(!taken(&home, &a, &bad_unreadable));
    assert!(taken(&home, &a, &good1));
    assert!(tick(&path, &home.machine).is_empty());

    // Subsequent wakes are never starved.
    home.machine.later(2_000);
    let good2 = event(&home, &a, "readable two", None);
    let turns2 = tick(&path, &home.machine);
    assert_eq!(turns2.len(), 1);
    assert_eq!(turns2[0][0]["wake"], good2);
    assert!(tick(&path, &home.machine).is_empty());
}

#[test]
fn a_retired_or_unreadable_bound_definition_takes_nothing_without_exiting() {
    let (home, a, path) = desk();
    let mut raw: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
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

    // Once the profile no longer points at the unreadable definition, the waiting wake runs.
    raw.as_object_mut().unwrap().remove("definition");
    protected(&path, &raw.to_string());
    let turns = tick(&path, &home.machine);
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0][0]["wake"], wake);
    assert!(taken(&home, &a, &wake));
}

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
    let (turn1, wake1) = named_wake(&home, &room, &thread, &home.lead, "Ada, bring the seeds?");
    std::fs::write(home.new.join("plan"), "refuse").unwrap();

    let profile = json!({
        "vault":home.status["vault"], "place":home.place, "room":home.room,
        "inbox":true, "lead":home.lead.id, "seats":home.seats, "lead_key":home.lead.folder,
        "new":home.new, "program":home.program, "harness_protocol":"antigravity",
        "harness":script(home.machine.folder(), "harness", boxed), "resume":"fixed-session",
        "entries":[{"name":"run", "when":"always", "args":["--model","m"]}],
    });
    let path = home.private("inbox-refuse", &profile.to_string());
    let mut clock = Clock::start(&home, &path);

    let refused = clock.until("refused end", || {
        home.clock_taken_ends()
            .into_iter()
            .find(|e| e["outcome"] == "refused")
    });
    let s1 = refused["session"].as_str().unwrap().to_owned();
    let reset_ms = refused["reset_ms"].as_u64().unwrap();
    assert!(taken(&home, &home.lead, &wake1));
    assert_eq!(
        mark_owner(&home, &home.lead, "turn", 1).as_deref(),
        Some(s1.as_str())
    );
    assert_eq!(mark_owner(&home, &home.lead, "end", 1), None);

    // Switch harness to succeed on retry and post wake 2 BEFORE reset_ms.
    std::fs::write(home.new.join("plan"), "succeed").unwrap();
    let (turn2, wake2) = named_wake(&home, &room, &thread, &home.lead, "Ada, water the beds?");
    assert!(
        now_ms() < reset_ms,
        "wake 2 must be posted before reset_ms ({reset_ms})"
    );

    // Wait across the intervening tick right up to reset_ms: nothing may take or launch wake 2.
    clock.until("before reset", || {
        (now_ms() + 300 >= reset_ms).then_some(())
    });
    assert_eq!(home.clock_events("start").len(), 1);
    assert_eq!(home.clock_taken_ends().len(), 1);
    assert!(!taken(&home, &home.lead, &wake2));
    assert_eq!(mark_owner(&home, &home.lead, "end", 1), None);

    // After reset_ms: wake 1 runs once via retry and closes turn 1 under S1; wake 2 then runs as turn 2.
    let ends = clock.until("retry and turn 2 complete", || {
        let e = home.clock_taken_ends();
        (e.len() >= 3).then_some(e)
    });
    clock.stop();

    assert_eq!(ends.len(), 3, "{ends:?}");
    assert_eq!(ends[0]["outcome"], "refused");
    assert_eq!(ends[0]["session"], s1);
    assert_eq!(ends[1]["outcome"], "complete", "{}", ends[1]);
    assert_eq!(ends[2]["outcome"], "complete", "{}", ends[2]);

    let retries = home.clock_events("retry");
    assert_eq!(retries.len(), 1, "{retries:?}");
    assert_eq!(retries[0]["of"], s1);
    assert_eq!(retries[0]["takes"], 1);
    assert_eq!(retries[0]["session"], ends[1]["session"]);
    assert!(
        retries[0]["session"]
            .as_str()
            .unwrap()
            .starts_with("inbox-")
    );
    assert!(retries[0]["wall_ms"].as_u64().unwrap() >= reset_ms);

    let starts = home.clock_events("start");
    assert_eq!(starts.len(), 3, "{starts:?}");
    assert_eq!(starts[0]["takes"], 1);
    assert_eq!(starts[1]["takes"], 1);
    assert_eq!(starts[2]["takes"], 2);

    assert_eq!(
        mark_owner(&home, &home.lead, "turn", 1).as_deref(),
        Some(s1.as_str())
    );
    assert_eq!(
        mark_owner(&home, &home.lead, "end", 1).as_deref(),
        Some(s1.as_str()),
        "turn 1 must close with original vault owner S1"
    );
    assert!(mark_owner(&home, &home.lead, "end", 2).is_some());

    let kept1 = home.owner_at(
        &place,
        "talk.read.turn",
        json!({"room":room.id, "turn":ends[1]["turn"]}),
    )["turn"]
        .take();
    assert!(starts[1]["reason"].as_str().unwrap().contains(text(&turn1)));
    assert!(!starts[1]["reason"].as_str().unwrap().contains(text(&turn2)));
    assert!(starts[2]["reason"].as_str().unwrap().contains(text(&turn2)));
    assert!(!starts[2]["reason"].as_str().unwrap().contains(text(&turn1)));

    let asked_line = |kept: &Value| {
        words(kept)
            .lines()
            .find(|line| line.starts_with("asked: "))
            .unwrap_or_default()
            .to_owned()
    };
    assert_eq!(kept1["row"]["author"], home.lead.id);
    assert_eq!(kept1["row"]["thread"], thread);
    assert!(asked_line(&kept1).contains(text(&turn1)));
    assert!(!asked_line(&kept1).contains(text(&turn2)));
    assert!(words(&kept1).contains("Here are the seeds."));

    let kept2 = home.owner_at(
        &place,
        "talk.read.turn",
        json!({"room":room.id, "turn":ends[2]["turn"]}),
    )["turn"]
        .take();
    assert_eq!(kept2["row"]["author"], home.lead.id);
    assert_eq!(kept2["row"]["thread"], thread);
    assert!(asked_line(&kept2).contains(text(&turn2)));
    assert!(!asked_line(&kept2).contains(text(&turn1)));
    assert!(words(&kept2).contains("Here are the seeds."));
}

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

    let home_dir = home.file("home");
    std::fs::create_dir_all(&home_dir).unwrap();
    std::fs::set_permissions(&home_dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    let new = home.file("ada-outage-new");
    std::fs::create_dir(&new).unwrap();
    std::fs::set_permissions(&new, std::fs::Permissions::from_mode(0o700)).unwrap();
    let bin = program().canonicalize().unwrap();
    let server = json!({
        "command": bin,
        "args": ["--as", a.folder, "mcp"],
        "env": {
            "ONEIRON_DOOR": home.seats,
            "ONEIRON_PLACE": home.place.to_string(),
            "ONEIRON_ROOM": room,
            "ONEIRON_HARNESS": "claude-code",
            "ONEIRON_MODEL": "unknown",
        },
    });
    std::fs::write(
        new.join(".mcp.json"),
        json!({"mcpServers": {"oneiron": server}}).to_string(),
    )
    .unwrap();
    let harness = script(
        home.machine.folder(),
        "outage-claude",
        "#!/bin/sh
set -eu
cat >/dev/null
echo 'Heard.'
",
    );
    let profile = json!({
        "vault": home.status["vault"],
        "place": home.place,
        "room": room,
        "inbox": true,
        "lead": a.id,
        "seats": home.seats,
        "lead_key": a.folder,
        "new": new,
        "program": bin,
        "harness_protocol": "claude-code",
        "harness": harness,
        "resume": "fixed-session",
        "entries": [{"name": "run", "when": "always", "args": ["--model", "m"]}],
    });
    let path = home.file("outage-inbox-profile");
    protected(&path, &profile.to_string());

    let wake1 = event(&home, &a, "before outage", None);
    let mut clock = Clock::start(&home, &path);
    let end1 = clock.until("wake 1 complete", || {
        home.clock_taken_ends().into_iter().next()
    });
    assert_eq!(end1["outcome"], "complete", "{end1}");
    assert!(taken(&home, &a, &wake1));

    // Stop the serving host across a full IDLE tick while asserting the clock stays alive.
    home.stop();
    clock.idles();

    // Restart the serving host, advance simulated clock past gap_s, post wake 2,
    // and assert the SAME clock delivers wake 2.
    home.serve();
    home.machine.later(2_000);
    let wake2 = event(&home, &a, "after outage", None);
    let ends = clock.until("wake 2 complete", || {
        let e = home.clock_taken_ends();
        (e.len() >= 2).then_some(e)
    });
    assert_eq!(ends[1]["outcome"], "complete", "{}", ends[1]);
    assert!(taken(&home, &a, &wake2));
    clock.stop();
}
