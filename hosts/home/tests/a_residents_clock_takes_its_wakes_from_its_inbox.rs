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
use proofs_host::program::{Home, Seat, read, script, text, with};
use proofs_host::projects::Projects;
use proofs_host::seats::clock::Clock;
use proofs_host::seats::{Served, id};
use proofs_host::sessions::Room;
use proofs_host::threads::reply;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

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
