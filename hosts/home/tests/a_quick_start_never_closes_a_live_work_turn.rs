//! A start closes the turn of another session of the seat as ended without an end only by a fact it can check, and
//! never one whose harness it took wrongly (row hook-start-names-its-harness). The race of 29 Dec 2026: a company box's
//! hook start ran through ssh, its mark named a process that ended with the ssh command, and 3 s later a quick start of
//! the same key closed the live work turn.
//! - A harness read from the start's ancestors that ends right after the start: its turn stays open through the grace.
//! - A harness named to the start (`ONEIRON_HARNESS_PID`): its turn stays open while it lives, and is closed as soon as
//!   it is gone.
//! - A work turn's mark (`ONEIRON_MARK_SCOPE=work`) is never closed by a start of another scope, past the grace too;
//!   the next work start closes it.
use host_node::hook::{ENDED_WITHOUT_END_MARK, HARNESS_GONE_GRACE_SECONDS, OPEN_TURNS};
use proofs_host::program::{Home, Seat};
use proofs_host::sessions::Room;
use serde_json::Value;
use std::fs;
use std::process::{Child, Command};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// A harness that runs the hook with the words `named` before it and is gone: it names nothing of itself.
fn harness(named: &str) -> String {
    format!("#!/bin/sh\n{named} \"$@\"\n")
}

struct Desk {
    home: Home,
    seat: Seat,
    room: Room,
}

impl Desk {
    fn new() -> Desk {
        let home = Home::with(&["notes", "talk", "tasks"]);
        home.never_ask();
        let seat = home.seat("seat");
        home.member(&seat);
        let room = home.room_at(&home.place, &[&seat]);
        Desk { home, seat, room }
    }

    /// The start of session `name`, its harness the script `under` (none: this test's process).
    fn start(&self, name: &str, under: Option<&str>) {
        let session = self
            .home
            .session(&self.seat, &self.room, name, "mend the gate");
        #[cfg(target_os = "macos")]
        crate::mac_session::start(&session, under);
        #[cfg(not(target_os = "macos"))]
        match under {
            Some(harness) => session.start_under(harness),
            None => session.start(),
        };
    }

    /// The turn the start of session `name` opened, as the room holds it now.
    fn turn(&self, name: &str) -> Value {
        let turns = self.home.turns(&self.room.id, 40)["turns"].take();
        let opened = format!("session: {name}");
        let of = |t: &&Value| {
            let first = t["messages"][0]["text"].as_str();
            first.is_some_and(|m| m.lines().any(|line| line == opened))
        };
        let found = turns.as_array().unwrap().iter().find(of).cloned();
        found.unwrap_or_else(|| panic!("no turn of {name}: {turns}"))
    }

    fn is_open(&self, name: &str) -> bool {
        self.turn(name)["end"] == "Incomplete"
    }

    fn ended_without_an_end(&self, name: &str) -> bool {
        let turn = self.turn(name);
        turn["end"] == "Complete"
            && turn["messages"]
                .to_string()
                .contains(ENDED_WITHOUT_END_MARK)
    }

    /// The mark of session `name` in the key folder.
    fn mark(&self, name: &str) -> std::path::PathBuf {
        let hex: String = name.bytes().map(|b| format!("{b:02x}")).collect();
        self.seat.folder.join(OPEN_TURNS).join(hex)
    }

    /// The mark of session `name` as if its start had been past the grace ago.
    fn ages(&self, name: &str) {
        let file = self.mark(name);
        let marked = fs::read_to_string(&file).unwrap();
        let then = SystemTime::now() - Duration::from_secs(HARNESS_GONE_GRACE_SECONDS + 5);
        let then = then.duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let mut lines: Vec<String> = marked.lines().map(str::to_owned).collect();
        lines[1] = then.to_string();
        fs::write(file, lines.join("\n") + "\n").unwrap();
    }
}

/// A process that lives until it is killed: a harness that goes on.
fn lasting() -> Child {
    Command::new("/bin/sleep").arg("600").spawn().unwrap()
}

#[test]
fn a_harness_that_ends_with_its_start_leaves_its_turn_open_through_the_grace() {
    let desk = Desk::new();
    desk.start("work", Some(&harness("")));
    #[cfg(target_os = "macos")]
    crate::mac_session::gone(&desk.seat, "work", false);
    let mark = fs::read_to_string(desk.mark("work")).unwrap();
    assert!(!mark.contains("harness-source "), "{mark}");
    // The quick start of the same key in the same room, 3 s later as on 29 Dec: the turn stays open.
    desk.start("talk", None);
    assert!(desk.is_open("work"));
    // Past the grace, a start closes it as before.
    desk.ages("work");
    desk.start("talk-again", None);
    assert!(desk.ended_without_an_end("work"), "{}", desk.turn("work"));
}

#[test]
fn a_named_harness_keeps_its_turn_open_while_it_lives_and_not_a_moment_longer() {
    let desk = Desk::new();
    let mut box_script = lasting();
    let named = format!("ONEIRON_HARNESS_PID={}", box_script.id());
    #[cfg(target_os = "macos")]
    let named = format!("ONEIRON_HARNESS_MACHINE=remote {named}");
    desk.start("work", Some(&harness(&named)));
    #[cfg(target_os = "macos")]
    crate::mac_session::kept(&desk.seat, "work");
    let mark = fs::read_to_string(desk.mark("work")).unwrap();
    #[cfg(not(target_os = "macos"))]
    let line = format!("harness {}/", box_script.id());
    #[cfg(target_os = "macos")]
    let line = "harness far remote".to_owned();
    assert!(
        mark.contains(&line) && mark.contains("harness-source explicit"),
        "{mark}"
    );
    // The start's own wrapper is gone; the harness named lives, past the grace too.
    desk.start("talk", None);
    desk.ages("work");
    desk.start("talk-again", None);
    assert!(desk.is_open("work"));
    // Gone: the next start closes it, in the grace or not.
    box_script.kill().unwrap();
    box_script.wait().unwrap();
    #[cfg(target_os = "macos")]
    crate::mac_session::expired(&desk.seat, "work");
    desk.start("talk-once-more", None);
    assert!(desk.ended_without_an_end("work"), "{}", desk.turn("work"));
}

#[test]
fn a_room_start_never_closes_a_work_turn_and_the_next_work_start_does() {
    let desk = Desk::new();
    desk.start("work", Some(&harness("ONEIRON_MARK_SCOPE=work")));
    #[cfg(target_os = "macos")]
    crate::mac_session::gone(&desk.seat, "work", false);
    let mark = fs::read_to_string(desk.mark("work")).unwrap();
    assert!(mark.lines().any(|l| l == "scope work"), "{mark}");
    // Its harness is gone and the grace is over: a start of the default scope leaves it all the same.
    desk.ages("work");
    desk.start("talk", None);
    assert!(desk.is_open("work"));
    // A work start of another session closes it.
    desk.start("work-next", Some(&harness("ONEIRON_MARK_SCOPE=work")));
    assert!(desk.ended_without_an_end("work"), "{}", desk.turn("work"));
    // A turn of the default scope is no work start's to close.
    let mut talk = lasting();
    desk.start(
        "talk-held",
        Some(&harness(&format!("ONEIRON_HARNESS_PID={}", talk.id()))),
    );
    talk.kill().unwrap();
    talk.wait().unwrap();
    #[cfg(target_os = "macos")]
    crate::mac_session::gone(&desk.seat, "talk-held", true);
    desk.start("work-last", Some(&harness("ONEIRON_MARK_SCOPE=work")));
    assert!(desk.is_open("talk-held"));
}
