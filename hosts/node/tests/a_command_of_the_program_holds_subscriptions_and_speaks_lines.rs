//! `subscribe`: the program holds one caller's live reads on one connection to the WebSocket door and speaks JSON
//! lines. The order these tests stand on is the door's own: it takes the frames of a connection as they come, and the
//! lines of a commit leave before the answer of the call that wrote it. So once the first line of a read opened last is
//! heard, everything before it has come.

use host_node::door::{DOOR_VAR, OwnKey};
use host_node::program::subscribe::{End, hold};
use proofs_host::MovedByHand;
use proofs_host::between::WsBetween;
use proofs_host::program::{Home, PATIENCE, Seat, Staying, program_is, text, word};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::Output;
use std::sync::mpsc;
use std::time::Duration;

/// The read every test opens: the invitations that wait, which `people.invite` writes.
const READ: &str = "people.read_invitations";

/// A pace no test lives through: each line a test hears is then one that it caused.
const NEVER_QUIET: &str = "3600";

/// A served vault, and a member of it.
fn served() -> (Home, Seat) {
    program_is(env!("CARGO_BIN_EXE_host-node"));
    let home = Home::with(&[]);
    let mia = home.seat("mia");
    home.member(&mia);
    (home, mia)
}

/// The command as `seat`, told its door at `at`.
fn subscribe(home: &Home, at: &Path, seat: &Seat, flags: &[&str]) -> Staying {
    let mut program = home.program();
    program.env(DOOR_VAR, at).arg("--as").arg(&seat.folder);
    Staying::started(program.arg("subscribe").args(flags))
}

fn open(home: &Home, id: u64) -> String {
    let read = json!({"verb": READ, "args": null, "place": home.place});
    json!({"type": "sub.open", "id": id, "payload": read}).to_string()
}

fn close(id: u64) -> String {
    json!({"type": "sub.close", "id": id}).to_string()
}

/// The arguments of `people.invite` for an agent of this name.
fn agent(label: &str) -> Value {
    json!({
        "kind": "Agent", "label": label, "lasts": 86_400_000,
        "by_link": false, "asks_account": false,
    })
}

/// A line of the read: its id, whom the waiting invitations name, and its commit.
fn read_in(line: &Value) -> (&Value, Vec<&str>, u64) {
    assert_eq!(line["type"], "sub.data", "{line}");
    let waiting = line["payload"]["result"]["output"]["invitations"].as_array();
    let waiting = waiting.unwrap_or_else(|| panic!("the read is answered: {line}"));
    let mut labels: Vec<_> = waiting.iter().map(|one| text(&one["label"])).collect();
    labels.sort_unstable();
    let commit = line["payload"]["commit"].as_u64().expect("its commit");
    (&line["id"], labels, commit)
}

/// All the lines a command said.
fn lines(ended: &Output) -> Vec<Value> {
    let said = ended.stdout.split_inclusive(|byte| *byte == b'\n');
    said.map(|line| serde_json::from_slice(line).expect("one JSON value"))
        .collect()
}

#[test]
fn the_command_opens_and_a_read_gets_its_first_line_then_one_per_write_and_none_after_close() {
    let (home, mia) = served();
    let mut app = subscribe(&home, &home.door, &mia, &["--pace-secs", NEVER_QUIET]);
    app.tell(&open(&home, 1));
    let first = app.hear();
    let (id, labels, before) = read_in(&first);
    assert_eq!((id, labels), (&json!(1), vec![]));

    home.owner("people.invite", agent("Scout"));
    let further = app.hear();
    let (id, labels, after) = read_in(&further);
    assert_eq!((id, labels), (&json!(1), vec!["Scout"]));
    assert!(after > before, "a later commit: {before}, then {after}");

    // The next line is the second read's own first one: the write brought one line and no more. The door took the
    // close before that opening.
    app.tell(&close(1));
    app.tell(&open(&home, 2));
    assert_eq!(read_in(&app.hear()).0, 2);

    // One line for the read that is open, none for the closed one, and then the third read's first.
    home.owner("people.invite", agent("Ranger"));
    app.tell(&open(&home, 3));
    for id in [2, 3] {
        let line = app.hear();
        let (of, labels, _) = read_in(&line);
        assert_eq!((of, labels), (&json!(id), vec!["Ranger", "Scout"]));
    }
}

