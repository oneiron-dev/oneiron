//! A start owns one open turn. Delayed stops, forks and server restarts must respect that ownership.
use crate::kept::{Desk, open_turn, ssh, write_note};
use host_mcp::{DOOR_START, START_FIELD};
use host_node::hook::{
    BEAT_BOUND_SECONDS, DIED, DOOR_SESSION, ENDED_WITHOUT_END, ENDED_WITHOUT_END_MARK,
    GIVEN_AT_DOOR, HARNESS_DIED, HARNESS_GONE_GRACE_SECONDS, PLACE_VAR, REPLY_VIEW_VAR, ROOM_VAR,
    SESSION_VAR, UNREAD, WROTE,
};
use proofs_host::mcp::Mcp;
use proofs_host::program::{Home, note, text, with};
use proofs_host::sessions::Room;
use serde_json::{Value, json};
use std::fs;

impl Desk {
    fn turns(&self) -> Vec<String> {
        self.home.turns(&self.room, 20)["turns"]
            .as_array()
            .unwrap()
            .iter()
            .map(|turn| text(&turn["turn"]).to_owned())
            .collect()
    }

    fn server(&self, room: &Room, port: Option<u16>, session: Option<&str>) -> Mcp {
        let place = room.place.to_string();
        let peer = port.map(ssh);
        let mut env = vec![(PLACE_VAR, place.as_str()), (ROOM_VAR, text(&room.id))];
        if let Some(peer) = &peer {
            env.push(("SSH_CONNECTION", peer));
        }
        if let Some(session) = session {
            env.push((SESSION_VAR, session));
        }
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

        assert!(!init.to_string().contains(DOOR_START), "{init}");
        mcp
    }

    fn start_at(&self, room: &Room, port: Option<u16>, session: &str, ask: &str) -> String {
        let args = ["start", "--session", session, "--query", ask];
        let (shown, wrong) = self.run_at(room, port, &args, "");
        assert_eq!(wrong, "");
        shown
    }

    fn submit(&self, session: &str, ask: &str) -> String {
        self.start_at(&self.main_room(), None, session, ask)
    }

    fn end_at(&self, room: &Room, port: Option<u16>, session: &str, asked: &str, said: &str) {
        let stop = json!({"hook_event_name":"Stop","session_id":session,"asked":asked,"said":said});
        let (_, wrong) = self.run_at(
            room,
            port,
            &["end", "--session", session],
            &stop.to_string(),
        );
        if port.is_some() {
            assert_eq!(wrong, "");
        }
    }

    fn end(&self, session: &str, asked: &str, said: &str) {
        self.end_at(&self.main_room(), None, session, asked, said);
    }

    fn still_open(&self, session: &str, turn: &str) {
        assert_eq!(open_turn(&self.seat, session), turn);
        self.turn(turn).incomplete(&[], &[ENDED_WITHOUT_END_MARK]);
    }

    fn closed_without_end(&self, session: &str, turn: &str) {
        self.turn(turn).complete(&[ENDED_WITHOUT_END_MARK], &[]);
        assert!(!self.mark_path(session).try_exists().unwrap());
    }

    fn finished(&self, turn: &str, said: &str) {
        let kept = self.turn(turn);
        kept.complete(&[said], &[]);
        assert_eq!(kept.words.matches("asked: ").count(), 1, "{}", kept.words);
    }
}

fn observation(server: &mut Mcp, title: &str, body: &str) -> Value {
    let args = with(
        &note("observation", title, body, &[]),
        json!({"source":"Observed"}),
    );
    let reply = server.call("notes_create", json!({"args":args}));
    assert_eq!(reply["isError"], false, "{reply}");
    reply
}

fn shows_start(reply: &Value) {
    let start = text(&reply["structuredContent"][START_FIELD]);
    assert!(start.starts_with(DOOR_START), "{reply}");
}

