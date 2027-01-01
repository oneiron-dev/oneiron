//! A turn that ends in words the host wrote says so on its row, and the words stay as they are. The mark comes of who
//! ended the turn and never of what the words say, so a resident's own end has none.
use host_node::hook::{CUT, DIED, NO_WORDS, NOT_KEPT_WHOLE, UNREAD};
use proofs_host::program::{Home, Seat, note, text, with};
use proofs_host::sessions::{Room, Session};
use proofs_host::shows;
use serde_json::{Value, json};

/// What the door's server ends the turn of its own start with. An app knows the turns of before the mark by it.
const SERVER_ENDED: &str = "the door's MCP server ended (its input closed, or it was signalled to end), \
     and with it the session its own start opened";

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

    /// The seat's session of this name, which is asked to mend the gate.
    fn session(&self, name: &str) -> Session<'_> {
        let (seat, room) = (&self.seat, &self.room);
        self.home.session(seat, room, name, "mend the gate")
    }

    /// The room's turn `n`, from its oldest. Its row is the same read alone.
    fn turn(&self, n: usize) -> Value {
        let turn = self.home.turns(&self.room.id, 20)["turns"][n].take();
        let read = json!({"room": self.room.id, "turn": turn["turn"]});
        let alone = self.home.owner("talk.read.turn", read);
        assert_eq!(alone["turn"]["row"], turn["row"]);
        turn
    }
}

/// The words of a turn, each message from a line of its own.
fn words(turn: &Value) -> String {
    let messages = turn["messages"].as_array().unwrap().iter();
    let words: Vec<_> = messages.map(|message| text(&message["text"])).collect();
    words.join("\n")
}

#[test]
fn the_door_start_ended_by_the_servers_end_carries_the_host_mark_and_its_words() {
    let desk = Desk::new();
    let mut server = desk.home.mcp_in(&desk.seat, &desk.room.id, &[]);
    let seen = note("observation", "The gate", "Its lock is off.", &[]);
    let seen = with(&seen, json!({"source": "Observed"}));
    server.output("notes_create", json!({ "args": seen }));
    shows!(desk.turn(0), {"end": "Incomplete", "row": {"mark": null}});

    drop(server);
    let ended = desk.turn(0);
    shows!(ended, {"end": "Complete", "row": {"mark": "HostEnded"}});
    assert!(words(&ended).contains(SERVER_ENDED), "{ended}");
}

/// The three forms of such an end (of a named session, of a hook's start that named none, of the door's own start)
/// differ in their sentence alone.
#[test]
fn a_start_that_closes_a_gone_sessions_turn_carries_the_host_mark_and_its_words() {
    let desk = Desk::new();
    #[cfg(not(target_os = "macos"))]
    {
        desk.session("gone").start_and_die();
        desk.session("next").start();
    }
    #[cfg(target_os = "macos")]
    {
        crate::mac_session::start(&desk.session("gone"), Some("ONEIRON_HARNESS_PID=$$ \"$@\""));
        crate::mac_session::gone(&desk.seat, "gone", true);
        crate::mac_session::start(&desk.session("next"), None);
    }
    let closed = desk.turn(0);
    shows!(closed, {"end": "Complete", "row": {"mark": "HostEnded"}});
    for said in [
        "ENDED WITHOUT AN END: the harness of session gone (its hook start named it) ended without \
         an end (killed, cut, or its machine lost): its harness, process ",
        " by the start of session next of this seat, which closed this turn then; when the harness \
         ended is not known, and this end is kept at the finding.",
    ] {
        assert!(words(&closed).contains(said), "{closed}");
    }
    // The turn that start opened has not ended.
    shows!(desk.turn(1), {"end": "Incomplete", "row": {"mark": null}});
}

#[test]
fn a_residents_own_end_carries_no_host_mark() {
    let desk = Desk::new();
    // The second repeats the host's sentence, and they are still the resident's words.
    for (n, said) in ["The gate is mended.", SERVER_ENDED]
        .into_iter()
        .enumerate()
    {
        let session = desk.session("own");
        session.start();
        session.end(said);
        let ended = desk.turn(n);
        shows!(ended, {"end": "Complete", "row": {"mark": null}});
        assert!(words(&ended).contains(said), "{ended}");
    }
}

#[test]
fn a_job_end_and_a_carried_answer_keep_their_marks() {
    let desk = Desk::new();
    let (home, room) = (&desk.home, &desk.room.id);
    let over = home.post(room, "The run is over.", json!([]));
    home.owner("talk.turn.job_end", over);
    let owner = json!([{"Person": home.first_person()}]);
    let ask = home.post(room, "Which colour?", owner);
    let ask = home.by(&desk.seat, "talk.turn.post", ask)["turn"].take();
    let answer = json!({"room": room, "ask": ask, "text": "Blue."});
    home.owner("talk.turn.carry_answer", answer);
    let marks = [0, 1, 2].map(|n| desk.turn(n)["row"]["mark"].take());
    assert_eq!(marks, [json!("JobEnd"), Value::Null, json!("Carried")]);
}

/// The other words the host ends a turn with: the hook's fixed line in the place of an answer that is not there, or that
/// the vault may not keep, and the line of a turn that its session's next ask cut.
#[test]
fn a_fixed_line_in_the_place_of_an_answer_carries_the_host_mark() {
    let desk = Desk::new();
    let secret = format!("sk-{}", "Ab37".repeat(12));
    let refused = format!("{UNREAD}{NOT_KEPT_WHOLE}");
    let ends = [
        (json!({"no_words": true}), "Complete", NO_WORDS),
        (json!({"died": "it was stopped"}), "Incomplete", DIED),
        (json!({"unread": "it was stopped"}), "Incomplete", UNREAD),
        (json!({"said": secret}), "Incomplete", refused.as_str()),
        (Value::Null, "Incomplete", CUT),
    ];
    for (n, (event, end, line)) in ends.into_iter().enumerate() {
        let session = desk.session(&format!("s{n}"));
        session.start();
        if event.is_null() {
            session.start();
        } else {
            let ends = ["end", "--session", &session.name];
            desk.home.hooked(&desk.seat, &desk.room.id, &ends, event);
        }
        let ended = desk.turn(n);
        shows!(ended, {"end": end, "row": {"mark": "HostEnded"}});
        let said = words(&ended);
        assert!(said.lines().any(|said| said.starts_with(line)), "{said}");
    }
}
