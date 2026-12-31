//! A resident whose harness runs outside the Engine gets a fork as a second session of its own key. What starts that
//! session is the vault's books, the wakes of `dispatch.inbox`, and no memory of the launcher's. The launcher is a
//! stand-in: between two reads of the inbox it keeps its cursor and nothing else, and all it tells a session it has from
//! the wake. No model and no network is reached.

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

/// The packs whose rows wake somebody (a task's, a turn of a room, a timer's firing), and the one that keeps the wakes.
const BOOKS: &str = "notes talk tasks dispatch room timers";

/// A resident, the room its main thread sits in and the one its forks work in.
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
        // Its role is all it is given: a member asks for the wake of a task it took up.
        home.member(&resident);
        let main = home.room_at(&home.place, &[&resident]);
        let workshop = home.room_at(&beside(&home, "workshop"), &[&resident]);
        // Either room can start with a task wake, before any turn has named the resident.
        // Membership alone is not a ground to speak under room.guard_speech.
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

    /// The resident asks for a fork: it gives itself a task whose result it is the one to accept, takes it up, and asks to
    /// be woken for that, by a message that steers. The task.
    fn asks_for_a_fork(&self, line: &str) -> Value {
        let (home, me) = (&self.home, &self.resident);
        let given = with(&task(line), json!({"assignee": me.id, "reviewer": me.id}));
        let task = home.by(me, "tasks.create", given)["task"].take();
        let taken = home.act(me, "tasks.accept", json!({ "task": task }));
        let mut changed = taken["receipt"]["changed"].as_array().unwrap().iter();
        let fact = changed.find(|row| row["table"] == "tasks.fact").unwrap();
        let wake = json!({
            "agent": me.id, "cause": {"kind": "tasks.fact", "row": fact},
            "line": null, "class": 1, "job": null, "from": null,
        });
        home.by(me, "dispatch.wake", wake);
        task
    }

    /// The result of a task, put with the resident's one key to whoever accepts it.
    fn puts_result(&self, task: &Value, words: &str) {
        let result = json!({
            "task": task, "attempt": null, "result": words, "behind": null, "judged": null,
        });
        self.home.by(&self.resident, "tasks.finish", result);
    }

    /// All that waits for a seat, by its own key.
    fn inbox(&self, seat: &Seat) -> Vec<Value> {
        let shown = self
            .home
            .by(seat, "dispatch.inbox", json!({ "agent": seat.id }));
        shown["wakes"].as_array().unwrap().clone()
    }

    /// What waits for the resident once there is as much as this.
    fn waits(&self, wakes: usize) -> Vec<Value> {
        let all = || Some(self.inbox(&self.resident)).filter(|all| all.len() == wakes);
        self.home.until("the wakes", all)
    }

    fn launcher(&self) -> Launcher<'_> {
        Launcher {
            desk: self,
            cursor: json!([]),
            harness: Session::start,
        }
    }
}

/// A place inside the home's world, for a room of its own.
fn beside(home: &Served, label: &str) -> Value {
    with(&home.place, json!({"relationship": {"One": id(label)}}))
}

/// The line by which a start shows a task that the resident gave itself.
fn stands(task: &Value, state: &str, line: &str) -> String {
    let task = text(task);
    format!("- task {task} given to you by name at the table, {state}: {line}")
}

/// The lines of a start that name an open turn of another session.
fn elsewhere(shown: &str) -> Vec<&str> {
    let lines = shown.lines();
    lines
        .filter(|line| line.contains("another session of yours"))
        .collect()
}

/// The resident's own launcher: it holds the resident's key and knows its two rooms.
struct Launcher<'a> {
    desk: &'a Desk,
    /// All that it keeps between two reads.
    cursor: Value,
    /// How a process of its harness runs the start of a session.
    harness: fn(&Session<'a>) -> String,
}

/// A session that a launcher started: the wake it was started for, and what its start showed.
struct Started<'a> {
    wake: Value,
    session: Session<'a>,
    shown: String,
}

