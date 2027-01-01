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
use proofs_host::sessions::Room;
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

    fn next(&self, cursor: &mut Value) -> Option<Value> {
        let request = json!({"agent":self.resident.id,"cursor":cursor,"size":1});
        let mut page = self.home.by(&self.resident, "dispatch.inbox", request);
        *cursor = page["cursor"].take();
        let wakes = page["wakes"].as_array_mut().unwrap();
        assert!(wakes.len() <= 1);
        wakes.pop()
    }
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
    let mut next = || desk.next(&mut cursor);
    let task = desk.asks_for_a_fork("mend the lock");
    let name = text(&task);
    let wake = next().unwrap();
    assert_eq!(wake["cause"]["kind"], "tasks.fact");
    let key: Vec<u8> = read(&wake["cause"]["row"]["key"]);
    let id = read::<Id>(&task);
    assert!(key.starts_with(&id.to_stored()));
    let ask = format!("work on the task {name}");
    let fork = home.session(resident, &desk.workshop, name, &ask);
    fork.start();
    assert!(still_open(&resident.folder, name));

    for (told, so_far) in [
        ("how far is it?", "the lock is off its hinge"),
        ("and now?", "a new spring is in"),
    ] {
        let note = fork.writes(so_far);
        let turn = home.tells(main, resident, told);
        let wake = home.until("the wake of the turn", &mut next);
        let row = turn_row_key(read(&main.id), read(&turn));
        assert_eq!(wake["cause"], json!({"kind":TABLE_TURN,"row":row}));
        let asked = format!("answer the turn {}", text(&turn));
        let session = home.session(resident, main, "main", &asked);
        let shown = session.start();
        assert!(still_open(&resident.folder, "main"));
        let note = format!("- note {}: \"{so_far}\"", text(&note));
        words(&shown, &[&stands(&task, "taken"), &note], &[]);
        let mut others = shown
            .lines()
            .filter(|line| line.contains("another session of yours"));
        assert!(others.next().unwrap().ends_with(&format!("asked: {ask}")));
        assert!(others.next().is_none());
        session.end("it goes on");
    }

    desk.puts_result(&task, "the lock turns");
    fork.end("the lock turns");
    let report = home.until("the wake of the report", &mut next);
    assert_eq!(report["cause"]["kind"], "tasks.report");
    assert_eq!(report["from"], json!(RowKey::by_id(TABLE_ENTITY, id)));
    let shown = home
        .session(resident, main, "main", &format!("take in the task {name}"))
        .start();
    assert!(still_open(&resident.folder, "main"));
    words(
        &shown,
        &[&stands(&task, "blocked"), "  | the lock turns"],
        &["another session of yours"],
    );
    home.passes(10);
    assert!(next().is_none());
}

#[test]
fn a_fork_with_no_end_still_wakes_the_main_thread_once_for_its_task() {
    let desk = Desk::with(BOOKS);
    let (home, me) = (&desk.home, &desk.resident);
    let task = desk.asks_for_a_fork("mend the lock");
    let name = text(&task);
    let mut cursor = json!([]);
    assert_eq!(
        desk.next(&mut cursor).unwrap()["cause"]["kind"],
        "tasks.fact"
    );
    let fork = home.session(
        me,
        &desk.workshop,
        name,
        &format!("work on the task {name}"),
    );
    fork.start_and_die();
    assert!(still_open(&me.folder, name));
    let gone = fork.died("its process is gone");
    assert!(gone.contains(HARNESS_DIED), "{gone}");
    desk.puts_result(&task, "no end was kept: the fork's process is gone");

    let report = home.until("the wake of the report", || desk.next(&mut cursor));
    assert_eq!(report["cause"]["kind"], "tasks.report");
    assert_eq!(
        report["from"],
        json!(RowKey::by_id(TABLE_ENTITY, read(&task)))
    );
    let session = home.session(me, &desk.main, "main", &format!("take in the task {name}"));
    let shown = session.start_and_die();
    assert!(still_open(&me.folder, "main"));
    words(
        &shown,
        &["  | no end was kept: the fork's process is gone"],
        &["another session of yours"],
    );
    home.passes(10);
    assert!(desk.next(&mut cursor).is_none());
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
fn the_inbox_gives_the_wakes_from_a_cursor_oldest_first_with_cause_and_class() {
    let desk = Desk::with(BOOKS);
    let (home, resident) = (&desk.home, &desk.resident);
    let other = home.seat("other");
    home.member(&other);
    let room = home.room_at(&beside(home, "elsewhere"), &[&other]);
    home.tells(&room, &other, "is the lamp lit?");
    home.until("the other's wake", || desk.inbox(&other).pop());
    assert!(desk.inbox(resident).is_empty());

    desk.asks_for_a_fork("mend the lock");
    home.machine.later(1);
    home.tells(&desk.main, resident, "is the gate shut?");
    let first = desk.waits(2);
    let mut cursor = json!([]);
    assert_eq!(desk.next(&mut cursor).as_ref(), Some(&first[0]));
    let saved = cursor.to_string();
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

    let mut restored = serde_json::from_str(&saved).unwrap();
    assert_eq!(first, all[..2]);
    for expected in &all[1..] {
        assert_eq!(desk.next(&mut restored).as_ref(), Some(expected));
    }
    assert!(desk.next(&mut restored).is_none());
}