fn no_start(reply: &Value) {
    assert!(reply["structuredContent"][START_FIELD].is_null(), "{reply}");
    assert!(!reply.to_string().contains(DOOR_START), "{reply}");
}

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
    desk.submit("s", &first);
    let alpha = open_turn(&desk.seat, "s");
    assert!(!desk.mark("s").contains("ALPHA"), "the mark holds no words");
    desk.submit("t", "beside it");
    let beside = open_turn(&desk.seat, "t");
    told(&desk.submit("s", &second), &alpha);
    let beta = open_turn(&desk.seat, "s");

    desk.end("s", &first, "late words");
    desk.turn(&alpha).cut(&[], &[UNREAD]);
    for open in [&beta, &beside] {
        assert_eq!(desk.turn(open).end, "Incomplete");
    }
    desk.end("t", "never started", "said all the same");
    assert_eq!(open_turn(&desk.seat, "t"), beside);
    desk.end("s", &second, "counted");
    desk.finished(&beta, "counted");
    assert!(
        !desk.turn(&alpha).words.contains("counted") && !desk.mark_path("s").try_exists().unwrap()
    );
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

    let note = note("observation", "Lock", "The lock of the gate is mended", &[]);
    let made = write_note(&desk.home, &desk.seat, &desk.home.place, "u", note);
    desk.end("u", "unheard", "it is mended");
    desk.end("u", "unheard again", "nothing more");
    let turns = desk.home.turns(&desk.room, 20).to_string();
    let written = format!("{WROTE}observation {made}");
    assert_eq!(turns.matches(&written).count(), 1, "{turns}");

    desk.submit("s", "again");
    let older = open_turn(&desk.seat, "s");
    desk.submit("s", "again");
    let newest = open_turn(&desk.seat, "s");
    let stop = json!({"hook_event_name": "Stop", "session_id": "s", "last_assistant_message": "the newest"});

    desk.run_at(&desk.main_room(), None, &["end"], &stop.to_string());
    desk.finished(&newest, "the newest");
    assert_eq!(desk.turn(&older).end, "Incomplete");
}

#[test]
fn an_interruption_while_the_vault_is_away_is_told_later() {
    let mut desk = Desk::new();
    desk.submit("s", "before");
    let before = open_turn(&desk.seat, "s");
    desk.home.stop();

    let args = ["start", "--session", "s", "--query", "meanwhile"];
    let (_, wrong) = desk.run_at(&desk.main_room(), None, &args, "");
    assert!(!wrong.is_empty() && !desk.mark_path("s").try_exists().unwrap());
    desk.home.open();
    desk.end("s", "before", "late words");
    assert_eq!(desk.turn(&before).end, "Incomplete");
    told(&desk.submit("s", "after"), &before);
    desk.turn(&before).cut(&[], &[UNREAD]);
}

#[test]
fn an_opening_without_an_ask_is_taken_up_once() {
    let desk = Desk::new();
    let room = desk.main_room();
    let event =
        json!({"hook_event_name":"SessionStart","session_id":"s","error":"rate_limit"}).to_string();
    desk.run_at(&room, None, &["start"], &event);
    let opened = open_turn(&desk.seat, "s");
    desk.end("s", "the first ask", "the first answer");
    assert!(desk.turn(&opened).words.contains("the first answer"));

    desk.run_at(&room, None, &["start"], &event);
    let passed = open_turn(&desk.seat, "s");
    desk.submit("s", "another");
    desk.end("s", "another", "done");
    desk.end("s", "a dropped start's", "its own");
    assert_eq!(desk.turn(&passed).end, "Incomplete");

    let door = format!("{DOOR_SESSION}9001-abcd");
    desk.submit(&door, "");
    let given = open_turn(&desk.seat, &door);

    let other = desk.beside();
    let shown = desk.start_at(&other, None, "elsewhere", "in another room");
    assert!(!shown.contains(GIVEN_AT_DOOR));
    assert!(desk.submit("s", "taken").contains(GIVEN_AT_DOOR));
    assert!(open_turn(&desk.seat, "s") == given && !desk.mark_path(&door).try_exists().unwrap());
    desk.end("s", "taken", "answered at the door's");
    desk.turn(&given).complete(&["answered at the door's"], &[]);
}