#[test]
fn a_line_that_is_neither_frame_and_a_line_of_no_json_each_get_one_refusal_and_nothing_is_sent() {
    let (home, _) = served();
    // A key of the Owner's: the write below would be done if it were sent.
    let ann = home.owner_key("ann");
    let between = WsBetween::new(&home.door, &home.ws_door(), &home.file("between"));
    let mut app = subscribe(&home, &between.door, &ann, &["--pace-secs", NEVER_QUIET]);
    app.tell(&open(&home, 1));
    app.hear();
    // What one read closed and the next one opened take on the wire.
    let start = between.sent();
    app.tell(&close(1));
    app.tell(&open(&home, 2));
    app.hear();
    let step = between.sent() - start;

    let write = json!({"verb": "people.invite", "args": agent("Never"), "place": home.place});
    for not_sent in [
        json!({"type": "rpc.request", "id": 9, "payload": write}).to_string(),
        json!({"type": "sub.close", "id": 9, "payload": write}).to_string(),
        json!(["sub.open", 9, {"verb": READ, "place": home.place}]).to_string(),
        // This read is open.
        open(&home, 2),
        "no JSON".to_string(),
    ] {
        app.tell(&not_sent);
        let line = app.hear();
        assert_eq!(line["type"], "refused", "{not_sent}: {line}");
        assert_eq!(line["word"], "host.door_frame", "{not_sent}: {line}");
    }
    app.tell(&close(2));
    app.tell(&open(&home, 3));
    let line = app.hear();
    let (id, labels, _) = read_in(&line);
    assert_eq!((id, labels), (&json!(3), vec![]));
    assert_eq!(between.sent(), start + 2 * step, "the two steps alone");
    assert_eq!(between.came(), 1, "on the one connection");
}

#[test]
fn a_sub_open_the_door_refuses_arrives_as_the_doors_own_word() {
    let (home, _) = served();
    let bob = home.seat("bob");
    let mut app = subscribe(&home, &home.door, &bob, &["--pace-secs", NEVER_QUIET]);
    app.tell(&open(&home, 1));
    let line = app.hear();
    assert_eq!(
        (&line["type"], &line["id"]),
        (&json!("sub.data"), &json!(1))
    );
    let asked = home.call_as(&bob, &home.place, READ, Value::Null);
    assert_eq!(word(&line["payload"]), word(&asked));
    assert_eq!(word(&asked), "grant.missing_power");
}

#[test]
fn the_host_stopped_gives_one_last_line_and_an_end_code_told_from_a_clean_end() {
    let (mut home, mia) = served();
    let [mut clean, stopped] = [(); 2].map(|()| {
        let mut app = subscribe(&home, &home.door, &mia, &["--pace-secs", NEVER_QUIET]);
        app.tell(&open(&home, 1));
        app.hear();
        app
    });
    clean.let_go();
    let clean = clean.ended();
    assert_eq!(clean.status.code(), Some(0));
    assert_eq!(lines(&clean).len(), 1, "its answer and no last line");

    home.stop();
    let stopped = stopped.ended();
    assert_eq!(stopped.status.code(), Some(3));
    let said = lines(&stopped);
    let [_, last] = said.as_slice() else {
        panic!("its answer and one last line: {said:?}")
    };
    assert_eq!(
        (&last["type"], &last["word"]),
        (&json!("end"), &json!("host.door_gone"))
    );
}

#[test]
fn a_path_that_falls_silent_gives_its_own_last_line_and_the_same_end_code() {
    let (home, mia) = served();
    let between = WsBetween::new(&home.door, &home.ws_door(), &home.file("between"));
    let mut app = subscribe(&home, &between.door, &mia, &["--pace-secs", "1"]);
    // A line is taken once the door is open, and only the opening must come through.
    app.tell("no frame");
    app.hear();
    between.stand_still();
    let ended = app.ended();
    assert_eq!(ended.status.code(), Some(3));
    let said = lines(&ended);
    let ends = said.iter().filter(|line| line["type"] == "end");
    assert_eq!(ends.count(), 1, "{said:?}");
    assert_eq!(said[said.len() - 1]["word"], "door.path_silent", "{said:?}");
}

