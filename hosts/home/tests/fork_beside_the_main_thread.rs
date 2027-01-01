//! One resident answers in its own room, its main thread, while a fork of it works a task in another room. The fork is
//! a second session of the same key, which the resident's own harness starts: one person with one key folder, and two
//! processes of it, each under a session of its own. The harness is a stand-in, the test itself: it runs the two hooks
//! of each process. No model and no network is reached.

use core_pack_api::base::hex;
use host_home::linked::linked;
use host_node::door::DOOR_VAR;
use host_node::hook::{OPEN_TURNS, REPLY_VIEW_VAR, SESSION_VAR, WROTE, utc_text};
use proofs_host::program::{Seat, fed, note, said, text, with};
use proofs_host::seats::{Served, id};
use serde_json::{Value, json};

/// One process of the resident: its session, and the room it sits in with that room's place.
struct Process {
    session: &'static str,
    place: Value,
    room: Value,
}

/// A second process of the resident, and the task it works on.
struct Fork {
    process: Process,
    task: Value,
    line: &'static str,
}

struct Desk {
    home: Served,
    resident: Seat,
    /// Its main thread.
    main: Process,
}

/// A turn as the vault holds it.
struct Turn {
    end: String,
    at: u64,
    words: String,
}

impl Desk {
    fn new() -> Desk {
        let home = Served::with(linked, "notes talk tasks");
        home.never_ask();
        let resident = home.seat("resident");
        home.member(&resident);
        let main = Process {
            session: "main",
            place: home.place.clone(),
            room: home.room(&[&resident]),
        };
        Desk {
            home,
            resident,
            main,
        }
    }

    /// A fork under `session` in a room of its own, which stands inside the resident's place (a place holds one room),
    /// and the task it works on, given to the resident by name.
    fn fork(&self, session: &'static str, line: &'static str) -> Fork {
        let home = &self.home;
        let place = with(&home.place, json!({"relationship": {"One": id(session)}}));
        let room = home.owner_at(&place, "scope.make_room", Value::Null);
        let join = json!({"room": room, "who": self.resident.id, "history": "Full", "role": null});
        home.owner_at(&place, "scope.add_to_room", join);
        Fork {
            process: Process {
                session,
                place,
                room,
            },
            task: home.task(&home.place, line, Some(&self.resident), json!({})),
            line,
        }
    }

    /// What a hook of one of the resident's processes prints. Full ids are asked for: the vault's own.
    fn hook(&self, of: &Process, args: &[&str], event: &str) -> String {
        let home = &self.home;
        let mut hook = home.hook_at(&self.resident, &of.place, &of.room, args);
        let ended = fed(hook.env(REPLY_VIEW_VAR, "whole"), event.as_bytes());
        assert!(ended.stderr.is_empty(), "{ended:?}");
        said(ended)
    }

    fn start(&self, of: &Process, asked: &str) -> String {
        let table = self.home.place.to_string();
        let args = [
            "start",
            "--session",
            of.session,
            "--query",
            asked,
            "--table",
            &table,
        ];
        let shown = self.hook(of, &args, "");
        #[cfg(target_os = "macos")]
        if of.session != self.main.session {
            crate::mac_session::kept(&self.resident, of.session);
        }
        shown
    }

    fn end(&self, of: &Process, asked: &str, said: &str) {
        let stop = json!({
            "hook_event_name": "Stop", "session_id": of.session, "asked": asked, "said": said,
        });
        self.hook(of, &["end"], &stop.to_string());
    }

    /// The turn a process has open, as its mark in the resident's one key folder names it.
    fn open(&self, of: &Process) -> String {
        let marks = self.resident.folder.join(OPEN_TURNS);
        let mark = marks.join(hex::encode(of.session.as_bytes()));
        let mark = std::fs::read_to_string(mark).unwrap();
        let turn = mark.lines().find_map(|line| line.strip_prefix("turn "));
        turn.unwrap().to_string()
    }

    fn turn(&self, of: &Process, turn: &str) -> Turn {
        let args = json!({"room": of.room, "turn": turn});
        let turn = self.home.owner_at(&of.place, "talk.read.turn", args)["turn"].take();
        let messages = turn["messages"].as_array().unwrap().iter();
        let words: Vec<&str> = messages.map(|message| text(&message["text"])).collect();
        Turn {
            end: text(&turn["end"]).to_string(),
            at: turn["row"]["at"].as_u64().unwrap(),
            words: words.join("\n"),
        }
    }

    /// The one line that names the open turn of a fork: its room, since when, and what it was asked.
    fn line(&self, fork: &Fork) -> String {
        let process = &fork.process;
        let since = utc_text(self.turn(process, &self.open(process)).at / 1_000);
        let (room, asked) = (text(&process.room), fork.line);
        format!(
            "- another session of yours ({}) has its turn open in room {room} since {since}, asked: {asked}",
            process.session
        )
    }

    /// A note that a process of the resident writes where it sits, through the one key folder: its id.
    fn writes(&self, of: &Process, title: &str) -> Value {
        let note = with(
            &note("research", title, title, &[]),
            json!({"source": "Observed"}),
        );
        let mut call = self.home.program();
        call.env(DOOR_VAR, &self.home.seats)
            .env(SESSION_VAR, of.session)
            .arg("--as")
            .arg(&self.resident.folder)
            .args(["call", "notes.create", &note.to_string()])
            .args(["--place", &of.place.to_string()]);
        let made: Value = serde_json::from_str(&said(call.output().unwrap())).unwrap();
        made["output"]["note"].clone()
    }