#[test]
fn a_failed_or_killed_harness_ends_its_turn() {
    // The dead PID below belongs to this machine even on hosts without /etc/machine-id.
    let machine = tempfile::NamedTempFile::new().unwrap();
    fs::write(machine.path(), "harness-machine").unwrap();

    let desk = Desk::in_home(Home::with_env(
        &["notes", "talk"],
        &[
            (REPLY_VIEW_VAR, "whole"),
            ("ONEIRON_MACHINE_ID_PATH", machine.path().to_str().unwrap()),
        ],
    ));
    desk.submit("s", "fails");
    let failed = open_turn(&desk.seat, "s");
    let failure = json!({"hook_event_name":"StopFailure","session_id":"s","error":"rate_limit"});
    let (_, wrong) = desk.run_at(&desk.main_room(), None, &["end"], &failure.to_string());
    assert!(wrong.contains("hook.transcript_unread"));
    desk.turn(&failed).incomplete(&[UNREAD, "StopFailure"], &[]);
    assert!(!desk.mark_path("s").try_exists().unwrap());

    desk.submit("dead", "killed");
    let killed = open_turn(&desk.seat, "dead");
    let mark = desk.mark("dead");
    let harness = mark
        .lines()
        .find(|line| line.starts_with("harness "))
        .unwrap();
    fs::write(
        desk.mark_path("dead"),
        mark.replace(harness, "harness 999999999/1"),
    )
    .unwrap();
    desk.age_mark(
        "dead",
        HARNESS_GONE_GRACE_SECONDS + 5,
        BEAT_BOUND_SECONDS + 30,
    );
    desk.submit("s", "the next");
    desk.closed_without_end("dead", &killed);
}

#[test]
fn a_far_start_nobody_took_is_not_gone_by_its_age_and_its_server_takes_it_at_its_first_call() {
    let desk = Desk::new();
    let room = desk.main_room();

    let mut mcp = desk.server(&room, Some(4001), None);
    let session = "conv-0045";
    let ask = "mend the seawall";
    desk.start_at(&room, Some(4002), session, ask);
    let turn = open_turn(&desk.seat, session);
    let mark = desk.mark(session);
    assert!(
        mark.contains("harness far ") && !mark.contains("kept by "),
        "{mark}"
    );
    desk.age_mark(session, 2190, 2190);

    let reply = observation(&mut mcp, "Seawall", "Patched the north breach.");
    no_start(&reply);
    let ended = "ended without an end";
    assert!(!reply.to_string().to_lowercase().contains(ended), "{reply}");
    assert_eq!(
        desk.mark(session).contains("kept by "),
        cfg!(target_os = "linux")
    );
    assert_eq!(desk.turns(), [turn.as_str()]);
    desk.still_open(session, &turn);
    let note_id = text(&reply["structuredContent"]["output"]["note"]);
    drop(mcp);

    desk.end_at(&room, Some(4003), session, ask, "Seawall patched.");
    assert_eq!(desk.turns(), [turn.as_str()]);
    let kept = desk.turn(&turn);
    let note = format!("{WROTE}observation {note_id}");
    kept.complete(&[ask, "Seawall patched.", &note], &[ENDED_WITHOUT_END_MARK]);
    assert!(!kept.words.to_lowercase().contains(ended), "{}", kept.words);
    assert!(!desk.mark_path(session).try_exists().unwrap());
}

#[test]
fn a_kept_mark_whose_server_stopped_beating_is_closed_as_today() {
    let desk = Desk::new();
    let room = desk.main_room();

    desk.start_at(&room, Some(4011), "kept-far", "mend the roof");
    let far = open_turn(&desk.seat, "kept-far");
    let mark = desk.mark("kept-far") + "kept by 12345/67 other-machine other-boot\n";
    fs::write(desk.mark_path("kept-far"), mark).unwrap();
    let fresh = desk.submit("probe", "while beating");
    assert!(!fresh.contains(ENDED_WITHOUT_END), "{fresh}");
    desk.still_open("kept-far", &far);
    desk.end("probe", "while beating", "checked");

    let stale = BEAT_BOUND_SECONDS + 30;
    desk.age_mark("kept-far", stale, stale);
    let shown = desk.submit("after-far", "after beat stopped");
    assert!(
        shown.contains(ENDED_WITHOUT_END) && shown.contains("kept-far"),
        "{shown}"
    );
    desk.closed_without_end("kept-far", &far);
    desk.end("after-far", "after beat stopped", "done");

    desk.start_at(&room, Some(4012), "kept-local", "caulk the deck");
    let local = open_turn(&desk.seat, "kept-local");
    let server = desk.server(&room, Some(4013), None);
    assert_eq!(
        desk.mark("kept-local").contains("kept by "),
        cfg!(target_os = "linux")
    );
    drop(server);

    let shown = desk.submit("after-local", "after server died");
    assert!(shown.contains("kept-local"), "{shown}");
    if cfg!(target_os = "linux") {
        assert!(shown.contains(ENDED_WITHOUT_END), "{shown}");
        desk.closed_without_end("kept-local", &local);
    } else {
        // Without a process birth time a local keeper cannot prove ownership.
        assert!(!shown.contains(ENDED_WITHOUT_END), "{shown}");
        desk.still_open("kept-local", &local);
        desk.end("kept-local", "caulk the deck", "finished remotely");
        desk.finished(&local, "finished remotely");
        assert!(!desk.mark_path("kept-local").try_exists().unwrap());
    }
    desk.end("after-local", "after server died", "done");
}

