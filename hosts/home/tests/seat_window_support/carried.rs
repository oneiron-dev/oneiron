//! Starts by a writer with and without a board, or by the holder at the owner's door.
use host_home::linked::linked;
use host_node::hook;
use proofs_host::{
    program::{Seat, text},
    seats::Served,
};
use serde_json::{Value, json};
use std::process::Command;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum At {
    Board,
    NoBoard,
    Holder,
}

pub const EVERYWHERE: [At; 3] = [At::Board, At::NoBoard, At::Holder];

pub struct Desk {
    pub at: At,
    pub home: Served,
    pub writer: Seat,
    pub room: Value,
}

pub const SEATS: [At; 2] = [At::Board, At::NoBoard];

impl Desk {
    pub fn open(at: At, writer: impl FnOnce(&Served) -> Seat) -> Self {
        let packs = if at == At::Board {
            "notes talk board"
        } else {
            "notes talk"
        };
        let home = Served::with(linked, packs);
        home.never_ask();
        let writer = writer(&home);
        home.member(&writer);
        if at == At::Board {
            home.set("board.start.rank_ms", json!({"Int":5000}));
        }
        let room = home.room(&[&writer]);
        Self {
            at,
            home,
            writer,
            room,
        }
    }
    pub fn me(&self) -> &str {
        if self.at == At::Holder {
            text(self.home.first_person())
        } else {
            text(&self.writer.id)
        }
    }

    pub fn call(&self, verb: &str, args: Value) -> Value {
        if self.at == At::Holder {
            self.home.owner(verb, args)
        } else {
            self.home.by(&self.writer, verb, args)
        }
    }

    pub fn program(&self, args: &[&str]) -> Command {
        let mut program = self.home.program();
        program
            .args(args)
            .env(hook::PLACE_VAR, self.home.place.to_string())
            .env(hook::ROOM_VAR, text(&self.room));
        if self.at != At::Holder {
            program.env(hook::AS_VAR, &self.writer.folder);
        }
        program
    }

    pub fn opening(&self) -> String {
        let args = json!({"room":self.room,"after":null,"rows":1,"order":"NewestFirst"});
        let page = self.call("talk.read.room", args);
        let text = page["turns"][0]["messages"][0]["text"].as_str().unwrap();
        assert!(text.starts_with(hook::OPENED), "{text}");
        text.to_owned()
    }
}
