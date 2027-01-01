use crate::kept::words;
use proofs_host::kit::list;

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::conversation::TABLE_TURN;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use host_home::linked::linked;
use host_node::hook::{HARNESS_DIED, still_open};
use pack_talk::kept_forms::turn_row_key;
use proofs_host::program::{Seat, read, task, text, with};
use proofs_host::refuses;
use proofs_host::seats::{Served, id};
use proofs_host::sessions::{Room, Session};
use serde_json::{Value, json};

const BOOKS: &str = "notes talk tasks dispatch room timers";

struct Desk {
    home: Served,
    resident: Seat,
    main: Room,
    workshop: Room,
}

impl Desk {
    fn with(packs: &str) -> Desk {
        let home = Served::with(linked, packs);
        home.never_ask();
        let resident = home.seat("resident");

        home.member(&resident);
        let main = home.room_at(&home.place, &[&resident]);
        let workshop = home.room_at(&beside(&home, "workshop"), &[&resident]);

        if packs.split_whitespace().any(|pack| pack == "room") {
            home.accept_room_offer(&workshop, &resident);
            home.accept_room_offer(&main, &resident);
        }
        Desk {
            home,
            resident,
            main,
            workshop,
        }
    }

    fn asks_for_a_fork(&self, line: &str) -> Value {
        let (home, me) = (&self.home, &self.resident);
        let given = with(&task(line), json!({"assignee": me.id, "reviewer": me.id}));
        let task = home.by(me, "tasks.create", given)["task"].take();
        let taken = home.act(me, "tasks.accept", json!({ "task": task }));
        let mut changed = list(&taken["receipt"]["changed"]).iter();
        let fact = changed.find(|row| row["table"] == "tasks.fact").unwrap();
        let wake = json!({
            "agent": me.id, "cause": {"kind": "tasks.fact", "row": fact},
            "line": null, "class": 1, "job": null, "from": null,
        });
        home.by(me, "dispatch.wake", wake);
        task
    }

    fn puts_result(&self, task: &Value, words: &str) {
        let result = json!({
            "task": task, "attempt": null, "result": words, "behind": null, "judged": null,
        });
        self.home.by(&self.resident, "tasks.finish", result);
    }

    fn inbox(&self, seat: &Seat) -> Vec<Value> {
        let shown = self
            .home
            .by(seat, "dispatch.inbox", json!({ "agent": seat.id }));
        shown["wakes"].as_array().unwrap().clone()
    }

    fn waits(&self, wakes: usize) -> Vec<Value> {
        let all = || Some(self.inbox(&self.resident)).filter(|all| all.len() == wakes);
        self.home.until("the wakes", all)
    }

    fn start<'a>(
        &'a self,
        cursor: &mut Value,
        run: fn(&Session<'a>) -> String,
    ) -> Option<Started<'a>> {
        let (home, seat) = (&self.home, &self.resident);
        let request = json!({"agent":seat.id,"cursor":cursor,"size":1});
        let mut page = home.by(seat, "dispatch.inbox", request);
        *cursor = page["cursor"].take();
        let wake = page["wakes"].get_mut(0)?.take();
        // Task keys begin with their task ID. A room turn key ends with its turn ID.
        let key: Vec<u8> = read(&wake["cause"]["row"]["key"]);
        let [first, last] =
            [&key[..33], &key[key.len() - 33..]].map(|id| Id::from_stored(id).unwrap().to_hex());
        let (room, name, asked) = match text(&wake["cause"]["kind"]) {
            "tasks.fact" => (
                &self.workshop,
                first.as_str(),
                format!("work on the task {first}"),
            ),
            "tasks.report" => (&self.main, "main", format!("take in the task {first}")),
            "memory.turn" => (&self.main, "main", format!("answer the turn {last}")),
            other => panic!("no session for {other}"),
        };
        let session = home.session(seat, room, name, &asked);
        let shown = run(&session);
        assert!(
            still_open(&seat.folder, name),
            "no opening for {name}: {shown}"
        );
        Some(Started {
            wake,
            session,
            shown,
        })
    }
}

struct Started<'a> {
    wake: Value,
    session: Session<'a>,
    shown: String,
}