#[test]
fn a_seat_whose_hook_never_ran_gets_its_start_at_the_first_reply_as_today() {
    for port in [None, Some(4020)] {
        let desk = Desk::new();
        let mut mcp = desk.server(&desk.main_room(), port, None);
        let body = "Recorded at the door.";
        shows_start(&observation(&mut mcp, "First", body));
        assert_eq!(desk.turns().len(), 1);
        no_start(&observation(&mut mcp, "Second", body));
        drop(mcp);
        let turns = desk.turns();
        assert_eq!(turns.len(), 1);
        assert_eq!(desk.turn(&turns[0]).end, "Complete");
    }
}

#[test]
fn a_forks_server_closes_no_turn_of_its_main_thread() {
    let desk = Desk::new();
    let room = desk.main_room();

    let other = desk.beside();
    let ask = "main thread work";
    desk.start_at(&room, Some(4031), "main", ask);
    let main = open_turn(&desk.seat, "main");
    desk.age_mark("main", 2190, 2190);

    let mut fork = desk.server(&other, Some(4032), None);
    shows_start(&observation(&mut fork, "Fork work", "Trimmed the lamp."));
    drop(fork);
    desk.still_open("main", &main);
    assert!(!desk.mark("main").contains("kept by "));

    let mut same = desk.server(&room, Some(4033), Some("fork-same-room"));
    observation(&mut same, "Side check", "Checked the lock.");
    drop(same);
    desk.still_open("main", &main);

    let mut server = desk.server(&room, Some(4034), None);
    no_start(&observation(
        &mut server,
        "Main note",
        "Finished the ledger.",
    ));
    drop(server);
    desk.end_at(&room, Some(4035), "main", ask, "Main thread done.");
    desk.turn(&main)
        .complete(&["Main thread done."], &[ENDED_WITHOUT_END_MARK]);
}

fn open_age_of(shown: &str, session: &str) -> Option<u64> {
    let needle = format!("another session of yours ({session})");
    let line = shown.lines().find(|line| line.contains(&needle))?;
    let (_, after) = line.rsplit_once('(')?;
    let (secs, _) = after.split_once(" s old, no server took it)")?;
    secs.parse().ok()
}

#[test]
fn a_dead_far_session_stays_open_until_its_end_says_died_and_a_start_names_its_age() {
    let desk = Desk::new();
    let room = desk.main_room();

    let other = desk.beside();
    desk.start_at(&room, Some(4041), "dead-far", "mend the seawall");
    let turn = open_turn(&desk.seat, "dead-far");
    desk.age_mark("dead-far", 2190, 2190);

    for (room, name, ask) in [
        (&room, "next", "what is open?"),
        (&other, "elsewhere", "check from afar"),
    ] {
        let shown = desk.start_at(room, None, name, ask);
        assert!(!shown.contains(ENDED_WITHOUT_END), "{shown}");
        desk.still_open("dead-far", &turn);
        let age = open_age_of(&shown, "dead-far").unwrap_or_else(|| panic!("{shown}"));
        assert!((2190..2250).contains(&age), "{shown}");
        desk.end_at(room, None, name, ask, "checked");
    }

    let event = json!({"died":"the box was killed"});
    let args = ["end", "--session", "dead-far"];
    let (out, wrong) = desk.run_at(&other, None, &args, &event.to_string());
    assert!(
        out.is_empty() && wrong.contains(HARNESS_DIED),
        "{out} | {wrong}"
    );
    assert!(!desk.mark_path("dead-far").try_exists().unwrap());
    let died = format!("{DIED}the box was killed");
    desk.turn(&turn)
        .incomplete(&[&died], &[ENDED_WITHOUT_END_MARK]);

    let shown = desk.submit("after", "all clear?");
    assert!(open_age_of(&shown, "dead-far").is_none(), "{shown}");
    desk.end("after", "all clear?", "clear");
}
