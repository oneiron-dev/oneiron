//! The sessions of a seat whose harness runs outside the Engine: each is a process of that harness that sits in a room,
//! runs the two hooks and calls the vault, and all of them share the seat's one key folder. A [`Session`] is one ask of
//! such a session:
//!
//! ```text
//! let desk = home.room_at(&home.place, &[&lead]);
//! home.tells(&desk, &lead, "how far is it?");
//! let main = home.session(&lead, &desk, "main", "how far is it?");
//! let shown = main.start();
//! let note = main.writes("the lock is off its hinge");
//! main.end("it has begun");
//! ```

use crate::program::{Home, Seat, fed, note, output, said, script, with};
use core_pack_api::rows::conversation::TABLE_TURN;
use host_node::door::DOOR_VAR;
use host_node::hook::{REPLY_VIEW_VAR, SESSION_VAR};
use serde_json::{Value, json};
use std::process::Command;

/// A harness of which each process runs one hook and is gone. It names itself as the harness of its start
/// (`ONEIRON_HARNESS_PID`), so a later start of the seat takes its turn for ended as soon as it is gone; a harness read
/// from the start's ancestors waits out the grace first (row hook-start-names-its-harness).
const SHORT_LIVED: &str = "#!/bin/sh\nONEIRON_HARNESS_PID=$$ \"$@\"\n";

/// A room and the place it stands in.
#[derive(Clone, Debug)]
pub struct Room {
    pub place: Value,
    pub id: Value,
}

/// One ask of a session: the words its harness starts it with, and ends it with.
pub struct Session<'a> {
    home: &'a Home,
    seat: &'a Seat,
    room: &'a Room,
    pub name: String,
    pub asked: String,
}

impl Home {
    /// A room with these seats in it, who read all of it, at a place that holds none yet: a place holds one room.
    pub fn room_at(&self, place: &Value, seats: &[&Seat]) -> Room {
        let id = self.owner_at(place, "scope.make_room", Value::Null);
        for seat in seats {
            let joins = json!({"room": id, "who": seat.id, "history": "Full", "role": null});
            self.owner_at(place, "scope.add_to_room", joins);
        }
        let place = place.clone();
        Room { place, id }
    }

    /// A standing member offers to work in the room and the Owner accepts. The call for offers
    /// names nobody, so the seat can speak on its first task without a room wake of its own.
    pub fn accept_room_offer(&self, room: &Room, seat: &Seat) {
        let Room { place, id } = room;
        let post = self.post_at(place, id, "Who will work here?", json!([]));
        let asked = self.owner_act(place, "talk.turn.post", post);
        let source = asked["receipt"]["changed"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["table"] == TABLE_TURN.as_str())
            .expect("the turn calling for offers");
        let card = json!({"room": id, "thread": null, "agent": seat.id});
        let offer = with(
            &card,
            json!({
                "source": source, "offers": "I can take tasks here.",
                "artifact": null, "share": 0, "deadline": null,
            }),
        );
        let power = ["room.offer.post"];
        let grant = self.give_at(place, seat.holder(), &power, json!("Ordinary"));
        let posted = output(self.call_as(seat, place, "room.offer.post", offer));
        self.take_back(&grant);
        let yes = json!({
            "card": card, "epoch": posted["epoch"], "yes": true, "with_history": true,
        });
        self.owner_at(place, "room.offer.answer", yes);
    }

    /// The Owner says these words to a seat in a room, in a turn that names it: the turn.
    pub fn tells(&self, room: &Room, to: &Seat, words: &str) -> Value {
        let named = json!([{ "Person": to.id }]);
        let post = self.post_at(&room.place, &room.id, words, named);
        self.owner_at(&room.place, "talk.turn.post", post)["turn"].take()
    }

    /// An ask of the session `name` of this seat's, which sits in this room.
    pub fn session<'a>(
        &'a self,
        seat: &'a Seat,
        room: &'a Room,
        name: &str,
        asked: &str,
    ) -> Session<'a> {
        let [name, asked] = [name, asked].map(str::to_owned);
        Session {
            home: self,
            seat,
            room,
            name,
            asked,
        }
    }
}

impl Session<'_> {
    fn hook(&self, args: &[&str]) -> Command {
        let Room { place, id } = self.room;
        self.home.hook_at(self.seat, place, id, args)
    }

    /// Its start, not yet run: it shows the tasks of the home's world, and each id whole.
    fn starting(&self) -> Command {
        let (name, asked, table) = (&*self.name, &*self.asked, self.home.place.to_string());
        let args = [
            "start",
            "--session",
            name,
            "--query",
            asked,
            "--table",
            &table,
        ];
        let mut hook = self.hook(&args);
        hook.env(REPLY_VIEW_VAR, "whole");
        hook
    }

    /// What its start shows.
    pub fn start(&self) -> String {
        said(fed(&mut self.starting(), b""))
    }

    /// The same of a session whose process is gone when this returns, with no end.
    pub fn start_and_die(&self) -> String {
        self.start_under(SHORT_LIVED)
    }

    /// The same of a session whose harness is the shell script `harness`, handed the start's command line: what the
    /// start shows.
    pub fn start_under(&self, harness: &str) -> String {
        let hook = self.starting();
        let mut process = Command::new("/bin/sh");
        process.arg(script(self.home.machine.folder(), "harness", harness));
        process.arg(hook.get_program()).args(hook.get_args());
        process.env_clear();
        process.envs(
            hook.get_envs()
                .filter_map(|(name, value)| Some((name, value?))),
        );
        said(fed(&mut process, b""))
    }

    /// Its end with an answer, which is kept without a complaint.
    pub fn end(&self, answer: &str) {
        let stop = json!({"hook_event_name": "Stop", "asked": self.asked, "said": answer});
        assert_eq!(self.ends(&stop), "");
    }

    /// The end that whoever knows that its process died gives it, with the reason: what the hook complains of.
    pub fn died(&self, why: &str) -> String {
        self.ends(&json!({ "died": why }))
    }

    fn ends(&self, event: &Value) -> String {
        let mut hook = self.hook(&["end", "--session", &self.name]);
        let ended = fed(&mut hook, event.to_string().as_bytes());
        assert!(ended.status.success(), "{ended:?}");
        String::from_utf8(ended.stderr).expect("the program writes text")
    }

    /// A note it writes where it sits: the note.
    pub fn writes(&self, title: &str) -> Value {
        let note = note("research", title, title, &[]);
        let note = with(&note, json!({"source": "Observed"}));
        let mut call = self.home.program();
        call.env(DOOR_VAR, &self.home.seats)
            .env(SESSION_VAR, &self.name)
            .arg("--as")
            .arg(&self.seat.folder)
            .args(["call", "notes.create", &note.to_string()])
            .args(["--place", &self.room.place.to_string()]);
        let made = said(fed(&mut call, b""));
        let mut made: Value = serde_json::from_str(&made).expect("the answer is JSON");
        made["output"]["note"].take()
    }
}