fn beside(home: &Served, label: &str) -> Value {
    with(&home.place, json!({"relationship": {"One": id(label)}}))
}

fn stands(task: &Value, state: &str) -> String {
    let task = text(task);
    format!("- task {task} given to you by name at the table, {state}: mend the lock")
}

#[test]
fn a_launcher_starts_the_fork_from_the_tasks_wake_and_the_main_thread_from_the_rooms_wakes() {
    let desk = Desk::with(BOOKS);
    let (home, resident, main) = (&desk.home, &desk.resident, &desk.main);
    let mut cursor = json!([]);
    let mut launch = || desk.start(&mut cursor, Session::start);
    let task = desk.asks_for_a_fork("mend the lock");
    let fork = launch().unwrap().session;
    assert_eq!(fork.name, text(&task));

    for (told, so_far) in [
        ("how far is it?", "the lock is off its hinge"),
        ("and now?", "a new spring is in"),
    ] {
        let note = fork.writes(so_far);
        let turn = home.tells(main, resident, told);
        let answers = home.until("the wake of the turn", &mut launch);
        let session = answers.session;
        let asked = format!("answer the turn {}", text(&turn));
        assert_eq!((&*session.name, &session.asked), ("main", &asked));
        let note = format!("- note {}: \"{so_far}\"", text(&note));
        words(&answers.shown, &[&stands(&task, "taken"), &note], &[]);
        let other: Vec<_> = answers
            .shown
            .lines()
            .filter(|line| line.contains("another session of yours"))
            .collect();
        let [open] = other[..] else {
            panic!("one open turn: {}", answers.shown)
        };
        assert!(open.ends_with(&format!("asked: {}", fork.asked)), "{open}");
        session.end("it goes on");
    }

    desk.puts_result(&task, "the lock turns");
    fork.end("the lock turns");
    let third = home.until("the wake of the report", &mut launch);
    assert_eq!(third.session.name, "main");
    assert_eq!(third.wake["cause"]["kind"], "tasks.report");
    let of_the_task = RowKey::by_id(TABLE_ENTITY, read(&task));
    assert_eq!(third.wake["from"], json!(of_the_task));
    words(
        &third.shown,
        &[&stands(&task, "blocked"), "  | the lock turns"],
        &["another session of yours"],
    );
    home.passes(10);
    assert!(launch().is_none());
}

#[test]
fn a_launcher_stopped_and_started_in_the_middle_starts_nothing_twice_and_misses_nothing() {
    let desk = Desk::with(BOOKS);
    let (mut due, mut started) = (vec![], vec![]);
    let mut left = "[]".to_owned();
    for line in ["mend the lock", "trim the lamp"] {
        for _ in 0..2 {
            let task = desk.asks_for_a_fork(line);
            due.push(format!("work on the task {}", text(&task)));
        }
        let turn = desk.home.tells(&desk.main, &desk.resident, line);
        due.push(format!("answer the turn {}", text(&turn)));
        desk.waits(due.len());
        let mut cursor = serde_json::from_str(&left).unwrap();
        let next = desk.start(&mut cursor, Session::start).unwrap();
        started.push(next.session.asked);
        left = cursor.to_string();
    }
    let mut cursor = serde_json::from_str(&left).unwrap();
    while let Some(next) = desk.start(&mut cursor, Session::start) {
        started.push(next.session.asked);
    }
    due.sort();
    started.sort();
    assert_eq!(started, due);
}

#[test]
fn a_fork_with_no_end_still_wakes_the_main_thread_once_for_its_task() {
    let desk = Desk::with(BOOKS);
    let home = &desk.home;
    let mut cursor = json!([]);
    let mut launch = || desk.start(&mut cursor, Session::start_and_die);
    let task = desk.asks_for_a_fork("mend the lock");
    let fork = launch().unwrap().session;
    let gone = fork.died("its process is gone");
    assert!(gone.contains(HARNESS_DIED), "{gone}");
    desk.puts_result(&task, "no end was kept: the fork's process is gone");

    let main = home.until("the wake of the report", &mut launch);
    let asked = format!("take in the task {}", text(&task));
    assert_eq!((&*main.session.name, &main.session.asked), ("main", &asked));
    words(
        &main.shown,
        &["  | no end was kept: the fork's process is gone"],
        &["another session of yours"],
    );
    home.passes(10);
    assert!(launch().is_none());
}