impl<'a> Launcher<'a> {
    /// The next launcher after one that was stopped, with all that it left.
    fn after(desk: &'a Desk, left: &str) -> Launcher<'a> {
        let cursor = serde_json::from_str(left).unwrap();
        Launcher {
            cursor,
            ..desk.launcher()
        }
    }

    /// Reads the next wake and starts the session it is for: one of its own for a task the resident took up, named by that
    /// task, and the main thread for all else. `None`: nothing waits.
    fn next(&mut self) -> Option<Started<'a>> {
        let Desk {
            home,
            resident,
            main,
            workshop,
        } = self.desk;
        let asked = json!({"agent": resident.id, "cursor": self.cursor, "size": 1});
        let mut shown = home.by(resident, "dispatch.inbox", asked);
        self.cursor = shown["cursor"].take();
        let wake = shown["wakes"].get_mut(0)?.take();
        // The key of each of these rows is two ids: a task and its fact or its report, a room's own and a turn.
        let key: Vec<u8> = read(&wake["cause"]["row"]["key"]);
        let [first, last] = [&key[..33], &key[key.len() - 33..]]
            .map(|id| Id::from_stored(id).expect("an id").to_hex());
        let (room, name, asked) = match text(&wake["cause"]["kind"]) {
            "tasks.fact" => (workshop, &*first, format!("work on the task {first}")),
            "tasks.report" => (main, "main", format!("take in the task {first}")),
            "memory.turn" => (main, "main", format!("answer the turn {last}")),
            other => panic!("no session is started for {other}"),
        };
        let session = home.session(resident, room, name, &asked);
        let shown = (self.harness)(&session);
        assert!(
            still_open(&resident.folder, name),
            "no opening for {name}: {shown}"
        );
        Some(Started {
            wake,
            session,
            shown,
        })
    }
}

/// The main thread answers twice while the fork works. The fork puts its result to the resident and ends, and that wakes
/// the main thread once more.
#[test]
fn a_launcher_starts_the_fork_from_the_tasks_wake_and_the_main_thread_from_the_rooms_wakes() {
    let desk = Desk::with(BOOKS);
    let (home, resident, main) = (&desk.home, &desk.resident, &desk.main);
    let mut launcher = desk.launcher();
    let task = desk.asks_for_a_fork("mend the lock");
    let fork = launcher.next().unwrap().session;
    assert_eq!(fork.name, text(&task));

    for (told, so_far) in [
        ("how far is it?", "the lock is off its hinge"),
        ("and now?", "a new spring is in"),
    ] {
        let note = fork.writes(so_far);
        let turn = home.tells(main, resident, told);
        let answers = home.until("the wake of the turn", || launcher.next());
        let session = answers.session;
        let asked = format!("answer the turn {}", text(&turn));
        assert_eq!((&*session.name, &session.asked), ("main", &asked));
        for part in [
            stands(&task, "taken", "mend the lock"),
            format!("- note {}: \"{so_far}\"", text(&note)),
        ] {
            assert!(answers.shown.contains(&part), "{part}\n{}", answers.shown);
        }
        let [open] = elsewhere(&answers.shown)[..] else {
            panic!("one open turn: {}", answers.shown)
        };
        assert!(open.ends_with(&format!("asked: {}", fork.asked)), "{open}");
        session.end("it goes on");
    }

    desk.puts_result(&task, "the lock turns");
    fork.end("the lock turns");
    let third = home.until("the wake of the report", || launcher.next());
    assert_eq!(third.session.name, "main");
    assert_eq!(third.wake["cause"]["kind"], "tasks.report");
    let of_the_task = RowKey::by_id(TABLE_ENTITY, read(&task));
    assert_eq!(third.wake["from"], json!(of_the_task));
    let result = "  | the lock turns".to_owned();
    for part in [stands(&task, "blocked", "mend the lock"), result] {
        assert!(third.shown.contains(&part), "{part}\n{}", third.shown);
    }
    assert_eq!(elsewhere(&third.shown), [""; 0]);
    home.passes(10);
    assert!(launcher.next().is_none());
}