#[test]
fn the_command_finds_a_listener_beyond_loopback_and_one_on_a_unix_socket_by_itself() {
    let (home, mia) = served();
    // Beyond loopback the door refuses a caller that is not sealed.
    for place in [json!("0.0.0.0:0"), json!(home.file("ws.sock"))] {
        home.set_machine("machine.ws_listen", json!({"Text": place}));
        let mut app = subscribe(&home, &home.door, &mia, &["--pace-secs", NEVER_QUIET]);
        app.tell(&open(&home, 1));
        assert_eq!(read_in(&app.hear()).0, 1, "{place}");
    }
}

#[test]
fn no_key_proof_or_secret_is_printed_on_either_stream() {
    const SECRET: &str = "correct horse battery staple";
    let (mut home, mia) = served();
    let mut app = subscribe(&home, &home.door, &mia, &["--pace-secs", NEVER_QUIET]);
    app.tell(&open(&home, 1));
    app.hear();
    for not_sent in [
        json!({"type": SECRET, "id": 2}).to_string(),
        json!({"type": "sub.close", "id": SECRET}).to_string(),
        json!({"type": "sub.close", "id": 2, (SECRET): 2}).to_string(),
        format!("{SECRET} is no JSON"),
    ] {
        app.tell(&not_sent);
        app.hear();
    }
    // A key the vault does not know: its proof is made and refused.
    let stranger = Seat {
        id: Value::Null,
        folder: home.file("stranger"),
    };
    OwnKey::make(&stranger.folder).expect("a key folder");
    let refused = subscribe(&home, &home.door, &stranger, &[]).ended();
    home.stop();
    let unanswered = subscribe(&home, &home.door, &mia, &[]).ended();

    for (ended, code) in [(app.ended(), 3), (refused, 1), (unanswered, 1)] {
        assert_eq!(ended.status.code(), Some(code), "{ended:?}");
        let mut said = String::from_utf8(ended.stderr.clone()).expect("text");
        assert_eq!(
            said.is_empty(),
            code == 3,
            "why it did not open, and nothing else: {said}"
        );
        for mut line in lines(&ended) {
            // What the door answered is the caller's to read. The rest of the line is the command's own.
            line["payload"]["result"] = Value::Null;
            said += &line.to_string();
        }
        assert!(!said.contains(SECRET), "{said}");
        // A key is 64 digits of hex, a signature more, and a proof is all hex.
        let longest = said
            .split(|c: char| !c.is_ascii_hexdigit())
            .map(str::len)
            .max();
        assert!(longest < Some(32), "{said}");
    }
}

#[test]
fn a_quiet_line_comes_at_each_pace_in_which_no_other_line_came() {
    const PACE_MS: u64 = 10_000;
    let (home, mia) = served();
    let mut wire = home.connect_ws_sealed(&mia, &home.ws_door(), None);
    let (tell, told) = mpsc::channel();
    let (hears, says) = UnixStream::pair().expect("two ends");
    hears
        .set_read_timeout(Some(PATIENCE))
        .expect("a patient end");
    let clock = MovedByHand::default();
    let moved = clock.clone();
    let held = std::thread::spawn(move || {
        let pace = Duration::from_millis(PACE_MS);
        hold(&mut wire, &mia.key(), &told, says, pace, &moved)
    });
    let mut hears = BufReader::new(hears).lines();
    let mut hear = || {
        let line = hears.next().expect("a line").expect("in time");
        serde_json::from_str::<Value>(&line).expect("one JSON value")["type"].take()
    };
    // The answer to a line that is no frame: whatever the clock brought comes before it.
    let ask = || tell.send(b"no frame".to_vec()).expect("a line is taken");

    clock.later(PACE_MS - 1);
    ask();
    assert_eq!(hear(), "refused", "no whole pace has gone by");
    clock.later(PACE_MS - 1);
    ask();
    assert_eq!(hear(), "refused", "nor since the last line");
    for _ in 0..2 {
        clock.later(PACE_MS);
        assert_eq!(hear(), "quiet");
    }
    ask();
    assert_eq!(hear(), "refused", "one line for one pace");
    drop(tell);
    let ended = held.join().expect("it is held to its end");
    assert_eq!(ended.expect("each line is taken"), End::Input);
}