#[test]
fn an_agents_key_cannot_read_another_agents_inbox_without_the_power() {
    let desk = Desk::with("notes talk tasks loop dispatch");
    let home = &desk.home;
    desk.asks_for_a_fork("mend the lock");
    let other = home.seat("other");
    home.grant_of(&other, "dispatch.inbox memory.read", json!({}));
    let inbox = json!({"agent": desk.resident.id});
    refuses!(home.refused(&other, "dispatch.inbox", inbox.clone()) => "dispatch.not_allowed");

    home.grant_of(&other, "loop.steps", json!({}));
    let shown = home.by(&other, "dispatch.inbox", inbox);
    assert_eq!(shown["wakes"], json!(desk.waits(1)));
}

#[test]
fn a_wake_on_a_task_its_agent_did_not_accept_is_refused_as_today() {
    let desk = Desk::with(BOOKS);
    let (home, resident) = (&desk.home, &desk.resident);
    desk.asks_for_a_fork("mend the lock");
    let taken = desk.waits(1).remove(0);
    let other = home.seat("other");
    home.member(&other);
    let wake = json!({
        "agent": other.id, "cause": taken["cause"],
        "line": null, "class": 1, "job": null, "from": null,
    });
    for asker in [&other, resident] {
        refuses!(home.refused(asker, "dispatch.wake", wake.clone()) => "dispatch.not_holder");
    }
}

#[test]
fn a_room_turn_wakes_the_main_thread_and_a_room_it_does_not_sit_in_wakes_nobody_of_it() {
    let desk = Desk::with(BOOKS);
    let (home, resident, main) = (&desk.home, &desk.resident, &desk.main);
    let other = home.seat("other");
    home.member(&other);
    let room = home.room_at(&beside(home, "elsewhere"), &[&other]);
    home.tells(&room, &other, "is the lamp lit?");

    home.until("the other's wake", || desk.inbox(&other).pop());
    assert!(desk.inbox(resident).is_empty());

    let turn = home.tells(main, resident, "is the gate shut?");
    let wake = desk.waits(1).remove(0);
    let row = turn_row_key(read(&main.id), read(&turn));
    assert_eq!(wake["cause"], json!({"kind": TABLE_TURN, "row": row}));
    let started = desk.start(&mut json!([]), Session::start).unwrap();
    assert_eq!((&started.wake, &*started.session.name), (&wake, "main"));
}

#[test]
fn the_inbox_gives_the_wakes_from_a_cursor_oldest_first_with_cause_and_class() {
    let desk = Desk::with(BOOKS);
    let (home, resident) = (&desk.home, &desk.resident);

    desk.asks_for_a_fork("mend the lock");
    home.machine.later(1);
    home.tells(&desk.main, resident, "is the gate shut?");
    desk.waits(2);
    home.machine.later(1);
    let at_once = json!({"words": "look at the pump", "when": {"At": home.machine.now()}});
    home.by(resident, "timers.arm", at_once);
    let all = desk.waits(3);
    let at = |wake: &Value| read::<u64>(&wake["at"]);
    assert!(all.is_sorted_by(|a, b| at(a) < at(b)), "{all:?}");
    let shown = |wake: &Value| {
        let said = [&wake["cause"]["kind"], &wake["class"]];
        said.map(|word| text(word).to_owned())
    };
    assert_eq!(
        all.iter().map(shown).collect::<Vec<_>>(),
        [
            ["tasks.fact", "Steer"],
            ["memory.turn", "FollowUp"],
            ["timers.occurrence", "FollowUp"],
        ]
    );

    let mut cursor = json!([]);
    for wakes in all.chunks(1).chain([&all[3..]]) {
        let next = json!({"agent": resident.id, "cursor": cursor, "size": 1});
        let mut page = home.by(resident, "dispatch.inbox", next);
        assert_eq!(page["wakes"], json!(wakes));
        cursor = page["cursor"].take();
    }
}
