use crate::kept::{Desk, Kept};

use host_node::hook::{CUT, DIED, NO_WORDS, NOT_KEPT_WHOLE, UNREAD};
use proofs_host::program::{note, with};
use proofs_host::sessions::{Room, Session};
use proofs_host::shows;
use serde_json::{Value, json};

const SERVER_ENDED: &str = "the door's MCP server ended (its input closed, or it was signalled to end), \
     and with it the session its own start opened";

impl Desk {
    fn session_at<'a>(&'a self, room: &'a Room, name: &str) -> Session<'a> {
        self.home.session(&self.seat, room, name, "mend the gate")
    }

    fn at_index(&self, n: usize) -> Value {
        let turn = self.home.turns(&self.room, 20)["turns"][n].take();
        let args = json!({"room": self.room, "turn": turn["turn"]});
        let alone = self.home.owner("talk.read.turn", args);
        assert_eq!(alone["turn"]["row"], turn["row"]);
        turn
    }
}

#[test]
fn the_door_start_ended_by_the_servers_end_carries_the_host_mark_and_its_words() {
    let desk = Desk::for_work();
    let mut server = desk.home.mcp_in(&desk.seat, &desk.room, &[]);
    let seen = note("observation", "The gate", "Its lock is off.", &[]);
    let seen = with(&seen, json!({"source": "Observed"}));
    server.output("notes_create", json!({ "args": seen }));
    shows!(desk.at_index(0), {"end": "Incomplete", "row": {"mark": null}});

    drop(server);
    let ended = desk.at_index(0);
    shows!(ended, {"end": "Complete", "row": {"mark": "HostEnded"}});
    assert!(
        Kept::from_turn(&ended).words.contains(SERVER_ENDED),
        "{ended}"
    );
}

#[test]
fn a_start_that_closes_a_gone_sessions_turn_carries_the_host_mark_and_its_words() {
    let desk = Desk::for_work();
    let room = desk.main_room();
    #[cfg(not(target_os = "macos"))]
    {
        desk.session_at(&room, "gone").start_and_die();
        desk.session_at(&room, "next").start();
    }
    #[cfg(target_os = "macos")]
    {
        crate::mac_session::start(
            &desk.session_at(&room, "gone"),
            Some("ONEIRON_HARNESS_PID=$$ \"$@\""),
        );
        crate::mac_session::gone(&desk.seat, "gone", true);
        crate::mac_session::start(&desk.session_at(&room, "next"), None);
    }
    let closed = desk.at_index(0);
    shows!(closed, {"end": "Complete", "row": {"mark": "HostEnded"}});
    let kept = Kept::from_turn(&closed);
    for said in [
        "ENDED WITHOUT AN END: the harness of session gone (its hook start named it) ended without \
         an end (killed, cut, or its machine lost): its harness, process ",
        " by the start of session next of this seat, which closed this turn then; when the harness \
         ended is not known, and this end is kept at the finding.",
    ] {
        assert!(kept.words.contains(said), "{closed}");
    }

    shows!(desk.at_index(1), {"end": "Incomplete", "row": {"mark": null}});
}

#[test]
fn a_residents_own_end_carries_no_host_mark() {
    let desk = Desk::for_work();

    let room = desk.main_room();
    for (n, said) in ["The gate is mended.", SERVER_ENDED]
        .into_iter()
        .enumerate()
    {
        let session = desk.session_at(&room, "own");
        session.start();
        session.end(said);
        let ended = desk.at_index(n);
        shows!(ended, {"end": "Complete", "row": {"mark": null}});
        Kept::from_turn(&ended).complete(&[said], &[]);
    }
}

#[test]
fn a_job_end_and_a_carried_answer_keep_their_marks() {
    let desk = Desk::for_work();
    let (home, room) = (&desk.home, &desk.room);
    let over = home.post(room, "The run is over.", json!([]));
    home.owner("talk.turn.job_end", over);
    let owner = json!([{"Person": home.first_person()}]);
    let ask = home.post(room, "Which colour?", owner);
    let ask = home.by(&desk.seat, "talk.turn.post", ask)["turn"].take();
    let answer = json!({"room": room, "ask": ask, "text": "Blue."});
    home.owner("talk.turn.carry_answer", answer);
    let marks = [0, 1, 2].map(|n| desk.at_index(n)["row"]["mark"].take());
    assert_eq!(marks, [json!("JobEnd"), Value::Null, json!("Carried")]);
}

#[test]
fn a_fixed_line_in_the_place_of_an_answer_carries_the_host_mark() {
    let desk = Desk::for_work();
    let secret = format!("sk-{}", "Ab37".repeat(12));
    let refused = format!("{UNREAD}{NOT_KEPT_WHOLE}");
    let ends = [
        (json!({"no_words": true}), "Complete", NO_WORDS),
        (json!({"died": "it was stopped"}), "Incomplete", DIED),
        (json!({"unread": "it was stopped"}), "Incomplete", UNREAD),
        (json!({"said": secret}), "Incomplete", refused.as_str()),
        (Value::Null, "Incomplete", CUT),
    ];
    let room = desk.main_room();
    for (n, (event, end, line)) in ends.into_iter().enumerate() {
        let session = desk.session_at(&room, &format!("s{n}"));
        session.start();
        if event.is_null() {
            session.start();
        } else {
            let ends = ["end", "--session", &session.name];
            desk.home.hooked(&desk.seat, &desk.room, &ends, event);
        }
        let ended = desk.at_index(n);
        shows!(ended, {"end": end, "row": {"mark": "HostEnded"}});
        let said = Kept::from_turn(&ended).words;
        assert!(said.lines().any(|said| said.starts_with(line)), "{said}");
    }
}
