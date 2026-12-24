//! A harness session that goes on to another ask, or whose hooks go missing, finishes the turn it opened for that
//! very ask and no other; what was lost on the way is said at the next start, and stands in the room as not kept.
use host_node::door::DOOR_VAR;
use host_node::hook::{
    BEAT_BOUND_SECONDS, CUT, DOOR_SESSION, ENDED_WITHOUT_END_MARK, GIVEN_AT_DOOR, OPEN_TURNS,
    REPLY_VIEW_VAR, SESSION_VAR, UNREAD, WROTE,
};
use proofs_host::program::{Home, Seat, fed, note, said, text, with, world};
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

struct Desk {
    home: Home,
    seat: Seat,
    place: Value,
    room: Value,
}

impl Desk {
    fn new() -> Desk {
        // Its starts are asked for full ids, which are held against the turns' own.
        let home = Home::with_env(&["notes", "talk"], &[(REPLY_VIEW_VAR, "whole")]);
        home.never_ask();
        let seat = home.seat("seat");
        home.member(&seat);
        let room = home.room(&[&seat]);
        Desk {
            place: home.place.clone(),
            room,
            seat,
            home,
        }
    }

    /// A hook of a session: what it prints and what it complains of.
    fn hook(&self, args: &[&str], event: &str) -> (String, String) {
        let ended = fed(
            &mut self.home.hook_at(&self.seat, &self.place, &self.room, args),
            event.as_bytes(),
        );
        assert!(ended.status.success(), "{ended:?}");
        (
            String::from_utf8(ended.stdout).unwrap(),
            String::from_utf8(ended.stderr).unwrap(),
        )
    }

    fn start(&self, session: &str, asked: &str) -> String {
        let (shown, wrong) = self.hook(&["start", "--session", session, "--query", asked], "");
        assert_eq!(wrong, "");
        shown
    }

    fn end(&self, session: &str, asked: &str, said: &str) {
        let event =
            json!({"hook_event_name": "Stop", "session_id": session, "asked": asked, "said": said});
        self.hook(&["end", "--session", session], &event.to_string());
    }

    fn event(&self, name: &str, session: &str) -> (String, String) {
        let hook = if name == "SessionStart" {
            "start"
        } else {
            "end"
        };
        let event = json!({"hook_event_name": name, "session_id": session, "error": "rate_limit"});
        self.hook(&[hook], &event.to_string())
    }

    /// The file that says which turn a session has open.
    fn mark(&self, session: &str) -> PathBuf {
        let name: String = session.bytes().map(|byte| format!("{byte:02x}")).collect();
        self.seat.folder.join(OPEN_TURNS).join(name)
    }

    /// The turn a session has open.
    fn open(&self, session: &str) -> String {
        let mark = fs::read_to_string(self.mark(session)).unwrap();
        mark.lines()
            .find_map(|line| line.strip_prefix("turn "))
            .unwrap()
            .to_string()
    }

