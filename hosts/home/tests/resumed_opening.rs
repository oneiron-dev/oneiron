//! A harness session that goes on to another ask, or whose hooks go missing, finishes the turn it opened for that
//! very ask and no other; what was lost on the way is said at the next start, and stands in the room as not kept.
use host_mcp::{DOOR_START, START_FIELD};
use host_node::door::DOOR_VAR;
use host_node::hook::{
    BEAT_BOUND_SECONDS, CUT, DIED, DOOR_SESSION, ENDED_WITHOUT_END, ENDED_WITHOUT_END_MARK,
    GIVEN_AT_DOOR, HARNESS_DIED, HARNESS_GONE_GRACE_SECONDS, OPEN_TURNS, PLACE_VAR, REPLY_VIEW_VAR,
    ROOM_VAR, SESSION_VAR, UNREAD, WROTE,
};
use proofs_host::mcp::Mcp;
use proofs_host::program::{Home, Seat, fed, note, said, text, with, world};
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

struct Desk {
    home: Home,
    seat: Seat,
    place: Value,
    room: Value,
}

impl Desk {
    fn new() -> Desk {
        Self::with_env(&[])
    }

    fn with_env(extra: &[(&str, &str)]) -> Desk {
        // Its starts are asked for full ids, which are held against the turns' own.
        let mut env = vec![(REPLY_VIEW_VAR, "whole")];
        env.extend_from_slice(extra);
        let home = Home::with_env(&["notes", "talk"], &env);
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

    /// A hook of a session at `(place, room)` with extra environment variables.
    fn hook_env(
        &self,
        place: &Value,
        room: &Value,
        args: &[&str],
        event: &str,
        env: &[(&str, &str)],
    ) -> (String, String) {
        let mut command = self.home.hook_at(&self.seat, place, room, args);
        command.envs(env.iter().copied());
        let ended = fed(&mut command, event.as_bytes());
        assert!(ended.status.success(), "{ended:?}");
        (
            String::from_utf8(ended.stdout).unwrap(),
            String::from_utf8(ended.stderr).unwrap(),
        )
    }

    /// Another room of this seat, in a place of its own.
    fn beside(&self) -> (Value, Value) {
        let place = world();
        let room = self.home.owner_at(&place, "scope.make_room", Value::Null);
        let join = json!({"room": room, "who": self.seat.id, "history": "Full", "role": null});
        self.home.member_at(&self.seat, &place);
        self.home.owner_at(&place, "scope.add_to_room", join);
        (place, room)
    }

    /// All turn ids in `(place, room)`.
    fn turns_in(&self, place: &Value, room: &Value) -> Vec<String> {
        let read = json!({"room": room, "after": null, "rows": 20});
        let page = self.home.owner_at(place, "talk.read.room", read);
        page["turns"]
            .as_array()
            .unwrap()
            .iter()
            .map(|turn| text(&turn["turn"]).to_owned())
            .collect()
    }

    /// Moves a session's open mark back by `secs` seconds (both its start moment and its mtime).
    fn age_mark(&self, session: &str, secs: u64) {
        let path = self.mark(session);
        let text = fs::read_to_string(&path).unwrap();
        let aged = SystemTime::now() - Duration::from_secs(secs);
        let aged_ns = aged.duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let mut lines: Vec<String> = text.lines().map(String::from).collect();
        if lines.len() >= 2 {
            lines[1] = aged_ns.to_string();
        }
        fs::write(&path, format!("{}\n", lines.join("\n"))).unwrap();
        let file = fs::OpenOptions::new().write(true).open(&path).unwrap();
        file.set_modified(aged).unwrap();
    }

    /// Starts the seat's MCP server at `(place, room)` and completes `initialize`.
    fn mcp(&self, place: &Value, room: &Value, extra_env: &[(&str, &str)]) -> (Mcp, Value) {
        let place_text = place.to_string();
        let room_text = text(room);
        let mut env = vec![(PLACE_VAR, place_text.as_str()), (ROOM_VAR, room_text)];
        env.extend_from_slice(extra_env);
        let mut mcp = self
            .home
            .mcp_with_env(&self.seat, &env, &["--reply-budget", "0"]);
        let init = mcp.result(
            "initialize",
            json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "harness", "version": "1"}
            }),
        );
        mcp.tell(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string());
        (mcp, init)
    }

    fn start(&self, session: &str, asked: &str) -> String {
        let (shown, wrong) = self.hook_env(
            &self.place,
            &self.room,
            &["start", "--session", session, "--query", asked],
            "",
            &[],
        );
        assert_eq!(wrong, "");
        shown
    }

    fn end(&self, session: &str, asked: &str, said: &str) {
        let event =
            json!({"hook_event_name": "Stop", "session_id": session, "asked": asked, "said": said});
        self.hook_env(
            &self.place,
            &self.room,
            &["end", "--session", session],
            &event.to_string(),
            &[],
        );
    }

    fn event(&self, name: &str, session: &str) -> (String, String) {
        let hook = if name == "SessionStart" {
            "start"
        } else {
            "end"
        };
        let event = json!({"hook_event_name": name, "session_id": session, "error": "rate_limit"});
        self.hook_env(&self.place, &self.room, &[hook], &event.to_string(), &[])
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
    // With no transcript, the dropped-start end above changed nothing on beside's open mark, so
    // beside's own plain-case end completes beside.
    desk.end("t", "beside it", "done");
    desk.finished(&beside, "done");
    let turns = desk.home.turns(&desk.room, 20)["turns"].take();
    let own = turns
        .as_array()
        .unwrap()
        .iter()
        .find(|turn| turn.to_string().contains("said all the same"))
        .unwrap();
    assert_eq!(own["end"], "Complete");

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
    desk.hook_env(&desk.place, &desk.room, &["end"], &stop.to_string(), &[]);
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
    let (_, wrong) = desk.hook_env(
        &desk.place,
        &desk.room,
        &["start", "--session", "s", "--query", "meanwhile"],
        "",
        &[],
    );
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
    // The dead PID below belongs to this machine even on hosts without /etc/machine-id.
    let machine = tempfile::NamedTempFile::new().unwrap();
    fs::write(machine.path(), "harness-machine").unwrap();
    let desk = Desk::with_env(&[("ONEIRON_MACHINE_ID_PATH", machine.path().to_str().unwrap())]);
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
    // Its harness is gone, and its start was past the grace ago (a harness read from the start's ancestors).
    let began = SystemTime::now() - Duration::from_secs(HARNESS_GONE_GRACE_SECONDS + 5);
    let began = began.duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let gone = mark.lines().enumerate().map(|(n, line)| {
        if line.starts_with("harness ") {
            "harness 999999999/1\n".into()
        } else if n == 1 {
            format!("{began}\n")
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

/// Extracts `<n>` from `(<n> s old, no server took it)` in a start notice naming `session`.
fn open_age_of(shown: &str, session: &str) -> Option<u64> {
    let needle = format!("another session of yours ({session})");
    let line = shown.lines().find(|line| line.contains(&needle))?;
    let (_, after) = line.split_once('(')?;
    let (_, after) = after.split_once('(')?;
    let (secs, _) = after.split_once(" s old, no server took it)")?;
    secs.parse().ok()
}

/// The 0045 shape (row no-clock-closes-a-turn-that-nothing-beats): a far hook start with the server up before the
/// hook, ONE vault call 2,190 s later, and the end named by the harness's own session -> ONE kept turn, no start
/// view of the door's on the reply, and no "ended without an end".
#[test]
fn a_far_start_nobody_took_is_not_gone_by_its_age_and_its_server_takes_it_at_its_first_call() {
    let desk = Desk::new();
    let (mut mcp, init) = desk.mcp(
        &desk.place,
        &desk.room,
        &[("SSH_CONNECTION", "10.0.0.7 4001 10.0.0.1 22")],
    );
    assert!(!init.to_string().contains(DOOR_START), "{init}");

    let (_, wrong) = desk.hook_env(
        &desk.place,
        &desk.room,
        &[
            "start",
            "--session",
            "conv-0045",
            "--query",
            "mend the seawall",
        ],
        "",
        &[("SSH_CONNECTION", "10.0.0.7 4002 10.0.0.1 22")],
    );
    assert_eq!(wrong, "");
    let turn = desk.open("conv-0045");
    let initial_mark = fs::read_to_string(desk.mark("conv-0045")).unwrap();
    assert!(
        initial_mark.contains("harness far ") && !initial_mark.contains("kept by "),
        "{initial_mark}"
    );

    desk.age_mark("conv-0045", 2_190);

    let words = with(
        &note("observation", "Seawall", "Patched the north breach.", &[]),
        json!({"source": "Observed"}),
    );
    let reply = mcp.call("notes_create", json!({"args": words}));
    assert_eq!(reply["isError"], false, "{reply}");
    assert!(
        reply["structuredContent"][START_FIELD].is_null(),
        "reply must carry no start view of the door's: {reply}"
    );
    let reply_text = reply.to_string();
    assert!(
        !reply_text.contains(DOOR_START)
            && !reply_text.to_lowercase().contains("ended without an end"),
        "{reply_text}"
    );
    let kept_mark = fs::read_to_string(desk.mark("conv-0045")).unwrap();
    // Only Linux can name a keeper by its PID and process start time.
    assert_eq!(
        kept_mark.contains("kept by "),
        cfg!(target_os = "linux"),
        "{kept_mark}"
    );
    assert_eq!(desk.turns_in(&desk.place, &desk.room), [turn.clone()]);
    assert_eq!(desk.turn(&turn).0, "Incomplete");
    let note_id = text(&reply["structuredContent"]["output"]["note"]).to_owned();

    drop(mcp);

    let stop = json!({
        "hook_event_name": "Stop",
        "session_id": "conv-0045",
        "asked": "mend the seawall",
        "said": "Seawall patched."
    });
    let (_, wrong) = desk.hook_env(
        &desk.place,
        &desk.room,
        &["end", "--session", "conv-0045"],
        &stop.to_string(),
        &[("SSH_CONNECTION", "10.0.0.7 4003 10.0.0.1 22")],
    );
    assert_eq!(wrong, "");

    assert_eq!(desk.turns_in(&desk.place, &desk.room), [turn.clone()]);
    let (end, words) = desk.turn(&turn);
    assert_eq!(end, "Complete", "{words}");
    assert!(
        words.contains("mend the seawall")
            && words.contains("Seawall patched.")
            && words.contains(&format!("{WROTE}observation {note_id}")),
        "{words}"
    );
    assert!(
        !words.contains(ENDED_WITHOUT_END_MARK)
            && !words.to_lowercase().contains("ended without an end"),
        "{words}"
    );
    assert!(!desk.mark("conv-0045").exists());
}

/// A mark a server took promised to beat: one whose far server stopped beating past `BEAT_BOUND_SECONDS`, or whose
/// local server died, is closed as "ended without an end" just as today.
#[test]
fn a_kept_mark_whose_server_stopped_beating_is_closed_as_today() {
    let desk = Desk::new();

    // 1. Far server that took the mark: open while its beat is fresh, closed once its beat stops past the bound.
    let (_, wrong) = desk.hook_env(
        &desk.place,
        &desk.room,
        &["start", "--session", "kept-far", "--query", "mend the roof"],
        "",
        &[("SSH_CONNECTION", "10.0.0.7 4011 10.0.0.1 22")],
    );
    assert_eq!(wrong, "");
    let far_turn = desk.open("kept-far");
    let mut mark = fs::read_to_string(desk.mark("kept-far")).unwrap();
    mark.push_str("kept by 12345/67 other-machine other-boot\n");
    fs::write(desk.mark("kept-far"), mark).unwrap();

    let shown_fresh = desk.start("probe", "while beating");
    assert!(!shown_fresh.contains(ENDED_WITHOUT_END), "{shown_fresh}");
    assert!(desk.mark("kept-far").exists());
    assert_eq!(desk.turn(&far_turn).0, "Incomplete");
    desk.end("probe", "while beating", "checked");

    desk.age_mark("kept-far", BEAT_BOUND_SECONDS + 30);
    let shown_stale = desk.start("after-far", "after beat stopped");
    assert!(
        shown_stale.contains(ENDED_WITHOUT_END) && shown_stale.contains("kept-far"),
        "{shown_stale}"
    );
    let (end, words) = desk.turn(&far_turn);
    assert!(
        end == "Complete"
            && words.contains(ENDED_WITHOUT_END_MARK)
            && !desk.mark("kept-far").exists(),
        "{end}: {words}"
    );
    desk.end("after-far", "after beat stopped", "done");

    // 2. Local server that took a far mark and then exited without the harness ending: closed by the look.
    let (_, wrong) = desk.hook_env(
        &desk.place,
        &desk.room,
        &[
            "start",
            "--session",
            "kept-local",
            "--query",
            "caulk the deck",
        ],
        "",
        &[("SSH_CONNECTION", "10.0.0.7 4012 10.0.0.1 22")],
    );
    assert_eq!(wrong, "");
    let local_turn = desk.open("kept-local");
    let (mcp, _) = desk.mcp(
        &desk.place,
        &desk.room,
        &[("SSH_CONNECTION", "10.0.0.7 4013 10.0.0.1 22")],
    );
    let mark = fs::read_to_string(desk.mark("kept-local")).unwrap();
    assert_eq!(
        mark.contains("kept by "),
        cfg!(target_os = "linux"),
        "{mark}"
    );
    drop(mcp);

    let shown_dead = desk.start("after-local", "after server died");
    let (end, words) = desk.turn(&local_turn);
    assert!(shown_dead.contains("kept-local"), "{shown_dead}");
    #[cfg(target_os = "linux")]
    {
        assert!(shown_dead.contains(ENDED_WITHOUT_END), "{shown_dead}");
        assert!(
            end == "Complete" && words.contains(ENDED_WITHOUT_END_MARK),
            "{end}: {words}"
        );
    }
    #[cfg(not(target_os = "linux"))]
    {
        // With no keeper identity, a remote session stays open until an explicit end.
        assert!(!shown_dead.contains(ENDED_WITHOUT_END), "{shown_dead}");
        assert!(
            end == "Incomplete" && !words.contains(ENDED_WITHOUT_END_MARK),
            "{end}: {words}"
        );
        assert!(desk.mark("kept-local").exists());
        desk.end("kept-local", "caulk the deck", "finished remotely");
        desk.finished(&local_turn, "finished remotely");
    }
    assert!(!desk.mark("kept-local").exists());
    desk.end("after-local", "after server died", "done");
}

/// A seat whose hook never ran (no mark) gets the door's own start at its first tool reply as today, and never again.
#[test]
fn a_seat_whose_hook_never_ran_gets_its_start_at_the_first_reply_as_today() {
    for env in [
        &[][..],
        &[("SSH_CONNECTION", "10.0.0.7 4020 10.0.0.1 22")][..],
    ] {
        let desk = Desk::new();
        let (mut mcp, init) = desk.mcp(&desk.place, &desk.room, env);
        assert!(!init.to_string().contains(DOOR_START), "{init}");

        let make = |title: &str| {
            with(
                &note("observation", title, "Recorded at the door.", &[]),
                json!({"source": "Observed"}),
            )
        };
        let first = mcp.call("notes_create", json!({"args": make("First")}));
        assert_eq!(first["isError"], false, "{first}");
        let start = first["structuredContent"][START_FIELD]
            .as_str()
            .expect("first reply carries the door's start");
        assert!(start.starts_with(DOOR_START), "{start}");
        assert_eq!(desk.turns_in(&desk.place, &desk.room).len(), 1);

        let second = mcp.call("notes_create", json!({"args": make("Second")}));
        assert_eq!(second["isError"], false, "{second}");
        assert!(
            second["structuredContent"][START_FIELD].is_null(),
            "{second}"
        );
        assert!(!second.to_string().contains(DOOR_START), "{second}");

        drop(mcp);
        let turns = desk.turns_in(&desk.place, &desk.room);
        assert_eq!(turns.len(), 1);
        assert_eq!(desk.turn(&turns[0]).0, "Complete");
    }
}

/// A fork's MCP server neither steals nor closes an open turn of its main thread (whether in its own room or in the
/// main room, even when the main thread's unkept far mark is older than `BEAT_BOUND_SECONDS`).
#[test]
fn a_forks_server_closes_no_turn_of_its_main_thread() {
    let desk = Desk::new();
    let (fork_place, fork_room) = desk.beside();

    let (_, wrong) = desk.hook_env(
        &desk.place,
        &desk.room,
        &["start", "--session", "main", "--query", "main thread work"],
        "",
        &[("SSH_CONNECTION", "10.0.0.7 4031 10.0.0.1 22")],
    );
    assert_eq!(wrong, "");
    let main_turn = desk.open("main");
    desk.age_mark("main", 2_190);

    // 1. A fork's server in another room over ssh, with no ONEIRON_SESSION: takes its own door start in its room and
    // leaves main's mark untouched.
    let (mut fork_mcp, _) = desk.mcp(
        &fork_place,
        &fork_room,
        &[("SSH_CONNECTION", "10.0.0.7 4032 10.0.0.1 22")],
    );
    let fork_note = with(
        &note("observation", "Fork work", "Trimmed the lamp.", &[]),
        json!({"source": "Observed"}),
    );
    let fork_reply = fork_mcp.call("notes_create", json!({"args": fork_note}));
    assert_eq!(fork_reply["isError"], false, "{fork_reply}");
    assert!(
        fork_reply["structuredContent"][START_FIELD]
            .as_str()
            .is_some_and(|s| s.starts_with(DOOR_START)),
        "fork should open its own start in its room: {fork_reply}"
    );
    drop(fork_mcp);

    assert!(desk.mark("main").exists());
    assert!(
        !fs::read_to_string(desk.mark("main"))
            .unwrap()
            .contains("kept by "),
        "fork server must not take main's mark"
    );
    let (end, words) = desk.turn(&main_turn);
    assert!(
        end == "Incomplete" && !words.contains(ENDED_WITHOUT_END_MARK),
        "{end}: {words}"
    );

    // 2. A fork's server with its own session name even in the main room gives its own start without closing main.
    let (mut named_fork_mcp, _) = desk.mcp(
        &desk.place,
        &desk.room,
        &[
            ("SSH_CONNECTION", "10.0.0.7 4033 10.0.0.1 22"),
            (SESSION_VAR, "fork-same-room"),
        ],
    );
    let same_note = with(
        &note("observation", "Side check", "Checked the lock.", &[]),
        json!({"source": "Observed"}),
    );
    let same_reply = named_fork_mcp.call("notes_create", json!({"args": same_note}));
    assert_eq!(same_reply["isError"], false, "{same_reply}");
    drop(named_fork_mcp);

    assert!(desk.mark("main").exists());
    let (end, words) = desk.turn(&main_turn);
    assert!(
        end == "Incomplete" && !words.contains(ENDED_WITHOUT_END_MARK),
        "{end}: {words}"
    );

    // 3. Main's own server later takes main's mark, and main's end completes main's turn cleanly.
    let (mut main_mcp, _) = desk.mcp(
        &desk.place,
        &desk.room,
        &[("SSH_CONNECTION", "10.0.0.7 4034 10.0.0.1 22")],
    );
    let main_note = with(
        &note("observation", "Main note", "Finished the ledger.", &[]),
        json!({"source": "Observed"}),
    );
    let main_reply = main_mcp.call("notes_create", json!({"args": main_note}));
    assert!(
        main_reply["structuredContent"][START_FIELD].is_null(),
        "{main_reply}"
    );
    drop(main_mcp);

    let stop = json!({
        "hook_event_name": "Stop",
        "session_id": "main",
        "asked": "main thread work",
        "said": "Main thread done."
    });
    let (_, wrong) = desk.hook_env(
        &desk.place,
        &desk.room,
        &["end", "--session", "main"],
        &stop.to_string(),
        &[("SSH_CONNECTION", "10.0.0.7 4035 10.0.0.1 22")],
    );
    assert_eq!(wrong, "");
    let (end, words) = desk.turn(&main_turn);
    assert!(
        end == "Complete"
            && words.contains("Main thread done.")
            && !words.contains(ENDED_WITHOUT_END_MARK),
        "{end}: {words}"
    );
}

/// A dead far session nobody took stays open past `BEAT_BOUND_SECONDS`, a start (in the same room or another) names
/// it with its age, and only `hook end --session <id>` with `died` closes it.
#[test]
fn a_dead_far_session_stays_open_until_its_end_says_died_and_a_start_names_its_age() {
    let desk = Desk::new();
    let (other_place, other_room) = desk.beside();

    let (_, wrong) = desk.hook_env(
        &desk.place,
        &desk.room,
        &[
            "start",
            "--session",
            "dead-far",
            "--query",
            "mend the seawall",
        ],
        "",
        &[("SSH_CONNECTION", "10.0.0.7 4041 10.0.0.1 22")],
    );
    assert_eq!(wrong, "");
    let dead_turn = desk.open("dead-far");
    desk.age_mark("dead-far", 2_190);

    // A start in the same room leaves it open and names it with its age.
    let shown_same = desk.start("next", "what is open?");
    assert!(!shown_same.contains(ENDED_WITHOUT_END), "{shown_same}");
    assert!(desk.mark("dead-far").exists());
    let (end, words) = desk.turn(&dead_turn);
    assert!(
        end == "Incomplete" && !words.contains(ENDED_WITHOUT_END_MARK),
        "{end}: {words}"
    );
    let age_same = open_age_of(&shown_same, "dead-far").unwrap_or_else(|| {
        panic!("start in same room must name dead-far with its age:\n{shown_same}")
    });
    assert!(
        (2_190..2_250).contains(&age_same),
        "unexpected age {age_same} in:\n{shown_same}"
    );
    desk.end("next", "what is open?", "saw it");

    // A start in another room also leaves it open and names it with its age.
    let (shown_other, wrong) = desk.hook_env(
        &other_place,
        &other_room,
        &[
            "start",
            "--session",
            "elsewhere",
            "--query",
            "check from afar",
        ],
        "",
        &[],
    );
    assert_eq!(wrong, "");
    assert!(desk.mark("dead-far").exists());
    assert_eq!(desk.turn(&dead_turn).0, "Incomplete");
    let age_other = open_age_of(&shown_other, "dead-far").unwrap_or_else(|| {
        panic!("start in other room must name dead-far with its age:\n{shown_other}")
    });
    assert!(
        (2_190..2_250).contains(&age_other),
        "unexpected age {age_other} in:\n{shown_other}"
    );
    let stop_other = json!({
        "hook_event_name": "Stop",
        "session_id": "elsewhere",
        "asked": "check from afar",
        "said": "checked"
    });
    desk.hook_env(
        &other_place,
        &other_room,
        &["end", "--session", "elsewhere"],
        &stop_other.to_string(),
        &[],
    );

    // One who knows says it died (`hook end --session dead-far` with `died`, even from another room).
    let (out, wrong) = desk.hook_env(
        &other_place,
        &other_room,
        &["end", "--session", "dead-far"],
        &json!({"died": "the box was killed"}).to_string(),
        &[],
    );
    assert!(
        out.is_empty() && wrong.contains(HARNESS_DIED),
        "{out} | {wrong}"
    );
    assert!(!desk.mark("dead-far").exists());
    let (end, words) = desk.turn(&dead_turn);
    assert!(
        end == "Incomplete"
            && words.contains(&format!("{DIED}the box was killed"))
            && !words.contains(ENDED_WITHOUT_END_MARK),
        "{end}: {words}"
    );

    // Once closed, a later start no longer names it as an open session.
    let shown_after = desk.start("after", "all clear?");
    assert!(
        open_age_of(&shown_after, "dead-far").is_none(),
        "{shown_after}"
    );
    desk.end("after", "all clear?", "clear");
}