    /// The main thread is asked something while the fork has its turn open. Its start shows the task as it stands by
    /// then, the newest note the fork wrote, and the one line of the fork's turn.
    fn is_asked_beside(&self, fork: &Fork, asked: &str, so_far: &str) {
        let written = self.writes(&fork.process, so_far);
        let shown = self.start(&self.main, asked);
        assert_eq!(elsewhere(&shown), [self.line(fork)]);
        let task = json!({"task": fork.task});
        let seen = self.home.by(&self.resident, "tasks.get", task);
        let state = text(&seen["state"]).to_lowercase();
        for part in [
            format!(
                "- task {} given to you by name at the table, {state}: {}",
                text(&fork.task),
                fork.line
            ),
            format!("- note {}: \"{so_far}\"", text(&written)),
        ] {
            assert!(shown.contains(&part), "{part}\n{shown}");
        }
    }
}

/// The lines of a start that name an open turn of another session.
fn elsewhere(shown: &str) -> Vec<&str> {
    let lines = shown.lines();
    lines
        .filter(|line| line.contains("another session of yours"))
        .collect()
}

/// The main thread answers twice while the fork works on its task. The fork ends while the second answer is still on
/// its way, and cuts nothing of it; the start after that names its turn no more.
#[test]
fn each_start_of_the_main_thread_shows_the_forks_task_its_newest_note_and_its_open_turn() {
    let desk = Desk::new();
    let fork = desk.fork("fork", "mend the lock");
    let (main, beside) = (&desk.main, &fork.process);
    desk.start(beside, fork.line);
    let forked = desk.open(beside);
    desk.is_asked_beside(&fork, "how far is it?", "the lock is off its hinge");
    desk.end(main, "how far is it?", "it has begun");
    assert_eq!(desk.turn(beside, &forked).end, "Incomplete");

    let accepted = json!({"task": fork.task});
    let taken = desk.home.by(&desk.resident, "tasks.accept", accepted);
    desk.is_asked_beside(&fork, "and now?", "a new spring is in");
    let answered = desk.open(main);
    let finished = json!({
        "task": fork.task, "attempt": taken["attempt"], "result": "the lock turns", "behind": null, "judged": null,
    });
    desk.home.by(&desk.resident, "tasks.finish", finished);
    desk.end(beside, fork.line, "the lock turns");
    assert_eq!(desk.turn(beside, &forked).end, "Complete");
    assert_eq!(desk.turn(main, &answered).end, "Incomplete");
    desk.end(main, "and now?", "nearly there");
    assert_eq!(desk.turn(main, &answered).end, "Complete");

    let shown = desk.start(main, "is it done?");
    assert_eq!(elsewhere(&shown), [""; 0]);
}

#[test]
fn two_forks_of_one_resident_each_close_their_own_turn_and_the_main_thread_names_both() {
    let desk = Desk::new();
    let main = &desk.main;
    let forks = [("one", "mend the lock"), ("two", "trim the lamp")];
    let forks = forks.map(|(session, line)| desk.fork(session, line));
    // Its own turn is no other session's, neither the open one nor the one it goes on from.
    for _ in 0..2 {
        let shown = desk.start(main, "what is to be done?");
        assert_eq!(elsewhere(&shown), [""; 0]);
    }
    let turns = forks.each_ref().map(|fork| {
        desk.start(&fork.process, fork.line);
        desk.open(&fork.process)
    });
    let ends = || {
        let turns = forks.iter().zip(&turns);
        let ends = turns.map(|(fork, turn)| desk.turn(&fork.process, turn).end);
        ends.collect::<Vec<_>>()
    };
    let mut lines = forks.each_ref().map(|fork| desk.line(fork)).to_vec();
    for (closed, fork) in forks.iter().enumerate() {
        let shown = desk.start(main, "how far are they?");
        assert_eq!(elsewhere(&shown), lines);
        let answered = desk.open(main);
        lines.remove(0);
        desk.end(&fork.process, fork.line, "it is done");
        let after = ["Complete", ["Incomplete", "Complete"][closed]];
        assert_eq!(ends(), after);
        assert_eq!(desk.turn(main, &answered).end, "Incomplete");
        desk.end(main, "how far are they?", "on their way");
        assert_eq!(ends(), after);
    }
    let shown = desk.start(main, "are they done?");
    assert_eq!(elsewhere(&shown), [""; 0]);
}

#[test]
fn a_note_the_fork_wrote_is_booked_in_the_forks_turn_only() {
    let desk = Desk::new();
    let fork = desk.fork("fork", "mend the lock");
    let (main, beside) = (&desk.main, &fork.process);
    desk.start(main, "how is the gate?");
    desk.start(beside, fork.line);
    let (answered, forked) = (desk.open(main), desk.open(beside));
    let written = desk.writes(beside, "the lock is off its hinge");
    let wrote = format!("{WROTE}research {}", text(&written));

    desk.end(main, "how is the gate?", "it is in hand");
    let answered = desk.turn(main, &answered);
    assert_eq!(answered.end, "Complete");
    assert!(
        !answered.words.contains(text(&written)),
        "{}",
        answered.words
    );
    desk.end(beside, fork.line, "the lock turns");
    let forked = desk.turn(beside, &forked);
    assert_eq!(forked.end, "Complete");
    assert_eq!(forked.words.matches(&wrote).count(), 1, "{}", forked.words);
}
