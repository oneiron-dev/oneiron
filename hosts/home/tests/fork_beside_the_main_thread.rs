//! Forks share one seat and key folder. Each session owns its turn and the notes it writes.
use crate::kept::{Kept, open_turn, write_note};
use host_home::linked::linked;
use host_node::hook::{REPLY_VIEW_VAR, WROTE, utc_text};
use proofs_host::program::{Seat, fed, note, said, text, with};
use proofs_host::seats::{Served, id};
use serde_json::{Value, json};

struct Process {
    session: &'static str,
    place: Value,
    room: Value,
}

struct Fork {
    process: Process,
    task: Value,
    line: &'static str,
}

struct Desk {
    home: Served,
    resident: Seat,
    main: Process,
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

    fn hook(&self, of: &Process, args: &[&str], event: &str) -> String {
        let home = &self.home;
        let mut hook = home.hook_at(&self.resident, &of.place, &of.room, args);
        let ended = fed(hook.env(REPLY_VIEW_VAR, "whole"), event.as_bytes());
        assert!(ended.stderr.is_empty(), "{ended:?}");
        said(ended)
    }

    fn start(&self, of: &Process, asked: &str) -> String {
        let table = self.home.place.to_string();
        let session = of.session;
        let shown = self.hook(
            of,
            &[
                "start",
                "--session",
                session,
                "--query",
                asked,
                "--table",
                &table,
            ],
            "",
        );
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

    fn turn(&self, of: &Process, turn: &str) -> Kept {
        let args = json!({"room":of.room,"turn":turn});
        let read = self.home.owner_at(&of.place, "talk.read.turn", args);
        Kept::from_turn(&read["turn"])
    }

    fn line(&self, fork: &Fork) -> String {
        let process = &fork.process;
        let since = utc_text(
            self.turn(process, &open_turn(&self.resident, process.session))
                .at
                / 1_000,
        );
        let (room, asked) = (text(&process.room), fork.line);
        format!(
            "- another session of yours ({}) has its turn open in room {room} since {since}, asked: {asked}",
            process.session
        )
    }

    fn writes(&self, of: &Process, title: &str) -> String {
        write_note(
            &self.home,
            &self.resident,
            &of.place,
            of.session,
            note("research", title, title, &[]),
        )
    }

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
            format!("- note {}: \"{so_far}\"", &written),
        ] {
            assert!(shown.contains(&part), "{part}\n{shown}");
        }
    }
}

fn elsewhere(shown: &str) -> Vec<&str> {
    shown
        .lines()
        .filter(|line| line.contains("another session of yours"))
        .collect()
}

#[test]
fn each_start_of_the_main_thread_shows_the_forks_task_its_newest_note_and_its_open_turn() {
    let desk = Desk::new();
    let fork = desk.fork("fork", "mend the lock");
    let (main, beside) = (&desk.main, &fork.process);
    desk.start(beside, fork.line);
    let forked = open_turn(&desk.resident, beside.session);
    desk.is_asked_beside(&fork, "how far is it?", "the lock is off its hinge");
    desk.end(main, "how far is it?", "it has begun");
    assert_eq!(desk.turn(beside, &forked).end, "Incomplete");

    let accepted = json!({"task": fork.task});
    let taken = desk.home.by(&desk.resident, "tasks.accept", accepted);
    desk.is_asked_beside(&fork, "and now?", "a new spring is in");
    let answered = open_turn(&desk.resident, main.session);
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
    assert!(elsewhere(&shown).is_empty());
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
        assert!(elsewhere(&shown).is_empty());
    }
    let turns = forks.each_ref().map(|fork| {
        desk.start(&fork.process, fork.line);
        open_turn(&desk.resident, fork.process.session)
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
        let answered = open_turn(&desk.resident, main.session);
        lines.remove(0);
        desk.end(&fork.process, fork.line, "it is done");
        let after = ["Complete", ["Incomplete", "Complete"][closed]];
        assert_eq!(ends(), after);
        assert_eq!(desk.turn(main, &answered).end, "Incomplete");
        desk.end(main, "how far are they?", "on their way");
        assert_eq!(ends(), after);
    }
    let shown = desk.start(main, "are they done?");
    assert!(elsewhere(&shown).is_empty());
}

#[test]
fn a_note_the_fork_wrote_is_booked_in_the_forks_turn_only() {
    let desk = Desk::new();
    let fork = desk.fork("fork", "mend the lock");
    let (main, beside) = (&desk.main, &fork.process);
    desk.start(main, "how is the gate?");
    desk.start(beside, fork.line);
    let (answered, forked) = (
        open_turn(&desk.resident, main.session),
        open_turn(&desk.resident, beside.session),
    );
    let written = desk.writes(beside, "the lock is off its hinge");
    let wrote = format!("{WROTE}research {}", &written);

    desk.end(main, "how is the gate?", "it is in hand");
    let answered = desk.turn(main, &answered);
    answered.complete(&[], &[&written]);
    desk.end(beside, fork.line, "the lock turns");
    let forked = desk.turn(beside, &forked);
    assert_eq!(forked.end, "Complete");
    assert_eq!(forked.words.matches(&wrote).count(), 1, "{}", forked.words);
}