/// Each launcher starts one session and is stopped while more waits; more comes before the next one runs.
#[test]
fn a_launcher_stopped_and_started_in_the_middle_starts_nothing_twice_and_misses_nothing() {
    let desk = Desk::with(BOOKS);
    let (mut due, mut started) = (vec![], vec![]);
    let mut left = desk.launcher().cursor.to_string();
    for line in ["mend the lock", "trim the lamp"] {
        // The clock stands still: the two are wakes of one moment.
        for _ in 0..2 {
            let task = desk.asks_for_a_fork(line);
            due.push(format!("work on the task {}", text(&task)));
        }
        let turn = desk.home.tells(&desk.main, &desk.resident, line);
        due.push(format!("answer the turn {}", text(&turn)));
        desk.waits(due.len());
        let mut launcher = Launcher::after(&desk, &left);
        started.push(launcher.next().unwrap().session.asked);
        left = launcher.cursor.to_string();
    }
    let mut last = Launcher::after(&desk, &left);
    started.extend(std::iter::from_fn(|| last.next()).map(|next| next.session.asked));
    due.sort();
    started.sort();
    assert_eq!(started, due);
}

/// The launcher is the parent of the fork's process, so it learns that the process is gone. It ends that session in its
/// place and puts to the resident, as the result of the task, that no end was kept.
#[test]
fn a_fork_with_no_end_still_wakes_the_main_thread_once_for_its_task() {
    let desk = Desk::with(BOOKS);
    let home = &desk.home;
    let mut launcher = Launcher {
        harness: Session::start_and_die,
        ..desk.launcher()
    };
    let task = desk.asks_for_a_fork("mend the lock");
    let fork = launcher.next().unwrap().session;
    let gone = fork.died("its process is gone");
    assert!(gone.contains(HARNESS_DIED), "{gone}");
    desk.puts_result(&task, "no end was kept: the fork's process is gone");

    let main = home.until("the wake of the report", || launcher.next());
    let asked = format!("take in the task {}", text(&task));
    assert_eq!((&*main.session.name, &main.session.asked), ("main", &asked));
    let words = "  | no end was kept: the fork's process is gone";
    assert!(main.shown.contains(words), "{}", main.shown);
    assert_eq!(elsewhere(&main.shown), [""; 0]);
    home.passes(10);
    assert!(launcher.next().is_none());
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

    // The power that reads another agent's runs.
    home.grant_of(&other, "loop.steps", json!({}));
    let shown = home.by(&other, "dispatch.inbox", inbox);
    assert_eq!(shown["wakes"], json!(desk.waits(1)));
}

/// Every member holds the wake by its role now, and on a task the body takes what it took before: only the agent's own
/// Accepted fact. The resident took the task up; a wake of the other member for it is refused, whoever of the two asks.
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
    // Who sits there is woken, so the turn was heard.
    home.until("the other's wake", || desk.inbox(&other).pop());
    assert!(desk.inbox(resident).is_empty());

    let turn = home.tells(main, resident, "is the gate shut?");
    let wake = desk.waits(1).remove(0);
    let row = turn_row_key(read(&main.id), read(&turn));
    assert_eq!(wake["cause"], json!({"kind": TABLE_TURN, "row": row}));
    let started = desk.launcher().next().unwrap();
    assert_eq!((&started.wake, &*started.session.name), (&wake, "main"));
}

#[test]
fn the_inbox_gives_the_wakes_from_a_cursor_oldest_first_with_cause_and_class() {
    let desk = Desk::with(BOOKS);
    let (home, resident) = (&desk.home, &desk.resident);
    // The host may write a wake before a pass moves the clock, and wakes of one moment come by their ids, which are new
    // in every run. So the clock goes on before each next cause: each wake is later than the one before it.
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