    /// How a turn stands in its room, and its words.
    fn turn(&self, turn: &str) -> (String, String) {
        let read = json!({"room": self.room, "turn": turn});
        let turn = self.home.owner_at(&self.place, "talk.read.turn", read)["turn"].take();
        let words = turn["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|message| text(&message["text"]));
        (
            text(&turn["end"]).to_string(),
            words.collect::<Vec<_>>().join("\n"),
        )
    }

    /// The turn was left by its session: open, and marked as not kept.
    fn lost(&self, turn: &str) {
        let (end, words) = self.turn(turn);
        assert!(
            end == "Incomplete" && words.contains(UNREAD),
            "{end}: {words}"
        );
    }

    /// The turn was cut by the next ask of its session: closed as that, and as no loss.
    fn cut(&self, turn: &str) {
        let (end, words) = self.turn(turn);
        assert!(
            end == "Incomplete" && words.contains(CUT) && !words.contains(UNREAD),
            "{end}: {words}"
        );
    }

    fn finished(&self, turn: &str, said: &str) {
        let (end, words) = self.turn(turn);
        assert!(end == "Complete" && words.contains(said), "{end}: {words}");
        assert_eq!(words.matches("asked: ").count(), 1, "{words}");
    }
}

/// The next start names the turn that was cut.
fn told(shown: &str, turn: &str) {
    assert!(
        shown.contains(turn) && shown.contains("NOT Complete") && shown.contains("was cut by"),
        "{shown}"
    );
}

#[test]
fn resumed_opening() {
    let desk = Desk::new();
    let long = "Reconcile the ledger of the warehouse. ".repeat(70);
    let [first, second] = ["ALPHA", "BETA"].map(|crate_| format!("{long}{crate_}"));
    desk.start("s", &first);
    let alpha = desk.open("s");
    assert!(
        !fs::read_to_string(desk.mark("s"))
            .unwrap()
            .contains("ALPHA"),
        "the mark holds no words"
    );
    desk.start("t", "beside it");
    let beside = desk.open("t");
    told(&desk.start("s", &second), &alpha);
    let beta = desk.open("s");

    // The late end of the first ask ends neither the second nor the other session's.
    desk.end("s", &first, "late words");
    desk.cut(&alpha);
    for open in [&beta, &beside] {
        assert_eq!(desk.turn(open).0, "Incomplete");
    }
    // An end whose start was dropped is a turn of its own, and leaves the open one alone.
    desk.end("t", "never started", "said all the same");
    assert_eq!(desk.open("t"), beside);
    desk.end("s", &second, "counted");
    desk.finished(&beta, "counted");
    assert!(!desk.turn(&alpha).1.contains("counted") && !desk.mark("s").exists());
    // By D1 (part D rule 1 of fix-hold-2), the dropped-start ask above recorded a cut on beside's
    // mark, so no later end completes beside — not even one carrying beside's own ask words.
    // The end "beside it"/"done" is kept as a Complete turn of its own, and session t's next start
    // closes beside as cut.
    desk.end("t", "beside it", "done");
    assert!(!desk.turn(&beside).1.contains("done"));
    told(&desk.start("t", "after beside"), &beside);
    desk.cut(&beside);
    let turns = desk.home.turns(&desk.room, 20)["turns"].take();
    let turns = turns.as_array().unwrap();
    let own = turns
        .iter()
        .find(|turn| turn.to_string().contains("said all the same"))
        .unwrap();
    assert_eq!(own["end"], "Complete");
    let own_done = turns
        .iter()
        .find(|turn| {
            turn["turn"].as_str() != Some(beside.as_str())
                && turn.to_string().contains("beside it")
                && turn.to_string().contains("done")
        })
        .unwrap();
    assert_eq!(own_done["end"], "Complete");

    // The end of a session that never started names what that session wrote, once.
    let words = note("observation", "Lock", "The lock of the gate is mended", &[]);
    let words = with(&words, json!({"source": "Observed"})).to_string();
    let mut write = desk.home.program();
    write.env(DOOR_VAR, &desk.home.seats).env(SESSION_VAR, "u");
    write.arg("--as").arg(&desk.seat.folder);
    write.args(["call", "notes.create", &words]);
    let made = write.args(["--place", &desk.place.to_string()]).output();
    let made: Value = serde_json::from_str(&said(made.unwrap())).unwrap();
    desk.end("u", "unheard", "it is mended");
    desk.end("u", "unheard again", "nothing more");
    let turns = desk.home.turns(&desk.room, 20).to_string();
    let written = format!("{WROTE}observation {}", text(&made["output"]["note"]));
    assert_eq!(turns.matches(&written).count(), 1, "{turns}");

    // Of two openings for the same ask the newest is ended, also by a harness that does not repeat the ask.
    desk.start("s", "again");
    let older = desk.open("s");
    desk.start("s", "again");
    let newest = desk.open("s");
    let stop = json!({"hook_event_name": "Stop", "session_id": "s", "last_assistant_message": "the newest"});
    desk.hook(&["end"], &stop.to_string());
    desk.finished(&newest, "the newest");
    assert_eq!(desk.turn(&older).0, "Incomplete");
}

/// While the vault cannot be reached the interruption waits beside the key; no late end turns it into an answer.
#[test]
fn an_interruption_while_the_vault_is_away_is_told_later() {
    let mut desk = Desk::new();
    desk.start("s", "before");
    let before = desk.open("s");
    desk.home.stop();
    let (_, wrong) = desk.hook(&["start", "--session", "s", "--query", "meanwhile"], "");
    assert!(!wrong.is_empty() && !desk.mark("s").exists());
    desk.home.open();
    desk.end("s", "before", "late words");
    assert_eq!(desk.turn(&before).0, "Incomplete");
    told(&desk.start("s", "after"), &before);
    desk.cut(&before);
}

/// A start with no ask is taken up by the first ask of its own session; one given at the door, by the first start in
/// its own room. Nothing takes up one that was passed by.
#[test]
fn an_opening_without_an_ask_is_taken_up_once() {
    let mut desk = Desk::new();
    desk.event("SessionStart", "s");
    let opened = desk.open("s");
    desk.end("s", "the first ask", "the first answer");
    assert!(desk.turn(&opened).1.contains("the first answer"));
    desk.event("SessionStart", "s");
    let passed = desk.open("s");
    desk.start("s", "another");
    desk.end("s", "another", "done");
    desk.end("s", "a dropped start's", "its own");
    assert_eq!(desk.turn(&passed).0, "Incomplete");

    let door = format!("{DOOR_SESSION}9001-abcd");
    desk.start(&door, "");
    let given = desk.open(&door);
    let here = (desk.place.clone(), desk.room.clone());
    desk.place = world();
    desk.room = desk
        .home
        .owner_at(&desk.place, "scope.make_room", Value::Null);
    let join = json!({"room": desk.room, "who": desk.seat.id, "history": "Full", "role": null});
    desk.home.member_at(&desk.seat, &desk.place);
    desk.home.owner_at(&desk.place, "scope.add_to_room", join);
    assert!(
        !desk
            .start("elsewhere", "in another room")
            .contains(GIVEN_AT_DOOR)
    );
    (desk.place, desk.room) = here;
    assert!(desk.start("s", "taken").contains(GIVEN_AT_DOOR));
    assert!(desk.open("s") == given && !desk.mark(&door).exists());
    desk.end("s", "taken", "answered at the door's");
    let (end, words) = desk.turn(&given);
    assert!(end == "Complete" && words.contains("answered at the door's"));
}

/// A harness that fails or is killed leaves no turn open for ever.
#[test]
fn a_failed_or_killed_harness_ends_its_turn() {
    let desk = Desk::new();
    desk.start("s", "fails");
    let failed = desk.open("s");
    assert!(
        desk.event("StopFailure", "s")
            .1
            .contains("hook.transcript_unread")
    );
    desk.lost(&failed);
    assert!(desk.turn(&failed).1.contains("StopFailure") && !desk.mark("s").exists());

    desk.start("dead", "killed");
    let killed = desk.open("dead");
    let mark = fs::read_to_string(desk.mark("dead")).unwrap();
    let gone = mark.lines().map(|line| {
        if line.starts_with("harness ") {
            "harness 999999999/1\n".into()
        } else {
            format!("{line}\n")
        }
    });
    fs::write(desk.mark("dead"), gone.collect::<String>()).unwrap();
    let aged = SystemTime::now() - Duration::from_secs(BEAT_BOUND_SECONDS + 30);
    let mark = fs::OpenOptions::new()
        .write(true)
        .open(desk.mark("dead"))
        .unwrap();
    mark.set_modified(aged).unwrap();
    desk.start("s", "the next");
    let (end, words) = desk.turn(&killed);
    assert!(
        end == "Complete" && words.contains(ENDED_WITHOUT_END_MARK) && !desk.mark("dead").exists(),
        "{words}"
    );
}
